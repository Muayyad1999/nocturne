//! `places.where`: the switch, the port and the building of what somebody asks
//! for, or why that cannot be said.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use nocturne_app::AppError;
use nocturne_cabling::escape::HOSTILE;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, rows, text};
use super::net::{self, Switch, offers, place, router};

const CAM: &str = "00:1b:21:00:00:01";
const PC: &str = "00:1b:21:00:00:02";
const PHONE: &str = "00:1b:21:00:00:03";

fn crowd(count: usize) -> Vec<String> {
    (0..count)
        .map(|n| format!("00:1b:22:00:{:02x}:{:02x}", n / 256, n % 256))
        .collect()
}

/// Two buildings with a switch in each, and a core between them that has
/// everything. The camera is on port 7 of the one in building B.
async fn two_buildings(world: &World) {
    world.campus().await;
    Switch::new(world, "SW-B2")
        .await
        .has(7, &[CAM])
        .has(48, &[PC, "00:1b:30:00:00:0c"])
        .is("00:1b:30:00:00:0b")
        .hears(48, "SW-CORE", "S I")
        .read();
    Switch::new(world, "SW-C1")
        .await
        .has(3, &[PC])
        .has(48, &[CAM, "00:1b:30:00:00:0c"])
        .hears(48, "SW-CORE", "S I")
        .read();
    Switch::new(world, "SW-CORE")
        .await
        .has(1, &[CAM, "00:1b:30:00:00:0b"])
        .has(2, &[PC])
        .is("00:1b:30:00:00:0c")
        .hears(2, "SW-C1.campus.example", "S I")
        .read();
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-B2", "place": "Closet 2A"},
            {"op": "gear.put", "ref": "SW-C1", "place": "Building C"},
        ]))
        .await;
}

#[tokio::test]
async fn a_camera_alone_on_its_port_has_the_building_of_the_switch_and_not_its_closet() {
    let world = World::mapped();
    two_buildings(&world).await;
    let row = world.whereis("001b.2100.0001").await;
    assert_eq!(row["word"], "port", "{row:#}");
    assert_eq!(
        row["text"],
        "On SW-B2 Gi1/0/7, alone there. In Building B, because it is on SW-B2 Gi1/0/7."
    );
    assert_eq!(place(&row), Some(("Building B".into(), true)));
    assert_eq!(row["place"]["from"], "switch");
    assert_eq!(row["place"]["served_by"]["name"], "Closet 2A");
    assert_eq!(row["near"]["device"], "SW-B2");
    assert_eq!(row["near"]["port"], "GigabitEthernet1/0/7");
    assert_eq!(row["near"]["others"], 0);
    assert_eq!(row["near"]["current"], true);
    assert_eq!(row["thing"]["name"]["from"], "maker");
    assert_eq!(row["thing"]["mac"], CAM);
    let how = row["how"].as_array().unwrap();
    assert!(
        how.iter()
            .any(|step| text(step).starts_with("SW-CORE Gi1/0/1 has it, which leads to SW-B2")),
        "the way there is said: {how:?}"
    );
    let other = world.whereis(PC).await;
    assert_eq!(other["near"]["device"], "SW-C1");
    assert_eq!(place(&other), Some(("Building C".into(), true)));
}

#[tokio::test]
async fn a_port_nobody_knows_to_lead_on_leaves_the_building_open() {
    let world = World::mapped();
    world.campus().await;
    // SW-X names nobody, and no address of a switch is on its port 48.
    Switch::new(&world, "SW-B2").await.has(7, &[CAM]).read();
    Switch::new(&world, "SW-X").await.has(48, &[CAM, PC]).read();
    world
        .write(json!([{"op": "gear.put", "ref": "SW-B2", "place": "Building B"}]))
        .await;
    let row = world.whereis(CAM).await;
    assert_eq!(row["word"], "behind", "{row:#}");
    assert_eq!(place(&row), None);
    assert_eq!(row.get("near"), None, "nobody can say which");
    assert_eq!(row["one_of"].as_array().unwrap().len(), 2);
    assert_eq!(
        row["text"],
        "Behind SW-B2 Gi1/0/7 or SW-X Gi1/0/48: nobody can say which of them leads to the other."
    );
}

