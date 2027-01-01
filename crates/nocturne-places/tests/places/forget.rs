//! `places.forget`: a text that is gone from the record and from the history.

use std::io::Read;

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

/// The name of a building stands in the Site of what is in it, and the
/// history keeps which Site was written when.
#[tokio::test]
async fn a_forgotten_name_is_not_left_in_the_sites_that_were_written() {
    let world = World::new();
    world
        .write(json!([
            {"op": "place.save", "tmp": "b", "name": "Stone House", "kind": "building"},
            {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "tmp:b"},
        ]))
        .await;
    let id = world.device("SW-1").await;
    world
        .ask(
            "places.set",
            json!({"things": ["SW-1"], "to": "Closet 1", "fill_site": true}),
        )
        .await;
    assert_eq!(world.site(&id).await, "Stone House");
    world
        .write(json!([{"op": "gear.save", "ref": "SW-1", "notes": "the left one"}]))
        .await;

    world
        .ask(
            "places.forget",
            json!({"ref": "Stone House", "what": "name"}),
        )
        .await;
    let history = whole_history(&world).await;
    assert!(!history.contains("Stone House"), "{history}");
    // Neither is it in what no method answers with: the rows as they are kept
    // to be taken back.
    let steps = world.history(json!({})).await;
    for step in steps {
        let packed: Vec<u8> = world
            .app
            .store()
            .with(|conn| {
                conn.query_row(
                    "SELECT body FROM places_step WHERE id = ?1",
                    [step["step"].as_i64()],
                    |row| row.get(0),
                )
            })
            .unwrap();
        let mut kept = String::new();
        flate2::read::ZlibDecoder::new(packed.as_slice())
            .read_to_string(&mut kept)
            .unwrap();
        assert!(!kept.contains("Stone House"), "{}: {kept}", step["title"]);
    }
    assert!(world.site(&id).await.starts_with("removed on "));
}

/// Every row of the history as it is kept, and every record: what no method
/// answers with, and a program could read all the same.
fn kept_on_disk(world: &World) -> String {
    let (steps, records): (Vec<Vec<u8>>, Vec<String>) = world
        .app
        .store()
        .with(|conn| {
            let steps = conn
                .prepare("SELECT body FROM places_step WHERE body IS NOT NULL")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            let records = conn
                .prepare("SELECT body FROM places_record")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            Ok((steps, records))
        })
        .unwrap();
    let mut all = records.join("\n");
    for packed in steps {
        flate2::read::ZlibDecoder::new(packed.as_slice())
            .read_to_string(&mut all)
            .unwrap();
    }
    all
}

/// "PC" became "PC Ann Miller". Taken out in the wrong order, the first name
/// goes out of the whole one and leaves the rest of it standing.
#[tokio::test]
async fn of_a_name_that_was_made_longer_no_half_is_left() {
    let world = World::new();
    world.campus().await;
    let pc = world
        .one(json!({"op": "gear.save", "name": "PC", "kind": "server", "place": "Closet 2A"}))
        .await;
    for name in ["PC Ann Miller", "PC"] {
        world
            .write(json!([{"op": "gear.save", "ref": pc, "name": name}]))
            .await;
    }
    world
        .write(json!([{"op": "gear.save", "ref": pc, "name": "PC Ann Miller", "notes": "old"}]))
        .await;
    world
        .ask("places.forget", json!({"ref": pc, "what": "name"}))
        .await;
    let all = whole_history(&world).await + &kept_on_disk(&world);
    assert!(!all.contains("Miller"), "{all}");
}

/// A cable that hung on a thing says where it was, by the name the thing had.
#[tokio::test]
async fn a_forgotten_name_is_not_left_at_the_loose_end_of_a_cable() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Ann Miller's PC", "ports": "1", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "8", "place": "Closet 2A"},
            {"op": "cable.connect", "a": "SW-1 7", "b": "Ann Miller's PC 1"},
        ]))
        .await;
    world
        .write(json!([{"op": "gear.retire", "ref": "Ann Miller's PC", "cables": "leave"}]))
        .await;
    assert!(kept_on_disk(&world).contains("loose, was in Ann Miller's PC 1"));
    world
        .ask(
            "places.forget",
            json!({"ref": "Ann Miller's PC", "what": "name"}),
        )
        .await;
    let all = whole_history(&world).await + &kept_on_disk(&world);
    assert!(!all.contains("Ann Miller"), "{all}");
    assert!(all.contains("loose, was in removed on "), "{all}");
    let cable = world.get("SW-1 7").await;
    assert!(!cable.to_string().contains("Ann Miller"), "{cable}");
}

