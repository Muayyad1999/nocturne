//! `places.set`: many things to one place.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::common::{World, names, problems, text};

#[tokio::test]
async fn forty_switches_get_a_building_that_is_made_on_the_way() {
    let world = World::new();
    let mut ids = Vec::new();
    for n in 1..=40 {
        ids.push(world.device(&format!("SW-B-{n:02}")).await);
    }
    let things: Vec<String> = ids.iter().map(|id| format!("gear:dev:{id}")).collect();
    let sent = json!({"things": things, "to": "Building B", "create": true});

    let mut shown = sent.clone();
    shown["dry_run"] = json!(true);
    let shown = world.ask("places.set", shown).await;
    assert_eq!(shown["counts"]["new"], 40, "one for each thing: {shown}");
    assert_eq!(
        shown["made"],
        json!([{"name": "Building B", "kind": "building"}]),
        "what will be made has no ref yet"
    );
    assert_eq!(shown["step"], Value::Null);

    let done = world.ask("places.set", sent).await;
    assert_eq!(done["ops"].as_array().unwrap().len(), 40);
    let building = text(&done["made"][0]["ref"]);
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(list["places"][0]["ref"], building);
    assert_eq!(list["places"][0]["devices"], 40);
    assert_eq!(list["without_place"], 0);
    let of = world.ask("places.of", json!({"device_ids": ids})).await;
    for (row, id) in of["rows"].as_array().unwrap().iter().zip(&ids) {
        assert_eq!(row["device_id"], *id, "in the order they were asked for");
        assert_eq!(row["place"]["ref"], building);
    }
    assert_eq!(
        world.titles(json!({})).await,
        ["Added Building B and put 40 things into Building B"],
        "one step"
    );
}

#[tokio::test]
async fn a_way_down_is_made_level_by_level_and_only_if_somebody_says_so() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    let to = "Building B / Floor 3 / Closet 3A";
    let err = world
        .refused("places.set", json!({"things": ["SW-1"], "to": to}))
        .await;
    assert_eq!(err.code, "invalid");
    let details = err.details.expect("the preview");
    let problem = &details["ops"][0]["problems"][0];
    assert_eq!(problem["code"], "not_found");
    assert_eq!(problem["text"], "There is no “Floor 3” in Building B.");
    assert_eq!(problem["offers"][0]["label"], "Make Floor 3 in Building B");

    let done = world
        .ask(
            "places.set",
            json!({"things": ["SW-1"], "to": to, "create": true}),
        )
        .await;
    let made: Vec<(String, String)> = done["made"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| (text(&one["kind"]), text(&one["name"])))
        .collect();
    assert_eq!(
        made,
        [
            ("floor".into(), "Floor 3".into()),
            ("closet".into(), "Closet 3A".into())
        ]
    );
    assert_eq!(world.path("SW-1").await, to);

    // Or of the kinds somebody names.
    let done = world
        .ask(
            "places.set",
            json!({"things": ["SW-1"], "to": "Building B / West / Pump", "create": ["area", "room"]}),
        )
        .await;
    assert_eq!(done["made"][0]["kind"], "area");
    assert_eq!(done["made"][1]["kind"], "room");
    let err = world
        .refused(
            "places.set",
            json!({"things": ["SW-1"], "to": "Building B / East / Pump", "create": ["area"]}),
        )
        .await;
    assert!(
        err.message.contains("East / Pump"),
        "which levels are missing: {}",
        err.message
    );
}

