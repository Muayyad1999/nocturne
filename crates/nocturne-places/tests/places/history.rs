//! What was changed, by whom, and where one goes on reading.

use std::collections::BTreeSet;

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, rows, text};

fn number(row: &Value) -> i64 {
    row["step"].as_i64().expect("the number of a step")
}

#[tokio::test]
async fn a_history_is_asked_by_thing_place_kind_and_time() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world
        .ask("places.set", json!({"things": ["SW-1"], "to": "Closet 2A"}))
        .await;
    world
        .write(json!([{"op": "contact.save", "name": "Ann Miller"}]))
        .await;
    let all = world.history(json!({})).await;
    assert_eq!(all.len(), 3);
    let steps = async |params: Value| -> Vec<i64> {
        world.history(params).await.iter().map(number).collect()
    };
    let (contact, put, made) = (number(&all[0]), number(&all[1]), number(&all[2]));
    // Of a place also what happened in it, however deep.
    assert_eq!(steps(json!({"ref": "Building B"})).await, [put, made]);
    assert_eq!(steps(json!({"ref": "SW-1"})).await, [put]);
    assert_eq!(steps(json!({"ref": "Building C"})).await, [made]);
    assert_eq!(steps(json!({"kinds": ["contact"]})).await, [contact]);
    assert_eq!(
        steps(json!({"kinds": ["gear", "contact"]})).await,
        [contact, put]
    );
    assert_eq!(steps(json!({"by": all[0]["by"]["id"]})).await.len(), 3);
    assert!(steps(json!({"by": "somebody else"})).await.is_empty());
    let later = all[0]["at"].as_i64().unwrap() + 86_400_000;
    assert!(steps(json!({"since": later})).await.is_empty());
    let err = world
        .refused("places.history", json!({"kinds": ["switch"]}))
        .await;
    assert!(err.message.contains("`switch`"), "{err}");

    let one = world.ask("places.history", json!({"step": put})).await;
    assert_eq!(one["rows"][0]["title"], "Put SW-1 into Closet 2A");
    let change = &one["changes"][0];
    assert_eq!(change["name"], "SW-1");
    assert_eq!(change.get("before"), None, "nobody had written anything");
    assert!(
        change["fields"]
            .as_array()
            .unwrap()
            .contains(&json!("place")),
        "{change}"
    );
    assert_eq!(change["after"]["rev"], put);
}

#[tokio::test]
async fn a_page_goes_on_where_the_last_one_ended_though_others_write() {
    let world = World::new();
    for n in 1..=7 {
        world
            .one(json!({"op": "place.save", "name": format!("Building {n}"), "kind": "building"}))
            .await;
    }
    let mut seen = BTreeSet::new();
    let mut cursor = Value::Null;
    let mut pages = 0;
    loop {
        let page = world
            .ask("places.history", json!({"limit": 3, "cursor": cursor}))
            .await;
        for row in rows(&page) {
            assert!(seen.insert(text(&row["title"])), "{row} comes twice");
        }
        pages += 1;
        if page["next"].is_null() {
            break;
        }
        cursor = page["next"].clone();
        // Somebody writes while another one reads.
        world
            .one(json!({"op": "place.save", "name": format!("New {pages}"), "kind": "building"}))
            .await;
    }
    assert_eq!((pages, seen.len()), (3, 7), "{seen:?}");
}

#[tokio::test]
async fn what_was_removed_can_still_be_asked_about() {
    let world = World::new();
    world.campus().await;
    let c = text(&world.get("Building C").await["ref"]);
    world
        .write(json!([{"op": "place.remove", "ref": "Building C"}]))
        .await;
    let all = world.history(json!({"ref": c})).await;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0]["title"], "Removed Building C");
    assert_eq!(all[0]["refs"][0]["name"], "Building C");
    let err = world
        .refused("places.history", json!({"ref": "place:nobody"}))
        .await;
    assert_eq!(err.code, "not_found");
}

#[tokio::test]
async fn a_step_with_more_rows_than_are_answered_says_how_many_are_missing() {
    let world = World::new();
    let ops: Vec<Value> = (0..2_003)
        .map(|n| json!({"op": "place.save", "name": format!("Room {n}"), "kind": "room"}))
        .collect();
    let large = world.write(json!(ops)).await;
    let page = world
        .ask("places.history", json!({"step": large["step"]}))
        .await;
    assert_eq!(page["changes"].as_array().unwrap().len(), 2_000);
    assert_eq!(page["cut"], 3);

    let small = world
        .write(json!([{"op": "place.save", "ref": "Room 1", "number": "1"}]))
        .await;
    let page = world
        .ask("places.history", json!({"step": small["step"]}))
        .await;
    assert!(page.get("cut").is_none(), "{page}");
}
