//! Monitoring switched off for a device, and a rule that stops looking.
//!
//! One rule, stated once in `checks::watched`: a device that is not
//! monitored is not watched. Its checks do not run — not on the schedule and
//! not when somebody asks — they are not counted as up or down, the rules
//! say nothing about it, and what the rules had open on it is closed when
//! the switch is thrown. An alert that nothing will ever look at again is a
//! lie that stays on the screen. The same goes for the alerts of a rule that
//! is switched off, deleted, or made to cover other devices.

use std::sync::{Arc, Barrier};
use std::time::Duration;

use serde_json::json;

use crate::checks::model::CheckStatus;
use crate::testing::{Harness, HostState};

fn titles(alerts: &[crate::model::Alert]) -> Vec<&str> {
    alerts.iter().map(|alert| alert.title.as_str()).collect()
}

fn problem_kinds(status: &serde_json::Value) -> Vec<&str> {
    status["problems"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|problem| problem["kind"].as_str())
        .collect()
}

/// Start the scheduler's tasks and let the look at everything that a start
/// begins with go by. It finds whatever a test changes before then, and
/// nobody would notice that the event about the change went unheard.
async fn start(harness: &Harness) {
    crate::scheduler::spawn(&harness.app);
    tokio::time::sleep(Duration::from_secs(1)).await;
}

/// `web` on SW9: the box answers ping, the service does not, and the alert
/// for it is open.
async fn a_service_down_on_sw9(
    harness: &Harness,
    device_patch: serde_json::Value,
) -> (String, String) {
    harness.only_rule("builtin.service_check_down").await;
    let device = harness.device("SW9", "10.5.0.9", device_patch).await;
    harness.probe.down("10.5.0.80");
    let check = harness
        .check_on(
            &device,
            "web",
            json!({"kind": "icmp"}),
            json!({"host": "10.5.0.80", "interval_s": 30}),
        )
        .await;
    harness.run_check(&check).await;
    assert_eq!(
        titles(&harness.open_alerts()),
        ["Service check down — web on SW9"]
    );
    (device, check)
}

