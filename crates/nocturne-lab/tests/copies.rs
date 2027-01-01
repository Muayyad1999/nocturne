//! A copy of a real network is a true one and ready to work with, or says in
//! words what it is not: its VLANs, its login, its first reading and backup,
//! and the tables of device and copy side by side.
//!
//! The real devices of these tests are simulated ones behind an SSH port of
//! this computer: to Nocturne they are devices like any others, reached over
//! the network with a credential.

mod common;

use std::time::Duration;

use common::*;
use nocturne_app::App;
use nocturne_app::collect;
use nocturne_app::jobs::{self, Job, JobState};
use nocturne_drivers::model::{Interface, Kind};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::TryRecvError;

/// A layer-3 switch whose VLANs are where a switch keeps them: in `vlan.dat`
/// and in no line of its configuration.
const SOUTH: &str = "\
hostname SOUTH-CORE
!
username admin privilege 15 secret Winter-2027
enable secret Winter-2027
!
ip routing
!
interface GigabitEthernet1/0/1
 description To NORTH-SW
 switchport mode trunk
!
interface GigabitEthernet1/0/5
 switchport mode access
 switchport access vlan 10
!
interface Vlan10
 ip address 10.10.10.1 255.255.255.0
!
interface Vlan50
 ip address 10.10.50.1 255.255.255.0
!
interface Vlan99
 ip address 10.10.99.1 255.255.255.0
!
ip route 192.0.2.0 255.255.255.0 10.10.99.2
!
line con 0
 login local
!
end
";

const NORTH: &str = "\
hostname NORTH-SW
!
username admin privilege 15 secret Winter-2027
enable secret Winter-2027
!
interface GigabitEthernet1/0/1
 description To SOUTH-CORE
 switchport mode trunk
!
interface Vlan99
 ip address 10.10.99.2 255.255.255.0
!
line con 0
 login local
!
end
";

const VLANS: &str = "vlan 10\n name STAFF\nvlan 50\n name VOICE\nvlan 99\n name MGMT\n";

/// The password of the devices above, and one that is not.
const PASSWORD: &str = "Winter-2027";

/// The running network the real devices are in; the ids of SOUTH-CORE and
/// NORTH-SW, which nobody has read or backed up.
async fn real_switches(app: &App, password: &str) -> (String, String) {
    real_switches_with(app, password, SOUTH, NORTH).await
}

/// The same two with other configurations.
async fn real_switches_with(
    app: &App,
    password: &str,
    south: &str,
    north: &str,
) -> (String, String) {
    let site = app
        .rpc(
            "labs.import",
            json!({"spec": {
                "name": "Site",
                "nodes": [
                    {"name": "SOUTH-CORE", "model": "switch-l3", "x": 0.0, "y": 0.0,
                     "powered": true, "startup_config": south, "vlan_dat": VLANS},
                    {"name": "NORTH-SW", "model": "switch-l3", "x": 300.0, "y": 0.0,
                     "powered": true, "startup_config": north, "vlan_dat": VLANS},
                ],
                "links": [{"a": {"node": "SOUTH-CORE", "interface": "GigabitEthernet1/0/1"},
                           "b": {"node": "NORTH-SW", "interface": "GigabitEthernet1/0/1"}}],
            }}),
        )
        .await
        .expect("the site");
    app.rpc("labs.start", json!({"id": site["id"]}))
        .await
        .expect("the site runs");
    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": "Site switches", "username": "admin",
                   "password": password, "enable_secret": password}),
        )
        .await
        .unwrap();
    let mut ids = Vec::new();
    for node in ["SOUTH-CORE", "NORTH-SW"] {
        let open = app
            .rpc(
                "labs.expose",
                json!({"lab_id": site["id"], "node": node, "protocol": "ssh", "port": 0}),
            )
            .await
            .expect("a port");
        let (host, port) = open["address"].as_str().unwrap().rsplit_once(':').unwrap();
        let device = app
            .rpc(
                "devices.create",
                json!({"name": node.to_lowercase(), "address": host,
                       "port": port.parse::<u16>().unwrap(), "transport": "ssh",
                       "profile": "cisco_ios", "credential_id": credential["id"]}),
            )
            .await
            .unwrap();
        ids.push(device["id"].as_str().unwrap().to_string());
    }
    let north = ids.pop().unwrap();
    (ids.pop().unwrap(), north)
}

/// A device nobody can reach, with a configuration in the store and what was
/// read of it once.
async fn unreachable(app: &App, name: &str, config: &str, read: Vec<(Kind, Vec<Value>)>) -> String {
    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": format!("{name} login"), "username": "admin",
                   "password": PASSWORD, "enable_secret": PASSWORD}),
        )
        .await
        .unwrap();
    let device = app
        .rpc(
            "devices.create",
            // Nothing listens on this port, and the refusal comes at once.
            json!({"name": name, "address": "127.0.0.1", "port": 1, "transport": "ssh",
                   "profile": "cisco_ios", "credential_id": credential["id"]}),
        )
        .await
        .unwrap();
    let id = device["id"].as_str().unwrap().to_string();
    collect::store_many(app, &id, read, "cli").unwrap();
    app.store()
        .config_insert(&id, "running", config, "manual", "")
        .unwrap();
    id
}

