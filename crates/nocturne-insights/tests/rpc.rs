//! The whole feature through `app.rpc`, in the shape the UI will see.

mod common;

use common::{
    With, all_open, collected, config, duplex, lab, mismatched, open_subjects, scan, tidy,
};
use nocturne_app::util::now_ms;
use nocturne_drivers::model::Kind;
use serde_json::json;

#[tokio::test]
async fn a_scan_is_a_job_and_its_findings_are_listed_filtered_and_counted() {
    let lab = mismatched(With::all()).await;
    let app = &lab.app;

    let result = scan(app, json!({})).await;
    assert_eq!(result["devices"], 2);
    assert!(result["findings"].as_u64().unwrap() >= 1);
    assert!(result["took_ms"].as_u64().is_some());

    let listed = app
        .rpc("insights.list", json!({"check": "duplex_mismatch"}))
        .await
        .unwrap();
    let insights = listed["insights"].as_array().unwrap();
    assert_eq!(insights.len(), 1);
    let insight = &insights[0];
    assert_eq!(insight["device"], "SW1");
    assert_eq!(insight["subject"], "GigabitEthernet0/1");
    assert_eq!(insight["severity"], "high");
    assert_eq!(insight["category"], "physical");
    assert_eq!(insight["state"], "open");
    assert_eq!(insight["lab"], true, "lab devices are labelled as such");
    assert_eq!(insight["occurrences"], 1);
    assert!(!insight["evidence"].as_array().unwrap().is_empty());
    assert_eq!(insight["related"][0]["device"], "SW2");
    assert_eq!(listed["counts"]["by_severity"]["high"], 1);
    assert_eq!(listed["counts"]["by_category"]["physical"], 1);

    // The same insight is reachable by id, and from either end of the link.
    let id = insight["id"].as_str().unwrap().to_string();
    let fetched = app.rpc("insights.get", json!({"id": id})).await.unwrap();
    assert_eq!(fetched["title"], insight["title"]);
    let far_end = app
        .rpc("insights.list", json!({"device_id": "SW2"}))
        .await
        .unwrap();
    assert_eq!(far_end["insights"].as_array().unwrap().len(), 1);

    // Filters.
    for (params, expected) in [
        (json!({"severity": "critical"}), 0),
        (json!({"severity": "high"}), 1),
        (json!({"category": "l2"}), 0),
        (json!({"query": "gi0/1"}), 0),
        (json!({"query": "GigabitEthernet0/1"}), 1),
        (json!({"state": "resolved"}), 0),
        (json!({"check": "nothing_like_this"}), 0),
    ] {
        let mut params = params;
        params["limit"] = json!(500);
        let listed = app.rpc("insights.list", params.clone()).await.unwrap();
        assert_eq!(
            listed["insights"].as_array().unwrap().len(),
            expected,
            "{params}"
        );
    }

    assert_eq!(
        app.rpc("insights.list", json!({"state": "nonsense"}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
    assert_eq!(
        app.rpc("insights.get", json!({"id": "nope"}))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
    assert_eq!(
        app.rpc("insights.scan", json!({"checks": ["nope"]}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
}

/// Reading a device again collects everything but its configuration, which is
/// what the page would otherwise send somebody to do.
#[tokio::test]
async fn a_finding_in_the_configuration_says_that_it_waits_for_a_backup() {
    let lab = lab(&["SW1"], With::all()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"auto_scan": false}}),
    )
    .await
    .unwrap();
    let vty = |input: &str| format!("hostname SW1\nline vty 0 4\n transport input {input}\nend\n");
    config(app.store(), &one, "running", &vty("telnet ssh"));
    scan(app, json!({})).await;
    let listed = app
        .rpc("insights.list", json!({"check": "telnet_enabled"}))
        .await
        .unwrap();
    let id = listed["insights"][0]["id"].clone();
    assert!(id.is_string(), "{listed:#}");

    config(app.store(), &one, "running", &vty("ssh"));
    scan(app, json!({})).await;
    common::read_again(app).await;
    scan(app, json!({})).await;
    let waiting = app.rpc("insights.get", json!({"id": id})).await.unwrap();
    assert_eq!(
        waiting["state"], "open",
        "the device was read, not its backup"
    );
    assert_eq!(waiting["not_found_in"], json!(["config"]));

    let checks = app.rpc("insights.checks", json!({})).await.unwrap();
    let judges = |id: &str| {
        let all = checks.as_array().expect("the catalogue");
        all.iter()
            .find(|check| check["id"] == id)
            .expect("the check")["judges"]
            .clone()
    };
    assert_eq!(judges("telnet_enabled"), json!(["config"]));
    assert_eq!(judges("high_cpu"), json!([]));
}

#[tokio::test]
async fn a_finding_keeps_its_id_and_resolves_after_two_clean_readings() {
    let lab = mismatched(With::all()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));

    scan(app, json!({})).await;
    let first = app
        .rpc("insights.list", json!({"check": "duplex_mismatch"}))
        .await
        .unwrap()["insights"][0]
        .clone();
    let id = first["id"].as_str().unwrap().to_string();

    // Scanning again changes nothing about its identity.
    scan(app, json!({})).await;
    let again = app.rpc("insights.get", json!({"id": id})).await.unwrap();
    assert_eq!(again["first_seen"], first["first_seen"]);
    assert!(again["last_seen"].as_i64().unwrap() >= first["last_seen"].as_i64().unwrap());

    // Somebody fixes the port. One clean reading is not enough, however often
    // it is scanned, and the finding says what it waits for.
    duplex(app, &one, "a-full");
    for _ in 0..3 {
        scan(app, json!({})).await;
        let waiting = app.rpc("insights.get", json!({"id": id})).await.unwrap();
        assert_eq!(waiting["state"], "open");
        let read = waiting["not_found_at"].as_i64().expect("as of when");
        assert!(read <= now_ms() && read >= first["first_seen"].as_i64().unwrap() - 60_000);
        assert_eq!(waiting["not_found_in"], json!(["interfaces", "neighbors"]));
    }
    common::read_again(app).await;
    let second = scan(app, json!({})).await;
    assert_eq!(second["resolved"], 1);
    let resolved = app.rpc("insights.get", json!({"id": id})).await.unwrap();
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(resolved.get("not_found_at"), None);
    assert_eq!(resolved.get("not_found_in"), None);
    assert!(resolved["resolved_at"].as_i64().is_some());
    assert!(
        open_subjects(app, "duplex_mismatch").await.is_empty(),
        "a resolved finding is not in the open list"
    );

    // It comes back: the same id, counted as a second occurrence.
    duplex(app, &one, "half");
    scan(app, json!({})).await;
    let back = app.rpc("insights.get", json!({"id": id})).await.unwrap();
    assert_eq!(back["state"], "open");
    assert_eq!(back["occurrences"], 2);
    assert_eq!(back["first_seen"], first["first_seen"]);
}

#[tokio::test]
async fn dismissal_expires_and_can_be_undone() {
    let lab = mismatched(With::all()).await;
    let app = &lab.app;
    scan(app, json!({})).await;
    let id = app
        .rpc("insights.list", json!({"check": "duplex_mismatch"}))
        .await
        .unwrap()["insights"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Dismissed for a week, with a note.
    let dismissed = app
        .rpc(
            "insights.dismiss",
            json!({"id": id, "days": 7, "note": "cabling work on Friday"}),
        )
        .await
        .unwrap();
    assert_eq!(dismissed["state"], "dismissed");
    assert_eq!(dismissed["dismiss_note"], "cabling work on Friday");
    let until = dismissed["dismissed_until"].as_i64().unwrap();
    assert!(until > now_ms() + 6 * 86_400_000);
    // It stays dismissed over a scan that still finds it.
    scan(app, json!({})).await;
    assert_eq!(
        app.rpc("insights.get", json!({"id": id})).await.unwrap()["state"],
        "dismissed"
    );
    assert!(open_subjects(app, "duplex_mismatch").await.is_empty());

    // Reopening brings it back.
    let reopened = app.rpc("insights.reopen", json!({"id": id})).await.unwrap();
    assert_eq!(reopened["state"], "open");
    assert_eq!(reopened["dismissed_until"], json!(null));
    assert_eq!(open_subjects(app, "duplex_mismatch").await.len(), 1);

    // Dismissed for good: no expiry at all.
    let forever = app
        .rpc("insights.dismiss", json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(forever["dismissed_until"], json!(null));
    assert_eq!(forever["state"], "dismissed");

    // A dismissal that has run out opens again on the next sighting.
    let mut expired = serde_json::from_value::<serde_json::Value>(forever).unwrap();
    expired["dismissed_until"] = json!(now_ms() - 1_000);
    // (Written back through the only door there is: dismiss with 0 days.)
    app.rpc("insights.dismiss", json!({"id": id, "days": 0}))
        .await
        .unwrap();
    scan(app, json!({})).await;
    assert_eq!(
        app.rpc("insights.get", json!({"id": id})).await.unwrap()["state"],
        "open"
    );
}

#[tokio::test]
async fn the_catalogue_and_the_coverage_report_say_what_was_not_checked() {
    let lab = mismatched(With::all()).await;
    let app = &lab.app;

    let checks = app
        .rpc("insights.checks", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    assert!(checks.len() > 20);
    let duplex = checks
        .iter()
        .find(|check| check["id"] == "duplex_mismatch")
        .expect("the catalogue lists duplex_mismatch");
    assert_eq!(duplex["category"], "physical");
    assert_eq!(duplex["default_severity"], "high");
    assert_eq!(duplex["enabled"], true);
    assert!(!duplex["needs"].as_array().unwrap().is_empty());
    assert!(duplex["description"].as_str().unwrap().contains("duplex"));
    assert!(
        duplex["not_evaluated"].as_str().unwrap().len() > 20,
        "every check says when it declines to answer"
    );

    // Before a scan there is no coverage at all, and that is said plainly.
    assert_eq!(
        app.rpc("insights.coverage", json!({})).await.unwrap(),
        json!(null)
    );

    scan(app, json!({})).await;
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    assert_eq!(coverage["devices"], 2);
    assert_eq!(coverage["link_source"], "topology");
    let per_check = coverage["checks"].as_array().unwrap();
    assert_eq!(per_check.len(), checks.len());

    let duplex = per_check
        .iter()
        .find(|check| check["check"] == "duplex_mismatch")
        .unwrap();
    assert_eq!(duplex["findings"], 1);
    assert_eq!(duplex["evaluated"], 2);
    assert_eq!(duplex["skipped"], 0);

    // A check with no data to work with reports every device as skipped, with
    // the reason — never as "nothing found".
    let errors = per_check
        .iter()
        .find(|check| check["check"] == "interface_errors")
        .unwrap();
    assert_eq!(errors["findings"], 0);
    assert_eq!(errors["evaluated"], 0);
    assert_eq!(errors["skipped"], 2);
    let reason = errors["reasons"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("one collection"), "{reason}");
    assert_eq!(errors["reasons"][0]["devices"], 2);
}

#[tokio::test]
async fn links_come_from_the_topology_feature_when_it_is_there() {
    // The graph is authoritative: with it saying the ports are cabled the
    // other way round, the mismatch is not between these two ports.
    let lab = mismatched(With::all()).await;
    let (app, one, two) = (&lab.app, lab.id("SW1"), lab.id("SW2"));
    *app.state::<common::Graph>().0.lock() = json!({
        "nodes": [
            {"id": "n1", "device_id": one, "name": "SW1"},
            {"id": "n2", "device_id": two, "name": "SW2"},
        ],
        "links": [{
            "a": {"node": "n1", "interface": "GigabitEthernet0/9"},
            "b": {"node": "n2", "interface": "GigabitEthernet0/9"},
            "kind": "lldp", "confidence": "confirmed"
        }]
    });
    scan(app, json!({})).await;
    assert!(open_subjects(app, "duplex_mismatch").await.is_empty());
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    assert_eq!(coverage["link_source"], "topology");
    assert_eq!(coverage["links"], 1);

    // Without the feature, links are derived from the collected neighbours.
    let lab = mismatched(With::default()).await;
    let app = &lab.app;
    scan(app, json!({})).await;
    assert_eq!(open_subjects(app, "duplex_mismatch").await.len(), 1);
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    assert_eq!(coverage["link_source"], "neighbors");
}

#[tokio::test]
async fn a_fix_goes_to_the_change_pipeline_and_is_never_applied_here() {
    let lab = lab(&["SW1"], With::all()).await;
    let (app, id) = (&lab.app, lab.id("SW1"));
    // A telnet-enabled VTY line: a finding whose fix is exact.
    config(
        app.store(),
        &id,
        "running",
        "hostname SW1\nline vty 0 4\n transport input telnet ssh\n access-class 10 in\n",
    );
    scan(app, json!({})).await;
    let insight = app
        .rpc("insights.list", json!({"check": "telnet_enabled"}))
        .await
        .unwrap()["insights"][0]
        .clone();
    let insight_id = insight["id"].as_str().unwrap().to_string();
    assert_eq!(
        insight["suggestion"]["config_lines"],
        json!(["line vty 0 4", "transport input ssh"])
    );

    let fixed = app
        .rpc("insights.fix", json!({"id": insight_id}))
        .await
        .unwrap();
    assert_eq!(fixed["change_id"], "chg-1");
    let changes = app.state::<common::Recorder>().changes.lock().clone();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["origin"], "user");
    assert_eq!(changes[0]["targets"][0]["device_id"], id);
    assert_eq!(
        changes[0]["targets"][0]["intent"],
        json!({"type": "lines", "lines": ["line vty 0 4", "transport input ssh"]})
    );
    assert!(
        changes[0]["title"].as_str().unwrap().contains("SW1"),
        "{}",
        changes[0]["title"]
    );
    // The device itself is untouched: nothing was sent to it.
    assert!(
        lab.fake("SW1")
            .seen()
            .iter()
            .all(|command| !command.contains("transport input")),
        "{:?}",
        lab.fake("SW1").seen()
    );

    // A finding with no configuration fix says so rather than inventing one.
    let no_fix = app
        .rpc("insights.list", json!({"check": "no_syslog_host"}))
        .await
        .unwrap()["insights"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        app.rpc("insights.fix", json!({"id": no_fix}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[tokio::test]
async fn without_the_change_pipeline_a_fix_is_unavailable_not_applied() {
    let lab = lab(&["SW1"], With::default()).await;
    let (app, id) = (&lab.app, lab.id("SW1"));
    config(
        app.store(),
        &id,
        "running",
        "hostname SW1\nline vty 0 4\n transport input telnet\n",
    );
    scan(app, json!({})).await;
    let insight_id = app
        .rpc("insights.list", json!({"check": "telnet_enabled"}))
        .await
        .unwrap()["insights"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        app.rpc("insights.fix", json!({"id": insight_id}))
            .await
            .unwrap_err()
            .code,
        "unavailable"
    );
}

#[tokio::test]
async fn serious_findings_are_raised_as_alerts_once() {
    let lab = mismatched(With::all()).await;
    let app = &lab.app;
    scan(app, json!({})).await;
    let raised = app.state::<common::Recorder>().alerts.lock().clone();
    assert_eq!(raised.len(), 1);
    let alert = &raised[0];
    assert_eq!(alert["severity"], "high");
    assert_eq!(alert["instance"], "GigabitEthernet0/1");
    assert_eq!(
        alert["dedup_key"],
        app.rpc("insights.list", json!({"check": "duplex_mismatch"}))
            .await
            .unwrap()["insights"][0]["id"],
        "the insight id is the dedup key, so one problem is one alert"
    );

    // Seeing it again does not raise it again.
    scan(app, json!({})).await;
    assert_eq!(app.state::<common::Recorder>().alerts.lock().len(), 1);
}

#[tokio::test]
async fn settings_switch_checks_off_and_move_the_thresholds() {
    let lab = mismatched(With::all()).await;
    let app = &lab.app;
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"enabled_checks": {"duplex_mismatch": false}}}),
    )
    .await
    .unwrap();
    scan(app, json!({})).await;
    assert!(open_subjects(app, "duplex_mismatch").await.is_empty());
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    let duplex = coverage["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["check"] == "duplex_mismatch")
        .unwrap();
    assert_eq!(duplex["enabled"], false);
    assert_eq!(duplex["reasons"][0]["reason"], "the check is switched off");
    assert_eq!(
        app.rpc("insights.checks", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["id"] == "duplex_mismatch")
            .unwrap()["enabled"],
        false
    );

    // Asking for a check by name runs it even so: the operator is explicit.
    scan(app, json!({"checks": ["duplex_mismatch"]})).await;
    assert_eq!(open_subjects(app, "duplex_mismatch").await.len(), 1);

    // Lab devices can be left out of the lists altogether.
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"include_lab": false}}),
    )
    .await
    .unwrap();
    assert!(all_open(app).await.is_empty());
    let with_lab = app
        .rpc("insights.list", json!({"include_lab": true}))
        .await
        .unwrap();
    assert!(!with_lab["insights"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn between_two_scans_the_coverage_counts_what_the_list_shows() {
    let lab = mismatched(With::all()).await;
    let app = &lab.app;
    let duplex = async || {
        let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
        coverage["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["check"] == "duplex_mismatch")
            .unwrap()
            .clone()
    };
    scan(app, json!({})).await;
    assert_eq!(duplex().await["findings"], 1);

    // Its finding ends with the switch, before any scan. A row that went on
    // counting it would contradict the list beside it, and one that only
    // stopped counting would read as "clear".
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"enabled_checks": {"duplex_mismatch": false}}}),
    )
    .await
    .unwrap();
    for _ in 0..250 {
        if duplex().await["enabled"] == false {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let row = duplex().await;
    assert_eq!(row["enabled"], false, "{row}");
    assert_eq!(row["reasons"][0]["reason"], "the check is switched off");
    assert_eq!(row["findings"], 0);
    assert!(open_subjects(app, "duplex_mismatch").await.is_empty());
}

#[tokio::test]
async fn a_scan_of_one_check_leaves_what_the_others_last_said_and_calls_none_of_them_switched_off()
{
    let lab = mismatched(With::all()).await;
    let app = &lab.app;
    let row = |coverage: &serde_json::Value, check: &str| {
        coverage["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["check"] == check)
            .unwrap_or_else(|| panic!("no coverage for {check}"))
            .clone()
    };

    // The first scan ever is one of a single check: nothing has run the
    // others, and that is what their coverage says — not that they are off.
    scan(app, json!({"checks": ["telnet_enabled"]})).await;
    let first = app.rpc("insights.coverage", json!({})).await.unwrap();
    let duplex = row(&first, "duplex_mismatch");
    println!("insights.coverage (first scan, one check) → duplex_mismatch: {duplex}");
    assert_eq!(duplex["enabled"], true, "{duplex}");
    assert_eq!(duplex["evaluated"], 0);
    assert_eq!(duplex["skipped"], 2);
    let reason = duplex["reasons"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("not part of this scan"), "{reason}");

    scan(app, json!({})).await;
    let full = app.rpc("insights.coverage", json!({})).await.unwrap();
    let duplex = row(&full, "duplex_mismatch");
    assert_eq!(
        (duplex["evaluated"].clone(), duplex["findings"].clone()),
        (json!(2), json!(1))
    );

    // "Run just this check" from the screen, over everything. A scan is
    // stamped to the millisecond: without the pause the two could share one
    // and the stamps would prove nothing.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    scan(app, json!({"checks": ["telnet_enabled"]})).await;
    let limited = app.rpc("insights.coverage", json!({})).await.unwrap();
    for check in limited["checks"].as_array().unwrap() {
        assert_eq!(check["enabled"], true, "nothing was switched off: {check}");
    }
    assert_eq!(
        row(&limited, "duplex_mismatch"),
        duplex,
        "what duplex_mismatch said last, when it last ran"
    );
    assert_eq!(
        row(&limited, "duplex_mismatch")["scanned_at"],
        full["scanned_at"]
    );
    assert_eq!(
        row(&limited, "telnet_enabled")["scanned_at"],
        limited["scanned_at"]
    );
    assert_ne!(full["scanned_at"], limited["scanned_at"]);

    // A check that is switched off is still said to be, whichever scan ran.
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"enabled_checks": {"duplex_mismatch": false}}}),
    )
    .await
    .unwrap();
    scan(app, json!({"checks": ["telnet_enabled"]})).await;
    let off = row(
        &app.rpc("insights.coverage", json!({})).await.unwrap(),
        "duplex_mismatch",
    );
    assert_eq!(off["enabled"], false);
    assert_eq!(off["reasons"][0]["reason"], "the check is switched off");

    // Switched back on, and not run since. What it said while it was off is
    // about a setting that has changed, so that row is not the one kept:
    // nothing has run the check since, and that is what its row says.
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"enabled_checks": {"duplex_mismatch": true}}}),
    )
    .await
    .unwrap();
    scan(app, json!({"checks": ["telnet_enabled"]})).await;
    let back = row(
        &app.rpc("insights.coverage", json!({})).await.unwrap(),
        "duplex_mismatch",
    );
    println!("insights.coverage (switched back on, not run since) → duplex_mismatch: {back}");
    assert_eq!(back["enabled"], true, "it is on: {back}");
    assert_eq!(back["evaluated"], 0, "{back}");
    let reason = back["reasons"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("not part of this scan"), "{reason}");
}

