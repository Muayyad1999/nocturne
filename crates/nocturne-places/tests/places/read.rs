//! `places.read`: a pasted list becomes rows with their questions and then one
//! step. What a list means is tested in `nocturne-cabling` (`read/lists.rs`);
//! here it is what happens to it in the application.

use std::path::Path;

use nocturne_app::inventory;
use nocturne_drivers::model::Facts;
use nocturne_places::door::Door;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, names, next, rows, text, until};
use super::labs::{lab_and_campus, with_a_lab};

impl World {
    /// Read a text, with what is said about it.
    async fn read(&self, list: &str, mut said: Value) -> Value {
        said["text"] = json!(list);
        self.ask("places.read", said).await
    }

    /// Write what was read, as it is shown.
    async fn write_reading(&self, reading: &Value) -> Value {
        self.ask(
            "places.apply",
            json!({"reading": {"id": reading["id"]}, "hash": reading["hash"]}),
        )
        .await
    }

    async fn write_list(&self, list: &str) -> Value {
        let reading = self.read(list, json!({})).await;
        self.write_reading(&reading).await
    }
}

fn row(reading: &Value, n: u32) -> Value {
    rows(reading)
        .into_iter()
        .find(|row| row["n"] == n)
        .unwrap_or_else(|| panic!("no row {n}: {reading}"))
}

/// The cell of a row that stands in a column. Empty cells are left out.
fn cell(row: &Value, column: u32) -> Value {
    let cells = row["cells"].as_array().unwrap();
    let cell = cells.iter().find(|cell| cell["column"] == column);
    cell.unwrap_or_else(|| panic!("nothing in column {column}: {row}"))
        .clone()
}

/// How many rows became what, without those that are none.
fn counts(reading: &Value) -> Vec<(String, u64)> {
    let counts = reading["counts"].as_object().unwrap();
    let mut counts: Vec<(String, u64)> = counts
        .iter()
        .map(|(status, count)| (status.clone(), count.as_u64().unwrap()))
        .filter(|(status, count)| *count > 0 && status != "skipped")
        .collect();
    counts.sort();
    counts
}

fn is(all: &[(&str, u64)]) -> Vec<(String, u64)> {
    all.iter()
        .map(|(status, count)| ((*status).to_owned(), *count))
        .collect()
}

#[tokio::test]
async fn forty_rows_without_a_header_are_one_step() {
    let world = World::new();
    world.campus().await;
    let mut ids = Vec::new();
    for n in 1..=40 {
        ids.push(world.device(&format!("SW-{n:02}")).await);
    }
    let list: String = (1..=40)
        .map(|n| {
            let building = ["Building B", "building c ", "Building D"][n % 3];
            format!("SW-{n:02}\t{building}\r\n")
        })
        .collect();
    let steps = world.history(json!({})).await.len();
    let mut events = world.app.subscribe();

    let reading = world.read(&list, json!({})).await;
    assert_eq!(reading["as"], "things");
    assert_eq!(reading["header"], Value::Null);
    assert_eq!(counts(&reading), is(&[("changed", 40)]), "{reading}");
    assert_eq!(names(&reading["will_make"]["places"]), ["Building D"]);
    assert_eq!(
        world.history(json!({})).await.len(),
        steps,
        "reading writes nothing"
    );

    let done = world.write_reading(&reading).await;
    assert!(done["step"].is_number(), "{done}");
    assert_eq!(
        world.history(json!({})).await.len(),
        steps + 1,
        "forty rows and a new building are one step"
    );
    let changed = next(&mut events, "places.changed").await;
    assert_eq!(changed["step"], done["step"]);
    for (n, id) in (1..=40).zip(&ids) {
        let building = ["Building B", "Building C", "Building D"][n % 3];
        assert_eq!(world.path(&format!("gear:dev:{id}")).await, building);
        assert_eq!(world.site(id).await, building, "its empty Site is filled");
    }

    // And back with one Undo, the new building too.
    world
        .ask("places.undo", json!({"step": done["step"]}))
        .await;
    world
        .refused("places.get", json!({"ref": "Building D"}))
        .await;
    assert_eq!(world.site(&ids[0]).await, "");
}

