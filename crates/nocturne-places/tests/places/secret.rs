//! Door codes, PINs, the visitors' Wi-Fi: in the vault, and nowhere else.

use nocturne_app::util::now_ms;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::common::{World, names, next, rows, text, until};

/// Everything a program could read out of the application's own database: the
/// records, the history, the audit trail, the settings.
fn everything_stored(world: &World) -> String {
    let store = world.app.store();
    store
        .with(|conn| {
            let tables: Vec<String> = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            let mut all = String::new();
            for table in tables {
                let mut statement = conn.prepare(&format!("SELECT * FROM \"{table}\""))?;
                let columns = statement.column_count();
                let mut rows = statement.query([])?;
                while let Some(row) = rows.next()? {
                    for column in 0..columns {
                        match row.get_ref(column)? {
                            rusqlite::types::ValueRef::Text(text) => {
                                all.push_str(&String::from_utf8_lossy(text));
                            }
                            rusqlite::types::ValueRef::Blob(blob) => {
                                all.push_str(&String::from_utf8_lossy(blob));
                            }
                            _ => {}
                        }
                        all.push('\n');
                    }
                }
            }
            Ok(all)
        })
        .unwrap()
}

/// What the vault keeps for places, by name.
fn kept_texts(world: &World) -> Vec<String> {
    world
        .app
        .store()
        .with(|conn| {
            conn.prepare("SELECT id FROM secrets WHERE id LIKE 'places:%' ORDER BY id")?
                .query_map([], |row| row.get(0))?
                .collect()
        })
        .unwrap()
}

#[tokio::test]
async fn several_named_secrets_of_one_thing() {
    let world = World::new();
    world.campus().await;
    world.device("PRN-1").await;
    for (name, text) in [("PIN", "PINTEXT-1"), ("Administrator's page", "PAGETEXT-2")] {
        world
            .ask(
                "places.secret.set",
                json!({"ref": "PRN-1", "name": name, "text": text}),
            )
            .await;
    }
    // Without a name it is the door code, of a place as of anything.
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building B", "text": "DOORTEXT-3"}),
        )
        .await;

    let show = async |params: Value| text(&world.ask("places.secret.show", params).await["text"]);
    assert_eq!(
        show(json!({"ref": "PRN-1", "name": "PIN"})).await,
        "PINTEXT-1"
    );
    // Two names are one where two names on doors would be.
    assert_eq!(
        show(json!({"ref": "PRN-1", "name": "administrator's  PAGE"})).await,
        "PAGETEXT-2"
    );
    assert_eq!(show(json!({"ref": "Building B"})).await, "DOORTEXT-3");

    // Changed under the same name, there is still one of it.
    world
        .ask(
            "places.secret.set",
            json!({"ref": "PRN-1", "name": "pin", "text": "PINTEXT-4"}),
        )
        .await;
    let all = world
        .ask("places.secret.names", json!({"ref": "PRN-1"}))
        .await;
    assert_eq!(names(&all["rows"]), ["PIN", "Administrator's page"]);
    assert_eq!(
        show(json!({"ref": "PRN-1", "name": "PIN"})).await,
        "PINTEXT-4"
    );

    // And taken away by saying so, never by forgetting to say anything.
    let err = world
        .refused("places.secret.set", json!({"ref": "PRN-1", "name": "PIN"}))
        .await;
    assert!(err.message.contains("text"), "{err}");
    world
        .ask(
            "places.secret.set",
            json!({"ref": "PRN-1", "name": "PIN", "text": null}),
        )
        .await;
    let err = world
        .refused("places.secret.show", json!({"ref": "PRN-1", "name": "PIN"}))
        .await;
    assert_eq!(err.code, "not_found", "{err}");
    let err = world
        .refused(
            "places.secret.set",
            json!({"ref": "PRN-1", "name": "PIN", "text": null}),
        )
        .await;
    assert_eq!(err.code, "not_found", "{err}");
}

#[tokio::test]
async fn what_it_is_called_and_how_many_there_are_has_an_end() {
    let world = World::new();
    world.campus().await;
    let set = |name: String| json!({"ref": "Closet 2A", "name": name, "text": "x1"});
    for name in ["", "   ", "two\nlines", &"n".repeat(41)] {
        let err = world.refused("places.secret.set", set(name.into())).await;
        assert!(err.message.contains("1 to 40"), "{name:?}: {err}");
    }
    let err = world
        .refused(
            "places.secret.set",
            json!({"ref": "Closet 2A", "text": "  "}),
        )
        .await;
    assert!(err.message.contains("`null`"), "{err}");
    for n in 1..=20 {
        world
            .ask("places.secret.set", set(format!("Code {n}")))
            .await;
    }
    let err = world
        .refused("places.secret.set", set("Code 21".into()))
        .await;
    assert!(
        err.message.contains("20 of them already"),
        "one more is refused with the number: {err}"
    );
}

