//! `locate.host` in a network whose switches are known by SNMP alone.
//!
//! The switches are agents on loopback sockets, and every table they serve is
//! written by hand. Everything goes the way it goes in the application:
//! `collect.run` asks the agents, and `locate.host` reads what that stored.

use nocturne_app::testing::snmp::{self, Announces, Host, Mib, Network};
use pretty_assertions::assert_eq;

use super::*;

const CAMERA: &str = "3c:ef:8c:10:20:07";
const CAMERA_IP: &str = "10.0.30.7";
const PHONE: &str = "00:1b:21:aa:00:09";
const CORE: &str = "02:00:00:00:01:00";
const GATE: &str = "02:00:00:00:02:00";

/// `LldpSystemCapabilitiesMap`, the first bit first.
const BRIDGE: u8 = 0x20;
const ACCESS_POINT: u8 = 0x10;
const TELEPHONE: u8 = 0x04;
const STATION: u8 = 0x01;

/// A switch of eight ports, `port1` to `port8`, whose first has the ifIndex after
/// `before`. VLAN 30 learns into database 3.
fn switch(name: &str, before: u32) -> Mib {
    let mut mib = Mib::named(name, "Synthetic 8-port switch");
    for port in 1..=8 {
        mib.port(
            before + port,
            &format!("port{port}"),
            &format!("Port {port}"),
        );
    }
    let ports: Vec<(u32, u32)> = (1..=8).map(|port| (port, before + port)).collect();
    mib.bridge(&ports).vlan_database(30, 3);
    mib
}

/// `SW-GATE` with the camera on its seventh port and the core on its eighth.
fn gate(before: u32) -> Mib {
    let mut mib = switch("SW-GATE", before);
    mib.learned(3, CAMERA, 7).learned(3, CORE, 8).neighbour(
        &[0, 8, 1],
        &Announces {
            mac: CORE,
            name: "SW-CORE",
            port: "port1",
            capabilities: BRIDGE,
            ..Announces::default()
        },
    );
    mib
}

/// `SW-CORE`, which has the network's addresses and reaches the camera
/// through the port `SW-GATE` is on.
fn core() -> Mib {
    let mut mib = switch("SW-CORE", 100);
    mib.interface(200, "vlan30", "VLAN 30", 53)
        .arp(200, CAMERA_IP, CAMERA)
        .learned(3, CAMERA, 1)
        .learned(3, GATE, 1)
        .neighbour(
            &[0, 1, 1],
            &Announces {
                mac: GATE,
                name: "SW-GATE",
                port: "port8",
                capabilities: BRIDGE,
                ..Announces::default()
            },
        );
    mib
}

struct Site {
    app: App,
    gate: (String, Host),
    core: (String, Host),
}

impl Site {
    async fn new() -> Site {
        let app = app();
        let network = Network::of(&app);
        let core = (
            snmp::device(&app, "SW-CORE", "10.0.0.1", json!({})).await,
            network.host("10.0.0.1", &core()).await,
        );
        let gate = (
            snmp::device(&app, "SW-GATE", "10.0.0.2", json!({"site": "Gate house"})).await,
            network.host("10.0.0.2", &gate(100)).await,
        );
        Site { app, gate, core }
    }

    /// Ask both switches for everything a host is found by.
    async fn collect(&self) {
        self.collect_with(&[]).await;
    }

    async fn collect_with(&self, more: &[&str]) {
        let kinds = [&["mac_table", "arp", "neighbors"], more].concat();
        for (id, _) in [&self.core, &self.gate] {
            let outcome = snmp::collect(&self.app, id, json!(kinds)).await;
            assert_eq!(outcome["error"], Value::Null, "{outcome}");
        }
    }

    async fn locate(&self, query: &str) -> Value {
        self.app
            .rpc("locate.host", json!({"query": query}))
            .await
            .unwrap()
    }
}

