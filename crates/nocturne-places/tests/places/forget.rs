//! `places.forget`: a text that is gone from the record and from the history.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, text};

/// Every step there ever was, whole.
async fn whole_history(world: &World) -> String {
    let mut all = world.history(json!({})).await;
    for row in all.clone() {
        all.push(
            world
                .ask("places.history", json!({"step": row["step"]}))
                .await,
        );
    }
    Value::from(all).to_string()
}

#[tokio::test]
async fn a_forgotten_text_is_gone_from_the_history_too() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "8", "place": "Closet 2A"},
            {"op": "port.write", "ports": "SW-1 7", "set": {"sits": "Bob Stone", "label": "204"}},
        ]))
        .await;
    world
        .write(json!([{"op": "port.write", "ports": "SW-1 7", "set": {"sits": "Eve Hill"}}]))
        .await;
    world
        .write(json!([{"op": "port.write", "ports": "SW-1 7", "set": {"label": "205"}}]))
        .await;
    assert!(whole_history(&world).await.contains("Bob Stone"));

    let forgotten = world
        .ask("places.forget", json!({"ref": "SW-1 7", "what": "sits"}))
        .await;
    assert!(
        text(&forgotten["instead"]).starts_with("removed on "),
        "{forgotten}"
    );
    assert_eq!(forgotten["steps"], 3);
    let history = whole_history(&world).await;
    for name in ["Bob Stone", "Eve Hill"] {
        assert!(!history.contains(name), "{name} is still there");
    }
    let port = world.get("SW-1 7").await;
    assert_eq!(port["record"]["sits"], forgotten["instead"]);
    assert_eq!(port["record"]["label"], "205", "the rest stays");
    // No Undo brings it back, neither that of this step nor an older one.
    let step = world.history(json!({"limit": 1})).await[0].clone();
    assert_eq!(step["can_undo"], false);
    let err = world
        .refused("places.undo", json!({"step": step["step"]}))
        .await;
    assert_eq!(err.message, "What is forgotten is gone for good");

    let err = world
        .refused("places.forget", json!({"ref": "SW-1 6", "what": "sits"}))
        .await;
    assert!(err.message.contains("never had"), "{err}");
}

#[tokio::test]
async fn somebody_who_is_forgotten_is_in_no_title_and_in_no_name_list() {
    let world = World::new();
    world.campus().await;
    let ann = world
        .one(json!({"op": "contact.save", "name": "Ann Miller", "phone": "555-0101"}))
        .await;
    world
        .write(
            json!([{"op": "place.save", "ref": "Closet 2A", "access": {"holder": "Ann Miller"}}]),
        )
        .await;
    world
        .write(json!([{"op": "contact.save", "ref": "Ann Miller", "name": "Ann Fox"}]))
        .await;
    world
        .ask("places.forget", json!({"ref": ann, "what": "name"}))
        .await;
    let history = whole_history(&world).await;
    for name in ["Ann Miller", "Ann Fox"] {
        assert!(!history.contains(name), "{name}: {history}");
    }
    // Who it was is forgotten, that there is somebody is not.
    let closet = world.get("Closet 2A").await;
    assert_eq!(closet["contacts"][0]["ref"], json!(ann));
    assert!(text(&closet["contacts"][0]["name"]).starts_with("removed on "));
    world
        .refused("places.get", json!({"ref": "Ann Miller"}))
        .await;
}

#[tokio::test]
async fn forgetting_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "notes": "Ask Bob Stone."}]))
        .await;
    world
        .ask(
            "places.forget",
            json!({"ref": "Closet 2A", "what": "notes"}),
        )
        .await;
    let world = world.restarted(dir.path()).await;
    assert!(!whole_history(&world).await.contains("Bob Stone"));
    assert!(text(&world.get("Closet 2A").await["record"]["notes"]).starts_with("removed on "));
    world.app.shutdown();
}
