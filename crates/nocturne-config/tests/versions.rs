//! A device's history: which version is which, what each one changed, since
//! when and until when it was the newest, the change of ours it belongs to,
//! what is not saved yet, two devices side by side, and deleting old versions.

mod support;

use std::time::Duration;

use nocturne_app::App;
use nocturne_app::testing::Lab;
use nocturne_config::versions::{self, Kind};
use serde_json::{Value, json};
use support::{
    Events, SECRETS, assert_clean, audits, backup, backup_device, configure, lab, lab_with_changes,
    load,
};

const CONFIG: &str = "\
!
hostname SW1
!
interface GigabitEthernet0/1
 description uplink to CORE1
 switchport mode trunk
!
interface GigabitEthernet0/2
 description desk 12
 switchport mode access
 switchport access vlan 10
!
ntp server 192.0.2.1
end
";

/// Store a running configuration the way the change pipeline does: straight
/// into the core's table, without this feature knowing.
fn store(app: &App, device_id: &str, kind: &str, text: &str) -> i64 {
    app.store()
        .config_insert(device_id, kind, text, "manual", "")
        .expect("the configuration is stored")
        .0
        .id
}

/// Say when a version was captured, so that a test does not depend on how
/// fast it runs.
fn captured_at(app: &App, id: i64, at: i64) {
    app.store()
        .with(|conn| {
            conn.execute(
                "UPDATE configs SET taken_at = ?2 WHERE id = ?1",
                rusqlite::params![id, at],
            )
        })
        .expect("the time is set");
}

async fn rpc(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err}"))
}

async fn history(app: &App, device_id: &str, kind: &str) -> Vec<Value> {
    rpc(
        app,
        "config.versions",
        json!({"device_id": device_id, "kind": kind}),
    )
    .await
    .as_array()
    .expect("a list")
    .clone()
}

/// One field of every row, newest version first.
fn column(rows: &[Value], field: &str) -> Vec<Value> {
    rows.iter().map(|row| row[field].clone()).collect()
}

/// What the change engine does to a device: send the lines, look at what the
/// device holds then, keep that as a version, and save.
async fn apply_change(lab: &Lab, name: &str, id: &str, lines: &[&str], save: bool) -> i64 {
    configure(lab, name, lines, save).await;
    let mut cli = nocturne_app::connect::cli(
        &lab.app,
        &lab.id(name),
        nocturne_app::connect::CliOptions::default(),
    )
    .await
    .expect("a session");
    let after = cli
        .session()
        .fetch_config(false)
        .await
        .expect("the running configuration");
    cli.close().await;
    lab.app
        .store()
        .config_insert(
            &lab.id(name),
            "running",
            &after,
            "post-change",
            &format!("after change {id}"),
        )
        .expect("the version is stored")
        .0
        .id
}

// ----------------------------------------------------------------- numbers

#[tokio::test]
async fn a_version_has_a_number_in_the_history_of_its_own_device() {
    let lab = lab(&["SW1", "SW2"]).await;
    // Both devices, both kinds: four versions share the count of the ids.
    backup(&lab, json!({})).await.expect("the job runs");
    configure(&lab, "SW2", &["ntp server 192.0.2.1"], false).await;
    backup(&lab, json!({})).await.expect("the job runs");

    let running = history(&lab.app, &lab.id("SW2"), "running").await;
    assert_eq!(column(&running, "number"), [json!(2), json!(1)]);
    assert!(
        running[0]["id"].as_i64().unwrap() > 4,
        "the id counts everybody's versions: {running:?}"
    );
    assert_eq!(running[0]["previous_number"], 1);
    assert_eq!(running[0]["previous_id"], running[1]["id"]);
    assert!(running[1]["previous_id"].is_null());
    // The startup configuration is a history of its own.
    let startup = history(&lab.app, &lab.id("SW2"), "startup").await;
    assert_eq!(column(&startup, "number"), [json!(1)]);

    // Everything that shows a version says the same number.
    let id = running[0]["id"].as_i64().unwrap();
    let text = rpc(&lab.app, "config.get", json!({"version_id": id})).await;
    assert_eq!(text["version"]["number"], 2);
    let diff = rpc(&lab.app, "config.diff", json!({"device_id": lab.id("SW2")})).await;
    assert_eq!(
        (&diff["a"]["number"], &diff["b"]["number"]),
        (&json!(1), &json!(2))
    );
}

#[tokio::test]
async fn versions_stored_by_the_change_engine_are_counted_in_the_order_they_came() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    // Nobody has asked about any of these yet when the last one arrives. A change that
    // saves leaves one of each kind, and each kind is counted by itself.
    let ids: Vec<i64> = (1..=3)
        .map(|n| {
            let text = format!("{CONFIG}vlan {n}\n");
            let running = store(&lab.app, &device, "running", &text);
            store(&lab.app, &device, "startup", &text);
            running
        })
        .collect();
    let newest = rpc(&lab.app, "config.get", json!({"version_id": ids[2]})).await;
    assert_eq!(newest["version"]["number"], 3);
    for kind in ["running", "startup"] {
        let rows = history(&lab.app, &device, kind).await;
        assert_eq!(column(&rows, "number"), [json!(3), json!(2), json!(1)]);
    }

    // Asked for by id, as the page of a change does: in the order asked, and
    // without the one that is no longer there.
    let asked = rpc(
        &lab.app,
        "config.versions",
        json!({"version_ids": [ids[0], 9999, ids[2]]}),
    )
    .await;
    assert_eq!(
        column(asked.as_array().unwrap(), "number"),
        [json!(1), json!(3)]
    );
    for params in [
        json!({}),
        json!({"device_id": device, "version_ids": [ids[0]]}),
        json!({"version_ids": (0..501).collect::<Vec<i64>>()}),
    ] {
        let err = lab
            .app
            .rpc("config.versions", params)
            .await
            .expect_err("neither nor, both, or too many");
        assert_eq!(err.code, "invalid");
    }
}

#[tokio::test]
async fn a_number_is_never_given_to_another_version() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    let first = store(&lab.app, &device, "running", CONFIG);
    store(&lab.app, &device, "running", &format!("{CONFIG}vlan 2\n"));
    // Deleted before anybody looked at the history: it had been version 1 all the same.
    rpc(&lab.app, "config.delete", json!({"version_ids": [first]})).await;
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(2)]);

    rpc(&lab.app, "config.delete", json!({"device_id": device})).await;
    store(&lab.app, &device, "running", CONFIG);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        column(&rows, "number"),
        [json!(3)],
        "a ticket that names version 1 or 2 must not lead to another text"
    );
}

#[tokio::test]
async fn a_version_that_retention_takes_unseen_has_had_its_number() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for n in 1..=4 {
        store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n"));
    }
    let kept = || -> i64 {
        lab.app
            .store()
            .with(|conn| conn.query_row("SELECT COUNT(*) FROM configs", [], |row| row.get(0)))
            .expect("the versions are counted")
    };
    assert_eq!(kept(), 4);
    let fewer = json!({"section": "config", "value": {"keep_versions": 2}});
    rpc(&lab.app, "settings.set", fewer).await;
    // Retention follows the setting by itself. Asking for the history would number the
    // versions, so the table is looked at instead.
    for _ in 0..500 {
        if kept() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(4), json!(3)]);
}

