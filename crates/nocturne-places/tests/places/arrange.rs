//! Two places that are one, and what becomes of everything in one that goes.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, names, problems, text};

#[tokio::test]
async fn two_places_that_are_one_keep_everything_of_both() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world
        .write(json!([
            {"op": "contact.save", "tmp": "ann", "name": "Ann Miller"},
            {"op": "place.save", "ref": "Building B", "notes": "Loading bay at the back.", "access": {"key": "K-12"}},
            {"op": "place.save", "tmp": "x", "name": "B-Block", "kind": "building", "number": "17",
             "notes": "Lift is slow.", "access": {"key": "K-99", "card": "red", "holder": "tmp:ann"}},
            {"op": "place.save", "name": "Closet 3A", "kind": "closet", "parent": "tmp:x"},
            {"op": "gear.put", "ref": "SW-1", "place": "tmp:x"},
        ]))
        .await;
    let gone = text(&world.get("B-Block").await["ref"]);
    let before = world.ask("places.list", json!({})).await;
    let merged = world
        .write(json!([{"op": "place.merge", "keep": "Building B", "drop": "B-Block"}]))
        .await;
    let page = world.get("Building B").await;
    assert_eq!(names(&page["children"]), ["Closet 2A", "Closet 3A"]);
    assert_eq!(world.path("SW-1").await, "Building B");
    let record = &page["record"];
    assert_eq!(record["number"], "17", "what only the other one said");
    assert_eq!(record["notes"], "Loading bay at the back.\nLift is slow.");
    assert_eq!(record["access"]["key"], "K-12", "its own stands");
    assert_eq!(record["access"]["card"], "red");
    // By its old name it is found here from now on.
    assert_eq!(world.get("b-block").await["ref"], page["ref"]);
    let err = world.refused("places.get", json!({"ref": gone})).await;
    assert_eq!(err.code, "not_found");

    world
        .ask("places.undo", json!({"step": merged["step"]}))
        .await;
    let after = world.ask("places.list", json!({})).await;
    assert_eq!(after["places"], before["places"], "as if nothing had been");
}

#[tokio::test]
async fn a_place_is_never_merged_into_something_inside_it() {
    let world = World::new();
    world.campus().await;
    let asked = world
        .preview(json!([
            {"op": "place.merge", "keep": "Closet 2A", "drop": "Building B"},
            {"op": "place.merge", "keep": "Closet 2A", "drop": "Closet 2A"},
            {"op": "place.move", "ref": "Building B", "to": "Rack 1"},
        ]))
        .await;
    for i in 0..3 {
        assert_eq!(asked["ops"][i]["status"], "stopped", "{i}: {asked}");
        assert_eq!(problems(&asked, i)[0].1, "in_itself", "{i}: {asked}");
    }
}

#[tokio::test]
async fn a_place_with_something_in_it_goes_only_when_somebody_says_what_becomes_of_it() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world
        .ask("places.set", json!({"things": ["SW-1"], "to": "Rack 1"}))
        .await;
    let asked = world
        .preview(json!([{"op": "place.remove", "ref": "Building B"}]))
        .await;
    let problem = &asked["ops"][0]["problems"][0];
    assert_eq!(problem["code"], "has_contents");
    assert_eq!(
        problem["text"],
        "Building B has 2 places and 1 thing in it."
    );
    // The way out that is offered is one that works as it stands.
    let offer = problem["offers"][0]["op"].clone();
    let gone = world.write(json!([offer])).await;
    let said: Vec<String> = problems(&gone, 0).into_iter().map(|said| said.2).collect();
    assert_eq!(
        said,
        [
            "With it are removed: Closet 2A and Rack 1.",
            "1 thing goes to Without a place."
        ]
    );
    assert_eq!(world.path("SW-1").await, "");
    let tray = world
        .ask("places.contents", json!({"tray": "without_place"}))
        .await;
    assert_eq!(names(&tray["rows"]), ["SW-1"]);
}

