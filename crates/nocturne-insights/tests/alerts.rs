//! An alert about a finding is a state, and this feature keeps it.
//!
//! The monitor is a stub that counts alerts the way the real one does
//! (`common::Board`); the whole way with the real monitor is tested in the
//! suite.

mod common;

use std::time::Duration;

use common::{
    Board, Recorder, With, builder_at, collected, config, duplex, lab, mismatched, read_again,
    scan, tidy,
};
use nocturne_app::{App, AppConfig};
use nocturne_drivers::model::Kind;
use serde_json::{Value, json};

async fn setting(app: &App, value: Value) {
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": value}),
    )
    .await
    .expect("the setting is accepted");
}

/// [`mismatched`], scanned by hand only: these tests count scans.
async fn quiet(with: With) -> nocturne_app::testing::Lab {
    let lab = mismatched(with).await;
    setting(&lab.app, json!({"auto_scan": false})).await;
    lab
}

fn open(app: &App) -> Vec<String> {
    app.state::<Board>().open()
}

fn raises(app: &App) -> usize {
    app.state::<Recorder>().alerts.lock().len()
}

fn refuse(app: &App, methods: &[&'static str]) {
    *app.state::<Board>().refuses.lock() = methods.to_vec();
}

/// The finding of `check`, in whatever state it is.
async fn finding(app: &App, check: &str) -> Value {
    let listed = app
        .rpc(
            "insights.list",
            json!({"check": check, "state": "any", "include_lab": true}),
        )
        .await
        .expect("list");
    let found = listed["insights"].as_array().expect("insights");
    assert_eq!(found.len(), 1, "{found:#?}");
    found[0].clone()
}

/// What was said when the alert of the one finding of `check` ended.
async fn why(app: &App, check: &str) -> Vec<String> {
    let finding = finding(app, check).await;
    app.state::<Board>()
        .ended(finding["id"].as_str().expect("an id"))
}

/// Wait for what the watcher does with an event. The budget is a ceiling on
/// a watcher that never ran: the loop leaves as soon as the answer is there.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never happened: {what}");
}

#[tokio::test]
async fn an_alert_about_a_finding_ends_with_it() {
    let lab = quiet(With::all()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));
    scan(app, json!({})).await;
    assert_eq!(open(app).len(), 1);
    assert!(open(app)[0].contains("SW1"), "{:?}", open(app));

    // Repaired. One clean reading could be a bad one, however often it is
    // scanned; two are the end of the finding, and of the alert with it.
    duplex(app, &one, "a-full");
    for _ in 0..3 {
        scan(app, json!({})).await;
        assert_eq!(open(app).len(), 1);
    }
    read_again(app).await;
    scan(app, json!({})).await;
    assert_eq!(open(app), [] as [&str; 0]);
    let over = finding(app, "duplex_mismatch").await;
    assert_eq!(over["state"], "resolved");
    assert_eq!(
        over["ended"],
        "two readings in a row did not show it any more"
    );
    assert_eq!(
        why(app, "duplex_mismatch").await,
        ["The finding is over: two readings in a row did not show it any more."]
    );
    // And nothing is said about it again.
    scan(app, json!({})).await;
    assert_eq!(why(app, "duplex_mismatch").await.len(), 1);

    // It comes back: news, so a new alert.
    duplex(app, &one, "half");
    scan(app, json!({})).await;
    assert_eq!((open(app).len(), raises(app)), (1, 2));
    assert_eq!(finding(app, "duplex_mismatch").await["ended"], Value::Null);
}

#[tokio::test]
async fn an_alert_resolved_by_hand_is_not_raised_again_by_the_same_finding() {
    let lab = quiet(With::all()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));
    scan(app, json!({})).await;
    app.state::<Board>().resolve_by_hand();
    for _ in 0..3 {
        scan(app, json!({})).await;
    }
    assert_eq!((open(app).len(), raises(app)), (0, 1));

    // The finding ends, which there is nothing left to end for, and begins
    // again: that is another problem than the one somebody waved away.
    duplex(app, &one, "a-full");
    scan(app, json!({})).await;
    read_again(app).await;
    scan(app, json!({})).await;
    assert_eq!(why(app, "duplex_mismatch").await, ["by hand"]);
    duplex(app, &one, "half");
    scan(app, json!({})).await;
    assert_eq!((open(app).len(), raises(app)), (1, 2));
}