#[tokio::test]
async fn a_code_to_scan_holds_the_networks_name_and_password_escaped() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building B", "name": "Visitors; \"B\"", "text": r"a\b:c,d", "wifi": true}),
        )
        .await;
    let shown = world
        .ask(
            "places.secret.show",
            json!({"ref": "Building B", "name": "Visitors; \"B\""}),
        )
        .await;
    assert_eq!(
        shown["scan"],
        r#"WIFI:T:WPA;S:Visitors\; \"B\";P:a\\b\:c\,d;;"#
    );
    assert_eq!(shown["text"], r"a\b:c,d", "what is typed is not escaped");

    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building B", "text": "4711"}),
        )
        .await;
    let shown = world
        .ask("places.secret.show", json!({"ref": "Building B"}))
        .await;
    assert_eq!(shown.get("scan"), None, "a door has no code to scan");
}

#[tokio::test]
async fn names_are_listed_without_their_texts() {
    let world = World::new();
    world.campus().await;
    let before = now_ms();
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Closet 2A", "name": "Alarm code", "text": "SECRETTEXT"}),
        )
        .await;
    let all = world
        .ask("places.secret.names", json!({"ref": "Closet 2A"}))
        .await;
    assert!(!all.to_string().contains("SECRETTEXT"), "{all}");
    let row = &rows(&all)[0];
    assert_eq!(row["name"], "Alarm code");
    assert_eq!(row["wifi"], false);
    assert_eq!(row["by"]["name"], "This computer");
    assert!(row["changed_at"].as_i64().unwrap() >= before);
    assert_eq!(row.get("of"), None, "it is its own");
}

#[tokio::test]
async fn a_secret_is_shown_for_thirty_seconds_and_written_down() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building B", "text": "SECRETTEXT"}),
        )
        .await;
    let before = now_ms();
    let shown = world
        .ask("places.secret.show", json!({"ref": "Building B"}))
        .await;
    let hide_at = shown["hide_at"].as_i64().unwrap();
    assert!(
        (before + 30_000..=now_ms() + 30_000).contains(&hide_at),
        "{shown}"
    );
    let trail = world.ask("audit.list", json!({})).await;
    let line = trail["entries"]
        .as_array()
        .expect("the trail")
        .iter()
        .find(|line| line.to_string().contains("places.secret.show"))
        .expect("that it was shown is written down")
        .to_string();
    assert!(line.contains("Showed “Door code” of Building B"), "{line}");
    assert!(!trail.to_string().contains("SECRETTEXT"), "{trail}");
}

#[tokio::test]
async fn no_search_export_report_or_model_sees_it() {
    let world = World::new();
    world.campus().await;
    let mut events = world.app.subscribe();
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Closet 2A", "text": "SECRETTEXT"}),
        )
        .await;
    let event = next(&mut events, "places.changed").await;
    assert!(!event.to_string().contains("SECRETTEXT"));
    world
        .ask("places.secret.show", json!({"ref": "Closet 2A"}))
        .await;

    // Every method that answers with something about it, and the step itself.
    let step = world.history(json!({"limit": 1})).await[0]["step"].clone();
    for (method, params) in [
        ("places.list", json!({})),
        ("places.get", json!({"ref": "Closet 2A"})),
        (
            "places.contents",
            json!({"ref": "Building B", "deep": true}),
        ),
        ("places.summary", json!({"level": "closet"})),
        ("places.history", json!({"step": step})),
        ("places.history", json!({"ref": "Closet 2A"})),
        ("places.undo", json!({"step": step, "dry_run": true})),
        ("places.secret.names", json!({"ref": "Closet 2A"})),
        ("audit.list", json!({})),
    ] {
        let answer = world.ask(method, params).await.to_string();
        assert!(!answer.contains("SECRETTEXT"), "{method}: {answer}");
    }
    // By its text nothing is found.
    let found = world
        .ask("places.contents", json!({"q": "SECRETTEXT"}))
        .await;
    assert_eq!(found["total"], 0);
    // It lies in the vault, encrypted, and the record says only that it is
    // there.
    let stored = everything_stored(&world);
    assert!(stored.contains("Door code"));
    assert!(!stored.contains("SECRETTEXT"));
    // What the assistant may be given is an explicit list, and these are not
    // on it.
    for mark in world.app.state::<nocturne_places::out::Marks>().all() {
        if mark.method.starts_with("places.secret") {
            assert!(
                matches!(mark.assistant, nocturne_places::out::Assistant::Never(_)),
                "{}",
                mark.method
            );
        }
    }
}

