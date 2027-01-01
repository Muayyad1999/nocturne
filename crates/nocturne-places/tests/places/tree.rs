//! The tree, one place, what is in it, and where something is.

use std::time::Duration;

use nocturne_app::inventory;
use nocturne_app::util::now_ms;
use nocturne_cabling::escape::HOSTILE;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, names, rows, text, until};

/// As the monitor does when a round is over.
fn heard(world: &World, id: &str, answers: bool, at: i64) {
    inventory::update_state(&world.app, id, |state| {
        state.reachable = Some(answers);
        state.last_checked = Some(at);
        if answers {
            state.last_seen = Some(at);
        }
    })
    .unwrap();
}

async fn watched(world: &World, name: &str) -> String {
    world
        .device_with(json!({"name": name, "monitor": {"enabled": true, "icmp": true}}))
        .await
}

#[tokio::test]
async fn a_building_says_how_everything_in_it_is_and_what_is_not_known() {
    let world = World::new();
    world.campus().await;
    let now = now_ms();
    let (up, down, old, never) = (
        watched(&world, "SW-UP").await,
        watched(&world, "SW-DOWN").await,
        watched(&world, "SW-OLD").await,
        watched(&world, "SW-NEVER").await,
    );
    heard(&world, &up, true, now);
    heard(&world, &down, false, now);
    heard(&world, &old, true, now - 3 * 3_600_000);
    let _ = never;
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-UP", "place": "Closet 2A"},
            {"op": "gear.put", "ref": "SW-DOWN", "place": "Closet 2A"},
            {"op": "gear.put", "ref": "SW-OLD", "place": "Building B"},
            {"op": "gear.put", "ref": "SW-NEVER", "place": "Rack 1"},
            // Nobody can ask these two, and the blank counts for nothing.
            {"op": "gear.save", "name": "ATTIC-B", "kind": "switch", "ports": "8", "place": "Building C"},
            {"op": "gear.save", "name": "Blank 1", "kind": "blank", "place": "Rack 1"},
        ]))
        .await;
    until("what the monitor said has arrived", async || {
        world.get("SW-DOWN").await["state"]["word"] == "silent"
            && world.get("SW-UP").await["state"]["word"] == "answers"
            && world.get("SW-OLD").await["state"]["since"].is_i64()
    })
    .await;
    let b = world.get("Building B").await;
    assert_eq!(
        b["coverage"],
        json!({"devices": 4, "asked": 2,
            "states": {"answers": 1, "silent": 1, "not_asked": 0, "unknown": 2}})
    );
    assert_eq!(
        world.get("SW-NEVER").await["state"],
        json!({"word": "unknown", "why": "it has not been asked yet"})
    );

    let tiles = world
        .ask("places.summary", json!({"level": "building"}))
        .await;
    assert_eq!(names(&tiles["rows"]), ["Building B", "Building C"]);
    let lines: Vec<String> = tiles["rows"][0]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| text(&line["text"]))
        .collect();
    assert_eq!(
        lines,
        [
            "SW-DOWN does not answer",
            "Of 2 devices it is not known how they are"
        ]
    );
    assert_eq!(tiles["rows"][0]["worst"], "bad");
    assert_eq!(
        tiles["rows"][1]["worst"], "quiet",
        "nobody asks there, which is neither good nor bad"
    );
    let closets = world
        .ask(
            "places.summary",
            json!({"level": "closet", "in": "Building B"}),
        )
        .await;
    assert_eq!(names(&closets["rows"]), ["Closet 2A"]);

    let list = world.ask("places.list", json!({})).await;
    let row = |name: &str| {
        list["places"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(row("Building B")["devices"], 4);
    assert_eq!(row("Building C")["devices"], 1);
    assert_eq!(row("Building C").get("worst"), None);
    assert_eq!(list["without_place"], 0);
}

#[tokio::test]
async fn what_stands_in_a_closed_building_is_in_no_sum_of_the_campus() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "tmp": "s", "name": "Campus", "kind": "site"},
            {"op": "place.move", "ref": "Building B", "to": "tmp:s"},
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "place": "Closet 2A"},
            {"op": "place.save", "ref": "Building B", "closed": true},
        ]))
        .await;
    assert_eq!(world.get("Campus").await["coverage"]["devices"], 0);
    assert_eq!(world.get("Building B").await["coverage"]["devices"], 1);
    assert!(world.get("Building B").await["record"]["closed"].is_i64());
    let tiles = world
        .ask("places.summary", json!({"level": "building"}))
        .await;
    assert_eq!(names(&tiles["rows"]), ["Building C"]);
    world
        .write(json!([{"op": "place.save", "ref": "Building B", "closed": false}]))
        .await;
    assert_eq!(world.get("Campus").await["coverage"]["devices"], 1);
}

