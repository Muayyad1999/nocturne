//! The inventory's Site: filled where it is empty, never written over.

use nocturne_app::App;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::common::{World, text};

/// Somebody else's feature whose list names Sites.
fn with_alert_rules(selects: &'static str) -> World {
    World::with(|builder| {
        builder
            .router
            .add("alerts.rules.list", move |_, _: Value| async move {
                Ok(json!([{"id": "r1", "name": "Silent", "match": {"site": selects}}]))
            });
    })
}

#[tokio::test]
async fn an_empty_site_is_filled_with_the_building_and_follows_the_thing() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-1").await;
    let shown = world
        .preview(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    assert_eq!(
        shown["sites"],
        json!([{"text": "Building B", "devices": 1, "of": 1, "fill": true}])
    );
    assert_eq!(world.site(&id).await, "", "a preview fills nothing");

    let done = world
        .ask("places.set", json!({"things": ["SW-1"], "to": "Closet 2A"}))
        .await;
    assert_eq!(done["sites_filled"], 1);
    assert_eq!(world.site(&id).await, "Building B");

    // It was written here, so it goes along: to another building, …
    world
        .write(json!([{"op": "gear.put", "ref": "SW-1", "place": "Building C"}]))
        .await;
    assert_eq!(world.site(&id).await, "Building C");
    // … with a building that is renamed, …
    world
        .write(json!([{"op": "place.save", "ref": "Building C", "name": "Building C North"}]))
        .await;
    assert_eq!(world.site(&id).await, "Building C North");
    // … and with the Undo.
    let step = world.history(json!({"limit": 1})).await[0]["step"].clone();
    world.ask("places.undo", json!({"step": step})).await;
    assert_eq!(world.site(&id).await, "Building C");
}

#[tokio::test]
async fn a_filled_site_is_never_rewritten() {
    let world = World::new();
    world.campus().await;
    let typed = world
        .device_with(json!({"name": "SW-1", "site": "Campus North"}))
        .await;
    let filled = world.device("SW-2").await;
    world
        .ask(
            "places.set",
            json!({"things": ["SW-1", "SW-2"], "to": "Closet 2A", "fill_site": true}),
        )
        .await;
    assert_eq!(world.site(&typed).await, "Campus North");
    assert_eq!(world.site(&filled).await, "Building B");

    // From here on somebody typed that one too.
    world
        .ask(
            "devices.update",
            json!({"id": filled, "site": "B, second floor"}),
        )
        .await;
    crate::common::until("the new Site is known here", || async {
        // The picture hears of the inventory by its event.
        world
            .preview(json!([{"op": "gear.put", "ref": "SW-2", "place": "Building C"}]))
            .await
            .get("sites")
            .is_none()
    })
    .await;
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-1", "place": "Building C"},
            {"op": "gear.put", "ref": "SW-2", "place": "Building C"},
        ]))
        .await;
    assert_eq!(world.site(&typed).await, "Campus North");
    assert_eq!(world.site(&filled).await, "B, second floor");
}