#[tokio::test]
async fn a_thing_out_of_service_is_still_found_and_says_what_became_of_its_cables() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "8", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-2", "kind": "switch", "ports": "8", "place": "Closet 2A"},
            {"op": "cable.connect", "a": "SW-1 1", "b": "SW-2 1", "cable": {"number": "101"}},
        ]))
        .await;
    world
        .write(json!([{"op": "remark.add", "of": "101", "text": "It is not that long."}]))
        .await;
    let asked = world
        .preview(json!([
            {"op": "gear.retire", "ref": "SW-1"},
            {"op": "gear.remove", "ref": "SW-1"},
        ]))
        .await;
    assert_eq!(problems(&asked, 0)[0].1, "say_cables");
    assert_eq!(
        problems(&asked, 0)[0].2,
        "SW-1 has 1 cable. Are they taken out too?"
    );
    assert_eq!(problems(&asked, 1)[0].1, "hangs_on_it");

    let left = world
        .write(json!([{"op": "gear.retire", "ref": "SW-1", "cables": "leave"}]))
        .await;
    let cable = world.get("101").await;
    assert_eq!(
        cable["record"]["lines"][0]["a"]["text"],
        "loose, was in SW-1 1"
    );
    world
        .ask("places.undo", json!({"step": left["step"]}))
        .await;

    world
        .write(json!([{"op": "gear.retire", "ref": "SW-1", "cables": "take_out"}]))
        .await;
    assert_eq!(world.get("SW-1").await["record"]["state"], "retired");
    assert_eq!(world.path("SW-1").await, "Building B / Closet 2A");
    let err = world.refused("places.get", json!({"ref": "101"})).await;
    assert_eq!(err.code, "not_found", "{err}");
    // What was said about the cable went with it, and names nothing that is
    // gone.
    let remarks: i64 = world
        .app
        .store()
        .with(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM places_record WHERE kind = 'remark'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(remarks, 0);
}

#[tokio::test]
async fn siblings_stand_in_the_order_somebody_gave_them() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "name": "Closet 10", "kind": "closet", "parent": "Building C"},
            {"op": "place.save", "name": "Closet 9", "kind": "closet", "parent": "Building C"},
            {"op": "place.save", "name": "Annex", "kind": "closet", "parent": "Building C"},
        ]))
        .await;
    let children = async || names(&world.get("Building C").await["children"]);
    assert_eq!(children().await, ["Annex", "Closet 9", "Closet 10"]);
    world
        .write(json!([{"op": "place.move", "ref": "Closet 10", "to": "Building C", "before": "Annex"}]))
        .await;
    assert_eq!(children().await, ["Closet 10", "Annex", "Closet 9"]);
    // A new one goes to the end and not into the middle.
    world
        .one(json!({"op": "place.save", "name": "Attic", "kind": "closet", "parent": "Building C"}))
        .await;
    assert_eq!(
        children().await,
        ["Closet 10", "Annex", "Closet 9", "Attic"]
    );
    let wrong = world
        .preview(json!([{"op": "place.move", "ref": "Attic", "to": "Building C", "before": "Closet 2A"}]))
        .await;
    assert_eq!(wrong["ops"][0]["status"], Value::from("stopped"));
}

