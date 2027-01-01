//! The cameras in the assembled application: with the real topology that says
//! where an address was learnt, and the real audit trail.
//!
//! `nocturne-cameras` may not link to topology, so its own tests answer
//! `locate.hosts` themselves. Here the two meet: tables as switches list them
//! go in, and the line a person reads comes out.

use std::collections::BTreeSet;
use std::sync::Arc;

use nocturne_ai::provider::scripted::{Scripted, Step};
use nocturne_app::collect;
use nocturne_app::jobs::{self, JobState};
use nocturne_app::model::Device;
use nocturne_suite::{App, AppConfig};
use serde_json::{Value, json};

struct Campus {
    app: App,
}

fn mac(n: usize) -> String {
    format!("3c:ef:8c:00:{:02x}:{:02x}", n / 256, n % 256)
}

impl Campus {
    fn new() -> Campus {
        Campus {
            app: nocturne_suite::start(AppConfig::in_memory()).expect("the application"),
        }
    }

    async fn rpc(&self, method: &str, params: Value) -> Value {
        self.app
            .rpc(method, params.clone())
            .await
            .unwrap_or_else(|err| panic!("{method} {params}: {err:?}"))
    }

    async fn switch(&self, name: &str, address: &str, building: &str) -> String {
        let device: Device = serde_json::from_value(
            self.rpc(
                "devices.create",
                json!({"name": name, "address": address, "profile": "cisco_ios",
                       "site": building, "role": "access", "monitor": {"enabled": false}}),
            )
            .await,
        )
        .expect("a device");
        device.id
    }

    /// What a switch lists of addresses, as `collect` stores it.
    fn learnt(&self, switch: &str, rows: &[(String, &str)]) {
        let rows = rows
            .iter()
            .map(
                |(mac, port)| json!({"vlan": 30, "mac": mac, "interface": port, "kind": "dynamic"}),
            )
            .collect();
        collect::store(
            &self.app,
            switch,
            serde_json::from_value(json!("mac_table")).expect("a kind of table"),
            rows,
            "test",
        )
        .expect("stored");
    }

    async fn add(&self, params: Value) -> Value {
        let started = self.rpc("cameras.add", params).await;
        let job = jobs::wait(&self.app, started["job_id"].as_str().expect("a job"))
            .await
            .expect("it ended");
        assert_eq!(job.state, JobState::Succeeded, "{job:?}");
        job.result.expect("a result")
    }
}

