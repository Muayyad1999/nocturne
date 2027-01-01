//! The list, the search, and what two people write at the same time.

mod common;

use std::time::{Duration, Instant};

use common::*;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

#[tokio::test]
async fn a_camera_is_one_row_from_whichever_way_it_came() {
    let net = net();
    let first = net
        .add(json!({"rows": [
            {"name": "Gate", "address": "192.0.2.14", "maker": "Example Works",
             "serial": "EX-0001", "mac": mac(14)},
        ]}))
        .await;
    let id = first["added"][0]["device_id"].as_str().unwrap();

    // The list of a second program knows it by its serial number, a third by
    // its MAC address, and both call it something else.
    let second = net
        .add(json!({"how": "import", "rows": [
            {"row": 2, "name": "IPC-14", "address": "192.0.2.99", "serial": "ex-0001",
             "maker": "Example", "looks_at": "the north gate"},
            {"row": 3, "name": "IPC-15", "address": "192.0.2.15", "serial": "EX-0002"},
        ]}))
        .await;
    assert_eq!(second["joined"][0]["device_id"], id);
    assert_eq!(second["joined"][0]["by"], "serial");
    assert_eq!(second["added"].as_array().unwrap().len(), 1);
    let third = net
        .add(json!({"rows": [{"name": "North", "mac": "3CEF.8C00.010E", "number": 14}]}))
        .await;
    assert_eq!(third["joined"][0]["by"], "mac");

    let list = net.rpc("cameras.list", json!({})).await;
    assert_eq!(list["total"], 2);
    let row = net.row(id).await;
    // What was empty is filled; what stood there stands.
    assert_eq!(row["name"], "Gate");
    assert_eq!(row["address"], "192.0.2.14");
    assert_eq!(row["looks_at"], "the north gate");
    assert_eq!(row["number"], 14);

    // The same serial number of another maker is another camera.
    let other = net
        .add(json!({"rows": [
            {"name": "Yard", "address": "192.0.2.16", "maker": "Other Co", "serial": "EX-0001"},
        ]}))
        .await;
    assert_eq!(other["added"].as_array().unwrap().len(), 1, "{other:#}");
}

#[tokio::test]
async fn a_claim_never_moves_a_camera_of_the_inventory() {
    let net = net();
    let id = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14", "serial": "EX-0001"}))
        .await;
    let outcome = net
        .add(json!({"how": "import", "rows": [
            {"name": "Front gate", "address": "192.0.2.200", "serial": "EX-0001"},
        ]}))
        .await;
    assert_eq!(
        outcome["joined"][0]["differs"],
        json!([
            {"field": "name", "here": "Gate", "list": "Front gate"},
            {"field": "address", "here": "192.0.2.14", "list": "192.0.2.200"},
        ])
    );
    assert!(
        outcome.get("step").is_none(),
        "nothing was written: {outcome:#}"
    );
    let device = net.rpc("devices.get", json!({"id": id})).await;
    assert_eq!(device["address"], "192.0.2.14");

    // And an address alone joins nothing: it may be the next camera's.
    let outcome = net
        .add(json!({"rows": [{"name": "New one", "address": "192.0.2.14"}]}))
        .await;
    assert_eq!(outcome["joined"], json!([]));
    assert_eq!(outcome["refused"][0]["field"], "address");
    assert_eq!(outcome["refused"][0]["word"], "here");
    assert_eq!(outcome["refused"][0]["device_id"], id);
}

#[tokio::test]
async fn a_camera_without_an_address_is_no_failure() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    let id = net
        .camera(json!({"name": "Stairs", "hangs_on": "SW-B2 port 7"}))
        .await;
    let row = net.row(&id).await;
    assert_eq!(row["word"], "not_asked");
    assert_eq!(row["tone"], "unknown", "no colour of a fault");
    assert!(row.get("address").is_none());
    assert_eq!(row["where"]["switch"]["device_id"], switch);
    assert_eq!(row["where"]["building"]["name"], "Building B");
    // Nobody is woken for what was never asked.
    let device = net.rpc("devices.get", json!({"id": id})).await;
    assert_eq!(device["monitor"]["enabled"], false);
    let one = net.rpc("cameras.get", json!({"device_id": id})).await;
    assert_eq!(one["readings"][0]["word"], "not_asked");
    assert!(one.get("page").is_none(), "no page without an address");

    // It gets one later, and is asked from then on.
    net.save(&id, json!({"address": "192.0.2.14"})).await;
    let device = net.rpc("devices.get", json!({"id": id})).await;
    assert_eq!(device["monitor"]["enabled"], true);
}

