//! The program is ended in the middle of a step: a power cut, a computer that
//! goes to sleep for an update. What was written so far is in the inventory,
//! and the step has no record. At the next start nothing of it is left.
//!
//! The moment is made by hand: what the step puts down before it begins, and
//! the first of the writes it would have done.

mod common;

use common::*;
use nocturne_app::{AppConfig, inventory};
use nocturne_cameras::db::{self, Step};
use nocturne_cameras::save::whole::Before;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The same folder, opened by the next start.
async fn started_again(net: Net, folder: &std::path::Path) -> Net {
    net.app.shutdown();
    drop(net);
    // Tasks that were stopped let go of the folder a moment later.
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let opened = std::panic::catch_unwind(|| net_in(AppConfig::at(folder)));
        if let Ok(net) = opened {
            return net;
        }
    }
    panic!("the folder is still held");
}

async fn audited(net: &Net, words: &str) -> bool {
    let trail = net.rpc("audit.list", json!({"limit": 200})).await;
    trail.to_string().contains(words)
}

#[tokio::test]
async fn names_changed_by_half_a_step_are_changed_back_at_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    let gate = net.camera(json!({"name": "Gate"})).await;
    let yard = net.camera(json!({"name": "Yard"})).await;
    // The two are changing names with each other, and one has stepped aside.
    let devices = [&gate, &yard].map(|id| inventory::get(&net.app, id).unwrap());
    let before = Before {
        devices: devices.to_vec(),
        ..Before::default()
    };
    db::begin(&net.app, "step", &before).unwrap();
    for (id, name) in [(&gate, "Gate (aside)"), (&yard, "Gate")] {
        net.rpc("devices.update", json!({"id": id, "name": name}))
            .await;
    }

    let net = started_again(net, folder.path()).await;
    assert_eq!(net.row(&gate).await["name"], "Gate");
    assert_eq!(net.row(&yard).await["name"], "Yard");
    assert!(audited(&net, "ended in the middle of a step").await);

    // And once only: what is renamed from here on stays so.
    net.save(&gate, json!({"name": "Main gate"})).await;
    let net = started_again(net, folder.path()).await;
    assert_eq!(net.row(&gate).await["name"], "Main gate");
}

#[tokio::test]
async fn half_a_list_is_gone_at_the_next_start_with_its_passwords() {
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    let login = json!({"name": "Cameras out of a list", "username": "v", "password": "x"});
    let create = async |name: &str| {
        net.rpc(
            "devices.create",
            json!({"name": name, "role": "camera", "address": format!("{}.example", name.len())}),
        )
        .await;
    };
    // Here before the list, and called like a row of it.
    create("Yard").await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let before = Before {
        at: nocturne_app::util::now_ms(),
        makes: vec!["Gate".into(), "Roof".into(), "Yard".into()],
        logins: vec!["Cameras out of a list".into()],
        ..Before::default()
    };
    db::begin(&net.app, "step", &before).unwrap();
    net.rpc("credentials.create", login).await;
    create("Gate").await;
    create("Made by somebody").await;

    let net = started_again(net, folder.path()).await;
    let mut names = net.names(json!({})).await;
    names.sort();
    assert_eq!(names, ["Made by somebody", "Yard"]);
    assert_eq!(net.rpc("credentials.list", json!({})).await, json!([]));
}

/// What was filled in is back, and the cameras that came with it are not gone
/// yet. Nobody can press *Undo* a second time.
#[tokio::test]
async fn an_undo_that_was_cut_off_is_carried_to_its_end() {
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    let list = net
        .add(json!({"rows": [{"name": "Gate"}, {"name": "Yard"}]}))
        .await;
    net.save(
        list["added"][1]["device_id"].as_str().unwrap(),
        json!({"number": 4}),
    )
    .await;
    let taken_back = Step {
        id: "undo".into(),
        undoes: Some(list["step"].as_str().unwrap().into()),
        ..Step::default()
    };
    db::commit(&net.app, &taken_back, &[], &[]).unwrap();

    let net = started_again(net, folder.path()).await;
    assert_eq!(net.names(json!({})).await, ["Yard"], "somebody wrote in it");
    assert!(db::unfinished(&net.app).unwrap().is_empty());
}