#[tokio::test(start_paused = true)]
async fn switching_monitoring_off_for_a_device_closes_what_was_open_on_it() {
    let harness = Harness::new().await;
    let (device, check) = a_service_down_on_sw9(&harness, json!({})).await;
    start(&harness).await;

    // The operator is about to decommission SW9.
    harness
        .rpc(
            "devices.update",
            json!({"id": device, "monitor": {"enabled": false, "icmp": true}}),
        )
        .await;
    tokio::time::sleep(Duration::from_secs(3_600)).await;

    assert_eq!(
        titles(&harness.open_alerts()),
        Vec::<&str>::new(),
        "nothing will look at SW9 again, so nothing about it may stay firing"
    );
    let closed = &harness.all_alerts()[0];
    assert!(
        closed.detail.contains("switched off"),
        "the record says why it closed: {}",
        closed.detail
    );
    let status = harness.rpc("monitor.status", json!({})).await;
    assert_eq!(
        status["checks"]["down"], 0,
        "a check nobody is running is not a check that is down: {}",
        status["checks"]
    );
    assert_eq!(status["checks"]["disabled"], 1);
    assert_eq!(status["checks"]["total"], 1);
    assert!(
        !problem_kinds(&status).contains(&"checks"),
        "{:?}",
        problem_kinds(&status)
    );
    assert_eq!(
        harness.check_state(&check).status,
        CheckStatus::Down,
        "what it last found is still on record; it just is not news"
    );

    // Nothing is lost by it: switched back on, the service is still down
    // and the first run says so again.
    harness
        .rpc(
            "devices.update",
            json!({"id": device, "monitor": {"enabled": true, "icmp": true}}),
        )
        .await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(
        titles(&harness.open_alerts()),
        ["Service check down — web on SW9"]
    );
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn the_screens_are_told_that_checks_stopped_counting_and_not_at_every_edit_of_a_device() {
    // What the page shows of the checks is fetched again on this event, and
    // a person importing a site edits a thousand devices.
    let harness = Harness::new().await;
    harness.silence_rules().await;
    let device = harness.device("SW9", "10.5.0.9", json!({})).await;
    start(&harness).await;
    let mut events = harness.app.subscribe();
    for (change, told) in [
        (json!({"id": device, "site": "North"}), 0),
        (
            json!({"id": device, "monitor": {"enabled": false, "icmp": true}}),
            1,
        ),
    ] {
        harness.rpc("devices.update", change.clone()).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut heard = 0;
        while let Ok(event) = events.try_recv() {
            if event.topic == "monitor.status_changed" && event.payload["what"] == "checks" {
                heard += 1;
            }
        }
        assert_eq!(heard, told, "{change}");
    }
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn switching_monitoring_off_closes_only_what_the_rules_were_keeping_true() {
    // Three alerts on SW9: one a rule keeps true from run to run, one that
    // another feature raised, and one that records a configuration change.
    // Only the first is a claim that stops being checked when monitoring is
    // switched off.
    let harness = Harness::new().await;
    let (device, _) = a_service_down_on_sw9(&harness, json!({})).await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.config_changed", "enabled": true}),
        )
        .await;
    harness
        .rpc(
            "alerts.raise",
            json!({"rule": "log rule: authentication failures", "device_id": device,
                   "severity": "high", "title": "Repeated login failures",
                   "dedup_key": "logs:auth_fail:SW9"}),
        )
        .await;
    crate::rules::on_config_changed(
        &harness.app,
        &device,
        &json!({"device_id": device, "kind": "running", "version_id": 7, "added": 3, "removed": 1}),
    )
    .unwrap();
    assert_eq!(harness.open_alerts().len(), 3);
    start(&harness).await;

    harness
        .rpc(
            "devices.update",
            json!({"id": device, "monitor": {"enabled": false, "icmp": true}}),
        )
        .await;
    tokio::time::sleep(Duration::from_secs(60)).await;

    let mut left = harness.open_alerts();
    left.sort_by(|a, b| a.title.cmp(&b.title));
    assert_eq!(
        titles(&left),
        ["Configuration changed — SW9", "Repeated login failures"],
        "the service alert is closed; the other two were never the rules' to keep"
    );
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_covers_less_closes_what_it_leaves_behind_and_keeps_the_rest() {
    let harness = Harness::new().await;
    harness.only_rule("builtin.device_down").await;
    let mut devices = Vec::new();
    for (name, address, site) in [
        ("NORTH1", "10.5.0.1", "North"),
        ("SOUTH1", "10.5.0.2", "South"),
    ] {
        let device = harness.device(name, address, json!({"site": site})).await;
        harness.probe.down(address);
        for _ in 0..2 {
            harness.poll_and_evaluate(&device).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        devices.push(device);
    }
    assert_eq!(harness.open_alerts().len(), 2);
    // Nothing but hearing of the change can be what closes them: polling is
    // off for the installation from here on.
    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"enabled": false}}),
        )
        .await;
    start(&harness).await;

    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "scope": {"sites": ["North"]}}),
        )
        .await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(titles(&harness.open_alerts()), ["Device down — NORTH1"]);

    // The other way for the two to part: the switch moves to another site.
    harness
        .rpc("devices.update", json!({"id": devices[0], "site": "South"}))
        .await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());

    let all = harness.all_alerts();
    assert_eq!(all.len(), 2);
    for alert in all {
        assert_eq!(
            alert.detail,
            "The alert rule no longer covers this device, so this is no longer being watched."
        );
    }
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_looks_at_less_of_a_device_closes_the_rest_where_nothing_else_is_left_to_look_at()
 {
    // A core switch with ten-gigabit ports and one with both kinds. Nothing
    // is measured on either, so no evaluation could tell a port the rule no
    // longer looks at from one that was not read this time.
    let harness = Harness::new().await;
    harness.only_rule("none").await;
    let on = |metric: &str, instance: Option<&str>| {
        json!({"type": "threshold", "metric": metric, "instance": instance,
               "op": "gt", "value": 1.0})
    };
    let rule = harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "Errors", "condition": on("if.in_err_ps", None)}),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let raise = |device: &str, port: &str, key: String| {
        crate::alerts::fire(
            &harness.app,
            &crate::alerts::AlertSpec {
                dedup_key: key,
                rule_id: Some(rule.clone()),
                rule_name: "Errors".into(),
                device_id: Some(device.into()),
                instance: Some(port.into()),
                title: port.into(),
                ..Default::default()
            },
            harness.now(),
        )
        .unwrap();
    };
    let core = harness.device("CORE", "10.5.0.1", json!({})).await;
    let edge = harness.device("EDGE", "10.5.0.2", json!({})).await;
    for (device, port) in [(&core, "Te1/1"), (&edge, "Te1/2"), (&edge, "Gi0/1")] {
        let key = crate::rules::dedup_key(&rule, device, Some(port));
        raise(device, port, key);
    }
    // Nothing but hearing of the change can be what closes them.
    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"enabled": false}}),
        )
        .await;
    start(&harness).await;
    let change = async |condition: serde_json::Value| {
        harness
            .rpc(
                "alerts.rules.save",
                json!({"id": rule, "condition": condition}),
            )
            .await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let mut open: Vec<String> = harness
            .open_alerts()
            .into_iter()
            .map(|alert| alert.title)
            .collect();
        open.sort();
        open
    };

    assert_eq!(
        change(on("if.in_err_ps", Some("*"))).await,
        ["Gi0/1", "Te1/1", "Te1/2"]
    );
    assert_eq!(change(on("if.in_err_ps", Some("gi*"))).await, ["Gi0/1"]);

    // Made into a rule about configuration changes, it never looks at a port
    // again. What happened under it from then on stays until it is seen.
    raise(&edge, "running", format!("rule:{rule}:{edge}:7"));
    assert_eq!(change(json!({"type": "config_changed"})).await, ["running"]);

    let mut ended: Vec<(String, String)> = harness
        .all_alerts()
        .into_iter()
        .filter(|alert| !alert.state.is_open())
        .map(|alert| (alert.title, alert.detail))
        .collect();
    ended.sort();
    let less = "The alert rule no longer covers this, so it is no longer being watched.";
    let other = "The alert rule now watches something else, so this is no longer being watched.";
    assert_eq!(
        ended,
        [("Gi0/1", other), ("Te1/1", less), ("Te1/2", less)]
            .map(|(title, detail)| (title.to_string(), detail.to_string()))
    );
    harness.app.shutdown();
}