#[tokio::test]
async fn a_dismissed_finding_has_no_alert_until_it_is_open_again() {
    let lab = quiet(With::all()).await;
    let app = &lab.app;
    scan(app, json!({})).await;
    let id = finding(app, "duplex_mismatch").await["id"].clone();

    app.rpc(
        "insights.dismiss",
        json!({"id": id, "note": "an old printer server"}),
    )
    .await
    .unwrap();
    assert_eq!(open(app), [] as [&str; 0], "at once, and not at some scan");
    assert_eq!(
        why(app, "duplex_mismatch").await,
        ["The finding was dismissed for good: an old printer server"]
    );
    scan(app, json!({})).await;
    assert_eq!(raises(app), 1);

    // Reopened by a person.
    app.rpc("insights.reopen", json!({"id": id})).await.unwrap();
    assert_eq!((open(app).len(), raises(app)), (1, 2));

    // Dismissed for a time that runs out.
    app.rpc("insights.dismiss", json!({"id": id, "days": 0}))
        .await
        .unwrap();
    assert!(open(app).is_empty());
    let said = why(app, "duplex_mismatch").await;
    assert!(
        said[1].starts_with("The finding was dismissed until 20") && said[1].ends_with(" UTC."),
        "{said:?}"
    );
    scan(app, json!({})).await;
    assert_eq!((open(app).len(), raises(app)), (1, 3));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_check_that_is_switched_off_takes_its_alerts_with_it() {
    let lab = quiet(With::all()).await;
    let app = &lab.app;
    scan(app, json!({})).await;
    setting(app, json!({"enabled_checks": {"duplex_mismatch": false}})).await;
    until("the alert of a check that is off ends", || {
        open(app).is_empty()
    })
    .await;
    let over = finding(app, "duplex_mismatch").await;
    assert_eq!(over["state"], "resolved", "nobody is going to look again");
    assert_eq!(
        why(app, "duplex_mismatch").await,
        [format!(
            "The finding is over: {}.",
            over["ended"].as_str().expect("a reason")
        )]
    );
    assert!(over["ended"].as_str().unwrap().contains("switched off"));

    // Run by name it is a question somebody asked, and not an alert.
    scan(app, json!({"checks": ["duplex_mismatch"]})).await;
    assert_eq!(finding(app, "duplex_mismatch").await["state"], "open");
    scan(app, json!({})).await;
    assert_eq!(
        finding(app, "duplex_mismatch").await["state"],
        "open",
        "and the answer is there to read for more than one scan"
    );
    assert_eq!((open(app).len(), raises(app)), (0, 1));

    // On again, it is found again.
    setting(app, json!({"enabled_checks": {"duplex_mismatch": true}})).await;
    until("the alert of a check that is on again", || {
        open(app).len() == 1
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_level_alerts_start_at_is_a_decision_about_the_findings_there_are() {
    let lab = quiet(With::all()).await;
    let app = &lab.app;
    scan(app, json!({})).await;

    setting(app, json!({"raise_alerts_from": "critical"})).await;
    until("the alert below the level ends", || open(app).is_empty()).await;
    assert_eq!(finding(app, "duplex_mismatch").await["state"], "open");
    assert_eq!(
        why(app, "duplex_mismatch").await,
        ["Findings raise an alert from critical up now, and this one is high."]
    );

    // Lowered: what is open now matters enough, without a scan.
    setting(app, json!({"raise_alerts_from": "medium"})).await;
    until("the alert above the new level", || open(app).len() == 1).await;
    assert_eq!(raises(app), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn leaving_labs_out_ends_the_alerts_about_them() {
    let lab = quiet(With::all()).await;
    let app = &lab.app;
    scan(app, json!({})).await;
    assert_eq!(open(app).len(), 1);
    setting(app, json!({"include_lab": false})).await;
    until("the alert about a simulated device ends", || {
        open(app).is_empty()
    })
    .await;
    assert_eq!(
        why(app, "duplex_mismatch").await,
        ["Simulated devices are left out of the findings now."]
    );
}

/// SW1 and SW2 with one address, and both configurations to say that it is
/// not on purpose.
async fn clashing() -> nocturne_app::testing::Lab {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    setting(&lab.app, json!({"auto_scan": false})).await;
    for name in ["SW1", "SW2"] {
        let id = lab.id(name);
        address(&lab.app, &id, "10.0.0.1");
        config(lab.app.store(), &id, "running", &tidy(name));
    }
    lab
}

fn address(app: &App, id: &str, address: &str) {
    collected(
        app,
        id,
        Kind::Interfaces,
        vec![json!({
            "name": "Vlan10", "admin_up": true, "oper_up": true,
            "ipv4": [format!("{address}/24")]
        })],
    );
}

#[tokio::test]
async fn a_finding_that_became_less_severe_keeps_its_alert_for_one_more_reading() {
    let lab = clashing().await;
    let (app, two) = (&lab.app, lab.id("SW2"));
    scan(app, json!({})).await;
    assert_eq!(finding(app, "duplicate_ip").await["severity"], "critical");
    assert_eq!(open(app).len(), 1);

    let forget = || {
        app.store()
            .with(|conn| conn.execute("DELETE FROM configs WHERE device_id = ?1", [&two]))
            .expect("the configuration is gone");
    };
    // Without the configuration of one of them nobody can tell a clash from
    // a redundancy group: less severe, for one reading. Then it is back.
    forget();
    scan(app, json!({})).await;
    assert_eq!(finding(app, "duplicate_ip").await["severity"], "medium");
    assert_eq!(open(app).len(), 1);
    config(app.store(), &two, "running", &tidy("SW2"));
    scan(app, json!({})).await;
    forget();
    read_again(app).await;
    scan(app, json!({})).await;
    assert_eq!(open(app).len(), 1, "never twice in a row");
    // Every collection starts a scan, and so does a line in the log. What the
    // devices said is no truer for being looked at again.
    for _ in 0..3 {
        scan(app, json!({})).await;
        assert_eq!(open(app).len(), 1, "the same reading, scanned again");
    }
    // A scan of other checks has not looked at it.
    read_again(app).await;
    scan(app, json!({"checks": ["duplex_mismatch"]})).await;
    assert_eq!(open(app).len(), 1);

    scan(app, json!({})).await;
    assert_eq!((open(app).len(), raises(app)), (0, 1));
    assert_eq!(
        why(app, "duplicate_ip").await,
        ["The finding is medium now, and an alert is raised from high up."]
    );
}

/// Whether there is a backup is about now, and no document has to be read
/// again before a second look counts.
#[tokio::test]
async fn one_that_no_reading_decides_keeps_its_alert_for_one_more_scan() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    setting(
        app,
        json!({"auto_scan": false, "raise_alerts_from": "medium"}),
    )
    .await;
    scan(app, json!({})).await;
    assert_eq!(finding(app, "no_recent_backup").await["severity"], "medium");
    assert_eq!(open(app).len(), 1);

    // There is one after all, and it is old.
    config(app.store(), &lab.id("SW1"), "running", &tidy("SW1"));
    app.store()
        .with(|conn| conn.execute("UPDATE configs SET taken_at = 1", []))
        .expect("the backup is old");
    scan(app, json!({})).await;
    assert_eq!(finding(app, "no_recent_backup").await["severity"], "low");
    assert!(why(app, "no_recent_backup").await.is_empty());
    scan(app, json!({})).await;
    assert_eq!(
        why(app, "no_recent_backup").await,
        ["The finding is low now, and an alert is raised from medium up."]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_alerts_of_a_deleted_device_end_and_so_do_those_it_was_the_other_end_of() {
    for gone in ["SW1", "SW2"] {
        let lab = quiet(With::all()).await;
        let (app, id) = (&lab.app, lab.id(gone));
        scan(app, json!({})).await;
        let held = finding(app, "duplex_mismatch").await;
        assert_eq!(held["device"], "SW1", "the half-duplex end has the finding");
        app.rpc("devices.delete", json!({"ids": [id]}))
            .await
            .unwrap();
        until("the alert about a deleted device ends", || {
            open(app).is_empty()
        })
        .await;
        let said = app.state::<Board>().ended(held["id"].as_str().unwrap());
        if gone == "SW1" {
            assert_eq!(
                said,
                ["The device it was about is not in the inventory any more."]
            );
        } else {
            assert_eq!(
                said,
                ["The finding is over: SW2 is not in the inventory any more."]
            );
            assert_eq!(
                finding(app, "duplex_mismatch").await["state"],
                "resolved",
                "SW1 is there, and its history with it"
            );
        }
    }
}

#[tokio::test]
async fn a_raise_or_a_clear_that_fails_is_tried_again_at_the_next_scan() {
    let lab = quiet(With::all()).await;
    let (app, one) = (&lab.app, lab.id("SW1"));
    refuse(app, &["alerts.raise"]);
    scan(app, json!({})).await;
    assert!(open(app).is_empty());
    refuse(app, &["alerts.clear"]);
    scan(app, json!({})).await;
    assert_eq!(open(app).len(), 1, "raised late, and not never");

    duplex(app, &one, "a-full");
    for _ in 0..3 {
        scan(app, json!({})).await;
        read_again(app).await;
    }
    assert_eq!(finding(app, "duplex_mismatch").await["state"], "resolved");
    assert_eq!(open(app).len(), 1);
    refuse(app, &[]);
    scan(app, json!({})).await;
    assert!(open(app).is_empty(), "though this scan closed nothing");
}

#[tokio::test]
async fn alerts_left_by_an_older_version_end_at_the_first_scan() {
    let lab = quiet(With::all()).await;
    let app = &lab.app;
    let board = app.state::<Board>();
    // More than one page of them, among the alerts of others.
    for number in 0..1_300 {
        board.put(
            "insight: qos_class_dropping",
            None,
            &format!("old-{number}"),
        );
    }
    board.put("Unplanned restart", None, "a-restart");
    board.put("insight: about it", Some("rule-7"), "a-rule-of-somebody");
    board.put("insight: duplex_mismatch", None, "the-last");

    // The list cannot be read at first: nothing is guessed from that.
    refuse(app, &["alerts.list"]);
    scan(app, json!({})).await;
    assert_eq!(open(app).len(), 1_304);
    refuse(app, &[]);
    scan(app, json!({})).await;
    let left = open(app);
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left.contains(&"a-restart".to_string()));
    assert!(left.contains(&"a-rule-of-somebody".to_string()));
    assert_eq!(
        board.ended("old-1299"),
        ["The device it was about is not in the inventory any more."]
    );

    // Once a start. What turns up later is not of an older version.
    board.put("insight: duplex_mismatch", None, "somebody-elses");
    scan(app, json!({})).await;
    assert_eq!(open(app).len(), 4);
}

/// The pages are counted in rows received: one that ends while they are read
/// moves the others up, past the reader.
#[tokio::test]
async fn an_alert_that_ends_while_the_old_ones_are_read_hides_none_of_them() {
    let lab = quiet(With::all()).await;
    let app = &lab.app;
    let board = app.state::<Board>();
    for number in 0..700 {
        board.put("insight: duplex_mismatch", None, &format!("old-{number}"));
    }
    *board.resolved_while_read.lock() = vec!["old-3".into(), "old-4".into()];
    scan(app, json!({})).await;
    let left: Vec<String> = open(app)
        .into_iter()
        .filter(|name| name.starts_with("old-"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// An update: the findings are in the store, and there is no record of which
/// of them had an alert.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_update_raises_nothing_again_that_had_its_alert() {
    let dir = tempfile::tempdir().expect("a directory");
    // No map: the links are worked out from what the two switches report,
    // which is in the store like the rest.
    let with = With {
        alerts: true,
        ..With::default()
    };
    let start = || {
        let builder = builder_at(AppConfig::at(dir.path()), with);
        builder.build()
    };
    let (id, one) = {
        let lab = {
            let builder = builder_at(AppConfig::at(dir.path()), with);
            nocturne_app::testing::lab(builder, &["SW1", "SW2"]).await
        };
        setting(&lab.app, json!({"auto_scan": false})).await;
        common::mismatch(&lab);
        scan(&lab.app, json!({})).await;
        assert_eq!(raises(&lab.app), 1);
        let store = lab.app.store();
        store
            .with(|conn| conn.execute("DELETE FROM insight_alerts", []))
            .unwrap();
        store
            .kv_set("insights.alerts_taken_over", &false)
            .expect("as it was before");
        let id = finding(&lab.app, "duplex_mismatch").await["id"].clone();
        lab.app.shutdown();
        (id, lab.id("SW1"))
    };

    // Somebody had resolved the alert by hand: it is not in the list, and
    // the finding is older than this version.
    let app = start();
    scan(&app, json!({"checks": ["duplex_mismatch"]})).await;
    assert_eq!(finding(&app, "duplex_mismatch").await["state"], "open");
    assert_eq!(raises(&app), 0);
    app.shutdown();
    drop(app);

    // Started once more, with the alert open in the monitor, and repaired.
    let app = start();
    app.state::<Board>()
        .put("insight: duplex_mismatch", None, id.as_str().unwrap());
    duplex(&app, &one, "a-full");
    scan(&app, json!({})).await;
    assert_eq!(open(&app).len(), 1, "the finding is open, so the alert is");
    read_again(&app).await;
    scan(&app, json!({})).await;
    assert!(open(&app).is_empty());
    assert_eq!(raises(&app), 0);
    app.shutdown();
}

/// The store as a version left it that raised alerts and kept no list.
fn never_taken_over(app: &App) {
    for sql in [
        "DELETE FROM insight_alerts",
        "DELETE FROM kv WHERE key = 'insights.alerts_taken_over'",
    ] {
        app.store().with(|conn| conn.execute(sql, [])).unwrap();
    }
}

/// After an update, somebody decides about one finding before the first scan
/// has run. That compares the alerts with the findings too, and it must not
/// ring for all the others.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_decision_before_the_first_scan_after_an_update_raises_nothing_again() {
    let dir = tempfile::tempdir().expect("a directory");
    let with = With {
        alerts: true,
        ..With::default()
    };
    let builder = || builder_at(AppConfig::at(dir.path()), with);
    let dismissed = {
        let lab = nocturne_app::testing::lab(builder(), &["SW1", "SW2", "SW3"]).await;
        setting(
            &lab.app,
            json!({"auto_scan": false, "raise_alerts_from": "medium"}),
        )
        .await;
        common::mismatch(&lab);
        scan(&lab.app, json!({})).await;
        assert!(
            raises(&lab.app) >= 2,
            "the duplex, and SW3 without a backup"
        );
        never_taken_over(&lab.app);
        let id = finding(&lab.app, "no_recent_backup").await["id"].clone();
        lab.app.shutdown();
        id
    };

    // The alert about the duplex was resolved by hand, the other is open.
    let app = builder().build();
    // The start looks as well, and may be late or fail: the decision does not
    // count on it.
    until("the look at the start", || {
        app.store().kv_get("insights.alerts_taken_over").unwrap() == Some(true)
    })
    .await;
    never_taken_over(&app);
    let key = dismissed.as_str().unwrap();
    app.state::<Board>()
        .put("insight: no_recent_backup", None, key);
    app.rpc("insights.dismiss", json!({"id": dismissed}))
        .await
        .unwrap();
    assert_eq!(raises(&app), 0, "{:?}", open(&app));
    assert!(open(&app).is_empty(), "what was dismissed is silent");
    scan(&app, json!({})).await;
    assert_eq!(finding(&app, "duplex_mismatch").await["state"], "open");
    assert_eq!(raises(&app), 0);
    app.shutdown();
}

#[tokio::test]
async fn a_monitor_that_can_only_raise_is_enough_for_the_scans() {
    let mut builder = common::builder(With::default());
    builder
        .router
        .add("alerts.raise", |app: App, params: Value| async move {
            app.state::<Recorder>().alerts.lock().push(params);
            Ok(json!({"state": "firing"}))
        });
    let lab = nocturne_app::testing::lab(builder, &["SW1", "SW2"]).await;
    setting(&lab.app, json!({"auto_scan": false})).await;
    common::mismatch(&lab);
    scan(&lab.app, json!({})).await;
    duplex(&lab.app, &lab.id("SW1"), "a-full");
    scan(&lab.app, json!({})).await;
    read_again(&lab.app).await;
    scan(&lab.app, json!({})).await;
    assert_eq!(raises(&lab.app), 1);
    assert_eq!(
        finding(&lab.app, "duplex_mismatch").await["state"],
        "resolved"
    );
}
