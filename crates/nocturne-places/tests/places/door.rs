//! `places.apply`: one door for every write.

use std::collections::HashSet;
use std::time::Duration;

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::common::{World, names, next, problems, rows, text};

#[tokio::test]
async fn a_switch_nobody_can_read_is_written_down_in_one_go() {
    let world = World::new();
    let core = world
        .device_with(json!({"name": "SW-CORE", "address": "10.0.0.1"}))
        .await;
    world
        .write(json!([
            {"op": "place.save", "name": "Building A", "kind": "building"},
            {"op": "place.save", "name": "Building C", "kind": "building"},
            {"op": "gear.put", "ref": "SW-CORE", "place": "Building A"},
        ]))
        .await;

    // "ATTIC-B, 8 ports, in Building C, hangs on SW-CORE Gi1/0/5": that is
    // all somebody knows, and all anybody is asked.
    let written = world
        .write(json!([
            {"op": "gear.save", "tmp": "new", "name": "ATTIC-B", "ports": "8c", "place": "Building C"},
            {"op": "cable.connect", "a": "tmp:new", "b": "SW-CORE Gi1/0/5"},
        ]))
        .await;

    assert_eq!(
        written["counts"],
        json!({"new": 2, "changed": 0, "same": 0, "stopped": 0})
    );
    let attic = text(&written["ops"][0]["ref"]);
    assert_eq!(world.path(&attic).await, "Building C");
    let cable = world.get(&text(&written["ops"][1]["ref"])).await;
    let ends = &cable["record"]["lines"][0];
    assert_eq!(ends["a"], json!({"gear": attic}));
    assert_eq!(
        ends["b"],
        json!({"port": format!("port:dev:{core}|f|Gi1/0/5")}),
        "a port of a device that was never read is the one that was typed"
    );
}

#[tokio::test]
async fn a_list_with_one_stop_changes_nothing() {
    let world = World::new();
    world.campus().await;
    let list = json!([
        {"op": "place.save", "name": "Building D", "kind": "building"},
        {"op": "place.save", "name": "Closet 9", "kind": "closet", "parent": "Building E"},
        {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "Building C"},
    ]);

    let shown = world.preview(list.clone()).await;
    assert_eq!(
        shown["counts"],
        json!({"new": 2, "changed": 0, "same": 0, "stopped": 1})
    );
    assert_eq!(shown["step"], Value::Null, "only shown");

    let err = world.refused("places.apply", json!({"ops": list})).await;
    assert_eq!(err.code, "invalid");
    assert!(
        err.message.starts_with(
            "1 of 3 operations cannot be done, and nothing was written: No place is called “Building E”."
        ),
        "{}",
        err.message
    );
    let details = err.details.expect("the preview stands in the details");
    assert_eq!(details["counts"], shown["counts"]);
    assert_eq!(problems(&details, 1)[0].1, "not_found");
    assert_eq!(
        names(&world.ask("places.list", json!({})).await["places"]),
        ["Building B", "Closet 2A", "Rack 1", "Building C"],
        "the other two were not written either"
    );

    // Unless somebody says so.
    let written = world
        .ask(
            "places.apply",
            json!({"ops": list, "skip_stopped": true, "hash": shown["hash"]}),
        )
        .await;
    assert_eq!(written["counts"]["new"], 2);
    let page = world.get("Closet 1").await;
    assert_eq!(names(&page["path"]), ["Building C"]);
}

#[tokio::test]
async fn what_hangs_on_a_stopped_operation_is_stopped_with_it() {
    let world = World::new();
    let shown = world
        .preview(json!([
            {"op": "place.save", "tmp": "b", "name": " ", "kind": "building"},
            {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "tmp:b"},
        ]))
        .await;
    assert_eq!(shown["counts"]["stopped"], 2);
    assert_eq!(problems(&shown, 0)[0].1, "no_name");
    assert_eq!(problems(&shown, 1)[0].1, "needs_another");
}