#[tokio::test]
async fn whatever_names_a_version_says_its_number_in_its_own_history() {
    let (lab, changes) = lab_with_changes(&["SW1", "SW2"]).await;
    let device = lab.id("SW2");
    backup_device(&lab, "SW1").await;
    backup_device(&lab, "SW2").await;
    configure(&lab, "SW2", &["ntp server 192.0.2.77"], false).await;
    backup_device(&lab, "SW2").await;
    let rows = history(&lab.app, &device, "running").await;
    let id = |index: usize| rows[index]["id"].as_i64().expect("an id");
    let (first, second) = (id(1), id(0));
    assert!(first > 2 && second > 4, "nobody should ever read these");
    let latest = (&json!(second), &json!(2));

    let found = rpc(
        &lab.app,
        "config.search",
        json!({"query": "ntp server 192.0.2.77"}),
    )
    .await;
    let hit = &found["matches"][0];
    assert_eq!((&hit["version_id"], &hit["version_number"]), latest);

    let without = rpc(&lab.app, "config.missing", json!({"query": "hostname SW1"})).await;
    let judged = &without["devices"][0];
    assert_eq!((&judged["version_id"], &judged["version_number"]), latest);

    rpc(
        &lab.app,
        "config.intended.set",
        json!({"device_id": device, "text": "ntp server 192.0.2.78"}),
    )
    .await;
    let drift = rpc(&lab.app, "config.drift", json!({"device_id": device})).await;
    assert_eq!((&drift["version_id"], &drift["version_number"]), latest);

    rpc(&lab.app, "config.restore", json!({"version_id": first})).await;
    let call = changes.last();
    let title = call["title"].as_str().expect("a title");
    assert!(title.ends_with("(version 1)"), "{title}");
    assert_eq!(
        audits(&lab.app, "config.restore")[0].message,
        "Created change change-1 to restore `SW2` to version 1 of the running-config"
    );
    rpc(
        &lab.app,
        "config.pin",
        json!({"version_id": second, "reason": "acceptance"}),
    )
    .await;
    assert_eq!(
        audits(&lab.app, "config.pin")[0].message,
        "Pinned version 2 of the running-config of `SW2`: acceptance"
    );
}

// ------------------------------------------------------------ what it changed

#[tokio::test]
async fn an_edit_in_place_counts_as_added_and_removed() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    let moved = CONFIG.replace("switchport access vlan 10", "switchport access vlan 20");
    store(&lab.app, &device, "running", CONFIG);
    store(&lab.app, &device, "running", &moved);
    store(
        &lab.app,
        &device,
        "running",
        &format!("{moved}ntp server 192.0.2.2\n"),
    );

    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        rows[1]["lines"], rows[2]["lines"],
        "the lengths say nothing"
    );
    assert_eq!(
        (&rows[1]["added"], &rows[1]["removed"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(
        (&rows[0]["added"], &rows[0]["removed"]),
        (&json!(1), &json!(0))
    );
    // There is nothing before the first one to have changed.
    assert!(rows[2]["added"].is_null() && rows[2]["removed"].is_null());
}

/// Every step of a history: the counts of the list are the counts of the
/// comparison it opens.
#[tokio::test]
async fn the_list_counts_the_lines_the_comparison_shows() {
    let key = |body: &str| {
        format!(
            "crypto pki certificate chain X\n-----BEGIN RSA PRIVATE KEY-----\n{body}\n-----END RSA PRIVATE KEY-----\n"
        )
    };
    let texts = [
        CONFIG.to_string(),
        // Secrets appear, one of them changes, one goes.
        format!("{CONFIG}{SECRETS}"),
        format!("{CONFIG}{}", SECRETS.replace("S3cr3tRead", "An0therOne")),
        format!("{CONFIG}snmp-server community PublicWrite42 RW\n"),
        // A key of several lines is one line once it is hidden.
        format!(
            "{CONFIG}{}",
            key("MIIEowIBAAKCAQEAabc\nQWERTYabcdef123456\nZZZ")
        ),
        format!(
            "{CONFIG}{}",
            key("MIIEowIBAAKCAQEAxyz\nASDFGHabcdef654321\nYYY")
        ),
        format!(
            "{}{}",
            CONFIG.replace("desk 12", "desk 14"),
            key("MIIEowIBAAKCAQEAxyz\nASDFGHabcdef654321\nYYY")
        ),
        String::from("hostname SW1\n"),
    ];
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for text in &texts {
        store(&lab.app, &device, "running", text);
    }
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(rows.len(), texts.len());
    for row in &rows[..rows.len() - 1] {
        let diff = rpc(
            &lab.app,
            "config.diff",
            json!({"a": row["previous_id"], "b": row["id"]}),
        )
        .await;
        assert_eq!(
            (&row["added"], &row["removed"]),
            (&diff["diff"]["added"], &diff["diff"]["removed"]),
            "version {}",
            row["number"]
        );
        assert_clean("a comparison", &diff);
    }
    // Asked a second time the counts come from the store, and are the same.
    assert_eq!(history(&lab.app, &device, "running").await, rows);
}

#[tokio::test]
async fn once_the_version_before_is_deleted_a_version_is_counted_against_the_one_before_that() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    store(&lab.app, &device, "running", CONFIG);
    let second = store(&lab.app, &device, "running", &format!("{CONFIG}vlan 2\n"));
    store(
        &lab.app,
        &device,
        "running",
        &format!("{CONFIG}vlan 2\nvlan 3\n"),
    );
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        (&rows[0]["added"], &rows[0]["previous_number"]),
        (&json!(1), &json!(2))
    );

    rpc(&lab.app, "config.delete", json!({"version_ids": [second]})).await;
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        (&rows[0]["added"], &rows[0]["previous_number"]),
        (&json!(2), &json!(1))
    );
}

/// What a database from before versions were counted holds: hundreds of them,
/// of which nobody has looked at one.
#[tokio::test]
async fn a_long_history_nobody_has_counted_is_listed_at_once_and_counted_after_it() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for n in 0..60 {
        let vlans: String = (0..=n)
            .map(|vlan| format!("vlan {}\n", 100 + vlan))
            .collect();
        store(&lab.app, &device, "running", &format!("{CONFIG}{vlans}"));
    }
    let mut events = Events::new(&lab.app);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        column(&rows, "number"),
        (11..=60).rev().map(|n| json!(n)).collect::<Vec<_>>(),
        "every one of them has its number already"
    );
    // What a person sees first is counted; the rest says nothing, and no zero.
    assert!(column(&rows[..20], "added").iter().all(|added| *added == 1));
    for row in &rows[20..] {
        assert!(row["added"].is_null() && row["removed"].is_null(), "{row}");
        assert!(row["previous_id"].is_i64());
    }

    let counted = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(payload) = events.of("config.counted").pop() {
                return payload;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("whoever shows the list is told when the rest is counted");
    assert_eq!(counted, json!({"device_ids": [device]}));
    let rows = history(&lab.app, &device, "running").await;
    assert!(column(&rows, "added").iter().all(|added| *added == 1));
    assert!(column(&rows, "removed").iter().all(|removed| *removed == 0));
}

