//! Reading tables from net-snmp's own agent, when it is installed.
//!
//! The scripted agents of the other tests answer the way this project's
//! engine writes answers. This one is somebody else's: it packs its pages its
//! own way, ends its tables its own way, and lists the interfaces and the ARP
//! cache of the machine the test runs on, which are compared with what the
//! kernel says of them. A computer is no switch, so its bridge tables are
//! **synthetic**: written by hand here, served by the agent through
//! `override` lines, on the machine's real interface numbers.
//!
//! The agent is a private one on a free loopback port, with a temporary
//! configuration — nothing is read from or written to `/etc/snmp` — and is
//! killed again. Where net-snmp is not installed, or does not start, a test
//! prints a note and passes.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::App;
use crate::testing::snmp::collect;
use crate::testing::{builder, lab};

const COMMUNITY: &str = "nocturne-tables";

/// A private `snmpd`, killed when dropped.
struct Snmpd {
    child: Child,
    port: u16,
    _dir: tempfile::TempDir,
}

impl Drop for Snmpd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn snmpd() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(["/usr/sbin", "/usr/local/sbin", "/usr/bin"].map(PathBuf::from))
        .map(|dir| dir.join("snmpd"))
        .find(|candidate| candidate.is_file())
}

/// Start one that serves `overrides` besides what it knows by itself.
fn start(overrides: &str) -> Option<Snmpd> {
    let Some(program) = snmpd() else {
        eprintln!("net-snmp's snmpd is not installed: skipping this test");
        return None;
    };
    let port = std::net::UdpSocket::bind("127.0.0.1:0")
        .and_then(|socket| socket.local_addr())
        .expect("a free loopback UDP port")
        .port();
    start_at(&program, port, overrides)
}

/// The same on a port of one's choosing. Each has a directory of its own, and
/// with it an SNMPv3 engine of its own.
fn start_at(program: &Path, port: u16, overrides: &str) -> Option<Snmpd> {
    let dir = tempfile::tempdir().expect("a scratch directory");
    let conf = dir.path().join("snmpd.conf");
    std::fs::write(
        &conf,
        format!(
            "rocommunity {COMMUNITY} 127.0.0.1\n\
             agentaddress udp:127.0.0.1:{port}\n\
             sysName nocturne-tables\n\
             {overrides}"
        ),
    )
    .expect("write the configuration");
    let child = Command::new(program)
        // -C -c: this file and nothing else. -f: stay in the foreground so
        // the handle we hold is the agent itself.
        .args(["-C", "-c"])
        .arg(&conf)
        .args(["-f", "-Lo"])
        .env("SNMP_PERSISTENT_DIR", dir.path().join("persist"))
        .env("SNMPCONFPATH", dir.path().join("conf"))
        .env("HOME", dir.path())
        .env("MIBS", "")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    Some(Snmpd {
        child,
        port,
        _dir: dir,
    })
}

/// An application with one device: this agent, and no other way to it. Under
/// the profile of what it is, which leaves its interfaces' names alone.
async fn app_for(agent: &Snmpd) -> (App, String) {
    let app = lab(builder(), &[]).await.app;
    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": "agents", "snmp_version": "v2c", "snmp_community": COMMUNITY}),
        )
        .await
        .unwrap()["id"]
        .clone();
    let id = app
        .rpc(
            "devices.create",
            json!({"name": "LOCALHOST", "address": "127.0.0.1", "profile": "linux",
                   "transport": "none", "credential_id": credential,
                   "monitor": {"enabled": true, "icmp": false, "snmp": true,
                               "interval_s": 60, "snmp_port": agent.port}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    (app, id)
}

/// Collect `kinds` as soon as the agent answers. `None` when it never does:
/// installed, but not able to start here.
async fn collect_when_ready(app: &App, id: &str, kinds: Value) -> Option<Value> {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let device = collect(app, id, kinds.clone()).await;
        if device["error"].is_null() {
            return Some(device);
        }
        if Instant::now() > until {
            eprintln!(
                "snmpd is here but did not answer ({}): skipping this test",
                device["error"]
            );
            return None;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn rows(app: &App, id: &str, kind: &str) -> Vec<Value> {
    let stored = app
        .rpc("collect.get", json!({"id": id, "kind": kind}))
        .await
        .unwrap();
    assert_eq!(stored["source"], "snmp", "{stored}");
    stored["rows"].as_array().unwrap().clone()
}

fn text(row: &Value, field: &str) -> String {
    row[field].as_str().unwrap_or_default().to_string()
}

/// The machine's interfaces as the kernel numbers them.
fn interfaces() -> Vec<(u32, String)> {
    let Ok(entries) = std::fs::read_dir("/sys/class/net") else {
        return Vec::new();
    };
    let mut found: Vec<(u32, String)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let index = std::fs::read_to_string(entry.path().join("ifindex")).ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            Some((index.trim().parse().ok()?, name))
        })
        .collect();
    found.sort();
    found
}

/// The kernel's ARP cache: address, MAC and interface of every entry that is
/// complete.
fn arp_cache() -> BTreeSet<(String, String, String)> {
    std::fs::read_to_string("/proc/net/arp")
        .unwrap_or_default()
        .lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [ip, _, _, mac, _, interface] = fields.as_slice() else {
                return None;
            };
            let complete = *mac != "00:00:00:00:00:00";
            complete.then(|| (ip.to_string(), mac.to_string(), interface.to_string()))
        })
        .collect()
}

