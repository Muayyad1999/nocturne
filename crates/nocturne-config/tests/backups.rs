//! Backups: what is stored, what is not stored twice, and what is reported
//! when a device cannot be read.

mod support;

use nocturne_app::jobs::{self, JobState};
use nocturne_app::testing::Lab;
use nocturne_drivers::policy::DISRUPTIVE_REFUSAL;
use serde_json::{Value, json};
use support::{Events, audits, backup, backup_device, lab, load};

#[tokio::test]
async fn the_first_backup_stores_both_configurations_and_announces_itself() {
    let lab = lab(&["SW1"]).await;
    let mut events = Events::new(&lab.app);
    let result = backup_device(&lab, "SW1").await;

    assert_eq!(result["backed_up"], 1);
    assert_eq!(result["first"], 1);
    assert_eq!(result["changed"], 0);
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(result["failed"], json!([]));

    let first = events.of("config.first_backup");
    assert_eq!(first.len(), 2, "one per kind: {first:?}");
    assert_eq!(first[0]["device_id"], lab.id("SW1"));
    assert_eq!(first[0]["kind"], "running");
    assert_eq!(first[1]["kind"], "startup");

    let latest = lab
        .app
        .rpc("config.latest", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the stored configuration");
    assert!(latest["text"].as_str().unwrap().contains("hostname SW1"));
    assert_eq!(latest["redacted"], true);
    assert_eq!(latest["version"]["kind"], "running");
    assert_eq!(latest["version"]["origin"], "manual");
    assert!(latest["version"]["lines"].as_u64().unwrap() > 5);
    assert!(latest["version"]["bytes"].as_u64().unwrap() > 50);

    // The display lines the device prints are not part of the configuration.
    let text = latest["text"].as_str().unwrap();
    assert!(!text.contains("Building configuration"), "{text}");
    assert!(!text.contains("Current configuration"), "{text}");

    assert_eq!(audits(&lab.app, "config.backup").len(), 1);
}

#[tokio::test]
async fn an_unchanged_device_does_not_get_a_second_version() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;
    let before = lab
        .app
        .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("versions");
    let first_id = before[0]["id"].clone();
    let first_seen = before[0]["first_seen"].as_i64().unwrap();

    let mut events = Events::new(&lab.app);
    let result = backup_device(&lab, "SW1").await;
    assert_eq!(result["unchanged"], 1);
    assert_eq!(result["changed"], 0);
    assert_eq!(result["first"], 0);

    let after = lab
        .app
        .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("versions");
    assert_eq!(after.as_array().unwrap().len(), 1, "no new version");
    assert_eq!(after[0]["id"], first_id);
    assert_eq!(after[0]["first_seen"].as_i64().unwrap(), first_seen);
    assert!(
        after[0]["last_seen"].as_i64().unwrap() >= first_seen,
        "the version was seen again"
    );
    assert!(events.of("config.changed").is_empty());
    assert!(events.of("config.first_backup").is_empty());
}

#[tokio::test]
async fn a_changed_configuration_is_a_new_version_with_an_event_an_audit_and_a_diff() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;

    support::configure(
        &lab,
        "SW1",
        &[
            "ntp server 192.0.2.1",
            "interface GigabitEthernet0/2",
            "description desk 14",
        ],
        false,
    )
    .await;

    let mut events = Events::new(&lab.app);
    let result = backup_device(&lab, "SW1").await;
    assert_eq!(result["changed"], 1);
    assert_eq!(result["backed_up"], 1);

    let changed = events.of("config.changed");
    let running = changed
        .iter()
        .find(|event| event["kind"] == "running")
        .expect("the running configuration changed");
    assert_eq!(running["device_id"], lab.id("SW1"));
    assert_eq!(running["added"], 2);
    assert_eq!(running["removed"], 1, "the description was replaced");
    assert!(running["previous_id"].as_i64().unwrap() < running["version_id"].as_i64().unwrap());

    // Only the running configuration moved: the change was never written to memory.
    let audit = audits(&lab.app, "config.changed");
    assert_eq!(audit.len(), 1, "only the running-config changed");
    assert_eq!(audit[0].device_id.as_deref(), Some(lab.id("SW1").as_str()));
    assert!(
        audit[0].message.contains("running-config of `SW1` changed"),
        "{}",
        audit[0].message
    );

    let diff = lab
        .app
        .rpc("config.diff", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the latest diff");
    assert_eq!(diff["diff"]["added"], 2);
    let added: Vec<&str> = diff["diff"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|line| line["tag"] == "+")
        .map(|line| line["text"].as_str().unwrap())
        .collect();
    assert_eq!(added, vec![" description desk 14", "ntp server 192.0.2.1"]);

    // The change is filed under the section it happened in.
    let sections: Vec<(Vec<String>, i64, i64)> = diff["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|section| {
            (
                section["path"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|line| line.as_str().unwrap().to_string())
                    .collect(),
                section["added"].as_i64().unwrap(),
                section["removed"].as_i64().unwrap(),
            )
        })
        .collect();
    assert!(
        sections.contains(&(vec!["interface GigabitEthernet0/2".to_string()], 1, 1)),
        "{sections:?}"
    );
    assert!(sections.contains(&(Vec::new(), 1, 0)), "{sections:?}");
}