#[tokio::test]
async fn a_decision_and_a_remark_are_records_like_any_other() {
    let world = World::new();
    world.campus().await;
    let done = world
        .write(json!([
            {"op": "decide", "key": "site:sw-1", "do": "ignore", "why": "It moves in May."},
            {"op": "remark.add", "of": "Closet 2A", "text": "The door sticks."},
        ]))
        .await;
    assert_eq!(done["counts"]["new"], 2);
    let changes = world
        .ask("places.history", json!({"step": done["step"]}))
        .await["changes"]
        .clone();
    let said = changes.to_string();
    assert!(
        said.contains("It moves in May.") && said.contains("The door sticks."),
        "{said}"
    );
    // "Not now" ends by itself, after the days of the settings.
    let decided = &changes
        .as_array()
        .unwrap()
        .iter()
        .find(|change| change["after"]["do"] == "ignore")
        .expect("the decision")["after"];
    let (from, until) = (&decided["src"]["at"], &decided["until"]);
    assert_eq!(
        until.as_i64().unwrap() - from.as_i64().unwrap(),
        30 * 86_400_000,
        "{decided}"
    );
    world
        .ask("places.undo", json!({"step": done["step"]}))
        .await;
    // The same decision can be made again: its key was not used up.
    let again = world
        .write(json!([{"op": "decide", "key": "site:sw-1", "do": "keep"}]))
        .await;
    assert_eq!(again["counts"]["new"], 1);
    // The key becomes the id of its row: one that cannot be an id is refused
    // and not stored under something that no finding has.
    for key in ["", "site:sw-1\n", &"x".repeat(5_000)] {
        let err = world
            .refused(
                "places.apply",
                json!({"ops": [{"op": "decide", "key": key, "do": "keep"}]}),
            )
            .await;
        assert_eq!(
            err.message,
            "Operation 1: `decide`: `key` is the finding's own key"
        );
    }
}

/// A port that nothing is written on has no row, and a remark about it is
/// about its thing.
#[tokio::test]
async fn a_remark_about_a_port_goes_with_its_thing() {
    let world = World::new();
    world.campus().await;
    let made = world
        .write(json!([{"op": "gear.save", "name": "SW-1", "ports": "8", "place": "Closet 2A"}]))
        .await;
    world
        .write(
            json!([{"op": "remark.add", "of": "SW-1 7", "text": "Nobody knows where it leads."}]),
        )
        .await;
    let err = world
        .refused("places.undo", json!({"step": made["step"]}))
        .await;
    assert!(
        err.message
            .contains("a remark about SW-1 7 is on it since then"),
        "{err}"
    );

    let gone = world
        .write(json!([{"op": "gear.remove", "ref": "SW-1"}]))
        .await;
    let remarks = || -> i64 {
        let store = world.app.store();
        store
            .with(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM places_record WHERE kind = 'remark'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap()
    };
    assert_eq!(remarks(), 0);
    // And it comes back with it.
    world
        .ask("places.undo", json!({"step": gone["step"]}))
        .await;
    assert_eq!(remarks(), 1);
}

#[tokio::test]
async fn what_stands_on_a_thing_goes_along_with_it() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "name": "Store", "kind": "store"},
            {"op": "gear.save", "name": "Shelf", "place": "Closet 2A"},
        ]))
        .await;
    world
        .write(json!([{"op": "gear.save", "name": "Converter", "at": {"on": "Shelf", "order": 1}}]))
        .await;
    world
        .write(json!([{"op": "gear.save", "name": "Plug", "at": {"on": "Converter", "order": 1}}]))
        .await;
    assert_eq!(world.path("Plug").await, "Building B / Closet 2A");

    let moved = world
        .write(json!([{"op": "gear.put", "ref": "Shelf", "place": "Building C"}]))
        .await;
    for thing in ["Shelf", "Converter", "Plug"] {
        assert_eq!(world.path(thing).await, "Building C", "{thing}");
    }
    // It is still on it, and something can still be written about it.
    world
        .write(json!([{"op": "gear.save", "ref": "Plug", "notes": "black"}]))
        .await;
    assert_eq!(world.get("Plug").await["record"]["at"]["order"], 1);
    world
        .write(json!([{"op": "gear.put", "ref": "Shelf", "place": "Store"}]))
        .await;
    assert_eq!(world.get("Plug").await["record"]["state"], "spare");

    // The place goes, and all three are without one.
    world
        .write(json!([{"op": "place.remove", "ref": "Store", "contents": "lift"}]))
        .await;
    for thing in ["Shelf", "Converter", "Plug"] {
        let page = world.get(thing).await;
        assert!(page["record"].get("place").is_none(), "{page}");
        assert!(page["record"].get("at").is_none(), "{page}");
    }
    let changes = world
        .ask("places.history", json!({"step": moved["step"]}))
        .await["changes"]
        .clone();
    assert_eq!(names(&changes).len(), 3, "{changes}");
}
