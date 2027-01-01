//! "Read the devices again": the job behind the button, through `App::rpc`.

mod common;

use common::Campus;
use common::network::{LAB, Network, minutes_ago, says_an_epoch};
use nocturne_app::App;
use serde_json::{Value, json};

async fn ok(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err}"))
}

/// The job once it has finished.
async fn finished(app: &App, started: &Value) -> Value {
    let id = started["job_id"]
        .as_str()
        .unwrap_or_else(|| panic!("a job, got {started:#}"));
    nocturne_app::jobs::wait(app, id).await.expect("the job");
    ok(app, "jobs.get", json!({"id": id})).await
}

fn names(list: &Value) -> Vec<String> {
    let mut names: Vec<String> = list
        .as_array()
        .unwrap_or_else(|| panic!("a list, got {list:#}"))
        .iter()
        .map(|row| row["device"].as_str().unwrap_or_default().to_string())
        .collect();
    names.sort();
    names
}

fn reason_of(list: &Value, device: &str) -> String {
    list.as_array()
        .unwrap_or_else(|| panic!("a list, got {list:#}"))
        .iter()
        .find(|row| row["device"] == device)
        .unwrap_or_else(|| panic!("{device} in {list:#}"))["reason"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

async fn has_block(app: &App, cidr: &str) -> bool {
    ok(app, "ipam.prefixes", json!({}))
        .await
        .as_array()
        .expect("a list")
        .iter()
        .any(|row| row["cidr"] == cidr)
}

#[tokio::test]
async fn the_devices_are_really_read_and_the_answer_says_who_was_silent() {
    let mut campus = Campus::start(&["EDGE", "DS1"]).await;
    campus.ok("ipam.sync", json!({})).await;
    // Something changes on a router, and nobody reads it.
    campus.change(
        "DS1",
        &[
            "interface Loopback7",
            "ip address 10.77.0.1 255.255.255.255",
        ],
    );
    let before = campus.ok("ipam.sync", json!({})).await;
    assert_eq!(before["tables_new"], 0, "worked through again: {before:#}");
    assert!(
        before["oldest_table"].is_i64() && before["newest_table"].is_i64(),
        "and it says how old what it worked through is"
    );
    assert!(!has_block(&campus.app, "10.77.0.1/32").await);

    // One that does not answer, one that is only watched, and one of a type
    // that has no command for it.
    campus.add_uncollected("AS9").await;
    for device in [
        json!({"name": "UPS", "address": "192.0.2.9", "transport": "none"}),
        json!({"name": "Door opener", "address": "192.0.2.10", "profile": "generic"}),
    ] {
        campus.ok("devices.create", device).await;
    }
    let started = campus.ok("ipam.reread", json!({})).await;
    let job = finished(&campus.app, &started).await;
    assert_eq!(job["state"], "succeeded", "{job:#}");
    assert_eq!(job["title"], "Read the addresses of 3 devices");
    let result = &job["result"];
    assert_eq!(
        (&result["asked"], &result["answered"]),
        (&json!(3), &json!(2)),
        "{result:#}"
    );
    assert_eq!(names(&result["not_answered"]), ["AS9"]);
    assert_eq!(
        result["partly"],
        json!([]),
        "EDGE is a router: it has no VLANs and no MAC table that could be missing"
    );
    let ports = campus
        .ok(
            "collect.get",
            json!({"id": campus.id("DS1"), "kind": "mac_table"}),
        )
        .await;
    assert!(
        !ports["rows"].as_array().expect("rows").is_empty(),
        "whose port is whose is read as well"
    );
    assert_eq!(names(&result["not_asked"]), ["Door opener", "UPS"]);
    assert!(
        reason_of(&result["not_asked"], "UPS").contains("only watched"),
        "{result:#}"
    );
    assert!(
        reason_of(&result["not_asked"], "Door opener").contains("Generic CLI"),
        "{result:#}"
    );
    // What the router was told in between is in the plan now.
    assert_eq!(result["sync"]["prefixes_added"], 1, "{result:#}");
    assert!(has_block(&campus.app, "10.77.0.1/32").await);

    // The job tells it line by line, device by device.
    let log = job["log"].to_string();
    for told in [
        "DS1 answered",
        "EDGE answered, without its VLANs: ",
        "AS9 did not answer",
        "UPS was not asked",
    ] {
        assert!(log.contains(told), "{told} in {log}");
    }
    assert!(log.contains("2 of 3 devices answered; not AS9"), "{log}");
}

#[tokio::test]
async fn a_table_that_is_missing_from_an_answer_is_named() {
    let mut campus = Campus::start(&["DS1"]).await;
    campus.let_answer("DS1");
    campus.fake("DS1").with(|state| {
        state.outputs.insert(
            "show ip arp".into(),
            "% Invalid input detected at '^' marker.\n".into(),
        )
    });
    let started = campus
        .ok("ipam.reread", json!({"device_ids": ["DS1"]}))
        .await;
    let job = finished(&campus.app, &started).await;
    assert_eq!(job["title"], "Read the addresses of DS1");
    let result = &job["result"];
    assert_eq!(names(&result["partly"]), ["DS1"], "{result:#}");
    let reason = reason_of(&result["partly"], "DS1");
    assert!(reason.starts_with("its ARP table: "), "{reason}");
    assert_eq!(
        (&result["answered"], &result["not_answered"]),
        (&json!(1), &json!([])),
        "it did answer"
    );
    // The table of the reading before stays, with its age, as what it is.
    let ds1 = campus.id("DS1");
    let kept = campus
        .ok("collect.get", json!({"id": ds1, "kind": "arp"}))
        .await;
    assert!(!kept["rows"].as_array().expect("rows").is_empty());
}

/// A device that lets everybody in and never says a word.
async fn a_silent_device(network: &Network) -> tokio::net::TcpListener {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let port = listener.local_addr().expect("its number").port();
    let credential = network
        .ok(
            "credentials.create",
            json!({"name": "console", "username": "admin", "password": "pw"}),
        )
        .await;
    network
        .ok(
            "devices.create",
            json!({
                "name": "Slow one",
                "address": "127.0.0.1",
                "port": port,
                "transport": "telnet",
                "profile": "cisco_ios",
                "credential_id": credential["id"],
            }),
        )
        .await;
    listener
}

#[tokio::test]
async fn a_second_press_while_it_is_reading_gets_the_same_job() {
    let network = Network::with(&[]).await;
    let _listener = a_silent_device(&network).await;
    let first = network.ok("ipam.reread", json!({})).await;
    let second = network.ok("ipam.reread", json!({})).await;
    assert_eq!(first["job_id"], second["job_id"], "one reading at a time");
    let running = network
        .ok(
            "jobs.list",
            json!({"kind": "ipam.reread", "state": "running"}),
        )
        .await;
    assert_eq!(running.as_array().map(Vec::len), Some(1));

    // Stopped by a person, it says so and does not claim to have read.
    network
        .ok("jobs.cancel", json!({"id": first["job_id"]}))
        .await;
    let job = finished(&network.app, &first).await;
    assert_eq!(job["state"], "cancelled");
    assert_eq!(job["result"], Value::Null);
    let third = network.ok("ipam.reread", json!({})).await;
    assert_ne!(third["job_id"], first["job_id"], "that one is over");
    network
        .ok("jobs.cancel", json!({"id": third["job_id"]}))
        .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn presses_at_the_very_same_moment_get_one_job_as_well() {
    let network = Network::with(&[]).await;
    let _listener = a_silent_device(&network).await;
    for _ in 0..10 {
        let together = std::sync::Arc::new(tokio::sync::Barrier::new(8));
        let presses: Vec<_> = (0..8)
            .map(|_| {
                let (app, together) = (network.app.clone(), together.clone());
                tokio::spawn(async move {
                    together.wait().await;
                    ok(&app, "ipam.reread", json!({})).await["job_id"].clone()
                })
            })
            .collect();
        let mut jobs = Vec::new();
        for press in presses {
            jobs.push(press.await.expect("a press"));
        }
        assert!(jobs.iter().all(|job| *job == jobs[0]), "{jobs:?}");
        network.ok("jobs.cancel", json!({"id": jobs[0]})).await;
        finished(&network.app, &json!({"job_id": jobs[0]})).await;
    }
}

#[tokio::test]
async fn what_was_worked_through_while_it_was_reading_is_in_the_answer() {
    let mut network = Network::with(&[]).await;
    let listener = a_silent_device(&network).await;
    network.add("R1", None).await;
    let started = network
        .ok("ipam.reread", json!({"device_ids": ["Slow one"]}))
        .await;
    // A table comes in, and the watcher does not wait for the slow device.
    let read_at = minutes_ago(1);
    network
        .configured("R1", read_at, &[("Vlan10", "10.44.0.1/24")])
        .await;
    assert!(has_block(&network.app, "10.44.0.0/24").await);
    // The slow one hangs up. The last sync finds nothing left to do.
    drop(listener);
    let job = finished(&network.app, &started).await;
    let result = &job["result"];
    assert_eq!(names(&result["not_answered"]), ["Slow one"], "{job:#}");
    assert_eq!(
        result["sync"]["prefixes_added"], 1,
        "it was discovered since the button was pressed: {result:#}"
    );
    assert_eq!(
        network.ok("ipam.sync", json!({})).await["prefixes_added"],
        0
    );
}

#[tokio::test]
async fn nothing_to_read_is_said_at_once_and_not_by_an_empty_job() {
    let network = Network::with(&[]).await;
    let refused = network
        .app
        .rpc("ipam.reread", json!({}))
        .await
        .expect_err("there is no device");
    assert_eq!(refused.code, "invalid");
    assert!(
        refused.message.contains("no device to read yet"),
        "{refused}"
    );

    network
        .ok(
            "devices.create",
            json!({"name": "UPS", "address": "192.0.2.9", "transport": "none"}),
        )
        .await;
    let refused = network
        .app
        .rpc("ipam.reread", json!({}))
        .await
        .expect_err("nobody to ask");
    assert!(
        refused.message.contains("UPS cannot be read") && !says_an_epoch(&refused.message),
        "{refused}"
    );
    let details = refused.details.expect("who, and why not");
    assert_eq!(names(&details["not_asked"]), ["UPS"]);
    assert_eq!(
        network
            .ok("jobs.list", json!({"kind": "ipam.reread"}))
            .await,
        json!([]),
        "no job was started for it"
    );
}

#[tokio::test]
async fn a_device_of_a_lab_that_is_stopped_is_not_asked() {
    let mut network = Network::build(&[], |builder| {
        builder
            .router
            .add("labs.list", |_app: App, _: Value| async move {
                Ok(json!([{"id": LAB, "name": "Branch test", "running": false}]))
            });
    })
    .await;
    network.add("Branch test/R1", Some(LAB)).await;
    let refused = network
        .app
        .rpc("ipam.reread", json!({}))
        .await
        .expect_err("it would only time out");
    assert!(refused.message.contains("the lab is stopped"), "{refused}");
}