#[tokio::test]
async fn a_camera_behind_a_box_has_its_building_and_no_port() {
    let world = World::mapped();
    world.campus().await;
    let many = crowd(8);
    let mut macs: Vec<&str> = many.iter().map(String::as_str).collect();
    macs.push(CAM);
    Switch::new(&world, "SW-B2").await.has(12, &macs).read();
    world
        .write(json!([{"op": "gear.put", "ref": "SW-B2", "place": "Closet 2A"}]))
        .await;
    let before = world.whereis(CAM).await;
    assert_eq!(before["word"], "behind");
    assert_eq!(
        before["text"],
        "Behind SW-B2 Gi1/0/12 with 8 others; nobody has named what is there."
    );
    assert_eq!(place(&before), None, "a crowd has no building");
    assert_eq!(offers(&before)["name_box"], "Name what is there");
    assert_eq!(before["offers"][0]["to"], before["near"]["ref"]);

    world
        .write(json!([
            {"op": "gear.save", "tmp": "a", "name": "ATTIC-B", "kind": "unmanaged_switch", "ports": "8"},
            {"op": "cable.connect", "a": "tmp:a", "b": "SW-B2 12"},
        ]))
        .await;
    let no_place = world.whereis(CAM).await;
    assert_eq!(no_place["word"], "box", "{no_place:#}");
    assert_eq!(
        no_place["text"],
        "On ATTIC-B, port not known: its ports cannot be read. It hangs on SW-B2 Gi1/0/12. \
         Nobody has said in which building ATTIC-B is."
    );
    assert_eq!(
        place(&no_place),
        None,
        "the switch above says nothing about it"
    );
    assert_eq!(offers(&no_place)["set_place"], "Set the place of ATTIC-B");

    world
        .write(json!([{"op": "gear.put", "ref": "ATTIC-B", "place": "Building C"}]))
        .await;
    let row = world.whereis(CAM).await;
    assert_eq!(place(&row), Some(("Building C".into(), true)));
    assert_eq!(row["place"]["from"], "box");
    assert_eq!(row["on"]["name"], "ATTIC-B");
    assert_eq!(row["near"]["device"], "SW-B2");

    // Its port on the box, as somebody wrote it.
    world
        .write(json!([
            {"op": "gear.save", "tmp": "c", "name": "CAM-GATE", "kind": "camera", "macs": [CAM]},
            {"op": "cable.connect", "a": "tmp:c", "b": "ATTIC-B 3"},
        ]))
        .await;
    let row = world.whereis("CAM-GATE").await;
    assert_eq!(row["word"], "box_port", "{row:#}");
    assert!(
        text(&row["text"]).starts_with("On ATTIC-B port 3 (This computer, "),
        "{}",
        row["text"]
    );
    assert!(text(&row["text"]).contains("which hangs on SW-B2 Gi1/0/12. In Building C, because"));
    assert_eq!(row["on"]["port"], "3");

    // And behind a second box, which hangs on the first.
    world
        .write(json!([
            {"op": "gear.save", "tmp": "d", "name": "ATTIC-D", "kind": "unmanaged_switch", "ports": "8", "place": "Building B"},
            {"op": "cable.connect", "a": "tmp:d 8", "b": "ATTIC-B 7"},
            {"op": "gear.save", "tmp": "c", "name": "CAM-YARD", "kind": "camera", "macs": [&many[0]]},
            {"op": "cable.connect", "a": "tmp:c", "b": "tmp:d 2"},
        ]))
        .await;
    let row = world.whereis("CAM-YARD").await;
    assert!(
        text(&row["text"])
            .contains("which hangs on SW-B2 Gi1/0/12, through ATTIC-B. In Building B, because"),
        "{}",
        row["text"]
    );
    // The first one is no longer the only one there, and its port is written.
    let row = world.whereis("CAM-GATE").await;
    assert_eq!(row["word"], "box_port");
    assert_eq!(place(&row), Some(("Building C".into(), true)));
    assert_eq!(row["thing"]["name"]["text"], "CAM-GATE");
}

#[tokio::test]
async fn of_several_boxes_on_a_port_the_building_is_said_only_where_they_share_it() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2")
        .await
        .has(12, &[CAM, PC])
        .read();
    world
        .write(json!([
            {"op": "gear.save", "tmp": "a", "name": "ATTIC-1", "kind": "unmanaged_switch", "ports": "8", "place": "Closet 2A"},
            {"op": "gear.save", "tmp": "b", "name": "ATTIC-2", "kind": "unmanaged_switch", "ports": "8", "place": "Building B"},
            {"op": "cable.connect", "a": "tmp:a 1", "b": "SW-B2 12"},
            {"op": "cable.connect", "a": "tmp:b 1", "b": "tmp:a 8"},
        ]))
        .await;
    let row = world.whereis(CAM).await;
    assert_eq!(row["word"], "one_of", "{row:#}");
    assert!(
        text(&row["text"]).starts_with("On ATTIC-1 or ATTIC-2: both hang on SW-B2 Gi1/0/12."),
        "{}",
        row["text"]
    );
    assert_eq!(place(&row), Some(("Building B".into(), true)));
    world
        .write(json!([{"op": "gear.put", "ref": "ATTIC-2", "place": "Building C"}]))
        .await;
    let row = world.whereis(CAM).await;
    assert_eq!(place(&row), None);
    assert_eq!(row["one_of"][1]["place"]["path"][0]["name"], "Building C");
}