/// The names of a place that was put together with another one are names of
/// that one, and stand in the rows of the one that went as well.
#[tokio::test]
async fn a_name_that_came_with_a_merge_is_forgotten_with_its_record() {
    let world = World::new();
    world.campus().await;
    for (name, into) in [("Miller House", None), ("Block M", Some("Miller House"))] {
        world
            .write(json!([{"op": "place.save", "name": name, "kind": "building"}]))
            .await;
        if let Some(drop) = into {
            world
                .write(json!([{"op": "place.merge", "keep": name, "drop": drop}]))
                .await;
        }
    }
    world
        .write(json!([{"op": "place.merge", "keep": "Building B", "drop": "Block M"}]))
        .await;
    assert_eq!(world.get("Miller House").await["name"], "Building B");
    let (building, closet) = (world.get("Building B").await, world.get("Closet 2A").await);
    world
        .ask(
            "places.forget",
            json!({"ref": building["ref"], "what": "name"}),
        )
        .await;
    let all = whole_history(&world).await + &kept_on_disk(&world);
    for name in ["Miller House", "Block M", "Building B"] {
        assert!(!all.contains(name), "{name}: {all}");
    }
    assert!(all.contains("Closet 2A"), "nothing else went");
    assert_eq!(world.get("Closet 2A").await["ref"], closet["ref"]);
}

/// Taken apart again they are two places, and only one of them is forgotten.
#[tokio::test]
async fn a_merge_that_was_taken_back_gives_no_name_away() {
    let world = World::new();
    world.campus().await;
    let m = world
        .one(json!({"op": "place.save", "name": "Block M", "kind": "building"}))
        .await;
    let merged = world
        .write(json!([{"op": "place.merge", "keep": "Building B", "drop": "Block M"}]))
        .await;
    world
        .ask("places.undo", json!({"step": merged["step"]}))
        .await;
    world
        .ask(
            "places.forget",
            json!({"ref": "Building B", "what": "name"}),
        )
        .await;
    assert_eq!(world.get("Block M").await["ref"], json!(m));
    let of_m = world.titles(json!({"ref": m})).await;
    assert_eq!(of_m.last().unwrap(), "Added Block M", "{of_m:?}");
    let all = whole_history(&world).await + &kept_on_disk(&world);
    assert!(!all.contains("Building B"), "{all}");
}

/// The line of a step stays when what it changed is not kept any more, and
/// calls a cable without a number by what it connects.
#[tokio::test]
async fn a_name_goes_from_the_line_of_an_old_step_that_was_about_something_else() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Ann Miller's PC", "ports": "2", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "8", "place": "Closet 2A"},
        ]))
        .await;
    let tidied = world
        .ask(
            "places.apply",
            json!({"title": "Tidied up", "ops": [
                {"op": "cable.connect", "a": "SW-1 7", "b": "Ann Miller's PC 1"},
                {"op": "remark.add", "of": "Ann Miller's PC 2", "text": "Who uses this?"},
            ]}),
        )
        .await;
    let other = world
        .write(json!([{"op": "place.save", "ref": "Building C", "number": "3"}]))
        .await;
    let lines = || -> Vec<(i64, String, String)> {
        world
            .app
            .store()
            .with(|conn| {
                conn.execute("UPDATE places_step SET body = NULL", [])?;
                conn.prepare("SELECT id, title, head FROM places_step ORDER BY id")?
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect()
            })
            .unwrap()
    };
    let line = |lines: &[(i64, String, String)], step: &Value| {
        let found = lines.iter().find(|line| Some(line.0) == step.as_i64());
        found.expect("the line").clone()
    };
    let before = lines();
    let was = line(&before, &tidied["step"]);
    assert!(was.2.matches("Ann Miller's PC").count() >= 2, "{was:?}");

    world
        .ask(
            "places.forget",
            json!({"ref": "Ann Miller's PC", "what": "name"}),
        )
        .await;
    let after = lines();
    assert!(!format!("{after:?}").contains("Ann Miller"), "{after:?}");
    let is = line(&after, &tidied["step"]);
    assert!(is.2.contains("SW-1 7") && is.1 == "Tidied up", "{is:?}");
    assert_eq!(
        line(&after, &other["step"]),
        line(&before, &other["step"]),
        "what does not have it stays as it was"
    );
}