/// The switch, the port and the kind of port of the answer.
fn answer(found: &Value) -> (String, String, String) {
    let best = found["best"].as_u64().expect("a best port") as usize;
    let word = |field: &str| {
        found["locations"][best][field]
            .as_str()
            .unwrap()
            .to_string()
    };
    (word("device"), word("interface"), word("kind"))
}

/// How the answer sees one port of one switch.
fn port<'a>(found: &'a Value, device: &str, interface: &str) -> &'a Value {
    found["locations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|location| location["device"] == device && location["interface"] == interface)
        .unwrap_or_else(|| panic!("{device} {interface}: {found}"))
}

fn said(found: &Value) -> String {
    found["how"].to_string()
}

#[tokio::test]
async fn a_camera_behind_a_switch_known_by_snmp_alone_is_found_on_its_port() {
    let site = Site::new().await;
    site.collect().await;
    for query in [CAMERA_IP, CAMERA] {
        let found = site.locate(query).await;
        assert_eq!(found["mac"], CAMERA, "{found}");
        assert_eq!(found["ip"], CAMERA_IP, "{found}");
        let best = &found["locations"][found["best"].as_u64().unwrap() as usize];
        assert_eq!(
            (
                &best["device_id"],
                &best["interface"],
                &best["vlan"],
                &best["kind"]
            ),
            (
                &json!(site.gate.0),
                &json!("port7"),
                &json!(30),
                &json!("access")
            ),
            "{found}"
        );
        // The core has learnt it too, on the port that leads to its switch.
        let on_core = port(&found, "SW-CORE", "port1");
        assert_eq!(on_core["kind"], "uplink", "{on_core}");
        assert!(
            said(&found).contains("that is the path frames take to reach it"),
            "{}",
            said(&found)
        );
        assert!(!said(&found).contains("best guess"), "{}", said(&found));
    }
}

#[tokio::test]
async fn what_announces_itself_and_leads_nowhere_does_not_make_its_port_an_uplink() {
    let site = Site::new().await;
    for (mac, name, capabilities, expected) in [
        (CAMERA, "IPC", STATION, "access"),
        // A telephone bridges for the computer that is plugged into it.
        (PHONE, "SEP001B21AA0009", BRIDGE | TELEPHONE, "access"),
        (PHONE, "AP-GATE", BRIDGE | ACCESS_POINT, "uplink"),
        (PHONE, "SW-UNKNOWN", BRIDGE, "uplink"),
    ] {
        let mut mib = gate(100);
        mib.learned(3, mac, 5).neighbour(
            &[0, 5, 2],
            &Announces {
                mac,
                name,
                capabilities,
                ..Announces::default()
            },
        );
        site.gate.1.show(&mib);
        site.collect().await;
        let found = site.locate(mac).await;
        let on_five = port(&found, "SW-GATE", "port5");
        assert_eq!(on_five["kind"], expected, "{name}: {on_five}");
    }
}