async fn finished(app: &App, started: &Value) -> Job {
    jobs::wait(app, started["job_id"].as_str().expect("a job"))
        .await
        .unwrap()
}

async fn twin(app: &App, device_ids: &[&str], name: &str) -> Value {
    let started = app
        .rpc("labs.twin", json!({"device_ids": device_ids, "name": name}))
        .await
        .unwrap();
    let job = finished(app, &started).await;
    assert_eq!(job.state, JobState::Succeeded, "{job:#?}");
    assert_eq!((job.done, job.total), (7, 7), "every step was taken");
    job.result.expect("a result")
}

fn node<'a>(result: &'a Value, name: &str) -> &'a Value {
    result["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["node"] == name)
        .unwrap_or_else(|| panic!("{name} in {result:#}"))
}

/// The rows of one table of a copy beside its device: key → (device, copy,
/// state, why).
async fn compared(app: &App, lab_id: &Value, node: &str, command: &str) -> Vec<Value> {
    let comparison = app
        .rpc("labs.node.compare", json!({"lab_id": lab_id, "node": node}))
        .await
        .expect("a comparison");
    comparison["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["command"] == command)
        .unwrap_or_else(|| panic!("{command} in {comparison:#}"))["rows"]
        .as_array()
        .unwrap()
        .clone()
}

fn row<'a>(rows: &'a [Value], key: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("{key} in {rows:#?}"))
}

#[tokio::test]
async fn a_copy_has_the_vlans_of_its_source_and_is_ready_to_work_with() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let (south, north) = real_switches(&app, PASSWORD).await;
    // Nobody has read or backed up either.
    assert!(
        collect::latest(&app, &south, Kind::Vlans)
            .unwrap()
            .is_none()
    );

    let result = twin(&app, &[&south, &north], "Rehearsal").await;
    assert_eq!(result["refused"], json!([]));
    assert_eq!(result["not_started"], Value::Null);
    assert_eq!(result["links"].as_array().unwrap().len(), 1, "{result:#}");

    // Its configuration says nothing of the VLANs, and a copy that took every
    // line of it has them all the same.
    let (_, config) = app
        .store()
        .config_get(
            app.store()
                .config_latest(&south, "running")
                .unwrap()
                .expect("it was backed up on the way")
                .id,
        )
        .unwrap();
    assert!(!config.contains("name STAFF"), "{config}");
    let copied = node(&result, "SOUTH-CORE");
    assert_eq!(copied["rejected"], json!([]), "{copied:#}");
    assert_eq!(copied["accepted"], copied["config_lines"]);
    assert_eq!(copied["missing"], json!([]), "{copied:#}");

    // The proof: the three tables of device and copy, side by side.
    let lab_id = &result["lab_id"];
    let vlans = compared(&app, lab_id, "SOUTH-CORE", "show vlan brief").await;
    for (id, name) in [("10", "STAFF"), ("50", "VOICE"), ("99", "MGMT")] {
        let row = row(&vlans, id);
        assert_eq!(row["state"], "same", "{row}");
        assert_eq!(row["copy"][0], name, "{row}");
    }
    let interfaces = compared(&app, lab_id, "SOUTH-CORE", "show ip interface brief").await;
    for (name, address) in [
        ("Vlan10", "10.10.10.1/24"),
        ("Vlan50", "10.10.50.1/24"),
        ("Vlan99", "10.10.99.1/24"),
    ] {
        let row = row(&interfaces, name);
        assert_eq!(row["copy"], json!([address, "up", "up"]), "{row}");
        assert_eq!(row["state"], "same", "{row}");
    }
    let routes = compared(&app, lab_id, "SOUTH-CORE", "show ip route").await;
    for network in [
        "10.10.10.0/24",
        "10.10.50.0/24",
        "10.10.99.0/24",
        "192.0.2.0/24",
    ] {
        let row = row(&routes, network);
        assert_eq!(row["state"], "same", "{row}");
    }
    let tables = copied["copy"]["tables"].as_array().unwrap();
    assert_eq!(tables.len(), 3, "{tables:#?}");
    for table in tables {
        assert_eq!(table["known"], true, "{table}");
        assert_eq!(table["different"], 0, "{table}");
        assert!(table["same"].as_u64().unwrap() > 0, "{table}");
    }

    // The copy asks for its device's login and is given it, and it has been
    // read and backed up once.
    assert_eq!(copied["copy"]["opened"], Value::Null, "{copied:#}");
    assert_eq!(copied["copy"]["error"], Value::Null, "{copied:#}");
    assert_eq!(copied["copy"]["not_backed_up"], Value::Null, "{copied:#}");
    let device = app.rpc("devices.get", json!({"id": south})).await.unwrap();
    let copy_id = copied["copy"]["device_id"].as_str().unwrap();
    let copy = app
        .rpc("devices.get", json!({"id": copy_id}))
        .await
        .unwrap();
    assert!(device["credential_id"].is_string());
    assert_eq!(copy["credential_id"], device["credential_id"]);
    assert!(
        collect::latest(&app, copy_id, Kind::Facts)
            .unwrap()
            .is_some()
    );
    assert!(
        app.store()
            .config_latest(copy_id, "running")
            .unwrap()
            .is_some()
    );

    // The lab remembers whose copies its devices are.
    let view = app.rpc("labs.get", json!({"id": lab_id})).await.unwrap();
    assert_eq!(view["running"], true);
    assert_eq!(view["copies"]["SOUTH-CORE"]["device"], "south-core");
    assert_eq!(view["copies"]["SOUTH-CORE"]["device_id"], south.as_str());

    // A copy of the copy is one too, with the same login; and a node keeps
    // what it is a copy of under a new name, and loses it with itself.
    let again = app
        .rpc(
            "labs.duplicate",
            json!({"id": lab_id, "name": "Rehearsal 2"}),
        )
        .await
        .unwrap();
    assert_eq!(again["copies"], view["copies"]);
    let twice = again["devices"]["SOUTH-CORE"].as_str().unwrap();
    let twice = app.rpc("devices.get", json!({"id": twice})).await.unwrap();
    assert_eq!(twice["credential_id"], device["credential_id"]);
    app.rpc(
        "labs.node.update",
        json!({"lab_id": again["id"], "node": "SOUTH-CORE", "name": "CORE"}),
    )
    .await
    .unwrap();
    app.rpc(
        "labs.node.remove",
        json!({"lab_id": again["id"], "node": "NORTH-SW"}),
    )
    .await
    .unwrap();
    let again = app
        .rpc("labs.get", json!({"id": again["id"]}))
        .await
        .unwrap();
    assert_eq!(
        again["copies"],
        json!({"CORE": view["copies"]["SOUTH-CORE"]})
    );
}