#[tokio::test]
async fn a_computer_behind_its_phone_has_port_and_building() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2")
        .await
        .has(7, &[PHONE, PC])
        .hears(7, "SEP001B21000003", "H P M")
        .read();
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-B2", "place": "Building B"},
            {"op": "gear.save", "name": "204", "kind": "phone", "macs": [PHONE]},
        ]))
        .await;
    let row = world.whereis(PC).await;
    assert_eq!(row["word"], "shared", "{row:#}");
    assert!(
        text(&row["text"]).starts_with("On SW-B2 Gi1/0/7, through phone 204."),
        "{}",
        row["text"]
    );
    assert_eq!(place(&row), Some(("Building B".into(), true)));
    let phone = world.whereis("204").await;
    assert!(
        text(&phone["text"]).starts_with("On SW-B2 Gi1/0/7, with the computer behind it."),
        "{}",
        phone["text"]
    );
}

#[tokio::test]
async fn whoever_is_on_the_wireless_is_near_the_access_point_and_moves() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2")
        .await
        .has(
            9,
            &[
                "00:1b:21:00:00:0a",
                "da:a1:19:00:00:01",
                "da:a1:19:00:00:02",
            ],
        )
        .hears(9, "AP-12", "T")
        .read();
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-B2", "place": "Building B"},
            {"op": "gear.save", "name": "AP-12", "kind": "access_point", "macs": ["00:1b:21:00:00:0a"], "place": "Building C"},
        ]))
        .await;
    let client = world.whereis("da:a1:19:00:00:01").await;
    assert_eq!(client["word"], "wifi", "{client:#}");
    assert_eq!(
        place(&client),
        Some(("Building C".into(), false)),
        "where the access point is, and not sure"
    );
    let own = world.whereis("AP-12").await;
    assert_eq!(own["word"], "shared", "{own:#}");
    assert!(
        text(&own["text"]).contains("On SW-B2 Gi1/0/9 itself, with 2 wireless clients."),
        "{}",
        own["text"]
    );
    assert!(
        text(&own["text"])
            .contains("It is written down in Building C, and the network shows it in Building B"),
        "both are said: {}",
        own["text"]
    );
}

#[tokio::test]
async fn glass_may_lead_to_another_building_until_somebody_says_it_does_not() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2")
        .await
        .of(49, "1000BaseLX SFP", &[CAM])
        .read();
    world
        .write(json!([{"op": "gear.put", "ref": "SW-B2", "place": "Building B"}]))
        .await;
    let row = world.whereis(CAM).await;
    assert_eq!(place(&row), Some(("Building B".into(), false)));
    assert!(
        text(&row["text"]).contains("Probably in Building B"),
        "{}",
        row["text"]
    );
    let offer = &row["offers"][0];
    assert_eq!(offer["do"], "same_building", "{row:#}");
    world.write(offer["ops"].clone()).await;
    let row = world.whereis(CAM).await;
    assert_eq!(place(&row), Some(("Building B".into(), true)));
    assert_eq!(row.get("offers"), None);
}

#[tokio::test]
async fn a_switch_or_a_thing_of_an_unknown_kind_inherits_no_building() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2")
        .await
        .has(5, &[CAM])
        .has(6, &[PC])
        .read();
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-B2", "place": "Building B"},
            {"op": "gear.save", "name": "Something", "macs": [CAM]},
            {"op": "gear.save", "name": "ATTIC-C", "kind": "unmanaged_switch", "macs": [PC]},
        ]))
        .await;
    let unknown = world.whereis("Something").await;
    assert_eq!(unknown["word"], "port");
    assert_eq!(place(&unknown), None, "{unknown:#}");
    assert_eq!(offers(&unknown)["say_kind"], "Say what it is");
    let passes_on = world.whereis("ATTIC-C").await;
    assert_eq!(place(&passes_on), None, "{passes_on:#}");
}

#[tokio::test]
async fn behind_a_switch_that_was_not_read_that_switch_is_named() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-CORE")
        .await
        .has(8, &[CAM, PC])
        .hears(8, "SW-9", "S I")
        .read();
    let nine = Switch::new(&world, "SW-9").await;
    world
        .write(json!([{"op": "gear.put", "ref": "SW-9", "place": "Building C"}]))
        .await;
    let row = world.whereis(CAM).await;
    assert_eq!(row["word"], "behind_switch", "{row:#}");
    assert!(
        text(&row["text"]).starts_with("On SW-9 or behind it; SW-9 was never read."),
        "{}",
        row["text"]
    );
    assert_eq!(offers(&row)["read"], "Read SW-9");
    assert_eq!(place(&row), Some(("Building C".into(), false)));
    // Read, and it does not have it.
    let _nine = nine.has(3, &[PC]).read();
    let row = world.whereis(CAM).await;
    assert_eq!(row["word"], "behind_switch", "{row:#}");
    assert!(text(&row["text"]).starts_with("Behind SW-9, read at "));
}