#[tokio::test]
async fn an_evaluation_closes_what_its_rules_no_longer_look_at_without_having_been_told() {
    // Nothing listens to the bus here, as if the change had been made while
    // an evaluation was under way and had raised its alert right after.
    let harness = Harness::new().await;
    let (device, check) = a_service_down_on_sw9(&harness, json!({})).await;
    let switch = async |on: bool| {
        harness
            .rpc(
                "alerts.rules.save",
                json!({"id": "builtin.service_check_down", "enabled": on}),
            )
            .await;
    };

    switch(false).await;
    assert_eq!(harness.open_alerts().len(), 1, "nothing has looked yet");
    harness.poll_and_evaluate(&device).await;
    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());
    assert_eq!(
        harness.all_alerts()[0].detail,
        "The alert rule was switched off, so this is no longer being watched."
    );

    // Switched on again, the next run says so again; and a run is a look at
    // the device as much as a poll is.
    switch(true).await;
    harness.run_check(&check).await;
    assert_eq!(
        titles(&harness.open_alerts()),
        ["Service check down — web on SW9"]
    );
    switch(false).await;
    harness.run_check(&check).await;
    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());
}

/// An evaluation reads the device when it begins, and by the time it raises
/// its alert the switch can have been thrown and everything open closed. That
/// alert is then one nothing would ever look at again, so the evaluation has
/// to look at the device once more before it ends. Two threads, many times
/// over, and a dozen rules, so that the switch lands among them.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn monitoring_switched_off_during_an_evaluation_leaves_nothing_open() {
    let harness = Harness::new().await;
    harness.only_rule("none").await;
    for rule in 0..12 {
        harness
            .rpc(
                "alerts.rules.save",
                json!({"name": format!("Slow {rule}"), "for_s": 0,
                       "condition": {"type": "threshold", "metric": "icmp.rtt_ms",
                                     "op": "gt", "value": 100.0}}),
            )
            .await;
    }
    let device = harness.device("SW9", "10.5.0.9", json!({})).await;
    harness.probe.set(
        "10.5.0.9",
        HostState {
            rtt_ms: 900.0,
            ..HostState::default()
        },
    );
    let poll = Arc::new(harness.poll(&device).await);

    let (mut raised, mut left_open) = (0, 0);
    for _ in 0..30 {
        let before = harness.all_alerts().len();
        let mut row = nocturne_app::inventory::get(&harness.app, &device).unwrap();
        let store = |app: &nocturne_app::App, row: &nocturne_app::model::Device| {
            app.store()
                .put(nocturne_app::model::collections::DEVICES, &row.id, row)
                .unwrap();
        };
        row.monitor.enabled = true;
        store(&harness.app, &row);

        let together = Arc::new(Barrier::new(2));
        let evaluation = tokio::task::spawn_blocking({
            let (app, poll, together) = (harness.app.clone(), poll.clone(), together.clone());
            let runtime = tokio::runtime::Handle::current();
            move || {
                together.wait();
                runtime.block_on(crate::rules::evaluate(&app, &poll));
            }
        });
        // What the scheduler's event task does when it hears of the switch.
        let switch = tokio::task::spawn_blocking({
            let (app, now) = (harness.app.clone(), harness.now());
            move || {
                together.wait();
                row.monitor.enabled = false;
                store(&app, &row);
                crate::rules::stand_down(&app, &row, now).unwrap();
            }
        });
        evaluation.await.unwrap();
        switch.await.unwrap();

        raised += harness.all_alerts().len() - before;
        left_open += harness.open_alerts().len();
        for alert in harness.open_alerts() {
            harness.rpc("alerts.resolve", json!({"id": alert.id})).await;
        }
    }
    assert!(raised > 0, "no evaluation ever got in before the switch");
    assert_eq!(left_open, 0, "alerts nothing looks at again");
}