#[tokio::test]
async fn a_preview_is_refused_when_a_row_moved_since() {
    let world = World::new();
    world.campus().await;
    let list = json!([
        {"op": "place.save", "ref": "Closet 2A", "notes": "The light switch is outside"},
        {"op": "place.save", "ref": "Building C", "number": "17"},
    ]);
    let shown = world.preview(list.clone()).await;

    // Somebody else writes something that has nothing to do with it: still
    // what was shown.
    world
        .write(json!([{"op": "place.save", "name": "Building D", "kind": "building"}]))
        .await;
    let again = world.preview(list.clone()).await;
    assert_ne!(again["hash"], shown["hash"]);
    // And then into one of its rows.
    let step = world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "notes": "Mind the step"}]))
        .await["step"]
        .clone();

    let err = world
        .refused("places.apply", json!({"ops": list, "hash": shown["hash"]}))
        .await;
    assert_eq!(err.code, "conflict");
    let rows = &err.details.expect("which, who and when")["rows"];
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["name"], "Closet 2A");
    assert_eq!(rows[0]["by"], "This computer");
    assert_eq!(rows[0]["step"], step);
    assert!(rows[0]["at"].is_i64());
    assert!(
        err.message
            .starts_with("This computer changed Closet 2A on "),
        "{}",
        err.message
    );
    assert_eq!(
        world.get("Closet 2A").await["record"]["notes"],
        "Mind the step",
        "nothing was written over it"
    );

    // What was looked at again is written.
    let shown = world.preview(list.clone()).await;
    let written = world
        .ask("places.apply", json!({"ops": list, "hash": shown["hash"]}))
        .await;
    assert_eq!(written["counts"]["changed"], 2);
}

#[tokio::test]
async fn a_preview_holds_while_others_write_somewhere_else() {
    let world = World::new();
    world.campus().await;
    let list = json!([{"op": "place.save", "ref": "Closet 2A", "notes": "Mind the step"}]);
    let shown = world.preview(list.clone()).await;
    world
        .write(json!([{"op": "place.save", "ref": "Building C", "number": "17"}]))
        .await;
    let written = world
        .ask("places.apply", json!({"ops": list, "hash": shown["hash"]}))
        .await;
    assert_eq!(written["counts"]["changed"], 1);

    // The hash of one list is not one for another, not even where both are
    // about the same row.
    let mine = json!([{"op": "place.save", "ref": "Building C", "number": "18"}]);
    let shown_mine = world.preview(mine).await;
    let other = json!([{"op": "place.save", "ref": "Building C", "number": "19"}]);
    let err = world
        .refused(
            "places.apply",
            json!({"ops": other, "hash": shown_mine["hash"]}),
        )
        .await;
    assert_eq!(err.code, "conflict", "nobody has looked at 19: {err}");
    assert_eq!(world.get("Building C").await["record"]["number"], "17");
    let err = world
        .refused(
            "places.apply",
            json!({
                "ops": [{"op": "place.remove", "ref": "Building C"}],
                "hash": shown["hash"],
            }),
        )
        .await;
    assert_eq!(err.code, "conflict");
}

#[tokio::test]
async fn what_was_just_written_is_in_the_next_answer() {
    let world = World::new();
    for n in 1..=30 {
        let written = world
            .write(
                json!([{"op": "place.save", "name": format!("Building {n}"), "kind": "building"}]),
            )
            .await;
        let of = text(&written["ops"][0]["ref"]);
        let list = world.ask("places.list", json!({})).await;
        assert_eq!(list["places"].as_array().unwrap().len(), n);
        assert_eq!(list["rev"], written["step"]);
        assert_eq!(world.get(&of).await["name"], format!("Building {n}"));
        assert_eq!(
            world.history(json!({"limit": 1})).await[0]["step"],
            written["step"]
        );
    }
}

/// A panel with 24 ports and two switches of a building.
async fn panel_and_switches(world: &World) {
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Panel A", "kind": "panel", "ports": "24c", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-1", "kind": "switch", "ports": "24c", "place": "Closet 2A"},
            {"op": "gear.save", "name": "SW-2", "kind": "switch", "ports": "24c", "place": "Closet 2A"},
        ]))
        .await;
}

