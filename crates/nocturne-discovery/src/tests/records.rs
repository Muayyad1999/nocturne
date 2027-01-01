//! What a scan leaves behind: readable while it runs, and never stuck.

use std::time::Duration;

use nocturne_app::model::collections::DEVICES;
use nocturne_app::{App, AppBuilder, AppConfig};
use serde_json::{Value, json};

use super::support::{self, FakeHost};
use crate::db;
use crate::model::{Found, Scan};

/// What a scan answers once it has a find. A machine under load may take any
/// time to get there, so it is waited for and not timed.
async fn once_something_answered(app: &App, scan_id: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let scan = app
            .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
            .await
            .unwrap();
        if !scan["hosts"].as_array().unwrap().is_empty() {
            return scan;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "nothing ever answered: {scan:#}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_running_scan_can_be_read_while_it_runs() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=40u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    probes.delay(Duration::from_millis(30));

    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.40", "ports": "", "concurrency": 1}),
        )
        .await
        .unwrap();
    let (scan_id, job_id) = (
        started["scan_id"].as_str().unwrap().to_string(),
        started["job_id"].as_str().unwrap().to_string(),
    );
    let midway = once_something_answered(&lab.app, &scan_id).await;
    assert_eq!(midway["scan"]["state"], "running");
    let seen = midway["hosts"].as_array().unwrap().len();
    assert!(
        seen < 40,
        "hosts appear as they answer, not only at the end: {seen}"
    );
    assert!(
        lab.app
            .rpc("discovery.scans", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|scan| scan["id"] == scan_id.as_str() && scan["state"] == "running")
    );

    let job = nocturne_app::jobs::wait(&lab.app, &job_id).await.unwrap();
    assert_eq!(job.state, nocturne_app::jobs::JobState::Succeeded);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(hosts.len(), 40);
}

#[tokio::test]
async fn a_scan_is_announced_when_it_starts_for_whoever_did_not_start_it() {
    let (lab, _probes) = support::lab(&[]).await;
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "SW1", "address": "10.0.0.1", "transport": "none"}),
        )
        .await
        .unwrap();
    let mut events = support::Events::new(&lab.app);
    let mut started = Vec::new();
    for (method, params) in [
        ("discovery.scan", json!({"targets": "10.0.0.2"})),
        ("discovery.crawl", json!({})),
    ] {
        let answer = lab.app.rpc(method, params).await.unwrap();
        started.push(json!({"started": answer["scan_id"]}));
    }
    assert_eq!(events.of("discovery.scans_changed"), started);
}

#[tokio::test]
async fn deleting_a_running_scan_stops_it_first() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=60u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    probes.delay(Duration::from_millis(30));

    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.60", "ports": "", "concurrency": 1}),
        )
        .await
        .unwrap();
    let (scan_id, job_id) = (
        started["scan_id"].as_str().unwrap().to_string(),
        started["job_id"].as_str().unwrap().to_string(),
    );
    once_something_answered(&lab.app, &scan_id).await;
    assert_eq!(
        lab.app
            .rpc("discovery.scan_delete", json!({"scan_ids": [scan_id]}))
            .await
            .unwrap()["deleted"],
        1
    );

    let job = nocturne_app::jobs::wait(&lab.app, &job_id).await.unwrap();
    assert_eq!(job.state, nocturne_app::jobs::JobState::Cancelled);
    let sent = probes.sent_of("echo").len();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(probes.sent_of("echo").len(), sent, "it stopped sending");
    assert_eq!(
        lab.app
            .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
    let entries = support::audit_entries(&lab.app, "discovery.scan_delete");
    assert_eq!(
        entries[0].1["stopped"],
        json!([scan_id]),
        "whoever reads the trail sees that it was cut short: {entries:?}"
    );
    // Nor does the job, which ended after that, write its finds back.
    assert_eq!(lab.app.store().count(db::HOSTS).unwrap(), 0);
}