#[tokio::test]
async fn a_configuration_change_stays_open_until_somebody_has_seen_it_or_its_rule_is_deleted() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    let device = harness.device("SW9", "10.5.0.9", json!({})).await;
    let rule = harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "Core changed", "condition": {"type": "config_changed"}}),
        )
        .await;
    crate::rules::on_config_changed(
        &harness.app,
        &device,
        &json!({"device_id": device, "kind": "running", "version_id": 7, "added": 3, "removed": 1}),
    )
    .unwrap();

    // It happened, whatever the rule does from now on.
    for change in [
        json!({"id": rule["id"], "scope": {"sites": ["Elsewhere"]}}),
        json!({"id": rule["id"], "enabled": false}),
    ] {
        harness.rpc("alerts.rules.save", change.clone()).await;
        harness.poll_and_evaluate(&device).await;
        assert_eq!(
            titles(&harness.open_alerts()),
            ["Core changed — SW9"],
            "{change}"
        );
    }

    harness
        .rpc("alerts.rules.delete", json!({"id": rule["id"]}))
        .await;
    harness.poll_and_evaluate(&device).await;
    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());
}

#[tokio::test(start_paused = true)]
async fn a_condition_waits_from_nothing_when_its_rule_or_its_devices_monitoring_comes_back() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    let rule = harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "Down for ten minutes", "condition": {"type": "device_down"}, "for_s": 600}),
        )
        .await;
    let device = harness.device("SW9", "10.5.0.9", json!({})).await;
    harness.probe.down("10.5.0.9");
    let look = async |after: u64| {
        tokio::time::sleep(Duration::from_secs(after)).await;
        harness.poll_and_evaluate(&device).await;
        harness.open_alerts().len()
    };
    // Down from the second poll on, and not for ten minutes yet.
    assert_eq!([look(0).await, look(60).await, look(60).await], [0, 0, 0]);

    // Off for an hour, in which nobody looked: that it was down before and
    // is down now does not make an hour.
    let of_the_rule = |on: bool| json!({"id": rule["id"], "enabled": on});
    let of_the_device = |on: bool| json!({"id": device, "monitor": {"enabled": on, "icmp": true}});
    for (method, off, on) in [
        ("alerts.rules.save", of_the_rule(false), of_the_rule(true)),
        ("devices.update", of_the_device(false), of_the_device(true)),
    ] {
        harness.rpc(method, off).await;
        // Nothing listens to the bus here, so it is a poll somebody asks for
        // that finds the device's monitoring off.
        assert_eq!(look(30).await, 0, "{method}");
        tokio::time::sleep(Duration::from_secs(3_600)).await;
        harness.rpc(method, on).await;
        assert_eq!([look(0).await, look(540).await], [0, 0], "{method}");
    }
    assert_eq!(look(60).await, 1);
}