#[tokio::test]
async fn a_device_that_cannot_be_read_is_reported_as_failed_not_as_empty() {
    let lab = lab(&["SW1", "SW2"]).await;
    // The device answers the configuration command with nothing at all.
    lab.fake("SW2").with(|state| {
        state
            .outputs
            .insert("show running-config".into(), String::new());
    });

    let job = backup(&lab, json!({})).await.expect("the job starts");
    assert_eq!(job.state, JobState::Succeeded);
    let result = job.result.clone().unwrap();
    assert_eq!(result["backed_up"], 1);
    let failed = result["failed"].as_array().unwrap();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0]["name"], "SW2");
    assert!(
        failed[0]["error"]
            .as_str()
            .unwrap()
            .contains("empty running-config"),
        "{failed:?}"
    );

    // Nothing was invented for it.
    let latest = lab
        .app
        .rpc("config.latest", json!({"device_id": lab.id("SW2")}))
        .await;
    let err = latest.expect_err("there is no configuration of SW2");
    assert_eq!(err.code, "not_found");
    assert!(
        err.message.contains("no running-config backup yet"),
        "{err}"
    );

    // And the coverage table says why.
    let devices = lab
        .app
        .rpc("config.devices", json!({}))
        .await
        .expect("coverage");
    let sw2 = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "SW2")
        .unwrap();
    assert!(sw2["running"].is_null());
    assert_eq!(sw2["versions"], 0);
    assert!(sw2["last_error"].as_str().unwrap().contains("empty"));
}

#[tokio::test]
async fn a_monitor_only_device_is_skipped_with_its_reason() {
    let lab = lab(&["SW1"]).await;
    // A device that is only pinged and polled: no CLI, so no configuration.
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "UPS1", "address": "10.0.0.50", "transport": "none"}),
        )
        .await
        .expect("the monitor-only device is created");

    let job = backup(&lab, json!({"device_ids": ["UPS1"]}))
        .await
        .expect("the job starts");
    let result = job.result.clone().unwrap();
    assert_eq!(result["backed_up"], 0);
    assert_eq!(result["failed"], json!([]));
    let skipped = result["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .contains("monitor-only"),
        "{skipped:?}"
    );

    let devices = lab
        .app
        .rpc("config.devices", json!({"device_ids": ["UPS1"]}))
        .await
        .expect("coverage");
    assert!(
        devices[0]["skipped"]
            .as_str()
            .unwrap()
            .contains("no CLI access"),
        "{devices}"
    );
}

#[tokio::test]
async fn a_backup_in_which_nothing_was_backed_up_has_failed() {
    let lab = lab(&["SW1", "SW2"]).await;
    let silent = |name: &str| {
        lab.fake(name).with(|state| {
            state
                .outputs
                .insert("show running-config".into(), String::new());
        });
    };
    silent("SW2");
    let job = backup(&lab, json!({})).await.expect("the job starts");
    assert_eq!(
        (job.state, job.message.as_str()),
        (JobState::Succeeded, "1 of 2 failed")
    );
    assert_eq!(job.failed, [lab.id("SW2")]);

    silent("SW1");
    let job = backup(&lab, json!({})).await.expect("the job starts");
    assert_eq!(
        (job.state, job.error.as_deref()),
        (JobState::Failed, Some("all 2 failed"))
    );
    // Why, device by device, is still in what it returned.
    let result = job.result.expect("the result is kept");
    assert_eq!(result["backed_up"], 0);
    assert_eq!(result["failed"].as_array().map(Vec::len), Some(2));
    assert_eq!(result["failed"][0]["name"], "SW1");
}