#[tokio::test]
async fn an_address_of_yesterday_is_last_and_one_of_never_says_which_switch_is_missing() {
    let world = World::mapped();
    world.campus().await;
    let nobody = world.whereis(CAM).await;
    assert_eq!(nobody["word"], "not_read", "{nobody:#}");
    assert_eq!(nobody["text"], "No switch has been read yet.");

    let b2 = Switch::new(&world, "SW-B2").await.has(7, &[CAM]).read();
    Switch::new(&world, "SW-9").await;
    world
        .write(json!([{"op": "gear.put", "ref": "SW-B2", "place": "Building B"}]))
        .await;
    let never = world.whereis(PC).await;
    assert_eq!(never["word"], "never", "{never:#}");
    assert_eq!(
        never["text"],
        "In no table. 1 of 2 switches were read; not SW-9 (never)."
    );
    assert_eq!(offers(&never)["read"], "Read SW-9");

    // Read again, and it is gone.
    let gone = b2.empty().read();
    let last = world.whereis(CAM).await;
    assert_eq!(last["word"], "last", "{last:#}");
    assert!(text(&last["text"]).starts_with("Not seen now. Until "));
    assert!(text(&last["text"]).contains("on SW-B2 Gi1/0/7"));
    assert_eq!(last["last"]["near"]["device"], "SW-B2");
    assert_eq!(last["last"]["place"]["path"][0]["name"], "Building B");
    assert_eq!(place(&last), None, "where it was is not where it is");

    // And a table of two days ago is no table of today.
    let old = gone.has(7, &[CAM]).read();
    assert_eq!(world.whereis(CAM).await["word"], "port");
    old.ago(48);
    assert_eq!(world.whereis(CAM).await["word"], "last");
}

#[tokio::test]
async fn an_ip_address_is_looked_for_by_its_card_and_without_one_that_is_said() {
    let world = World::mapped();
    two_buildings(&world).await;
    router(&world, "R1", &[("10.20.4.14", CAM)]).await;
    let row = world.whereis("10.20.4.14").await;
    assert_eq!(row["word"], "port");
    assert_eq!(row["thing"]["ip"], "10.20.4.14");
    assert_eq!(row["thing"]["mac"], CAM);
    let none = world.whereis("10.20.4.99").await;
    assert_eq!(none["word"], "no_mac");
    assert_eq!(
        none["text"],
        "No router that was read lists 10.20.4.99, so there is no address to look for."
    );
    assert_eq!(place(&none), None);
}

#[tokio::test]
async fn an_ip_address_says_whose_it_is_once_its_card_is_known() {
    const OWN: &str = "00:1b:21:00:77:01";
    let world = World::mapped();
    two_buildings(&world).await;
    world
        .write(json!([{"op": "gear.save", "name": "CAM-GATE", "kind": "camera", "macs": [CAM]}]))
        .await;
    Switch::with(&world, json!({"name": "SW-DIST", "role": "l3_switch"}))
        .await
        .is(OWN)
        .read();
    router(&world, "R1", &[("10.20.4.14", CAM), ("10.20.4.1", OWN)]).await;
    let row = world.whereis("10.20.4.14").await;
    assert_eq!(row["thing"]["name"]["text"], "CAM-GATE", "{row:#}");
    assert_eq!(row["thing"]["kind"], "camera");
    // A switch has its own address in no table, and is not missing.
    let row = world.whereis("10.20.4.1").await;
    assert_eq!(row["word"], "itself", "{row:#}");
    assert_eq!(row["text"], "SW-DIST: nobody has said where it stands.");
}

#[tokio::test]
async fn a_place_written_coarsely_is_made_exact_by_the_switch() {
    let world = World::mapped();
    two_buildings(&world).await;
    world
        .write(json!([
            {"op": "place.save", "tmp": "s", "name": "North campus", "kind": "site"},
            {"op": "place.move", "ref": "Building B", "to": "tmp:s"},
            {"op": "gear.save", "name": "CAM-GATE", "kind": "camera", "macs": [CAM], "place": "tmp:s"},
        ]))
        .await;
    let row = world.whereis("CAM-GATE").await;
    assert_eq!(
        place(&row),
        Some(("North campus / Building B".into(), true)),
        "{row:#}"
    );
    assert!(text(&row["text"]).contains("More exactly in North campus / Building B, because"));
}

/// Seen in the demo campus: the neighbours are heard on the members, the
/// addresses are learnt on the group, and nothing says which is which.
#[tokio::test]
async fn several_ports_used_as_one_are_the_way_to_a_switch_and_no_socket() {
    let world = World::mapped();
    two_buildings(&world).await;
    let core = || async {
        Switch::with(&world, json!({"name": "SW-MID", "role": "l3_switch"}))
            .await
            .bundle(1, &[CAM])
            .hears(11, "SW-B2", "Switch IGMP")
            .hears(12, "SW-B2", "Switch IGMP")
    };
    let middle = core().await.read();
    let row = world.whereis(CAM).await;
    assert_eq!(row["word"], "port", "{row:#}");
    assert_eq!(row["near"]["device"], "SW-B2");
    assert_eq!(place(&row), Some(("Building B".into(), true)));
    assert!(
        row["how"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| text(step).starts_with("SW-MID Po1 has it, which may lead to SW-B2;")),
        "{row:#}"
    );
    drop(middle);
}

