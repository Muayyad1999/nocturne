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
    let site = app
        .rpc(
            "labs.import",
            json!({"spec": {
                "name": "Site",
                "nodes": [
                    {"name": "SOUTH-CORE", "model": "switch-l3", "x": 0.0, "y": 0.0,
                     "powered": true, "startup_config": SOUTH, "vlan_dat": VLANS},
                    {"name": "NORTH-SW", "model": "switch-l3", "x": 300.0, "y": 0.0,
                     "powered": true, "startup_config": NORTH, "vlan_dat": VLANS},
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
    let result = twin(&app, &[&south], "Opened").await;
    let copied = node(&result, "SOUTH-CORE");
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