#[tokio::test]
async fn a_second_copy_reads_only_what_nobody_has_read() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let (south, _) = real_switches(&app, PASSWORD).await;
    twin(&app, &[&south], "First").await;
    let read = collect::latest(&app, &south, Kind::Interfaces)
        .unwrap()
        .unwrap()
        .collected_at;
    let result = twin(&app, &[&south], "Second").await;
    let copied = node(&result, "SOUTH-CORE");
    assert_eq!(copied["missing"], json!([]), "{copied:#}");
    assert_eq!(copied["read_at"], read, "what is known is not asked again");
}

#[tokio::test]
async fn a_copy_whose_login_does_not_work_is_opened_and_says_so() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    // It was backed up when it had this password; the credential has another.
    let south = unreachable(
        &app,
        "SOUTH-CORE",
        &SOUTH.replace(PASSWORD, "Autumn-2026"),
        vec![
            (
                Kind::Interfaces,
                vec![json!({"name": "GigabitEthernet1/0/5", "mode": "access",
                                          "admin_up": true, "oper_up": true})],
            ),
            (Kind::Neighbors, vec![]),
            (
                Kind::Vlans,
                vec![json!({"id": 10, "name": "STAFF", "status": "active"})],
            ),
        ],
    )
    .await;
    let mut events = app.subscribe();
    let result = twin(&app, &[&south], "Opened").await;
    let copied = node(&result, "SOUTH-CORE");
    // Whoever has the lab open is told that it says so now.
    let mut told = false;
    while let Ok(event) = events.try_recv() {
        told |= event.topic == "labs.changed"
            && event.payload == json!({"lab_id": result["lab_id"], "reason": "updated"});
    }
    assert!(told, "no labs.changed for the copy that was opened");
    let said = copied["copy"]["opened"].as_str().expect("it had to be");
    assert!(!said.is_empty());
    assert!(!said.contains(PASSWORD), "{said}");
    assert_eq!(copied["copy"]["error"], Value::Null, "{copied:#}");
    assert_eq!(copied["copy"]["not_backed_up"], Value::Null, "{copied:#}");
    let view = app
        .rpc("labs.get", json!({"id": result["lab_id"]}))
        .await
        .unwrap();
    assert_eq!(
        view["copies"]["SOUTH-CORE"]["opened"],
        json!(["line con 0", "no login", "privilege level 15"])
    );
    // It stays open over a restart, and nothing of it is unsaved.
    assert_eq!(view["unsaved_nodes"], json!([]));
}