#[tokio::test]
async fn behind_a_group_of_ports_no_building_is_claimed_while_a_switch_may_be_there() {
    const FAR: &str = "00:1b:21:00:88:01";
    let world = World::mapped();
    two_buildings(&world).await;
    world.device("SW-FAR").await;
    Switch::with(&world, json!({"name": "SW-MID"}))
        .await
        .bundle(1, &[FAR])
        .hears(11, "SW-FAR", "Switch IGMP")
        .hears(1, "R-EDGE", "Router")
        .routes(1)
        .read();
    world
        .write(json!([{"op": "gear.put", "ref": "SW-MID", "place": "Building C"}]))
        .await;
    let row = world.whereis(FAR).await;
    assert_eq!(row["word"], "behind", "{row:#}");
    assert_eq!(
        row["text"],
        "Behind SW-MID Po1: several ports used as one, which SW-MID does not name. They may \
         lead to SW-FAR."
    );
    assert_eq!(
        place(&row),
        None,
        "the building of SW-MID is not that of SW-FAR"
    );
    assert_eq!(offers(&row)["read"], "Read SW-FAR");
}

#[tokio::test]
async fn a_server_on_two_cables_is_probably_where_its_switch_is() {
    const SERVER: &str = "00:1b:21:00:88:02";
    let world = World::mapped();
    two_buildings(&world).await;
    Switch::with(&world, json!({"name": "SW-MID"}))
        .await
        .bundle(5, &[SERVER])
        .hears(1, "R-EDGE", "Router")
        .routes(1)
        .read();
    world
        .write(json!([{"op": "gear.put", "ref": "SW-MID", "place": "Building C"}]))
        .await;
    // Whoever is heard on a port with an IP address is not in the group.
    let row = world.whereis(SERVER).await;
    assert_eq!(row["word"], "port", "{row:#}");
    assert_eq!(row["near"]["port"], "Port-channel5");
    assert_eq!(place(&row), Some(("Building C".into(), false)));
}

#[tokio::test]
async fn what_has_no_address_is_where_it_was_put_and_a_switch_is_itself() {
    let world = World::mapped();
    two_buildings(&world).await;
    world
        .write(json!([
            {"op": "gear.save", "name": "UPS 1", "kind": "ups"},
            {"op": "gear.put", "ref": "UPS 1", "place": "Closet 2A", "at": {"spot": "on the floor"}},
            {"op": "cable.connect", "a": "SW-B2 48", "b": "SW-CORE 1"},
        ]))
        .await;
    let ups = world.whereis("ups 1").await;
    assert_eq!(ups["word"], "placed");
    assert!(
        text(&ups["text"]).starts_with("In Building B / Closet 2A, on the floor (This computer, "),
        "{}",
        ups["text"]
    );
    assert!(text(&ups["text"]).ends_with("It has no address to look for."));
    assert_eq!(place(&ups), Some(("Building B / Closet 2A".into(), true)));
    let switch = world.whereis("SW-B2").await;
    assert_eq!(switch["word"], "itself");
    assert!(
        text(&switch["text"]).starts_with("SW-B2: Building B / Closet 2A."),
        "{}",
        switch["text"]
    );
    let closet = world.whereis("Closet 2A").await;
    assert_eq!(
        (&closet["word"], &closet["text"]),
        (&json!("placed"), &json!("Building B / Closet 2A."))
    );
    let core = world.whereis("SW-CORE").await;
    assert_eq!(offers(&core)["set_place"], "Set its place");
    assert!(
        text(&core["text"]).starts_with("SW-CORE: nobody has said where it stands."),
        "{}",
        core["text"]
    );
}

#[tokio::test]
async fn a_name_nobody_has_offers_the_nearest_and_two_of_one_name_are_both_named() {
    let world = World::mapped();
    two_buildings(&world).await;
    let none = world.whereis("SW-COER").await;
    assert_eq!(none["word"], "no_such", "{none:#}");
    assert_eq!(none["candidates"][0]["name"], "SW-CORE");
    world
        .write(json!([
            {"op": "gear.save", "name": "Printer", "kind": "printer", "place": "Building B"},
            {"op": "gear.save", "name": "Printer", "kind": "printer", "place": "Building C"},
        ]))
        .await;
    let two = world.whereis("Printer").await;
    assert_eq!(two["word"], "which");
    assert_eq!(two["text"], "Two things are called that.");
    assert_eq!(two["candidates"][0]["line"], "Building B");
}