#[tokio::test]
async fn two_cables_sent_together_do_not_share_a_socket() {
    let world = World::new();
    panel_and_switches(&world).await;
    let shown = world
        .preview(json!([
            {"op": "cable.connect", "a": "SW-1 7", "b": "Panel A 7"},
            {"op": "cable.connect", "a": "SW-2 7", "b": "Panel A 7"},
        ]))
        .await;
    assert_eq!(
        shown["counts"],
        json!({"new": 1, "changed": 0, "same": 0, "stopped": 1})
    );
    let stop = &problems(&shown, 1)[0];
    assert_eq!((stop.0.as_str(), stop.1.as_str()), ("stop", "socket_taken"));
    assert!(stop.2.contains("Panel A 7"), "{}", stop.2);

    // Front and rear of one port are two sockets, and a whole panel goes in
    // one operation.
    let written = world
        .write(json!([
            {"op": "cable.connect", "a": "SW-1 1-24", "b": "Panel A 1-24"},
            {"op": "cable.connect", "a": "Panel A 7 rear", "b": {"text": "a socket in the wall"}},
        ]))
        .await;
    assert_eq!(written["counts"]["stopped"], 0, "{written}");
}

#[tokio::test]
async fn two_people_and_one_socket_one_of_them_is_told() {
    let world = World::new();
    panel_and_switches(&world).await;
    let one = json!({"ops": [{"op": "cable.connect", "a": "SW-1 7", "b": "Panel A 7"}]});
    let other = json!({"ops": [{"op": "cable.connect", "a": "SW-2 7", "b": "Panel A 7"}]});
    // Both looked, and for both it was free.
    let mut hashes = Vec::new();
    for list in [&one, &other] {
        let mut shown = list.clone();
        shown["dry_run"] = json!(true);
        let shown = world.ask("places.apply", shown).await;
        assert_eq!(shown["counts"]["stopped"], 0);
        hashes.push(shown["hash"].clone());
    }
    let send = |list: &Value, hash: &Value| {
        let mut list = list.clone();
        list["hash"] = hash.clone();
        let app = world.app.clone();
        tokio::spawn(async move { app.rpc("places.apply", list).await })
    };
    let (first, second) = (send(&one, &hashes[0]), send(&other, &hashes[1]));
    let done = [first.await.unwrap(), second.await.unwrap()];
    assert_eq!(done.iter().filter(|one| one.is_ok()).count(), 1, "{done:?}");
    let told = done.into_iter().find_map(Result::err).unwrap();
    assert_eq!(told.code, "conflict");
    assert!(
        told.message.starts_with("Panel A 7 has a cable: SW-")
            && told.message.contains("This computer was quicker on "),
        "who was second reads which socket it is, and who: {}",
        told.message
    );
    let row = &told.details.unwrap()["rows"][0];
    assert!(text(&row["ref"]).starts_with("cable:"), "{row}");
    // One cable is there, and its socket names one cable.
    let cables = world.history(json!({"kinds": ["cable"]})).await;
    assert_eq!(cables.len(), 1);
}

#[tokio::test]
async fn many_at_once_all_get_in_and_nothing_is_lost() {
    // While a step is made, others are asked who selects by a Site. That takes
    // them a moment, and in it somebody else writes.
    let world = World::with(|builder| {
        builder
            .router
            .add("alerts.rules.list", |_, _: Value| async move {
                tokio::time::sleep(Duration::from_millis(5)).await;
                Ok(json!([]))
            });
    });
    for n in 0..24 {
        world.device(&format!("SW-{n}")).await;
    }
    let mut sent = tokio::task::JoinSet::new();
    for n in 0..24 {
        let app = world.app.clone();
        sent.spawn(async move {
            app.rpc(
                "places.apply",
                json!({"ops": [
                    {"op": "place.save", "tmp": "b", "name": format!("Building {n}"), "kind": "building"},
                    {"op": "gear.put", "ref": format!("SW-{n}"), "place": "tmp:b"},
                ]}),
            )
            .await
        });
    }
    let mut steps = HashSet::new();
    while let Some(done) = sent.join_next().await {
        let done = done.unwrap().expect("every one of them is written");
        steps.insert(done["step"].as_i64().unwrap());
    }
    assert_eq!(steps.len(), 24, "each is a step of its own");
    let list = world.ask("places.list", json!({})).await;
    let list = list["places"].as_array().unwrap();
    assert_eq!(list.len(), 24);
    assert!(list.iter().all(|place| place["devices"] == 1));
}