/// A device that has no configuration to give was not backed up either.
#[tokio::test]
async fn a_backup_that_skipped_one_and_failed_for_the_rest_has_failed() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "UPS", "address": "192.0.2.9", "transport": "none"}),
        )
        .await
        .expect("a monitor-only device");
    lab.fake("SW1").with(|state| {
        (state.outputs).insert("show running-config".into(), String::new());
    });
    let job = backup(&lab, json!({})).await.expect("the job starts");
    assert_eq!(
        (job.state, job.error.as_deref()),
        (
            JobState::Failed,
            Some("1 of 2 failed, 1 skipped; it worked for none")
        )
    );
    assert_eq!(job.failed, [lab.id("SW1")]);
    let result = job.result.expect("the result is kept");
    assert_eq!(result["skipped"][0]["name"], "UPS", "{result}");
}

/// The devices that need no stored password go on; the others are refused.
#[tokio::test]
async fn a_backup_the_vault_was_locked_under_is_no_success_and_says_why() {
    let lab = lab(&["SW1", "SW2", "SW3"]).await;
    lab.app
        .rpc(
            "devices.update",
            json!({"id": lab.id("SW1"), "credential_id": ""}),
        )
        .await
        .expect("SW1 asks for no password");
    lab.app
        .rpc(
            "vault.set_password",
            json!({"new": "correct horse battery"}),
        )
        .await
        .expect("a master password");
    lab.app
        .rpc("vault.lock", json!({}))
        .await
        .expect("the vault is locked");

    let job = backup(&lab, json!({})).await.expect("the job starts");
    assert_eq!(
        (job.state, job.error.as_deref()),
        (
            JobState::Failed,
            Some(
                "2 of 3 failed: the credential vault is locked; enter the master password to continue"
            )
        )
    );
    let result = job.result.expect("the result is kept");
    assert_eq!(result["backed_up"], 1, "{result}");
}

#[tokio::test]
async fn a_device_type_without_a_configuration_command_is_skipped_not_failed() {
    let lab = lab(&["SW1"]).await;
    // `generic` is the profile for a device nobody has identified: it has no
    // configuration command, so there is nothing to back up.
    lab.app
        .rpc(
            "devices.update",
            json!({"id": lab.id("SW1"), "profile": "generic"}),
        )
        .await
        .expect("the device type changes");

    let job = backup(&lab, json!({})).await.expect("the job starts");
    let result = job.result.clone().unwrap();
    let skipped = result["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1, "{result}");
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .contains("does not define a command"),
        "{skipped:?}"
    );
    assert_eq!(result["failed"], json!([]));
    // Nothing was opened to find that out.
    assert_eq!(lab.fake("SW1").with(|state| state.sessions), 0);
}

#[tokio::test]
async fn only_the_kinds_that_were_asked_for_are_fetched() {
    let lab = lab(&["SW1"]).await;
    backup(
        &lab,
        json!({"device_ids": [lab.id("SW1")], "kinds": ["running"]}),
    )
    .await
    .expect("the job runs");

    let versions = lab
        .app
        .rpc(
            "config.versions",
            json!({"device_id": lab.id("SW1"), "kind": "startup"}),
        )
        .await
        .expect("versions");
    assert_eq!(versions.as_array().unwrap().len(), 0);
    assert!(
        !lab.fake("SW1")
            .seen()
            .contains(&"show startup-config".to_string())
    );

    let err = lab
        .app
        .rpc(
            "config.backup",
            json!({"device_ids": [lab.id("SW1")], "kinds": []}),
        )
        .await
        .expect_err("an empty list of kinds is a mistake");
    assert_eq!(err.code, "invalid");
}

