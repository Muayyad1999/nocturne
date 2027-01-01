//! `places.undo`: a step taken back, by a step of its own.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::common::{World, names, text};

async fn last_step(world: &World) -> Value {
    world.history(json!({"limit": 1})).await[0]["step"].clone()
}

#[tokio::test]
async fn undo_puts_back_what_it_can_and_names_the_rest() {
    let world = World::new();
    world.campus().await;
    let written = world
        .write(json!([
            {"op": "place.save", "ref": "Closet 2A", "number": "2.17"},
            {"op": "place.save", "ref": "Building C", "number": "17"},
            {"op": "place.save", "name": "Building D", "kind": "building"},
        ]))
        .await;
    let step = written["step"].clone();
    // Since then somebody changed one of them, and put something into another.
    world
        .write(json!([
            {"op": "place.save", "ref": "Building C", "number": "18"},
            {"op": "place.save", "name": "Closet 1", "kind": "closet", "parent": "Building D"},
        ]))
        .await;

    let err = world.refused("places.undo", json!({"step": step})).await;
    assert_eq!(err.code, "conflict");
    let details = err.details.expect("what stays, and what does not");
    let kept = details["kept"].as_array().unwrap();
    assert_eq!(kept.len(), 2, "{details}");
    let of = |name: &str| {
        kept.iter()
            .find(|row| row["name"] == name)
            .unwrap_or_else(|| panic!("{name} is not among {details}"))
    };
    assert!(
        text(&of("Building C")["why"]).starts_with("This computer changed Building C on "),
        "{details}"
    );
    assert_eq!(of("Building C")["by"], "This computer");
    assert_eq!(of("Building D")["why"], "1 place is on it since then");
    let closet = text(&world.get("Closet 2A").await["ref"]);
    assert_eq!(details["rest"], json!([closet]));
    assert_eq!(world.get("Closet 2A").await["record"]["number"], "2.17");

    let shown = world
        .ask(
            "places.undo",
            json!({"step": step, "only": details["rest"], "dry_run": true}),
        )
        .await;
    assert_eq!(shown["step"], Value::Null);
    let undone = world
        .ask(
            "places.undo",
            json!({"step": step, "only": details["rest"], "hash": shown["hash"]}),
        )
        .await;
    assert_eq!(undone["counts"]["changed"], 1);
    assert!(text(&undone["title"]).starts_with("Took back: "));
    assert_eq!(
        world.get("Closet 2A").await["record"].get("number"),
        None,
        "as it was before, and not empty"
    );
    assert_eq!(world.get("Building C").await["record"]["number"], "18");
    // A part of it is still as the step left it: it was not taken back.
    let rows = world.history(json!({"step": step})).await;
    assert_eq!(rows[0].get("undone_by"), None);
}

#[tokio::test]
async fn an_undo_is_a_step_and_can_be_taken_back_itself() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([{"op": "place.move", "ref": "Closet 2A", "to": "Building C"}]))
        .await;
    let moved = last_step(&world).await;
    let undone = world.ask("places.undo", json!({"step": moved})).await;
    assert_eq!(world.path("Closet 2A").await, "Building B");
    let row = async |step: Value| world.history(json!({ "step": step })).await[0].clone();
    let line = row(moved.clone()).await;
    assert_eq!(line["undone_by"], undone["step"]);
    assert_eq!(line["can_undo"], false);
    assert_eq!(
        line["why_not"],
        format!("It was taken back by step {}", undone["step"])
    );
    assert_eq!(row(undone["step"].clone()).await["undoes"], moved);
    let err = world.refused("places.undo", json!({"step": moved})).await;
    assert_eq!(err.code, "invalid");

    world
        .ask("places.undo", json!({"step": undone["step"]}))
        .await;
    assert_eq!(world.path("Closet 2A").await, "Building C");
    let line = row(moved.clone()).await;
    assert_eq!(line["can_undo"], true, "it is done again: {line}");
    world.ask("places.undo", json!({"step": moved})).await;
    assert_eq!(world.path("Closet 2A").await, "Building B");
}

