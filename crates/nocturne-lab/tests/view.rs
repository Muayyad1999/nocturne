//! What a screen is told about a lab: which lights are on, what a cable can
//! be put into, how late it is in there, and how many of its nodes are
//! devices.

mod common;

use std::collections::BTreeSet;
use std::time::Duration;

use common::{app, fast_ticks, start_example, until_rpc};
use nocturne_app::{App, collect};
use nocturne_drivers::model::{ArpEntry, Kind, MacEntry};
use serde_json::{Value, json};

async fn create(app: &App, example: &str, name: &str) -> String {
    let lab = app
        .rpc("labs.create", json!({"name": name, "example": example}))
        .await
        .expect("the lab is created");
    lab["id"].as_str().expect("an id").to_string()
}

async fn get(app: &App, id: &str) -> Value {
    app.rpc("labs.get", json!({ "id": id }))
        .await
        .expect("the lab")
}

/// Everything in a view that says something is on: links that are up, lights,
/// rates and interfaces that are up.
fn alive(view: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for link in view["snapshot"]["links"].as_array().unwrap() {
        let quiet = link["up"] == false
            && link["a_light"] == "off"
            && link["b_light"] == "off"
            && link["bps_ab"] == 0
            && link["bps_ba"] == 0;
        if !quiet {
            found.push(format!("link {link}"));
        }
    }
    for node in view["snapshot"]["nodes"].as_array().unwrap() {
        for interface in node["interfaces"].as_array().unwrap() {
            if interface["oper_up"] != false || interface["light"] != "off" {
                found.push(format!("{} {interface}", node["name"]));
            }
        }
    }
    found
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry.as_str().expect("text").to_string())
        .collect()
}