#[tokio::test]
async fn what_a_copy_does_not_have_is_said_with_the_lines_it_took() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let ports = |names: &[&str]| -> Vec<Value> {
        names
            .iter()
            .map(|name| json!({"name": name, "mode": "trunk", "admin_up": true, "oper_up": true}))
            .collect()
    };
    let named = unreachable(
        &app,
        "NAMED",
        "hostname NAMED\nend\n",
        vec![
            (
                Kind::Interfaces,
                ports(&[
                    "GigabitEthernet1/0/1",
                    "GigabitEthernet1/0/1.10",
                    "TwentyFiveGigE1/1/1",
                ]),
            ),
            (Kind::Neighbors, vec![]),
            (
                Kind::Vlans,
                vec![
                    json!({"id": 1, "name": "default", "status": "active"}),
                    json!({"id": 20, "name": "GUESTS", "status": "active"}),
                    json!({"id": 998, "name": "Two words", "status": "active"}),
                    json!({"id": 1002, "name": "fddi-default", "status": "act/unsup"}),
                ],
            ),
        ],
    )
    .await;
    // Its VLANs and its neighbours were never read, and it does not answer.
    let unknown = unreachable(
        &app,
        "UNKNOWN",
        "hostname UNKNOWN\nend\n",
        vec![(Kind::Interfaces, ports(&["GigabitEthernet1/0/1"]))],
    )
    .await;
    let result = twin(&app, &[&named, &unknown], "Gaps").await;

    let copied = node(&result, "NAMED");
    assert_eq!(
        copied["missing"],
        json!([
            "VLAN 998 without its name",
            "the simulated model has no port TwentyFiveGigE1/1/1"
        ]),
        "a sub-interface is no port the model lacks"
    );
    let copied = node(&result, "UNKNOWN");
    let missing: Vec<&str> = copied["missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|said| said.as_str().unwrap())
        .collect();
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(
        missing[0].len() > "its VLANs are not known: ".len()
            && missing[0].starts_with("its VLANs are not known: "),
        "{missing:?}"
    );
    assert!(
        missing[1].starts_with("its cables are not known: "),
        "{missing:?}"
    );
    let vlans = &copied["copy"]["tables"][0];
    assert_eq!(
        (&vlans["command"], &vlans["known"]),
        (&json!("show vlan brief"), &json!(false)),
        "what was never read is not compared: {vlans}"
    );

    // The same words stay with the lab.
    let view = app
        .rpc("labs.get", json!({"id": result["lab_id"]}))
        .await
        .unwrap();
    assert_eq!(
        view["copies"]["NAMED"]["missing"],
        node(&result, "NAMED")["missing"]
    );
}

#[tokio::test]
async fn a_router_has_no_vlans_to_be_missing_and_a_mikrotik_says_that_it_was_not_understood() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let port = |name: &str, ip: &str| json!({"name": name, "admin_up": true, "oper_up": true, "ipv4": [ip]});
    let router = unreachable(
        &app,
        "BRANCH",
        "hostname BRANCH\ninterface GigabitEthernet0/0\n ip address 192.0.2.1 255.255.255.0\n \
         no shutdown\nend\n",
        vec![
            (
                Kind::Interfaces,
                vec![port("GigabitEthernet0/0", "192.0.2.1/24")],
            ),
            (Kind::Neighbors, vec![]),
        ],
    )
    .await;
    // The configuration is what `/export terse` of a Cloud Hosted Router
    // 7.16.2 printed on 1 January 2027, with its address changed.
    let mikrotik = unreachable(
        &app,
        "MikroTik",
        "# 2027-01-01 04:33:49 by RouterOS 7.16.2\n# software id = \n#\n\
         /port set 0 name=serial0\n\
         /ip address add address=192.0.2.2/24 interface=ether1 network=192.0.2.0\n\
         /ip dhcp-client add interface=ether1\n/snmp set enabled=yes\n",
        vec![
            (Kind::Interfaces, vec![port("ether1", "192.0.2.2/24")]),
            (Kind::Neighbors, vec![]),
        ],
    )
    .await;
    app.rpc(
        "devices.update",
        json!({"id": mikrotik, "profile": "mikrotik_routeros"}),
    )
    .await
    .unwrap();
    let result = twin(&app, &[&router, &mikrotik], "Routers").await;

    // The simulated router refuses `show vlan`, and that is no gap.
    let copied = node(&result, "BRANCH");
    assert_eq!(copied["missing"], json!([]));
    assert_eq!(copied["copy"]["problems"], json!([]), "{copied:#}");
    let commands: Vec<&str> = copied["copy"]["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|table| table["command"].as_str().unwrap())
        .collect();
    assert_eq!(commands, ["show ip interface brief", "show ip route"]);

    let copied = node(&result, "MikroTik");
    assert_eq!(
        (&copied["accepted"], &copied["config_lines"]),
        (&json!(0), &json!(4)),
        "a comment is no line of the configuration: {copied:#}"
    );
    assert_eq!(
        copied["missing"],
        json!([
            "its configuration, of which the simulator, speaking Cisco IOS, understands no line",
            "the simulated model has no port ether1"
        ])
    );
}

#[tokio::test]
async fn a_device_that_cannot_be_copied_says_why_in_a_persons_words() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let device = app
        .rpc(
            "devices.create",
            json!({"name": "silent", "address": "127.0.0.1", "port": 1, "transport": "telnet",
                   "profile": "cisco_ios"}),
        )
        .await
        .unwrap();
    let started = app
        .rpc("labs.twin", json!({"device_ids": [device["id"]]}))
        .await
        .unwrap();
    let job = finished(&app, &started).await;
    assert_eq!(job.state, JobState::Failed);
    let error = job.error.unwrap();
    assert!(
        error.starts_with(
            "silent could not be copied: its interfaces were never read, \
             and could not be read now: "
        ),
        "{error}"
    );
    assert!(!error.contains("collect.run"), "{error}");
    // It ended at the step that found out, and the steps after it never began.
    assert_eq!((job.done, job.total), (0, 7));
    assert_eq!(app.rpc("labs.list", Value::Null).await.unwrap(), json!([]));
}