#[tokio::test]
async fn a_second_import_fills_what_was_empty_and_nothing_else() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    let first = "Name;Building;Ports;Remarks\n\
                 SW-1;Building B;;behind the door\n\
                 UM-2;Building B;8;\n\
                 UM-3;Building C;16;\n";
    let reading = world.read(first, json!({})).await;
    assert_eq!(counts(&reading), is(&[("changed", 1), ("new", 2)]));
    world.write_reading(&reading).await;

    // The same sheet next week.
    let again = world.read(first, json!({})).await;
    assert_eq!(counts(&again), is(&[("same", 3)]));
    assert!(again.get("hash").is_none(), "there is nothing to write");
    let err = world
        .refused("places.apply", json!({"reading": {"id": again["id"]}}))
        .await;
    assert!(err.message.contains("Nothing of this list"), "{err}");

    // And the week after, with something more in it, and something else.
    let later = "Name;Building;Ports;Remarks\n\
                 SW-1;Building C;;on the roof\n\
                 UM-2;Building B;8;loud\n\
                 UM-3;Building C;16;\n";
    let reading = world.read(later, json!({})).await;
    assert_eq!(
        counts(&reading),
        is(&[("changed", 1), ("differs", 1), ("same", 1)])
    );
    assert_eq!(cell(&row(&reading, 2), 1)["there"], "Building B");
    assert_eq!(cell(&row(&reading, 2), 3)["there"], "behind the door");
    world.write_reading(&reading).await;
    assert_eq!(world.get("UM-2").await["record"]["notes"], "loud");
    let there = world.get("SW-1").await;
    assert_eq!(names(&there["path"]), ["Building B"]);
    assert_eq!(there["record"]["notes"], "behind the door");

    // Unless somebody takes theirs, for one column.
    let taken = world
        .ask(
            "places.read",
            json!({"id": reading["id"], "take": {"columns": [1]}}),
        )
        .await;
    world.write_reading(&taken).await;
    let there = world.get("SW-1").await;
    assert_eq!(names(&there["path"]), ["Building C"]);
    assert_eq!(there["record"]["notes"], "behind the door");
    let all = world.ask("places.contents", json!({})).await;
    assert_eq!(all["total"], 3, "nothing is there twice");
}

/// Every file below a directory that has the word in it.
fn files_with(dir: &Path, word: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_with(&path, word));
        } else if let Ok(bytes) = std::fs::read(&path)
            && bytes
                .windows(word.len())
                .any(|window| window == word.as_bytes())
        {
            found.push(path.display().to_string());
        }
    }
    found
}

#[tokio::test]
async fn a_password_column_is_never_stored_as_text() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    let mut events = world.app.subscribe();
    let list = "Camera;Building;User;Password;Remarks\n\
                CAM-1;Building B;admin;hunter2;dusty\n\
                CAM-2;Building B;admin;hunter2;PIN: 471147\n\
                CAM-3;Building C;admin;other-hunter2;loud\n";
    let mut answers = Vec::new();

    // Nobody says anything: it is left out.
    let reading = world.read(list, json!({})).await;
    answers.push(reading.clone());
    assert_eq!(reading["columns"][3]["as"], "leave");
    assert_eq!(reading["columns"][3]["secret"], "a password");
    assert_eq!(
        reading["columns"][3]["offers"],
        json!(["leave", "vault:Password", "credentials"])
    );
    // Nor can it be made a note.
    let as_notes = world
        .ask(
            "places.read",
            json!({"id": reading["id"], "columns": {"3": "notes"}}),
        )
        .await;
    assert_eq!(as_notes["columns"][3]["as"], "leave");
    answers.push(as_notes);

    // The remark with a PIN in it to the vault, the logins to Credentials.
    let reading = world
        .ask(
            "places.read",
            json!({"id": reading["id"], "columns": {"3": "credentials"},
                "answers": {"held:4": "vault"},
                "cells": [{"n": 4, "column": 3, "text": "typed-hunter2"}]}),
        )
        .await;
    answers.push(reading.clone());
    assert_eq!(
        reading["will_make"]["secrets"],
        json!([{"as": "credentials", "count": 3}, {"as": "vault:Remarks", "count": 1}])
    );
    let said = text(&reading["touches"][0]);
    assert!(said.starts_with("2 logins go to Credentials"), "{said}");
    let done = world.write_reading(&reading).await;
    answers.push(done.clone());

    // Two cameras with one password are one login.
    let credentials = world.ask("credentials.list", json!({})).await;
    answers.push(credentials.clone());
    let mut made = names(&credentials);
    made.sort();
    assert_eq!(made, ["CAM-1 and 1 more", "CAM-3"]);
    let shown = world
        .ask(
            "places.secret.show",
            json!({"ref": "CAM-2", "name": "Remarks"}),
        )
        .await;
    assert_eq!(shown["text"], "PIN: 471147");

    // Nothing that was answered, told, written down or kept has it.
    for method in ["places.history", "audit.list", "places.contents"] {
        answers.push(world.ask(method, json!({})).await);
    }
    for of in ["CAM-1", "CAM-2", "CAM-3"] {
        answers.push(world.get(of).await);
    }
    answers.push(world.ask("places.readings", json!({})).await);
    let rest = json!({"id": reading["id"], "leave": [2, 3, 4]});
    answers.push(world.ask("places.read.rest", rest).await);
    while let Ok(event) = events.try_recv() {
        answers.push(json!({"topic": event.topic, "payload": event.payload}));
    }
    for answer in &answers {
        let answer = answer.to_string();
        assert!(!answer.contains("hunter2"), "{answer}");
        assert!(!answer.contains("471147"), "{answer}");
    }

    // The same list again brings neither a login nor a code twice.
    let again = world
        .read(
            &list.replace("other-hunter2", "typed-hunter2"),
            json!({"columns": {"3": "credentials"}, "answers": {"held:4": "vault"}}),
        )
        .await;
    assert_eq!(counts(&again), is(&[("same", 3)]), "{again}");
    // Nor does one more camera with the login the others have.
    let more = world
        .read(
            "Camera;Building;User;Password\nCAM-4;Building C;admin;hunter2\n",
            json!({"columns": {"3": "credentials"}}),
        )
        .await;
    world.write_reading(&more).await;
    let logins = world.ask("credentials.list", json!({})).await;
    assert_eq!(names(&logins).len(), 2, "{logins}");

    world.app.shutdown();
    drop(world);
    for word in ["hunter2", "471147"] {
        assert_eq!(files_with(dir.path(), word), [""; 0], "{word}");
    }
}