#[tokio::test]
async fn unsaved_changes_are_the_difference_between_running_and_startup() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;
    let saved = lab
        .app
        .rpc("config.unsaved", json!({}))
        .await
        .expect("the report");
    assert_eq!(saved["saved"], 1);
    assert_eq!(saved["devices"], json!([]));
    assert_eq!(saved["not_comparable"], json!([]));

    // A change made at the console and not written to memory.
    support::configure(&lab, "SW1", &["ntp server 192.0.2.1"], false).await;
    backup_device(&lab, "SW1").await;
    let unsaved = lab
        .app
        .rpc("config.unsaved", json!({}))
        .await
        .expect("the report");
    assert_eq!(unsaved["saved"], 0);
    let device = &unsaved["devices"][0];
    assert_eq!(device["name"], "SW1");
    assert_eq!(device["added"], 1);
    assert_eq!(device["removed"], 0);
    assert_ne!(device["running_version_id"], device["startup_version_id"]);

    // Once it is saved, the two agree again.
    support::configure(&lab, "SW1", &["ntp server 192.0.2.2"], true).await;
    backup_device(&lab, "SW1").await;
    let saved = lab
        .app
        .rpc("config.unsaved", json!({}))
        .await
        .expect("the report");
    assert_eq!(saved["saved"], 1, "{saved}");
}

#[tokio::test]
async fn a_device_whose_startup_was_never_read_is_not_comparable() {
    let lab = lab(&["SW1"]).await;
    backup(
        &lab,
        json!({"device_ids": [lab.id("SW1")], "kinds": ["running"]}),
    )
    .await
    .expect("the job runs");

    let report = lab
        .app
        .rpc("config.unsaved", json!({}))
        .await
        .expect("the report");
    assert_eq!(report["saved"], 0);
    assert_eq!(report["devices"], json!([]));
    let reason = report["not_comparable"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("startup-config"), "{reason}");
}

#[tokio::test]
async fn backing_up_nothing_is_refused_rather_than_reported_as_success() {
    let lab = lab(&["SW1"]).await;
    let err = lab
        .app
        .rpc("config.backup", json!({"filter": {"site": "nowhere"}}))
        .await
        .expect_err("no device matches");
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("nothing to back up"), "{err}");
}

/// The same while the backup is under way: what was read before the lock is
/// stored, and every device after it is refused for the one reason.
#[tokio::test]
async fn a_vault_locked_in_the_middle_of_a_backup_stops_it_there() {
    let names = ["SW1", "SW2", "SW3", "SW4", "SW5", "SW6"];
    let lab = lab(&names).await;
    let rpc = async |method: &str, params: Value| {
        let answer = lab.app.rpc(method, params).await;
        answer.unwrap_or_else(|err| panic!("{method}: {err:?}"))
    };
    rpc(
        "settings.set",
        json!({"section": "config", "value": {"concurrency": 1}}),
    )
    .await;
    rpc(
        "vault.set_password",
        json!({"new": "correct horse battery"}),
    )
    .await;
    // Somebody is at work on the third, so the backup stands there and waits.
    let busy = nocturne_app::connect::cli(
        &lab.app,
        &lab.id("SW3"),
        nocturne_app::connect::CliOptions::default(),
    )
    .await
    .expect("a session of somebody else");
    let ids: Vec<String> = names.iter().map(|name| lab.id(name)).collect();
    let started = rpc("config.backup", json!({"device_ids": ids})).await;
    let job_id = started["job_id"].as_str().unwrap();
    while jobs::get(&lab.app, job_id).unwrap().done < 2 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    rpc("vault.lock", json!({})).await;
    busy.close().await;

    let job = jobs::wait(&lab.app, job_id).await.expect("the job ends");
    assert_eq!(job.state, JobState::Failed);
    let result = job.result.expect("the result is kept");
    let done = result["backed_up"].as_u64().unwrap();
    // The third may have had its password in hand when the vault was locked.
    assert!((2..=3).contains(&done), "{result}");
    assert_eq!(
        job.error,
        Some(format!(
            "{} of 6 failed: the credential vault is locked; enter the master password to continue",
            6 - done
        ))
    );
    assert_eq!(job.failed, ids[done as usize..]);
}