#[tokio::test]
async fn beyond_a_radio_link_is_the_building_of_the_far_radio_and_never_the_near_one() {
    let world = World::mapped();
    world.campus().await;
    Switch::new(&world, "SW-B2")
        .await
        .has(12, &[CAM, PC])
        .read();
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-B2", "place": "Building B"},
            {"op": "gear.save", "tmp": "a", "name": "HQ-ROOF", "kind": "radio_bridge", "place": "Building B"},
            {"op": "gear.save", "tmp": "b", "name": "BARN-ROOF", "kind": "radio_bridge", "place": "Building C"},
            {"op": "cable.connect", "a": "tmp:a", "b": "SW-B2 12"},
        ]))
        .await;
    let open = world.whereis(CAM).await;
    assert_eq!(open["word"], "air", "{open:#}");
    assert_eq!(place(&open), None);
    world
        .write(json!([{"op": "cable.connect", "a": "HQ-ROOF", "b": "BARN-ROOF", "cable": {"kind": "radio"}}]))
        .await;
    let row = world.whereis(CAM).await;
    assert!(
        text(&row["text"])
            .starts_with("Behind the radio link HQ-ROOF – BARN-ROOF, on the side of BARN-ROOF."),
        "{}",
        row["text"]
    );
    assert_eq!(place(&row), Some(("Building C".into(), true)));
}

#[tokio::test]
async fn a_switch_nobody_placed_lends_its_site_and_says_that_this_is_all_there_is() {
    let world = World::mapped();
    world.campus().await;
    Switch::with(&world, json!({"name": "SW-B2", "site": "building b"}))
        .await
        .has(7, &[CAM])
        .read();
    Switch::with(&world, json!({"name": "SW-Z", "site": "Nowhere Street"}))
        .await
        .has(7, &[PC])
        .read();
    let row = world.whereis(CAM).await;
    assert_eq!(place(&row), Some(("Building B".into(), false)));
    assert_eq!(row["place"]["from"], "site_text");
    assert_eq!(offers(&row)["set_place"], "Set the place of SW-B2");
    let other = world.whereis(PC).await;
    assert_eq!(place(&other), None, "{other:#}");
    assert!(text(&other["text"]).contains("Nobody has said in which building SW-Z is."));
}

// ---------------------------------------------------------------- its name

fn with_ipam(names: Value, found: Value) -> World {
    World::with(|builder| {
        super::net::map(builder);
        builder
            .router
            .add("ipam.names", move |_: nocturne_app::App, params: Value| {
                let asked: Vec<Value> = ["ips", "macs"]
                    .iter()
                    .flat_map(|key| params[key].as_array().cloned().unwrap_or_default())
                    .collect();
                let real = params.get("lab_id").is_none();
                let rows: Vec<Value> = names
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| {
                        real && (asked.contains(&row["ip"]) || asked.contains(&row["mac"]))
                    })
                    .cloned()
                    .collect();
                async move { nocturne_app::AppResult::Ok(rows) }
            });
        builder
            .router
            .add("ipam.search", move |_: nocturne_app::App, _: Value| {
                let found = found.clone();
                async move { nocturne_app::AppResult::Ok(json!({"addresses": found})) }
            });
    })
}

#[tokio::test]
async fn a_lease_names_the_computer_on_a_port() {
    let world = with_ipam(
        json!([{"ip": "10.20.4.14", "mac": CAM, "name": "HR-PC-12", "from": "lease", "at": 1_700_000_000_000_i64}]),
        json!([{"ip": "10.20.4.14", "hostname": "HR-PC-12.campus.example"}]),
    );
    two_buildings(&world).await;
    router(&world, "R1", &[("10.20.4.14", CAM)]).await;
    let row = world.whereis(CAM).await;
    assert_eq!(
        row["thing"]["name"],
        json!({"text": "HR-PC-12", "from": "lease", "at": 1_700_000_000_000_i64})
    );
    assert_eq!(row["thing"]["ip"], "10.20.4.14");
    // Typed, it is found by it, although nothing here is called that.
    let named = world.whereis("hr-pc-12").await;
    assert_eq!(named["word"], "port", "{named:#}");
    assert_eq!(named["near"]["device"], "SW-B2");
    // And it became no record.
    assert_eq!(
        world.ask("places.list", json!({})).await["things"]["written"]
            .as_u64()
            .unwrap_or(0),
        0
    );
    assert!(
        !world
            .ask("places.contents", json!({"ref": "Building B"}))
            .await
            .to_string()
            .contains("HR-PC-12")
    );
}

#[tokio::test]
async fn two_addresses_of_one_name_are_both_said() {
    let (one, other) = ("10.20.4.14", "10.20.4.15");
    let world = with_ipam(
        json!([
            {"ip": one, "name": "SRV-3", "from": "dns", "at": 1},
            {"ip": other, "name": "SRV-3", "from": "dns", "at": 1},
        ]),
        json!([{"ip": one, "hostname": "SRV-3"}, {"ip": other, "hostname": "SRV-3"}]),
    );
    let row = world.whereis("srv-3").await;
    assert_eq!(row["word"], "which");
    assert_eq!(
        row["text"],
        "Two addresses are called that, by IPAM: 10.20.4.14 and 10.20.4.15."
    );
}