/// Forty cameras out of a list, twelve of them on two managed switches and the
/// others behind small ones nobody can ask. Nobody signs in to any of them.
#[tokio::test]
async fn forty_pasted_cameras_have_the_place_the_real_tables_give_them() {
    let campus = Campus::new();
    let core = campus.switch("SW-CORE", "198.51.100.1", "Building A").await;
    let b2 = campus.switch("SW-B2", "198.51.100.2", "Building B").await;

    // Cameras 1 to 12 have a port of SW-B2 each; 13 to 26 share its port 20;
    // 27 to 38 share port 21; 39 and 40 are in no table.
    let ports: Vec<(String, String)> = (1..=12)
        .map(|n| (mac(n), format!("GigabitEthernet1/0/{n}")))
        .chain((13..=26).map(|n| (mac(n), "GigabitEthernet1/0/20".to_string())))
        .chain((27..=38).map(|n| (mac(n), "GigabitEthernet1/0/21".to_string())))
        .collect();
    let on_b2: Vec<(String, &str)> = ports
        .iter()
        .map(|(mac, port)| (mac.clone(), port.as_str()))
        .collect();
    campus.learnt(&b2, &on_b2);
    // The core learns all of them where SW-B2 hangs, and its router's table
    // says which address is whose.
    let on_core: Vec<(String, &str)> = (1..=38)
        .map(|n| (mac(n), "GigabitEthernet1/0/24"))
        .collect();
    campus.learnt(&core, &on_core);
    collect::store(
        &campus.app,
        &core,
        serde_json::from_value(json!("arp")).expect("a kind of table"),
        (1..=38)
            .map(|n| json!({"ip": format!("192.0.2.{n}"), "mac": mac(n), "interface": "Vlan30"}))
            .collect(),
        "test",
    )
    .expect("stored");
    collect::store(
        &campus.app,
        &core,
        serde_json::from_value(json!("neighbors")).expect("a kind of table"),
        vec![
            json!({"local_interface": "GigabitEthernet1/0/24", "device": "SW-B2",
                    "remote_interface": "GigabitEthernet1/0/24", "address": "198.51.100.2",
                    "protocol": "lldp"}),
        ],
        "test",
    )
    .expect("stored");

    // As somebody copies it out of a spreadsheet: the first twelve without a
    // word on where they hang, the next fourteen on a box the list names.
    let mut text = String::from("No\tName\tIP address\tSwitch\tPort\n");
    for n in 1..=40 {
        let on = match n {
            13..=26 => format!("ATTIC-B\t{}", n - 12),
            _ => "\t".into(),
        };
        text.push_str(&format!("{n}\tCamera {n}\t192.0.2.{n}\t{on}\n"));
    }
    let read = campus
        .rpc("cameras.import.read", json!({"text": text}))
        .await;
    assert_eq!(read["rows"].as_array().expect("rows").len(), 40);
    let outcome = campus
        .add(json!({
            "rows": read["rows"], "how": "import",
            "boxes": [{"name": "ATTIC-B", "building": "Building B", "hangs_on": "SW-B2 Gi1/0/20"}],
        }))
        .await;
    assert_eq!(
        outcome["added"].as_array().expect("rows").len(),
        40,
        "{outcome:#}"
    );

    let list = campus.rpc("cameras.list", json!({"sort": "number"})).await;
    let line = |n: usize| {
        list["rows"][n - 1]["where"]["line"]
            .as_str()
            .expect("a line")
            .to_string()
    };
    assert_eq!(
        line(3),
        "SW-B2 Gi1/0/3, alone there: directly, or through something nobody can read · Building B"
    );
    assert_eq!(
        line(14),
        "ATTIC-B port 2 (list, today) · hangs on SW-B2 Gi1/0/20 · Building B"
    );
    assert_eq!(
        line(30),
        "Behind SW-B2 Gi1/0/21 with 11 others; nobody has named what is there"
    );
    assert!(list["rows"][29]["where"].get("building").is_none());
    assert_eq!(
        line(40),
        "No router that was read lists 192.0.2.40, so its MAC address is not known"
    );
    let groups = list["coverage"]["groups"].as_array().expect("groups");
    let sum: u64 = groups
        .iter()
        .map(|group| group["count"].as_u64().expect("a number"))
        .sum();
    assert_eq!(sum, 40, "{:#}", list["coverage"]);

    // The offer beside the twelve names the box behind port 21, and then all
    // twelve have a building.
    campus
        .add(json!({"boxes": [
            {"name": "ATTIC-C", "building": "Building C", "hangs_on": "SW-B2 Gi1/0/21"},
        ]}))
        .await;
    let attic = campus
        .rpc("cameras.list", json!({"place": "Building C"}))
        .await;
    assert_eq!(attic["total"], 12, "{attic:#}");
    assert_eq!(
        attic["rows"][0]["where"]["line"],
        "On ATTIC-C, port not known · hangs on SW-B2 Gi1/0/21 · Building C"
    );
}

/// What a method of the cameras does to what somebody keeps. One that is in
/// neither list fails the test below.
const READS: [&str; 4] = [
    "cameras.list",
    "cameras.get",
    "cameras.switches",
    "cameras.import.read",
];