/// What was written over before is as gone as what stands there now.
#[tokio::test]
async fn a_forgotten_text_is_not_in_the_files_either() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    // One that fits beside others in a page, one that has pages of its own,
    // and one that stands there at the end.
    let long = "QUARTZ-LONG ".repeat(3_000);
    for notes in ["QUARTZ-FIRST", long.as_str(), "QUARTZ-LAST"] {
        world
            .write(json!([{"op": "place.save", "ref": "Closet 2A", "notes": notes}]))
            .await;
        for n in 0..40 {
            let name = format!("Room {} {n}", notes.len());
            world
                .write(json!([{"op": "place.save", "name": name, "parent": "Building C"}]))
                .await;
        }
    }
    let in_files = |text: &str| {
        ["nocturne.db", "nocturne.db-wal"].into_iter().any(|file| {
            let bytes = std::fs::read(dir.path().join(file)).unwrap_or_default();
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        })
    };
    assert!(in_files("QUARTZ-LAST"));
    world
        .ask(
            "places.forget",
            json!({"ref": "Closet 2A", "what": "notes"}),
        )
        .await;
    assert!(!in_files("QUARTZ"));
    assert!(in_files("Closet 2A"), "these are the files");
    world.app.shutdown();
}

/// "On" stands in "removed on 1 Jan 2027" as well.
#[tokio::test]
async fn a_short_name_is_not_looked_for_in_what_stands_there_instead() {
    let world = World::new();
    world.campus().await;
    let pc = world
        .one(json!({"op": "gear.save", "name": "PC of May", "place": "Closet 2A"}))
        .await;
    let other = world
        .one(json!({"op": "gear.save", "name": "Tom", "place": "Closet 2A"}))
        .await;
    world
        .write(json!([{"op": "gear.save", "ref": other, "name": "PC of May and Tom"}]))
        .await;
    for name in ["on", "PC on the shelf", "removed"] {
        world
            .write(json!([{"op": "gear.save", "ref": pc, "name": name}]))
            .await;
    }
    let forget = json!({"ref": other, "what": "name"});
    let instead = text(&world.ask("places.forget", forget).await["instead"]);
    let forget = json!({"ref": pc, "what": "name"});
    world.ask("places.forget", forget).await;
    let titles = world.titles(json!({})).await;
    for title in &titles {
        let rest = title.replace(&instead, "");
        assert!(
            !["removed", "on", "2027", "PC", "shelf"]
                .iter()
                .any(|word| rest.split_whitespace().any(|one| one == *word)),
            "{title}"
        );
    }
    assert!(
        titles.iter().any(|title| title.contains(&instead)),
        "{titles:?}"
    );
}

/// A place may be called by a word that an answer needs itself.
#[tokio::test]
async fn a_step_sent_twice_answers_the_same_when_a_name_in_it_was_forgotten() {
    let world = World::new();
    let sent = json!({"once": "one-1", "ops": [
        {"op": "place.save", "name": "new", "kind": "building"},
        {"op": "place.save", "name": "place", "kind": "building"},
    ]});
    let first = world.ask("places.apply", sent.clone()).await;
    for i in 0..2 {
        let of = &first["ops"][i]["ref"];
        world
            .ask("places.forget", json!({"ref": of, "what": "name"}))
            .await;
    }
    let again = world.ask("places.apply", sent).await;
    assert_eq!(again["again"], true);
    assert_eq!(again["step"], first["step"]);
    assert_eq!(again["ops"], first["ops"]);
    assert_eq!(again["counts"], first["counts"]);
}