#[tokio::test]
async fn a_version_whose_text_is_damaged_does_not_take_the_list_along() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    let ids: Vec<i64> = (1..=3)
        .map(|n| store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n")))
        .collect();
    history(&lab.app, &device, "running").await;
    lab.app
        .store()
        .with(|conn| {
            conn.execute("DELETE FROM config_deltas", [])?;
            conn.execute(
                "UPDATE configs SET content = x'00' WHERE id = ?1",
                rusqlite::params![ids[0]],
            )
        })
        .expect("the text is damaged");
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(3), json!(2), json!(1)]);
    assert_eq!(rows[0]["added"], 1);
    assert!(rows[1]["added"].is_null(), "not known is not nothing");
}

/// One the change engine stored is measured when it is first looked at, and
/// may be damaged by then. It is the newest here, so every list of devices has it.
#[tokio::test]
async fn a_damaged_text_nobody_has_measured_hides_neither_the_history_nor_the_devices() {
    let lab = lab(&["SW1", "SW2"]).await;
    let device = lab.id("SW1");
    store(&lab.app, &device, "running", CONFIG);
    let damaged = store(&lab.app, &device, "running", &format!("{CONFIG}vlan 2\n"));
    store(&lab.app, &lab.id("SW2"), "running", CONFIG);
    lab.app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE configs SET content = x'00' WHERE id = ?1",
                rusqlite::params![damaged],
            )
        })
        .expect("the text is damaged");

    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(2), json!(1)]);
    assert!(rows[0]["bytes"].is_null(), "no size is invented: {rows:?}");
    assert_eq!(rows[1]["bytes"], CONFIG.len());
    let devices = rpc(&lab.app, "config.devices", json!({})).await;
    assert_eq!(
        column(devices.as_array().unwrap(), "name"),
        [json!("SW1"), json!("SW2")]
    );
    assert_eq!(devices[0]["running"]["version_id"], damaged);
    // Whoever opens it is told.
    let err = lab
        .app
        .rpc("config.get", json!({"version_id": damaged}))
        .await
        .expect_err("there is no text to show");
    assert_eq!(err.code, "internal");
}

// ------------------------------------------------------------------- dates

#[tokio::test]
async fn a_version_lasts_from_when_it_came_until_the_next_one() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    let ids: Vec<i64> = (1..=4)
        .map(|n| {
            let id = store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n"));
            captured_at(&lab.app, id, 1_000 * n);
            id
        })
        .collect();
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        column(&rows, "first_seen"),
        [4000, 3000, 2000, 1000].map(Value::from)
    );
    assert_eq!(
        column(&rows, "replaced_at"),
        [Value::Null, json!(4000), json!(3000), json!(2000)],
        "the newest one has no end"
    );

    // What came after version 1 is deleted; when it ended does not change.
    rpc(
        &lab.app,
        "config.delete",
        json!({"version_ids": [ids[2], ids[1]]}),
    )
    .await;
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(4), json!(1)]);
    assert_eq!(column(&rows, "replaced_at"), [Value::Null, json!(2000)]);
    let one = rpc(&lab.app, "config.get", json!({"version_id": ids[0]})).await;
    assert_eq!(one["version"]["replaced_at"], 2000);
}

#[tokio::test]
async fn running_and_startup_are_counted_apart() {
    let lab = lab(&["SW1"]).await;
    backup_device(&lab, "SW1").await;
    configure(&lab, "SW1", &["ntp server 192.0.2.1"], false).await;
    backup_device(&lab, "SW1").await;

    let row = &rpc(&lab.app, "config.devices", json!({})).await[0];
    assert_eq!(
        (&row["running"]["versions"], &row["running"]["number"]),
        (&json!(2), &json!(2))
    );
    assert_eq!(
        (&row["startup"]["versions"], &row["startup"]["number"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(row["versions"], 3, "other features read the sum");
}

// ------------------------------------------------------- our own changes

#[tokio::test]
async fn the_copy_a_change_saved_is_no_news() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
    changes.record(
        "c1",
        "Point SW1 at the time server",
        &device,
        &[("apply", true), ("save", true)],
    );

    let mut events = Events::new(&lab.app);
    let job = backup(&lab, json!({"device_ids": ["SW1"]}))
        .await
        .expect("the backup starts");
    let result = job.result.clone().unwrap_or_default();
    assert_eq!(
        (&result["changed"], &result["unchanged"]),
        (&json!(0), &json!(1)),
        "{result}"
    );
    let seen = events.drain();
    // The record of the backup does not pass over what it stored.
    assert!(
        job.log.iter().any(|line| line.message
            == "configuration unchanged; new startup version stored: what a change saved"),
        "{:?}",
        job.log
    );
    assert!(
        !seen.iter().any(|event| event.topic == "config.changed"),
        "nobody made this change but the change everybody knows"
    );
    assert!(audits(&lab.app, "config.changed").is_empty());
    let saved: Vec<&Value> = seen
        .iter()
        .filter(|event| event.topic == "config.saved")
        .map(|event| &event.payload)
        .collect();
    assert_eq!(
        saved.len(),
        1,
        "a page that shows the history has to hear of it"
    );
    assert_eq!(
        (&saved[0]["device_id"], &saved[0]["change_id"]),
        (&json!(device), &json!("c1"))
    );

    // The saved copy is in the history, under the change's name.
    let startup = history(&lab.app, &device, "startup").await;
    assert_eq!(startup.len(), 2);
    assert_eq!(
        startup[0]["changes"],
        json!([{"id": "c1", "role": "saved", "title": "Point SW1 at the time server", "state": "applied"}])
    );
    let running = history(&lab.app, &device, "running").await;
    assert_eq!(running[0]["changes"][0]["role"], "after");
    assert_eq!(
        running[0]["changes"][0]["title"],
        "Point SW1 at the time server"
    );
    assert!(running[1]["changes"].is_null());
    let unsaved = rpc(&lab.app, "config.unsaved", json!({})).await;
    assert_eq!(unsaved["saved"], 1);

    // Known once, it stays known when the record of the change is deleted.
    changes.forget("c1");
    let startup = history(&lab.app, &device, "startup").await;
    assert_eq!(
        startup[0]["changes"],
        json!([{"id": "c1", "role": "saved", "gone": true}])
    );
}

/// Nothing is announced about a saved copy, and the announcement is what
/// retention otherwise follows.
#[tokio::test]
async fn saved_copies_are_not_kept_beyond_the_limit() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    rpc(
        &lab.app,
        "settings.set",
        json!({"section": "config", "value": {"keep_versions": 2}}),
    )
    .await;
    backup_device(&lab, "SW1").await;
    for n in 1..=3 {
        let id = format!("c{n}");
        let server = format!("ntp server 192.0.2.{n}");
        apply_change(&lab, "SW1", &id, &[server.as_str()], true).await;
        changes.record(&id, "Time server", &device, &[("save", true)]);
        backup_device(&lab, "SW1").await;
    }
    let startup = history(&lab.app, &device, "startup").await;
    assert_eq!(column(&startup, "number"), [json!(4), json!(3)]);
    assert_eq!(startup[0]["changes"][0]["role"], "saved");
}

#[tokio::test]
async fn a_change_that_did_not_save_is_not_said_to_have_saved() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], false).await;
    changes.record(
        "c1",
        "Time server",
        &device,
        &[("apply", true), ("save", false)],
    );
    // Somebody types `write memory` afterwards. The lines are still the change's.
    configure(&lab, "SW1", &[], true).await;
    let result = backup_device(&lab, "SW1").await;
    assert_eq!(result["changed"], 0);
    let startup = history(&lab.app, &device, "startup").await;
    assert_eq!(
        startup[0]["changes"][0]["role"], "after",
        "it holds what the change left, and was saved by somebody else"
    );
}