/// After most collections the watcher scans one device. What the screen says
/// of the network is still what every device was last found to be.
#[tokio::test]
async fn a_scan_of_one_device_does_not_make_the_last_full_scan_look_small() {
    let lab = mismatched(With::all()).await;
    let (app, one, two) = (&lab.app, lab.id("SW1"), lab.id("SW2"));
    let coverage = || async { app.rpc("insights.coverage", json!({})).await.unwrap() };
    let row = |coverage: &serde_json::Value, check: &str| {
        let rows = coverage["checks"].as_array().unwrap();
        rows.iter()
            .find(|row| row["check"] == check)
            .unwrap()
            .clone()
    };
    scan(app, json!({})).await;
    let full = coverage().await;
    assert_eq!((&full["devices"], &full["scanned"]), (&json!(2), &json!(2)));
    assert_eq!(full["full_at"], full["scanned_at"]);
    assert_eq!(row(&full, "telnet_enabled")["evaluated"], 2);

    // SW2 lost its configuration, and SW1 is the one that was collected.
    app.store()
        .with(|conn| conn.execute("DELETE FROM configs WHERE device_id = ?1", [&two]))
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let result = scan(app, json!({"device_ids": [one]})).await;
    assert_eq!(result["devices"], 1, "the job says what it did");
    let after = coverage().await;
    assert_eq!(after["devices"], 2, "and the coverage what is known");
    assert_eq!(after["scanned"], 1);
    assert_eq!(after["full_at"], full["full_at"]);
    assert_eq!(after["oldest_at"], full["scanned_at"], "SW2's");
    assert!(after["scanned_at"].as_i64() > full["scanned_at"].as_i64());
    for check in full["checks"].as_array().unwrap() {
        let id = check["check"].as_str().unwrap();
        let now = row(&after, id);
        for what in ["evaluated", "skipped", "reasons", "findings"] {
            assert_eq!(now[what], check[what], "{id}: {what}");
        }
    }

    // Asked about SW2 itself, its answers are the ones replaced.
    scan(app, json!({"device_ids": [two]})).await;
    let telnet = row(&coverage().await, "telnet_enabled");
    assert_eq!(
        (&telnet["evaluated"], &telnet["skipped"]),
        (&json!(1), &json!(1))
    );

    // A device nobody has looked at is not one with nothing wrong, and not
    // one fewer.
    let three = app
        .rpc(
            "devices.create",
            json!({"name": "SW3", "profile": "test_ios", "address": "10.0.0.3"}),
        )
        .await
        .unwrap();
    scan(app, json!({"device_ids": [one]})).await;
    let grown = coverage().await;
    assert_eq!(grown["devices"], 3);
    let telnet = row(&grown, "telnet_enabled");
    assert_eq!(telnet["skipped"], 2);
    assert!(
        telnet["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["reason"] == "no scan has looked at the device yet"),
        "{telnet}"
    );

    // And one that was deleted is not counted on.
    app.rpc("devices.delete", json!({"ids": [three["id"]]}))
        .await
        .unwrap();
    scan(app, json!({"device_ids": [one]})).await;
    assert_eq!(coverage().await["devices"], 2);
}

#[tokio::test]
async fn a_coverage_stored_before_its_rows_carried_a_time_dates_them_by_the_scan_it_was() {
    let lab = lab(&["SW1", "SW2"], With::default()).await;
    let app = &lab.app;
    // What an earlier version kept: the scan's time on the coverage, none on
    // its rows, and no settings problems.
    let then = now_ms() - 3_600_000;
    let row = |check: &str| {
        json!({
            "check": check, "title": check, "category": "physical", "enabled": true,
            "evaluated": 2, "skipped": 0, "findings": 0, "reasons": []
        })
    };
    app.store()
        .kv_set(
            "insights.coverage",
            &json!({
                "scanned_at": then, "devices": 2, "link_source": "neighbors", "links": 1,
                "checks": [row("duplex_mismatch"), row("telnet_enabled")],
                "missing_sources": [], "took_ms": 12
            }),
        )
        .unwrap();

    let stored = app.rpc("insights.coverage", json!({})).await.unwrap();
    println!("insights.coverage (kept by an earlier version) → {stored}");
    for row in stored["checks"].as_array().unwrap() {
        assert_eq!(row["scanned_at"], then, "not the epoch: {row}");
    }
    assert_eq!(stored["settings_problems"], json!([]));

    // Kept by a scan of another check, the row still says when it is from.
    scan(app, json!({"checks": ["telnet_enabled"]})).await;
    let limited = app.rpc("insights.coverage", json!({})).await.unwrap();
    let duplex = limited["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["check"] == "duplex_mismatch")
        .unwrap()
        .clone();
    assert_eq!(duplex["scanned_at"], then, "{duplex}");
    assert_eq!(duplex["evaluated"], 2, "{duplex}");
}

#[tokio::test]
async fn a_scan_can_be_narrowed_to_one_device() {
    let lab = mismatched(With::default()).await;
    let (app, two) = (&lab.app, lab.id("SW2"));
    let result = scan(app, json!({"device_ids": [two]})).await;
    assert_eq!(result["devices"], 1);
    // The link is still judged — the far end's data is context — and the
    // finding is filed against the half-duplex end.
    assert_eq!(
        open_subjects(app, "duplex_mismatch").await,
        ["SW1:GigabitEthernet0/1"]
    );

    assert_eq!(
        app.rpc("insights.scan", json!({"id": "no-such-device"}))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
}

#[tokio::test]
async fn deleting_a_device_forgets_its_findings() {
    let lab = mismatched(With::default()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));
    scan(app, json!({})).await;
    assert_eq!(all_open(app).await.len(), 1);

    app.rpc("devices.delete", json!({"ids": [one]}))
        .await
        .unwrap();
    // The watcher does the forgetting; give it the turn it needs. The budget
    // is a ceiling on a watcher that never ran, not an estimate of how long
    // it takes: the loop leaves the moment the findings are gone, so making
    // it generous costs a passing run nothing and spares a busy one.
    for _ in 0..250 {
        if all_open(app).await.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(
        all_open(app).await.is_empty(),
        "the findings of a deleted device were never forgotten"
    );
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    for row in coverage["checks"].as_array().unwrap() {
        assert_eq!(row["findings"], 0, "the list has none: {row}");
    }
}

#[tokio::test]
async fn lists_page_with_a_cursor() {
    let lab = lab(&["SW1"], With::default()).await;
    let (app, id) = (&lab.app, lab.id("SW1"));
    // A configuration with several things wrong gives several findings.
    config(
        app.store(),
        &id,
        "running",
        "hostname SW1\nip http server\nsnmp-server community public RO\nenable password 7 104B\n\
         line vty 0 4\n transport input telnet\n",
    );
    scan(app, json!({})).await;
    let total = all_open(app).await.len();
    assert!(total >= 5, "{total}");

    let first = app.rpc("insights.list", json!({"limit": 2})).await.unwrap();
    assert_eq!(first["insights"].as_array().unwrap().len(), 2);
    let cursor = first["next_cursor"].as_str().expect("a cursor").to_string();
    // The counts are of everything that matches, not of the page.
    let counted: u64 = first["counts"]["by_severity"]
        .as_object()
        .unwrap()
        .values()
        .map(|count| count.as_u64().unwrap_or(0))
        .sum();
    assert_eq!(counted as usize, total);

    let second = app
        .rpc("insights.list", json!({"limit": 500, "cursor": cursor}))
        .await
        .unwrap();
    assert_eq!(second["insights"].as_array().unwrap().len(), total - 2);
    assert_eq!(second["next_cursor"], json!(null));
    assert_eq!(
        app.rpc("insights.list", json!({"cursor": "nonsense"}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn collections_and_configuration_changes_start_a_debounced_scan() {
    let lab = mismatched(With::default()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    // Shorten the debounce so the test does not have to wait out the default.
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"auto_scan_delay_ms": 50}}),
    )
    .await
    .unwrap();

    // Nothing has been scanned yet: the collections that built the fixture
    // happened before the debounce was shortened, but even so, a scan is not
    // synchronous with a collection.
    assert!(all_open(app).await.is_empty());

    // Collecting from a device publishes `collect.updated`; the watcher waits
    // for the debounce to pass and then scans by itself.
    collected(
        app,
        &one,
        Kind::Facts,
        vec![json!({"hostname": "SW1", "model": "WS-C2960-24TT-L", "os_version": "15.2(4)E10"})],
    );
    let mut found = Vec::new();
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        found = all_open(app).await;
        if !found.is_empty() {
            break;
        }
    }
    assert_eq!(
        found.len(),
        1,
        "the automatic scan found the mismatch without anybody asking: {found:?}"
    );
    assert!(
        app.rpc("insights.coverage", json!({})).await.unwrap()["scanned_at"]
            .as_i64()
            .is_some()
    );
}

/// An event names one device. Until one scan has covered all of them there
/// are devices nobody has looked at, which no event need ever name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_first_scan_after_an_event_covers_every_device_and_the_next_only_its_own() {
    let lab = common::lab(&["SW1", "SW2"], With::default()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"auto_scan_delay_ms": 20}}),
    )
    .await
    .unwrap();
    // A budget for a scan that never comes, and not a wait.
    let scanned = async |not: Option<i64>| {
        for _ in 0..500 {
            let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
            if coverage["scanned_at"].as_i64() != not {
                return coverage;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("no scan followed the collection");
    };
    let facts = || vec![json!({"hostname": "SW1", "model": "WS-C2960-24TT-L"})];

    collected(app, &one, Kind::Facts, facts());
    let first = scanned(None).await;
    assert_eq!(
        (&first["scanned"], &first["devices"]),
        (&json!(2), &json!(2))
    );
    collected(app, &one, Kind::Facts, facts());
    let next = scanned(first["scanned_at"].as_i64()).await;
    assert_eq!((&next["scanned"], &next["devices"]), (&json!(1), &json!(2)));
    assert_eq!(next["full_at"], first["full_at"]);
}

/// A monitored network collects something every second. The scan waited for a
/// pause, and there was none.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_steady_stream_of_readings_does_not_starve_the_scan() {
    let lab = mismatched(With::default()).await;
    let (app, one) = (lab.app.clone(), lab.id("SW1"));
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"auto_scan_delay_ms": 400}}),
    )
    .await
    .unwrap();

    // Never as much as the delay without an event, for as long as it takes.
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stream = {
        let (app, stop) = (app.clone(), stop.clone());
        tokio::spawn(async move {
            let mut longest = std::time::Duration::ZERO;
            let mut last = std::time::Instant::now();
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                app.publish(
                    "collect.updated",
                    &json!({"device_id": one, "kinds": ["interfaces"]}),
                );
                longest = longest.max(last.elapsed());
                last = std::time::Instant::now();
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            longest
        })
    };
    // Twelve delays is the patience: five seconds here, and a minute at most.
    let mut found = Vec::new();
    for _ in 0..600 {
        found = all_open(&app).await;
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let pause = stream.await.unwrap();
    assert!(!found.is_empty(), "no scan in half a minute of events");
    println!("the longest pause between two events was {pause:?}");
}

