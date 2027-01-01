//! `places.search`: one box for everything, with the answer in the line.

use std::time::{Duration, Instant};

use nocturne_app::{App, AppResult};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, text};
use super::net::{self, Switch};

const CAM: &str = "00:1b:21:00:00:01";

async fn hits(world: &World, params: Value) -> Vec<Value> {
    world.ask("places.search", params).await["hits"]
        .as_array()
        .unwrap()
        .clone()
}

async fn titles(world: &World, params: Value) -> Vec<String> {
    hits(world, params)
        .await
        .iter()
        .map(|hit| text(&hit["title"]))
        .collect()
}

#[tokio::test]
async fn names_come_first_the_whole_one_before_what_only_begins_so() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world.device("SW-10").await;
    world.device("SW-2").await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Camera Gate 1", "kind": "camera", "place": "Building B"},
            {"op": "gear.save", "name": "Gatehouse phone", "kind": "phone", "place": "Building C"},
            {"op": "gear.save", "name": "Navigate", "kind": "computer", "place": "Building C"},
            {"op": "gear.save", "name": "Old one", "kind": "phone", "serial": "GATE-77"},
        ]))
        .await;
    assert_eq!(
        titles(&world, json!({"q": "sw1"})).await,
        ["SW-1", "SW-10"],
        "upper case and dashes aside"
    );
    assert_eq!(
        titles(&world, json!({"q": "sw"})).await,
        ["SW-1", "SW-2", "SW-10"]
    );
    assert_eq!(
        titles(&world, json!({"q": "gate"})).await,
        ["Gatehouse phone", "Old one", "Camera Gate 1", "Navigate"]
    );
    let gate = &hits(&world, json!({"q": "gate-77"})).await[0];
    assert_eq!(
        gate["matched"],
        json!({"by": "serial number", "text": "GATE-77"})
    );
    assert_eq!(gate["kind"], "phone");
    assert!(hits(&world, json!({"q": "…"})).await.is_empty());
}

#[tokio::test]
async fn by_an_old_name_it_is_found_and_the_answer_says_by_which() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([{"op": "gear.save", "name": "SW-7", "kind": "unmanaged_switch", "place": "Closet 2A"}]))
        .await;
    world
        .write(json!([{"op": "gear.save", "ref": "SW-7", "name": "SW-ATTIC"}]))
        .await;
    let hit = &hits(&world, json!({"q": "sw-7"})).await[0];
    assert_eq!(hit["title"], "SW-ATTIC");
    assert_eq!(hit["matched"]["by"], "old name");
    assert!(
        text(&hit["line"]).starts_with("In Building B / Closet 2A"),
        "{hit:#}"
    );
    assert_eq!(hit["place"]["path"][0]["name"], "Building B");
}

#[tokio::test]
async fn the_answer_stands_in_the_line_and_what_repairs_it_beside_it() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2").await.has(7, &[CAM]).read();
    world
        .write(json!([{"op": "gear.save", "name": "CAM-7", "kind": "camera", "macs": [CAM]}]))
        .await;
    // The first question reads the tables, and may take its moment.
    super::common::until("the map answers in time", || async {
        let answer = world.ask("places.search", json!({"q": "cam-7"})).await;
        answer["partial"] == json!([])
    })
    .await;
    let hit = &hits(&world, json!({"q": "cam-7"})).await[0];
    assert!(
        text(&hit["line"]).contains("On SW-B2 Gi1/0/7, alone there."),
        "{hit:#}"
    );
    assert_eq!(hit["offers"][0]["do"], "set_place");
    // A part of an address, off a sticker; and one nobody wrote anything for.
    assert_eq!(titles(&world, json!({"q": "2100.0001"})).await, ["CAM-7"]);
    Switch::new(&world, "SW-C1")
        .await
        .has(3, &["00:1b:21:00:00:02"])
        .read();
    let bare = &hits(&world, json!({"q": "00-1B-21-00-00-02"})).await[0];
    assert_eq!(bare["kind"], "address");
    assert_eq!(bare.get("ref"), None);
    assert!(
        text(&bare["line"]).starts_with("On SW-C1 Gi1/0/3, alone there."),
        "{bare:#}"
    );
}

/// "10.20.4.1" is the beginning of "10.20.4.10", and another machine.
#[tokio::test]
async fn an_address_is_looked_for_and_not_only_what_begins_like_it() {
    let world = World::mapped();
    world.campus().await;
    world
        .device_with(json!({"name": "NVR", "address": "10.20.4.10"}))
        .await;
    world
        .write(json!([{"op": "gear.save", "name": "CAM-GATE", "kind": "camera", "macs": [CAM]}]))
        .await;
    Switch::new(&world, "SW-B2").await.has(7, &[CAM]).read();
    net::router(&world, "R1", &[("10.20.4.1", CAM)]).await;
    super::common::until("the map answers in time", || async {
        let answer = world.ask("places.search", json!({"q": "10.20.4.1"})).await;
        answer["partial"] == json!([])
    })
    .await;
    let found = hits(&world, json!({"q": "10.20.4.1"})).await;
    assert_eq!(found[0]["title"], "CAM-GATE", "{found:#?}");
    assert_eq!(found[0]["kind"], "camera");
    assert!(text(&found[0]["ref"]).starts_with("gear:"));
    assert!(text(&found[0]["line"]).starts_with("On SW-B2 Gi1/0/7, alone"));
    assert_eq!(found[1]["title"], "NVR");
    // Whose address it is needs no second answer.
    let found = hits(&world, json!({"q": "10.20.4.10"})).await;
    assert_eq!(found.len(), 1, "{found:#?}");
}