#[tokio::test]
async fn what_a_person_changed_and_saved_is_still_announced() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
    changes.record("c1", "Time server", &device, &[("save", true)]);
    // A line of their own on top, saved with it: this copy is not what the change left.
    configure(&lab, "SW1", &["ntp server 192.0.2.66"], true).await;

    let mut events = Events::new(&lab.app);
    let result = backup_device(&lab, "SW1").await;
    assert_eq!(result["changed"], 1);
    let kinds: Vec<Value> = events
        .of("config.changed")
        .iter()
        .map(|event| event["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("running"), json!("startup")]);
    let startup = history(&lab.app, &device, "startup").await;
    assert!(startup[0]["changes"].is_null());
}

#[tokio::test]
async fn going_back_to_what_an_older_change_had_left_is_news() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
    changes.record("c1", "Time server", &device, &[("save", true)]);
    let after_c1 = lab.fake("SW1").with(|state| state.startup_config());
    backup_device(&lab, "SW1").await;
    // A person changes and saves something else; the backup sees it.
    configure(&lab, "SW1", &["ntp server 192.0.2.66"], true).await;
    backup_device(&lab, "SW1").await;
    // Then the old configuration is put back. The change is long over: this is somebody's doing.
    load(&lab, "SW1", &after_c1);
    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    let kinds: Vec<Value> = events
        .of("config.changed")
        .iter()
        .map(|event| event["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("running"), json!("startup")]);
}

/// The same, and the clock was a year ahead when the change was made: what it
/// left is not "since the last backup" because of its date.
#[tokio::test]
async fn going_back_is_news_whatever_date_the_change_has() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    let after = apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
    captured_at(&lab.app, after, now() + 365 * DAY);
    changes.record("c1", "Time server", &device, &[("save", true)]);
    let after_c1 = lab.fake("SW1").with(|state| state.startup_config());
    backup_device(&lab, "SW1").await;
    configure(&lab, "SW1", &["ntp server 192.0.2.66"], true).await;
    backup_device(&lab, "SW1").await;
    load(&lab, "SW1", &after_c1);
    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    let kinds: Vec<Value> = events
        .of("config.changed")
        .iter()
        .map(|event| event["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("running"), json!("startup")]);
}

#[tokio::test]
async fn a_version_keeps_the_id_of_its_change_when_nobody_can_name_it() {
    // This build has no change engine at all.
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
    let running = history(&lab.app, &device, "running").await;
    assert_eq!(
        running[0]["changes"],
        json!([{"id": "c1", "role": "after"}])
    );
    backup_device(&lab, "SW1").await;
    let startup = history(&lab.app, &device, "startup").await;
    assert_eq!(
        startup[0]["changes"],
        json!([{"id": "c1", "role": "after"}]),
        "that the change saved it is not known here, so it is not said"
    );
}

#[tokio::test]
async fn the_version_a_change_needs_for_its_way_back_names_that_change() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    let before = history(&lab.app, &device, "running").await[0]["id"].clone();
    // The change engine finds its base stored already and only pins it.
    rpc(
        &lab.app,
        "config.pin",
        json!({"version_id": before, "reason": "needed to roll back change c9"}),
    )
    .await;
    changes.record("c9", "New uplink", &device, &[]);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        rows[0]["changes"],
        json!([{"id": "c9", "role": "before", "title": "New uplink", "state": "applied"}])
    );
}

// ---------------------------------------------------------------- unsaved

/// Lines of a comparison with this tag.
fn tagged(diff: &Value, tag: &str) -> Vec<String> {
    diff["diff"]["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .filter(|line| line["tag"] == tag)
        .map(|line| line["text"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn the_unsaved_lines_can_be_seen_and_are_as_many_as_were_counted() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    load(&lab, "SW1", &format!("{CONFIG}{SECRETS}"));
    configure(
        &lab,
        "SW1",
        &[
            "interface GigabitEthernet0/2",
            "switchport access vlan 20",
            "exit",
            "no ntp server 192.0.2.1",
            "ntp server 192.0.2.9",
            "ntp server 192.0.2.10",
        ],
        false,
    )
    .await;
    backup_device(&lab, "SW1").await;

    let report = rpc(&lab.app, "config.unsaved", json!({})).await;
    let counted = &report["devices"][0];
    let diff = rpc(
        &lab.app,
        "config.diff",
        json!({"device_id": device, "unsaved": true}),
    )
    .await;
    assert_eq!(
        (&diff["diff"]["added"], &diff["diff"]["removed"]),
        (&counted["added"], &counted["removed"])
    );
    assert_eq!(
        (&diff["diff"]["added"], &diff["diff"]["removed"]),
        (&json!(3), &json!(2))
    );
    assert_eq!(
        tagged(&diff, "+"),
        [
            " switchport access vlan 20",
            "ntp server 192.0.2.9",
            "ntp server 192.0.2.10"
        ]
    );
    assert_eq!(
        tagged(&diff, "-"),
        [" switchport access vlan 10", "ntp server 192.0.2.1"]
    );
    // What is saved stands on the left, what the device runs on the right.
    assert_eq!(
        (&diff["a"]["kind"], &diff["b"]["kind"]),
        (&json!("startup"), &json!("running"))
    );
    assert_eq!(
        (&diff["a"]["id"], &diff["b"]["id"]),
        (
            &counted["startup_version_id"],
            &counted["running_version_id"]
        )
    );
    assert_eq!(
        diff["sections"][0]["path"],
        json!(["interface GigabitEthernet0/2"])
    );
    assert_clean("the unsaved lines", &diff);

    // A line number leads to that line of the stored text.
    let running = rpc(
        &lab.app,
        "config.get",
        json!({"version_id": diff["b"]["id"]}),
    )
    .await;
    let text: Vec<&str> = running["text"].as_str().unwrap().lines().collect();
    for line in diff["diff"]["lines"].as_array().unwrap() {
        if let Some(no) = line["new_line"].as_u64() {
            assert_eq!(text[no as usize - 1], line["text"].as_str().unwrap());
        }
    }

    // What is asked for beside it is refused, and not passed over in silence.
    for ask in [
        json!({"unsaved": true, "a": 1, "b": 2}),
        json!({"unsaved": true, "device_id": device, "a": 1, "b": 2}),
        json!({"unsaved": true, "device_id": device, "kind": "startup"}),
    ] {
        let err = lab
            .app
            .rpc("config.diff", ask)
            .await
            .expect_err("only one device has unsaved lines");
        assert_eq!(err.code, "invalid");
    }
}

#[tokio::test]
async fn what_the_two_commands_print_differently_is_not_unsaved() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    // The same configuration, with a comment and other indentation: the texts differ.
    let running = rpc(&lab.app, "config.latest", json!({"device_id": device})).await;
    let text = running["text"].as_str().unwrap();
    let other = format!("! written by hand\n{}", text.replace("\n ", "\n   "));
    let stored = store(&lab.app, &device, "startup", &other);
    lab.app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE docs SET body = json_set(body, '$.captured.startup', ?1) WHERE collection = 'config_backup_status' AND id = ?2",
                rusqlite::params![stored, device],
            )
        })
        .expect("the last backup read this pair");
    let report = rpc(&lab.app, "config.unsaved", json!({})).await;
    assert_eq!(
        (&report["saved"], &report["devices"]),
        (&json!(1), &json!([]))
    );
    let diff = rpc(
        &lab.app,
        "config.diff",
        json!({"device_id": device, "unsaved": true}),
    )
    .await;
    assert_eq!(diff["diff"]["lines"], json!([]));
    assert_eq!(diff["a"]["id"], stored);
}