#[tokio::test]
async fn a_cancelled_job_stops_and_says_what_it_managed() {
    let lab = lab(&["SW1", "SW2", "SW3", "SW4", "SW5", "SW6"]).await;
    // One session at a time, so the job is still working when it is cancelled.
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "config", "value": {"concurrency": 1}}),
        )
        .await
        .expect("the setting is accepted");

    let started = lab
        .app
        .rpc("config.backup", json!({}))
        .await
        .expect("the job starts");
    let job_id = started["job_id"].as_str().unwrap().to_string();
    assert!(jobs::cancel(&lab.app, &job_id).expect("cancel"));

    let job = jobs::wait(&lab.app, &job_id).await.expect("the job ends");
    assert_eq!(job.state, JobState::Cancelled, "{:?}", job.error);
    assert!(
        job.log
            .iter()
            .any(|line| line.message.contains("cancelled")),
        "{:?}",
        job.log
    );
    // Whatever was read before the cancellation is stored; nothing is invented.
    let devices = lab
        .app
        .rpc("config.devices", json!({}))
        .await
        .expect("coverage");
    let backed_up = devices
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| !row["running"].is_null())
        .count();
    assert!(backed_up < 6, "the job stopped early: {backed_up} of 6");
}

#[tokio::test]
async fn the_concurrency_setting_bounds_the_sessions_in_flight() {
    let lab = lab(&["SW1", "SW2", "SW3", "SW4", "SW5", "SW6"]).await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "config", "value": {"concurrency": 2}}),
        )
        .await
        .expect("the setting is accepted");

    let job = backup(&lab, json!({})).await.expect("the job runs");
    assert_eq!(job.state, JobState::Succeeded);
    assert_eq!(job.result.unwrap()["backed_up"], 6);
    // Every device was reached, each over one session.
    for name in ["SW1", "SW2", "SW3", "SW4", "SW5", "SW6"] {
        assert_eq!(lab.fake(name).with(|state| state.sessions), 1, "{name}");
    }
}

#[tokio::test]
async fn retention_keeps_the_newest_versions_and_everything_pinned() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "config", "value": {"keep_versions": 2, "backup_startup": false}}),
        )
        .await
        .expect("the setting is accepted");

    let mut ids = Vec::new();
    for index in 1..=4 {
        support::configure(
            &lab,
            "SW1",
            &[&format!("ntp server 192.0.2.{index}")],
            false,
        )
        .await;
        backup_device(&lab, "SW1").await;
        let versions = lab
            .app
            .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
            .await
            .expect("versions");
        ids.push(versions[0]["id"].as_i64().unwrap());
        if index == 1 {
            // Pin the oldest one, as the change pipeline does for a version it refers to.
            lab.app
                .rpc(
                    "config.pin",
                    json!({"version_id": ids[0], "reason": "change-7 before"}),
                )
                .await
                .expect("the version is pinned");
        }
    }

    let versions = lab
        .app
        .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("versions");
    let kept: Vec<i64> = versions
        .as_array()
        .unwrap()
        .iter()
        .map(|version| version["id"].as_i64().unwrap())
        .collect();
    assert_eq!(
        kept,
        vec![ids[3], ids[2], ids[0]],
        "the newest two and the pinned one"
    );
    assert_eq!(versions[2]["pinned"], true);
    assert_eq!(versions[2]["pin_reasons"], json!(["change-7 before"]));

    // A pinned version is not deleted on request either.
    let deleted = lab
        .app
        .rpc("config.delete", json!({"version_ids": [ids[0], ids[2]]}))
        .await
        .expect("the deletion runs");
    assert_eq!(deleted["deleted"], 1);
    assert_eq!(deleted["kept_pinned"], json!([ids[0]]));

    // Pinning and unpinning are both recorded.
    let pinned = audits(&lab.app, "config.pin");
    assert_eq!(pinned.len(), 1);
    assert!(
        pinned[0].message.contains("change-7 before"),
        "{}",
        pinned[0].message
    );

    // Unpinned, it goes with the next pass of retention.
    lab.app
        .rpc("config.unpin", json!({"version_id": ids[0]}))
        .await
        .expect("the pin is removed");
    assert_eq!(audits(&lab.app, "config.unpin").len(), 1);
    support::configure(&lab, "SW1", &["ntp server 192.0.2.9"], false).await;
    backup_device(&lab, "SW1").await;
    let versions = lab
        .app
        .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("versions");
    assert_eq!(versions.as_array().unwrap().len(), 2);
    assert!(
        !versions
            .as_array()
            .unwrap()
            .iter()
            .any(|version| version["id"].as_i64() == Some(ids[0]))
    );
}