/// An SNMPv3 user who may read everything, the way `snmpd.conf` has one.
fn user(passphrase: &str) -> String {
    format!("createUser reader SHA \"{passphrase}\" AES \"{passphrase}\"\nrouser reader priv\n")
}

/// Ask with SNMPv3 from here on.
async fn with_passphrase(app: &App, id: &str, passphrase: &str) {
    let credential = crate::inventory::get(app, id).unwrap().credential_id;
    // A credential is not saved twice in the same millisecond by a person.
    tokio::time::sleep(Duration::from_millis(5)).await;
    app.rpc(
        "credentials.update",
        json!({"id": credential, "snmp_version": "v3", "snmp_user": "reader",
               "snmp_auth_protocol": "sha1", "snmp_auth_password": passphrase,
               "snmp_priv_protocol": "aes128", "snmp_priv_password": passphrase}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn an_edited_snmpv3_passphrase_is_asked_with_from_the_next_read_on() {
    let Some(agent) = start(&user("the right passphrase")) else {
        return;
    };
    let (app, id) = app_for(&agent).await;
    with_passphrase(&app, &id, "the right passphrase").await;
    let Some(device) = collect_when_ready(&app, &id, json!(["facts"])).await else {
        return;
    };
    assert_eq!(device["collected"], json!(["facts"]), "{device}");
    // The session that is open would still be answered, and nobody would
    // find out that what is saved now is wrong.
    with_passphrase(&app, &id, "not the right one").await;
    let device = collect(&app, &id, json!(["facts"])).await;
    assert_eq!(device["collected"], json!([]), "{device}");
    let said = device.to_string();
    assert!(!said.contains("not the right one"), "{said}");
    with_passphrase(&app, &id, "the right passphrase").await;
    let device = collect(&app, &id, json!(["facts"])).await;
    assert_eq!(device["collected"], json!(["facts"]), "{device}");
}

#[tokio::test]
async fn a_replaced_device_is_read_over_snmpv3_although_its_engine_is_another() {
    let Some(agent) = start(&user("the right passphrase")) else {
        return;
    };
    let (app, id) = app_for(&agent).await;
    with_passphrase(&app, &id, "the right passphrase").await;
    if collect_when_ready(&app, &id, json!(["facts"]))
        .await
        .is_none()
    {
        return;
    }
    let port = agent.port;
    drop(agent);
    let device = collect(&app, &id, json!(["facts"])).await;
    assert_eq!(device["collected"], json!([]), "nobody is there: {device}");
    let new = format!("{}sysLocation the new one\n", user("the right passphrase"));
    let program = snmpd().expect("it was there a moment ago");
    let Some(_agent) = start_at(&program, port, &new) else {
        return;
    };
    let Some(device) = collect_when_ready(&app, &id, json!(["facts", "interfaces"])).await else {
        panic!("the agent in its place is not read");
    };
    assert_eq!(
        device["collected"],
        json!(["facts", "interfaces"]),
        "{device}"
    );
}

#[tokio::test]
async fn the_arp_cache_of_this_machine_reads_as_the_kernel_has_it() {
    let before = arp_cache();
    let Some(agent) = start("") else { return };
    let (app, id) = app_for(&agent).await;
    let Some(device) = collect_when_ready(&app, &id, json!(["arp"])).await else {
        return;
    };
    let after = arp_cache();
    assert_eq!(device["collected"], json!(["arp"]), "{device}");
    let read: BTreeSet<(String, String, String)> = rows(&app, &id, "arp")
        .await
        .iter()
        .map(|row| (text(row, "ip"), text(row, "mac"), text(row, "interface")))
        // The kernel lists its IPv6 neighbours elsewhere.
        .filter(|(ip, _, _)| !ip.contains(':'))
        .collect();
    let steady: BTreeSet<_> = before.intersection(&after).cloned().collect();
    if steady.is_empty() {
        eprintln!("this machine's ARP cache is empty: only that nothing else was read is checked");
    }
    assert!(
        steady.is_subset(&read),
        "the kernel had {steady:?} all along, and {read:?} was read"
    );
    let ever: BTreeSet<_> = before.union(&after).cloned().collect();
    assert!(
        read.is_subset(&ever),
        "{read:?} was read, and the kernel had only {ever:?}"
    );
}

/// The objects are those of BRIDGE-MIB and Q-BRIDGE-MIB; the values are made
/// up.
#[tokio::test]
async fn an_address_table_served_by_net_snmp_lands_on_the_machines_interfaces() {
    let Some((index, name)) = interfaces().pop() else {
        eprintln!("this machine lists no interfaces: skipping this test");
        return;
    };
    let mut tables = String::new();
    let mut serve = |oid: String, value: u32| {
        let _ = writeln!(tables, "override 1.3.6.1.2.1.17.{oid} integer {value}");
    };
    // Bridge port 7 is that interface, and database 3 belongs to VLAN 30.
    serve("1.4.1.2.7".into(), index);
    serve("7.1.4.2.1.3.0.30".into(), 3);
    // Two hundred stations, which is more than one answer holds.
    for station in 1..=200 {
        serve(format!("7.1.2.2.1.2.3.0.27.33.170.0.{station}"), 7);
        serve(format!("7.1.2.2.1.3.3.0.27.33.170.0.{station}"), 3);
    }
    // And the switch's own address, which is on none of its ports.
    serve("7.1.2.2.1.2.3.2.17.34.51.68.1".into(), 0);
    serve("7.1.2.2.1.3.3.2.17.34.51.68.1".into(), 4);

    let Some(agent) = start(&tables) else { return };
    let (app, id) = app_for(&agent).await;
    let Some(device) = collect_when_ready(&app, &id, json!(["mac_table"])).await else {
        return;
    };
    if device["problems"][0]["code"] == "unsupported" {
        eprintln!("this snmpd is built without `override`: skipping the assertions of this test");
        return;
    }
    assert_eq!(device["collected"], json!(["mac_table"]), "{device}");
    let read = rows(&app, &id, "mac_table").await;
    let expected: Vec<Value> = (1..=200)
        .map(|station| {
            json!({"vlan": 30, "mac": format!("00:1b:21:aa:00:{station:02x}"),
                   "interface": name, "kind": "dynamic", "bridge": null})
        })
        .collect();
    assert_eq!(read, expected);
}

#[tokio::test]
async fn the_interfaces_of_this_machine_read_as_the_kernel_has_them() {
    let of = |name: &str, file: &str| {
        std::fs::read_to_string(format!("/sys/class/net/{name}/{file}"))
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let received = |name: &str| of(name, "statistics/rx_bytes").parse::<u64>().ok();
    let before: Vec<(String, Option<u64>)> = interfaces()
        .into_iter()
        .map(|(_, name)| (name.clone(), received(&name)))
        .collect();
    let Some(agent) = start("") else { return };
    let (app, id) = app_for(&agent).await;
    let Some(device) = collect_when_ready(&app, &id, json!(["interfaces"])).await else {
        return;
    };
    assert_eq!(device["collected"], json!(["interfaces"]), "{device}");
    let read = rows(&app, &id, "interfaces").await;
    let mut compared = 0;
    for (name, received_before) in before {
        let Some(received_after) = received(&name) else {
            continue; // It is gone: somebody else's, on a machine others use.
        };
        let row = read
            .iter()
            .find(|row| row["name"] == *name)
            .unwrap_or_else(|| panic!("{name} is not in {read:?}"));
        assert_eq!(row["mtu"].to_string(), of(&name, "mtu"), "{name}");
        let mac = of(&name, "address");
        // A card of nobody's making, which the loopback has, is no address.
        let nobodys = mac.is_empty() || mac == "00:00:00:00:00:00";
        assert_eq!(text(row, "mac"), if nobodys { "" } else { &mac }, "{name}");
        let flags = u32::from_str_radix(of(&name, "flags").trim_start_matches("0x"), 16).unwrap();
        assert_eq!(row["admin_up"], json!(flags & 1 == 1), "{name}: {flags:x}");
        match of(&name, "operstate").as_str() {
            "up" => assert_eq!(row["oper_up"], json!(true), "{name}"),
            "down" => assert_eq!(row["oper_up"], json!(false), "{name}"),
            _ => {}
        }
        let octets = row["counters"]["in_octets"].as_u64().unwrap();
        assert!(
            (received_before.unwrap()..=received_after).contains(&octets),
            "{name} had received {received_before:?} octets before, {received_after} after, and {octets} in between"
        );
        compared += 1;
    }
    assert!(compared > 0, "a machine has an interface");

    // What it says are the machine's own addresses are: one can listen on
    // each of them, which one cannot on somebody else's.
    let own: Vec<std::net::IpAddr> = read
        .iter()
        .flat_map(|row| [&row["ipv4"], &row["ipv6"]])
        .flat_map(|addresses| addresses.as_array().unwrap())
        .map(|address| {
            let (address, length) = address.as_str().unwrap().split_once('/').unwrap();
            assert!(length.parse::<u8>().unwrap() > 0);
            address.parse().unwrap()
        })
        .collect();
    for address in &own {
        std::net::UdpSocket::bind((*address, 0)).unwrap_or_else(|err| panic!("{address}: {err}"));
    }
    // And the one it would send from is among them. Nothing is sent for that.
    let out = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| socket.connect("192.0.2.1:9").map(|()| socket))
        .and_then(|socket| socket.local_addr());
    if let Ok(out) = out {
        assert!(own.contains(&out.ip()), "{out} is not among {own:?}");
    }
}

/// The objects are those of BRIDGE-MIB and Q-BRIDGE-MIB; the VLANs are made
/// up.
#[tokio::test]
async fn the_vlans_served_by_net_snmp_are_on_the_machines_interfaces() {
    let mut listed = interfaces().into_iter().rev();
    let (Some((second, trunk)), Some((first, access))) = (listed.next(), listed.next()) else {
        eprintln!("this machine has no two interfaces: skipping this test");
        return;
    };
    let mut tables = String::new();
    let mut serve = |oid: &str, kind: &str, value: &str| {
        let _ = writeln!(tables, "override 1.3.6.1.2.1.17.{oid} {kind} {value}");
    };
    // Bridge ports 7 and 17: the seventh bit, and the seventeenth.
    serve("1.4.1.2.7", "integer", &first.to_string());
    serve("1.4.1.2.17", "integer", &second.to_string());
    for (vlan, name, egress, untagged) in [
        (1, "default", "0x000080", "0x000080"),
        (30, "cameras", "0x020080", "0x02"),
        (40, "gates", "0x000080", "0x00"),
    ] {
        serve(
            &format!("7.1.4.3.1.1.{vlan}"),
            "octet_str",
            &format!("\"{name}\""),
        );
        serve(&format!("7.1.4.3.1.2.{vlan}"), "octet_str", egress);
        serve(&format!("7.1.4.3.1.4.{vlan}"), "octet_str", untagged);
        serve(&format!("7.1.4.3.1.5.{vlan}"), "integer", "1");
    }
    serve("7.1.4.5.1.1.7", "uinteger", "30");
    serve("7.1.4.5.1.1.17", "uinteger", "1");

    let Some(agent) = start(&tables) else { return };
    let (app, id) = app_for(&agent).await;
    let kinds = json!(["interfaces", "vlans"]);
    let Some(device) = collect_when_ready(&app, &id, kinds.clone()).await else {
        return;
    };
    if device["problems"][0]["code"] == "unsupported" {
        eprintln!("this snmpd is built without `override`: skipping the assertions of this test");
        return;
    }
    assert_eq!(device["collected"], kinds, "{device}");
    assert_eq!(
        rows(&app, &id, "vlans").await,
        [
            json!({"id": 1, "name": "default", "status": "active", "interfaces": [trunk]}),
            json!({"id": 30, "name": "cameras", "status": "active", "interfaces": [access, trunk]}),
            json!({"id": 40, "name": "gates", "status": "active", "interfaces": [trunk]}),
        ]
    );
    let ports = rows(&app, &id, "interfaces").await;
    let of = |name: &str| {
        let row = ports.iter().find(|row| row["name"] == *name).unwrap();
        (text(row, "mode"), row["vlan"].as_u64())
    };
    assert_eq!(of(&access), ("access".to_string(), Some(30)));
    assert_eq!(of(&trunk), ("trunk".to_string(), Some(1)));
}

/// The objects are those of LLDP-MIB; who is there is made up.
#[tokio::test]
async fn a_neighbour_served_by_net_snmp_is_on_the_port_the_agent_calls_by_that_name() {
    let Some((_, name)) = interfaces().pop() else {
        eprintln!("this machine lists no interfaces: skipping this test");
        return;
    };
    let mut tables = String::new();
    let mut serve = |oid: &str, kind: &str, value: &str| {
        let _ = writeln!(tables, "override 1.0.8802.1.1.2.1.{oid} {kind} {value}");
    };
    // Port 4096 of the agent's LLDP is that interface; no table but this one
    // knows the number.
    serve("3.7.1.2.4096", "integer", "5");
    serve("3.7.1.3.4096", "octet_str", &format!("\"{name}\""));
    // A camera there: the address of its card, its name, what it is, what it
    // can do and where it is managed.
    serve("4.1.1.4.0.4096.1", "integer", "4");
    serve("4.1.1.5.0.4096.1", "octet_str", "0x3cef8c102030");
    serve("4.1.1.6.0.4096.1", "integer", "3");
    serve("4.1.1.7.0.4096.1", "octet_str", "0x3cef8c102030");
    serve("4.1.1.8.0.4096.1", "octet_str", "\"eth0\"");
    serve("4.1.1.9.0.4096.1", "octet_str", "\"CAM-GATE-3\"");
    serve("4.1.1.10.0.4096.1", "octet_str", "\"IP Camera\"");
    serve("4.1.1.12.0.4096.1", "octet_str", "0x0100");
    serve("4.2.1.3.0.4096.1.1.4.10.20.0.33", "integer", "2");

    let Some(agent) = start(&tables) else { return };
    let (app, id) = app_for(&agent).await;
    let Some(device) = collect_when_ready(&app, &id, json!(["neighbors"])).await else {
        return;
    };
    if device["problems"][0]["code"] == "unsupported" {
        eprintln!("this snmpd is built without `override`: skipping the assertions of this test");
        return;
    }
    assert_eq!(device["collected"], json!(["neighbors"]), "{device}");
    assert_eq!(
        rows(&app, &id, "neighbors").await,
        [json!({
            "local_interface": name, "device": "CAM-GATE-3",
            "chassis": "3c:ef:8c:10:20:30", "remote_interface": "eth0",
            "platform": "IP Camera", "address": "10.20.0.33", "protocol": "lldp",
            "capabilities": "Station Only",
        })]
    );
}

/// The objects are those of POWER-ETHERNET-MIB and VTSS-POE-MIB; the switch
/// they describe is made up.
#[tokio::test]
async fn a_powered_port_served_by_net_snmp_is_one_row_of_the_standard_and_the_makers_table() {
    let wired = |name: &str| {
        std::fs::read_to_string(format!("/sys/class/net/{name}/type"))
            .is_ok_and(|kind| kind.trim() == "1")
    };
    let Some((index, name)) = interfaces().into_iter().rfind(|(_, name)| wired(name)) else {
        eprintln!("this machine has no Ethernet interface: skipping this test");
        return;
    };
    let mut tables = String::new();
    let mut serve = |oid: String, value: i64| {
        let _ = writeln!(tables, "override 1.3.6.1.{oid} integer {value}");
    };
    // The standard table calls it port 97, as the bridge does (a number that
    // no name on this machine ends in): it may give power, does, and to a
    // device of class 3. Its supply has 120 W.
    serve("2.1.17.1.4.1.2.97".into(), i64::from(index));
    serve("2.1.105.1.1.1.3.1.97".into(), 1);
    serve("2.1.105.1.1.1.6.1.97".into(), 3);
    serve("2.1.105.1.1.1.10.1.97".into(), 4);
    serve("2.1.105.1.3.1.1.2.1".into(), 120);
    serve("2.1.105.1.3.1.1.3.1".into(), 1);
    serve("2.1.105.1.3.1.1.4.1".into(), 7);
    // The maker's has the tenths of a watt, by ifIndex.
    serve(format!("4.1.6603.1.43.1.3.1.1.3.{index}"), 3);
    serve(format!("4.1.6603.1.43.1.3.1.1.4.{index}"), 64);

    let Some(agent) = start(&tables) else { return };
    let (app, id) = app_for(&agent).await;
    let kinds = json!(["poe", "poe_budget"]);
    let Some(device) = collect_when_ready(&app, &id, kinds.clone()).await else {
        return;
    };
    if device["problems"][0]["code"] == "unsupported" {
        eprintln!("this snmpd is built without `override`: skipping the assertions of this test");
        return;
    }
    assert_eq!(device["collected"], kinds, "{device}");
    assert_eq!(device["problems"], json!([]));
    assert_eq!(
        rows(&app, &id, "poe").await,
        [json!({
            "interface": name, "enabled": true, "delivering": true, "class": 3,
            "drawn_w": 6.4, "allotted_w": null, "group": "1", "fault": "",
            "row": {"group": 1, "port": 97},
        })]
    );
    assert_eq!(
        rows(&app, &id, "poe_budget").await,
        [json!({
            "group": "1", "capacity_w": 120.0, "allotted_w": null, "drawn_w": 7.0, "state": "on",
        })]
    );
}

/// The kernel's IPv4 routes: where to, by way of what, out of which
/// interface. `/proc` has the addresses as the processor does.
fn kernel_routes() -> BTreeSet<(String, String, String)> {
    let address = |hex: &str| {
        let bits = u32::from_str_radix(hex, 16).unwrap();
        std::net::Ipv4Addr::from(bits.to_ne_bytes())
    };
    std::fs::read_to_string("/proc/net/route")
        .unwrap_or_default()
        .lines()
        .skip(1)
        .filter_map(|line| {
            let cells: Vec<&str> = line.split_whitespace().collect();
            let (to, mask) = (address(cells.get(1)?), address(cells.get(7)?));
            let next_hop = address(cells.get(2)?);
            let length = u32::from(mask).count_ones();
            // Every device has these, and they lead nowhere.
            if to.is_loopback() || to.is_multicast() {
                return None;
            }
            let next_hop = if next_hop.is_unspecified() {
                String::new()
            } else {
                next_hop.to_string()
            };
            Some((format!("{to}/{length}"), next_hop, cells[0].to_string()))
        })
        .collect()
}

#[tokio::test]
async fn the_routes_of_this_machine_read_as_the_kernel_has_them_and_its_name_as_configured() {
    let Some(agent) = start("") else { return };
    let (app, id) = app_for(&agent).await;
    let before = kernel_routes();
    let Some(device) = collect_when_ready(&app, &id, json!(["routes", "facts"])).await else {
        return;
    };
    let after = kernel_routes();
    if before != after || before.is_empty() {
        eprintln!("the routes of this machine are none or changing: nothing to compare");
    } else {
        assert!(
            device["collected"]
                .as_array()
                .unwrap()
                .contains(&json!("routes")),
            "{device}"
        );
        let read: BTreeSet<_> = rows(&app, &id, "routes")
            .await
            .iter()
            .filter(|row| !text(row, "prefix").contains(':'))
            .map(|row| {
                (
                    text(row, "prefix"),
                    text(row, "next_hop"),
                    text(row, "interface"),
                )
            })
            .collect();
        assert_eq!(read, before);
    }

    let facts = rows(&app, &id, "facts").await;
    assert_eq!(text(&facts[0], "hostname"), "nocturne-tables");
    assert_eq!(text(&facts[0], "serial"), "", "a computer's agent has none");
}