#[tokio::test]
async fn nothing_is_said_about_saving_on_a_device_that_saves_by_itself() {
    let lab = lab(&["SW1"]).await;
    let mut ids = Vec::new();
    for (name, profile) in [
        ("R1", "mikrotik_routeros"),
        ("XR1", "cisco_xr"),
        ("SW2", "cisco_ios"),
        ("HOST", "linux"),
    ] {
        let created = rpc(
            &lab.app,
            "devices.create",
            json!({"name": name, "address": "192.0.2.9", "profile": profile, "transport": "ssh"}),
        )
        .await;
        ids.push(created["id"].clone());
    }
    let report = rpc(&lab.app, "config.unsaved", json!({"device_ids": ids})).await;
    assert_eq!(
        (&report["saves_itself"], &report["saved"]),
        (&json!(2), &json!(0))
    );
    assert_eq!(
        column(report["not_comparable"].as_array().unwrap(), "name"),
        // One has simply not been read yet, the other has no configuration at all.
        [json!("HOST"), json!("SW2")]
    );
    let rows = rpc(&lab.app, "config.devices", json!({"device_ids": ids})).await;
    let told: Vec<(Value, Value)> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["name"].clone(), row["saves_itself"].clone()))
        .collect();
    assert_eq!(
        told,
        [
            (json!("HOST"), json!(false)),
            (json!("R1"), json!(true)),
            (json!("SW2"), json!(false)),
            (json!("XR1"), json!(true)),
        ]
    );
    let refused = lab
        .app
        .rpc("config.diff", json!({"device_id": "R1", "unsaved": true}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "invalid");
    assert!(
        refused.message.contains("keeps what is entered by itself"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn unsaved_lines_that_cannot_be_known_are_refused_with_the_reason() {
    let lab = lab(&["SW1"]).await;
    let ask = json!({"device_id": lab.id("SW1"), "unsaved": true});
    let err = lab
        .app
        .rpc("config.diff", ask.clone())
        .await
        .expect_err("nothing was ever read");
    assert_eq!(err.code, "invalid");
    assert!(
        err.message.contains("`SW1`") && err.message.contains("no backup yet"),
        "{err}"
    );

    backup(&lab, json!({"kinds": ["running"]}))
        .await
        .expect("the job runs");
    let err = lab
        .app
        .rpc("config.diff", ask)
        .await
        .expect_err("there is no startup configuration");
    assert!(err.message.contains("startup-config"), "{err}");
}

// ------------------------------------------------------------- two devices

#[tokio::test]
async fn two_devices_are_compared_without_their_own_names() {
    let lab = lab(&["SW1", "SW2"]).await;
    let left = format!(
        "{}interface Vlan99\n ip address 10.0.99.11 255.255.255.0\n",
        CONFIG.replace("uplink to CORE1", "link to SW2")
    );
    let right = left
        .replace("link to SW2", "link to SW1")
        .replace("hostname SW1", "hostname SW2")
        .replace("10.0.99.11", "10.0.99.12")
        .replace("switchport access vlan 10", "switchport access vlan 20");
    store(&lab.app, &lab.id("SW1"), "running", &left);
    store(&lab.app, &lab.id("SW2"), "running", &right);
    let sides = |hide: bool| json!({"a": {"device_id": "SW1"}, "b": {"device_id": "SW2"}, "hide_own": hide});

    let whole = rpc(&lab.app, "config.compare", sides(false)).await;
    assert_eq!(
        (&whole["diff"]["added"], &whole["diff"]["removed"]),
        (&json!(4), &json!(4))
    );
    assert!(whole["own"].is_null(), "nothing was set aside");

    let compared = rpc(&lab.app, "config.compare", sides(true)).await;
    assert_eq!(tagged(&compared, "+"), [" switchport access vlan 20"]);
    assert_eq!(tagged(&compared, "-"), [" switchport access vlan 10"]);
    assert_eq!(
        (&compared["diff"]["added"], &compared["diff"]["removed"]),
        (&json!(1), &json!(1))
    );
    // What was set aside is said, with both texts and where they stand.
    let own = compared["own"]["lines"].as_array().unwrap();
    assert_eq!(
        column(own, "old"),
        [
            "hostname SW1",
            " description link to SW2",
            " ip address 10.0.99.11 255.255.255.0"
        ]
        .map(Value::from)
    );
    assert_eq!(
        column(own, "new"),
        [
            "hostname SW2",
            " description link to SW1",
            " ip address 10.0.99.12 255.255.255.0"
        ]
        .map(Value::from)
    );
    assert_eq!(
        (&own[0]["old_line"], &own[0]["new_line"]),
        (&json!(2), &json!(2))
    );
    assert_eq!(compared["own"]["a"]["names"], json!(["SW1"]));
    assert_eq!(compared["own"]["b"]["addresses"], json!(["10.0.99.12/24"]));
    assert_eq!(compared["sections"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_device_compared_with_its_own_past_has_no_names_to_hide() {
    let lab = lab(&["SW1"]).await;
    let a = store(&lab.app, &lab.id("SW1"), "running", CONFIG);
    let b = store(
        &lab.app,
        &lab.id("SW1"),
        "running",
        &CONFIG.replace("hostname SW1", "hostname SW2"),
    );
    let compared = rpc(
        &lab.app,
        "config.compare",
        json!({"a": {"version_id": a}, "b": {"version_id": b}, "hide_own": true}),
    )
    .await;
    assert_eq!(
        compared["diff"]["added"], 1,
        "a device that was renamed has changed"
    );
    assert!(compared["own"].is_null());
}

// --------------------------------------------------------------- deleting

#[tokio::test]
async fn a_pinned_version_says_why() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    let first = store(&lab.app, &device, "running", "hostname SW1\n");
    store(&lab.app, &device, "running", "hostname SW1\nvlan 10\n");

    // A pin without a word about why is one nobody dares to take off later.
    let refused = lab
        .app
        .rpc("config.pin", json!({"version_id": first, "reason": "  "}))
        .await
        .expect_err("a pin needs its reason");
    assert_eq!(refused.code, "invalid");

    let mut events = Events::new(&lab.app);
    for reason in ["before the core\n swap", "the audit asks for it"] {
        rpc(
            &lab.app,
            "config.pin",
            json!({"version_id": first, "reason": reason}),
        )
        .await;
    }
    // Whoever else has the history open hears of it.
    assert_eq!(
        events.of("config.pinned").first(),
        Some(&json!({"version_id": first, "device_id": device, "pinned": true}))
    );
    let pinned = &history(&lab.app, &device, "running").await[1];
    assert_eq!(pinned["pinned"], true);
    assert_eq!(
        pinned["pin_reasons"],
        json!(["before the core swap", "the audit asks for it"])
    );
    assert!(
        audits(&lab.app, "config.pin")
            .iter()
            .any(|entry| entry.message.ends_with("before the core swap"))
    );

    // Taking off a reason nobody gave changes nothing, and is nothing that happened.
    rpc(
        &lab.app,
        "config.unpin",
        json!({"version_id": first, "reason": "before the cable swap"}),
    )
    .await;
    assert_eq!(audits(&lab.app, "config.unpin").len(), 0);

    // Each reason is its own pin: whoever takes theirs off leaves the other's.
    let left = rpc(
        &lab.app,
        "config.unpin",
        json!({"version_id": first, "reason": "before the core swap"}),
    )
    .await;
    assert_eq!(left["pinned"], true);
    assert_eq!(left["pin_reasons"], json!(["the audit asks for it"]));
    let deletion = rpc(&lab.app, "config.delete", json!({"version_ids": [first]})).await;
    assert_eq!(deletion["kept_pinned"], json!([first]));
}

#[tokio::test]
async fn old_versions_can_go_and_the_pinned_and_the_newest_stay() {
    let lab = lab(&["SW1", "SW2"]).await;
    let device = lab.id("SW1");
    let ids: Vec<i64> = (1..=5)
        .map(|n| store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n")))
        .collect();
    let other = store(&lab.app, &lab.id("SW2"), "running", CONFIG);
    rpc(
        &lab.app,
        "config.pin",
        json!({"version_id": ids[1], "reason": "acceptance test"}),
    )
    .await;

    // First what would happen, without anything happening.
    let mut events = Events::new(&lab.app);
    let all = json!({"version_ids": ids.clone(), "dry_run": true});
    let would = rpc(&lab.app, "config.delete", all).await;
    assert_eq!(
        (&would["deleted"], &would["dry_run"]),
        (&json!(3), &json!(true))
    );
    assert_eq!(would["kept_pinned"], json!([ids[1]]));
    assert_eq!(
        would["kept_newest"],
        json!([ids[4]]),
        "the next backup is compared with it"
    );
    assert_eq!(
        column(would["versions"].as_array().unwrap(), "number"),
        [json!(1), json!(3), json!(4)]
    );
    assert_eq!(history(&lab.app, &device, "running").await.len(), 5);
    assert!(events.drain().is_empty() && audits(&lab.app, "config.delete").is_empty());

    let done = rpc(
        &lab.app,
        "config.delete",
        json!({"version_ids": ids.clone()}),
    )
    .await;
    assert_eq!(
        (&done["deleted"], &done["dry_run"]),
        (&json!(3), &json!(false))
    );
    assert_eq!(
        done["versions"], would["versions"],
        "what was announced is what went"
    );
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "id"), [json!(ids[4]), json!(ids[1])]);
    assert_eq!(
        events.of("config.deleted"),
        [json!({"device_ids": [device], "version_ids": [ids[0], ids[2], ids[3]]})]
    );
    let audit = audits(&lab.app, "config.delete");
    assert_eq!(audit.len(), 1);
    assert_eq!(
        audit[0].message,
        "Deleted versions 1, 3, 4 of the running-config of `SW1`"
    );
    assert_eq!(audit[0].device_id.as_deref(), Some(device.as_str()));

    // One id that is not there, and nothing of the request happens.
    let err = lab
        .app
        .rpc("config.delete", json!({"version_ids": [other, 9999]}))
        .await
        .expect_err("there is no version 9999");
    assert_eq!(err.code, "not_found");
    assert_eq!(history(&lab.app, &lab.id("SW2"), "running").await.len(), 1);
}

#[tokio::test]
async fn a_deletion_whose_limit_is_misspelt_deletes_nothing() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for n in 1..=3 {
        store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n"));
    }
    // Without the word that was meant, each of these says "the whole history".
    for misspelt in [
        json!({"device_id": device, "replaced_befor": 5}),
        json!({"device_id": device, "kinds": ["startup"]}),
        json!({"device_id": device, "dryRun": true}),
    ] {
        let err = lab
            .app
            .rpc("config.delete", misspelt.clone())
            .await
            .expect_err("a word it does not know");
        assert_eq!(err.code, "invalid", "{misspelt}");
        assert!(err.message.contains("unknown field"), "{}", err.message);
    }
    assert_eq!(history(&lab.app, &device, "running").await.len(), 3);
}

#[tokio::test]
async fn what_was_in_force_after_the_day_can_still_be_looked_up() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for n in 1..=4 {
        let id = store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n"));
        captured_at(&lab.app, id, 1_000 * n);
        let id = store(&lab.app, &device, "startup", &format!("{CONFIG}vlan {n}\n"));
        captured_at(&lab.app, id, 1_000 * n);
    }
    // Version 2 came before 2500 and was in force until 3000.
    let gone = rpc(
        &lab.app,
        "config.delete",
        json!({"device_id": device, "kind": "running", "replaced_before": 2500}),
    )
    .await;
    assert_eq!(gone["deleted"], 1);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(4), json!(3), json!(2)]);
    assert_eq!(
        history(&lab.app, &device, "startup").await.len(),
        4,
        "the other history was not named"
    );

    // However late the day, the newest one was never replaced.
    let gone = rpc(
        &lab.app,
        "config.delete",
        json!({"device_id": device, "replaced_before": i64::MAX}),
    )
    .await;
    assert_eq!(gone["deleted"], 5);
    let audit = audits(&lab.app, "config.delete");
    assert_eq!(
        audit[1].message,
        "Deleted versions 2, 3 of the running-config and versions 1 to 3 of the startup-config of `SW1`"
    );

    for params in [
        json!({"version_ids": []}),
        json!({"version_ids": [1], "replaced_before": 5}),
        json!({"version_ids": [1], "device_id": device}),
        json!({"replaced_before": 5}),
    ] {
        let err = lab
            .app
            .rpc("config.delete", params.clone())
            .await
            .expect_err("it is not clear what is meant");
        assert_eq!(err.code, "invalid", "{params}");
    }
}