#[tokio::test]
async fn whoever_is_slow_is_named_and_nobody_waits_for_them() {
    let world = World::with(|builder| {
        for method in ["locate.host", "ipam.search"] {
            builder.router.add(method, |_: App, _: Value| async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                AppResult::Ok(json!({}))
            });
        }
    });
    world.campus().await;
    world
        .write(json!([{"op": "gear.save", "name": "CAM-7", "kind": "camera", "macs": [CAM], "place": "Closet 2A"}]))
        .await;
    let started = Instant::now();
    let answer = world.ask("places.search", json!({"q": "cam"})).await;
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(answer["partial"], json!(["map", "ipam"]));
    assert_eq!(answer["hits"][0]["title"], "CAM-7");
    assert_eq!(answer["hits"][0]["line"], "Building B / Closet 2A");
}

#[tokio::test]
async fn what_only_ipam_knows_comes_after_and_never_twice() {
    let world = World::with(|builder| {
        net::map(builder);
        builder.router.add("ipam.search", |_: App, _: Value| async {
            AppResult::Ok(json!({"addresses": [
                {"ip": "10.20.4.14", "hostname": "printer-3"},
                {"ip": "10.20.4.15", "hostname": "Printer-Hall"},
                {"ip": "10.20.4.16"},
            ]}))
        });
    });
    world.campus().await;
    world
        .write(json!([{"op": "gear.save", "name": "Printer-Hall", "kind": "printer", "place": "Building B"}]))
        .await;
    let answer = world.ask("places.search", json!({"q": "printer"})).await;
    let found = answer["hits"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{answer:#}");
    assert_eq!(found[1]["title"], "printer-3");
    assert_eq!(found[1]["line"], "10.20.4.14, by IPAM");
    // Asked for one kind, or in one place, an address is no answer.
    let only = titles(&world, json!({"q": "printer", "kinds": ["printer"]})).await;
    assert_eq!(only, ["Printer-Hall"]);
}

#[tokio::test]
async fn in_a_place_or_of_a_kind_only_that_and_the_near_ones_first() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Panel 1", "kind": "panel", "place": "Building C"},
            {"op": "gear.save", "name": "Panel 2", "kind": "panel", "place": "Rack 1"},
            {"op": "gear.save", "name": "Panel phone", "kind": "phone", "place": "Rack 1"},
        ]))
        .await;
    assert_eq!(
        titles(&world, json!({"q": "panel", "in": "Building B"})).await,
        ["Panel 2", "Panel phone"]
    );
    assert_eq!(
        titles(&world, json!({"q": "panel", "kinds": ["panel"]})).await,
        ["Panel 1", "Panel 2"]
    );
    assert_eq!(
        titles(&world, json!({"q": "panel", "near": "Closet 2A"})).await,
        ["Panel 2", "Panel phone", "Panel 1"]
    );
    assert_eq!(
        titles(&world, json!({"q": "building", "kinds": ["building"]})).await,
        ["Building B", "Building C"]
    );
    let closet = &hits(&world, json!({"q": "closet"})).await[0];
    assert_eq!(closet["line"], "Building B");
    let building = &hits(&world, json!({"q": "building b"})).await[0];
    assert_eq!(building["line"], "a building");
    for params in [
        json!({}),
        json!({"q": "  "}),
        json!({"q": "x".repeat(1_001)}),
        json!({"q": "x", "kinds": ["spoon"]}),
        json!({"q": "x", "near_to": "y"}),
    ] {
        assert_eq!(world.refused("places.search", params).await.code, "invalid");
    }
    let nowhere = world
        .refused("places.search", json!({"q": "x", "in": "Building X"}))
        .await;
    assert_eq!(nowhere.code, "not_found");
}

#[tokio::test]
async fn a_secret_is_never_what_somebody_finds() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Closet 2A", "name": "Door code", "text": "482915"}),
        )
        .await;
    for q in ["482915", "4829", "Door code"] {
        let answer = world.ask("places.search", json!({ "q": q })).await;
        assert_eq!(answer["hits"], json!([]), "{q}");
    }
}

#[tokio::test]
async fn a_cable_is_found_by_its_number_and_says_what_it_connects() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    world.device("SW-2").await;
    world
        .write(json!([{"op": "cable.connect", "a": "SW-1 1", "b": "SW-2 1", "cable": {"number": "101"}}]))
        .await;
    let hit = &hits(&world, json!({"q": "101"})).await[0];
    assert_eq!(hit["kind"], "cable");
    let line = text(&hit["line"]);
    assert!(line.contains("SW-1") && line.contains("SW-2"), "{line}");
}