#[tokio::test]
async fn a_merged_place_asks_about_every_entry() {
    let world = World::new();
    world.campus().await;
    world
        .one(json!({"op": "place.save", "name": "B-Block", "kind": "building"}))
        .await;
    for (of, name, text) in [
        ("Building B", "Door code", "OURS-1"),
        ("B-Block", "Door code", "THEIRS-1"),
        ("Building B", "Alarm code", "OURS-2"),
        ("B-Block", "alarm code", "THEIRS-2"),
        ("B-Block", "PIN", "THEIRS-3"),
    ] {
        world
            .ask(
                "places.secret.set",
                json!({"ref": of, "name": name, "text": text}),
            )
            .await;
    }
    let merge = json!({"op": "place.merge", "keep": "Building B", "drop": "B-Block"});
    let asked = world.preview(json!([merge])).await;
    let problem = &asked["ops"][0]["problems"][0];
    assert_eq!(problem["code"], "secrets");
    assert_eq!(
        problem["text"],
        "Door code and Alarm code: that of Building B or of B-Block?"
    );
    assert_eq!(
        names_of_offers(problem),
        ["That of Building B", "That of B-Block"]
    );

    let mut merge = merge;
    merge["secrets"] = json!({"Door code": "keep", "Alarm code": "drop"});
    world.write(json!([merge])).await;
    for (name, text) in [
        ("Door code", "OURS-1"),
        ("Alarm code", "THEIRS-2"),
        ("PIN", "THEIRS-3"),
    ] {
        let shown = world
            .ask(
                "places.secret.show",
                json!({"ref": "Building B", "name": name}),
            )
            .await;
        assert_eq!(shown["text"], text, "{name}");
    }
    // Of the place that is gone nothing is left behind in the vault.
    let left = kept_texts(&world);
    assert_eq!(left.len(), 3, "{left:?}");
}

fn names_of_offers(problem: &Value) -> Vec<String> {
    problem["offers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|offer| text(&offer["label"]))
        .collect()
}

#[tokio::test]
async fn a_removed_device_takes_its_entries_along() {
    let world = World::new();
    world.campus().await;
    let id = world.device("PRN-1").await;
    world
        .ask(
            "places.set",
            json!({"things": ["PRN-1"], "to": "Closet 2A"}),
        )
        .await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "PRN-1", "name": "PIN", "text": "4711"}),
        )
        .await;
    let camera = world
        .one(json!({"op": "gear.save", "name": "CAM-7", "kind": "camera", "place": "Closet 2A"}))
        .await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": camera, "name": "PIN", "text": "0815"}),
        )
        .await;
    assert_eq!(kept_texts(&world).len(), 2);

    world
        .write(json!([{"op": "gear.remove", "ref": camera}]))
        .await;
    assert_eq!(kept_texts(&world).len(), 1);

    world.ask("devices.delete", json!({"ids": [id]})).await;
    until("the PIN went with the printer", async || {
        kept_texts(&world).is_empty()
    })
    .await;
    // Where it stood is what one looks for when it is gone.
    assert_eq!(world.path("PRN-1").await, "Building B / Closet 2A");
    assert_eq!(
        world.titles(json!({"limit": 1})).await,
        ["Removed the codes and passwords of PRN-1, deleted from the inventory"]
    );
}

#[tokio::test]
async fn a_closet_shows_the_code_of_its_building_and_says_so() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building B", "text": "1111"}),
        )
        .await;
    let listed = world
        .ask("places.secret.names", json!({"ref": "Closet 2A"}))
        .await;
    assert_eq!(listed["rows"][0]["of"]["name"], "Building B");
    let shown = world
        .ask("places.secret.show", json!({"ref": "Closet 2A"}))
        .await;
    assert_eq!(shown["text"], "1111");
    assert_eq!(shown["of"]["name"], "Building B");

    // Its own comes first as soon as it has one.
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Closet 2A", "text": "2222"}),
        )
        .await;
    let shown = world
        .ask("places.secret.show", json!({"ref": "Closet 2A"}))
        .await;
    assert_eq!(shown["text"], "2222");
    assert_eq!(shown.get("of"), None);
}

