//! Somebody locks the vault while a change is being made.
//!
//! What the change needs is in hand by then: the session it opened, the
//! backup it took, the commands that undo it. Only a session that is lost
//! needs the password again, and then the device's own timer is what is left.

mod common;

use common::*;
use serde_json::{Value, json};

const MASTER: &str = "correct horse battery";

fn desk_change() -> Value {
    json!({"type": "lines", "lines": [
        "interface GigabitEthernet0/2",
        "description desk 14",
        "switchport voice vlan 20",
        "exit",
    ]})
}

/// A switch behind a real SSH server, so that logging in to it takes the
/// password in the vault, and a vault that is locked as soon as the change
/// has logged in to it.
async fn locked_once_connected(
    options: Value,
    prepare: impl FnOnce(&nocturne_app::testing::FakeDevice),
) -> (nocturne_app::testing::Lab, Value) {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let (id, server) = production(&lab, "SW1", "EDGE1").await;
    let change = planned(app, &id, desk_change(), options).await;
    app.rpc("vault.set_password", json!({"new": MASTER}))
        .await
        .expect("a master password");
    prepare(lab.fake("SW1"));
    let vault = app.clone();
    when_step(app, "connect", move || {
        vault.vault().lock();
    });
    let applied = apply(app, &change).await;
    assert!(app.vault().is_locked(), "it was locked in the middle");
    drop(server);
    (lab, applied)
}

fn step_details(change: &Value, name: &str) -> Vec<String> {
    change["targets"][0]["result"]["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .filter(|step| step["name"] == name)
        .map(|step| step["detail"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn a_change_is_finished_in_the_session_it_has_when_the_vault_is_locked_meanwhile() {
    let (lab, applied) = locked_once_connected(json!({"guard_minutes": 10}), |_| ()).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    let steps = steps(&applied);
    assert!(!steps.contains(&"reconnect".to_string()), "{steps:?}");
    lab.fake("SW1").with(|state| {
        assert_eq!((state.reload_armed, state.reload_cancelled), (1, 1));
        assert!(state.saved());
    });
}

#[tokio::test]
async fn a_change_that_fails_its_checks_is_undone_although_the_vault_was_locked_meanwhile() {
    let mut before = String::new();
    let (lab, applied) = locked_once_connected(
        json!({"guard_minutes": 10, "verify": {"pings": ["10.0.0.1"]}}),
        |fake| {
            fake.with(|state| state.unreachable.push("10.0.0.1".into()));
            before = fake.running_config();
        },
    )
    .await;
    assert_eq!(target_state(&applied), "rolled_back", "{applied:#}");
    assert_eq!(lab.fake("SW1").running_config(), before);
    lab.fake("SW1")
        .with(|state| assert_eq!(state.reload_in, None, "nothing is left to go off"));
    assert!(!lab.fake("SW1").seen().contains(&"write memory".to_string()));
}

#[tokio::test]
async fn a_session_lost_behind_a_locked_vault_leaves_the_guard_armed_and_the_record_says_why() {
    let (lab, applied) = locked_once_connected(json!({"guard_minutes": 10}), |fake| {
        fake.with(|state| state.drop_on = Some("switchport voice vlan 20".into()));
    })
    .await;
    assert_eq!(target_state(&applied), "guard_fired", "{applied:#}");
    assert_eq!(applied["state"], "failed");
    let tried = step_details(&applied, "reconnect");
    assert!(
        !tried.is_empty() && tried.iter().all(|said| said.contains("vault is locked")),
        "{tried:?}"
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10), "the guard is still armed");
        assert_eq!(state.reload_cancelled, 0);
        assert!(!state.saved());
    });
}

#[tokio::test]
async fn a_device_whose_turn_comes_behind_the_lock_is_left_alone_and_the_record_says_why() {
    let lab = lab(&["SW1", "SW2"]).await;
    let app = &lab.app;
    impatient(app).await;
    let (first, _one) = production(&lab, "SW1", "EDGE1").await;
    let (second, _two) = production(&lab, "SW2", "EDGE2").await;
    let created = app
        .rpc(
            "changes.create",
            json!({"title": "desks", "targets": [
                {"device_id": first, "intent": desk_change()},
                {"device_id": second, "intent": desk_change()},
            ]}),
        )
        .await
        .expect("create");
    let id = created["id"].as_str().expect("id").to_string();
    run_job(app, "changes.plan", json!({"id": id})).await;
    let change = app.rpc("changes.get", json!({"id": id})).await.unwrap();
    app.rpc("vault.set_password", json!({"new": MASTER}))
        .await
        .expect("a master password");
    lab.fake("SW2").clear_seen();
    let vault = app.clone();
    when_step(app, "connect", move || {
        vault.vault().lock();
    });

    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    assert_eq!(applied["state"], "partially_applied");
    let error = applied["targets"][1]["result"]["error"].as_str().unwrap();
    assert!(error.contains("vault is locked"), "{error}");
    assert!(lab.fake("SW2").seen().is_empty(), "nobody logged in to it");
}
