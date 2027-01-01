//! `review.*`: where the record and the inventory say two things, and what
//! becomes of it.

use nocturne_app::util::now_ms;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, next, rows, text};

async fn open(world: &World) -> Vec<Value> {
    rows(&world.ask("review.list", json!({})).await)
}

async fn only(world: &World, word: &str) -> Value {
    let mut all = rows(&world.ask("review.list", json!({"words": [word]})).await);
    assert_eq!(all.len(), 1, "{all:#?}");
    all.remove(0)
}

fn labels(finding: &Value) -> Vec<String> {
    finding["offers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|offer| text(&offer["label"]))
        .collect()
}

/// A device in Closet 2A with the Site of another building.
async fn contradicted(world: &World) -> String {
    world.campus().await;
    let id = world
        .device_with(json!({"name": "SW-1", "site": "Building C"}))
        .await;
    world
        .write(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    id
}

#[tokio::test]
async fn a_place_that_contradicts_the_site_is_a_finding_with_both_ways_out() {
    let world = World::new();
    let id = contradicted(&world).await;
    let one = only(&world, "site_differs").await;
    assert_eq!(
        one["text"],
        "SW-1 is written down in Building B / Closet 2A, and the inventory has “Building C” as \
         its Site."
    );
    assert_eq!(one["written"]["text"], "Building B / Closet 2A");
    assert_eq!(one["written"]["basis"]["by"], "This computer");
    assert_eq!(one["seen"]["text"], "Building C");
    assert_eq!(one["leans"], "cannot_tell");
    assert_eq!(one["refs"][0]["name"], "SW-1");
    assert!(one["since"].as_i64().unwrap() > now_ms() - 60_000);
    assert_eq!(
        labels(&one),
        [
            "Put it in Building C",
            "Write “Building B” into the inventory"
        ]
    );
    let summary = world.ask("review.summary", json!({})).await;
    assert_eq!(
        summary,
        json!({"findings": 1, "proposals": 0, "words": {"site_differs": 1}})
    );

    // The one is taken: the record follows the inventory.
    let took = world
        .ask("review.settle", json!({"keys": [one["key"]], "do": "take"}))
        .await;
    assert_eq!(world.path("SW-1").await, "Building C");
    assert!(open(&world).await.is_empty());
    world
        .ask("places.undo", json!({"step": took["step"]}))
        .await;
    // And the other: the inventory follows the record, whoever had typed it.
    let took = world
        .ask(
            "review.settle",
            json!({"keys": [one["key"]], "do": "take", "story": 1}),
        )
        .await;
    assert_eq!(world.path("SW-1").await, "Building B / Closet 2A");
    assert_eq!(world.site(&id).await, "Building B");
    assert!(open(&world).await.is_empty());
    world
        .ask("places.undo", json!({"step": took["step"]}))
        .await;
    assert_eq!(world.site(&id).await, "Building C", "as it was");
    assert_eq!(open(&world).await.len(), 1);
}

#[tokio::test]
async fn a_site_said_more_coarsely_or_more_exactly_contradicts_nothing() {
    let world = World::new();
    world.campus().await;
    for (name, site) in [
        ("SW-1", "building b"),
        ("SW-2", "Closet 2A"),
        ("SW-3", ""),
        ("SW-4", "HQ / Main"),
    ] {
        world.device_with(json!({"name": name, "site": site})).await;
    }
    world
        .write(json!([
            {"op": "place.save", "tmp": "h", "name": "HQ", "kind": "area"},
            {"op": "place.save", "tmp": "m", "name": "Main", "kind": "building", "parent": "tmp:h"},
            {"op": "place.save", "tmp": "o", "name": "Branch", "kind": "area"},
            {"op": "place.save", "name": "Main", "kind": "building", "parent": "tmp:o"},
            {"op": "gear.put", "ref": "SW-1", "place": "Rack 1"},
            {"op": "gear.put", "ref": "SW-2", "place": "Building B"},
            {"op": "gear.put", "ref": "SW-3", "place": "Building C"},
            {"op": "gear.put", "ref": "SW-4", "place": "tmp:m"},
        ]))
        .await;
    assert_eq!(open(&world).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_site_nobody_has_a_building_for_becomes_one_with_its_devices_in_it() {
    let world = World::new();
    world.campus().await;
    for name in ["SW-1", "SW-2"] {
        world
            .device_with(json!({"name": name, "site": "Warehouse"}))
            .await;
    }
    let one = only(&world, "site_without_building").await;
    assert_eq!(
        one["text"],
        "2 devices have “Warehouse” as the Site, and no place is called so, so they have no place."
    );
    assert_eq!(
        labels(&one),
        ["Make a building of it, with 2 devices in it"]
    );
    world
        .ask("review.settle", json!({"keys": [one["key"]], "do": "take"}))
        .await;
    assert_eq!(world.path("SW-2").await, "Warehouse");
    let made = world.ask("places.search", json!({"q": "Warehouse"})).await;
    assert_eq!(made["hits"][0]["kind"], "building");
    assert!(open(&world).await.is_empty());
}

#[tokio::test]
async fn where_its_devices_stand_in_one_building_a_site_is_another_name_of_that() {
    let world = World::new();
    world.campus().await;
    world
        .device_with(json!({"name": "SW-1", "site": "B-Wing"}))
        .await;
    world
        .write(json!([
            {"op": "place.save", "ref": "Building B", "aliases": [{"name": "Main house"}]},
            {"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"},
        ]))
        .await;
    let one = only(&world, "site_without_building").await;
    assert_eq!(labels(&one)[0], "It is another name of Building B");
    world
        .ask("review.settle", json!({"keys": [one["key"]], "do": "take"}))
        .await;
    assert!(open(&world).await.is_empty());
    for name in ["b-wing", "main house"] {
        assert_eq!(world.get(name).await["name"], "Building B", "{name}");
    }
}

#[tokio::test]
async fn two_things_of_one_name_are_found_and_a_box_that_is_the_device_becomes_it() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "sw-attic", "kind": "unmanaged_switch", "place": "Closet 2A"},
            // Every rack has one of these.
            {"op": "gear.save", "name": "Panel 1", "kind": "panel", "place": "Rack 1"},
            {"op": "gear.save", "name": "Panel 1", "kind": "panel", "place": "Building C"},
        ]))
        .await;
    assert!(open(&world).await.is_empty());
    let id = world.device("SW-ATTIC").await;
    let one = only(&world, "same_name").await;
    let said = text(&one["text"]);
    assert!(
        said.starts_with("Two things are called ")
            && said.contains("in Building B / Closet 2A")
            && said.contains("in the inventory, without a place"),
        "{said}"
    );
    assert_eq!(labels(&one), ["They are one thing"]);
    world
        .ask("review.settle", json!({"keys": [one["key"]], "do": "take"}))
        .await;
    assert!(open(&world).await.is_empty());
    let page = world.get(&format!("gear:dev:{id}")).await;
    assert_eq!(page["name"], "SW-ATTIC");
    assert_eq!(world.path("SW-ATTIC").await, "Building B / Closet 2A");
}