/// The two switches are joined by two cables that are one, and each hears the
/// other on the cables, not on what they are together.
#[tokio::test]
async fn hosts_learnt_on_an_aggregate_are_behind_the_switch_at_the_end_of_its_ports() {
    let site = Site::new().await;
    let announces = |mac, name, port| Announces {
        mac,
        name,
        port,
        capabilities: BRIDGE,
        ..Announces::default()
    };
    let ports: Vec<(u32, u32)> = (1..=8).map(|port| (port, 100 + port)).collect();
    let with_aggregate = [&ports[..], &[(49, 300)]].concat();
    let mut core = switch("SW-CORE", 100);
    core.aggregate(300, "Trk1", &[101, 102])
        .bridge(&with_aggregate)
        .learned(3, CAMERA, 49)
        .learned(3, GATE, 49)
        .neighbour(&[0, 1, 1], &announces(GATE, "SW-GATE", "port5"))
        .neighbour(&[0, 2, 1], &announces(GATE, "SW-GATE", "port6"));
    let mut gate = switch("SW-GATE", 100);
    gate.aggregate(300, "Trk1", &[105, 106])
        .bridge(&with_aggregate)
        .learned(3, CAMERA, 7)
        .learned(3, CORE, 49)
        .neighbour(&[0, 5, 1], &announces(CORE, "SW-CORE", "port1"))
        .neighbour(&[0, 6, 1], &announces(CORE, "SW-CORE", "port2"));
    site.core.1.show(&core);
    site.gate.1.show(&gate);

    // Without their interfaces there is nothing that says what `Trk1` is.
    site.collect_with(&["interfaces"]).await;
    let found = site.locate(CAMERA).await;
    assert_eq!(
        answer(&found),
        ("SW-GATE".into(), "port7".into(), "access".into())
    );
    let on_core = port(&found, "SW-CORE", "Trk1");
    assert_eq!(on_core["kind"], "uplink", "{on_core}");

    // An aggregate nobody is heard on is still no port of a camera's. In a
    // new site, or what was heard here before would still be known.
    let site = Site::new().await;
    let quiet = |mut mib: Mib| {
        mib.without("1.0.8802.1.1.2");
        mib
    };
    site.core.1.show(&quiet(core));
    site.gate.1.show(&quiet(gate));
    site.collect_with(&["interfaces"]).await;
    let found = site.locate(CAMERA).await;
    assert_eq!(answer(&found).1, "port7");
    let on_core = port(&found, "SW-CORE", "Trk1");
    assert_eq!(on_core["kind"], "trunk", "{on_core}");
}

/// Many a switch in a closet has LLDP switched off as it comes. What tells its
/// uplink from a camera's port is then the VLANs the port carries.
#[tokio::test]
async fn between_switches_that_announce_nothing_the_port_with_several_vlans_is_no_hosts_port() {
    let site = Site::new().await;
    // The camera is the only address either switch has learnt.
    let mut core = switch("SW-CORE", 100);
    core.learned(3, CAMERA, 1)
        .vlan(30, "cameras", &[1], &[])
        .vlan(40, "office", &[1, 2], &[2]);
    let mut gate = switch("SW-GATE", 100);
    gate.learned(3, CAMERA, 7)
        .vlan(30, "cameras", &[7, 8], &[7])
        .vlan(40, "office", &[6, 8], &[6]);
    for port in 1..=8 {
        core.pvid(port, if port == 2 { 40 } else { 1 });
        gate.pvid(port, if port == 7 { 30 } else { 1 });
    }
    site.core.1.show(&core);
    site.gate.1.show(&gate);
    site.collect_with(&["interfaces", "vlans"]).await;
    let found = site.locate(CAMERA).await;
    assert_eq!(
        answer(&found),
        ("SW-GATE".into(), "port7".into(), "access".into())
    );
    let on_core = port(&found, "SW-CORE", "port1");
    assert_eq!(on_core["kind"], "trunk", "{on_core}");
    assert!(!said(&found).contains("best guess"), "{}", said(&found));
}

#[tokio::test]
async fn a_switch_that_numbers_its_interfaces_afresh_moves_nobody() {
    let site = Site::new().await;
    site.collect().await;
    let seventh = (
        "SW-GATE".to_string(),
        "port7".to_string(),
        "access".to_string(),
    );
    assert_eq!(answer(&site.locate(CAMERA).await), seventh);

    // After a restart what was port8's number is port7's.
    let mut mib = gate(101);
    mib.up_for(60);
    site.gate.1.show(&mib);
    // Nothing has been read since: the answer is the one from before.
    assert_eq!(answer(&site.locate(CAMERA).await), seventh);
    site.collect().await;
    assert_eq!(answer(&site.locate(CAMERA).await), seventh);
}