#[tokio::test]
async fn deleting_a_device_s_versions_removes_them_all() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;
    let deleted = lab
        .app
        .rpc("config.delete", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("the deletion runs");
    assert_eq!(deleted["deleted"], 2, "running and startup");
    let devices = lab
        .app
        .rpc("config.devices", json!({}))
        .await
        .expect("coverage");
    assert_eq!(devices[0]["versions"], 0);

    let err = lab
        .app
        .rpc("config.delete", json!({}))
        .await
        .expect_err("saying nothing is a mistake");
    assert_eq!(err.code, "invalid");
}

/// The backup jobs the application started by itself, as they are now.
fn system_backups(lab: &Lab) -> Vec<jobs::Job> {
    jobs::list(&lab.app, &jobs::JobFilter::default())
        .expect("jobs")
        .into_iter()
        .filter(|job| job.kind == "config.backup" && job.origin == "system")
        .collect()
}

/// The backup a reported change starts, when it has ended.
///
/// Bounded, because a loop with no deadline does not fail when the backup
/// never starts — it hangs, and a hung job in CI says far less than a
/// failure naming what never happened.
async fn the_system_backup(lab: &Lab) -> jobs::Job {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if let Some(job) = system_backups(lab).first() {
            return jobs::wait(&lab.app, &job.id).await.expect("the job ends");
        }
        assert!(
            std::time::Instant::now() < deadline,
            "a configuration change never started a system backup; the jobs \
             that did start were {:?}",
            jobs::list(&lab.app, &jobs::JobFilter::default())
                .expect("jobs")
                .iter()
                .map(|job| (job.kind.clone(), job.origin.clone()))
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_configuration_change_reported_by_the_log_feature_queues_a_backup() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;
    support::configure(&lab, "SW1", &["ntp server 192.0.2.4"], false).await;

    // What the log feature raises when it sees `%SYS-5-CONFIG_I` in syslog.
    lab.app.publish(
        "logs.config_changed",
        &json!({"device_id": lab.id("SW1"), "by": "console"}),
    );

    // The backup is debounced by a minute (the clock is paused, so no test waits for it).
    let job = the_system_backup(&lab).await;
    assert!(
        job.title.contains("after a configuration change"),
        "{job:?}"
    );
    assert_eq!(job.result.unwrap()["changed"], 1);
    let versions = lab
        .app
        .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
        .await
        .expect("versions");
    assert_eq!(versions[0]["origin"], "event");
}

/// The application was started again in the night and nobody has typed the
/// master password yet, when somebody changes a switch from its console.
#[tokio::test(start_paused = true)]
async fn a_change_reported_behind_a_locked_vault_is_backed_up_once_it_is_opened() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;
    support::configure(&lab, "SW1", &["ntp server 192.0.2.4"], false).await;
    lab.app
        .rpc(
            "vault.set_password",
            json!({"new": "correct horse battery"}),
        )
        .await
        .expect("a master password");
    lab.app
        .rpc("vault.lock", json!({}))
        .await
        .expect("the vault is locked");

    lab.app.publish(
        "logs.config_changed",
        &json!({"device_id": lab.id("SW1"), "by": "console"}),
    );
    // Hours past the minute it waits for quiet.
    tokio::time::sleep(std::time::Duration::from_secs(4 * 3600)).await;
    assert!(
        system_backups(&lab).is_empty(),
        "a backup now could only fail, and the change would be forgotten"
    );

    lab.app
        .rpc("vault.unlock", json!({"password": "correct horse battery"}))
        .await
        .expect("the vault is opened");
    let job = the_system_backup(&lab).await;
    assert_eq!(job.result.expect("a result")["changed"], 1);
    tokio::time::sleep(std::time::Duration::from_secs(600)).await;
    assert_eq!(system_backups(&lab).len(), 1, "once");
}