#[tokio::test]
async fn a_camera_that_is_only_an_address_in_a_table_has_a_building() {
    let world = World::new();
    world.campus().await;
    let sent = json!({
        "things": [
            {"mac": "00-1A-2B-3C-4D-5E", "name": "Cam gate", "kind": "camera"},
            {"mac": "001a.2b3c.4d5f"},
        ],
        "to": "Building C",
    });
    let done = world.ask("places.set", sent.clone()).await;
    assert_eq!(done["counts"]["new"], 2);
    let of = world
        .ask(
            "places.of",
            json!({"macs": ["00:1a:2b:3c:4d:5e", "00:1A:2B:3C:4D:5F", "00:00:00:00:00:01"]}),
        )
        .await;
    assert_eq!(of["rows"][0]["place"]["path"][0]["name"], "Building C");
    assert_eq!(of["rows"][1]["place"]["path"][0]["name"], "Building C");
    assert_eq!(
        of["rows"][2],
        json!({"mac": "00:00:00:00:00:01"}),
        "nobody wrote about that one"
    );
    // The second time it is that thing, and no other one.
    let again = world.ask("places.set", sent).await;
    assert_eq!(again["counts"]["same"], 2, "{again}");
    let contents = world
        .ask("places.contents", json!({"ref": "Building C"}))
        .await;
    assert_eq!(contents["total"], 2);
    assert_eq!(contents["rows"][1]["kind"], "camera");
}

#[tokio::test]
async fn a_title_counts_right() {
    let world = World::new();
    world.campus().await;
    for n in 1..=3 {
        world.device(&format!("SW-{n}")).await;
    }
    for things in [vec!["SW-1"], vec!["SW-2", "SW-3"]] {
        world
            .ask("places.set", json!({"things": things, "to": "Building C"}))
            .await;
    }
    assert_eq!(
        world.titles(json!({"limit": 2})).await,
        ["Put 2 things into Building C", "Put SW-1 into Building C"]
    );
}

#[tokio::test]
async fn something_without_a_place_says_so_and_is_not_missing() {
    let world = World::new();
    world.campus().await;
    let id = world.device("VPN gateway").await;
    world.device("SW-9").await;
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(
        (&list["without_place"], &list["nowhere"]),
        (&json!(2), &json!(0))
    );
    world
        .ask(
            "places.set",
            json!({"things": ["VPN gateway"], "to": {"nowhere": "cloud"}}),
        )
        .await;
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(
        (&list["without_place"], &list["nowhere"]),
        (&json!(1), &json!(1))
    );
    let of = world.ask("places.of", json!({"device_ids": [id]})).await;
    assert_eq!(of["rows"][0]["nowhere"], "cloud");
    assert_eq!(
        world.titles(json!({"limit": 1})).await,
        ["Said that VPN gateway has no place"]
    );
    let tray = world
        .ask("places.contents", json!({"tray": "without_place"}))
        .await;
    assert_eq!(names(&tray["rows"]), ["SW-9"]);
    let tray = world
        .ask("places.contents", json!({"tray": "nowhere"}))
        .await;
    assert_eq!(names(&tray["rows"]), ["VPN gateway"]);
}

#[tokio::test]
async fn one_wrong_name_among_forty_is_named_and_the_others_wait() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world.device("SW-2").await;
    let sent = json!({"things": ["SW-1", "SW-22", "SW-2"], "to": "Building B"});
    let err = world.refused("places.set", sent.clone()).await;
    let details = err.details.expect("the preview");
    assert_eq!(details["counts"]["stopped"], 1);
    assert_eq!(details["ops"][1]["i"], 1, "by its number among the things");
    assert_eq!(problems(&details, 1)[0].1, "not_found");
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(list["without_place"], 2, "nothing was written");
}

#[tokio::test]
async fn a_place_that_cannot_be_made_is_said_for_every_thing() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world.device("SW-2").await;
    let shown = world
        .ask(
            "places.set",
            json!({"things": ["SW-1", "SW-2"], "to": "x".repeat(201), "create": true, "dry_run": true}),
        )
        .await;
    assert_eq!(shown["counts"]["stopped"], 2);
    for i in 0..2 {
        assert_eq!(problems(&shown, i)[0].1, "too_long", "{shown}");
    }
}

#[tokio::test]
async fn sent_twice_it_answers_the_same_and_knows_what_it_made() {
    let world = World::new();
    world.device("SW-1").await;
    let sent =
        json!({"things": ["SW-1"], "to": "Building B / Closet 1", "create": true, "once": "tap"});
    let first = world.ask("places.set", sent.clone()).await;
    let mut second = world.ask("places.set", sent).await;
    assert_eq!(second["again"], true);
    second.as_object_mut().unwrap().remove("again");
    assert_eq!(second, first);
    assert_eq!(first["made"].as_array().unwrap().len(), 2);
}
