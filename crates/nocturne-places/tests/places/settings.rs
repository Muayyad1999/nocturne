//! The section `places`, through the door everybody's settings use.

use pretty_assertions::assert_eq;
use serde_json::json;

use super::common::World;

#[tokio::test]
async fn a_setting_that_cannot_work_is_refused_with_its_name() {
    let world = World::new();
    for (key, value) in [
        ("keep_steps_days", json!(1)),
        ("free_after_days", json!("ninety")),
        ("no_such_setting", json!(1)),
    ] {
        let err = world
            .refused(
                "settings.set",
                json!({"section": "places", "value": {(key): value}}),
            )
            .await;
        assert!(err.message.contains(key), "{err}");
    }
    let all = world
        .ask("settings.get", json!({"section": "places"}))
        .await;
    assert_eq!(all["keep_steps_days"], 730);
    assert_eq!(all["uses"].as_array().unwrap().len(), 9);
    assert!(all.get("no_such_setting").is_none());
}

#[tokio::test]
async fn a_field_of_ones_own_takes_what_it_was_made_for() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "settings.set",
            json!({"section": "places", "value": {"fields": [
                {"key": "tenant", "name": "Tenant", "kind": "person"},
                {"key": "area", "name": "Area", "kind": "number"},
            ]}}),
        )
        .await;
    world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "fields": {"tenant": "Bob", "area": 12}}]))
        .await;
    let wrong = world
        .preview(json!([{"op": "place.save", "ref": "Closet 2A", "fields": {"area": "big"}}]))
        .await;
    assert_eq!(wrong["ops"][0]["status"], "stopped");
    let text = wrong["ops"][0]["problems"][0]["text"].to_string();
    assert!(text.contains("Area") && !text.contains("big"), "{text}");

    // A field that is no longer defined keeps what stands in it, and is in
    // nobody's way.
    world
        .ask(
            "settings.set",
            json!({"section": "places", "value": {"fields": [
                {"key": "tenant", "name": "Tenant", "kind": "person"},
            ]}}),
        )
        .await;
    world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "fields": {"tenant": "Eve"}}]))
        .await;
    assert_eq!(
        world.get("Closet 2A").await["record"]["fields"],
        json!({"tenant": "Eve", "area": 12})
    );
}