#[tokio::test]
async fn every_method_that_changes_something_leaves_a_line() {
    let campus = Campus::new();
    let mut changed: BTreeSet<&str> = BTreeSet::new();
    let trail = async || {
        campus.rpc("audit.list", json!({"limit": 200})).await["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    let left = async |method: &str, before: usize| {
        let entries = trail().await;
        assert!(entries.len() > before, "`{method}` left no line");
        assert!(
            entries
                .iter()
                .any(|entry| entry["source"].as_str() == Some(method)
                    || entry["action"].as_str() == Some(method)),
            "no line is called `{method}`: {entries:#?}"
        );
    };

    let before = trail().await.len();
    let outcome = campus.add(json!({"rows": [{"name": "Gate"}]})).await;
    left("cameras.add", before).await;
    changed.insert("cameras.add");
    let id = outcome["added"][0]["device_id"].clone();

    let rev = campus.rpc("cameras.list", json!({})).await["rows"][0]["rev"].clone();
    let before = trail().await.len();
    let saved = campus
        .rpc(
            "cameras.save",
            json!({"rows": [{"device_id": id, "rev": rev, "set": {"looks_at": "the gate"}}]}),
        )
        .await;
    left("cameras.save", before).await;
    changed.insert("cameras.save");

    let before = trail().await.len();
    campus
        .rpc("cameras.undo", json!({"step": saved["step"]}))
        .await;
    left("cameras.undo", before).await;
    changed.insert("cameras.undo");

    let undecided: Vec<&str> = campus
        .app
        .methods()
        .into_iter()
        .filter(|name| name.starts_with("cameras."))
        .filter(|name| !READS.contains(name) && !changed.contains(name))
        .collect();
    assert!(
        undecided.is_empty(),
        "either it changes nothing and is in READS, or it leaves a line and is called here: \
         {undecided:?}"
    );
}

/// The model is told what a person reads: the place, or why it is not known.
#[tokio::test]
async fn the_assistant_reads_the_real_list_of_cameras() {
    let campus = Campus::new();
    let b2 = campus.switch("SW-B2", "198.51.100.2", "Building B").await;
    campus.learnt(&b2, &[(mac(1), "GigabitEthernet1/0/7")]);
    campus.switch("SW-NEW", "198.51.100.3", "").await;
    let outcome = campus
        .add(json!({"rows": [
            {"name": "Gate", "number": 14, "mac": mac(1), "notes": "Ladder needed"},
            {"name": "Yard", "address": "192.0.2.77"},
        ]}))
        .await;
    let id = outcome["added"][0]["device_id"].as_str().expect("an id");

    let provider = Arc::new(Scripted::new(vec![
        Step::Tools(
            None,
            vec![
                ("look_up_cameras".into(), json!({})),
                ("look_up_cameras".into(), json!({"camera": id})),
            ],
        ),
        Step::text("Gate is on SW-B2."),
    ]));
    nocturne_assistant::providers::use_provider(&campus.app, provider.clone());
    campus
        .rpc(
            "ai.providers.save",
            json!({"name": "Scripted", "kind": "openai", "base_url": "http://127.0.0.1:1/v1",
                   "model": "scripted", "api_key": "sk-test-not-a-real-key", "is_default": true}),
        )
        .await;
    let chat = campus.rpc("ai.chats.create", json!({})).await;
    let mut events = campus.app.subscribe();
    campus
        .rpc(
            "ai.send",
            json!({"chat_id": chat["id"], "text": "where are my cameras?"}),
        )
        .await;
    let ended = async {
        loop {
            let event = events.recv().await.expect("the bus stays open");
            if event.topic == "ai.event" && event.payload["event"]["type"] == "done" {
                break;
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(60), ended)
        .await
        .expect("the turn ends");
    let sent = format!("{:?}", provider.requests().last().expect("a request"));
    for said in [
        "2 camera(s) match",
        "Only 1 of 2 switches were read",
        "SW-B2 Gi1/0/7, alone there",
        "so its MAC address is not known",
        "Ladder needed",
        "nobody has signed in to it",
    ] {
        assert!(
            sent.contains(said),
            "`{said}` never reached the model: {sent}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn measure_me() {
    for flat in [false, true] {
        measure(flat).await;
    }
}

async fn measure(flat: bool) {
    eprintln!("flat {flat}");
    use std::time::Instant;
    let campus = Campus::new();
    let core = campus.switch("CORE", "198.51.100.1", "Building A").await;
    let mut switches = Vec::new();
    for n in 0..200 {
        switches.push(
            campus
                .switch(&format!("SW-{n:03}"), &format!("198.51.{}.{}", 101 + n / 250, 1 + n % 250), &format!("Building {}", n % 20))
                .await,
        );
    }
    let rows: Vec<Value> = (0..1000)
        .map(|n| json!({"name": format!("Camera {n}"), "number": n + 1, "mac": mac(n), "address": format!("10.9.{}.{}", n / 250, 1 + n % 250)}))
        .collect();
    campus.add(json!({"rows": rows})).await;
    let client = |n: usize| format!("3c:ef:8d:{:02x}:{:02x}:{:02x}", n / 65536, (n / 256) % 256, n % 256);
    let ports: Vec<String> = (0..4).map(|n| format!("TenGigabitEthernet1/0/{n}")).collect();
    // Each switch: its 5 cameras, 45 clients, and everything else on the uplink.
    for (at, switch) in switches.iter().enumerate() {
        let mut rows: Vec<Value> = Vec::new();
        for n in 0..1000 {
            if !flat && n % 200 != at { continue; }
            let port = if n % 200 == at { format!("GigabitEthernet1/0/{}", n / 200 + 1) } else { ports[0].clone() };
            rows.push(json!({"vlan": 30, "mac": mac(n), "interface": port, "kind": "dynamic"}));
        }
        for n in 0..if flat { 2000 } else { 100 } {
            rows.push(json!({"vlan": 10, "mac": client(n), "interface": ports[0], "kind": "dynamic"}));
        }
        let ifs: Vec<Value> = (1..=52).map(|n| json!({"name": format!("GigabitEthernet1/0/{n}"), "mac": format!("3c:ef:8e:{:02x}:00:{:02x}", at, n), "oper_up": true, "mode": "access"})).collect();
        for (kind, rows) in [("mac_table", rows), ("interfaces", ifs), ("neighbors", vec![json!({"local_interface": ports[0], "device": "CORE", "remote_interface": format!("Te1/0/{at}"), "protocol": "lldp"})])] {
            collect::store(&campus.app, switch, serde_json::from_value(json!(kind)).unwrap(), rows, "test").unwrap();
        }
    }
    let on_core: Vec<Value> = (0..1000).map(|n| json!({"vlan": 30, "mac": mac(n), "interface": format!("TwentyFiveGigE1/0/{}", n % 200), "kind": "dynamic"})).collect();
    collect::store(&campus.app, &core, serde_json::from_value(json!("mac_table")).unwrap(), on_core, "test").unwrap();
    let arp = (0..1000).map(|n| json!({"ip": format!("10.9.{}.{}", n / 250, 1 + n % 250), "mac": mac(n), "interface": "Vlan30"})).collect();
    collect::store(&campus.app, &core, serde_json::from_value(json!("arp")).unwrap(), arp, "test").unwrap();
    for _ in 0..3 {
        nocturne_suite_throw(&campus.app).await;
        let started = Instant::now();
        let list = campus.rpc("cameras.list", json!({"limit": 200})).await;
        eprintln!("fresh {:?} asking {}", started.elapsed(), list["reading"]["asking"]);
        loop {
            let list = campus.rpc("cameras.list", json!({"limit": 200})).await;
            if list["reading"]["asking"] != true { eprintln!("settled after {:?} {}", started.elapsed(), list["rows"][0]["where"]); break; }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let started = Instant::now();
        campus.rpc("cameras.list", json!({"limit": 200})).await;
        eprintln!("kept {:?}", started.elapsed());
        let queries: Vec<String> = (0..1000).map(mac).collect();
        let started = Instant::now();
        campus.rpc("locate.hosts", json!({"queries": queries})).await;
        eprintln!("locate.hosts 1000 {:?}", started.elapsed());
    }
}

async fn nocturne_suite_throw(app: &App) {
    // As an interface read by monitoring does.
    let id = app.rpc("devices.list", json!({})).await.unwrap()[0]["id"].as_str().unwrap().to_string();
    collect::store(app, &id, serde_json::from_value(json!("interfaces")).unwrap(), vec![json!({"name": "Gi1/0/1"})], "snmp").unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}