#[tokio::test]
async fn a_scan_that_cannot_go_on_is_recorded_as_failed_with_the_reason() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host("10.0.0.1", FakeHost::alive());
    // One device's record cannot be read, so which of the finds are managed
    // already could not be told.
    lab.app
        .store()
        .put(DEVICES, "broken", &json!({"name": 5}))
        .unwrap();
    let mut events = support::Events::new(&lab.app);

    let (scan_id, job) = support::scan(&lab.app, json!({"targets": "10.0.0.1", "ports": ""}))
        .await
        .unwrap();
    assert_eq!(job.state, nocturne_app::jobs::JobState::Failed);
    let scans = lab.app.rpc("discovery.scans", json!({})).await.unwrap();
    assert_eq!(scans[0]["id"], scan_id.as_str());
    assert_eq!(scans[0]["state"], "failed", "and not running for ever");
    assert!(scans[0]["finished_at"].as_i64().unwrap() > 0);
    let why = scans[0]["error"].as_str().unwrap();
    assert!(why.contains("devices/broken"), "{why}");

    let finished = events.of("discovery.finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["scan_id"], scan_id.as_str());
    assert_eq!(finished[0]["summary"]["state"], "failed");
    assert_eq!(finished[0]["summary"]["error"], why);
}

#[tokio::test]
async fn what_answered_before_a_scan_failed_is_kept_and_counted() {
    let (lab, _probes) = support::lab(&[]).await;
    let scan = Scan {
        id: "half-way".into(),
        kind: "crawl".into(),
        state: "running".into(),
        ..Scan::default()
    };
    db::put_scan(&lab.app, &scan).unwrap();
    let state = db::state(&lab.app);
    state.start_live(&scan.id);
    state.push_live(
        &scan.id,
        Found {
            address: "10.0.0.7".into(),
            alive: true,
            ..Found::default()
        },
    );
    db::fail_scan(&lab.app, &scan.id, "the disk is full");

    let read = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan.id}))
        .await
        .unwrap();
    assert_eq!(read["scan"]["state"], "failed");
    assert_eq!(read["scan"]["error"], "the disk is full");
    assert_eq!(read["scan"]["found"], 1, "{:#}", read["scan"]);
    assert_eq!(read["hosts"][0]["address"], "10.0.0.7");
}

#[tokio::test]
async fn deleting_scans_leaves_an_audit_entry_that_names_them() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host("10.0.0.1", FakeHost::alive());
    let mut ids = Vec::new();
    for targets in ["10.0.0.1", "10.0.0.1-10.0.0.2"] {
        let (scan_id, _) = support::scan(&lab.app, json!({"targets": targets, "ports": ""}))
            .await
            .unwrap();
        ids.push(scan_id);
    }

    let answer = lab
        .app
        .rpc(
            "discovery.scan_delete",
            json!({"scan_ids": [ids[0], ids[1], "no-such-scan"]}),
        )
        .await
        .unwrap();
    assert_eq!(answer["deleted"], 2);
    assert_eq!(
        lab.app.store().count(db::HOSTS).unwrap(),
        0,
        "what answered goes with the record of the scan"
    );

    let entries = support::audit_entries(&lab.app, "discovery.scan_delete");
    assert_eq!(entries.len(), 1, "one delete, one entry: {entries:?}");
    let (message, body) = &entries[0];
    assert!(message.contains("Deleted 2 discovery scan"), "{message}");
    assert!(
        message.contains("`10.0.0.1-10.0.0.2`"),
        "a person reading the trail sees which scans: {message}"
    );
    let mut named: Vec<&str> = body["scan_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap())
        .collect();
    named.sort_unstable();
    let mut deleted: Vec<&str> = ids.iter().map(String::as_str).collect();
    deleted.sort_unstable();
    assert_eq!(
        named, deleted,
        "the scans that were deleted, and not the id that matched nothing"
    );

    // A delete that matched nothing changed nothing, so it records nothing.
    lab.app
        .rpc(
            "discovery.scan_delete",
            json!({"scan_ids": ["no-such-scan"]}),
        )
        .await
        .unwrap();
    assert_eq!(
        support::audit_entries(&lab.app, "discovery.scan_delete").len(),
        1
    );
}

