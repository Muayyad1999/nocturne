//! `places.mine`, and the people to call.

use pretty_assertions::assert_eq;
use serde_json::json;

use super::common::{World, names, rows, text};

#[tokio::test]
async fn a_star_a_view_and_the_last_places_are_kept_for_whoever_set_them() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    let (b, c) = (
        text(&world.get("Building B").await["ref"]),
        text(&world.get("Closet 2A").await["ref"]),
    );
    let before = world.history(json!({})).await.len();
    let mine = world
        .ask(
            "places.mine",
            json!({"set": {
                "favourites": ["Closet 2A", b, "closet 2a"],
                "views": {"Mine": {"q": "sw"}, "Old": 1},
                "shows": {"list": {"sort": "name"}},
            }}),
        )
        .await;
    assert_eq!(mine["favourites"], json!([c, b]), "in order, each once");
    assert_eq!(mine["recent"], json!([]));

    // One view goes, and what was not named stays.
    world
        .ask("places.mine", json!({"set": {"views": {"Old": null}}}))
        .await;
    world
        .ask("places.set", json!({"things": ["SW-1"], "to": "Closet 2A"}))
        .await;
    world
        .ask(
            "places.set",
            json!({"things": ["SW-1"], "to": "Building C"}),
        )
        .await;
    let mine = world.ask("places.mine", json!({})).await;
    assert_eq!(mine["views"], json!({"Mine": {"q": "sw"}}));
    assert_eq!(mine["shows"], json!({"list": {"sort": "name"}}));
    let recent = mine["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[1], json!(c), "the latest stands first");

    // It is nobody else's business: no step, and nothing in the event.
    assert_eq!(world.history(json!({})).await.len(), before + 2);
}

#[tokio::test]
async fn a_star_follows_a_place_that_became_part_of_another() {
    let world = World::new();
    world.campus().await;
    world
        .one(json!({"op": "place.save", "name": "B-Block", "kind": "building"}))
        .await;
    world
        .ask(
            "places.mine",
            json!({"set": {"favourites": ["Building C", "B-Block"]}}),
        )
        .await;
    world
        .write(json!([{"op": "place.merge", "keep": "Building B", "drop": "B-Block"}]))
        .await;
    let gone = world
        .write(json!([{"op": "place.remove", "ref": "Building C"}]))
        .await;
    let b = text(&world.get("Building B").await["ref"]);
    let mine = world.ask("places.mine", json!({})).await;
    assert_eq!(mine["favourites"], json!([b]), "what is gone is not shown");
    // And is a favourite again when it comes back.
    world
        .ask("places.undo", json!({"step": gone["step"]}))
        .await;
    let mine = world.ask("places.mine", json!({})).await;
    assert_eq!(mine["favourites"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_screen_cannot_fill_the_disk_with_what_it_shows() {
    let world = World::new();
    world.campus().await;
    let err = world
        .refused(
            "places.mine",
            json!({"set": {"shows": {"list": "x".repeat(300 * 1024)}}}),
        )
        .await;
    assert!(err.message.contains("256"), "{err}");
    let mine = world.ask("places.mine", json!({})).await;
    assert_eq!(mine["shows"], json!({}));
}

#[tokio::test]
async fn a_number_changed_once_is_changed_on_every_door() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "contact.save", "tmp": "ann", "name": "Ann Miller", "phone": "555-0101"},
            {"op": "contact.save", "tmp": "desk", "name": "Porter's desk", "phone": "9", "private": true},
            {"op": "place.save", "ref": "Building B", "access": {"key": "K-12", "holder": "tmp:ann", "call": ["tmp:desk"]}},
            {"op": "place.save", "ref": "Building C", "access": {"holder": "tmp:ann"}},
        ]))
        .await;
    let all = world.ask("places.contacts", json!({})).await;
    assert_eq!(names(&all["rows"]), ["Ann Miller", "Porter's desk"]);
    assert_eq!(all["rows"][0]["doors"], 2);
    assert_eq!(all["rows"][1]["private"], true);
    for (q, found) in [("miller", 1), ("5550101", 1), ("nobody", 0)] {
        let all = world.ask("places.contacts", json!({"q": q})).await;
        assert_eq!(all["total"], found, "{q}");
    }

    world
        .write(json!([{"op": "contact.save", "ref": "Ann Miller", "phone": "555-0202"}]))
        .await;
    // The closet has nothing of its own and shows what holds above it.
    let closet = world.get("Closet 2A").await;
    assert_eq!(closet["access"]["key"]["text"], "K-12");
    assert_eq!(closet["access"]["key"]["of"]["name"], "Building B");
    // A closet that says it itself is believed before its building.
    world
        .write(
            json!([{"op": "place.save", "name": "Closet 2B", "kind": "closet",
            "parent": "Building B", "access": {"key": "K-99"}}]),
        )
        .await;
    let own = world.get("Closet 2B").await;
    assert_eq!(own["access"]["key"], json!({"text": "K-99"}));
    let holder = &rows(&json!({"rows": closet["contacts"]}))[0];
    assert_eq!(
        (&holder["name"], &holder["phone"], &holder["role"]),
        (&json!("Ann Miller"), &json!("555-0202"), &json!("holder"))
    );
    let ann = world.get("Ann Miller").await;
    assert_eq!(
        names(&ann["doors"]),
        ["Building B", "Building C"],
        "the doors somebody stands at"
    );

    // Whoever is removed is told where they stood, and stands nowhere then.
    let gone = world
        .write(json!([{"op": "contact.remove", "ref": "Ann Miller"}]))
        .await;
    assert_eq!(
        gone["ops"][0]["problems"][0]["text"],
        "Ann Miller is named at Building B and Building C, and will not be any more."
    );
    let c = world.get("Building C").await;
    assert_eq!(c["record"].get("access"), None);
    assert_eq!(
        world.get("Building B").await["access"]["key"]["text"],
        "K-12"
    );
}