/// The tables of a large network take longer than anybody waits. Ten screens
/// that ask meanwhile wait for one reading, and a program that is closed does
/// not wait for it at all.
#[tokio::test]
async fn a_long_reading_runs_once_and_ends_with_the_program() {
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    net.switch("SW-B2", "Building B").await;
    net.camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    nocturne_cameras::place::throw_away(&net.app);
    net.wires.lock().stuck = true;
    net.wires.lock().asked.clear();
    let ask = || net.rpc("cameras.list", json!({}));
    let (one, two, three) = tokio::join!(ask(), ask(), ask());
    for list in [one, two, three] {
        assert_eq!(list["reading"]["asking"], true, "{list:#}");
        assert_eq!(list["total"], 1);
    }
    assert_eq!(net.wires.lock().asked, ["stuck"]);

    let net = started_again(net, folder.path()).await;
    assert_eq!(net.names(json!({})).await, ["Gate"]);
}

/// Nothing is left lying there by a step that was done or refused.
#[tokio::test]
async fn a_step_that_ended_leaves_nothing_to_put_back() {
    let net = net();
    let list = net
        .add(json!({"boxes": [{"name": "ATTIC"}], "rows": [{"name": "Gate"}]}))
        .await;
    let gate = list["added"][0]["device_id"].as_str().unwrap().to_string();
    let saved = net.save(&gate, json!({"name": "Main gate"})).await;
    let again = json!({"rows": [{"name": "Main gate"}]});
    assert!(net.add(again).await.get("step").is_none(), "it is here");
    let taken: Value = json!({"device_id": gate, "set": {"number": "fourteen"}});
    net.refused("cameras.save", json!({"rows": [taken]})).await;
    for step in [&saved["step"], &list["step"]] {
        net.rpc("cameras.undo", json!({"step": step})).await;
    }
    assert!(db::unfinished(&net.app).unwrap().is_empty());
}

/// One thing that cannot be put back neither keeps the others from it nor is
/// tried again at every start, over whatever people have written since.
#[tokio::test]
async fn what_cannot_be_put_back_does_not_keep_the_rest_from_it() {
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    let yard = net.camera(json!({"name": "Yard"})).await;
    let before = Before {
        at: nocturne_app::util::now_ms(),
        devices: vec![inventory::get(&net.app, &yard).unwrap()],
        makes: vec!["Gate".into()],
        logins: vec!["Cameras out of a list".into()],
    };
    let other = net.camera(json!({"name": "Roof"})).await;
    let of_roof = Before {
        devices: vec![inventory::get(&net.app, &other).unwrap()],
        ..Before::default()
    };
    db::begin(&net.app, "a", &before).unwrap();
    db::begin(&net.app, "b", &of_roof).unwrap();
    net.rpc(
        "credentials.create",
        json!({"name": "Cameras out of a list", "username": "v", "password": "x"}),
    )
    .await;
    // Something else is reached through what the list added: it cannot go.
    let gate = net
        .rpc(
            "devices.create",
            json!({"name": "Gate", "role": "camera", "address": "192.0.2.14"}),
        )
        .await;
    net.rpc(
        "devices.create",
        json!({"name": "Behind", "address": "192.0.2.15", "jump_device_id": gate["id"]}),
    )
    .await;
    for id in [&yard, &other] {
        net.rpc(
            "devices.update",
            json!({"id": id, "name": format!("Half {id}")}),
        )
        .await;
    }

    let net = started_again(net, folder.path()).await;
    assert_eq!(net.row(&yard).await["name"], "Yard");
    assert_eq!(net.row(&other).await["name"], "Roof");
    assert_eq!(net.rpc("credentials.list", json!({})).await, json!([]));
    assert!(db::unfinished(&net.app).unwrap().is_empty());
}
