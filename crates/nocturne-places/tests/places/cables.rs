//! Ports and cables: ranges, sockets that are taken, a whole way taken out.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, problems, text};

async fn closet(world: &World) {
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Panel A", "kind": "panel", "ports": "24", "place": "Closet 2A"},
            {"op": "gear.save", "name": "Panel B", "kind": "panel", "ports": "24", "place": "Building C"},
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "24p+4x", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-2", "kind": "switch", "ports": "24", "place": "Building C"},
        ]))
        .await;
}

async fn count(world: &World, kind: &str) -> i64 {
    world
        .app
        .store()
        .with(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM places_record WHERE kind = ?1",
                [kind],
                |row| row.get(0),
            )
        })
        .unwrap()
}

#[tokio::test]
async fn twenty_four_cords_are_one_line_and_a_number_each() {
    let world = World::new();
    closet(&world).await;
    let op = json!({"op": "cable.connect", "a": "SW-1 1-24", "b": "Panel A 1-24",
        "cable": {"number": "00[101-124]", "look": {"colour": "blue"}}});
    world.write(json!([op])).await;
    assert_eq!(count(&world, "cable").await, 24);
    let last = world.get("00124").await;
    let line = &last["record"]["lines"][0];
    assert!(text(&line["a"]["port"]).ends_with("|f|24"), "{last}");
    assert!(text(&line["b"]["port"]).ends_with("|f|24"), "{last}");
    assert_eq!(last["record"]["kind"], "cord");

    // The same list pasted a second time makes nothing twice.
    let again = world.write(json!([op])).await;
    assert_eq!(again["counts"]["same"], 1, "{again}");
    assert_eq!(count(&world, "cable").await, 24);

    // Sides of different length are nobody's guess.
    let wrong = world
        .preview(json!([
            {"op": "cable.connect", "a": "SW-2 1-12", "b": "Panel B 1-24"},
            {"op": "cable.connect", "a": "SW-2 1-2", "b": "Panel B 1-2", "cable": {"number": "00[201-203]"}},
            {"op": "cable.connect", "a": "SW-2 99", "b": "Panel B 1"},
        ]))
        .await;
    assert_eq!(problems(&wrong, 0)[0].1, "counts_differ");
    assert_eq!(
        problems(&wrong, 0)[0].2,
        "12 ports on one side and 24 on the other."
    );
    assert_eq!(problems(&wrong, 1)[0].1, "counts_differ");
    assert_eq!(problems(&wrong, 2)[0].1, "no_such_port");
}

/// A list somebody made without looking at the ports, pasted after the one in
/// which they stand, says nothing new; one with the ports says more of it.
#[tokio::test]
async fn a_list_that_knows_less_makes_no_second_cable() {
    let world = World::new();
    closet(&world).await;
    let less = json!([{"op": "cable.connect", "a": "Panel A", "b": "SW-1"}]);
    world.write(less.clone()).await;
    let more = json!([{"op": "cable.connect", "a": "SW-1 7", "b": "Panel A 7"}]);
    let said = world.write(more).await;
    assert_eq!(said["counts"]["changed"], 1, "the same one: {said}");
    let again = world.write(less).await;
    assert_eq!(again["counts"]["same"], 1, "{again}");
    assert_eq!(count(&world, "cable").await, 1);
    let cable = world.get(&text(&said["ops"][0]["ref"])).await;
    let line = &cable["record"]["lines"][0];
    assert!(text(&line["a"]["port"]).ends_with("|f|7"), "{cable}");
    assert!(text(&line["b"]["port"]).ends_with("|f|7"), "{cable}");
}

#[tokio::test]
async fn a_cord_that_was_plugged_in_elsewhere_stays_that_cord() {
    let world = World::new();
    closet(&world).await;
    world
        .write(json!([
            {"op": "cable.connect", "a": "SW-1 1", "b": "Panel A 1", "cable": {"number": "101"}},
            {"op": "cable.connect", "a": "SW-1 2", "b": "Panel A 2", "cable": {"number": "102"}},
        ]))
        .await;
    let op = |on_taken: &str| json!([{"op": "cable.connect", "a": "SW-1 1", "b": "Panel A 9", "on_taken": on_taken}]);
    let asked = world.preview(op("refuse")).await;
    let problem = &asked["ops"][0]["problems"][0];
    assert_eq!(problem["code"], "socket_taken");
    assert_eq!(problem["text"], "SW-1 1 has cable 101 already.");

    // Every way out that is offered works as it stands.
    for offer in problem["offers"].as_array().unwrap() {
        let tried = world.preview(json!([offer["op"], op("refuse")[0]])).await;
        assert_eq!(tried["counts"]["stopped"], 0, "{offer}: {tried}");
    }

    world.write(op("move")).await;
    let cord = world.get("101").await;
    assert!(text(&cord["record"]["lines"][0]["b"]["port"]).ends_with("|f|9"));
    assert_eq!(count(&world, "cable").await, 2);

    // And two that were exchanged are still two.
    world
        .write(
            json!([{"op": "cable.connect", "a": "SW-1 1", "b": "Panel A 2", "on_taken": "swap"}]),
        )
        .await;
    let far =
        async |number: &str| text(&world.get(number).await["record"]["lines"][0]["b"]["port"]);
    assert!(far("101").await.ends_with("|f|2"));
    assert!(far("102").await.ends_with("|f|9"));
}