#[tokio::test]
async fn two_printers_of_one_name_are_nobodys_to_merge_but_can_be_kept() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Printer", "kind": "printer", "place": "Building B"},
            {"op": "gear.save", "name": "Printer", "kind": "printer", "place": "Building C"},
        ]))
        .await;
    let one = only(&world, "same_name").await;
    assert_eq!(labels(&one), Vec::<String>::new());
    let err = world
        .refused("review.settle", json!({"keys": [one["key"]], "do": "take"}))
        .await;
    assert_eq!(err.code, "invalid");
    world
        .ask(
            "review.settle",
            json!({"keys": [one["key"]], "do": "keep", "why": "both are signed so"}),
        )
        .await;
    assert!(open(&world).await.is_empty());
    assert_eq!(
        world.ask("review.summary", json!({})).await["findings"],
        json!(0)
    );
    let resting = rows(&world.ask("review.list", json!({"state": "resting"})).await);
    assert_eq!(resting[0]["rests"]["do"], "keep");
    assert_eq!(resting[0]["rests"]["why"], "both are signed so");
    assert_eq!(resting[0]["rests"]["by"], "This computer");
    // A third one is another question than the two that were kept.
    world
        .write(json!([{"op": "gear.save", "name": "printer", "kind": "printer"}]))
        .await;
    assert!(text(&only(&world, "same_name").await["text"]).starts_with("Three things"));
}