const DAY: i64 = 86_400_000;

fn now() -> i64 {
    nocturne_app::util::now_ms()
}

/// The computer's clock was a year ahead for an hour, and two backups fell into it.
#[tokio::test]
async fn a_version_dated_in_the_future_is_neither_the_newest_nor_what_age_is_measured_by() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for (n, days) in [(1, -200), (2, -150), (3, 365), (4, 365), (5, -100), (6, -1)] {
        let id = store(
            &lab.app,
            &device,
            "running",
            &format!(
                "{CONFIG}vlan {n}
"
            ),
        );
        captured_at(&lab.app, id, now() + days * DAY);
    }
    let devices = rpc(&lab.app, "config.devices", json!({})).await;
    assert_eq!(devices[0]["running"]["number"], 6);

    // Version 1 ended 150 days ago. Of 2, 3 and 4 nobody can say when; 5 lasted until yesterday.
    let old = json!({"device_id": device, "kind": "running", "replaced_before": now() - 90 * DAY});
    assert_eq!(rpc(&lab.app, "config.delete", old).await["deleted"], 1);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(
        column(&rows, "number"),
        [json!(6), json!(5), json!(4), json!(3), json!(2)]
    );
    // Today's date does not wait for the year to pass.
    let old = json!({"device_id": device, "kind": "running", "replaced_before": now() - DAY / 2});
    let gone = rpc(&lab.app, "config.delete", old).await;
    assert_eq!(
        column(gone["versions"].as_array().unwrap(), "number"),
        [json!(5)]
    );

    // The newest is the newest by its number, also for whoever names what is to go.
    let ids: Vec<Value> = column(&history(&lab.app, &device, "running").await, "id");
    let gone = rpc(&lab.app, "config.delete", json!({"version_ids": ids})).await;
    assert_eq!(gone["kept_newest"], json!([ids[0]]));
    assert_eq!(
        column(&history(&lab.app, &device, "running").await, "number"),
        [json!(6)]
    );
}