#[tokio::test]
async fn a_table_cut_short_leaves_the_answer_as_it_was_with_its_age() {
    let site = Site::new().await;
    site.collect().await;
    let before = site.locate(CAMERA).await;

    // The next read of the switch breaks off on the way. The camera is not in
    // what came: whoever took it for the whole table would say it is gone.
    let mut mib = switch("SW-GATE", 100);
    for host in 0..200u32 {
        mib.learned(3, &format!("02:00:00:00:10:{host:02x}"), 6);
    }
    mib.learned(3, CAMERA, 7);
    site.gate.1.show(&mib);
    let asked = site.gate.1.line.asked();
    let whole = snmp::collect(&site.app, &site.gate.0, json!(["mac_table"])).await;
    assert_eq!(whole["collected"], json!(["mac_table"]), "{whole}");
    let needed = site.gate.1.line.asked() - asked;
    let good = site.locate(CAMERA).await;
    assert_eq!(answer(&good).1, "port7");

    site.gate.1.line.cut_after(needed - 2);
    let short = snmp::collect(&site.app, &site.gate.0, json!(["mac_table"])).await;
    assert_eq!(short["collected"], json!([]), "{short}");
    let now = site.locate(CAMERA).await;
    assert_eq!(now["locations"], good["locations"], "{now}");
    assert_ne!(now["locations"], before["locations"]);
    let failed = site
        .app
        .rpc("collect.failures", json!({"id": site.gate.0}))
        .await
        .unwrap();
    assert_eq!(failed[0]["kind"], "mac_table", "{failed}");
    let best = &good["locations"][good["best"].as_u64().unwrap() as usize];
    assert_eq!(failed[0]["last_good_at"], best["seen_at"], "{failed}");
}

// ------------------------------------------- the names the devices have

/// A little switch on Linux: its ports are `eth0` to `eth3` and `Port 5`.
fn linux_switch() -> Mib {
    let mut mib = Mib::named("SW-SHED", "Synthetic switch on Linux");
    for port in 1..=4 {
        let name = format!("eth{}", port - 1);
        mib.port(10 + port, &name, &name);
    }
    mib.port(15, "Port 5", "Port 5")
        .bridge(&[(1, 11), (2, 12), (3, 13), (4, 14), (5, 15)])
        .vlan_database(30, 3);
    mib
}

async fn graph(app: &App, more: Value) -> Value {
    let mut params = json!({"layer": "physical"});
    for (key, value) in more.as_object().into_iter().flatten() {
        params[key] = value.clone();
    }
    app.rpc("topology.get", params).await.unwrap()
}

