//! Work that starts by itself, against the features that do the work.
//!
//! `nocturne-automation` tests its schedules, triggers and playbooks against
//! stand-ins, which take whatever they are handed. Whether the real feature
//! takes it can only be asked where both are in one application: a backup
//! asked for by a trigger or by a step of a playbook was refused, every time,
//! while every test of either crate was green.

use std::time::Duration;

use nocturne_app::testing::{self, Lab};
use nocturne_suite::{App, AppBuilder, AppConfig};
use serde_json::{Value, json};

async fn suite(devices: &[&str]) -> Lab {
    let mut builder = AppBuilder::new(AppConfig::in_memory()).expect("an in-memory app");
    nocturne_suite::init(&mut builder);
    testing::lab(builder, devices).await
}

async fn rpc(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err:?}"))
}

/// The job once it has ended.
async fn ended(app: &App, id: &str) -> Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let job = rpc(app, "jobs.get", json!({"id": id})).await;
        if job["state"] != "running" {
            return job;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the job did not end: {job:#}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whatever_a_schedule_or_a_trigger_may_start_is_taken_from_both() {
    let lab = suite(&["SW1"]).await;
    let app = &lab.app;
    let sw1 = lab.id("SW1");
    let playbook = rpc(
        app,
        "playbooks.save",
        json!({"name": "Look", "yaml": "name: Look\nsteps:\n  - name: Read\n    commands: [show version]\n"}),
    )
    .await;
    let task = rpc(
        app,
        "tasks.save",
        json!({"name": "Look", "select": {"device_ids": [sw1]},
               "action": {"type": "commands", "commands": ["show version"]}}),
    )
    .await;

    for method in nocturne_automation::schedules::ALLOWED {
        let params = match *method {
            "config.backup" | "compliance.run" | "insights.scan" => json!({"device_ids": [sw1]}),
            "collect.run" => json!({"device_ids": [sw1], "kinds": ["facts"]}),
            "discovery.scan" => json!({"targets": "127.0.0.1", "icmp": false, "ports": "9"}),
            "runner.run" => json!({"device_ids": [sw1], "commands": ["show version"]}),
            "playbooks.run" => json!({"device_ids": [sw1], "playbook_id": playbook["id"]}),
            "reports.generate" => json!({"kind": "changes"}),
            "tasks.run" => json!({"id": task["id"]}),
            other => panic!("`{other}` may be started by itself: say here with which parameters"),
        };
        let action = json!({"method": method, "params": params});

        let schedule = rpc(
            app,
            "schedules.save",
            json!({"name": method, "action": action, "when": {"type": "interval", "every_s": 86_400}}),
        )
        .await;
        let trigger = rpc(
            app,
            "triggers.save",
            json!({"name": method, "action": action, "topic": "nothing.says.this"}),
        )
        .await;
        for (by, run, id) in [
            ("a schedule", "schedules.run_now", &schedule["id"]),
            ("a trigger", "triggers.fire_now", &trigger["id"]),
        ] {
            let started = app
                .rpc(run, json!({"id": id}))
                .await
                .unwrap_or_else(|err| panic!("{method} is refused to {by}: {err:?}"));
            if let Some(job_id) = started["job_id"].as_str() {
                let job = ended(app, job_id).await;
                assert_eq!(job["state"], "succeeded", "{method} by {by}: {job:#}");
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_backup_says_whether_a_playbook_or_a_trigger_asked_for_it() {
    let lab = suite(&["SW1", "SW2"]).await;
    let app = &lab.app;
    let (sw1, sw2) = (lab.id("SW1"), lab.id("SW2"));

    let started = rpc(
        app,
        "playbooks.run",
        json!({"device_ids": [sw1], "yaml": "name: Keep\nsteps:\n  - name: Back up\n    backup: true\n"}),
    )
    .await;
    let job = ended(app, started["job_id"].as_str().expect("a job")).await;
    assert_eq!(job["state"], "succeeded", "{job:#}");

    let trigger = rpc(
        app,
        "triggers.save",
        json!({"name": "Keep", "topic": "nothing.says.this",
               "action": {"method": "config.backup", "params": {"device_ids": [sw2]}}}),
    )
    .await;
    let started = rpc(app, "triggers.fire_now", json!({"id": trigger["id"]})).await;
    let job = ended(app, started["job_id"].as_str().expect("a job")).await;
    assert_eq!(
        (job["state"].as_str(), job["origin"].as_str()),
        (Some("succeeded"), Some("trigger")),
        "{job:#}"
    );

    for (device, asked_by) in [(sw1, "playbook"), (sw2, "trigger")] {
        let versions = rpc(app, "config.versions", json!({"device_id": device})).await;
        let origins: Vec<&str> = versions
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|version| version["origin"].as_str())
            .collect();
        assert_eq!(origins, [asked_by], "{versions:#}");
    }
}