#[tokio::test]
async fn an_address_typed_with_a_login_is_kept_without_it() {
    let net = net();
    let id = net
        .camera(json!({
            "name": "Gate",
            "address": "rtsp://viewer:Marked%2Fword1@192.0.2.14:8554/stream/1?channel=1",
        }))
        .await;
    let one = net.rpc("cameras.get", json!({"device_id": id})).await;
    assert_eq!(one["row"]["address"], "192.0.2.14");
    assert_eq!(one["camera"]["ports"]["rtsp"], 8554);
    assert_eq!(
        one["camera"]["streams"]["main"],
        "rtsp://192.0.2.14:8554/stream/1?channel=1"
    );
    let saved = net
        .save(
            &id,
            json!({"address": "http://viewer:Marked%2Fword1@192.0.2.15:81/"}),
        )
        .await;
    assert_eq!(saved["login_left_out"], json!([id]));
    let one = net.rpc("cameras.get", json!({"device_id": id})).await;
    assert_eq!(one["row"]["address"], "192.0.2.15");
    assert_eq!(one["page"]["url"], "http://192.0.2.15:81/");
    let everything = format!(
        "{one}{}{}",
        net.rpc("devices.get", json!({"id": id})).await,
        net.rpc("audit.list", json!({})).await
    );
    assert!(!everything.contains("Marked"), "{everything}");
    assert!(!everything.contains("viewer"), "{everything}");
}

#[tokio::test]
async fn an_undone_edit_leaves_what_others_wrote() {
    let net = net();
    let id = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14", "number": 3}))
        .await;
    let rev = net.row(&id).await["rev"].clone();
    let mine = net
        .rpc(
            "cameras.save",
            json!({"rows": [{"device_id": id, "rev": rev,
                "set": {"name": "North gate", "looks_at": "the gate", "number": 4}}]}),
        )
        .await;
    // Somebody else corrects one of the three.
    net.save(&id, json!({"looks_at": "the barrier"})).await;

    let undone = net.rpc("cameras.undo", json!({"step": mine["step"]})).await;
    let row = net.row(&id).await;
    assert_eq!(row["name"], "Gate");
    assert_eq!(row["number"], 3);
    assert_eq!(row["looks_at"], "the barrier", "the other one's word stays");
    assert_eq!(undone["conflicts"][0]["field"], "looks_at");
    assert_eq!(undone["conflicts"][0]["now"], "the barrier");

    // What was taken back is not taken back twice.
    net.refused("cameras.undo", json!({"step": mine["step"]}))
        .await;
}

#[tokio::test]
async fn two_people_in_one_cell_meet_and_the_other_cells_are_saved() {
    let net = net();
    let id = net.camera(json!({"name": "Gate"})).await;
    let rev = net.row(&id).await["rev"].clone();
    net.save(&id, json!({"looks_at": "the barrier"})).await;
    let saved = net
        .rpc(
            "cameras.save",
            json!({"rows": [{"device_id": id, "rev": rev,
                "set": {"looks_at": "the gate", "number": 9}}]}),
        )
        .await;
    assert_eq!(saved["conflicts"][0]["field"], "looks_at");
    assert_eq!(saved["conflicts"][0]["now"], "the barrier");
    let row = net.row(&id).await;
    assert_eq!(row["looks_at"], "the barrier");
    assert_eq!(row["number"], 9);

    // The same where the other one wrote it on the page of the device.
    let rev = row["rev"].clone();
    tokio::time::sleep(Duration::from_millis(5)).await;
    net.rpc("devices.update", json!({"id": id, "name": "Main gate"}))
        .await;
    let saved = net
        .rpc(
            "cameras.save",
            json!({"rows": [{"device_id": id, "rev": rev, "set": {"name": "Gate 1"}}]}),
        )
        .await;
    assert_eq!(saved["conflicts"][0]["now"], "Main gate");
}