#[tokio::test]
async fn a_lab_that_could_not_start_has_its_copies_read_when_it_does_and_only_once() {
    let app = builder_with_backups().build();
    app.rpc(
        "settings.set",
        json!({"section": "labs", "value": {"tick_ms": 10, "max_running": 1}}),
    )
    .await
    .unwrap();
    let busy = start_example(&app, "basic_switching", "In the way").await;
    let south = unreachable(
        &app,
        "SOUTH-CORE",
        SOUTH,
        vec![
            (
                Kind::Interfaces,
                vec![json!({"name": "GigabitEthernet1/0/5", "mode": "access"})],
            ),
            (Kind::Neighbors, vec![]),
            (Kind::Vlans, vec![]),
        ],
    )
    .await;
    let result = twin(&app, &[&south], "Waiting").await;
    let why = result["not_started"].as_str().expect("the reason");
    assert_eq!(
        why,
        "1 lab runs already, and no more may at once; stop one before starting `Waiting`"
    );
    assert_eq!(node(&result, "SOUTH-CORE")["copy"], Value::Null);

    let id = &result["lab_id"];
    app.rpc("labs.stop", json!({"id": busy["id"]}))
        .await
        .unwrap();
    let started = app.rpc("labs.start", json!({"id": id})).await.unwrap();
    let copy = started["devices"]["SOUTH-CORE"].as_str().unwrap();
    let first_reads = async || {
        let jobs = app
            .rpc("jobs.list", json!({"kind": "labs.first_read"}))
            .await
            .unwrap();
        jobs.as_array().unwrap().clone()
    };
    until_rpc(
        &app,
        Duration::from_secs(30),
        "the first reading",
        "jobs.list",
        json!({"kind": "labs.first_read"}),
        |jobs| jobs[0]["state"] == "succeeded",
    )
    .await;
    let interfaces: Vec<Interface> = collect::latest(&app, copy, Kind::Interfaces)
        .unwrap()
        .expect("it was read")
        .typed();
    assert!(!interfaces.is_empty());
    assert!(
        app.store()
            .config_latest(copy, "running")
            .unwrap()
            .is_some()
    );

    app.rpc("labs.stop", json!({"id": id})).await.unwrap();
    app.rpc("labs.start", json!({"id": id})).await.unwrap();
    assert_eq!(first_reads().await.len(), 1);
}

#[tokio::test]
async fn a_learned_route_is_excused_only_when_its_router_was_not_copied() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    // NORTH-SW tells SOUTH-CORE of its own VLAN 50.
    let ospf = "router ospf 1\n network 10.10.0.0 0.0.255.255 area 0\n!\nline con 0";
    let south = SOUTH
        .replace(
            "interface Vlan50\n ip address 10.10.50.1 255.255.255.0\n!\n",
            "",
        )
        .replace("line con 0", ospf);
    let north = NORTH
        .replace(
            "line con 0",
            "ip routing\n!\ninterface Vlan50\n ip address 10.10.50.1 255.255.255.0\n!\nline con 0",
        )
        .replace("line con 0", ospf);
    let (south, north) = real_switches_with(&app, PASSWORD, &south, &north).await;
    let learned = "10.10.50.0/24";

    // Alone in the lab it has nobody to learn from, and that is why.
    let alone = twin(&app, &[&south], "Alone").await;
    let routes = compared(&app, &alone["lab_id"], "SOUTH-CORE", "show ip route").await;
    let route = row(&routes, learned);
    assert_eq!(route["device"][0], "ospf", "{route}");
    assert_eq!(route["state"], "explained", "{route}");
    assert_eq!(
        route["why"], "it was learned from 10.10.99.2, and no device in the lab has that address",
        "{route}"
    );
    app.rpc("labs.stop", json!({"id": alone["lab_id"]}))
        .await
        .unwrap();

    // With its neighbour beside it the copy learns the route as well.
    let both = twin(&app, &[&south, &north], "Both").await;
    let lab_id = &both["lab_id"];
    let routes = compared(&app, lab_id, "SOUTH-CORE", "show ip route").await;
    assert_eq!(row(&routes, learned)["state"], "same", "{routes:#?}");

    // And when the two stop talking there, a lab is no excuse for it.
    let config = app
        .rpc(
            "labs.node.config",
            json!({"lab_id": lab_id, "node": "SOUTH-CORE", "kind": "startup", "redact": false}),
        )
        .await
        .unwrap();
    let mute = config["text"]
        .as_str()
        .unwrap()
        .replace(" network 10.10.0.0 0.0.255.255 area 0\n", "");
    app.rpc(
        "labs.node.config_set",
        json!({"lab_id": lab_id, "node": "SOUTH-CORE", "startup": mute}),
    )
    .await
    .unwrap();
    let copy = node(&both, "SOUTH-CORE")["copy"]["device_id"]
        .as_str()
        .unwrap();
    collect::run(&app, copy, &[Kind::Routes]).await.unwrap();
    let routes = compared(&app, lab_id, "SOUTH-CORE", "show ip route").await;
    let route = row(&routes, learned);
    assert_eq!(route["copy"], Value::Null, "{route}");
    assert_eq!(route["state"], "different", "{route}");
}