#[tokio::test]
async fn a_device_that_is_gone_is_put_aside_with_its_cables_or_without() {
    for (story, cables) in [(0, 0), (1, 1)] {
        let world = World::new();
        world.campus().await;
        let id = world.device("SW-1").await;
        world.device("SW-2").await;
        world
            .write(json!([
                {"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"},
                {"op": "cable.connect", "a": "SW-1 1", "b": "SW-2 1"},
            ]))
            .await;
        world.ask("devices.delete", json!({ "ids": [id] })).await;
        let one = only(&world, "device_gone").await;
        let said = text(&one["text"]);
        assert!(
            said.starts_with("SW-1 is no longer in the inventory, since "),
            "{said}"
        );
        assert!(
            said.ends_with(
                "It is written down in Building B / Closet 2A. One cable still ends on it."
            ),
            "{said}"
        );
        assert_eq!(one["leans"], "seen");
        world
            .ask(
                "review.settle",
                json!({"keys": [one["key"]], "do": "take", "story": story}),
            )
            .await;
        assert!(open(&world).await.is_empty());
        let left = world
            .app
            .store()
            .with(|db| {
                db.query_row(
                    "SELECT COUNT(*) FROM places_record WHERE kind = 'cable'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
            })
            .unwrap();
        assert_eq!(left, cables, "story {story}");
    }
}

#[tokio::test]
async fn what_is_kept_rests_until_one_of_the_two_says_something_else() {
    let world = World::new();
    let id = contradicted(&world).await;
    let one = only(&world, "site_differs").await;
    world
        .ask("review.settle", json!({"keys": [one["key"]], "do": "keep"}))
        .await;
    assert!(open(&world).await.is_empty());
    world
        .ask("devices.update", json!({"id": id, "site": "Main office"}))
        .await;
    world
        .write(json!([{"op": "place.save", "name": "Main office", "kind": "building"}]))
        .await;
    let again = only(&world, "site_differs").await;
    assert_ne!(again["key"], one["key"]);
}

#[tokio::test]
async fn ignoring_needs_a_reason_and_ends_by_itself() {
    let world = World::new();
    contradicted(&world).await;
    let key = only(&world, "site_differs").await["key"].clone();
    let ignore = |more: Value| {
        let mut params = json!({"keys": [key], "do": "ignore"});
        params
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        params
    };
    for bad in [
        json!({}),
        json!({"why": "  "}),
        json!({"why": "later", "until": 5}),
        json!({"why": "later", "until": now_ms() + 400 * 86_400_000_i64}),
    ] {
        let err = world.refused("review.settle", ignore(bad)).await;
        assert_eq!(err.code, "invalid", "{err}");
    }
    world
        .ask("review.settle", ignore(json!({"why": "it moves in May"})))
        .await;
    let resting = rows(&world.ask("review.list", json!({"state": "resting"})).await);
    let until = resting[0]["rests"]["until"].as_i64().unwrap();
    let days = (until - now_ms()) as f64 / 86_400_000.0;
    assert!((29.0..31.0).contains(&days), "{days}");
    // Until the next moment, and that is over at once.
    world
        .ask(
            "review.settle",
            ignore(json!({"why": "a moment", "until": now_ms() + 300})),
        )
        .await;
    super::common::until("it comes back", || async { !open(&world).await.is_empty() }).await;
}

#[tokio::test]
async fn more_than_twenty_are_shown_before_they_are_written() {
    let world = World::new();
    world.campus().await;
    let mut ops = Vec::new();
    for n in 0..21 {
        let name = format!("SW-{n}");
        world
            .device_with(json!({"name": name, "site": "Building C"}))
            .await;
        ops.push(json!({"op": "gear.put", "ref": name, "place": "Closet 2A"}));
    }
    world.write(json!(ops)).await;
    let first = world.ask("review.list", json!({"limit": 10})).await;
    assert_eq!((rows(&first).len(), &first["total"]), (10, &json!(21)));
    let second = world
        .ask("review.list", json!({"limit": 20, "cursor": first["next"]}))
        .await;
    assert_eq!(rows(&second).len(), 11);
    let keys: Vec<Value> = rows(&first)
        .iter()
        .chain(&rows(&second))
        .map(|row| row["key"].clone())
        .collect();
    let settle = json!({"keys": keys, "do": "take"});
    let err = world.refused("review.settle", settle.clone()).await;
    assert!(err.message.contains("21"), "{err}");
    let mut shown = settle.clone();
    shown["dry_run"] = json!(true);
    let preview = world.ask("review.settle", shown).await;
    assert_eq!(preview["counts"]["changed"], 21);
    assert_eq!(preview.get("step"), None);
    assert_eq!(open(&world).await.len(), 21, "nothing was written");
    let mut write = settle;
    write["hash"] = preview["hash"].clone();
    let done = world.ask("review.settle", write.clone()).await;
    assert!(done["step"].is_i64());
    assert_eq!(
        world.titles(json!({})).await[0],
        "Put right: 21 differences"
    );
    // Sent twice, it is settled already.
    let err = world.refused("review.settle", write).await;
    assert_eq!(err.code, "conflict");
}

#[tokio::test]
async fn several_sites_become_buildings_in_one_step() {
    let world = World::new();
    for (name, site) in [("SW-1", "North"), ("SW-2", "South")] {
        world.device_with(json!({"name": name, "site": site})).await;
    }
    let keys: Vec<Value> = open(&world)
        .await
        .iter()
        .map(|row| row["key"].clone())
        .collect();
    assert_eq!(keys.len(), 2);
    world
        .ask("review.settle", json!({"keys": keys, "do": "take"}))
        .await;
    assert_eq!(world.path("SW-1").await, "North");
    assert_eq!(world.path("SW-2").await, "South");
}

#[tokio::test]
async fn a_list_can_be_of_one_place_and_has_no_proposals_yet() {
    let world = World::new();
    contradicted(&world).await;
    for (inside, count) in [("Building B", 1), ("Closet 2A", 1), ("Building C", 0)] {
        let list = world.ask("review.list", json!({ "in": inside })).await;
        assert_eq!(list["total"], count, "{inside}");
    }
    let proposals = world.ask("review.list", json!({"proposals": true})).await;
    assert_eq!(proposals, json!({"rows": [], "total": 0}));
    for params in [json!({"words": ["spoon"]}), json!({"of": 1})] {
        assert_eq!(world.refused("review.list", params).await.code, "invalid");
    }
}

#[tokio::test]
async fn a_lab_is_there_to_be_wrong() {
    let world = World::new();
    world.campus().await;
    world
        .device_with(
            json!({"name": "R1", "site": "Atlantis", "lab": {"lab_id": "l1", "node_id": "n"}}),
        )
        .await;
    assert!(open(&world).await.is_empty());
}

#[tokio::test]
async fn whoever_shows_a_place_hears_that_there_is_something_to_look_at() {
    let world = World::new();
    world.campus().await;
    let mut events = world.app.subscribe();
    let closet = text(&world.get("Closet 2A").await["ref"]);
    world
        .device_with(json!({"name": "SW-1", "site": "Building C"}))
        .await;
    world
        .write(json!([{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]))
        .await;
    let heard = next(&mut events, "review.changed").await;
    assert_eq!(
        heard,
        json!({"place_ids": [closet.trim_start_matches("place:")]})
    );
    let key = only(&world, "site_differs").await["key"].clone();
    world
        .ask("review.settle", json!({"keys": [key], "do": "keep"}))
        .await;
    let heard = next(&mut events, "review.changed").await;
    assert_eq!(heard["place_ids"].as_array().unwrap().len(), 1);
}