#[tokio::test]
async fn a_whole_way_is_taken_out_and_the_wall_keeps_its_cable() {
    let world = World::new();
    closet(&world).await;
    world
        .write(json!([
            {"op": "cable.connect", "a": "SW-1 1", "b": "Panel A 1"},
            {"op": "cable.connect", "a": "Panel A 1 rear", "b": "Panel B 1 rear", "cable": {"number": "W1"}},
            {"op": "cable.connect", "a": "Panel B 1", "b": "SW-2 1"},
        ]))
        .await;
    assert_eq!(world.get("W1").await["record"]["kind"], "fixed");
    let gone = world
        .write(json!([{"op": "cable.remove", "ref": "SW-1 1", "whole_run": true}]))
        .await;
    assert_eq!(problems(&gone, 0)[0].2, "1 cable in the wall stays.");
    assert_eq!(count(&world, "cable").await, 1);
    world.get("W1").await;
}

#[tokio::test]
async fn a_trunk_is_one_cable_with_many_lines() {
    let world = World::new();
    closet(&world).await;
    world
        .write(
            json!([{"op": "cable.connect", "a": "Panel A 1-12 rear", "b": "Panel B 1-12 rear",
            "cable": {"kind": "trunk", "number": "T1"}}]),
        )
        .await;
    assert_eq!(count(&world, "cable").await, 1);
    let trunk = world.get("T1").await;
    assert_eq!(trunk["record"]["lines"].as_array().unwrap().len(), 12);
    let asked = world
        .preview(json!([
            {"op": "cable.move_end", "ref": "T1", "end": "b", "to": "Panel B 13 rear"},
            {"op": "cable.move_end", "ref": "T1", "line": 40, "end": "b", "to": "Panel B 13 rear"},
            {"op": "cable.move_end", "ref": "T1", "line": 12, "end": "b", "to": "Panel B 13 rear"},
        ]))
        .await;
    assert_eq!(problems(&asked, 0)[0].2, "It has 12 lines: say which.");
    assert_eq!(problems(&asked, 1)[0].2, "It has no line 40, but 12 lines.");
    assert_eq!(asked["ops"][2]["status"], "changed");
}

#[tokio::test]
async fn a_cable_whose_ports_nobody_knows_learns_them_later() {
    let world = World::new();
    closet(&world).await;
    world
        .write(json!([{"op": "cable.connect", "a": "SW-1", "b": "SW-2"}]))
        .await;
    world
        .write(json!([{"op": "cable.connect", "a": "SW-1 5", "b": "SW-2 6", "cable": {"number": "55"}}]))
        .await;
    assert_eq!(count(&world, "cable").await, 1, "it is the same one");
    let line = world.get("55").await["record"]["lines"][0].clone();
    assert!(
        line.to_string().contains("|f|5") && line.to_string().contains("|f|6"),
        "{line}"
    );
    // An end that goes out of sight says so in words.
    world
        .write(json!([{"op": "cable.connect", "a": "SW-1 8",
            "b": {"place": "Building C", "text": "through the ceiling"}}]))
        .await;
    let page = world.get("SW-1 8").await;
    assert_eq!(page["name"], "SW-1 8");
}