/// `a` and `b` of every link, as `device port`, in the order of the names.
fn cables(graph: &Value) -> Vec<(String, String, String)> {
    let name = |id: &Value| {
        let nodes = graph["nodes"].as_array().unwrap();
        let node = nodes.iter().find(|node| node["id"] == *id);
        node.expect("the node of an end")["name"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let end = |end: &Value| {
        format!(
            "{} {}",
            name(&end["node"]),
            end["interface"].as_str().unwrap_or("?")
        )
    };
    let mut cables: Vec<(String, String, String)> = graph["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| {
            let mut ends = [end(&link["a"]), end(&link["b"])];
            ends.sort();
            let [a, b] = ends;
            (a, b, link["confidence"].as_str().unwrap().to_string())
        })
        .collect();
    cables.sort();
    cables
}

#[tokio::test]
async fn a_port_is_called_what_its_switch_calls_it() {
    let app = app();
    let network = Network::of(&app);
    let shed = snmp::device(&app, "SW-SHED", "10.0.0.3", json!({})).await;
    let mut mib = linux_switch();
    mib.learned(3, CAMERA, 1)
        .learned(3, CORE, 5)
        .address(11, "10.0.30.1/24")
        .arp(11, CAMERA_IP, CAMERA)
        .neighbour(
            &[0, 5, 1],
            &Announces {
                mac: CORE,
                name: "SW-CORE",
                // What a computer under somebody's desk may call its own.
                port: "eth0",
                capabilities: BRIDGE,
                ..Announces::default()
            },
        );
    let _agent = network.host("10.0.0.3", &mib).await;
    let outcome = snmp::collect(&app, &shed, json!([])).await;
    assert_eq!(outcome["error"], Value::Null, "{outcome}");

    let found = app
        .rpc("locate.host", json!({"query": CAMERA}))
        .await
        .unwrap();
    assert_eq!(answer(&found).1, "eth0", "{found}");
    assert!(
        said(&found).contains("SW-SHED eth0 is the answer"),
        "{found}"
    );

    let drawn = graph(&app, json!({"include_endpoints": true})).await;
    let host = drawn["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|link| link["kind"] == "mac")
        .expect("the camera is drawn");
    assert_eq!(host["a"]["interface"], "eth0", "{host}");
    assert!(
        cables(&drawn).contains(&(
            "SW-SHED Port 5".into(),
            "sw-core eth0".into(),
            "one_sided".into()
        )),
        "{:?}",
        cables(&drawn)
    );
    let table = app
        .rpc("topology.neighbors", json!({"device_id": shed}))
        .await
        .unwrap();
    assert_eq!(table["rows"][0]["local_interface"], "Port 5", "{table}");

    // The same in a drawing for somebody who has no Nocturne.
    let file = app
        .rpc("topology.export", json!({"format": "mermaid"}))
        .await
        .unwrap();
    let text = file["text"].as_str().unwrap();
    assert!(text.contains("Port 5") && text.contains("eth0"), "{text}");

    let path = app
        .rpc("topology.path", json!({"from": "SW-SHED", "to": CAMERA_IP}))
        .await
        .unwrap();
    assert!(!path.to_string().contains("Ethernet0"), "{path}");
}

/// SONiC has a management port `eth0` and a front panel port `Ethernet0`.
#[tokio::test]
async fn two_ports_whose_names_are_written_alike_stay_two() {
    let app = app();
    let sonic = device(&app, "LEAF1", "10.0.0.4", "access", "HQ");
    let port = |name: &str| json!({"name": name, "oper_up": true});
    let other = "00:1b:21:aa:00:10";
    store(
        &app,
        &sonic,
        vec![
            (
                Kind::Interfaces,
                vec![port("Ethernet0"), port("eth0"), port("Ethernet4")],
            ),
            (
                Kind::Neighbors,
                vec![neighbor("Ethernet0", "SPINE1", "Ethernet8", "lldp")],
            ),
            (
                Kind::MacTable,
                vec![
                    mac_entry(CAMERA, "eth0", 30),
                    mac_entry(other, "Ethernet0", 30),
                ],
            ),
        ],
    );
    for (mac, name, kind) in [(CAMERA, "eth0", "access"), (other, "Ethernet0", "uplink")] {
        let found = app.rpc("locate.host", json!({"query": mac})).await.unwrap();
        assert_eq!(answer(&found), ("LEAF1".into(), name.into(), kind.into()));
        assert_eq!(found["locations"][0]["macs_on_port"], 1);
    }
}

#[tokio::test]
async fn a_cable_keeps_its_id_when_its_port_gets_another_spelling() {
    let app = app();
    let shed = device(&app, "SW-SHED", "10.0.0.3", "access", "HQ");
    let heard = |name: &str| {
        let rows = vec![neighbor(name, "SW-CORE", "port1", "lldp")];
        store(&app, &shed, vec![(Kind::Neighbors, rows)]);
    };
    // Before its interfaces were read, and after.
    heard("Eth0");
    let called = |drawn: &Value| {
        let link = &drawn["links"][0];
        let end = if link["a"]["node"] == json!(shed) {
            "a"
        } else {
            "b"
        };
        link[end]["interface"].clone()
    };
    let before = graph(&app, json!({})).await;
    assert_eq!(called(&before), "Ethernet0");
    heard("eth0");
    let after = graph(&app, json!({})).await;
    assert_eq!(called(&after), "eth0");
    assert_eq!(before["links"][0]["id"], after["links"][0]["id"]);
}

// ----------------------------------------------- one cable, found once

/// `SW-CORE` is read by its command line and hears a switch that calls itself
/// `Switch`, as every switch of its make does, on a port it only numbers. That
/// switch is read over SNMP, and the owner calls it `SW-GATE`.
#[tokio::test]
async fn a_switch_read_by_line_and_one_read_over_snmp_share_one_cable_with_two_named_ends() {
    let app = app();
    let core = device(&app, "SW-CORE", "10.0.0.1", "core", "HQ");
    let by_line = |cables: &[(&str, &str)]| {
        let rows = cables
            .iter()
            .map(|(local, remote)| {
                let mut row = neighbor(local, "Switch", remote, "lldp");
                row["chassis"] = json!(GATE);
                row
            })
            .collect();
        store(
            &app,
            &core,
            vec![
                (Kind::Neighbors, rows),
                (
                    Kind::Interfaces,
                    vec![
                        json!({"name": "GigabitEthernet1/0/1", "mac": CORE}),
                        json!({"name": "GigabitEthernet1/0/2"}),
                    ],
                ),
                (
                    Kind::MacTable,
                    vec![
                        mac_entry(CAMERA, "Gi1/0/1", 30),
                        mac_entry(GATE, "Gi1/0/1", 30),
                    ],
                ),
            ],
        );
    };
    // Another switch nobody has named, which is why the name proves nothing.
    let shed = device(&app, "SW-SHED", "10.0.0.3", "access", "HQ");
    store(
        &app,
        &shed,
        vec![(Kind::Facts, vec![json!({"hostname": "Switch"})])],
    );

    let network = Network::of(&app);
    let gate = snmp::device(&app, "SW-GATE", "10.0.0.2", json!({})).await;
    let mut mib = Mib::named("Switch", "Synthetic 8-port switch");
    for port in 1..=8u32 {
        mib.port(100 + port, &format!("Port {port}"), &format!("Port {port}"));
        // ifPhysAddress: 02:00:00:00:02:00 and the seven after it. The
        // first is the chassis id this switch has in LLDP.
        let address = format!("\u{2}\0\0\0\u{2}{}", char::from(port as u8 - 1));
        mib.cell("1.3.6.1.2.1.2.2.1.6", &[100 + port], address.as_str());
    }
    let uplink = |port: &'static str| Announces {
        mac: CORE,
        name: "SW-CORE",
        port,
        capabilities: BRIDGE,
        ..Announces::default()
    };
    mib.bridge(&(1..=8).map(|port| (port, 100 + port)).collect::<Vec<_>>())
        .vlan_database(30, 3)
        .learned(3, CAMERA, 7)
        .learned(3, CORE, 8)
        .neighbour(&[0, 8, 1], &uplink("Gi1/0/1"));
    let agent = network.host("10.0.0.2", &mib).await;
    by_line(&[("Gi1/0/1", "8")]);
    let outcome = snmp::collect(&app, &gate, json!([])).await;
    assert_eq!(outcome["error"], Value::Null, "{outcome}");

    let one = (
        "SW-CORE GigabitEthernet1/0/1".to_string(),
        "SW-GATE Port 8".to_string(),
        "confirmed".to_string(),
    );
    let drawn = graph(&app, json!({})).await;
    assert_eq!(cables(&drawn), std::slice::from_ref(&one), "{drawn}");
    let found = app
        .rpc("locate.host", json!({"query": CAMERA}))
        .await
        .unwrap();
    assert_eq!(
        answer(&found),
        ("SW-GATE".into(), "Port 7".into(), "access".into())
    );
    assert_eq!(
        port(&found, "SW-CORE", "GigabitEthernet1/0/1")["kind"],
        "uplink"
    );

    // A second cable, which the one only numbers and the other names: each
    // goes with its own.
    mib.neighbour(&[0, 6, 1], &uplink("Gi1/0/2"));
    agent.show(&mib);
    by_line(&[("Gi1/0/1", "8"), ("Gi1/0/2", "6")]);
    snmp::collect(&app, &gate, json!(["neighbors"])).await;
    let two = (
        "SW-CORE GigabitEthernet1/0/2".to_string(),
        "SW-GATE Port 6".to_string(),
        "confirmed".to_string(),
    );
    assert_eq!(cables(&graph(&app, json!({})).await), [one, two]);

    // Where neither says a name the other has, which goes with which is not
    // known, and nobody is told that it is.
    mib.without("1.0.8802.1.1.2")
        .neighbour(&[0, 8, 1], &uplink("first"))
        .neighbour(&[0, 6, 1], &uplink("second"));
    agent.show(&mib);
    snmp::collect(&app, &gate, json!(["neighbors"])).await;
    for (_, _, confidence) in cables(&graph(&app, json!({})).await) {
        assert_eq!(confidence, "one_sided");
    }
}

/// Two switches built on one kit, which nobody has given a name: what tells
/// them apart is the address of each box. They say it in LLDP and where a
/// serial number belongs, and it is on none of their ports.
#[tokio::test]
async fn switches_of_one_name_are_told_apart_by_the_address_of_the_box() {
    let app = app();
    let network = Network::of(&app);
    let boxes = [
        ("SW-HALL", "10.0.0.11", "02:00:00:00:11:00", 3),
        ("SW-YARD", "10.0.0.12", "02:00:00:00:12:00", 4),
    ];
    let mut core = switch("SW-CORE", 100);
    let mut hosts = Vec::new();
    let mut ids = Vec::new();
    for (name, address, mac, port) in boxes {
        let mut mib = switch("switch", 0);
        let serial = format!("System MAC: {}", mac.replace(':', "-"));
        mib.part(1, 3, 0, ["switch", "", &serial]);
        hosts.push(network.host(address, &mib).await);
        ids.push(snmp::device(&app, name, address, json!({})).await);
        core.neighbour(
            &[0, port, 1],
            &Announces {
                mac,
                name: "switch",
                port: "port8",
                capabilities: BRIDGE,
                ..Announces::default()
            },
        );
    }
    hosts.push(network.host("10.0.0.1", &core).await);
    ids.push(snmp::device(&app, "SW-CORE", "10.0.0.1", json!({})).await);
    for id in &ids {
        let outcome = snmp::collect(&app, id, json!(["facts", "interfaces", "neighbors"])).await;
        assert_eq!(outcome["error"], Value::Null, "{outcome}");
    }
    let drawn = graph(&app, json!({})).await;
    let mut ends: Vec<(String, String)> = cables(&drawn)
        .into_iter()
        .map(|(one, other, _)| (one, other))
        .collect();
    ends.sort();
    let expected = [("port3", "SW-HALL port8"), ("port4", "SW-YARD port8")]
        .map(|(port, other)| (format!("SW-CORE {port}"), other.to_string()));
    assert_eq!(ends, expected, "{drawn}");
    let strangers = drawn["nodes"].as_array().unwrap().iter();
    assert_eq!(
        strangers.filter(|node| node["unmanaged"] == true).count(),
        0
    );
}

/// Every camera of one make calls itself `IPC`.
#[tokio::test]
async fn cameras_of_one_name_are_as_many_as_their_boxes_and_drawn_once_each() {
    let site = Site::new().await;
    let mut mib = gate(100);
    let second = "3c:ef:8c:10:20:08";
    for (port, mac) in [(5, CAMERA), (6, second)] {
        mib.learned(3, mac, port).neighbour(
            &[0, port, 2],
            &Announces {
                mac,
                name: "IPC",
                capabilities: STATION,
                ..Announces::default()
            },
        );
    }
    // One that is heard of twice is still one.
    let server = |mac| Announces {
        mac,
        name: "NVR",
        capabilities: STATION,
        address: "10.0.30.2",
        ..Announces::default()
    };
    mib.neighbour(&[0, 1, 3], &server("3c:ef:8c:10:30:01"))
        .neighbour(&[0, 2, 3], &server("3c:ef:8c:10:30:02"));
    site.gate.1.show(&mib);
    site.collect().await;
    let drawn = graph(&site.app, json!({"include_endpoints": true})).await;
    let mut names: Vec<(&str, &str)> = drawn["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["unmanaged"] == true)
        .map(|node| (node["name"].as_str().unwrap(), node["id"].as_str().unwrap()))
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            ("ipc 10:20:07", "u:3cef8c102007"),
            ("ipc 10:20:08", "u:3cef8c102008"),
            ("nvr", "u:nvr"),
        ]
    );
}