#[tokio::test]
async fn taking_in_a_list_is_taken_back_but_not_what_somebody_worked_on() {
    let net = net();
    let outcome = net
        .add(json!({"rows": [{"name": "One"}, {"name": "Two"}, {"name": "Three"}]}))
        .await;
    let two = outcome["added"][1]["device_id"].as_str().unwrap();
    net.save(two, json!({"looks_at": "the yard"})).await;
    let undone = net
        .rpc("cameras.undo", json!({"step": outcome["step"]}))
        .await;
    assert_eq!(undone["removed"].as_array().unwrap().len(), 2);
    assert_eq!(undone["kept"], json!([two]));
    assert_eq!(net.names(json!({})).await, ["Two"]);
}

/// Forty names in one press, where the new name of one is the old one of the
/// next.
#[tokio::test]
async fn names_and_numbers_change_places_in_one_press() {
    let net = net();
    let a = net.camera(json!({"name": "Gate 1", "number": 1})).await;
    let b = net.camera(json!({"name": "Gate 2", "number": 2})).await;
    let list = net.rpc("cameras.list", json!({"sort": "number"})).await;
    let rev = |at: usize| list["rows"][at]["rev"].clone();
    net.rpc(
        "cameras.save",
        json!({"rows": [
            {"device_id": a, "rev": rev(0), "set": {"name": "Gate 2", "number": 2}},
            {"device_id": b, "rev": rev(1), "set": {"name": "Gate 1", "number": 1}},
        ]}),
    )
    .await;
    assert_eq!(net.row(&a).await["name"], "Gate 2");
    assert_eq!(net.row(&b).await["number"], 1);
    // Two with one number is refused, and whose it is is said.
    let rev = net.row(&a).await["rev"].clone();
    let err = net
        .refused(
            "cameras.save",
            json!({"rows": [{"device_id": a, "rev": rev, "set": {"number": 1}}]}),
        )
        .await;
    assert!(err.message.contains("Gate 1"), "{err:?}");
}

#[tokio::test]
async fn found_by_number_half_a_word_and_the_end_of_a_mac() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    net.add(json!({"rows": [
        {"name": "North gate", "number": 14, "mac": "3c:ef:8c:00:4f:21", "address": "192.0.2.14"},
        {"name": "Yard", "number": 140, "address": "192.0.2.114"},
        {"name": "Stairs", "number": 2, "looks_at": "the door to the north"},
    ]}))
    .await;
    net.learn("3c:ef:8c:00:4f:21", vec![alone(&switch, "7")]);
    let first = async |q: &str| {
        net.names(json!({"q": q, "limit": 6}))
            .await
            .first()
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(first("14").await, "North gate");
    assert_eq!(first("4f21").await, "North gate");
    assert_eq!(
        first("b nrth").await,
        "North gate",
        "its building and its name"
    );
    assert_eq!(first("192.0.2.114").await, "Yard");
    assert_eq!(net.names(json!({"q": "sw-b2"})).await, ["North gate"]);
    assert_eq!(net.names(json!({"q": "nothing like it"})).await, [""; 0]);

    // A list of names, numbers and addresses somebody pastes.
    let list = net
        .rpc(
            "cameras.list",
            json!({"any": ["yard", "3CEF.8C00.4F21", "192.0.2.77", ""]}),
        )
        .await;
    assert_eq!(list["total"], 2);
    assert_eq!(list["fits_nothing"], json!(["192.0.2.77"]));
}

