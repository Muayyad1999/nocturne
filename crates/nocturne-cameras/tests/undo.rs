//! A step is done whole or not at all, and taken back whole or not at all.

mod common;

use common::*;
use nocturne_app::model::collections::CREDENTIALS;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

impl Net {
    async fn step_back(&self, saved: &Value) -> Value {
        self.rpc("cameras.undo", json!({"step": saved["step"]}))
            .await
    }

    /// A camera whose login is gone from the vault behind everybody's back,
    /// and the entry, to put it back. The inventory refuses every write to
    /// such a device.
    async fn camera_nobody_can_write(&self, row: Value) -> (String, String, Value) {
        let entry = self
            .rpc(
                "credentials.create",
                json!({"name": "Viewer", "username": "v", "password": "x"}),
            )
            .await;
        let entry_id = entry["id"].as_str().unwrap().to_string();
        let mut row = row;
        row["credential_id"] = json!(entry_id);
        let id = self.camera(row).await;
        let kept: Value = self
            .app
            .store()
            .require(CREDENTIALS, &entry_id, "entry")
            .unwrap();
        self.app.store().delete(CREDENTIALS, &entry_id).unwrap();
        (id, entry_id, kept)
    }
}

#[tokio::test]
async fn a_step_refused_at_its_second_camera_leaves_the_first_as_it_was() {
    let net = net();
    let a = net
        .camera(json!({"name": "A", "address": "192.0.2.1", "tags": ["east"]}))
        .await;
    let b = net.camera(json!({"name": "B", "notes": "of b"})).await;
    let (c, entry_id, entry) = net
        .camera_nobody_can_write(json!({"name": "C", "address": "192.0.2.3"}))
        .await;
    let before = net.rpc("cameras.list", json!({})).await;
    let rev = async |id: &str| net.row(id).await["rev"].clone();
    let rows = json!([
        // These two change names, which takes a third one in between.
        {"device_id": a, "rev": rev(&a).await,
         "set": {"name": "B", "address": "", "tags": ["west"], "number": 1}},
        {"device_id": b, "rev": rev(&b).await, "set": {"name": "A", "notes": "new"}},
        {"device_id": c, "rev": rev(&c).await, "set": {"notes": "never written"}},
    ]);
    let err = net.refused("cameras.save", json!({"rows": rows})).await;
    assert!(err.message.starts_with("C: "), "{err:?}");
    assert_eq!(err.details.unwrap()["device_id"], c);

    let after = net.rpc("cameras.list", json!({})).await;
    for (was, is) in before["rows"]
        .as_array()
        .unwrap()
        .iter()
        .zip(after["rows"].as_array().unwrap())
    {
        for field in ["name", "address", "tags", "number", "state"] {
            assert_eq!(was[field], is[field], "{field} of {}", was["name"]);
        }
    }
    let device = net.rpc("devices.get", json!({"id": a})).await;
    assert_eq!(device["monitor"]["enabled"], true);

    // With the entry back, the same press works, and is one step.
    net.app.store().put(CREDENTIALS, &entry_id, &entry).unwrap();
    let mut rows = rows;
    for (row, id) in rows.as_array_mut().unwrap().iter_mut().zip([&a, &b, &c]) {
        row["rev"] = rev(id).await;
    }
    let saved = net.rpc("cameras.save", json!({"rows": rows})).await;
    assert_eq!(saved["conflicts"], json!([]));
    assert_eq!(net.row(&a).await["name"], "B");
}

/// A list added one camera and filled something into another. If that other
/// one cannot be written, the added one may not be gone with the step half
/// taken back.
#[tokio::test]
async fn an_undo_that_is_refused_has_taken_nothing_away() {
    let net = net();
    let (gate, entry_id, entry) = net
        .camera_nobody_can_write(json!({"name": "Gate", "mac": mac(14)}))
        .await;
    net.app.store().put(CREDENTIALS, &entry_id, &entry).unwrap();
    let list = net
        .add(json!({"how": "import", "rows": [
            {"mac": mac(14), "address": "192.0.2.14"},
            {"name": "Yard", "address": "192.0.2.15"},
        ]}))
        .await;
    assert_eq!(net.row(&gate).await["address"], "192.0.2.14", "{list:#}");

    net.app.store().delete(CREDENTIALS, &entry_id).unwrap();
    net.refused("cameras.undo", json!({"step": list["step"]}))
        .await;
    assert_eq!(
        net.names(json!({"sort": "name"})).await,
        ["Gate", "Yard"],
        "nothing is gone"
    );
    assert_eq!(net.row(&gate).await["address"], "192.0.2.14");

    // And the same step is taken back once nothing is in its way.
    net.app.store().put(CREDENTIALS, &entry_id, &entry).unwrap();
    let undone = net.step_back(&list).await;
    assert_eq!(undone["removed"].as_array().unwrap().len(), 1, "{undone:#}");
    assert_eq!(net.names(json!({})).await, ["Gate"]);
    assert!(net.row(&gate).await["address"].is_null());
    let device = net.rpc("devices.get", json!({"id": gate})).await;
    assert_eq!(device["monitor"]["enabled"], false, "as it was");
}