#[tokio::test]
async fn what_is_in_a_place_is_found_by_a_part_of_any_of_its_names() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "ref": "Rack 1", "frame": {"form": "cabinet", "units": 42}},
            {"op": "gear.save", "name": "SW-10", "kind": "switch", "model": "C2960X", "place": "Rack 1", "at": {"u": 22, "h": 2}},
            {"op": "gear.save", "name": "SW-9", "kind": "switch", "place": "Closet 2A", "at": {"spot": "above the door"}},
            {"op": "gear.save", "name": "CAM-1", "kind": "camera", "place": "Closet 2A", "macs": ["00:1a:2b:3c:4d:5e"],
                "keep_off": {"why": "The police look through it", "whose": "Security"}},
            {"op": "gear.save", "name": "VM-1", "kind": "virtual_machine", "nowhere": "virtual"},
            {"op": "gear.save", "name": "Lost", "kind": "switch"},
        ]))
        .await;
    let contents = async |params: Value| world.ask("places.contents", params).await;
    let own = contents(json!({"ref": "Closet 2A"})).await;
    assert_eq!(names(&own["rows"]), ["CAM-1", "SW-9"]);
    let deep = contents(json!({"ref": "Building B", "deep": true})).await;
    assert_eq!(
        names(&deep["rows"]),
        ["CAM-1", "SW-9", "SW-10"],
        "by the tree, and then as people sort"
    );
    // Whether it may be touched; why is on its own page.
    let marked: Vec<&Value> = (0..3).map(|n| &deep["rows"][n]["keep_off"]).collect();
    assert_eq!(marked, [true, false, false]);
    assert!(!deep.to_string().contains("police"), "{deep}");
    assert_eq!(deep["rows"][1]["at"], "above the door");
    assert_eq!(deep["rows"][2]["at"], "unit 12");
    assert_eq!(deep["rows"][2]["model"], "C2960X");
    for (q, found) in [
        ("sw1", "SW-10"),
        ("2960", "SW-10"),
        ("3c4d", "CAM-1"),
        ("001a.2b3c.4d5e", "CAM-1"),
    ] {
        let all = contents(json!({"q": q})).await;
        assert_eq!(names(&all["rows"]), [found], "{q}");
    }
    let cameras = contents(json!({"kinds": ["camera"], "deep": true, "ref": "Building B"})).await;
    assert_eq!(names(&cameras["rows"]), ["CAM-1"]);
    // Said to have no place is not the same as nobody having said anything.
    let lost = contents(json!({"tray": "without_place"})).await;
    assert_eq!(names(&lost["rows"]), ["Lost"]);
    let nowhere = contents(json!({"tray": "nowhere"})).await;
    assert_eq!(names(&nowhere["rows"]), ["VM-1"]);
    // A page at a time, and every one of them once.
    let first = contents(json!({"limit": 3})).await;
    let rest = contents(json!({"limit": 3, "cursor": first["next"]})).await;
    assert_eq!((first["total"].clone(), rest.get("next")), (json!(5), None));
    let mut all = names(&first["rows"]);
    all.extend(names(&rest["rows"]));
    assert_eq!(all, ["CAM-1", "SW-9", "SW-10", "Lost", "VM-1"]);
    let err = world
        .refused(
            "places.contents",
            json!({"ref": "Building B", "tray": "nowhere"}),
        )
        .await;
    assert_eq!(err.code, "invalid");
}