#[tokio::test]
async fn a_list_is_read_page_by_page_and_an_unknown_filter_is_refused() {
    let net = net();
    let rows: Vec<Value> = (1..=25)
        .map(|n| json!({"name": format!("Gate {n}")}))
        .collect();
    net.add(json!({"rows": rows})).await;
    let (mut names, mut cursor) = (Vec::new(), Value::Null);
    loop {
        let page = net
            .rpc(
                "cameras.list",
                json!({"limit": 10, "cursor": cursor, "sort": "name"}),
            )
            .await;
        assert_eq!(page["total"], 25);
        for row in page["rows"].as_array().unwrap() {
            names.push(row["name"].as_str().unwrap().to_string());
        }
        match page.get("next") {
            Some(next) => cursor = next.clone(),
            None => break,
        }
    }
    let wanted: Vec<String> = (1..=25).map(|n| format!("Gate {n}")).collect();
    assert_eq!(names, wanted, "Gate 2 before Gate 10, each of them once");

    for filter in [json!({"lamp": "red"}), json!({"sort": "colour"})] {
        net.refused("cameras.list", filter).await;
    }
}

/// What every open list must be told: of a saved cell and of a building
/// corrected on a switch.
#[tokio::test]
async fn every_open_list_is_told_within_a_second() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    let id = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![alone(&switch, "7")]);
    net.row(&id).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let mut events = net.app.subscribe();
    let told = async |events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>,
                      wanted: &str| {
        let started = Instant::now();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(1), events.recv())
                .await
                .unwrap_or_else(|_| panic!("nobody was told of `{wanted}`"))
                .unwrap();
            if event.topic == "cameras.changed"
                && event.payload["what"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(wanted))
            {
                assert!(started.elapsed() < Duration::from_secs(1));
                return event.payload;
            }
        }
    };
    net.save(&id, json!({"looks_at": "the gate"})).await;
    assert_eq!(told(&mut events, "record").await["device_ids"], json!([id]));
    net.rpc(
        "devices.update",
        json!({"id": switch, "site": "Building C"}),
    )
    .await;
    told(&mut events, "where").await;
    assert_eq!(
        net.row(&id).await["where"]["building"]["name"],
        "Building C"
    );
}

#[tokio::test]
async fn one_camera_shows_who_said_what_and_when() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    nocturne_app::collect::store(
        &net.app,
        &switch,
        nocturne_drivers::model::Kind::Interfaces,
        vec![
            json!({"name": "GigabitEthernet1/0/7", "description": "cam north gate",
                    "oper_up": true, "admin_up": true, "speed_bps": 100_000_000u64}),
        ],
        "test",
    )
    .unwrap();
    let a = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let b = net
        .camera(json!({"name": "Yard", "building": "Building C", "notes": "Ladder needed"}))
        .await;
    net.learn(&mac(14), vec![alone(&switch, "Gi1/0/7")]);
    let one = net.rpc("cameras.get", json!({"device_id": a})).await;
    assert_eq!(one["names"]["port"], "cam north gate");
    assert_eq!(one["after"]["device_id"], b, "the next one on the walk");
    assert!(one.get("before").is_none());
    let port = &one["readings"][2];
    assert_eq!(port["word"], "value");
    assert_eq!(port["from"], "SW-B2 Gi1/0/7");
    assert_eq!(port["value"]["link"], true);
    assert!(port["at"].is_i64());
    // Nobody signed in to it: that is said, and no value stands in its place.
    assert_eq!(one["readings"][1]["word"], "not_asked");
    assert!(one["readings"][1].get("value").is_none());
    let one = net.rpc("cameras.get", json!({"device_id": b})).await;
    assert_eq!(one["device"]["notes"], "Ladder needed");
    assert_eq!(one["before"]["device_id"], a);

    let err = net
        .refused("cameras.get", json!({"device_id": switch}))
        .await;
    assert!(err.message.contains("not a camera"), "{err:?}");
}