#[tokio::test]
async fn words_on_a_range_of_ports_and_none_on_an_empty_one() {
    let world = World::new();
    closet(&world).await;
    world
        .write(json!([{"op": "port.write", "ports": "SW-1 1-4", "set": {"use": "Camera", "vlan": 20}}]))
        .await;
    assert_eq!(count(&world, "port").await, 4);
    let one = world.get("sw1 3").await;
    assert_eq!(one["record"]["vlan"], 20);
    assert_eq!(
        one["record"]["use"], "camera",
        "kept as the settings have it"
    );
    // Emptied, the row is gone: a port of which nothing is written is none.
    world
        .write(
            json!([{"op": "port.write", "ports": "SW-1 1-4", "set": {"use": null, "vlan": null}}]),
        )
        .await;
    assert_eq!(count(&world, "port").await, 0);
    let wrong = world
        .preview(json!([
            {"op": "port.write", "ports": "SW-1", "set": {"vlan": 20}},
            {"op": "port.write", "ports": "SW-1 1", "set": {"vlan": 5000}},
            {"op": "port.write", "ports": "SW-1 1", "set": {"use": "no such use"}},
        ]))
        .await;
    for i in 0..3 {
        assert_eq!(wrong["ops"][i]["status"], Value::from("stopped"), "{i}");
    }
}

#[tokio::test]
async fn a_number_on_a_sticker_is_never_given_twice() {
    let world = World::new();
    closet(&world).await;
    world
        .write(json!([{"op": "cable.connect", "a": "SW-1 1", "b": "Panel A 1", "cable": {"number": "101"}}]))
        .await;
    let second = json!([{"op": "cable.connect", "a": "SW-1 2", "b": "Panel A 2", "cable": {"number": "101"}}]);
    let asked = world.preview(second.clone()).await;
    assert_eq!(problems(&asked, 0)[0].1, "number_taken");
    let gone = world
        .write(json!([{"op": "cable.remove", "ref": "101"}]))
        .await;
    let asked = world.preview(second.clone()).await;
    assert_eq!(
        problems(&asked, 0)[0].1,
        "number_retired",
        "the sticker may still be on it: {asked}"
    );
    // The one it belongs to gets it back.
    world
        .ask("places.undo", json!({"step": gone["step"]}))
        .await;
    world.get("101").await;
}

/// A measurement carries the name of whoever wrote it down, and a list cannot
/// say that it was somebody else.
#[tokio::test]
async fn nobody_can_sign_a_measurement_for_somebody_else() {
    let world = World::new();
    closet(&world).await;
    let somebody = json!({"kind": "person", "id": "p-7", "name": "Ann Miller"});
    world
        .write(json!([{"op": "cable.connect", "a": "SW-1 1", "b": "Panel A 1", "cable": {"number": "101"}}]))
        .await;
    world
        .write(json!([{"op": "cable.save", "ref": "101",
            "tests": [{"at": 1_700_000_000_000_i64, "by": somebody, "pass": true}]}]))
        .await;
    let first = world.get("101").await["record"]["tests"][0].clone();
    assert_eq!(first["by"]["kind"], "here", "{first}");
    assert_eq!(first["at"], 1_700_000_000_000_i64);
    // What stands there already is sent back with the next one.
    world
        .write(json!([{"op": "cable.save", "ref": "101",
            "tests": [first, {"at": 1_710_000_000_000_i64, "by": somebody, "pass": false}]}]))
        .await;
    let tests = world.get("101").await["record"]["tests"].clone();
    assert_eq!(tests[0], first);
    assert_eq!(tests[1]["by"]["kind"], "here", "{tests}");
    assert_eq!(tests[1]["pass"], false);
}

/// Nobody knows which ports it has, so a name is taken as it is typed; but
/// the same one typed twice is one socket, whoever holds the shift key.
#[tokio::test]
async fn a_port_nobody_read_is_one_socket_however_it_is_spelled() {
    let world = World::new();
    closet(&world).await;
    world
        .write(json!([
            {"op": "gear.save", "name": "RTR-1", "kind": "router", "place": "Closet 2A"},
            {"op": "cable.connect", "a": "RTR-1 ether7", "b": "SW-1 1"},
        ]))
        .await;
    let second = json!([{"op": "cable.connect", "a": "RTR-1 Ether7", "b": "SW-1 2"}]);
    let shown = world.preview(second).await;
    let (_, code, said) = problems(&shown, 0)
        .into_iter()
        .find(|(level, _, _)| level == "stop")
        .expect("there is a cable in it");
    assert_eq!(code, "socket_taken", "{said}");
    // In one list as in two, and for what is written on it.
    world
        .write(json!([
            {"op": "port.write", "ports": "RTR-1 ETHER8", "set": {"label": "Lift"}},
            {"op": "port.write", "ports": "RTR-1 ether8", "set": {"notes": "ask Bob"}},
        ]))
        .await;
    let port = world.get("RTR-1 Ether8").await;
    assert_eq!(port["record"]["label"], "Lift", "{port}");
    assert_eq!(port["record"]["notes"], "ask Bob", "{port}");
}