#[tokio::test]
async fn the_lights_of_a_stopped_lab_are_out_and_its_addresses_are_still_known() {
    let app = app();
    let id = create(&app, "demo", "Dark").await;

    let stopped = get(&app, &id).await;
    assert_eq!(stopped["running"], false);
    assert_eq!(stopped["sim_time"], 0);
    assert_eq!(alive(&stopped), Vec::<String>::new(), "nothing is on");
    let nms = stopped["snapshot"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "NMS")
        .expect("the NMS");
    assert_eq!(
        nms["interfaces"][0]["ip"], "10.10.99.100/24",
        "what is configured is known without a light: {nms}"
    );

    let started = app
        .rpc("labs.start", json!({ "id": id }))
        .await
        .expect("the lab starts");
    assert!(
        started["snapshot"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .any(|link| link["up"] == true && link["a_light"] == "green"),
        "a running lab has green lights"
    );

    app.rpc("labs.stop", json!({ "id": id })).await.unwrap();
    assert_eq!(
        alive(&get(&app, &id).await),
        Vec::<String>::new(),
        "the lights go out with the lab"
    );
}

#[tokio::test]
async fn a_cable_is_offered_what_a_cable_can_be_put_into_and_nothing_else() {
    let app = app();
    let id = create(&app, "demo", "Ports").await;
    let view = get(&app, &id).await;

    // DS1 is a layer 3 switch with VLAN interfaces and a loopback, which its
    // list of interfaces holds beside its 28 ports.
    let interfaces: Vec<String> = view["snapshot"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "DS1")
        .expect("DS1")["interfaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|interface| interface["name"].as_str().unwrap().to_string())
        .collect();
    assert!(
        interfaces.iter().any(|name| name.starts_with("Vlan")),
        "{interfaces:?}"
    );
    assert!(
        interfaces.len() > 28,
        "the interfaces are more than the ports"
    );

    let ports = &view["ports"]["DS1"];
    assert_eq!(ports["total"], 28, "{ports}");
    let free = strings(&ports["free"]);
    let links = view["snapshot"]["links"].as_array().unwrap();
    let ds1 = view["snapshot"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "DS1")
        .unwrap()["id"]
        .clone();
    let cabled = links
        .iter()
        .filter(|link| link["a"] == ds1 || link["b"] == ds1)
        .count();
    assert!(cabled > 0);
    assert_eq!(free.len() + cabled, 28, "free and cabled are all of them");
    assert!(
        free.iter()
            .all(|port| port.starts_with("GigabitEthernet")
                || port.starts_with("TenGigabitEthernet")),
        "{free:?}"
    );

    // Each of them really takes a cable: one after the other, to a switch
    // that has as many.
    app.rpc(
        "labs.node.add",
        json!({"lab_id": id, "model": "switch-l3", "name": "OTHER", "x": 0, "y": 0}),
    )
    .await
    .unwrap();
    for port in &free {
        app.rpc(
            "labs.link.add",
            json!({"lab_id": id, "a": {"node": "DS1", "interface": port}, "b": {"node": "OTHER"}}),
        )
        .await
        .unwrap_or_else(|err| panic!("{port} was offered and refused a cable: {}", err.message));
    }
    let full = get(&app, &id).await;
    assert_eq!(full["ports"]["DS1"]["free"], json!([]));
    assert_eq!(full["ports"]["DS1"]["total"], 28);

    // A node that is no device has ports as well; the Internet has four.
    assert_eq!(full["ports"]["Internet"]["total"], 4);
}

#[tokio::test]
async fn a_radio_is_offered_no_wire_and_a_console_port_only_until_it_is_taken() {
    let app = app();
    let lab = app
        .rpc(
            "labs.import",
            json!({"spec": {"name": "Air", "nodes": [
                {"name": "RB1", "model": "radio-bridge"},
                {"name": "RB2", "model": "radio-bridge"},
                {"name": "SW1", "model": "switch"},
                {"name": "PC1", "model": "pc"},
                {"name": "PC2", "model": "pc"},
                {"name": "Printer", "model": "printer"},
            ]}}),
        )
        .await
        .unwrap();
    let id = lab["id"].as_str().unwrap();

    let bridge = &lab["ports"]["RB1"];
    assert_eq!(bridge["total"], 1, "the radio is not a port: {bridge}");
    assert_eq!(bridge["free"], json!(["GigabitEthernet0"]));
    assert_eq!(lab["ports"]["SW1"]["console"], "Console");
    assert_eq!(lab["ports"]["PC1"]["console"], "RS232");
    assert_eq!(
        lab["ports"]["Printer"]["console"],
        Value::Null,
        "a printer has no console port"
    );

    // Left to choose, a wire goes into the wire's port and a radio link into
    // the radio, on the same device.
    let wire = app
        .rpc(
            "labs.link.add",
            json!({"lab_id": id, "a": {"node": "RB1"}, "b": {"node": "SW1"}}),
        )
        .await
        .expect("a wire");
    assert_eq!(wire["a_if"], "GigabitEthernet0");
    let air = app
        .rpc(
            "labs.link.add",
            json!({"lab_id": id, "a": {"node": "RB1"}, "b": {"node": "RB2"},
                   "cable": {"radio": {"path_loss_db": 70.0}}}),
        )
        .await
        .expect("a radio link");
    assert_eq!(
        (air["a_if"].as_str(), air["b_if"].as_str()),
        (Some("Dot11Radio0"), Some("Dot11Radio0"))
    );

    app.rpc(
        "labs.link.add",
        json!({"lab_id": id, "a": {"node": "PC1"}, "b": {"node": "SW1"}, "cable": "console"}),
    )
    .await
    .expect("a console cable");
    let cabled = get(&app, id).await;
    assert_eq!(cabled["ports"]["RB1"]["free"], json!([]));
    assert_eq!(cabled["ports"]["RB2"]["free"], json!(["GigabitEthernet0"]));
    assert_eq!(cabled["ports"]["SW1"]["console"], Value::Null);
    assert_eq!(cabled["ports"]["PC1"]["console"], Value::Null);
    assert_eq!(cabled["ports"]["PC2"]["console"], "RS232");
    // A console cable takes no network port.
    assert_eq!(
        cabled["ports"]["SW1"]["free"].as_array().unwrap().len(),
        cabled["ports"]["SW1"]["total"].as_u64().unwrap() as usize - 1
    );
}

#[tokio::test]
async fn the_clock_of_a_running_lab_moves() {
    let app = app();
    fast_ticks(&app).await;
    // Two switches and hosts that say nothing: once the lab has converged no
    // light and no rate changes, and the clock is all there is to tell.
    let lab = start_example(&app, "basic_switching", "Clock").await;
    let id = lab["id"].as_str().unwrap().to_string();
    let mut events = app.subscribe();

    let mut next = async |within: Duration| -> Option<(i64, Value)> {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            let event = tokio::time::timeout_at(deadline, events.recv())
                .await
                .ok()?
                .expect("the bus is open");
            if event.topic == "labs.tick" && event.payload["lab_id"] == id.as_str() {
                return Some((event.at, event.payload.clone()));
            }
        }
    };
    // Three ticks that bring nothing but the time.
    let mut quiet: Vec<(i64, u64)> = Vec::new();
    while quiet.len() < 3 {
        let (at, tick) = next(Duration::from_secs(30))
            .await
            .expect("a quiet lab goes on saying how late it is");
        if tick.get("links").is_none() {
            quiet.push((at, tick["sim_time"].as_u64().unwrap()));
        }
    }
    for pair in quiet.windows(2) {
        assert!(pair[1].1 > pair[0].1, "the time goes on: {quiet:?}");
        assert!(
            pair[1].0 - pair[0].0 >= 500,
            "it is told about once a second, not at every look: {quiet:?}"
        );
    }
    let view = get(&app, &id).await;
    assert!(
        view["sim_time"].as_u64().unwrap() >= quiet[2].1,
        "the event and the lab agree"
    );

    // Paused, it stands still, and nothing says otherwise.
    app.rpc("labs.speed", json!({"id": id, "speed": 0}))
        .await
        .unwrap();
    // A tick that was under way when the lab was paused still counts.
    let mut stands = get(&app, &id).await["sim_time"].clone();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        assert!(
            tokio::time::Instant::now() < deadline,
            "a paused lab's time never stood still"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        let again = get(&app, &id).await["sim_time"].clone();
        if again == stands {
            break;
        }
        stands = again;
    }
    // One may still be on its way; the clock's next would come each second.
    let mut told = 0;
    while let Some((_, tick)) = next(Duration::from_millis(1_800)).await {
        assert!(
            tick["sim_time"].as_u64() <= stands.as_u64(),
            "a paused lab's time went on: {tick}"
        );
        told += 1;
        assert!(told <= 2, "a paused lab goes on telling the time");
    }
    assert_eq!(get(&app, &id).await["sim_time"], stands);
}

#[tokio::test]
async fn a_list_and_an_example_say_which_nodes_are_devices() {
    let app = app();
    let examples = app.rpc("labs.examples", json!({})).await.unwrap();
    let demo = examples
        .as_array()
        .unwrap()
        .iter()
        .find(|example| example["id"] == "demo")
        .expect("the demo network");
    assert_eq!((&demo["nodes"], &demo["devices"]), (&json!(16), &json!(13)));
    assert_eq!(
        demo["not_devices"],
        json!(["Internet", "Phone1", "Printer1"]),
        "the ones that do not become devices, by name"
    );

    let id = create(&app, "demo", "Counted").await;
    let other = create(&app, "basic_switching", "Beside it").await;
    let rows = app.rpc("labs.list", json!({})).await.unwrap();
    let row = |id: &str| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .cloned()
            .expect("the lab's row")
    };
    assert_eq!(
        (&row(&id)["nodes"], &row(&id)["devices"]),
        (&json!(16), &json!(13))
    );
    // The inventory says the same, and each lab counts its own.
    let devices = app
        .rpc("devices.list", json!({"filter": {"lab": true}}))
        .await
        .unwrap();
    let nodes: BTreeSet<&str> = devices
        .as_array()
        .unwrap()
        .iter()
        .filter(|device| device["lab"]["lab_id"] == id.as_str())
        .map(|device| device["lab"]["node"].as_str().unwrap())
        .collect();
    assert_eq!(nodes.len(), 13, "{nodes:?}");
    for name in ["Internet", "Phone1", "Printer1"] {
        assert!(!nodes.contains(name), "{name} is no device");
    }
    assert_eq!(
        row(&other)["devices"].as_u64().unwrap() as usize,
        devices.as_array().unwrap().len() - 13
    );

    // A device somebody took out of the inventory is not counted.
    let gone = devices
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["lab"]["lab_id"] == other.as_str())
        .unwrap()["id"]
        .clone();
    let before = row(&other)["devices"].as_u64().unwrap();
    app.rpc("devices.delete", json!({"ids": [gone]}))
        .await
        .unwrap();
    until_rpc(
        &app,
        Duration::from_secs(5),
        "the count to follow",
        "labs.list",
        json!({}),
        |rows| {
            rows.as_array().is_some_and(|rows| {
                rows.iter().any(|row| {
                    row["id"] == other.as_str() && row["devices"].as_u64() == Some(before - 1)
                })
            })
        },
    )
    .await;
}