#[tokio::test]
async fn a_locked_vault_is_said_before_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    world
        .ask("vault.set_password", json!({"new": "a long one"}))
        .await;
    world.app.vault().lock();
    let list = "Camera;Building;Password\nCAM-1;Building B;hunter2\n";
    let reading = world
        .read(list, json!({"columns": {"2": "vault:Web page"}}))
        .await;
    assert_eq!(reading["vault_locked"], true, "{reading}");
    let err = world
        .refused(
            "places.apply",
            json!({"reading": {"id": reading["id"]}, "hash": reading["hash"]}),
        )
        .await;
    assert!(!err.message.contains("hunter2"), "{err}");
    world.refused("places.get", json!({"ref": "CAM-1"})).await;
    world
        .ask("vault.unlock", json!({"password": "a long one"}))
        .await;
    world.write_reading(&reading).await;
    let shown = world
        .ask(
            "places.secret.show",
            json!({"ref": "CAM-1", "name": "Web page"}),
        )
        .await;
    assert_eq!(shown["text"], "hunter2");
}

#[tokio::test]
async fn a_pin_above_the_rows_reaches_no_document_and_no_disk() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    let list = "Name;Ports\nBuilding B PIN 471147;\nUM-1;8\nBuilding C;\nUM-2;8\n";
    let reading = world.read(list, json!({})).await;
    assert_eq!(counts(&reading), is(&[("new", 1), ("stopped", 1)]));
    let done = world.write_reading(&reading).await;
    let rest = world
        .ask("places.read.rest", json!({"id": reading["id"]}))
        .await;
    assert!(text(&rest["csv"]).contains("UM-1"), "{rest}");
    for answer in [reading, done, rest] {
        assert!(!answer.to_string().contains("471147"), "{answer}");
    }
    assert_eq!(world.path("UM-2").await, "Building C");
    world.app.shutdown();
    drop(world);
    assert_eq!(files_with(dir.path(), "471147"), [""; 0]);
}

#[tokio::test]
async fn a_code_that_is_there_stays_unless_the_list_is_taken() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building B", "name": "Door code", "text": "1111"}),
        )
        .await;
    let list = "Building;Door code\nBuilding B;2222\nBuilding C;3333\n";
    let said = json!({"as": "places", "columns": {"1": "vault:Door code"}});
    let reading = world.read(list, said).await;
    assert_eq!(
        counts(&reading),
        is(&[("changed", 1), ("differs", 1)]),
        "{reading}"
    );
    world.write_reading(&reading).await;
    let code =
        async |of: &str| text(&world.ask("places.secret.show", json!({"ref": of})).await["text"]);
    assert_eq!(code("Building B").await, "1111");
    assert_eq!(code("Building C").await, "3333");
    let taken = world
        .ask(
            "places.read",
            json!({"id": reading["id"], "take": {"rows": [2]}}),
        )
        .await;
    assert_eq!(counts(&taken), is(&[("changed", 1), ("same", 1)]));
    world.write_reading(&taken).await;
    assert_eq!(code("Building B").await, "2222");
}

#[tokio::test]
async fn undoing_a_pasted_list_leaves_no_device_and_no_site_behind() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-1").await;
    let devices = world.ask("devices.list", json!({})).await;
    let list = "Switch;Building;Hangs on;Port;Door code\n\
                SW-1;Annex;;;\n\
                UM-1;Annex;;;4711\n\
                UM-2;Annex;UM-1;;\n";
    let reading = world
        .read(list, json!({"columns": {"4": "vault:Cabinet"}}))
        .await;
    let done = world.write_reading(&reading).await;
    assert_eq!(world.site(&id).await, "Annex");
    world
        .ask("places.undo", json!({"step": done["step"]}))
        .await;
    assert_eq!(world.site(&id).await, "");
    for of in ["Annex", "UM-1", "UM-2"] {
        world.refused("places.get", json!({"ref": of})).await;
    }
    assert_eq!(
        names(&world.ask("devices.list", json!({})).await),
        names(&devices)
    );
    let left = world.ask("places.contents", json!({})).await;
    assert_eq!(left["total"], 1, "only the switch of the inventory: {left}");
}