/// The other way round: an empty battery, and the clock started in 1970.
#[tokio::test]
async fn a_version_replaced_while_the_clock_was_behind_is_not_old() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for (n, at) in [
        (1, now() - 200 * DAY),
        (2, now() - 2 * DAY),
        (3, 1_000),
        (4, 2_000),
        (5, now() - DAY),
    ] {
        let id = store(
            &lab.app,
            &device,
            "running",
            &format!(
                "{CONFIG}vlan {n}
"
            ),
        );
        captured_at(&lab.app, id, at);
    }
    let old = json!({"device_id": device, "kind": "running", "replaced_before": now() - 90 * DAY});
    let gone = rpc(&lab.app, "config.delete", old).await;
    assert_eq!(
        gone["deleted"], 0,
        "the first one was there two days ago: {gone}"
    );
}

#[tokio::test]
async fn a_backup_after_the_clock_was_ahead_announces_only_what_is_news() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    let ahead = lab.fake("SW1").with(|state| state.running_config());
    let first = history(&lab.app, &device, "running").await[0]["id"]
        .as_i64()
        .unwrap();
    captured_at(&lab.app, first, now() + 365 * DAY);
    configure(&lab, "SW1", &["ntp server 192.0.2.66"], false).await;
    backup_device(&lab, "SW1").await;
    assert_eq!(history(&lab.app, &device, "running").await.len(), 2);

    // The same text again is the same version, although a later date stands beside another.
    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    assert_eq!(events.of("config.changed"), Vec::<Value>::new());
    assert_eq!(history(&lab.app, &device, "running").await.len(), 2);

    // And what the misdated version holds is news when the device has it again.
    load(&lab, "SW1", &ahead);
    backup_device(&lab, "SW1").await;
    assert_eq!(events.of("config.changed").len(), 1);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(3), json!(2), json!(1)]);
    assert_eq!(rows[0]["sha256"], rows[2]["sha256"]);
    let text = rpc(&lab.app, "config.latest", json!({"device_id": device})).await;
    assert_eq!(text["version"]["number"], 3);
}

/// Seen once while the clock was ahead, a version must not look freshly read for a year.
#[tokio::test]
async fn when_a_version_was_last_seen_is_what_the_last_backup_says() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    lab.app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE config_meta SET last_seen = ?1",
                rusqlite::params![now() + 365 * DAY],
            )
        })
        .expect("the time is set");
    backup_device(&lab, "SW1").await;
    let rows = history(&lab.app, &device, "running").await;
    assert!(rows[0]["last_seen"].as_i64().unwrap() <= now());
}

/// Between our save and the next backup somebody else entered a line, with and
/// without saving it.
#[tokio::test]
async fn a_line_entered_by_hand_right_after_a_change_is_news() {
    for saved in [false, true] {
        let (lab, changes) = lab_with_changes(&["SW1"]).await;
        let device = lab.id("SW1");
        backup_device(&lab, "SW1").await;
        apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
        changes.record("c1", "Time server", &device, &[("save", true)]);
        configure(&lab, "SW1", &["ntp server 192.0.2.66"], saved).await;
        let mut events = Events::new(&lab.app);
        backup_device(&lab, "SW1").await;
        let changed: Vec<Value> = events
            .of("config.changed")
            .iter()
            .map(|event| event["kind"].clone())
            .collect();
        let expected: &[&str] = if saved {
            &["running", "startup"]
        } else {
            &["running"]
        };
        assert_eq!(changed, expected, "saved: {saved}");
        let newest = &history(&lab.app, &device, "running").await[0];
        assert_eq!(newest["added"], 1, "one line, and it is the colleague's");
        assert!(newest["changes"].is_null(), "it is nobody's change of ours");
    }
}

/// What was there before cannot be read: the backup is good all the same.
#[tokio::test]
async fn a_change_against_a_damaged_version_is_announced_without_a_count() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    lab.app
        .store()
        .with(|conn| conn.execute("UPDATE configs SET content = x'00'", []))
        .expect("the texts are damaged");
    configure(&lab, "SW1", &["ntp server 192.0.2.66"], false).await;
    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    let changed = events.of("config.changed");
    assert_eq!(changed.len(), 1);
    assert!(changed[0]["added"].is_null() && changed[0]["removed"].is_null());
    assert_eq!(history(&lab.app, &device, "running").await.len(), 2);
}