// ------------------------------- what hangs between, and what is not known

#[tokio::test]
async fn a_camera_behind_a_switch_nobody_manages_is_on_the_port_together_with_others() {
    let site = Site::new().await;
    for others in [1u32, 2, 11] {
        let mut mib = gate(100);
        for other in 0..others {
            mib.learned(3, &format!("3c:ef:8c:10:40:{other:02x}"), 7);
        }
        site.gate.1.show(&mib);
        site.collect().await;
        let found = site.locate(CAMERA).await;
        let best = answer(&found);
        assert_eq!((best.0.as_str(), best.1.as_str()), ("SW-GATE", "port7"));
        let how = said(&found);
        let together = format!("on this port together with {others} other MAC address");
        assert!(how.contains(&together), "{how}");
        let there = port(&found, "SW-GATE", "port7");
        assert_eq!(there["together_with"], others, "{found}");
        // On the way there it is not said: that is no place to look.
        let on_core = port(&found, "SW-CORE", "port1");
        assert_eq!(on_core["together_with"], Value::Null, "{found}");
        assert!(how.contains("no table says which"), "{how}");
        // It is the port, however many there are, and there is nothing that
        // somebody could collect to find a better one.
        assert!(how.contains("SW-GATE port7 is the answer"), "{how}");
        assert!(!how.contains("best guess"), "{how}");
        assert!(!how.contains("is not known either"), "{how}");
    }
    // Alone on its port, nothing stands between.
    site.gate.1.show(&gate(100));
    site.collect().await;
    let found = site.locate(CAMERA).await;
    assert!(!said(&found).contains("together"));
    let there = port(&found, "SW-GATE", "port7");
    assert_eq!(there["together_with"], Value::Null, "{found}");
}

