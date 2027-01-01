//! Whatever something was once called leads to it.

use pretty_assertions::assert_eq;
use serde_json::json;

use crate::common::{World, problems, text, until};

#[tokio::test]
async fn a_renamed_room_is_found_by_its_old_name() {
    let world = World::new();
    world.campus().await;
    let of = text(&world.get("Closet 2A").await["ref"]);
    world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "name": "Riser West", "number": "2.17"}]))
        .await;
    for typed in [
        "Riser West",
        "riser-west",
        "closet 2a",
        "Closet 2A",
        "2.17",
        of.as_str(),
    ] {
        assert_eq!(world.get(typed).await["ref"], of, "{typed}");
    }
    assert_eq!(world.get("Closet 2A").await["name"], "Riser West");
    let list = world.ask("places.list", json!({})).await;
    let row = list["places"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["ref"] == of)
        .unwrap()
        .clone();
    assert_eq!(row["also"], json!(["Closet 2A"]));

    // Somebody who has the name now is meant by it.
    let new = world
        .one(json!({"op": "place.save", "name": "Closet 2A", "kind": "closet", "parent": "Building B"}))
        .await;
    assert_eq!(world.get("Closet 2A").await["ref"], new);
}

#[tokio::test]
async fn a_device_is_found_by_the_name_and_the_address_it_had() {
    let world = World::new();
    world.campus().await;
    let id = world
        .device_with(json!({"name": "SW-OLD", "address": "10.9.0.1"}))
        .await;
    world
        .write(json!([{"op": "gear.put", "ref": "10.9.0.1", "place": "Closet 2A"}]))
        .await;
    world
        .ask("devices.update", json!({"id": id, "name": "SW-NEW"}))
        .await;
    until("its new name is known here", || async {
        world
            .rpc("places.get", json!({"ref": "sw-new"}))
            .await
            .is_ok()
    })
    .await;
    let of = format!("gear:dev:{id}");
    for typed in ["SW-NEW", "swnew", "SW-OLD", "10.9.0.1"] {
        assert_eq!(world.get(typed).await["ref"], of, "{typed}");
    }
    assert_eq!(world.get("SW-OLD").await["name"], "SW-NEW");
}

#[tokio::test]
async fn a_replaced_switch_keeps_its_name_typable() {
    let world = World::new();
    world.campus().await;
    let old = world
        .one(json!({"op": "gear.save", "name": "SW-B2", "kind": "switch", "ports": "24c", "place": "Closet 2A"}))
        .await;
    // Out of service, and the one that takes its place takes its name.
    world
        .write(json!([
            {"op": "gear.retire", "ref": "SW-B2"},
            {"op": "gear.save", "name": "SW-B2", "kind": "switch", "ports": "48c", "place": "Closet 2A"},
        ]))
        .await;
    let page = world.get("SW-B2").await;
    assert_ne!(page["ref"], old, "the one that is in use is meant");
    assert_eq!(page["record"]["ports"], "48c");
    assert_eq!(world.get(&old).await["record"]["state"], "retired");
}

#[tokio::test]
async fn two_of_one_name_are_a_question_with_both_in_it() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "Building B"},
            {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "Building C"},
        ]))
        .await;
    let err = world
        .refused("places.get", json!({"ref": "closet 1"}))
        .await;
    assert_eq!(err.code, "invalid");
    let details = err.details.expect("what it could mean");
    let lines: Vec<String> = details["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| text(&one["line"]))
        .collect();
    assert_eq!(lines, ["Building B", "Building C"]);
    assert_eq!(
        world.path("Building C / Closet 1").await,
        "Building C",
        "with its building there is only one"
    );
    // What stands beside one of them means that one.
    let shown = world
        .preview(json!([
            {"op": "gear.save", "name": "X", "place": "Closet 1"},
        ]))
        .await;
    assert_eq!(problems(&shown, 0)[0].1, "several");
}

#[tokio::test]
async fn a_name_that_leads_nowhere_offers_what_is_nearly_like_it() {
    let world = World::new();
    world.campus().await;
    world
        .one(json!({"op": "place.save", "name": "Boiler room", "kind": "room", "parent": "Building B"}))
        .await;
    let err = world
        .refused("places.get", json!({"ref": "Boiler rom"}))
        .await;
    assert_eq!(err.code, "not_found");
    let details = err.details.expect("what is near");
    assert_eq!(details["near"][0]["name"], "Boiler room");
    // Another number is another room and no slip of the finger.
    let err = world
        .refused("places.get", json!({"ref": "Closet 2B"}))
        .await;
    assert_eq!(
        err.details.and_then(|details| details.get("near").cloned()),
        None
    );
}

/// The core's own `not_found` puts "was not found" behind the name of a thing.
/// Behind a whole sentence it reads as if two people spoke at once.
#[tokio::test]
async fn what_is_not_there_is_said_in_one_sentence() {
    let world = World::new();
    world.campus().await;
    for (method, params, said) in [
        (
            "places.secret.show",
            json!({"ref": "Building B"}),
            "Building B has nothing called “Door code”",
        ),
        ("places.history", json!({"step": 77}), "There is no step 77"),
        ("places.undo", json!({"step": 77}), "There is no step 77"),
    ] {
        let err = world.refused(method, params).await;
        assert_eq!((err.code, err.message.as_str()), ("not_found", said));
    }
    let err = world.refused("places.get", json!({"ref": "Nowhere"})).await;
    assert_eq!(err.code, "not_found");
    assert!(!err.message.ends_with("was not found"), "{err}");
}