/// The device still has what was stored, so the stored copy can be made good.
/// "Unchanged" of a backup nobody can read would be said every night anew.
#[tokio::test]
async fn a_backup_makes_a_damaged_copy_of_the_same_configuration_good() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    let latest = json!({"device_id": device, "redact": false});
    let stored = rpc(&lab.app, "config.latest", latest.clone()).await;
    lab.app
        .store()
        .with(|conn| conn.execute("UPDATE configs SET content = x'00'", []))
        .expect("the texts are damaged");
    lab.app
        .rpc("config.latest", latest.clone())
        .await
        .expect_err("there is no text to show");

    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    assert_eq!(events.of("config.changed"), Vec::<Value>::new());
    let now = rpc(&lab.app, "config.latest", latest).await;
    assert_eq!(now["text"], stored["text"]);
    assert_eq!(now["version"]["id"], stored["version"]["id"]);
    assert_eq!(history(&lab.app, &device, "running").await.len(), 1);
}

/// Whether the startup configuration is what a change saved cannot be told:
/// then it is news, and the backup that read it is a good one.
#[tokio::test]
async fn a_saved_copy_whose_change_left_a_damaged_text_is_announced() {
    let (lab, changes) = lab_with_changes(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    let left = apply_change(&lab, "SW1", "c1", &["ntp server 192.0.2.1"], true).await;
    changes.record("c1", "Time server", &device, &[("save", true)]);
    // Somebody's own line came after it, so the next backup does not read that text anew.
    configure(&lab, "SW1", &["ntp server 192.0.2.66"], false).await;
    lab.app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE configs SET content = x'00' WHERE id = ?1",
                rusqlite::params![left],
            )
        })
        .expect("the text is damaged");

    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    let kinds: Vec<Value> = events
        .of("config.changed")
        .iter()
        .map(|event| event["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("running"), json!("startup")]);
    assert_eq!(events.of("config.saved"), Vec::<Value>::new());
    assert_eq!(history(&lab.app, &device, "startup").await.len(), 2);
}

/// Somebody deletes the whole history in the moment in which a backup writes to it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_backup_during_a_deletion_stores_what_it_read() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    for _ in 0..200 {
        store(&lab.app, &device, "running", CONFIG);
        let (app, id) = (lab.app.clone(), device.clone());
        let deleting =
            tokio::spawn(async move { rpc(&app, "config.delete", json!({"device_id": id})).await });
        let (app, id) = (lab.app.clone(), device.clone());
        let storing = tokio::task::spawn_blocking(move || {
            versions::store_fetched(&app, &id, Kind::Running, CONFIG, "manual")
        });
        deleting.await.expect("the deletion ends");
        storing
            .await
            .expect("the backup ends")
            .expect("what was read is stored");
    }
}

/// What `config.devices` knows about the kinds of which nothing is stored.
async fn absent(app: &App, device_id: &str) -> Value {
    rpc(app, "config.devices", json!({"device_ids": [device_id]})).await[0]["absent"].clone()
}

#[tokio::test]
async fn what_was_deleted_is_not_called_never_captured() {
    let lab = lab(&["SW1", "SW2"]).await;
    let device = lab.id("SW1");
    assert_eq!(
        absent(&lab.app, &device).await,
        Value::Null,
        "nobody has looked"
    );

    let only_running = json!({"device_ids": [device], "kinds": ["running"]});
    backup(&lab, only_running).await.expect("the job runs");
    assert_eq!(
        absent(&lab.app, &device).await,
        json!({"startup": {
            "deleted": false,
            "note": "the startup-config was not asked for in the last backup",
        }})
    );

    backup_device(&lab, "SW1").await;
    assert_eq!(
        absent(&lab.app, &device).await,
        Value::Null,
        "both are stored"
    );
    configure(&lab, "SW1", &["ntp server 192.0.2.1"], false).await;
    backup_device(&lab, "SW1").await;

    let of_one = json!({"device_id": device, "kind": "running"});
    rpc(&lab.app, "config.delete", of_one).await;
    assert_eq!(
        absent(&lab.app, &device).await,
        json!({"running": {"deleted": true, "last_number": 2}})
    );
    rpc(&lab.app, "config.delete", json!({"device_id": device})).await;
    let both = json!({
        "running": {"deleted": true, "last_number": 2},
        "startup": {"deleted": true, "last_number": 1},
    });
    assert_eq!(absent(&lab.app, &device).await, both);
    assert_eq!(absent(&lab.app, &lab.id("SW2")).await, Value::Null);

    // Stored and deleted before versions had numbers: the last backup still says that it was there.
    lab.app
        .store()
        .with(|conn| conn.execute("DELETE FROM config_counters", []))
        .expect("the counters are cleared");
    assert_eq!(
        absent(&lab.app, &device).await,
        json!({"running": {"deleted": true}, "startup": {"deleted": true}})
    );
}

#[tokio::test]
async fn a_pinned_version_left_alone_is_not_taken_for_what_the_device_has_now() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    let ids: Vec<i64> = (1..=3)
        .map(|n| store(&lab.app, &device, "running", &format!("{CONFIG}vlan {n}\n")))
        .collect();
    store(&lab.app, &device, "startup", CONFIG);
    rpc(
        &lab.app,
        "config.pin",
        json!({"version_id": ids[0], "reason": "acceptance test"}),
    )
    .await;

    // What is shown before the button is pressed, and what it does.
    for dry_run in [true, false] {
        let gone = rpc(
            &lab.app,
            "config.delete",
            json!({"device_id": device, "dry_run": dry_run}),
        )
        .await;
        assert_eq!(
            (&gone["kept_pinned"], &gone["kept_newest"], &gone["deleted"]),
            (&json!([ids[0]]), &json!([ids[2]]), &json!(2)),
            "dry run: {dry_run}"
        );
    }
    let running = history(&lab.app, &device, "running").await;
    assert_eq!(column(&running, "number"), [json!(3), json!(1)]);
    assert!(
        history(&lab.app, &device, "startup").await.is_empty(),
        "nothing of this history was to stay, so all of it went"
    );
    // The search looks at what the device had last, and not at last spring.
    let found = rpc(&lab.app, "config.search", json!({"query": "vlan 1"})).await;
    assert!(
        found["matches"]
            .as_array()
            .unwrap()
            .iter()
            .all(|hit| hit["line"] != "vlan 1"),
        "{found}"
    );
}

#[tokio::test]
async fn a_backup_after_deleting_everything_starts_the_history_over() {
    let lab = lab(&["SW1"]).await;
    let device = lab.id("SW1");
    backup_device(&lab, "SW1").await;
    configure(&lab, "SW1", &["ntp server 192.0.2.1"], true).await;
    backup_device(&lab, "SW1").await;
    let gone = rpc(&lab.app, "config.delete", json!({"device_id": device})).await;
    assert_eq!(
        (&gone["deleted"], &gone["kept_newest"]),
        (&json!(4), &json!([]))
    );
    let mut events = Events::new(&lab.app);
    backup_device(&lab, "SW1").await;
    assert_eq!(events.of("config.first_backup").len(), 2);
    let rows = history(&lab.app, &device, "running").await;
    assert_eq!(column(&rows, "number"), [json!(3)]);
}