/// Switched off while it waited: what somebody no longer wants is not done
/// because the vault was opened.
#[tokio::test(start_paused = true)]
async fn a_backup_that_waited_for_the_vault_is_dropped_when_it_is_no_longer_wanted() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "vault.set_password",
            json!({"new": "correct horse battery"}),
        )
        .await
        .expect("a master password");
    lab.app
        .rpc("vault.lock", json!({}))
        .await
        .expect("the vault is locked");
    lab.app.publish(
        "logs.config_changed",
        &json!({"device_id": lab.id("SW1"), "by": "console"}),
    );
    tokio::time::sleep(std::time::Duration::from_secs(120)).await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "config", "value": {"backup_on_change_event": false}}),
        )
        .await
        .expect("the setting is saved");
    lab.app
        .rpc("vault.unlock", json!({"password": "correct horse battery"}))
        .await
        .expect("the vault is opened");
    tokio::time::sleep(std::time::Duration::from_secs(600)).await;
    assert!(system_backups(&lab).is_empty());
}

#[tokio::test]
async fn a_backup_never_sends_a_command_the_device_type_does_not_call_read_only() {
    let lab = lab(&["SW1"]).await;
    load(&lab, "SW1", "hostname SW1\n");
    backup_device(&lab, "SW1").await;
    let seen = lab.fake("SW1").seen();
    for command in &seen {
        assert!(
            command.starts_with("show ")
                || command.starts_with("terminal ")
                || matches!(command.as_str(), "enable" | "exit" | "end"),
            "a backup sent `{command}`"
        );
    }
    assert!(seen.contains(&"show running-config".to_string()));
}

/// Give `AP1` a device type of its own: the lab's, with `config` as its
/// `config:` keys. What starts with `radio` displays something, except that a
/// scan takes the radio off the air: the scan is on both lists on purpose.
/// The device would answer any of it; only the type's policy tells a read
/// from the rest.
async fn a_radio_that_reads_with(config: &str) -> Lab {
    let lab = lab(&["AP1"]).await;
    let yaml = format!(
        "id: test_radio\nname: Test radio\nextends: test_ios\nconfig:\n  {config}\npolicy:\n  \
         read_only_extra: ['^radio ']\n  disruptive: ['^radio scan\\b']\n"
    );
    nocturne_app::profiles::save(&lab.app, &yaml).expect("the radio's type loads");
    lab.app
        .rpc(
            "devices.update",
            json!({"id": lab.id("AP1"), "profile": "test_radio"}),
        )
        .await
        .expect("AP1 is a radio");
    lab.fake("AP1").with(|state| {
        for command in ["radio scan wlan1", "reload", "export compact"] {
            state
                .outputs
                .insert(command.into(), "hostname AP1\n".into());
        }
    });
    lab
}

/// Why the one device of `lab` could not be backed up.
async fn why_it_failed(lab: &Lab) -> String {
    let job = backup(lab, json!({})).await.expect("the job starts");
    assert_eq!(job.state, JobState::Failed, "a backup of nothing");
    let result = job.result.expect("the tally is kept");
    assert_eq!(result["backed_up"], 0, "{result}");
    let failed = result["failed"].as_array().expect("failed");
    assert_eq!(failed.len(), 1, "{result}");
    failed[0]["error"].as_str().expect("why").to_string()
}

/// The coverage row of the one device of `lab`.
async fn coverage(lab: &Lab) -> Value {
    let rows = lab
        .app
        .rpc("config.devices", json!({}))
        .await
        .expect("coverage");
    rows[0].clone()
}