#[tokio::test]
async fn a_column_of_another_list_asks_where_all_of_them_are() {
    let world = World::new();
    world.campus().await;
    let one = world.device("SW-1").await;
    let two = world.device("SW-2").await;
    // Two times that differ: the rack is older than the switch in it.
    tokio::time::sleep(Duration::from_millis(5)).await;
    world
        .write(json!([
            {"op": "gear.put", "ref": "SW-1", "place": "Rack 1"},
            {"op": "gear.put", "ref": "SW-2", "nowhere": "cloud"},
            {"op": "gear.save", "name": "CAM-1", "kind": "camera", "place": "Building C", "macs": ["00:1a:2b:3c:4d:5e"]},
        ]))
        .await;
    let all = world
        .ask("places.of", json!({"device_ids": [two, "nobody", one]}))
        .await;
    let all = rows(&all);
    assert_eq!(all[0]["nowhere"], "cloud");
    assert_eq!(all[0].get("place"), None);
    assert_eq!(
        all[1],
        json!({"device_id": "nobody"}),
        "not known, and said"
    );
    let place = &all[2]["place"];
    assert_eq!(names(&place["path"]), ["Building B", "Closet 2A", "Rack 1"]);
    assert_eq!(
        (&place["from"], &place["basis"]["mark"], &place["sure"]),
        (&json!("written"), &json!("written"), &json!(true))
    );
    // Who put the switch there says so, and not who made the rack before.
    assert_eq!(place["basis"], world.get("SW-1").await["basis"]);
    assert_ne!(place["basis"], world.get("Rack 1").await["basis"]);
    let port = format!("port:dev:{one}|f|7");
    let all = world
        .ask(
            "places.of",
            json!({"refs": [format!("gear:dev:{one}"), port]}),
        )
        .await;
    assert_eq!(all["rows"][0]["place"]["id"], place["id"]);
    assert_eq!(
        all["rows"][1]["place"]["id"], place["id"],
        "a port is there, too"
    );
    let all = world
        .ask("places.of", json!({"macs": ["001A.2B3C.4D5E", "nonsense"]}))
        .await;
    assert_eq!(names(&all["rows"][0]["place"]["path"]), ["Building C"]);
    assert_eq!(
        all["rows"][0]["ref"],
        world.get("CAM-1").await["ref"],
        "and whose it is"
    );
    assert_eq!(all["rows"][1], json!({"mac": "nonsense"}));
    for params in [json!({}), json!({"refs": [], "macs": []})] {
        let err = world.refused("places.of", params).await;
        assert_eq!(err.code, "invalid");
    }
    let many: Vec<String> = (0..2_001).map(|n| n.to_string()).collect();
    let err = world.refused("places.of", json!({"macs": many})).await;
    assert!(err.message.contains("2000"), "{err}");
}

/// What each of them hangs on, as a list beside it would say it.
async fn on(world: &World, names: &[&str]) -> Vec<String> {
    let mut refs = Vec::new();
    for name in names {
        refs.push(text(&world.get(name).await["ref"]));
    }
    let all = world.ask("places.of", json!({ "refs": refs })).await;
    rows(&all)
        .iter()
        .map(|row| match &row["on"] {
            Value::Null => "-".to_owned(),
            on => {
                let sign = if on["way"] == "up" { "" } else { "? " };
                let port = on["port"].as_str().map(|port| format!(" {port}"));
                let more = on["more"].as_u64().map(|more| format!(" +{more}"));
                format!(
                    "{sign}{}{}{}",
                    text(&on["name"]),
                    port.unwrap_or_default(),
                    more.unwrap_or_default()
                )
            }
        })
        .collect()
}