#[tokio::test]
async fn what_was_removed_comes_back_with_everything_on_it() {
    let world = World::new();
    world.campus().await;
    world
        .write(json!([
            {"op": "gear.save", "tmp": "p", "name": "Panel A", "kind": "panel", "ports": "24c", "place": "Closet 2A"},
            {"op": "gear.save", "tmp": "s", "name": "SW-1", "kind": "switch", "ports": "24c", "place": "Closet 2A"},
            {"op": "cable.connect", "a": "tmp:p 1-24", "b": "tmp:s 1-24"},
            {"op": "port.write", "ports": "tmp:p 7", "set": {"label": "204-A", "sits": "Ann"}},
        ]))
        .await;
    let panel = text(&world.get("Panel A").await["ref"]);
    let before = world.get(&panel).await["record"].clone();
    // Not while cables hang on it, unless somebody says what becomes of them.
    let err = world
        .refused(
            "places.apply",
            json!({"ops": [{"op": "gear.remove", "ref": panel}]}),
        )
        .await;
    assert!(err.message.contains("24 cables"), "{}", err.message);
    world
        .write(json!([
            {"op": "gear.retire", "ref": panel, "cables": "take_out"},
            {"op": "gear.remove", "ref": panel},
        ]))
        .await;
    assert_eq!(
        world
            .refused("places.get", json!({"ref": panel}))
            .await
            .code,
        "not_found"
    );
    let step = last_step(&world).await;
    let undone = world.ask("places.undo", json!({"step": step})).await;
    assert_eq!(undone["kept"], json!([]));
    let after = world.get(&panel).await["record"].clone();
    assert_eq!(after["name"], before["name"]);
    assert_eq!(after["ports"], before["ports"]);
    assert_eq!(world.path(&panel).await, "Building B / Closet 2A");
    let port = world.get("Panel A 7").await;
    assert_eq!(
        (&port["record"]["label"], &port["record"]["sits"]),
        (&json!("204-A"), &json!("Ann"))
    );
    // Its sockets are taken again.
    let err = world
        .refused(
            "places.apply",
            json!({"ops": [{"op": "cable.connect", "a": "SW-1 7", "b": {"text": "elsewhere"}}]}),
        )
        .await;
    assert!(err.message.contains("SW-1 7"), "{}", err.message);
}

#[tokio::test]
async fn an_old_step_can_no_longer_be_taken_back_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::at(dir.path()).await;
    world.campus().await;
    world
        .write(json!([{"op": "place.save", "ref": "Closet 2A", "number": "2.17"}]))
        .await;
    let step = last_step(&world).await;
    // 730 days, and the three that everything is kept longer that is deleted by age.
    let years = nocturne_app::util::now_ms() - 734 * 86_400_000;
    world
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE places_step SET stored_at = ?1, at = ?1 WHERE id = ?2",
                (years, step.as_i64().unwrap()),
            )
        })
        .unwrap();

    // It is looked for at the start.
    let world = world.restarted(dir.path()).await;
    crate::common::until("what the old step changed is gone", || async {
        world.history(json!({"step": step})).await[0]["can_undo"] == false
    })
    .await;
    let page = world.ask("places.history", json!({"step": step})).await;
    let row = &page["rows"][0];
    assert_eq!(
        row["why_not"],
        "It is older than what is kept to take steps back"
    );
    assert!(
        text(&row["title"]).contains("Closet 2A"),
        "its line stays: {row}"
    );
    let err = world.refused("places.undo", json!({"step": step})).await;
    assert_eq!(err.code, "invalid");
    assert_eq!(
        world.get("Closet 2A").await["record"]["number"],
        "2.17",
        "and what it wrote stands"
    );
}

#[tokio::test]
async fn an_undo_sent_twice_is_done_once_and_answers_the_same() {
    let world = World::new();
    world.campus().await;
    world
        .ask(
            "places.secret.set",
            json!({"ref": "Closet 2A", "text": "1234#"}),
        )
        .await;
    world
        .write(json!([{"op": "place.remove", "ref": "Rack 1"}, {"op": "place.remove", "ref": "Closet 2A"}]))
        .await;
    let sent = json!({"step": last_step(&world).await, "once": "a tap"});
    let first = world.ask("places.undo", sent.clone()).await;
    assert_eq!(
        first["for_good"],
        json!(["“Door code” of Closet 2A"]),
        "a text that was taken away is in no history"
    );
    let mut second = world.ask("places.undo", sent).await;
    assert_eq!(second["again"], true);
    second.as_object_mut().unwrap().remove("again");
    assert_eq!(second, first);
    let list = world.ask("places.list", json!({})).await;
    assert_eq!(
        names(&list["places"]),
        ["Building B", "Closet 2A", "Rack 1", "Building C"]
    );
}

#[tokio::test]
async fn there_is_no_step_nobody_made() {
    let world = World::new();
    let err = world.refused("places.undo", json!({"step": 7})).await;
    assert_eq!(err.code, "not_found");
}

#[tokio::test]
async fn a_part_that_is_not_in_the_step_is_not_taken_back() {
    let world = World::new();
    world.campus().await;
    let number = world
        .write(json!([{"op": "place.save", "ref": "Building B", "number": "7"}]))
        .await;
    let other = world.get("Building C").await["ref"].clone();
    for only in [json!([other]), json!([])] {
        let err = world
            .refused(
                "places.undo",
                json!({"step": number["step"], "only": only, "dry_run": true}),
            )
            .await;
        assert_eq!(err.code, "not_found", "{err}");
        assert!(
            err.message.contains(&format!("in step {}", number["step"])),
            "{err}"
        );
    }
    let own = world.get("Building B").await["ref"].clone();
    world
        .ask(
            "places.undo",
            json!({"step": number["step"], "only": [other, own]}),
        )
        .await;
    assert!(
        world.get("Building B").await["record"]
            .get("number")
            .is_none()
    );
}