#[tokio::test]
async fn what_the_door_stops_is_said_and_the_rest_is_written_without_it() {
    let world = World::new();
    world.campus().await;
    world
        .write_list("PP-1;Building B;24 ports\nPP-2;Building B;24 ports\n")
        .await;
    // Two cords in one socket: nothing in the text says that it is wrong.
    let list = "From;Port;To;Port\n\
                PP-1;1;PP-2;1\n\
                PP-1;2;PP-2;1\n\
                PP-1;3;PP-2;99\n\
                PP-1;4;PP-2;4\n";
    let reading = world.read(list, json!({})).await;
    assert_eq!(
        counts(&reading),
        is(&[("ask", 1), ("new", 2), ("stopped", 1)]),
        "{reading}"
    );
    let stopped = row(&reading, 3);
    assert_eq!(stopped["say"], stopped["problems"][0]["text"]);
    let done = world.write_reading(&reading).await;
    assert_eq!(done["counts"]["new"], 2, "{done}");

    let rest = world
        .ask("places.read.rest", json!({"id": reading["id"]}))
        .await;
    assert_eq!(rest["name"], "List - still open.csv");
    let csv = text(&rest["csv"]);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "From,Port,To,Port,What is open");
    assert!(lines[1].starts_with("PP-1,2,PP-2,1,"), "{csv}");
    assert!(lines[2].starts_with("PP-1,3,PP-2,99,"), "{csv}");
    assert_eq!((lines.len(), &rest["rows"]), (3, &json!(2)));

    // It still waits, because something of it is open.
    let waiting = rows(&world.ask("places.readings", json!({})).await);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["step"], done["step"]);
    assert_eq!(waiting[0]["undone_by"], Value::Null);

    // Taken back, and whoever still has the list open hears that from it.
    let back = world
        .ask("places.undo", json!({"step": done["step"]}))
        .await;
    let waiting = rows(&world.ask("places.readings", json!({})).await);
    let again = world.ask("places.read", json!({"id": reading["id"]})).await;
    for said in [&waiting[0], &again] {
        assert_eq!(said["step"], done["step"]);
        assert_eq!(said["undone_by"], back["step"], "{said}");
    }
}

#[tokio::test]
async fn a_list_waits_an_hour_and_is_gone_on_with() {
    let world = World::new();
    world.campus().await;
    let one = world.read("UM-1;Building B;loud\n", json!({})).await;
    let other = world.read("UM-2 in Building C\n", json!({})).await;
    let waiting = world.ask("places.readings", json!({})).await;
    let ids: Vec<&Value> = waiting["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["id"])
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&&one["id"]) && ids.contains(&&other["id"]));
    let first = rows(&waiting)
        .into_iter()
        .find(|row| row["id"] == one["id"])
        .unwrap();
    assert_eq!(first["begins"], "UM-1 · Building B · loud");

    // Go on with the first, in another window.
    let again = world.ask("places.read", json!({"id": one["id"]})).await;
    assert_eq!(again["rows"], one["rows"]);
    assert_eq!(again["hash"], one["hash"]);
    world.write_reading(&again).await;
    let waiting = rows(&world.ask("places.readings", json!({})).await);
    assert_eq!(waiting.len(), 1, "what is written waits no longer");

    let dropped = world
        .ask("places.readings", json!({"drop": other["id"]}))
        .await;
    assert_eq!(rows(&dropped).len(), 0);

    let late = world.read("UM-3;Building B\n", json!({})).await;
    world.app.state::<Door>().shelf.age(3_600_000);
    for (method, params) in [
        ("places.read", json!({"id": late["id"]})),
        ("places.read.rest", json!({"id": late["id"]})),
        ("places.apply", json!({"reading": {"id": late["id"]}})),
    ] {
        let err = world.refused(method, params).await;
        assert_eq!(err.code, "not_found", "{method}");
        assert!(err.message.contains("an hour"), "{err}");
    }
}

#[tokio::test]
async fn the_same_list_in_two_windows_is_written_once() {
    let world = World::new();
    world.campus().await;
    let list = "UM-1;Building B\nUM-2;Annex\n";
    let here = world.read(list, json!({})).await;
    let there = world.read(list, json!({})).await;
    world.write_reading(&here).await;
    // With its hash and without: it would write everything twice.
    for hash in [there["hash"].clone(), Value::Null] {
        let err = world
            .refused(
                "places.apply",
                json!({"reading": {"id": there["id"]}, "hash": hash}),
            )
            .await;
        assert_eq!(err.code, "conflict", "{err}");
    }
    let again = world.ask("places.read", json!({"id": there["id"]})).await;
    assert_eq!(counts(&again), is(&[("same", 2)]));

    // What others write meanwhile about something else is in nobody's way.
    let list = world.read("UM-3;Building C\n", json!({})).await;
    world
        .write(json!([{"op": "place.save", "name": "Gate", "kind": "building"}]))
        .await;
    world.write_reading(&list).await;
    world.get("UM-3").await;
}

#[tokio::test]
async fn a_switch_that_is_found_while_its_list_waits_is_not_made_a_second_time() {
    let world = World::new();
    world.campus().await;
    let reading = world.read("SW-77;Building B\n", json!({})).await;
    assert_eq!(counts(&reading), is(&[("new", 1)]));
    // The search of the network finds it, and no step of Places is written.
    let id = world.device("SW-77").await;
    let err = world
        .refused(
            "places.apply",
            json!({"reading": {"id": reading["id"]}, "hash": reading["hash"]}),
        )
        .await;
    assert_eq!(err.code, "conflict", "{err}");
    let again = world.ask("places.read", json!({"id": reading["id"]})).await;
    assert_eq!(counts(&again), is(&[("changed", 1)]));
    world.write_reading(&again).await;
    assert_eq!(world.path(&format!("gear:dev:{id}")).await, "Building B");
    let all = world.ask("places.contents", json!({})).await;
    assert_eq!(all["total"], 1, "{all}");
}