#[tokio::test]
async fn the_network_of_an_address_is_a_hint_and_no_place() {
    let world = with_ipam(
        json!([{"ip": "10.20.4.99", "network": {"cidr": "10.20.4.0/24", "site": "HQ"}}]),
        json!([]),
    );
    two_buildings(&world).await;
    let row = world.whereis("10.20.4.99").await;
    assert!(
        text(&row["text"]).ends_with("Its network, 10.20.4.0/24, is noted for HQ."),
        "{}",
        row["text"]
    );
    assert_eq!(place(&row), None);
}

#[tokio::test]
async fn a_hostile_name_is_plain_text_everywhere() {
    for name in HOSTILE {
        let world = with_ipam(
            json!([{"ip": "10.20.4.14", "mac": CAM, "name": name, "from": "dns", "at": 1}]),
            json!([]),
        );
        world.campus().await;
        Switch::new(&world, "SW-B2")
            .await
            .has(7, &[CAM])
            .has(8, &[PC])
            .hears(8, name, "S I")
            .read();
        for mac in [CAM, PC] {
            let row = world.whereis(mac).await;
            for text in [&row["text"], &row["thing"]["name"]["text"]] {
                let text = text.as_str().unwrap();
                assert!(
                    !text
                        .chars()
                        .any(|ch| ch.is_control() || ('\u{202a}'..='\u{202e}').contains(&ch)),
                    "{text:?}"
                );
                assert!(text.chars().count() < 400, "{text}");
            }
        }
    }
}

// ---------------------------------------------------------------- the edges

#[tokio::test]
async fn lab_and_real_never_share_an_answer() {
    let world = World::mapped();
    two_buildings(&world).await;
    let lab = json!({"lab_id": "lab-1", "node_id": "n1"});
    let twin = Switch::with(&world, json!({"name": "SW-B2-twin", "lab": lab}))
        .await
        .has(5, &[CAM, "00:1b:21:00:00:77"])
        .read();
    let real = world.whereis(CAM).await;
    assert_eq!(real["near"]["port"], "GigabitEthernet1/0/7", "{real:#}");
    let answer = world
        .ask("places.where", json!({"queries": [CAM], "lab_id": "lab-1"}))
        .await;
    assert_eq!(answer["reading"]["of"], 1, "the lab has one switch");
    let row = &rows(&answer)[0];
    assert_eq!(row["near"]["device_id"], json!(twin.id));
    assert_eq!(row["near"]["others"], 1);
    // Only the lab has this one, and a real thing of that address is not it.
    let only = world.whereis("00:1b:21:00:00:77").await;
    assert_eq!(only["near"]["device_id"], json!(twin.id));
    let gateway = world
        .device_with(json!({"name": "R-twin", "role": "router", "lab": {"lab_id": "lab-1", "node_id": "n2"}}))
        .await;
    nocturne_app::collect::store(
        &world.app,
        &gateway,
        nocturne_drivers::model::Kind::Arp,
        vec![json!({"ip": "10.99.0.7", "mac": "00:1b:21:00:00:77", "interface": "Vlan10"})],
        "cli",
    )
    .unwrap();
    let only = world.whereis("10.99.0.7").await;
    assert_eq!(only["near"]["device_id"], json!(twin.id), "{only:#}");
    world
        .write(json!([{"op": "gear.save", "name": "CAM-7", "kind": "camera", "macs": ["00:1b:21:00:00:77"]}]))
        .await;
    let real = world.whereis("CAM-7").await;
    assert_eq!(real["word"], "never", "{real:#}");
}

#[tokio::test]
async fn without_a_map_it_says_so_and_keeps_what_is_written() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([{"op": "gear.save", "name": "CAM-7", "kind": "camera", "macs": [CAM], "place": "Building B"}]))
        .await;
    let row = world.whereis("CAM-7").await;
    assert_eq!(place(&row), Some(("Building B".into(), true)));
    assert!(
        text(&row["text"]).contains("This build cannot look for addresses"),
        "{}",
        row["text"]
    );
    let failing = World::with(|builder| {
        builder
            .router
            .add("locate.host", |_: nocturne_app::App, _: Value| async {
                Err::<Value, _>(AppError::internal("the tables are locked"))
            });
    });
    let row = failing.whereis(CAM).await;
    assert_eq!(row["word"], "not_looked", "nobody looked into a table");
    assert_eq!(row["text"], "The map could not say: the tables are locked.");
}

