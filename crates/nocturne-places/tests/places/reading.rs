//! What was read from a text and waits on the shelf: `places.apply {reading}`.

use std::collections::BTreeMap;

use nocturne_cabling::op::Op;
use nocturne_places::door::Door;
use nocturne_places::door::shelf::{Sheet, SheetRow};
use pretty_assertions::assert_eq;
use serde_json::json;

use super::common::{World, text};

/// What a list of three rows was read as.
fn kept(world: &World) -> String {
    let rows: BTreeMap<u32, SheetRow> = [(2, "Closet 7"), (3, "Closet 8"), (5, "Closet 9")]
        .into_iter()
        .map(|(n, name)| {
            let op =
                json!({"op": "place.save", "name": name, "kind": "closet", "parent": "Building C"});
            let row = SheetRow {
                ops: vec![Op::read(op).unwrap()],
                quote: Some(format!("{name};Bldg C")),
                ..SheetRow::default()
            };
            (n, row)
        })
        .collect();
    let sheet = Sheet {
        rows,
        ..Sheet::default()
    };
    let who = nocturne_places::out::caller(&world.app).who;
    world.app.state::<Door>().shelf.keep(&who, sheet).0
}

#[tokio::test]
async fn a_list_that_was_read_is_written_by_its_number_with_what_a_person_changed() {
    let world = World::new();
    world.campus().await;
    let id = kept(&world);
    let done = world
        .ask(
            "places.apply",
            json!({"reading": {"id": id,
                "change": [{"n": 3, "ops": [{"op": "place.save", "name": "Closet 8a", "kind": "closet", "parent": "Building C"}]}],
                "leave": [5]}}),
        )
        .await;
    assert_eq!(done["counts"]["new"], 2);
    assert_eq!(
        (&done["ops"][0]["n"], &done["ops"][1]["n"]),
        (&json!(2), &json!(3)),
        "each answer has the number of its row"
    );
    // The words as they came in are kept beside what was made of them.
    let record = world.get("Closet 7").await["record"].clone();
    assert_eq!(record["src"]["quote"], "Closet 7;Bldg C");
    assert_eq!(record["src"]["how"], "import");
    world.get("Closet 8a").await;
    world
        .refused("places.get", json!({"ref": "Closet 9"}))
        .await;
}

#[tokio::test]
async fn a_row_or_a_reading_that_is_not_there_is_named() {
    let world = World::new();
    world.campus().await;
    let id = kept(&world);
    let err = world
        .refused("places.apply", json!({"reading": {"id": id, "leave": [4]}}))
        .await;
    assert!(err.message.contains("no row 4"), "{err}");
    let err = world
        .refused("places.apply", json!({"reading": {"id": "gone"}}))
        .await;
    assert_eq!(err.code, "not_found");
    assert!(text(&json!(err.message)).contains("an hour"), "{err}");
    let err = world
        .refused("places.apply", json!({"reading": {"id": id}, "ops": []}))
        .await;
    assert_eq!(err.code, "invalid", "{err}");
}