#[tokio::test]
async fn a_row_written_from_outside_is_never_written_over() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-1").await;
    // Another program, or a newer version, on the same file.
    let theirs = json!({"kind": "switch", "from": "elsewhere"}).to_string();
    let store = world.app.store();
    store
        .with(|conn| {
            conn.execute(
                "INSERT INTO places_record (kind, id, rev, slot, body)
                 VALUES ('gear', ?1, 1, NULL, ?2)",
                [&format!("dev:{id}"), &theirs],
            )
        })
        .unwrap();
    let put = json!({"ops": [{"op": "gear.put", "ref": "SW-1", "place": "Closet 2A"}]});
    let err = world.refused("places.apply", put).await;
    assert_eq!(err.code, "conflict", "{err}");
    let there: String = store
        .with(|conn| {
            conn.query_row(
                "SELECT body FROM places_record WHERE kind = 'gear'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(there, theirs);
    assert_eq!(world.site(&id).await, "", "what went before is taken back");
    assert_eq!(world.history(json!({})).await.len(), 1);
}

#[tokio::test]
async fn a_step_sent_twice_across_a_restart_is_done_once() {
    let dir = tempfile::tempdir().unwrap();
    let ops = json!([
        {"op": "place.save", "tmp": "b", "name": "Building B", "kind": "building"},
        {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "tmp:b"},
    ]);
    let sent = json!({"ops": ops, "once": "phone 7/1"});
    let world = World::at(dir.path()).await;
    let first = world.ask("places.apply", sent.clone()).await;
    assert_eq!(first["again"], Value::Null);

    let world = world.restarted(dir.path()).await;
    let second = world.ask("places.apply", sent).await;
    assert_eq!(second["again"], true);
    assert_eq!(second["step"], first["step"]);
    assert_eq!(
        second["ops"], first["ops"],
        "the same answer, with its refs"
    );
    assert_eq!(
        names(&world.ask("places.list", json!({})).await["places"]),
        ["Building B", "Closet 1"]
    );
    assert_eq!(world.history(json!({})).await.len(), 1);

    let err = world
        .refused(
            "places.apply",
            json!({"ops": [{"op": "place.save", "name": "Building D", "kind": "building"}], "once": "phone 7/1"}),
        )
        .await;
    assert_eq!(err.code, "conflict", "another list is no repeat of it");
    assert!(err.message.contains("phone 7/1"), "{}", err.message);
}

#[tokio::test]
async fn the_same_sent_twice_at_the_same_moment_is_done_once() {
    let world = World::new();
    let sent = json!({"ops": [{"op": "place.save", "name": "Building B", "kind": "building"}], "once": "a tap"});
    let both: Vec<_> = (0..2)
        .map(|_| {
            let (app, sent) = (world.app.clone(), sent.clone());
            tokio::spawn(async move { app.rpc("places.apply", sent).await.unwrap() })
        })
        .collect();
    let mut again = 0;
    for one in both {
        again += usize::from(one.await.unwrap()["again"] == true);
    }
    assert_eq!(again, 1);
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(names(&list["places"]), ["Building B"]);
}

#[tokio::test]
async fn two_closets_exchange_their_names_in_one_step() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([{"op": "place.save", "name": "Closet 2B", "kind": "closet", "parent": "Building B"}]))
        .await;
    let (a, b) = (
        text(&world.get("Closet 2A").await["ref"]),
        text(&world.get("Closet 2B").await["ref"]),
    );
    world
        .write(json!([
            {"op": "place.save", "ref": a, "name": "Closet 2B"},
            {"op": "place.save", "ref": b, "name": "Closet 2A"},
        ]))
        .await;
    assert_eq!(world.get(&a).await["name"], "Closet 2B");
    assert_eq!(world.get(&b).await["name"], "Closet 2A");
    // The one that has the name now is meant by it, and not the one that had
    // it.
    assert_eq!(world.get("Closet 2A").await["ref"], b);

    let err = world
        .refused(
            "places.apply",
            json!({"ops": [{"op": "place.save", "ref": a, "name": "closet 2a"}]}),
        )
        .await;
    assert!(
        err.message.contains("Building B"),
        "two of one name cannot be told apart there: {}",
        err.message
    );
}