#[tokio::test]
async fn what_others_hang_on_stays_when_the_list_it_came_with_is_taken_back() {
    let net = net();
    let list = net
        .add(json!({
            "boxes": [{"name": "ATTIC-B"}],
            "rows": [
                {"name": "NVR-1", "kind": "recorder", "address": "192.0.2.100"},
                {"name": "Jump", "address": "192.0.2.101"},
                {"name": "Gone", "address": "192.0.2.102"},
            ],
        }))
        .await;
    let id = |at: usize| list["added"][at]["device_id"].clone();
    net.add(json!({"channels": [{"recorder_id": id(0), "channel": 5}]}))
        .await;
    net.camera(json!({"name": "Stairs", "hangs_on": "ATTIC-B port 3"}))
        .await;
    net.rpc(
        "devices.create",
        json!({"name": "far", "address": "203.0.113.1", "jump_device_id": id(1)}),
    )
    .await;
    let undone = net.step_back(&list).await;
    assert_eq!(undone["removed"], json!([id(2)]), "{undone:#}");
    assert_eq!(undone["kept"].as_array().unwrap().len(), 3, "{undone:#}");
}

#[tokio::test]
async fn an_address_taken_away_and_given_back_is_watched_again() {
    let net = net();
    let id = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    let watched = async || {
        net.rpc("devices.get", json!({"id": id})).await["monitor"]["enabled"]
            .as_bool()
            .unwrap()
    };
    assert!(watched().await);
    let cleared = net.save(&id, json!({"address": ""})).await;
    assert!(!watched().await, "there is nothing to ask");
    net.step_back(&cleared).await;
    assert_eq!(net.row(&id).await["address"], "192.0.2.14");
    assert!(watched().await);

    // Where the address is not written because somebody else has just written
    // another one, it goes on being watched too.
    let rev = net.row(&id).await["rev"].clone();
    net.save(&id, json!({"address": "192.0.2.15"})).await;
    let saved = net
        .rpc(
            "cameras.save",
            json!({"rows": [{"device_id": id, "rev": rev, "set": {"address": ""}}]}),
        )
        .await;
    assert_eq!(saved["conflicts"][0]["field"], "address");
    assert!(
        saved.get("step").is_none(),
        "nothing was written: {saved:#}"
    );
    assert!(watched().await);
}

#[tokio::test]
async fn tags_typed_with_their_sign_are_taken_back_like_any_other() {
    let net = net();
    let id = net.camera(json!({"name": "Gate", "tags": ["old"]})).await;
    let saved = net
        .save(&id, json!({"tags": ["#roof", "roof", "east"]}))
        .await;
    assert_eq!(net.row(&id).await["tags"], json!(["roof", "east"]));
    let undone = net.step_back(&saved).await;
    assert_eq!(undone["conflicts"], json!([]), "{undone:#}");
    assert_eq!(net.row(&id).await["tags"], json!(["old"]));
}

/// A device that was here as something else is made a camera by a wrong press.
/// What it was before is a word of the inventory, and no kind of camera.
#[tokio::test]
async fn a_switch_made_a_camera_by_mistake_is_a_switch_again() {
    let net = net();
    for role in ["access", "core", ""] {
        let made = net
            .rpc(
                "devices.create",
                json!({"name": format!("SW-{role}"), "address": "198.51.100.9", "role": role}),
            )
            .await;
        let id = made["id"].as_str().unwrap();
        let saved = net
            .rpc(
                "cameras.save",
                json!({"rows": [{"device_id": id, "rev": made["updated_at"],
                                 "set": {"kind": "camera", "number": 7}}]}),
            )
            .await;
        assert_eq!(net.row(id).await["number"], 7, "{saved:#}");
        let undone = net.step_back(&saved).await;
        assert_eq!(undone["conflicts"], json!([]), "{undone:#}");
        let device = net.rpc("devices.get", json!({"id": id})).await;
        assert_eq!(device["role"].as_str().unwrap_or_default(), role);
        net.rpc("devices.delete", json!({"ids": [id]})).await;
    }
}