/// Numbers from "Speed": a thousand cameras on two hundred switches. The
/// limits are wide of what this machine needs, and far under what anybody
/// waits for.
#[tokio::test]
async fn a_thousand_cameras_are_listed_and_searched_at_once() {
    let net = net();
    let mut switches = Vec::new();
    for n in 0..200 {
        switches.push(
            net.switch(&format!("SW-{n:03}"), &format!("Building {}", n % 20))
                .await,
        );
    }
    let hardware = |n: usize| format!("3c:ef:8c:01:{:02x}:{:02x}", n / 256, n % 256);
    let rows: Vec<Value> = (0..1_000)
        .map(|n| json!({"name": format!("Camera {n}"), "number": n + 1, "mac": hardware(n)}))
        .collect();
    net.add(json!({"rows": rows})).await;
    for n in 0..1_000 {
        net.wires
            .lock()
            .learnt
            .insert(hardware(n), vec![alone(&switches[n % 200], "7")]);
    }
    nocturne_cameras::place::throw_away(&net.app);
    net.rpc("cameras.list", json!({})).await;
    // The best of five: this measures the code and not its neighbours.
    let mut best = [Duration::MAX; 2];
    for _ in 0..5 {
        for (at, params) in [json!({}), json!({"q": "bldng 999"})]
            .into_iter()
            .enumerate()
        {
            let started = Instant::now();
            net.rpc("cameras.list", params).await;
            best[at] = best[at].min(started.elapsed());
        }
    }
    eprintln!("200 rows {:?}, a search {:?}", best[0], best[1]);
    let slower = if cfg!(debug_assertions) { 12 } else { 1 };
    assert!(best[0] < Duration::from_millis(100) * slower, "{best:?}");
    assert!(best[1] < Duration::from_millis(50) * slower, "{best:?}");
}

#[tokio::test]
async fn more_cameras_than_one_inventory_holds_are_refused_in_words() {
    let net = net();
    let rows: Vec<Value> = (0..2_001)
        .map(|n| json!({"name": format!("C{n}")}))
        .collect();
    let err = net.refused("cameras.add", json!({"rows": rows})).await;
    assert!(err.message.contains("2000 cameras"), "{err:?}");
}

/// Monitoring reads the ports of two hundred switches every five minutes: one
/// reading every second and a half. An open page that asked for a thousand
/// cameras after each of them would do nothing else.
#[tokio::test(start_paused = true)]
async fn monitoring_that_reads_ports_all_day_does_not_ask_for_the_list_all_day() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    let mut events = net.app.subscribe();
    let mut told = || {
        let mut told = 0;
        while let Ok(event) = events.try_recv() {
            told += usize::from(event.topic == "cameras.changed");
        }
        told
    };
    let ports = vec![json!({"name": "Gi1/0/7"})];
    for _ in 0..200 {
        net.read(
            &switch,
            nocturne_drivers::model::Kind::Interfaces,
            ports.clone(),
        );
        tokio::time::sleep(Duration::from_millis(1_500)).await;
    }
    tokio::time::sleep(Duration::from_secs(20)).await;
    let times = told();
    assert!((10..=22).contains(&times), "told {times} times in 320 s");

    // A table of addresses is what somebody waits for.
    net.read(&switch, nocturne_drivers::model::Kind::Interfaces, ports);
    net.read(&switch, nocturne_drivers::model::Kind::MacTable, vec![]);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(told(), 1);
}

/// A number beside a building is a filter, and behind it are as many as it
/// says, however somebody writes the building.
#[tokio::test]
async fn a_count_and_the_filter_behind_it_agree_in_every_alphabet() {
    let net = net();
    for (name, building) in [("SW-1", "Süd"), ("SW-2", "SÜD")] {
        net.switch(name, building).await;
    }
    for (name, on) in [("Gate", "SW-1 port 1"), ("Yard", "SW-2 port 1")] {
        net.camera(json!({"name": name, "hangs_on": on, "tags": [if name == "Gate" { "Höfe" } else { "HÖFE" }],
            "maker": if name == "Gate" { "Çam" } else { "çam" }}))
            .await;
    }
    let facets = net.rpc("cameras.list", json!({})).await["facets"].clone();
    for (facet, filter) in [("places", "place"), ("tags", "tag"), ("makers", "maker")] {
        let count = &facets[facet][0];
        assert_eq!(count["count"], 2, "{facet}: {facets:#}");
        let mut params = json!({});
        params[filter] = count["value"].clone();
        assert_eq!(net.rpc("cameras.list", params).await["total"], 2, "{facet}");
    }
}

#[tokio::test]
async fn a_wrong_order_is_refused_before_there_is_a_camera() {
    let err = net()
        .refused("cameras.list", json!({"sort": "colour"}))
        .await;
    assert!(err.message.contains("not by `colour`"), "{err:?}");
}