/// The map reads every table for every address, and the monitor collects
/// something every few seconds.
#[tokio::test]
async fn the_map_is_asked_again_only_when_an_address_may_have_moved() {
    let asked = Arc::new(Mutex::new(0));
    let count = asked.clone();
    let world = World::with(|builder| {
        builder.router.add(
            "locate.host",
            move |app: nocturne_app::App, params: Value| {
                *count.lock().unwrap() += 1;
                async move { net::locate(&app, &params) }
            },
        );
    });
    two_buildings(&world).await;
    let switch = Switch::new(&world, "SW-X").await.read();
    let times = || *asked.lock().unwrap();
    world.whereis(CAM).await;
    assert_eq!(times(), 1);
    let health = vec![json!({"cpu_pct": 3.0})];
    nocturne_app::collect::store(
        &world.app,
        &switch.id,
        nocturne_drivers::model::Kind::Health,
        health,
        "snmp",
    )
    .unwrap();
    world.device("SW-NEW").await;
    world.whereis(CAM).await;
    assert_eq!(times(), 1, "nothing of that moves an address");
    switch.read();
    world.whereis(CAM).await;
    assert_eq!(times(), 2, "a table was read anew");
}

#[tokio::test]
async fn a_lab_nobody_has_is_no_empty_table() {
    let world = World::with(|builder| {
        builder
            .router
            .add("locate.host", |_: nocturne_app::App, _: Value| async {
                Err::<Value, _>(AppError::new("not_found", "no lab with the id `gone`"))
            });
    });
    let answer = world
        .ask("places.where", json!({"queries": [CAM], "lab_id": "gone"}))
        .await;
    assert_eq!(rows(&answer)[0]["word"], "not_looked", "{answer}");
}

#[tokio::test]
async fn a_learnt_address_gives_no_right() {
    let world = World::mapped();
    two_buildings(&world).await;
    let row = world.whereis(CAM).await;
    assert!(row["place"]["sure"].as_bool().unwrap());
    // Worked out, and nowhere written: no list of what is in the building has
    // it, and those lists are what a right is made from.
    let of = world.ask("places.of", json!({"macs": [CAM]})).await;
    assert_eq!(rows(&of)[0].get("place"), None, "{of}");
    assert_eq!(
        world.history(json!({})).await.len(),
        2,
        "asking wrote nothing"
    );
}

#[tokio::test]
async fn a_question_without_an_end_is_refused() {
    let world = World::mapped();
    let many: Vec<String> = (0..1_001).map(|n| n.to_string()).collect();
    for params in [
        json!({}),
        json!({ "queries": many }),
        json!({"queries": ["x".repeat(1_001)]}),
        json!({"refs": ["nonsense"]}),
        json!({"refs": ["contact:1"]}),
    ] {
        let err = world.refused("places.where", params).await;
        assert_eq!(err.code, "invalid", "{err}");
    }
    let gone = world
        .ask("places.where", json!({"refs": ["gear:gone"]}))
        .await;
    assert_eq!(rows(&gone)[0]["word"], "no_such");
}

#[tokio::test]
async fn a_hundred_cameras_on_sixty_switches_are_answered_while_somebody_waits() {
    // The map's own time is not what is measured here.
    let known: Arc<Mutex<HashMap<String, Value>>> = Arc::default();
    let map = known.clone();
    let world = World::with(|builder| {
        builder
            .router
            .add("locate.host", move |_: nocturne_app::App, params: Value| {
                let found = map.lock().unwrap()[params["query"].as_str().unwrap()].clone();
                async move {
                    nocturne_app::AppResult::Ok(json!({"mac": params["query"], "locations": found}))
                }
            });
    });
    world.campus().await;
    let everything = crowd(2_400);
    let mut cameras = Vec::new();
    for n in 0..60 {
        let own = &everything[n * 40..(n + 1) * 40];
        let mut switch = Switch::new(&world, &format!("SW-{n}")).await;
        for (port, mac) in own.iter().enumerate() {
            switch = switch.has(port as u32 + 1, &[mac.as_str()]);
        }
        let others: Vec<&str> = everything
            .iter()
            .filter(|mac| !own.contains(mac))
            .step_by(7)
            .map(String::as_str)
            .collect();
        let switch = switch.has(48, &others).hears(48, "SW-CORE", "S I").read();
        let now = nocturne_app::util::now_ms();
        let mut known = known.lock().unwrap();
        for (port, mac) in own
            .iter()
            .enumerate()
            .map(|(port, mac)| (port + 1, mac.as_str()))
            .chain(others.iter().map(|mac| (48, *mac)))
        {
            let list = known.entry(mac.to_owned()).or_insert_with(|| json!([]));
            list.as_array_mut().unwrap().push(json!({
                "device_id": switch.id, "interface": format!("Gi1/0/{port}"),
                "vlan": 10, "seen_at": now,
            }));
        }
        cameras.extend(own.iter().take(2).cloned());
    }
    cameras.truncate(100);
    let queries = json!({ "queries": cameras });
    for round in ["first", "second"] {
        let started = Instant::now();
        let answer = world.ask("places.where", queries.clone()).await;
        let took = started.elapsed();
        println!("{round}: a hundred on sixty switches in {took:?}");
        assert!(rows(&answer).iter().all(|row| row["word"] == "port"));
        if round == "second" {
            assert!(took.as_millis() < 2_000, "{took:?}");
        }
    }
}