#[tokio::test]
async fn what_needs_a_reason_passes_with_one_and_keeps_it() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "name": "Injector 1", "kind": "injector", "volts": 24, "place": "Closet 2A"},
            {"op": "gear.save", "name": "Radio 2", "kind": "radio_bridge", "volts": 54, "place": "Closet 2A"},
        ]))
        .await;
    let ops = json!([{"op": "cable.connect", "a": "Injector 1", "b": "Radio 2"}]);
    let shown = world.preview(ops.clone()).await;
    let asked = problems(&shown, 0)
        .into_iter()
        .find(|(level, ..)| level == "reason")
        .expect("24 V for something that takes 54 V asks for a reason");
    assert_eq!(asked.1, "other_voltage");
    let err = world.refused("places.apply", json!({"ops": ops})).await;
    assert_eq!(err.code, "invalid");
    // Left out, it is left out whole.
    world
        .ask("places.apply", json!({"ops": ops, "skip_stopped": true}))
        .await;
    let injector = world.get("Injector 1").await["ref"].clone();
    assert!(world.history(json!({"kinds": ["cable"]})).await.is_empty());
    world
        .write(json!([{"op": "gear.remove", "ref": injector}]))
        .await;
    world
        .ask(
            "places.undo",
            json!({"step": world.history(json!({"limit": 1})).await[0]["step"]}),
        )
        .await;

    let written = world
        .ask(
            "places.apply",
            json!({"ops": ops, "whys": {"0": "It takes 24 V as well, the plate says so"}}),
        )
        .await;
    assert_eq!(written["counts"]["new"], 1);
}