#[tokio::test]
async fn of_two_ports_that_fit_equally_well_neither_is_called_the_answer() {
    let app = app();
    let mut ids = Vec::new();
    for (name, address) in [("SW-A", "10.0.0.5"), ("SW-B", "10.0.0.6")] {
        let id = device(&app, name, address, "access", "HQ");
        ids.push(id.clone());
        store(
            &app,
            &id,
            vec![(Kind::MacTable, vec![mac_entry(CAMERA, "port3", 30)])],
        );
    }
    let found = app
        .rpc("locate.host", json!({"query": CAMERA}))
        .await
        .unwrap();
    let how = said(&found);
    assert!(!how.contains("is the answer"), "{how}");
    assert!(how.contains("not the only one it can be"), "{how}");
    assert!(
        how.contains("no table says which of them is nearer"),
        "{how}"
    );
    assert!(!how.contains("that is the path"), "{how}");

    // One with more behind it is the likelier way to the other, and no more.
    store(
        &app,
        &ids[1],
        vec![(
            Kind::MacTable,
            vec![
                mac_entry(CAMERA, "port3", 30),
                mac_entry(PHONE, "port3", 30),
            ],
        )],
    );
    let found = app
        .rpc("locate.host", json!({"query": CAMERA}))
        .await
        .unwrap();
    let how = said(&found);
    assert_eq!(answer(&found).0, "SW-A");
    assert!(how.contains("most likely the way"), "{how}");
    assert!(!how.contains("that is the path"), "{how}");
}