#[tokio::test]
async fn what_was_said_of_the_blank_holds_for_the_next_list_from_the_phone() {
    let world = World::new();
    world.campus().await;
    let blank = |reading: &Value| {
        let all = reading["questions"].as_array().unwrap();
        let of = |one: &&Value| one["ask"] == "behind the blank";
        all.iter().find(of).cloned().unwrap_or_default()
    };
    let reading = world.read("UM-1 B\nUM-2 B\nUM-3 C\n", json!({})).await;
    assert_eq!(counts(&reading), is(&[("ask", 3)]));
    assert!(reading.get("hash").is_none(), "{reading}");
    assert_eq!(blank(&reading)["count"], 3);
    let said = json!({
        "id": reading["id"],
        "answers": {"behind the blank": "building"},
    });
    let answered = world.ask("places.read", said).await;
    assert_eq!(counts(&answered), is(&[("new", 3)]));
    world.write_reading(&answered).await;
    assert_eq!(world.path("UM-3").await, "Building C");

    let next = world.read("UM-4 C\nUM-5 C\n", json!({})).await;
    assert_eq!(blank(&next)["taken"], "building");
    assert_eq!(counts(&next), is(&[("new", 2)]));
}

#[tokio::test]
async fn a_building_its_floor_and_its_closet_come_with_the_switch_in_them() {
    let world = World::new();
    world.campus().await;
    world
        .write_list("UM-1;Building D / Floor 2 / Closet 2B\nUM-2;Building D / Floor 2\n")
        .await;
    let path = world.path("UM-1").await;
    assert_eq!(path, "Building D / Floor 2 / Closet 2B");
    assert_eq!(world.path("UM-2").await, "Building D / Floor 2");
}

#[tokio::test]
async fn a_serial_number_that_the_device_said_itself_is_not_written_over() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-1").await;
    inventory::update_state(&world.app, &id, |state| {
        state.facts = Some(Facts {
            serial: "FCW2140L0GH".into(),
            ..Facts::default()
        });
    })
    .unwrap();
    until("the serial number is known", async || {
        let found = world.rpc("places.get", json!({"ref": "FCW2140L0GH"})).await;
        found.is_ok()
    })
    .await;
    let list = "Name;Building;Serial\nSW-1;Building B;FOC9999ZZZZ\n";
    let reading = world.read(list, json!({})).await;
    let said = cell(&row(&reading, 2), 2);
    assert_eq!(said["there"], "FCW2140L0GH", "{said}");
    world.write_reading(&reading).await;
    let page = world.get("SW-1").await;
    // What the row said stays beside it as its source, and nowhere else.
    assert_eq!(page["record"]["serial"], Value::Null, "{page}");
}

#[tokio::test]
async fn a_login_somebody_made_while_the_list_waited_is_not_made_again() {
    let world = World::new();
    world.campus().await;
    let list = "Camera;Building;User;Password\nCAM-1;Building B;admin;hunter2\n";
    let reading = world
        .read(list, json!({"columns": {"3": "credentials"}}))
        .await;
    world
        .ask(
            "credentials.create",
            json!({"name": "All cameras", "username": "admin", "password": "hunter2"}),
        )
        .await;
    world.write_reading(&reading).await;
    let logins = world.ask("credentials.list", json!({})).await;
    assert_eq!(names(&logins), ["All cameras"]);
    assert_eq!(world.path("CAM-1").await, "Building B");
}