#[tokio::test]
async fn what_the_job_says_of_its_first_steps_is_what_happened() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let known = unreachable(
        &app,
        "KNOWN",
        "hostname KNOWN\nend\n",
        vec![
            (
                Kind::Interfaces,
                vec![json!({"name": "GigabitEthernet0/0", "admin_up": true, "oper_up": true})],
            ),
            (Kind::Neighbors, vec![]),
        ],
    )
    .await;
    // Read once, without a single interface: that was no reading.
    let hollow = unreachable(
        &app,
        "HOLLOW",
        "hostname HOLLOW\nend\n",
        vec![(Kind::Interfaces, vec![]), (Kind::Neighbors, vec![])],
    )
    .await;
    let log = async |ids: &[&str], name: &str| {
        let started = app
            .rpc("labs.twin", json!({"device_ids": ids, "name": name}))
            .await
            .unwrap();
        let job = finished(&app, &started).await;
        let log: Vec<String> = job.log.iter().map(|line| line.message.clone()).collect();
        (job, log)
    };

    let (job, said) = log(&[&hollow], "Nothing").await;
    assert_eq!(job.state, JobState::Failed);
    assert!(
        said[0].starts_with("HOLLOW could not be read: "),
        "it was asked again: {said:?}"
    );
    assert!(
        !said
            .iter()
            .any(|line| line.starts_with("Read ") || line.contains("backup")),
        "nothing was read or backed up, and nothing says so: {said:?}"
    );

    let (job, said) = log(&[&known], "Known").await;
    assert_eq!(job.state, JobState::Succeeded);
    assert_eq!(
        said[..2],
        [
            "The devices had been read before",
            "The devices had a backup already"
        ]
    );
}

#[tokio::test]
async fn a_first_reading_that_read_nothing_is_done_again_at_the_next_start() {
    let app = builder_with_backups().build();
    app.rpc(
        "settings.set",
        json!({"section": "labs", "value": {"tick_ms": 10, "max_running": 1}}),
    )
    .await
    .unwrap();
    let busy = start_example(&app, "basic_switching", "In the way").await;
    let south = unreachable(
        &app,
        "SOUTH-CORE",
        SOUTH,
        vec![
            (
                Kind::Interfaces,
                vec![json!({"name": "GigabitEthernet1/0/5", "mode": "access"})],
            ),
            (Kind::Neighbors, vec![]),
            (Kind::Vlans, vec![]),
        ],
    )
    .await;
    let result = twin(&app, &[&south], "Waiting").await;
    app.rpc("labs.stop", json!({"id": busy["id"]}))
        .await
        .unwrap();
    let id = &result["lab_id"];
    let power = async |on: bool| {
        app.rpc(
            "labs.node.update",
            json!({"lab_id": id, "node": "SOUTH-CORE", "powered": on}),
        )
        .await
        .unwrap();
    };
    // How each reading ended: one that read no device has failed.
    let reads = async |wanted: [usize; 2]| {
        until_rpc(
            &app,
            Duration::from_secs(60),
            "the reading to end",
            "jobs.list",
            json!({"kind": "labs.first_read"}),
            |jobs| {
                jobs.as_array().is_some_and(|jobs| {
                    let ended = |state: &str| jobs.iter().filter(|job| job["state"] == state);
                    jobs.len() == wanted.iter().sum::<usize>()
                        && ["failed", "succeeded"].map(|state| ended(state).count()) == wanted
                })
            },
        )
        .await;
    };

    // Switched off, it answers nobody.
    power(false).await;
    app.rpc("labs.start", json!({"id": id})).await.unwrap();
    reads([1, 0]).await;
    app.rpc("labs.stop", json!({"id": id})).await.unwrap();

    power(true).await;
    let started = app.rpc("labs.start", json!({"id": id})).await.unwrap();
    reads([1, 1]).await;
    let copy = started["devices"]["SOUTH-CORE"].as_str().unwrap();
    assert!(
        collect::latest(&app, copy, Kind::Interfaces)
            .unwrap()
            .is_some()
    );
    app.rpc("labs.stop", json!({"id": id})).await.unwrap();
    app.rpc("labs.start", json!({"id": id})).await.unwrap();
    reads([1, 1]).await;
}

#[tokio::test]
async fn a_first_reading_that_the_end_of_the_program_cut_off_is_done_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let app = builder_at(dir.path()).build();
        let lab = app
            .rpc(
                "labs.create",
                json!({"example": "demo", "first_read": true}),
            )
            .await
            .unwrap();
        app.rpc("labs.start", json!({"id": lab["id"]}))
            .await
            .unwrap();
        // The reading began with the start; the program is closed at once.
        app.shutdown();
        until_rpc(
            &app,
            Duration::from_secs(30),
            "the reading to be cut off",
            "jobs.list",
            json!({"kind": "labs.first_read"}),
            |jobs| jobs[0]["state"] == "cancelled",
        )
        .await;
        // The background tasks get their turn, so that the data directory is
        // released.
        tokio::time::sleep(Duration::from_millis(100)).await;
        lab["id"].clone()
    };
    let app = builder_at(dir.path()).build();
    app.rpc("labs.start", json!({"id": id})).await.unwrap();
    until_rpc(
        &app,
        Duration::from_secs(90),
        "the first reading",
        "jobs.list",
        json!({"kind": "labs.first_read"}),
        |jobs| jobs[0]["state"] == "succeeded",
    )
    .await;
}