#[tokio::test]
async fn a_backup_whose_read_takes_the_radio_off_the_air_is_not_sent_to_the_read_only_list() {
    let lab = a_radio_that_reads_with("running: radio scan wlan1").await;
    let said = why_it_failed(&lab).await;
    assert!(
        said.contains(&format!("`radio scan wlan1` {DISRUPTIVE_REFUSAL}")),
        "{said}"
    );
    assert!(
        said.contains("Test radio")
            && said.contains("policy.disruptive")
            && said.contains("`config.running` needs another command"),
        "it says what is wrong with the device type: {said}"
    );
    assert!(
        !said.contains("read_only") && !said.contains("Add the command"),
        "the disruptive list is tested first, so adding it there would not help: {said}"
    );

    let seen = lab.fake("AP1").seen();
    assert!(
        !seen.iter().any(|line| line.contains("scan")),
        "the radio was sent it: {seen:?}"
    );
    // The screen that lists the devices says the same, and nothing was stored.
    let row = coverage(&lab).await;
    assert_eq!(row["last_error"], json!(said), "{row}");
    assert!(row["running"].is_null() && row["versions"] == 0, "{row}");
}

#[tokio::test]
async fn a_survey_named_as_the_startup_read_costs_the_startup_and_not_the_backup() {
    let lab = a_radio_that_reads_with("startup: radio scan wlan1").await;
    let job = backup(&lab, json!({})).await.expect("the job starts");
    let result = job.result.clone().expect("a result");
    assert_eq!(result["backed_up"], 1, "{result}");
    let row = coverage(&lab).await;
    assert!(
        row["running"].is_object() && row["startup"].is_null(),
        "{row}"
    );
    let said = job
        .log
        .iter()
        .map(|line| line.message.clone())
        .find(|message| message.contains(DISRUPTIVE_REFUSAL))
        .expect("the log says why the startup-config is missing");
    assert!(
        said.contains("startup-config") && said.contains("`config.startup` needs another command"),
        "{said}"
    );
    assert!(!said.contains("read_only"), "{said}");
    let seen = lab.fake("AP1").seen();
    assert!(
        !seen.iter().any(|line| line.contains("scan")),
        "the radio was sent it: {seen:?}"
    );
}

#[tokio::test]
async fn a_backup_is_told_to_widen_the_read_only_list_only_where_that_helps() {
    // Nobody has listed this one: adding it to the read-only list is the cure.
    let lab = a_radio_that_reads_with("running: export compact").await;
    let said = why_it_failed(&lab).await;
    assert!(
        said.contains("`export compact`")
            && said.contains("Add the command to `policy.read_only` in the device type"),
        "{said}"
    );
    assert!(!said.contains(DISRUPTIVE_REFUSAL), "{said}");

    // This one is on the dangerous list, which is tested first as well.
    let lab = a_radio_that_reads_with("running: reload").await;
    let said = why_it_failed(&lab).await;
    assert!(
        said.contains("`reload` can take the device")
            && said.contains("policy.dangerous")
            && said.contains("`config.running` needs another command"),
        "{said}"
    );
    assert!(!said.contains("read_only"), "{said}");
    let seen = lab.fake("AP1").seen();
    assert!(!seen.contains(&"reload".to_string()), "{seen:?}");
}

#[tokio::test]
async fn a_version_dated_in_the_future_is_not_the_latest_once_a_newer_one_is_stored() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "config", "value": {"backup_startup": false}}),
        )
        .await
        .expect("the setting is accepted");
    backup_device(&lab, "SW1").await;
    // The computer's clock was wrong when that one was taken.
    let future = nocturne_app::util::now_ms() + 9 * 365 * 86_400_000;
    lab.app
        .store()
        .with(|conn| conn.execute("UPDATE configs SET taken_at = ?1", [future]))
        .unwrap();

    support::configure(&lab, "SW1", &["ntp server 192.0.2.9"], false).await;
    backup_device(&lab, "SW1").await;
    let versions = async || {
        lab.app
            .rpc("config.versions", json!({"device_id": lab.id("SW1")}))
            .await
            .expect("versions")
            .as_array()
            .unwrap()
            .clone()
    };
    let listed = versions().await;
    assert_eq!(listed.len(), 2);
    assert!(
        listed[0]["first_seen"].as_i64().unwrap() < future,
        "the one that was stored last is listed first"
    );
    let latest = lab
        .app
        .store()
        .config_latest(&lab.id("SW1"), "running")
        .unwrap()
        .expect("a version");
    assert_eq!(json!(latest.id), listed[0]["id"]);

    // Compared with the last one that was stored, not with the one from a
    // year that has not come, the same text is no new version.
    backup_device(&lab, "SW1").await;
    assert_eq!(versions().await.len(), 2);
}