#[tokio::test]
async fn a_cable_from_a_socket_into_itself_is_stopped_in_its_row() {
    let world = World::new();
    world.campus().await;
    world.device("SW-1").await;
    let list = "From;Port;To;Port\nSW-1;5;SW-1;5\nSW-1;6;SW-1;7\n";
    let reading = world.read(list, json!({"as": "cables"})).await;
    assert_eq!(counts(&reading), is(&[("new", 1), ("stopped", 1)]));
    let row = row(&reading, 2);
    assert!(text(&row["say"]).contains("Both ends"), "{row}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_list_written_at_the_same_moment_is_written_once() {
    let world = World::new();
    world.campus().await;
    let list = "UM-1;Building B\nUM-2;Annex\n";
    let mut readings = Vec::new();
    for _ in 0..6 {
        readings.push(world.read(list, json!({})).await);
    }
    let mut sent = Vec::new();
    for reading in readings {
        let app = world.app.clone();
        let write = json!({"reading": {"id": reading["id"]}, "hash": reading["hash"]});
        sent.push(tokio::spawn(
            async move { app.rpc("places.apply", write).await },
        ));
    }
    let mut written = 0;
    for one in sent {
        match one.await.unwrap() {
            Ok(_) => written += 1,
            Err(err) => assert_eq!(err.code, "conflict", "{err}"),
        }
    }
    assert_eq!(written, 1);
    let all = world.ask("places.contents", json!({})).await;
    assert_eq!(all["total"], 2);
}

#[tokio::test]
async fn what_was_said_of_a_column_holds_for_the_next_list_with_that_heading() {
    let world = World::new();
    world.campus().await;
    let list = |n: u32| format!("Name;Wing;Zettel\nUM-{n};Building B;dusty\n");
    let reading = world.read(&list(1), json!({})).await;
    let guessed = reading["columns"][2]["as"].clone();
    assert_eq!(guessed, "leave", "nobody can know: {reading}");
    let said = json!({"id": reading["id"], "columns": {"1": "building", "2": "notes"}});
    world.ask("places.read", said.clone()).await;
    // Only what was written counts as said.
    let next = world.read(&list(2), json!({})).await;
    assert_eq!(next["columns"][2]["as"], guessed);

    let reading = world.ask("places.read", said).await;
    world.write_reading(&reading).await;
    let next = world.read(&list(2), json!({})).await;
    assert_eq!(next["columns"][2]["as"], "notes");
    assert_eq!(next["columns"][2]["because"], "remembered");
    world.write_reading(&next).await;
    assert_eq!(world.get("UM-2").await["record"]["notes"], "dusty");
}

#[tokio::test]
async fn what_another_version_remembered_stops_no_list() {
    let world = World::new();
    world.campus().await;
    let list = "Name;Box\nUM-1;Building B\n";
    let said = json!({"columns": {"1": "place"}});
    let reading = world.read(list, said).await;
    world.write_reading(&reading).await;
    let store = world.app.store();
    let mut kept: Value = store.kv_get("places.columns").unwrap().unwrap();
    for tables in kept.as_object_mut().unwrap().values_mut() {
        tables.as_array_mut().unwrap().push(json!({
            "headings": "name|shelf",
            "at": 9_999_999_999_999_i64,
            "columns": {"shelf": {"a word": "of next year"}},
        }));
    }
    store.kv_set("places.columns", &kept).unwrap();
    let next = world.read("Name;Box\nUM-2;Building C\n", json!({})).await;
    assert_eq!(next["columns"][1]["as"], "place");
    assert_eq!(next["columns"][1]["because"], "remembered");
}

/// Somebody can choose the wrong row for the headings. What is remembered of
/// them is written down in clear.
#[tokio::test]
async fn a_password_in_the_row_of_the_headings_is_not_remembered() {
    let world = World::new();
    world.campus().await;
    let list = "UM-1;Hunter2!x;Building B\nUM-2;Other3!y;Building B\n";
    let said = json!({"header": 1, "columns": {"0": "name", "2": "building", "1": "leave"}});
    let reading = world.read(list, said).await;
    world.write_reading(&reading).await;
    let kept: Option<Value> = world.app.store().kv_get("places.columns").unwrap();
    let kept = kept.expect("the other columns are remembered").to_string();
    assert!(kept.contains("building"), "{kept}");
    assert!(!kept.contains("hunter2"), "{kept}");
}

#[tokio::test]
async fn a_file_is_read_in_whatever_it_was_saved_in() {
    let world = World::new();
    world.campus().await;
    // As a spreadsheet saves "Unicode text": UTF-16 with a mark, and tabs.
    let list = "Gerät\tGebäude\r\nSW-Ä1\tBuilding B\r\n";
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(list.encode_utf16().flat_map(u16::to_le_bytes));
    let wide = world
        .ask(
            "places.read",
            json!({"file": {"name": "C:\\Lists\\switches.txt", "base64": base64_of(&bytes)}}),
        )
        .await;
    assert_eq!(wide["name"], "switches.txt");
    assert_eq!(wide["file"]["encoding"], "UTF-16LE");
    assert_eq!(wide["rows"][1]["cells"][0]["text"], "SW-Ä1");

    // One byte a letter, in Arabic; then somebody says it was something else.
    let arabic = [0xC7, 0xE1, 0xE3, 0xC8, 0xE4, 0xEC, b'\n'];
    let read = world
        .ask(
            "places.read",
            json!({"file": {"base64": base64_of(&arabic)}}),
        )
        .await;
    assert_eq!(read["file"]["doubtful"], true, "{read}");
    assert!(read["file"]["others"].as_array().unwrap().len() > 3);
    let other = world
        .ask(
            "places.read",
            json!({"id": read["id"], "encoding": "Windows-1251"}),
        )
        .await;
    assert_eq!(other["file"]["encoding"], "Windows-1251");
    assert_ne!(other["rows"][0]["cells"][0], read["rows"][0]["cells"][0]);

    let err = world
        .refused(
            "places.read",
            json!({"file": {"base64": base64_of(b"PK\x03\x04 a workbook")}}),
        )
        .await;
    assert!(err.message.contains("CSV"), "{err}");
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[tokio::test]
async fn a_tree_of_places_is_pasted_corrected_and_made() {
    let world = World::new();
    let mut list = String::from("Campus\n");
    for building in ["A", "B", "C", "D"] {
        list.push_str(&format!("  Building {building}\n"));
        for floor in 1..=3 {
            list.push_str(&format!("    Floor {floor}\n"));
            for closet in 1..=2 {
                list.push_str(&format!("      Closet {building}{floor}{closet}\n"));
            }
        }
    }
    let lines = list.lines().count() as u64;
    let reading = world.read(&list, json!({})).await;
    assert_eq!(reading["as"], "places");
    assert_eq!(counts(&reading), is(&[("new", lines)]), "{reading}");
    assert_eq!(
        reading["will_make"]["places"].as_array().unwrap().len() as u64,
        lines
    );
    let corrected = world
        .ask(
            "places.read",
            json!({"id": reading["id"], "cells": [{"n": 1, "column": 0, "text": "Head office"}]}),
        )
        .await;
    assert_eq!(counts(&corrected), is(&[("new", lines)]), "{corrected}");
    world.write_reading(&corrected).await;
    assert_eq!(
        world.path("Closet B32").await,
        "Head office / Building B / Floor 3"
    );
    assert_eq!(world.history(json!({})).await.len(), 1);
}

#[tokio::test]
async fn only_the_rows_that_are_asked_for_come() {
    let world = World::new();
    world.campus().await;
    let mut list = String::from("Name;Building\n");
    for n in 1..=20 {
        list.push_str(&format!(
            "UM-{n};{}\n",
            if n % 10 == 0 {
                "Bilding B"
            } else {
                "Building B"
            }
        ));
    }
    let open = world.read(&list, json!({"show": ["ask"]})).await;
    assert_eq!(open["total"], 2);
    assert_eq!(open["counts"]["new"], 18, "the counts are of all of them");
    let page = world
        .ask(
            "places.read",
            json!({"id": open["id"], "show": ["new"], "offset": 15, "limit": 2}),
        )
        .await;
    assert_eq!(page["total"], 18);
    assert_eq!(rows(&page).len(), 2);
    assert_eq!(page["hash"], open["hash"]);
}

#[tokio::test]
async fn a_row_that_hangs_on_one_left_out_is_named() {
    let world = World::new();
    world.campus().await;
    let list = "Name;Building;Hangs on\nUM-1;Building B;\nCAM-1;Building B;UM-1\n";
    let reading = world.read(list, json!({})).await;
    let err = world
        .refused(
            "places.apply",
            json!({"reading": {"id": reading["id"], "leave": [2]}}),
        )
        .await;
    assert!(
        err.message.contains("Row 3") && err.message.contains("row 2"),
        "{err}"
    );
    world
        .ask(
            "places.apply",
            json!({"reading": {"id": reading["id"], "leave": [3]}}),
        )
        .await;
    world.get("UM-1").await;
    world.refused("places.get", json!({"ref": "CAM-1"})).await;
}

#[tokio::test]
async fn a_hostile_list_is_plain_text_to_its_end() {
    let world = World::new();
    world.campus().await;
    let hostile = [
        "<script>alert(1)</script>",
        "=HYPERLINK(\"http://example.org\")",
        "'; DROP TABLE places_record; --",
        "{{7*7}}",
    ];
    let list: String = hostile
        .iter()
        .map(|name| format!("{name}\tBuilding B\n"))
        .collect();
    let reading = world.read(&list, json!({"columns": {"0": "name"}})).await;
    world.write_reading(&reading).await;
    let there = world
        .ask("places.contents", json!({"ref": "Building B"}))
        .await;
    let mut there = names(&there["rows"]);
    there.sort();
    let mut hostile = hostile.map(str::to_owned).to_vec();
    hostile.sort();
    assert_eq!(there, hostile);
    let rest = world
        .ask(
            "places.read.rest",
            json!({"id": reading["id"], "leave": [2]}),
        )
        .await;
    assert!(text(&rest["csv"]).contains("'=HYPERLINK"), "{rest}");
}

#[tokio::test]
async fn what_cannot_be_read_is_refused_in_words_and_without_the_list() {
    let world = World::new();
    world.campus().await;
    for (params, why) in [
        (json!({}), "send a `text`"),
        (json!({"text": ""}), "nothing in this text"),
        (json!({"text": "a", "file": {"base64": ""}}), "either"),
        (json!({"text": ["hunter2"]}), "`text`"),
        (json!({"file": {"base64": "hunter2!"}}), "base64"),
        (
            json!({"text": "a", "columns": {"0": "hunter2"}}),
            "a column",
        ),
        (json!({"text": "a", "cells": "hunter2"}), "`cells`"),
        (
            json!({"text": "a", "answers": {"held:1": ["hunter2"]}}),
            "`answers`",
        ),
        (json!({"text": "a", "in": "Nowhere"}), "Nowhere"),
        (json!({"text": "a", "encoding": "UTF-8"}), "for a file"),
        (json!({"text": "a", "colour": 1}), "colour"),
        (json!({"id": "gone"}), "an hour"),
    ] {
        let err = world.refused("places.read", params.clone()).await;
        assert!(err.message.contains(why), "{params}: {err}");
        assert!(!err.message.contains("hunter2"), "{err}");
    }
}

#[tokio::test]
async fn a_step_that_cannot_be_written_leaves_no_login_and_no_code_behind() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-1").await;
    let list = "Name;Building;User;Password;Remarks\n\
                SW-1;Building B;admin;hunter2;PIN: 4711\n";
    let reading = world
        .read(
            list,
            json!({"columns": {"3": "credentials", "4": "vault:Remarks"}}),
        )
        .await;
    let sql = |sql: &'static str| {
        world
            .app
            .store()
            .with(|conn| conn.execute_batch(sql))
            .unwrap();
    };
    // The disk is full at the last moment.
    sql("CREATE TRIGGER full BEFORE INSERT ON places_step
         BEGIN SELECT RAISE(ABORT, 'the disk is full'); END");
    let write = json!({"reading": {"id": reading["id"]}, "hash": reading["hash"]});
    let err = world.refused("places.apply", write.clone()).await;
    assert!(!err.message.contains("hunter2"), "{err}");
    let logins = async || names(&world.ask("credentials.list", json!({})).await);
    assert_eq!(logins().await, [""; 0]);
    assert_eq!(world.site(&id).await, "");
    world
        .refused(
            "places.secret.show",
            json!({"ref": "SW-1", "name": "Remarks"}),
        )
        .await;

    // And there is room again: the list still waits, and is written whole.
    sql("DROP TRIGGER full");
    world.ask("places.apply", write).await;
    assert_eq!(logins().await, ["SW-1"]);
    assert_eq!(world.site(&id).await, "Building B");
    let shown = world
        .ask(
            "places.secret.show",
            json!({"ref": "SW-1", "name": "Remarks"}),
        )
        .await;
    assert_eq!(shown["text"], "PIN: 4711");
}

#[tokio::test]
async fn a_list_sent_twice_is_answered_twice_and_written_once() {
    let world = World::new();
    world.campus().await;
    let reading = world.read("UM-1;Building B\nUM-2;Annex\n", json!({})).await;
    let write = json!({"reading": {"id": reading["id"]}, "hash": reading["hash"], "once": "a tap"});
    let done = world.ask("places.apply", write.clone()).await;
    let steps = world.history(json!({})).await.len();
    // The answer got lost on its way, and the page sends it again.
    let again = world.ask("places.apply", write).await;
    assert_eq!(again["step"], done["step"]);
    assert_eq!(world.history(json!({})).await.len(), steps);
}

#[tokio::test]
async fn a_list_for_a_lab_stays_in_it() {
    let (world, ..) = with_a_lab();
    lab_and_campus(&world).await;
    // `Closet 2A` of the campus is no place for a rack of the lab.
    let list = "Name;Closet\nUM-L1;Closet 2A\n";
    let reading = world.read(list, json!({"in": "Demo lab"})).await;
    assert_eq!(names(&reading["will_make"]["places"]), ["Closet 2A"]);
    world.write_reading(&reading).await;
    assert_eq!(world.path("UM-L1").await, "Demo lab / Closet 2A");
    // And without it, the list is about the campus.
    let reading = world.read("UM-C1;Closet 2A\n", json!({})).await;
    assert!(
        names(&reading["will_make"]["places"]).is_empty(),
        "{reading}"
    );
    world.write_reading(&reading).await;
    assert_eq!(world.path("UM-C1").await, "Building B / Closet 2A");
}

#[tokio::test]
async fn a_site_somebody_wrote_stays_and_is_said() {
    let world = World::new();
    world.campus().await;
    let own = world
        .device_with(json!({"name": "SW-1", "site": "Old campus"}))
        .await;
    let empty = world.device("SW-2").await;
    let list = "SW-1;Building B\nSW-2;Building B\n";
    let reading = world.read(list, json!({})).await;
    assert_eq!(
        reading["sites"].as_array().unwrap().len(),
        1,
        "what would be filled in the inventory is shown before: {reading}"
    );
    world.write_reading(&reading).await;
    assert_eq!(world.site(&own).await, "Old campus");
    assert_eq!(world.site(&empty).await, "Building B");
}

#[tokio::test]
async fn a_forgotten_name_is_in_no_list_that_waits_either() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "PC Ann Miller", "kind": "computer", "place": "Closet 2A"},
        ]))
        .await;
    let other = world
        .read("SW-1;Building B\nAnnex-2;Building B\n", json!({}))
        .await;
    let list = "SW-7;Building B\npc ann miller;Building B\n";
    let with = world.read(list, json!({})).await;
    let corrected = world
        .read(
            "SW-8;Building B\nSW-9;Building B\n",
            json!({"cells": [{"n": 2, "column": 0, "text": "PC Ann Miller"}]}),
        )
        .await;

    let forgotten = world
        .ask(
            "places.forget",
            json!({"ref": "PC Ann Miller", "what": "name"}),
        )
        .await;
    assert_eq!(forgotten["lists"], 2, "{forgotten}");
    let waiting = rows(&world.ask("places.readings", json!({})).await);
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert_eq!(waiting[0]["id"], other["id"]);
    for (method, params) in [
        ("places.read", json!({"id": with["id"]})),
        ("places.read.rest", json!({"id": corrected["id"]})),
        (
            "places.apply",
            json!({"reading": {"id": with["id"]}, "hash": with["hash"]}),
        ),
    ] {
        let err = world.refused(method, params).await;
        assert!(err.message.contains("Paste it again"), "{method}: {err}");
        assert!(!err.message.contains("Miller"), "{err}");
    }
}