#[tokio::test]
async fn an_undo_says_that_it_cannot_bring_a_text_back() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Building C", "text": "1111"}),
        )
        .await;
    let gone = world
        .write(json!([{"op": "place.remove", "ref": "Building C"}]))
        .await;
    assert_eq!(
        gone["ops"][0]["problems"][0]["text"],
        "1 of its codes and passwords goes with it for good: “Door code” of Building C."
    );
    let undone = world
        .ask("places.undo", json!({"step": gone["step"]}))
        .await;
    assert!(
        undone["for_good"].to_string().contains("Door code"),
        "{undone}"
    );
    // The place is there again, and does not claim a code it has lost.
    let listed = world
        .ask("places.secret.names", json!({"ref": "Building C"}))
        .await;
    assert_eq!(listed["total"], 0, "{listed}");
}

async fn set(world: &World, of: &str, name: &str, text: &str) {
    world
        .ask(
            "places.secret.set",
            json!({"ref": of, "name": name, "text": text}),
        )
        .await;
}

/// Three records of one building, made one in a single list: the code goes
/// all the way, and is at none of the two that are gone.
#[tokio::test]
async fn a_code_goes_all_the_way_through_two_merges_of_one_list() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "place.save", "name": "B-Block", "kind": "building"},
            {"op": "place.save", "name": "Block B", "kind": "building"},
        ]))
        .await;
    set(&world, "B-Block", "Door code", "FARTEXT-1").await;
    world
        .write(json!([
            {"op": "place.merge", "keep": "Block B", "drop": "B-Block"},
            {"op": "place.merge", "keep": "Building B", "drop": "Block B"},
        ]))
        .await;
    let shown = world
        .ask("places.secret.show", json!({"ref": "Building B"}))
        .await;
    assert_eq!(shown["text"], "FARTEXT-1");
    let left = kept_texts(&world);
    assert_eq!(left.len(), 1, "{left:?}");
}

#[tokio::test]
async fn a_code_goes_with_the_place_it_was_merged_into_in_the_same_list() {
    let world = World::new();
    world.campus().await;
    world
        .one(json!({"op": "place.save", "name": "B-Block", "kind": "building"}))
        .await;
    set(&world, "B-Block", "Door code", "FARTEXT-1").await;
    world
        .write(json!([
            {"op": "place.merge", "keep": "Building C", "drop": "B-Block"},
            {"op": "place.remove", "ref": "Building C"},
        ]))
        .await;
    let left = kept_texts(&world);
    assert!(
        left.is_empty(),
        "no record names it, and nobody would ever find it: {left:?}"
    );
}

/// A refusal is shown, and written into the log. Whoever sends a code as a
/// number must not find it there.
#[tokio::test]
async fn a_code_sent_as_a_number_is_not_in_the_refusal() {
    let world = World::new();
    world.campus().await;
    for sent in [json!(471_147), json!([471_147]), json!({"code": "471147"})] {
        let err = world
            .refused(
                "places.secret.set",
                json!({"ref": "Building B", "text": sent}),
            )
            .await;
        assert_eq!(err.code, "invalid");
        assert!(!err.to_string().contains("471147"), "{err}");
        assert!(err.message.contains("as text"), "{err}");
    }
}

#[tokio::test]
async fn taking_back_a_new_code_says_first_that_its_text_is_gone_then() {
    let world = World::new();
    world.campus().await;
    world.device("PRN-1").await;
    for of in ["Building C", "PRN-1"] {
        set(&world, of, "PIN", "1111").await;
        let step = world.history(json!({"limit": 1})).await[0]["step"].clone();
        let shown = world
            .ask("places.undo", json!({"step": step, "dry_run": true}))
            .await;
        assert_eq!(shown["for_good"], json!([format!("“PIN” of {of}")]));
        assert_eq!(kept_texts(&world).len(), 1, "a preview takes nothing away");
        world.ask("places.undo", json!({"step": step})).await;
        assert!(kept_texts(&world).is_empty());
    }
}