#[tokio::test]
async fn an_edit_of_a_row_somebody_changed_names_who_and_when() {
    let world = World::new();
    world.campus().await;
    let rev = world.get("Closet 2A").await["record"]["rev"].clone();
    world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "rev": rev, "number": "2.17"}]))
        .await;
    let err = world
        .refused(
            "places.apply",
            json!({"ops": [{"op": "place.save", "ref": "Closet 2A", "rev": rev, "number": "2.18"}]}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    let row = err.details.unwrap()["rows"][0].clone();
    assert_eq!(
        (&row["name"], &row["by"]),
        (&json!("Closet 2A"), &json!("This computer"))
    );
    assert_eq!(world.get("Closet 2A").await["record"]["number"], "2.17");
}

#[tokio::test]
async fn an_edit_of_something_removed_says_who_removed_it() {
    let world = World::new();
    world.campus().await;
    let of = text(&world.get("Rack 1").await["ref"]);
    world
        .write(json!([{"op": "place.remove", "ref": of}]))
        .await;
    let err = world
        .refused(
            "places.apply",
            json!({"ops": [{"op": "place.save", "ref": of, "notes": "x"}]}),
        )
        .await;
    assert_eq!(err.code, "conflict");
    assert!(
        err.message
            .starts_with("Rack 1 is not there any more: This computer on "),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn a_step_is_in_the_audit_trail_once_and_without_what_stands_in_it() {
    let world = World::new();
    world.campus().await;
    let step = world
        .write(json!([
            {"op": "place.save", "ref": "Closet 2A", "notes": "The spare key lies on the frame", "access": {"key": "K-12"}},
        ]))
        .await["step"]
        .clone();
    world
        .ask("places.apply", json!({"ops": [{"op": "place.save", "name": "X", "kind": "building"}], "dry_run": true}))
        .await;
    let trail = world.ask("audit.list", json!({})).await;
    let ours: Vec<Value> = trail["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|line| text(&line["source"]).starts_with("places."))
        .cloned()
        .collect();
    assert_eq!(ours.len(), 2, "a line a step, and none for a preview");
    let last = ours
        .iter()
        .find(|line| line["body"]["step"] == step)
        .unwrap_or_else(|| panic!("no line of step {step}: {ours:?}"));
    assert_eq!(last["source"], "places.step");
    assert!(text(&last["message"]).contains("Closet 2A"), "{last}");
    let all = trail.to_string();
    assert!(
        !all.contains("spare key") && !all.contains("K-12"),
        "a title names the field and never what stands in it: {all}"
    );
}

#[tokio::test]
async fn an_event_names_what_moved_and_never_what_it_says() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-B2-01").await;
    let mut events = world.app.subscribe();
    let written = world
        .write(json!([
            {"op": "gear.put", "ref": "SW-B2-01", "place": "Closet 2A"},
            {"op": "place.save", "ref": "Building C", "notes": "The roof leaks"},
        ]))
        .await;
    let event = next(&mut events, "places.changed").await;
    assert_eq!(event["step"], written["step"]);
    assert_eq!(event["device_ids"], json!([id]));
    let (closet, building) = (world.get("Closet 2A").await, world.get("Building C").await);
    let mut places: Vec<String> = event["place_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(text)
        .collect();
    places.sort();
    let mut expected = vec![
        text(&closet["ref"]).replace("place:", ""),
        text(&building["ref"]).replace("place:", ""),
    ];
    expected.sort();
    assert_eq!(places, expected);
    assert_eq!(event["more"], false);
    assert!(!event.to_string().contains("roof"), "{event}");
}

#[tokio::test]
async fn work_of_the_day_before_is_dated_by_the_clock_here() {
    let world = World::new();
    let now = nocturne_app::util::now_ms();
    let (hour, day) = (3_600_000, 86_400_000);
    // The telephone is an hour ahead and sends what was done yesterday.
    let written = world
        .ask(
            "places.apply",
            json!({
                "ops": [{"op": "place.save", "name": "Building B", "kind": "building"}],
                "at": now - day + hour,
                "clock": now + hour,
            }),
        )
        .await;
    let row = &world.history(json!({})).await[0];
    let at = row["at"].as_i64().unwrap();
    assert!(
        (at - (now - day)).abs() < 60_000,
        "{at} is not a day before {now}"
    );
    assert!(
        row["written_at"].as_i64().unwrap() >= now,
        "and when it came is said beside it"
    );
    let of = text(&written["ops"][0]["ref"]);
    assert_eq!(world.get(&of).await["record"]["src"]["at"], at);

    // A clock that is wrong writes nothing into the future.
    world
        .ask(
            "places.apply",
            json!({
                "ops": [{"op": "place.save", "name": "Building C", "kind": "building"}],
                "at": now + day,
            }),
        )
        .await;
    let row = &world.history(json!({"limit": 1})).await[0];
    assert!(row["at"].as_i64().unwrap() <= nocturne_app::util::now_ms());
}

#[tokio::test]
async fn nothing_new_is_no_step() {
    let world = World::new();
    world.campus().await;
    let same = json!([
        {"op": "place.save", "ref": "Closet 2A", "name": "Closet 2A"},
        {"op": "place.move", "ref": "Closet 2A", "to": "Building B"},
    ]);
    let written = world.write(same).await;
    assert_eq!(
        written["counts"],
        json!({"new": 0, "changed": 0, "same": 2, "stopped": 0})
    );
    assert_eq!(written["step"], Value::Null);
    assert_eq!(world.history(json!({})).await.len(), 1);
}

#[tokio::test]
async fn a_wrong_operation_is_named_by_its_number() {
    let world = World::new();
    for (list, says) in [
        (
            json!({"ops": [{"op": "place.save", "name": "A", "kind": "building"}, {"op": "place.paint"}]}),
            "Operation 2:",
        ),
        (
            json!({"ops": [{"op": "place.save", "name": "A", "colour": "red"}]}),
            "Operation 1:",
        ),
        (json!({"ops": []}), "There is nothing to do"),
        (json!({}), "send either `ops` or a `reading`"),
        (json!({"ops": [], "color": 1}), "color"),
    ] {
        let err = world.refused("places.apply", list).await;
        assert_eq!(err.code, "invalid");
        assert!(err.message.contains(says), "{says}: {}", err.message);
    }
    let many = vec![json!({"op": "place.remove", "ref": "x"}); 20_001];
    let err = world.refused("places.apply", json!({"ops": many})).await;
    assert!(err.message.contains("20001"), "{}", err.message);
}

#[tokio::test]
async fn a_title_says_what_was_done_and_never_what_was_written() {
    let world = World::new();
    world.campus().await;
    let id = world.device("SW-B2-01").await;
    for (ops, title) in [
        (
            json!([{"op": "place.save", "name": "Building D", "kind": "building"}]),
            "Added Building D",
        ),
        (
            json!([{"op": "gear.put", "ref": format!("gear:dev:{id}"), "place": "Closet 2A"}]),
            "Put SW-B2-01 into Closet 2A",
        ),
    ] {
        world.write(ops).await;
        assert_eq!(world.titles(json!({"limit": 1})).await, [title]);
    }
    world
        .ask(
            "places.apply",
            json!({"ops": [{"op": "place.remove", "ref": "Building D"}], "title": "Tidied up"}),
        )
        .await;
    assert_eq!(world.titles(json!({"limit": 1})).await, ["Tidied up"]);
    assert_eq!(rows(&world.ask("places.history", json!({})).await).len(), 4);
}