#[tokio::test(start_paused = true)]
async fn switching_one_rule_or_one_device_off_starts_no_other_wait_again() {
    // Two rules wait out ten minutes on two switches. After nine of them one
    // of the rules is switched off, and the monitoring of one of the switches.
    let harness = Harness::new().await;
    harness.silence_rules().await;
    let mut rules = Vec::new();
    for name in ["Mine", "Yours"] {
        let rule = json!({"name": name, "condition": {"type": "device_down"}, "for_s": 600});
        rules.push(harness.rpc("alerts.rules.save", rule).await["id"].clone());
    }
    let mut devices = Vec::new();
    for (name, address) in [("SW8", "10.5.0.8"), ("SW9", "10.5.0.9")] {
        devices.push(harness.device(name, address, json!({})).await);
        harness.probe.down(address);
    }
    let look = async |after: u64| {
        tokio::time::sleep(Duration::from_secs(after)).await;
        for device in &devices {
            harness.poll_and_evaluate(device).await;
        }
        harness.open_alerts().len()
    };
    // Down from the second poll on.
    assert_eq!([look(0).await, look(60).await, look(540).await], [0, 0, 0]);

    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": rules[1], "enabled": false}),
        )
        .await;
    harness
        .rpc(
            "devices.update",
            json!({"id": devices[1], "monitor": {"enabled": false, "icmp": true}}),
        )
        .await;
    assert_eq!(look(30).await, 0);
    look(30).await;
    assert_eq!(
        titles(&harness.open_alerts()),
        ["Mine — SW8"],
        "ten minutes after it was first seen down, and not after the others were switched off"
    );
}

#[tokio::test]
async fn switching_a_check_off_closes_its_alert_without_waiting_for_a_poll_that_may_never_come() {
    let harness = Harness::new().await;
    // A device with nothing to poll it by: only its checks ever touch it,
    // so no poll will come along and tidy up.
    let (_, check) = a_service_down_on_sw9(
        &harness,
        json!({"monitor": {"enabled": true, "icmp": false, "snmp": false}}),
    )
    .await;

    harness
        .rpc("checks.save", json!({"id": check, "enabled": false}))
        .await;

    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());
    let status = harness.rpc("monitor.status", json!({})).await;
    assert_eq!(status["checks"]["down"], 0);
    assert_eq!(status["checks"]["disabled"], 1);
}

#[tokio::test]
async fn run_now_leaves_the_checks_of_an_unmonitored_device_alone() {
    let harness = Harness::new().await;
    harness.only_rule("builtin.service_check_down").await;
    let device = harness
        .device(
            "SW9",
            "10.5.0.9",
            json!({"monitor": {"enabled": false, "icmp": true}}),
        )
        .await;
    harness.probe.down("10.5.0.80");
    let check = harness
        .check_on(
            &device,
            "web",
            json!({"kind": "icmp"}),
            json!({"host": "10.5.0.80"}),
        )
        .await;

    for ask in [json!({"device_id": device}), json!({"id": check})] {
        let answer = harness.rpc("checks.run_now", ask.clone()).await;
        assert_eq!(answer["ran"], 0, "{ask}: {answer}");
        let skipped = &answer["checks"][0];
        assert_eq!(skipped["name"], "web");
        assert_eq!(skipped["skipped"], "monitoring_off", "{answer}");
        assert!(
            skipped["error"].as_str().unwrap().contains("SW9"),
            "it says which switch is off: {answer}"
        );
    }
    assert!(
        harness.probe.pinged.lock().is_empty(),
        "nothing was sent on behalf of a device that is switched off"
    );
    assert_eq!(harness.check_state(&check).status, CheckStatus::Unknown);
    assert_eq!(
        titles(&harness.open_alerts()),
        Vec::<&str>::new(),
        "and no alert was raised that nothing would ever look at again"
    );
}