/// A text that cannot be read any more is one to be written again, and the
/// old one that nobody can read must not stand in the way of that.
#[tokio::test]
async fn a_code_the_vault_cannot_read_any_more_can_be_written_again() {
    let world = World::new();
    world.campus().await;
    set(&world, "Building B", "Door code", "1111").await;
    world
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE secrets SET ciphertext = x'00112233445566778899aabbccddeeff00'
                 WHERE id LIKE 'places:%'",
                [],
            )
        })
        .unwrap();
    world
        .refused("places.secret.show", json!({"ref": "Building B"}))
        .await;
    set(&world, "Building B", "Door code", "2222").await;
    let shown = world
        .ask("places.secret.show", json!({"ref": "Building B"}))
        .await;
    assert_eq!(shown["text"], "2222");
}

/// What tells one text from the one before is when it was set, and a clock may
/// stand still, or be put back. The second is a step all the same.
#[tokio::test]
async fn a_code_changed_while_the_clock_stands_still_is_changed() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    set(&world, "Building B", "Door code", "1111").await;
    // The first was set when this clock was an hour ahead.
    let ahead = now_ms() + 3_600_000;
    world
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE places_record SET body = json_set(body, '$.secrets[0].changed_at', ?1)
                 WHERE json_extract(body, '$.name') = 'Building B'",
                [ahead],
            )
        })
        .unwrap();
    let world = world.restarted(dir.path()).await;
    let changed_at = async || {
        let all = world
            .ask("places.secret.names", json!({"ref": "Building B"}))
            .await;
        all["rows"][0]["changed_at"].as_i64().unwrap()
    };
    assert_eq!(changed_at().await, ahead);
    for n in 1..=3 {
        let done = world
            .ask(
                "places.secret.set",
                json!({"ref": "Building B", "text": format!("222{n}")}),
            )
            .await;
        assert!(done["step"].is_i64(), "{done}");
        assert_eq!(changed_at().await, ahead + n);
    }
    let shown = world
        .ask("places.secret.show", json!({"ref": "Building B"}))
        .await;
    assert_eq!(shown["text"], "2223");
    world.app.shutdown();
}

/// Nothing of it was tried, and the answer is the one that lets a screen ask
/// for the master password and go on.
#[tokio::test]
async fn behind_a_locked_vault_no_code_is_lost_and_nothing_is_half_written() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([{"op": "place.save", "name": "Closet 2B", "kind": "closet", "parent": "Building B"}]))
        .await;
    set(&world, "Closet 2A", "Door code", "FIRST-1").await;
    set(&world, "Closet 2B", "Alarm", "ALARM-2").await;
    world
        .ask("vault.set_password", json!({"new": "a master password"}))
        .await;
    world.ask("vault.lock", json!({})).await;

    let merge = json!({"ops": [{"op": "place.merge", "keep": "Closet 2A", "drop": "Closet 2B"}]});
    let steps = world.history(json!({})).await;
    for (method, params) in [
        (
            "places.secret.set",
            json!({"ref": "Closet 2A", "text": "OTHER-3"}),
        ),
        ("places.secret.show", json!({"ref": "Closet 2A"})),
        ("places.apply", merge.clone()),
    ] {
        let err = world.refused(method, params).await;
        assert!(err.is_vault_locked(), "{method}: {err:?}");
    }
    assert_eq!(world.history(json!({})).await, steps, "nothing was written");
    assert_eq!(world.get("Closet 2B").await["name"], "Closet 2B");
    // That there is one is no secret, and one can be taken away unread.
    let all = world
        .ask("places.secret.names", json!({"ref": "Closet 2A"}))
        .await;
    assert_eq!(names(&all["rows"]), ["Door code"]);

    let unlock = json!({"password": "a master password"});
    world.ask("vault.unlock", unlock.clone()).await;
    let show = async |of: &str, name: &str| {
        let shown = world
            .ask("places.secret.show", json!({"ref": of, "name": name}))
            .await;
        text(&shown["text"])
    };
    assert_eq!(show("Closet 2A", "Door code").await, "FIRST-1");
    let merged = world.ask("places.apply", merge).await;
    assert_eq!(show("Closet 2A", "Alarm").await, "ALARM-2");

    // Taking it back moves the text again, and waits for the vault too.
    world.ask("vault.lock", json!({})).await;
    let undo = json!({"step": merged["step"]});
    let err = world.refused("places.undo", undo.clone()).await;
    assert!(err.is_vault_locked(), "{err:?}");
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Closet 2A", "text": null}),
        )
        .await;
    assert_eq!(kept_texts(&world).len(), 1);
    world.ask("vault.unlock", unlock).await;
    assert_eq!(show("Closet 2A", "Alarm").await, "ALARM-2");
}
