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

#[tokio::test]
async fn a_code_belongs_to_one_record_for_ever() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "ref": "Building C", "code": "N-0001"},
            {"op": "place.save", "ref": "Closet 2A", "code": "N-0002"},
        ]))
        .await;
    let onto_rack = json!([{"op": "place.save", "ref": "Rack 1", "code": "n-0001"}]);
    let shown = world.preview(onto_rack).await;
    let (_, code, said) = problems(&shown, 0).remove(0);
    assert_eq!(code, "code_taken");
    assert_eq!(said, "The code n-0001 is that of Building C.");

    // Two stickers that were put on the wrong doors are exchanged in one step.
    world
        .write(json!([
            {"op": "place.save", "ref": "Building C", "code": "N-0002"},
            {"op": "place.save", "ref": "Closet 2A", "code": "N-0001"},
        ]))
        .await;
    assert_eq!(world.get("N-0001").await["name"], "Closet 2A");
    assert_eq!(world.get("N-0002").await["name"], "Building C");

    // What has gone keeps its code: the sticker may still be on the door.
    world
        .write(json!([{"op": "place.remove", "ref": "Building C"}]))
        .await;
    let onto_rack = json!([{"op": "place.save", "ref": "Rack 1", "code": "N-0002"}]);
    let shown = world.preview(onto_rack).await;
    assert_eq!(problems(&shown, 0)[0].1, "code_retired", "{shown}");
}

/// Written down before it could be read, and read later: one thing, with the
/// place it had, found by either name.
#[tokio::test]
async fn a_thing_that_turns_out_to_be_a_device_is_found_by_both_names() {
    let world = World::new();
    world.campus().await;
    let made = world
        .one(json!({"op": "gear.save", "name": "ATTIC-B", "kind": "switch", "place": "Closet 2A"}))
        .await;
    let id = world.device("SW-C-01").await;
    world
        .write(json!([{"op": "gear.save", "ref": "ATTIC-B", "device_id": "SW-C-01"}]))
        .await;
    for name in ["ATTIC-B", "SW-C-01", &format!("gear:dev:{id}")] {
        let page = world.get(name).await;
        assert_eq!(page["ref"], json!(made), "{name}");
        assert_eq!(page["name"], "SW-C-01", "as the inventory calls it");
        assert_eq!(
            page["record"]["aliases"],
            json!([{"name": "ATTIC-B"}]),
            "it still stands on the box, so it is no name of earlier"
        );
    }
    assert_eq!(world.path("SW-C-01").await, "Building B / Closet 2A");
    // One thing, and it is counted once.
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(list["places"][0]["devices"], 1);
    assert_eq!(list["without_place"], 0);

    // And no second one can be it.
    world
        .one(json!({"op": "gear.save", "name": "ATTIC-C", "kind": "switch", "place": "Closet 2A"}))
        .await;
    let shown = world
        .preview(json!([{"op": "gear.save", "ref": "ATTIC-C", "device_id": "SW-C-01"}]))
        .await;
    assert_eq!(problems(&shown, 0)[0].1, "device_taken", "{shown}");
}

/// The inventory said that a device is another now, and it could not be read
/// just then. It is read with the next question, and not forgotten.
#[tokio::test]
async fn a_device_that_could_not_be_read_once_is_read_again() {
    let world = World::new();
    let id = world.device("SW-OLD").await;
    world.get("SW-OLD").await;
    world
        .ask("devices.update", json!({"id": id, "name": "SW-NEW"}))
        .await;
    let store = world.app.store();
    let swap = |body: &str| -> String {
        store
            .with(|conn| {
                let was = conn.query_row(
                    "SELECT body FROM docs WHERE collection = 'devices' AND id = ?1",
                    [&id],
                    |row| row.get(0),
                )?;
                conn.execute(
                    "UPDATE docs SET body = ?2 WHERE collection = 'devices' AND id = ?1",
                    [id.as_str(), body],
                )?;
                Ok(was)
            })
            .unwrap()
    };
    let good = swap(r#"{"id": 5}"#);
    for _ in 0..2 {
        // Refused, and not answered with what was so before.
        let err = world.refused("places.get", json!({"ref": "SW-OLD"})).await;
        assert_ne!(err.code, "not_found", "{err}");
    }
    swap(&good);
    assert_eq!(world.get("SW-NEW").await["name"], "SW-NEW");
}

/// One range is counted before it is spelled out, and so is a list of them.
#[tokio::test]
async fn a_hundred_ranges_in_one_operation_are_refused_and_not_tried() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    let many: Vec<String> = (0..100).map(|n| format!("SW-1 p{n}/[1-20000]")).collect();
    let began = std::time::Instant::now();
    let shown = world
        .preview(json!([{"op": "port.write", "ports": many, "set": {"label": "x"}}]))
        .await;
    let (_, code, why) = problems(&shown, 0)[0].clone();
    assert_eq!(code, "range", "{why}");
    assert!(why.contains("20000 is the most at once"), "{why}");
    assert!(began.elapsed().as_secs() < 20, "{:?}", began.elapsed());

    // As many as one range may have are written down in one go.
    let shown = world
        .preview(json!([
            {"op": "port.write", "ports": ["SW-1 p[1-10000]", "SW-1 q[1-9999]", "SW-1 p[1-1]"], "set": {"label": "x"}},
        ]))
        .await;
    assert_eq!(
        shown["counts"]["stopped"],
        0,
        "{}",
        problems(&shown, 0)[0].2
    );
}
