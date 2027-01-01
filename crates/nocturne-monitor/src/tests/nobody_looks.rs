//! Monitoring switched off for the whole installation: nobody looks, so
//! nothing is known — neither that an alert still holds nor that it is over.

use std::time::Duration;

use serde_json::{Value, json};

use super::notifications::{MINUTES, harness_with_a_channel, window};
use crate::model::AlertState;
use crate::testing::{Harness, HostState};

async fn switch(harness: &Harness, enabled: bool) {
    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"enabled": enabled}}),
        )
        .await;
}

async fn off(harness: &Harness) -> Value {
    harness.rpc("alerts.summary", json!({})).await["monitoring_off"].clone()
}

#[tokio::test(start_paused = true)]
async fn switched_off_it_says_since_when_nothing_was_looked_at_and_ends_no_alert() {
    let harness = Harness::new().await;
    harness.only_rule("builtin.device_down").await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.down("10.0.0.1");
    for _ in 0..2 {
        harness.poll_and_evaluate(&device).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    let looked_at = harness.now() - 60_000;
    let open = harness.open_alerts();
    assert_eq!(open.len(), 1);
    assert_eq!(off(&harness).await, Value::Null, "while it is on");

    switch(&harness, false).await;
    crate::scheduler::spawn(&harness.app);
    // The switch comes back, and nobody is there to see it.
    harness.probe.up("10.0.0.1");
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    assert_eq!(
        harness.open_alerts(),
        open,
        "neither counted again nor called over"
    );
    assert_eq!(off(&harness).await, json!({"last_look_at": looked_at}));

    // On again, the next look decides.
    switch(&harness, true).await;
    assert_eq!(off(&harness).await, Value::Null);
    tokio::time::sleep(Duration::from_secs(180)).await;
    assert!(harness.open_alerts().is_empty());
    assert_eq!(
        crate::alerts::get(&harness.app, &open[0].id).unwrap().state,
        AlertState::Resolved
    );
}

#[tokio::test(start_paused = true)]
async fn the_last_look_is_a_service_checks_run_where_that_came_later_and_unknown_where_there_was_none()
 {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    switch(&harness, false).await;
    assert_eq!(off(&harness).await, json!({"last_look_at": null}));

    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.poll(&device).await;
    let polled = harness.now();
    assert_eq!(off(&harness).await, json!({"last_look_at": polled}));

    tokio::time::sleep(Duration::from_secs(30)).await;
    let check = harness
        .check_on(&device, "ping", json!({"kind": "icmp"}), json!({}))
        .await;
    harness.run_check(&check).await;
    let ran = harness.now();
    assert!(ran > polled);
    assert_eq!(off(&harness).await, json!({"last_look_at": ran}));

    // Polled while this machine's clock was a day ahead: that says nothing
    // about when, and the screens would speak of tomorrow.
    let later = harness.device("SW2", "10.0.0.2", json!({})).await;
    harness.poll(&later).await;
    let changed = harness
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE docs SET body = json_set(body, '$.last_poll_at', ?1)
             WHERE collection = ?2 AND id = ?3",
                rusqlite::params![ran + 86_400_000, crate::db::collections::DEVICES, later],
            )
        })
        .unwrap();
    assert_eq!(changed, 1);
    assert_eq!(off(&harness).await, json!({"last_look_at": ran}));
}

/// Since when monitoring is on again, as every screen reads it.
async fn on_again(harness: &Harness) -> Value {
    harness.rpc("alerts.summary", json!({})).await["monitoring_on_again_at"].clone()
}

/// Every firing notice published since the last call: whose, and from when
/// its repeats count.
fn rung(events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>) -> Vec<(Value, Value)> {
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        if event.topic == "alerts.changed" && event.payload["notification"] == "firing" {
            let alert = &event.payload["alert"];
            seen.push((alert["device_id"].clone(), alert["notified_at"].clone()));
        }
    }
    seen
}

/// The switch, and the scheduler's word on it, which these tests give for it.
async fn switch_and_note(harness: &Harness, enabled: bool) {
    switch(harness, enabled).await;
    crate::alerts::monitoring_is(&harness.app, enabled, harness.now()).unwrap();
}