#[tokio::test]
async fn a_scan_interrupted_by_a_restart_is_not_left_running() {
    let dir = tempfile::tempdir().unwrap();
    let interrupted = Scan {
        id: "leftover".into(),
        kind: "sweep".into(),
        targets: "10.0.0.0/24".into(),
        state: "running".into(),
        started_at: 1,
        planned: 254,
        probed: 40,
        probes_sent: 280,
        ..Scan::default()
    };
    // What a running scan writes as it goes: its finds, and how far it is.
    let mut answered = Found {
        address: "10.0.0.7".into(),
        alive: true,
        via: "icmp".into(),
        ..Found::default()
    };
    answered.say("alive", "icmp", "answered an echo request in 0.4 ms");
    {
        let builder = AppBuilder::new(AppConfig::at(dir.path())).unwrap();
        let store = builder.store();
        store.put(db::SCANS, &interrupted.id, &interrupted).unwrap();
        store
            .put(
                db::HOSTS,
                &interrupted.id,
                &db::HostDoc {
                    scan_id: interrupted.id.clone(),
                    hosts: vec![answered],
                },
            )
            .unwrap();
    }

    let mut builder = AppBuilder::new(AppConfig::at(dir.path())).unwrap();
    nocturne_app::init(&mut builder);
    crate::init(&mut builder);
    let app = builder.build();

    let scan = app
        .rpc("discovery.scan_get", json!({"scan_id": "leftover"}))
        .await
        .unwrap();
    assert_eq!(scan["scan"]["state"], "failed");
    assert!(
        scan["scan"]["error"]
            .as_str()
            .unwrap()
            .contains("closed while this scan was running"),
        "{}",
        scan["scan"]["error"]
    );
    assert!(scan["scan"]["finished_at"].as_i64().unwrap() > 0);
    // It did not finish, and it is not made to look as if nothing answered:
    // what it had found and sent by then is on its record.
    let hosts = scan["hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0]["address"], "10.0.0.7");
    assert_eq!(scan["scan"]["found"], 1);
    assert_eq!(scan["scan"]["new"], 1);
    assert_eq!(scan["scan"]["identified"], 0);
    assert_eq!(scan["scan"]["probed"], 40);
    assert_eq!(scan["scan"]["probes_sent"], 280);
}

#[tokio::test]
async fn a_running_scans_record_says_how_far_it_is() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=60u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    // One at a time and slow, so that it runs for longer than the second or so
    // between two writes of its record, however fast the machine is.
    probes.delay(Duration::from_millis(50));
    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.60", "ports": "", "concurrency": 1}),
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let midway = loop {
        let scans = lab.app.rpc("discovery.scans", json!({})).await.unwrap();
        if scans[0]["found"].as_u64().unwrap() > 0 || scans[0]["state"] != "running" {
            break scans[0].clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the record of a running scan never moved: {scans:#}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(
        midway["state"], "running",
        "written while it runs, for whoever has to pick up after it: {midway:#}"
    );
    assert_eq!(midway["job_id"], started["job_id"]);
    assert!(midway["probed"].as_u64().unwrap() > 0, "{midway:#}");
    assert!(midway["probes_sent"].as_u64().unwrap() > 0, "{midway:#}");
    lab.app
        .rpc("jobs.cancel", json!({"id": started["job_id"]}))
        .await
        .unwrap();
}

#[tokio::test]
async fn the_finds_of_a_big_scan_are_paged() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=30u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.30", "ports": "", "rate": 20_000}),
    )
    .await
    .unwrap();

    let page = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": scan_id, "limit": 10}),
        )
        .await
        .unwrap();
    assert_eq!(page["total"], 30, "the count is of everything that matched");
    assert_eq!(page["hosts"].as_array().unwrap().len(), 10);
    assert_eq!(page["hosts"][0]["address"], "10.0.0.1");

    let next = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": scan_id, "limit": 10, "cursor": "10"}),
        )
        .await
        .unwrap();
    assert_eq!(next["hosts"][0]["address"], "10.0.0.11");

    let last = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": scan_id, "limit": 10, "cursor": "25"}),
        )
        .await
        .unwrap();
    assert_eq!(
        last["hosts"].as_array().unwrap().len(),
        5,
        "a short page is the last one"
    );

    assert_eq!(
        lab.app
            .rpc(
                "discovery.scan_get",
                json!({"scan_id": scan_id, "cursor": "halfway"}),
            )
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[tokio::test]
async fn a_screen_that_asks_for_everything_at_once_gets_the_largest_page_there_is() {
    let (lab, _probes) = support::lab(&[]).await;
    let scan = Scan {
        id: "huge".into(),
        kind: "sweep".into(),
        state: "finished".into(),
        started_at: 1,
        ..Scan::default()
    };
    db::put_scan(&lab.app, &scan).unwrap();
    let hosts: Vec<Found> = (0..5_003u32)
        .map(|n| Found {
            address: std::net::Ipv4Addr::from(0x0a00_0001 + n).to_string(),
            alive: true,
            via: "icmp".into(),
            ..Found::default()
        })
        .collect();
    db::put_hosts(&lab.app, &scan.id, &hosts).unwrap();

    let read = async |params: Value| lab.app.rpc("discovery.scan_get", params).await.unwrap();
    let page = read(json!({"scan_id": "huge", "limit": 1_000_000})).await;
    assert_eq!(page["hosts"].as_array().unwrap().len(), 5_000);
    assert_eq!(page["total"], 5_003, "and it is told that there is more");
    let rest = read(json!({"scan_id": "huge", "limit": 1_000_000, "cursor": "5000"})).await;
    assert_eq!(rest["hosts"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn scans_that_end_do_not_push_out_one_that_is_still_running() {
    let (lab, probes) = support::lab(&[]).await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"keep_scans": 1}}),
        )
        .await
        .unwrap();
    probes
        .host("10.0.0.1", FakeHost::alive())
        // This one keeps its sweep running for as long as the test needs it to.
        .host(
            "10.0.0.2",
            FakeHost::alive().slow(Duration::from_secs(3_600)),
        );
    let long = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.2", "ports": ""}),
        )
        .await
        .unwrap();
    let long_id = long["scan_id"].as_str().unwrap();
    once_something_answered(&lab.app, long_id).await;

    let mut last = String::new();
    for _ in 0..2 {
        (last, _) = support::scan(&lab.app, json!({"targets": "10.0.0.1", "ports": ""}))
            .await
            .unwrap();
    }
    let listed = lab.app.rpc("discovery.scans", json!({})).await.unwrap();
    let kept: std::collections::BTreeSet<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|scan| scan["id"].as_str().unwrap())
        .collect();
    assert_eq!(kept, [long_id, &last].into(), "{listed:#}");
    assert_eq!(
        once_something_answered(&lab.app, long_id).await["scan"]["state"],
        "running"
    );
    lab.app
        .rpc("jobs.cancel", json!({"id": long["job_id"]}))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_scan_dated_in_a_year_that_has_not_come_pushes_no_scan_out() {
    let (lab, probes) = support::lab(&[]).await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"keep_scans": 1}}),
        )
        .await
        .unwrap();
    probes.host("10.0.0.1", FakeHost::alive());
    let future = nocturne_app::util::now_ms() + 9 * 365 * 86_400_000;
    let scan = crate::model::Scan {
        id: "future".into(),
        kind: "sweep".into(),
        started_at: future,
        finished_at: Some(future),
        state: "finished".into(),
        ..Default::default()
    };
    crate::db::put_scan(&lab.app, &scan).unwrap();

    let mut last = String::new();
    for _ in 0..2 {
        (last, _) = support::scan(&lab.app, json!({"targets": "10.0.0.1", "ports": ""}))
            .await
            .unwrap();
    }
    let listed = lab.app.rpc("discovery.scans", json!({})).await.unwrap();
    let kept: std::collections::BTreeSet<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|scan| scan["id"].as_str().unwrap())
        .collect();
    assert_eq!(kept, ["future", &last].into(), "{listed:#}");
}
