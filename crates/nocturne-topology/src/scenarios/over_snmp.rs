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