#[tokio::test]
async fn a_verdict_recorded_about_an_unmonitored_device_raises_nothing() {
    // Whatever path a result takes to the rules — here the one the
    // scheduler uses, called directly — the rules do not act on it for a
    // device nobody is watching.
    let harness = Harness::new().await;
    harness.only_rule("builtin.service_check_down").await;
    let device = harness
        .device(
            "SW9",
            "10.5.0.9",
            json!({"monitor": {"enabled": false, "icmp": true}}),
        )
        .await;
    harness.probe.down("10.5.0.80");
    let check = harness
        .check_on(
            &device,
            "web",
            json!({"kind": "icmp"}),
            json!({"host": "10.5.0.80"}),
        )
        .await;
    let ran = harness.run_check(&check).await;
    assert_eq!(ran.state.status, CheckStatus::Down);
    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());
}

#[tokio::test]
async fn run_now_says_which_checks_it_ran_and_which_it_left() {
    // A mixed request: one check that is being watched, one that is
    // switched off itself.
    let harness = Harness::new().await;
    harness.silence_rules().await;
    let device = harness.device("SW1", "10.5.0.1", json!({})).await;
    let on = harness
        .check_on(&device, "ping", json!({"kind": "icmp"}), json!({}))
        .await;
    let off = harness
        .check_on(
            &device,
            "web",
            json!({"kind": "icmp"}),
            json!({"host": "10.5.0.80", "enabled": false}),
        )
        .await;

    let answer = harness
        .rpc("checks.run_now", json!({"ids": [on, off]}))
        .await;
    assert_eq!(answer["ran"], 1);
    let by_name = |name: &str| {
        answer["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["name"] == name)
            .cloned()
            .unwrap()
    };
    assert_eq!(by_name("ping")["status"], "up");
    assert_eq!(by_name("web")["skipped"], "disabled");
    assert_eq!(harness.probe.count("10.5.0.80"), 0);
}

#[tokio::test]
async fn the_switches_for_the_whole_installation_are_the_same_rule_writ_large() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    let device = harness.device("SW1", "10.5.0.1", json!({})).await;
    let check = harness
        .check_on(&device, "ping", json!({"kind": "icmp"}), json!({}))
        .await;
    harness.run_check(&check).await;
    let status = harness.rpc("monitor.status", json!({})).await;
    assert_eq!(status["checks"]["up"], 1);

    for (setting, skipped) in [
        ("checks_enabled", "checks_off"),
        ("enabled", "monitoring_off"),
    ] {
        harness
            .rpc(
                "settings.set",
                json!({"section": "monitoring", "value": {setting: false}}),
            )
            .await;
        let sent = harness.probe.count("10.5.0.1");
        let answer = harness.rpc("checks.run_now", json!({"id": check})).await;
        assert_eq!(answer["ran"], 0, "{setting}: {answer}");
        assert_eq!(answer["checks"][0]["skipped"], skipped);
        assert!(
            answer["checks"][0]["error"]
                .as_str()
                .unwrap()
                .contains(setting),
            "it names the setting: {answer}"
        );
        assert_eq!(harness.probe.count("10.5.0.1"), sent, "nothing was sent");
        let status = harness.rpc("monitor.status", json!({})).await;
        assert_eq!(
            (&status["checks"]["up"], &status["checks"]["disabled"]),
            (&json!(0), &json!(1)),
            "{setting}: a check nothing runs is not counted as up either"
        );
        harness
            .rpc(
                "settings.set",
                json!({"section": "monitoring", "value": {setting: true}}),
            )
            .await;
    }
    let answer = harness.rpc("checks.run_now", json!({"id": check})).await;
    assert_eq!(answer["ran"], 1, "switched back on, it runs: {answer}");
}

#[tokio::test(start_paused = true)]
async fn a_poll_asked_for_by_hand_raises_nothing_about_a_device_that_is_not_monitored() {
    // The same rule from the poller's side: `monitor.poll_now` will poll
    // any device it is given, and what it finds on one that is switched off
    // is an answer to the person who asked, not an alert.
    let harness = Harness::new().await;
    harness.only_rule("builtin.device_down").await;
    let device = harness
        .device(
            "SW9",
            "10.5.0.9",
            json!({"monitor": {"enabled": false, "icmp": true}}),
        )
        .await;
    harness.probe.down("10.5.0.9");
    harness.poll_and_evaluate(&device).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    let poll = harness.poll_and_evaluate(&device).await;
    assert!(poll.down, "the poll itself still says what it found");
    assert_eq!(titles(&harness.open_alerts()), Vec::<&str>::new());
}