#[tokio::test]
async fn a_site_that_a_rule_selects_by_is_filled_only_if_somebody_says_so() {
    let world = with_alert_rules("building b");
    world.campus().await;
    let id = world.device("SW-1").await;
    let shown = world
        .preview(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    assert_eq!(
        shown["sites"],
        json!([{"text": "Building B", "devices": 1, "of": 1, "fill": false}]),
        "not ticked beforehand: it would change who is woken at night"
    );
    let touches: Vec<String> = shown["touches"]
        .as_array()
        .expect("what else will notice")
        .iter()
        .map(text)
        .collect();
    assert_eq!(touches, ["1 alert rule selects by Site Building B"]);
    world
        .write(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    assert_eq!(world.site(&id).await, "");

    // The tick comes afterwards: it stands there already, and it is a step
    // all the same.
    let done = world
        .ask(
            "places.set",
            json!({"things": ["SW-1"], "to": "Closet 2A", "fill_site": true}),
        )
        .await;
    assert_eq!(world.site(&id).await, "Building B");
    assert_eq!(done["counts"]["changed"], 1);
    assert_eq!(
        world.titles(json!({"limit": 1})).await,
        ["Filled the Site of 1 device"]
    );
    world
        .ask("places.undo", json!({"step": done["step"]}))
        .await;
    assert_eq!(world.site(&id).await, "");
    assert_eq!(world.path("SW-1").await, "Building B / Closet 2A");
}

#[tokio::test]
async fn nobody_gains_a_device_by_placing_it() {
    // A Site decides who may see a device. Naming a place decides nothing: a
    // Site that somebody typed stays, so what they may see stays too.
    let world = World::new();
    world.campus().await;
    let id = world
        .device_with(json!({"name": "FW-1", "site": "Data centre"}))
        .await;
    world
        .ask(
            "places.set",
            json!({"things": ["FW-1"], "to": "Building B", "fill_site": true}),
        )
        .await;
    assert_eq!(world.site(&id).await, "Data centre");
    let device = world.ask("devices.get", json!({"id": id})).await;
    assert_eq!(device["name"], "FW-1");
}

#[tokio::test]
async fn switched_off_in_the_settings_it_fills_nothing() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-1").await;
    world
        .ask(
            "settings.set",
            json!({"section": "places", "value": {"fill_site": false}}),
        )
        .await;
    let shown = world
        .preview(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    assert_eq!(shown["sites"][0]["fill"], false);
    world
        .write(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    assert_eq!(world.site(&id).await, "");
}

#[tokio::test]
async fn a_thing_that_is_no_device_has_no_site() {
    let world = World::new();
    world.campus().await;
    let shown = world
        .preview(json!([{"op": "gear.save", "name": "ATTIC-B", "place": "Building B"}]))
        .await;
    assert_eq!(shown.get("sites"), None);
}

#[tokio::test]
async fn a_site_typed_while_a_step_is_being_made_stays() {
    // Who selects by a Site is asked while the step is made, outside the lock:
    // the moment in which somebody else can type one.
    let world = World::with(|builder| {
        builder
            .router
            .add("alerts.rules.list", |app: App, _: Value| async move {
                let all = app.rpc("devices.list", json!({})).await?;
                for device in all.as_array().into_iter().flatten() {
                    if device["site"] == "" {
                        app.rpc(
                            "devices.update",
                            json!({"id": device["id"], "site": "Campus North"}),
                        )
                        .await?;
                    }
                }
                Ok(json!([]))
            });
    });
    world.campus().await;
    let id = world.device("SW-1").await;
    let done = world
        .ask("places.set", json!({"things": ["SW-1"], "to": "Closet 2A"}))
        .await;
    assert_eq!(done["counts"]["changed"], 0, "{done}");
    assert_eq!(done["sites_filled"], 0, "{done}");
    assert_eq!(world.site(&id).await, "Campus North");
    assert_eq!(world.path("SW-1").await, "Building B / Closet 2A");
}

/// The step fails after the Sites were written, and the inventory refuses to
/// take one of them back. The others go back all the same.
#[tokio::test]
async fn one_site_that_cannot_be_put_back_keeps_no_other_from_it() {
    let world = World::new();
    world.campus().await;
    let (filled, empty) = (world.device("SW-1").await, world.device("SW-2").await);
    world
        .ask("places.set", json!({"things": ["SW-1"], "to": "Closet 2A"}))
        .await;
    assert_eq!(world.site(&filled).await, "Building B");
    world
        .app
        .store()
        .with(|conn| {
            // Another program was there, so the step is refused at the end …
            conn.execute(
                "INSERT INTO places_record (kind, id, rev, slot, body)
                 VALUES ('gear', ?1, 1, NULL, '{\"kind\": \"switch\"}')",
                [format!("dev:{empty}")],
            )?;
            // … and nobody can empty the Site of SW-2 any more. Nothing is put
            // back before nothing: that text comes first.
            conn.execute_batch(&format!(
                "CREATE TRIGGER stuck BEFORE UPDATE ON docs
                 WHEN NEW.id = '{empty}' AND json_extract(NEW.body, '$.site') = ''
                 BEGIN SELECT RAISE(ABORT, 'stuck'); END"
            ))
        })
        .unwrap();
    let err = world
        .refused(
            "places.apply",
            json!({"ops": [
                {"op": "gear.put", "ref": "SW-1", "place": "Building C"},
                {"op": "gear.put", "ref": "SW-2", "place": "Building C"},
            ]}),
        )
        .await;
    assert_eq!(err.code, "conflict", "{err}");
    assert_eq!(
        world.site(&empty).await,
        "Building C",
        "the one that is stuck"
    );
    assert_eq!(world.site(&filled).await, "Building B");
}