#[tokio::test]
async fn the_demo_network_is_read_once_it_runs_so_that_there_is_something_to_ask() {
    let app = common::builder_with_backups().build();
    fast_ticks(&app).await;
    let lab = app
        .rpc(
            "labs.create",
            json!({"example": "demo", "first_read": true}),
        )
        .await
        .unwrap();
    let rows = app.rpc("labs.list", Value::Null).await.unwrap();
    assert_eq!(rows[0]["example"], "demo");
    app.rpc("labs.start", json!({"id": lab["id"]}))
        .await
        .unwrap();
    until_rpc(
        &app,
        Duration::from_secs(90),
        "the first reading",
        "jobs.list",
        json!({"kind": "labs.first_read"}),
        |jobs| jobs[0]["state"] == "succeeded",
    )
    .await;

    // Where a PC is plugged in follows from two tables: the router's ARP
    // table has its address, a switch's MAC table the port.
    let view = get(&app, lab["id"].as_str().unwrap()).await;
    let pcs: Vec<&Value> = view["snapshot"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["kind"] == "pc" || node["kind"] == "laptop")
        .collect();
    let read = |kind| collect::latest_all(&app, kind).unwrap();
    let arp: Vec<ArpEntry> = read(Kind::Arp).iter().flat_map(|r| r.typed()).collect();
    let macs: Vec<MacEntry> = read(Kind::MacTable)
        .iter()
        .flat_map(|r| r.typed())
        .collect();
    let found: Vec<&str> = pcs
        .iter()
        .filter(|pc| {
            let address = pc["interfaces"][0]["ip"].as_str().unwrap_or_default();
            let address = address.split('/').next().unwrap_or_default();
            arp.iter()
                .find(|entry| entry.ip == address)
                .is_some_and(|entry| macs.iter().any(|row| row.mac == entry.mac))
        })
        .map(|pc| pc["name"].as_str().unwrap())
        .collect();
    assert!(!found.is_empty(), "no PC of the demo network can be found");
}

#[tokio::test]
async fn a_lab_nobody_wants_read_is_left_alone() {
    let app = common::builder_with_backups().build();
    fast_ticks(&app).await;
    let id = create(&app, "basic_switching", "Quiet").await;
    app.rpc("labs.start", json!({ "id": id })).await.unwrap();
    let jobs = app
        .rpc("jobs.list", json!({"kind": "labs.first_read"}))
        .await
        .unwrap();
    assert_eq!(jobs, json!([]));
}