/// Every login of a stopped lab starts it: a reading that went on would bring
/// the lab back under the person who stopped it.
#[tokio::test]
async fn a_lab_that_is_stopped_while_its_devices_are_first_read_stays_stopped() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let lab = app
        .rpc(
            "labs.create",
            json!({"example": "demo", "first_read": true}),
        )
        .await
        .unwrap();
    let id = json!({"id": lab["id"]});
    app.rpc("labs.start", id.clone()).await.unwrap();
    until_rpc(
        &app,
        Duration::from_secs(60),
        "the first device to be read",
        "jobs.list",
        json!({"kind": "labs.first_read"}),
        |jobs| jobs[0]["done"].as_u64() >= Some(1),
    )
    .await;
    app.rpc("labs.stop", id.clone()).await.unwrap();
    stays_stopped(&app, &lab["id"], "labs.first_read").await;

    // It was not finished, and somebody who starts the lab wants it read.
    app.rpc("labs.start", id).await.unwrap();
    until_rpc(
        &app,
        Duration::from_secs(90),
        "the first reading",
        "jobs.list",
        json!({"kind": "labs.first_read"}),
        |jobs| {
            jobs.as_array()
                .is_some_and(|jobs| jobs.len() == 2 && jobs[0]["state"] == "succeeded")
        },
    )
    .await;
}

#[tokio::test]
async fn a_twin_that_is_stopped_while_its_copies_are_read_stays_stopped() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let (south, north) = real_switches(&app, PASSWORD).await;
    app.rpc(
        "labs.twin",
        json!({"device_ids": [south, north], "name": "Rehearsal"}),
    )
    .await
    .unwrap();
    until_rpc(
        &app,
        Duration::from_secs(90),
        "the job to log in to the copies",
        "jobs.list",
        json!({"kind": "labs.twin"}),
        |jobs| jobs[0]["done"].as_u64() >= Some(4),
    )
    .await;
    let labs = app.rpc("labs.list", Value::Null).await.unwrap();
    let lab = labs
        .as_array()
        .unwrap()
        .iter()
        .find(|lab| lab["name"] == "Rehearsal")
        .expect("the lab is in the list");
    app.rpc("labs.stop", json!({"id": lab["id"]}))
        .await
        .unwrap();
    stays_stopped(&app, &lab["id"], "labs.twin").await;
}

/// The job of this kind ends without an answer, and the lab it was reading is
/// not started again by it.
async fn stays_stopped(app: &App, lab: &Value, kind: &str) {
    let jobs = until_rpc(
        app,
        Duration::from_secs(60),
        "the job to end",
        "jobs.list",
        json!({ "kind": kind }),
        |jobs| jobs[0]["state"] != "running",
    )
    .await;
    assert_eq!(jobs[0]["state"], "cancelled", "{}", jobs[0]);
    // A login that was under way would have had its time by then.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let view = app.rpc("labs.get", json!({ "id": lab })).await.unwrap();
    assert_eq!(view["running"], false);
}