/// A cable has two ends and no arrow. Which of the two hangs on the other is
/// said where it follows, through panels too, and left open where it does not.
#[tokio::test]
async fn what_a_thing_hangs_on_is_told_from_what_does_not_say_which_is_above() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "CORE", "kind": "switch", "ports": "24", "place": "Building B"},
            {"op": "gear.save", "name": "ACCESS", "kind": "switch", "ports": "24", "place": "Building C"},
            {"op": "gear.save", "name": "Panel A", "kind": "panel", "ports": "24", "place": "Building B"},
            {"op": "gear.save", "name": "Panel C", "kind": "panel", "ports": "24", "place": "Building C"},
            {"op": "gear.save", "name": "ATTIC", "kind": "unmanaged_switch", "ports": "8"},
            {"op": "gear.save", "name": "LOBBY", "kind": "unmanaged_switch", "ports": "8"},
            {"op": "gear.save", "name": "CAM-1", "kind": "camera", "place": "Building C", "at": {"spot": "above the door"}},
            {"op": "gear.save", "name": "CAM-2", "kind": "camera"},
            {"op": "gear.save", "name": "CAM-3", "kind": "camera"},
            {"op": "gear.save", "name": "LONELY", "kind": "camera"},
            {"op": "gear.save", "name": "PDU", "kind": "switch", "ports": "8"},
            {"op": "gear.save", "name": "CONSOLES", "kind": "switch", "ports": "8"},
        ]))
        .await;
    world
        .write(json!([
            // Both ports are known, and nothing says which one is above.
            {"op": "cable.connect", "a": "CORE 1", "b": "ACCESS 24"},
            // Written down with the port of the other one only.
            {"op": "cable.connect", "a": "ATTIC", "b": "ACCESS 5"},
            {"op": "cable.connect", "a": "LOBBY", "b": "ATTIC 8"},
            {"op": "cable.connect", "a": "CAM-1", "b": "ATTIC 2"},
            {"op": "cable.connect", "a": "CAM-2", "b": "ATTIC"},
            // Through two panels, as it is in the wall.
            {"op": "cable.connect", "a": "CAM-3", "b": "Panel C 7"},
            {"op": "cable.connect", "a": "Panel C 7 rear", "b": "Panel A 7 rear"},
            {"op": "cable.connect", "a": "Panel A 7", "b": "CORE 7"},
            // It is plugged into a socket, and nobody knows what is behind.
            {"op": "cable.connect", "a": "LONELY", "b": "Panel C 9"},
            {"op": "cable.connect", "a": "PDU 1", "b": "CORE 9", "cable": {"kind": "power"}},
            {"op": "cable.connect", "a": "CONSOLES 1", "b": "CORE 10", "cable": {"kind": "console"}},
        ]))
        .await;
    let all = [
        "CORE", "ACCESS", "ATTIC", "LOBBY", "CAM-1", "CAM-2", "CAM-3", "LONELY", "PDU", "CONSOLES",
    ];
    assert_eq!(
        on(&world, &all).await,
        [
            "? ACCESS 24",
            "? CORE 1",
            "ACCESS 5",
            "ATTIC 8",
            "ATTIC 2",
            "ATTIC",
            "CORE 7",
            "-",
            "-",
            "-",
        ]
    );
    // On two switches: the first by name, and that there is one more. A
    // second cord to the same one is no second switch.
    world
        .write(json!([
            {"op": "cable.connect", "a": "ATTIC", "b": "CORE 11"},
            {"op": "cable.connect", "a": "ATTIC", "b": "CORE 12"},
        ]))
        .await;
    assert_eq!(on(&world, &["ATTIC"]).await, ["ACCESS 5 +1"]);
    let of = text(&world.get("CAM-1").await["ref"]);
    let row = &rows(&world.ask("places.of", json!({"refs": [of]})).await)[0];
    assert_eq!(row["on"]["basis"]["mark"], "written", "{row}");
    assert_eq!(row["at"], "above the door", "{row}");
}