/// What the configuration feature knows and the store does not: which two
/// versions one backup read, and when a text that did not change was read
/// last.
#[tokio::test]
async fn backups_are_judged_by_what_the_configuration_feature_says_of_them() {
    let mut builder = common::builder(With::default());
    common::stub(&mut builder, "config.devices");
    common::stub(&mut builder, "config.unsaved");
    let lab = nocturne_app::testing::lab(builder, &["SW1", "SW2"]).await;
    let (app, one, two) = (&lab.app, lab.id("SW1"), lab.id("SW2"));
    for id in [&one, &two] {
        config(app.store(), id, "running", &tidy("SW"));
        config(app.store(), id, "startup", "hostname SW\n");
    }
    // Both texts are forty days old; one of them was read again yesterday.
    let days = |ago: i64| now_ms() - ago * 86_400_000;
    app.store()
        .with(|conn| conn.execute("UPDATE configs SET taken_at = ?1", [days(40)]))
        .unwrap();
    let version = |id: &str, kind: &str| {
        let latest = app.store().config_latest(id, kind).unwrap();
        latest.expect("a version").id
    };
    common::answer(
        app,
        "config.devices",
        json!([
            {"device_id": one, "running": {"fetched_at": days(1)}},
            {"device_id": two, "running": {"fetched_at": days(40)}},
        ]),
    );
    common::answer(
        app,
        "config.unsaved",
        json!({
            "devices": [{
                "device_id": one, "fetched_at": days(1),
                "running_version_id": version(&one, "running"),
                "startup_version_id": version(&one, "startup"),
            }],
            "saved": 0,
            "not_comparable": [{"device_id": two, "reason": "the startup configuration was not read"}],
        }),
    );
    scan(app, json!({})).await;
    assert_eq!(
        open_subjects(app, "no_recent_backup").await,
        ["SW2:running-config"]
    );
    assert_eq!(
        open_subjects(app, "unsaved_config").await,
        ["SW1:running-config"],
        "nobody knows it of SW2"
    );
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    let rows = coverage["checks"].as_array().unwrap();
    let unsaved = rows.iter().find(|row| row["check"] == "unsaved_config");
    assert_eq!(unsaved.unwrap()["skipped"], 1);
}

/// A type without a command that prints a configuration: a simulated PC.
#[tokio::test]
async fn a_simulated_pc_is_not_asked_for_a_backup() {
    let mut builder = common::builder(With::default());
    nocturne_app::profiles::register(
        &mut builder,
        "id: test_host\nname: A host\nvendor: test\ncli:\n  prompt: '^\\S+\\$ $'\n",
    );
    let app = builder.build();
    for (name, profile) in [("PC1", "test_host"), ("SW1", "cisco_ios")] {
        app.rpc(
            "devices.create",
            json!({"name": name, "profile": profile, "address": "192.0.2.1"}),
        )
        .await
        .unwrap();
    }
    scan(&app, json!({})).await;
    assert_eq!(
        open_subjects(&app, "no_recent_backup").await,
        ["SW1:running-config"]
    );
    let coverage = app.rpc("insights.coverage", json!({})).await.unwrap();
    let rows = coverage["checks"].as_array().unwrap();
    let backup = rows.iter().find(|row| row["check"] == "no_recent_backup");
    let reasons = backup.unwrap()["reasons"].to_string();
    assert!(
        reasons.contains("no command that prints a configuration"),
        "{reasons}"
    );
}