/// What `labs.twin.preview` says of these devices: copy, whether it signs in.
async fn foretold(app: &App, device_ids: &[&str]) -> Vec<(String, String, bool)> {
    let answer = app
        .rpc("labs.twin.preview", json!({"device_ids": device_ids}))
        .await
        .unwrap();
    answer
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["device"].as_str().unwrap().to_string(),
                row["copy"].as_str().unwrap().to_string(),
                row["signs_in"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn what_a_twin_will_be_and_whom_it_signs_in_to_is_known_before_it_is_built() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let (south, north) = real_switches(&app, PASSWORD).await;
    let row = |name: &str, copy: &str, signs_in: bool| (name.into(), copy.into(), signs_in);
    assert_eq!(
        foretold(&app, &[&south, &north]).await,
        [
            row("south-core", "working", true),
            row("north-sw", "working", true)
        ]
    );
    // Looking signs in to nobody.
    assert!(
        collect::latest(&app, &south, Kind::Interfaces)
            .unwrap()
            .is_none()
    );

    // One that was read and backed up is left alone by the next twin; one
    // whose backup alone is missing is not.
    twin(&app, &[&south], "First").await;
    assert_eq!(
        foretold(&app, &[&south, &north]).await,
        [
            row("south-core", "working", false),
            row("north-sw", "working", true)
        ]
    );
    collect::run(
        &app,
        &north,
        &[
            Kind::Facts,
            Kind::Interfaces,
            Kind::Neighbors,
            Kind::Vlans,
            Kind::Routes,
        ],
    )
    .await
    .unwrap();
    assert!(foretold(&app, &[&north]).await[0].2, "it has no backup");
    // Without a single interface it was not read right, whenever that was.
    collect::store_many(&app, &south, vec![(Kind::Interfaces, vec![])], "cli").unwrap();
    assert!(foretold(&app, &[&south]).await[0].2, "it has no interfaces");

    // By its type: the language the simulator speaks, a dialect of it,
    // another one, and none that is known yet.
    app.rpc(
        "profiles.save",
        json!({"yaml": "id: branch_ios\nname: Our branches\nextends: cisco_ios\n"}),
    )
    .await
    .unwrap();
    for (profile, copy, os) in [
        ("branch_ios", "working", json!("IOS")),
        ("cisco_nxos", "partly", json!("NX-OS")),
        ("mikrotik_routeros", "empty", json!("RouterOS")),
        ("juniper_junos", "empty", json!("Junos")),
        ("", "unknown", Value::Null),
    ] {
        app.rpc("devices.update", json!({"id": north, "profile": profile}))
            .await
            .unwrap();
        let answer = app
            .rpc("labs.twin.preview", json!({"device_ids": [north]}))
            .await
            .unwrap();
        assert_eq!(answer[0]["copy"], copy, "{profile}: {answer}");
        assert_eq!(answer[0]["os"], os, "{profile}: {answer}");
    }

    // A device that is only monitored is not signed in to, and a simulated
    // one is not copied; both say so.
    let watched = app
        .rpc(
            "devices.create",
            json!({"name": "watched", "address": "192.0.2.9", "transport": "none",
                   "profile": "cisco_ios"}),
        )
        .await
        .unwrap();
    let answer = app
        .rpc(
            "labs.twin.preview",
            json!({"device_ids": [watched["id"], "First/SOUTH-CORE"]}),
        )
        .await
        .unwrap();
    for (row, why) in answer
        .as_array()
        .unwrap()
        .iter()
        .zip(["only monitored", "simulated device already"])
    {
        assert_eq!(row["copy"], "nothing", "{row}");
        assert_eq!(row["signs_in"], false, "{row}");
        assert!(row["reason"].as_str().unwrap().contains(why), "{row}");
    }
}

#[tokio::test]
async fn a_credential_goes_to_the_copy_by_its_id_and_outlives_the_lab() {
    let app = builder_with_backups().build();
    fast_ticks(&app).await;
    let port = |name: &str, ip: &str| json!({"name": name, "admin_up": true, "oper_up": true, "ipv4": [ip]});
    // What is in the vault is in no configuration here, so that wherever it
    // turns up it came from the vault.
    let device = unreachable(
        &app,
        "EDGE",
        "hostname EDGE\nusername admin privilege 15 secret 5 $1$mERr$hx5rVt7rPNoS4wqbXKX7m0\n\
         interface GigabitEthernet0/0\n ip address 192.0.2.1 255.255.255.0\n no shutdown\n\
         line con 0\n login local\nend\n",
        vec![
            (
                Kind::Interfaces,
                vec![port("GigabitEthernet0/0", "192.0.2.1/24")],
            ),
            (Kind::Neighbors, vec![]),
        ],
    )
    .await;
    let source = app.rpc("devices.get", json!({"id": device})).await.unwrap();
    let credential = source["credential_id"].as_str().unwrap();

    let mut events = app.subscribe();
    let started = app
        .rpc(
            "labs.twin",
            json!({"device_ids": [device], "name": "Quiet"}),
        )
        .await
        .unwrap();
    let job = finished(&app, &started).await;
    assert_eq!(job.state, JobState::Succeeded, "{job:#?}");
    let lab_id = job.result.as_ref().unwrap()["lab_id"].clone();
    let copy = app
        .rpc("devices.get", json!({"id": "Quiet/EDGE"}))
        .await
        .unwrap();
    assert_eq!(copy["credential_id"], credential, "it has the login");

    let mut told = vec![
        (
            "the job and its report",
            serde_json::to_string(&job).unwrap(),
        ),
        (
            "the record of the lab",
            app.store()
                .get::<Value>("labs", lab_id.as_str().unwrap())
                .unwrap()
                .expect("a record")
                .to_string(),
        ),
        (
            "the comparison",
            app.rpc(
                "labs.node.compare",
                json!({"lab_id": lab_id, "node": "EDGE"}),
            )
            .await
            .unwrap()
            .to_string(),
        ),
        (
            "the audit",
            app.rpc("audit.list", json!({})).await.unwrap().to_string(),
        ),
    ];
    for redact in [true, false] {
        let file = app
            .rpc("labs.export", json!({"id": lab_id, "redact": redact}))
            .await
            .unwrap();
        told.push(("the exported lab", file.to_string()));
    }
    let before = told.len();
    loop {
        match events.try_recv() {
            Ok(event) => told.push(("an event", serde_json::to_string(&event).unwrap())),
            Err(TryRecvError::Lagged(missed)) => panic!("{missed} events were not looked at"),
            Err(_) => break,
        }
    }
    assert!(told.len() > before, "the job announces itself");
    for (what, text) in &told {
        assert!(!text.contains(PASSWORD), "{what}: {text}");
    }

    // The credential belongs to the real device and stays with it, when the
    // lab goes and when a copy of the lab does.
    let second = app
        .rpc("labs.duplicate", json!({"id": lab_id, "name": "Quiet 2"}))
        .await
        .unwrap();
    for id in [&lab_id, &second["id"]] {
        let deleted = app.rpc("labs.delete", json!({"id": id})).await.unwrap();
        assert_eq!(deleted["credential_removed"], false, "{deleted}");
        let kept = app.rpc("credentials.list", Value::Null).await.unwrap();
        assert!(
            kept.as_array()
                .unwrap()
                .iter()
                .any(|known| known["id"] == credential),
            "{kept}"
        );
    }
}