#[tokio::test]
async fn one_unreadable_row_does_not_empty_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    world
        .one(json!({"op": "gear.save", "name": "SW-1", "kind": "switch", "place": "Closet 2A"}))
        .await;
    let closet = text(&world.get("Closet 2A").await["ref"]);
    let id = closet.trim_start_matches("place:").to_owned();
    world
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE places_record SET body = '{\"kind\": 7}' WHERE id = ?1",
                [&id],
            )
        })
        .unwrap();
    let world = world.restarted(dir.path()).await;
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(names(&list["places"]).len(), 3, "the other three: {list}");
    assert_eq!(list["unreadable"][0]["ref"], json!(format!("place:{id}")));
    // Its rack stands at the top and not nowhere, and the switch in it is
    // found.
    assert!(names(&list["places"]).contains(&"Rack 1".to_owned()));
    world.get("SW-1").await;
    // Nothing writes over what nobody could read.
    world
        .write(json!([{"op": "place.save", "ref": "Building C", "number": "9"}]))
        .await;
    let body: String = world
        .app
        .store()
        .with(|conn| {
            conn.query_row(
                "SELECT body FROM places_record WHERE id = ?1",
                [&id],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(body, "{\"kind\": 7}");
    world.app.shutdown();
}

/// Names somebody could bring the application down with, or have a browser
/// run. They are text: refused in words where they are no name, and kept
/// letter by letter where they are one.
#[tokio::test]
async fn a_hostile_name_is_plain_text_everywhere() {
    let world = World::new();
    world.campus().await;
    let mut kept = 0;
    for (n, hostile) in HOSTILE.iter().enumerate() {
        let name = format!("{hostile}{n}");
        let op = json!([{"op": "gear.save", "name": name, "kind": "camera", "place": "Closet 2A"}]);
        let shown = world.preview(op.clone()).await;
        if shown["counts"]["stopped"] == 1 {
            let said = text(&shown["ops"][0]["problems"][0]["text"]);
            assert!(!said.is_empty());
            continue;
        }
        kept += 1;
        let of = world.one(op[0].clone()).await;
        let page = world.get(&of).await;
        let written = text(&page["name"]);
        assert!(
            !written.chars().any(char::is_control),
            "{written:?} has characters nobody sees"
        );
        // By exactly that name it is found again, and so is it in a list and
        // in the history.
        let found = world
            .ask("places.contents", json!({"ref": "Closet 2A"}))
            .await;
        assert!(names(&found["rows"]).contains(&written), "{written:?}");
        let title = &world.titles(json!({"limit": 1})).await[0];
        assert!(title.contains(&written) || title.contains('…'), "{title:?}");
    }
    assert!(kept > 5, "most of them are names, if strange ones: {kept}");
    // The tables are all there.
    assert_eq!(
        world.ask("places.list", json!({})).await["places"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

/// A row that a newer version wrote is no row here, and still has its name
/// and its socket: in the tables nobody else gets them.
#[tokio::test]
async fn what_an_unreadable_row_has_is_taken_and_said_so() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "8p", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-2", "kind": "switch", "ports": "8p", "place": "Closet 2A"},
            {"op": "cable.connect", "a": "SW-1 1", "b": "SW-2 1"},
        ]))
        .await;
    world
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE places_record SET body = '{\"kind\": 7}'
                 WHERE kind = 'cable' OR slot LIKE 'name:%closet%'",
                [],
            )
        })
        .unwrap();
    let world = world.restarted(dir.path()).await;
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(list["unreadable"].as_array().unwrap().len(), 2, "{list}");

    for op in [
        json!({"op": "place.save", "name": "Closet 2A", "kind": "closet", "parent": "Building B"}),
        json!({"op": "cable.connect", "a": "SW-1 1", "b": "SW-2 2"}),
    ] {
        let shown = world.preview(json!([op])).await;
        let problem = &shown["ops"][0]["problems"][0];
        assert_eq!(problem["code"], "unreadable", "{shown}");
        let err = world.refused("places.apply", json!({"ops": [op]})).await;
        assert_eq!(err.message, text(&problem["text"]), "{err}");
        assert!(
            err.message.contains("already") && err.message.contains("cannot read"),
            "{err}"
        );
    }
    // What is in the place that cannot be read can still be written about.
    world
        .write(json!([{"op": "gear.save", "ref": "SW-1", "notes": "the left one"}]))
        .await;
    world.app.shutdown();
}

/// Nothing written and nothing readable are two answers.
#[tokio::test]
async fn records_that_could_not_be_read_at_the_start_are_not_called_none() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    let rev = |rev: &str| format!("UPDATE places_record SET rev = {rev}");
    let store = world.app.store();
    store
        .with(|conn| conn.execute(&rev("'x' || rev"), []))
        .unwrap();

    let world = world.restarted(dir.path()).await;
    for (method, params) in [
        ("places.list", json!({})),
        ("places.get", json!({"ref": "Closet 2A"})),
        (
            "places.apply",
            json!({"ops": [{"op": "place.save", "name": "Closet 2A", "kind": "closet"}]}),
        ),
    ] {
        let err = world.refused(method, params).await;
        assert!(err.message.contains("cannot be read"), "{method}: {err}");
    }
    // And the next question finds them, without another start.
    let store = world.app.store();
    store
        .with(|conn| conn.execute(&rev("CAST(substr(rev, 2) AS INTEGER)"), []))
        .unwrap();
    assert_eq!(world.path("Rack 1").await, "Building B / Closet 2A");
    world.app.shutdown();
}

/// And neither is an inventory that could not be read one without devices.
#[tokio::test]
async fn an_inventory_that_could_not_be_read_at_the_start_is_not_called_empty() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    let id = world.device("SW-1").await;
    let write = |world: &World, body: &str| {
        let store = world.app.store();
        store
            .with(|conn| conn.execute("UPDATE docs SET body = ?2 WHERE id = ?1", [&id, body]))
            .unwrap()
    };
    let body: String = world
        .app
        .store()
        .with(|conn| {
            conn.query_row("SELECT body FROM docs WHERE id = ?1", [&id], |row| {
                row.get(0)
            })
        })
        .unwrap();
    assert_eq!(write(&world, "{\"id\": 7}"), 1);

    let world = world.restarted(dir.path()).await;
    for method in ["places.list", "places.of"] {
        let params = match method {
            "places.of" => json!({"device_ids": [id]}),
            _ => json!({}),
        };
        world.refused(method, params).await;
    }
    write(&world, &body);
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(list["without_place"], 1, "{list}");
    world.app.shutdown();
}