#[tokio::test]
async fn what_still_holds_when_monitoring_is_on_again_rings_once_more_at_the_first_look_that_finds_it()
 {
    let (harness, clock, mailbox) = harness_with_a_channel().await;
    harness.only_rule("builtin.device_down").await;
    let mut devices = Vec::new();
    for address in ["10.0.0.1", "10.0.0.2", "10.0.0.3"] {
        let device = harness.device(address, address, json!({})).await;
        harness.probe.down(address);
        for _ in 0..2 {
            harness.poll_and_evaluate(&device).await;
            clock.advance(MINUTES);
        }
        devices.push(device);
    }
    let [still, in_hand, back] = &devices[..] else {
        unreachable!("three devices were made");
    };
    for alert in harness.open_alerts() {
        if alert.device_id.as_ref() == Some(in_hand) {
            harness.rpc("alerts.ack", json!({"id": alert.id})).await;
        }
    }
    assert_eq!(mailbox.events(3).await, ["firing"; 3]);
    let mut events = harness.app.subscribe();

    switch_and_note(&harness, false).await;
    let wall = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "Wall", "kind": "screen"}),
        )
        .await;
    clock.advance(20 * MINUTES);
    // Somebody asks one device by hand. That is not monitoring.
    harness.poll_and_evaluate(still).await;
    clock.advance(MINUTES);
    let set_out_before = harness.poll(still).await;
    clock.advance(MINUTES);
    switch_and_note(&harness, true).await;
    harness.probe.up("10.0.0.3");
    crate::rules::evaluate(&harness.app, &set_out_before).await;
    clock.advance(MINUTES);
    // As the scheduler says it again after a restart: it was on already.
    crate::alerts::monitoring_is(&harness.app, true, harness.now()).unwrap();
    assert_eq!(rung(&mut events), [], "nothing has been looked at yet");

    for device in &devices {
        harness.poll_and_evaluate(device).await;
    }
    let looked_at = harness.now();
    assert_eq!(rung(&mut events), [(json!(still), json!(looked_at))]);
    let open = harness.open_alerts();
    assert!(
        !open
            .iter()
            .any(|alert| alert.device_id.as_ref() == Some(back))
    );
    assert_eq!(open.len(), 2, "one of them in hand, and silent");
    for alert in &open {
        // Also where a screen was set up in the meantime, as a new one would.
        let rings = alert.device_id.as_ref() == Some(still);
        assert_eq!(
            alert.screens.iter().any(|id| wall["id"] == json!(id)),
            rings
        );
        assert!(
            alert
                .screens
                .iter()
                .any(|id| id == crate::notify::BUILTIN_SCREENS)
        );
    }

    // Once, and not at every look.
    clock.advance(MINUTES);
    harness.poll_and_evaluate(still).await;
    assert_eq!(rung(&mut events), []);
    // Whoever was written to still has it in writing.
    let mut written = mailbox.events_after_a_pause().await;
    written.sort();
    assert_eq!(written, ["firing", "firing", "firing", "resolved"]);

    // And the next time it is switched off and on. A device asked by hand
    // before the scheduler has seen the switch does not ring it twice.
    switch_and_note(&harness, false).await;
    clock.advance(MINUTES);
    switch(&harness, true).await;
    harness.poll_and_evaluate(still).await;
    assert_eq!(rung(&mut events), []);
    switch_and_note(&harness, true).await;
    harness.poll_and_evaluate(still).await;
    assert_eq!(rung(&mut events).len(), 1);
}

#[tokio::test]
async fn what_keeps_a_notice_back_keeps_this_one_back_too_and_it_comes_when_that_has_ended() {
    let (harness, clock, _mailbox) = harness_with_a_channel().await;
    harness.only_rule("builtin.service_check_down").await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.down("10.0.0.80");
    let check = harness
        .check_on(
            &device,
            "web",
            json!({"kind": "icmp"}),
            json!({"host": "10.0.0.80", "interval_s": 3_600}),
        )
        .await;
    for _ in 0..3 {
        harness.run_check(&check).await;
        clock.advance(2 * MINUTES);
    }
    assert_eq!(harness.open_alerts().len(), 1);
    let mut events = harness.app.subscribe();
    switch_and_note(&harness, false).await;
    clock.advance(20 * MINUTES);
    switch_and_note(&harness, true).await;
    clock.advance(MINUTES);

    // The device's own poll reads what the check found before the switch.
    harness.poll_and_evaluate(&device).await;
    assert_eq!(rung(&mut events), [], "the service has not been looked at");

    window(&harness, std::time::Duration::ZERO, 10 * MINUTES).await;
    harness.run_check(&check).await;
    assert_eq!(rung(&mut events), [], "somebody is working on it");
    // The window is over long before the check runs again in an hour. What
    // it found since the switch is known.
    clock.advance(11 * MINUTES);
    harness.poll_and_evaluate(&device).await;
    assert_eq!(rung(&mut events), [(json!(device), json!(harness.now()))]);
}

#[tokio::test]
async fn a_reading_between_the_two_thresholds_still_holds_and_rings_too() {
    let (harness, clock, _mailbox) = harness_with_a_channel().await;
    harness.silence_rules().await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "slow", "severity": "high",
                   "condition": {"type": "threshold", "metric": "icmp.rtt_ms",
                                 "op": "gt", "value": 20.0, "clear_value": 5.0}}),
        )
        .await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    let answers_in = |rtt_ms: f64| {
        harness.probe.set(
            "10.0.0.1",
            HostState {
                rtt_ms,
                ..HostState::default()
            },
        );
    };
    answers_in(50.0);
    harness.poll_and_evaluate(&device).await;
    assert_eq!(harness.open_alerts().len(), 1);
    let mut events = harness.app.subscribe();
    answers_in(10.0);
    clock.advance(MINUTES);
    harness.poll_and_evaluate(&device).await;
    assert_eq!(rung(&mut events), []);
    switch_and_note(&harness, false).await;
    clock.advance(MINUTES);
    harness.poll_and_evaluate(&device).await;
    switch_and_note(&harness, true).await;
    clock.advance(MINUTES);
    for _ in 0..2 {
        harness.poll_and_evaluate(&device).await;
    }
    assert_eq!(rung(&mut events), [(json!(device), json!(harness.now()))]);
}

#[tokio::test(start_paused = true)]
async fn the_scheduler_sees_the_switch_and_rings_what_its_own_first_poll_still_finds() {
    let harness = Harness::new().await;
    harness.only_rule("builtin.device_down").await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.down("10.0.0.1");
    for _ in 0..2 {
        harness.poll_and_evaluate(&device).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    switch(&harness, false).await;
    crate::scheduler::spawn(&harness.app);
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    let mut events = harness.app.subscribe();
    let on_at = harness.now();
    assert_eq!(on_again(&harness).await, Value::Null, "it is off");
    switch(&harness, true).await;
    // What screens hold back a repeat by, from the moment of the switch on.
    assert_eq!(on_again(&harness).await, json!(on_at));
    tokio::time::sleep(Duration::from_secs(300)).await;
    let since = on_again(&harness).await.as_i64().unwrap();
    assert!(
        (on_at..=on_at + 1_000).contains(&since),
        "{}",
        since - on_at
    );
    let rung = rung(&mut events);
    assert_eq!(rung.len(), 1, "{rung:?}");
    assert_eq!(rung[0].0, json!(device));
    let notified = rung[0].1.as_i64().unwrap();
    assert!(
        (since..on_at + 70_000).contains(&notified),
        "{}",
        notified - on_at
    );
}

#[tokio::test]
async fn a_switch_on_written_by_a_clock_that_was_hours_ahead_holds_nothing_back() {
    let (harness, _clock, _mailbox) = harness_with_a_channel().await;
    let ahead = harness.now() + 5 * 3_600_000;
    for (enabled, at) in [(false, harness.now()), (true, ahead)] {
        switch(&harness, enabled).await;
        crate::alerts::monitoring_is(&harness.app, enabled, at).unwrap();
    }
    assert_eq!(on_again(&harness).await, Value::Null);
}
