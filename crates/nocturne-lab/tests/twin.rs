//! `labs.twin`: a lab built from collected data and backups, which says
//! exactly how faithful it is.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use nocturne_app::App;
use nocturne_app::connect::{self, OpenOptions};
use nocturne_app::store::LogQuery;
use nocturne_app::{inventory, jobs};
use nocturne_drivers::model::Kind;
use nocturne_transport::{Connection, Output};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

const R1_CONFIG: &str = "\
hostname R1
!
interface GigabitEthernet0/0
 description To R2
 ip address 10.0.0.1 255.255.255.252
 no shutdown
!
interface GigabitEthernet0/1
 ip address 192.168.1.1 255.255.255.0
 no shutdown
!
interface GigabitEthernet0/9
 ip address 10.9.9.1 255.255.255.0
!
ip route 0.0.0.0 0.0.0.0 10.0.0.2
frobnicate the widgets
!
end
";

const R2_CONFIG: &str = "\
hostname R2
!
interface GigabitEthernet0/0
 description To R1
 ip address 10.0.0.2 255.255.255.252
 no shutdown
!
ip route 192.168.1.0 255.255.255.0 10.0.0.1
!
end
";

async fn real_device(app: &App, name: &str, address: &str) -> String {
    real_device_of(app, name, address, "cisco_ios").await
}

async fn real_device_of(app: &App, name: &str, address: &str, profile: &str) -> String {
    let device = app
        .rpc(
            "devices.create",
            // Nobody listens there: a device that is asked anything refuses
            // at once, also where a documentation address is a silent one.
            json!({"name": name, "address": address, "port": 1, "profile": profile, "site": "HQ"}),
        )
        .await
        .unwrap();
    device["id"].as_str().unwrap().to_string()
}

fn interface(name: &str, ip: Option<&str>) -> Value {
    json!({"name": name, "admin_up": true, "oper_up": true,
           "ipv4": ip.map(|ip| vec![ip]).unwrap_or_default()})
}

async fn with_data(
    app: &App,
    name: &str,
    address: &str,
    interfaces: Vec<Value>,
    neighbors: Vec<Value>,
    config: &str,
) -> String {
    with_data_of(
        app,
        name,
        address,
        "cisco_ios",
        interfaces,
        neighbors,
        config,
    )
    .await
}

async fn with_data_of(
    app: &App,
    name: &str,
    address: &str,
    profile: &str,
    interfaces: Vec<Value>,
    neighbors: Vec<Value>,
    config: &str,
) -> String {
    let id = real_device_of(app, name, address, profile).await;
    nocturne_app::collect::store_many(
        app,
        &id,
        vec![
            (
                Kind::Facts,
                vec![json!({"hostname": name, "vendor": "Cisco", "model": "ISR4331"})],
            ),
            (Kind::Interfaces, interfaces),
            (Kind::Neighbors, neighbors),
        ],
        "cli",
    )
    .unwrap();
    app.store()
        .config_insert(&id, "running", config, "manual", "")
        .unwrap();
    id
}

#[tokio::test]
async fn a_twin_reports_exactly_how_faithful_it_is() {
    let app = app();
    fast_ticks(&app).await;
    let r1 = with_data(
        &app,
        "R1",
        "192.0.2.1",
        vec![
            interface("GigabitEthernet0/0", Some("10.0.0.1/30")),
            interface("GigabitEthernet0/1", Some("192.168.1.1/24")),
            interface("GigabitEthernet0/9", Some("10.9.9.1/24")),
            interface("Loopback0", Some("1.1.1.1/32")),
        ],
        vec![
            json!({"device": "R2.example.com", "local_interface": "GigabitEthernet0/0",
                    "remote_interface": "GigabitEthernet0/0", "protocol": "cdp"}),
        ],
        R1_CONFIG,
    )
    .await;
    let r2 = with_data(
        &app,
        "R2",
        "192.0.2.2",
        vec![interface("GigabitEthernet0/0", Some("10.0.0.2/30"))],
        vec![json!({"device": "R1", "local_interface": "Gi0/0",
                    "remote_interface": "Gi0/0", "protocol": "cdp"})],
        R2_CONFIG,
    )
    .await;
    // A device nothing has been collected from yet.
    let bare = real_device(&app, "SW-NEW", "127.0.0.1").await;

    let started = app
        .rpc(
            "labs.twin",
            json!({"device_ids": [r1, r2, bare], "name": "HQ twin"}),
        )
        .await
        .unwrap();
    let job = jobs::wait(&app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(job.state, jobs::JobState::Succeeded, "{job:?}");
    let result = job.result.expect("a result");

    // The device with nothing collected is refused, with the reason.
    let refused = result["refused"].as_array().unwrap();
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0]["device"], "SW-NEW");
    assert!(
        refused[0]["reason"]
            .as_str()
            .unwrap()
            .starts_with("its interfaces were never read, and could not be read now: "),
        "{refused:?}"
    );

    let nodes = result["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    let node = nodes.iter().find(|node| node["device"] == "R1").unwrap();
    assert_eq!(node["node"], "R1");
    assert_eq!(node["model"], "router");
    assert_eq!(node["config_source"], "running");

    // The port the chosen model does not have is named, not hidden.
    assert_eq!(
        node["interfaces_unmapped"],
        json!(["GigabitEthernet0/9"]),
        "{node}"
    );
    assert_eq!(
        node["interfaces_mapped"],
        json!(["GigabitEthernet0/0", "GigabitEthernet0/1"])
    );

    // And so is every line the simulated device refused.
    let rejected = node["rejected"].as_array().unwrap();
    let lines: Vec<&str> = rejected
        .iter()
        .map(|line| line["line"].as_str().unwrap().trim())
        .collect();
    assert!(
        lines.contains(&"frobnicate the widgets"),
        "the nonsense line: {lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("GigabitEthernet0/9")),
        "the interface the model does not have: {lines:?}"
    );
    assert!(
        rejected
            .iter()
            .all(|line| !line["error"].as_str().unwrap().is_empty()),
        "each refusal carries what the device said: {rejected:?}"
    );
    assert_eq!(
        node["accepted"].as_u64().unwrap(),
        node["config_lines"].as_u64().unwrap() - rejected.len() as u64
    );

    // The neighbour tables became a cable, whichever spelling they used.
    let links = result["links"].as_array().unwrap();
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(links[0]["a_interface"], "GigabitEthernet0/0");
    assert_eq!(links[0]["b_interface"], "GigabitEthernet0/0");

    // The lab is real: it has devices of its own and it runs.
    let lab_id = result["lab_id"].as_str().unwrap().to_string();
    let view = app.rpc("labs.get", json!({ "id": lab_id })).await.unwrap();
    assert_eq!(view["name"], "HQ twin");
    assert_eq!(view["devices"].as_object().unwrap().len(), 2);
    app.rpc("labs.start", json!({ "id": lab_id }))
        .await
        .unwrap();
    let config = app
        .rpc(
            "labs.node.config",
            json!({"lab_id": lab_id, "node": "R1", "kind": "running"}),
        )
        .await
        .unwrap();
    let text = config["text"].as_str().unwrap();
    assert!(text.contains("description To R2"), "{text}");
    assert!(text.contains("ip route 0.0.0.0 0.0.0.0 10.0.0.2"), "{text}");
    assert!(
        !text.contains("10.9.9.1"),
        "what the twin could not reproduce is not there: {text}"
    );

    // The twinned routers can reach each other, which is the point.
    let probe = app
        .rpc(
            "labs.probe",
            json!({"lab_id": lab_id, "from": "R1", "to": "10.0.0.2"}),
        )
        .await
        .unwrap();
    assert_eq!(probe["ok"], true, "{probe}");
}

#[tokio::test]
async fn a_twin_needs_something_to_work_from() {
    let app = app();
    let bare = real_device(&app, "NOTHING", "127.0.0.1").await;
    // Read, but never backed up, and this build has no backups.
    nocturne_app::collect::store_many(
        &app,
        &bare,
        vec![
            (
                Kind::Interfaces,
                vec![interface("GigabitEthernet0/0", None)],
            ),
            (Kind::Neighbors, vec![]),
        ],
        "cli",
    )
    .unwrap();

    let started = app
        .rpc("labs.twin", json!({"device_ids": [bare]}))
        .await
        .unwrap();
    let job = jobs::wait(&app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(job.state, jobs::JobState::Failed);
    let error = job.error.unwrap();
    assert_eq!(
        error,
        "NOTHING could not be copied: it was never backed up, and could not be backed up now: \
         this build of Nocturne makes no backups"
    );
    assert_eq!(
        app.rpc("labs.twin", json!({"device_ids": []}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
    assert_eq!(app.rpc("labs.list", Value::Null).await.unwrap(), json!([]));
}

// ------------------------------------------------------------------ secrets

/// Marks every secret in the backups below. It is mixed case, so it can be
/// in no id (ids are one case) and in nothing the lab makes up itself.
const SECRET: &str = "Qz9Nx";

/// An IOS router's backup, with secrets on lines the simulator takes (a user,
/// two communities) and on lines it refuses (the TACACS+ and RADIUS keys).
const EDGE_CONFIG: &str = "\
hostname EDGE1
!
username netops privilege 15 secret 5 $1$Xy9z$Qz9NxUserHash
!
interface GigabitEthernet0/0
 description To the core
 ip address 10.0.0.1 255.255.255.252
 no shutdown
!
snmp-server community Qz9NxCommunity RO
snmp-server host 10.0.0.9 version 2c Qz9NxTrapCommunity
tacacs-server key Qz9NxTacacsKey
radius-server host 10.0.0.5 key Qz9NxRadiusKey
!
end
";

/// A RouterOS export, every line of which the IOS simulator refuses. The BGP
/// key is in a form only RouterOS's own `config.secrets` patterns know.
const ROS_CONFIG: &str = "\
/interface wireless security-profiles
set [ find default=yes ] authentication-types=wpa2-psk mode=dynamic-keys wpa2-pre-shared-key=Qz9NxWifiKey
/routing bgp connection
add name=peer1 remote.address=10.0.0.2 tcp-md5-key=Qz9NxBgpKey
/user
add group=full name=ops password=Qz9NxRosPassword
/system identity
set name=ROS1
";

/// An IOS router and a RouterOS router, collected from and backed up.
async fn devices_with_secrets(app: &App) -> (String, String) {
    let edge = with_data(
        app,
        "EDGE1",
        "192.0.2.11",
        vec![interface("GigabitEthernet0/0", Some("10.0.0.1/30"))],
        vec![],
        EDGE_CONFIG,
    )
    .await;
    let ros = with_data_of(
        app,
        "ROS1",
        "192.0.2.12",
        "mikrotik_routeros",
        vec![interface("ether1", None), interface("ether2", None)],
        vec![],
        ROS_CONFIG,
    )
    .await;
    (edge, ros)
}

/// Build a twin and wait for it.
async fn twin(app: &App, device_ids: &[&str], name: &str) -> jobs::Job {
    let started = app
        .rpc("labs.twin", json!({"device_ids": device_ids, "name": name}))
        .await
        .unwrap();
    let job = jobs::wait(app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(job.state, jobs::JobState::Succeeded, "{job:?}");
    job
}

/// Every event published from now on, as text.
fn record_events(app: &App) -> Arc<Mutex<Vec<String>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let mut events = app.subscribe();
    tokio::spawn(async move {
        loop {
            let line = match events.recv().await {
                Ok(event) => format!("{} {}", event.topic, event.payload),
                // Events went by unread: the check could not vouch for them.
                Err(RecvError::Lagged(missed)) => format!("LAGGED {missed}"),
                Err(RecvError::Closed) => break,
            };
            sink.lock().unwrap().push(line);
        }
    });
    seen
}

fn events_seen(events: &Arc<Mutex<Vec<String>>>) -> String {
    let seen = events.lock().unwrap().join("\n");
    assert!(
        !seen.contains("LAGGED"),
        "events were missed, so none can be vouched for"
    );
    seen
}

fn assert_no_secret(what: &str, text: &str) {
    assert!(
        !text.contains(SECRET),
        "{what} gives a secret away:\n{text}"
    );
}

/// The audit entries of one action.
async fn audit_entries(app: &App, action: &str) -> Vec<Value> {
    let listed = app
        .rpc("audit.list", json!({"text": action, "limit": 1000}))
        .await
        .unwrap();
    listed["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["source"] == action)
        .cloned()
        .collect()
}

/// Every way to read a lab that holds `EDGE1` and `ROS1`, with what it answered.
async fn every_read(app: &App, lab_id: &str) -> Vec<(String, Value)> {
    let mut calls = vec![
        ("labs.get", json!({ "id": lab_id })),
        ("labs.list", Value::Null),
        ("labs.links", json!({ "lab_id": lab_id })),
        ("labs.export", json!({"id": lab_id, "format": "json"})),
        ("labs.export", json!({"id": lab_id, "format": "yaml"})),
    ];
    for node in ["EDGE1", "ROS1"] {
        for kind in ["running", "startup"] {
            calls.push((
                "labs.node.config",
                json!({"lab_id": lab_id, "node": node, "kind": kind}),
            ));
        }
    }
    let mut answers = Vec::new();
    for (method, params) in calls {
        let answer = app
            .rpc(method, params.clone())
            .await
            .unwrap_or_else(|err| panic!("{method} {params}: {err:?}"));
        answers.push((format!("{method} {params}"), answer));
    }
    answers
}

/// What one read answered.
fn answer_of<'a>(reads: &'a [(String, Value)], method: &str, node: &str, kind: &str) -> &'a Value {
    &reads
        .iter()
        .find(|(what, _)| what.starts_with(method) && what.contains(node) && what.contains(kind))
        .unwrap_or_else(|| panic!("no {method} {node} {kind}"))
        .1
}

#[tokio::test]
async fn nothing_a_twin_hands_out_carries_the_secrets_of_the_devices_it_was_built_from() {
    let app = app();
    fast_ticks(&app).await;
    let events = record_events(&app);
    let (edge, ros) = devices_with_secrets(&app).await;
    let job = twin(&app, &[&edge, &ros], "Secrets").await;

    // The job as it is kept and shown in the job history: its result, its log.
    let kept = app.rpc("jobs.get", json!({ "id": job.id })).await.unwrap();
    assert!(!kept["log"].as_array().unwrap().is_empty(), "{kept}");
    assert_no_secret("the twin's job record", &kept.to_string());

    // Every line the devices refused is still there to read, with what the
    // device said, and the accounting is still exact: only the values are hidden.
    let result = job.result.expect("a result");
    let nodes = result["nodes"].as_array().unwrap();
    let refused = |name: &str| -> Vec<String> {
        let node = nodes
            .iter()
            .find(|node| node["node"] == name)
            .unwrap_or_else(|| panic!("{name} in {result}"));
        let rejected = node["rejected"].as_array().unwrap();
        assert_eq!(
            node["accepted"].as_u64().unwrap() + rejected.len() as u64,
            node["config_lines"].as_u64().unwrap(),
            "{node}"
        );
        assert!(
            rejected
                .iter()
                .all(|line| !line["error"].as_str().unwrap().is_empty()),
            "{node}"
        );
        rejected
            .iter()
            .map(|line| line["line"].as_str().unwrap().trim().to_string())
            .collect()
    };
    let from_edge = refused("EDGE1");
    for line in [
        "tacacs-server key <secret:",
        "radius-server host 10.0.0.5 key <secret:",
    ] {
        assert!(
            from_edge.iter().any(|refused| refused.starts_with(line)),
            "{line}… in {from_edge:?}"
        );
    }
    // Hidden by the RouterOS device's own patterns: none of IOS's knows the form.
    let from_ros = refused("ROS1");
    assert!(
        from_ros.iter().any(|line| {
            line.starts_with("add name=peer1 remote.address=10.0.0.2 tcp-md5-key=<secret:")
        }),
        "{from_ros:?}"
    );

    // Every read of the lab, stopped, running, and of a copy of it.
    let lab_id = result["lab_id"].as_str().unwrap().to_string();
    let mut reads = every_read(&app, &lab_id).await;
    app.rpc("labs.start", json!({ "id": lab_id }))
        .await
        .unwrap();
    let running = every_read(&app, &lab_id).await;
    let tables = app
        .rpc(
            "labs.node.tables",
            json!({"lab_id": lab_id, "node": "EDGE1"}),
        )
        .await
        .unwrap();
    reads.push(("labs.node.tables".into(), tables));
    let copy = app
        .rpc(
            "labs.duplicate",
            json!({"id": lab_id, "name": "Secrets copy"}),
        )
        .await
        .unwrap();
    let copied = every_read(&app, copy["id"].as_str().unwrap()).await;
    reads.push(("labs.duplicate".into(), copy));

    // They answered: a configuration with its lines, and its values hidden.
    for (reads, which) in [(&running, "running"), (&copied, "copied")] {
        let config = answer_of(reads, "labs.node.config", "EDGE1", "running");
        assert_eq!(config["redacted"], true, "{which}: {config}");
        let text = config["text"].as_str().unwrap();
        assert!(
            text.contains("snmp-server community <secret:"),
            "{which}: {text}"
        );
        let startup = answer_of(reads, "labs.node.config", "ROS1", "startup");
        let text = startup["text"].as_str().unwrap();
        assert!(text.contains("tcp-md5-key=<secret:"), "{which}: {text}");
    }
    reads.extend(running);
    reads.extend(copied);
    for (what, answer) in &reads {
        assert_no_secret(what, &answer.to_string());
    }

    // Nothing that was written down holds one either.
    let audit = app
        .rpc("audit.list", json!({ "limit": 1000 }))
        .await
        .unwrap();
    assert!(
        audit["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["source"] == "labs.twin"),
        "{audit}"
    );
    assert_no_secret("the audit trail", &audit.to_string());
    let logs = app
        .store()
        .log_query(&LogQuery {
            limit: Some(5000),
            ..LogQuery::default()
        })
        .unwrap();
    assert_no_secret("the log store", &serde_json::to_string(&logs).unwrap());
    let seen = events_seen(&events);
    assert!(
        seen.contains("jobs.log"),
        "the job's log went out too: {seen}"
    );
    assert_no_secret("the events", &seen);
}

#[tokio::test]
async fn a_twins_configuration_comes_out_whole_only_when_asked_and_the_asking_is_audited() {
    let app = app();
    let (edge, ros) = devices_with_secrets(&app).await;
    let job = twin(&app, &[&edge, &ros], "Whole").await;
    let lab_id = job.result.unwrap()["lab_id"].as_str().unwrap().to_string();
    let view = app.rpc("labs.get", json!({ "id": lab_id })).await.unwrap();
    let edge_node = view["devices"]["EDGE1"].as_str().unwrap().to_string();

    // A read as it comes is redacted, and is nothing to audit.
    let shown = app
        .rpc(
            "labs.node.config",
            json!({"lab_id": lab_id, "node": "EDGE1"}),
        )
        .await
        .unwrap();
    assert_eq!(shown["redacted"], true, "{shown}");
    assert_no_secret("a read as it comes", &shown.to_string());
    assert!(audit_entries(&app, "labs.view_unredacted").await.is_empty());

    // Inside the lab the twin is faithful: asked for whole, a node's
    // configuration is the real device's, as the simulator took it.
    let whole = app
        .rpc(
            "labs.node.config",
            json!({"lab_id": lab_id, "node": "EDGE1", "kind": "running", "redact": false}),
        )
        .await
        .unwrap();
    assert_eq!(whole["redacted"], false, "{whole}");
    let text = whole["text"].as_str().unwrap();
    assert!(
        text.contains("snmp-server community Qz9NxCommunity RO"),
        "{text}"
    );
    let startup = app
        .rpc(
            "labs.node.config",
            json!({"lab_id": lab_id, "node": "ROS1", "kind": "startup", "redact": false}),
        )
        .await
        .unwrap();
    assert!(
        startup["text"]
            .as_str()
            .unwrap()
            .contains("tcp-md5-key=Qz9NxBgpKey"),
        "{startup}"
    );
    let file = app
        .rpc(
            "labs.export",
            json!({"id": lab_id, "format": "yaml", "redact": false}),
        )
        .await
        .unwrap();
    assert_eq!(file["redacted"], false, "{file}");
    assert!(
        file["text"].as_str().unwrap().contains("Qz9NxTacacsKey"),
        "{file}"
    );

    // Each of the three was written to the audit trail, the node's by its
    // device; the entries say what was read, not what it held.
    let viewed = audit_entries(&app, "labs.view_unredacted").await;
    assert_eq!(viewed.len(), 3, "{viewed:?}");
    assert!(
        viewed
            .iter()
            .any(|entry| entry["device_id"] == edge_node.as_str()
                && entry["message"].as_str().unwrap().contains("Whole/EDGE1")),
        "{viewed:?}"
    );
    assert!(
        viewed
            .iter()
            .any(|entry| entry["message"].as_str().unwrap().contains("Whole")
                && entry["body"]["format"] == "yaml"),
        "{viewed:?}"
    );
    assert_no_secret("the audit entries", &json!(viewed).to_string());
}

/// A device nobody set a type on is known by the type detection found, and
/// that type's own patterns hide its secrets in the twin as they would on it.
#[tokio::test]
async fn a_device_whose_type_was_detected_has_its_secrets_hidden_by_that_type() {
    let app = app();
    let ros = with_data_of(
        &app,
        "ROS1",
        "192.0.2.12",
        "",
        vec![interface("ether1", None)],
        vec![],
        ROS_CONFIG,
    )
    .await;
    inventory::update_state(&app, &ros, |state| {
        state.detected_profile = Some("mikrotik_routeros".into());
    })
    .unwrap();
    let job = twin(&app, &[&ros], "Detected").await;
    let result = job.result.unwrap();
    let refused = result["nodes"][0]["rejected"].to_string();
    assert!(refused.contains("tcp-md5-key=<secret:"), "{refused}");
    assert_no_secret("the twin's result", &result.to_string());
    let shown = app
        .rpc(
            "labs.node.config",
            json!({"lab_id": result["lab_id"], "node": "ROS1", "kind": "startup"}),
        )
        .await
        .unwrap();
    assert!(
        shown["text"]
            .as_str()
            .unwrap()
            .contains("tcp-md5-key=<secret:"),
        "{shown}"
    );
    assert_no_secret("a read as it comes", &shown.to_string());
}

/// A configuration read as it comes has placeholders where its secrets were.
/// Edited and sent back as it was read, it would boot the node with the
/// placeholders themselves as its community, keys and password, and the twin
/// would have lost the real ones for good. So it is refused before the node
/// is touched, however the answer is asked for, naming the lines and how to
/// get the real text; the real text, edited, is taken.
#[tokio::test]
async fn a_configuration_read_with_its_secrets_hidden_is_not_taken_back_in_place_of_the_real_one() {
    let app = app();
    let (edge, _) = devices_with_secrets(&app).await;
    let job = twin(&app, &[&edge], "Round trip").await;
    let lab_id = job.result.unwrap()["lab_id"].as_str().unwrap().to_string();
    let read = |redact: bool| {
        let app = app.clone();
        let lab_id = lab_id.clone();
        async move {
            app.rpc(
                "labs.node.config",
                json!({"lab_id": lab_id, "node": "EDGE1", "kind": "startup", "redact": redact}),
            )
            .await
            .unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let edit = |text: &str| text.replace("description To the core", "description To the new core");

    let shown = read(true).await;
    assert!(shown.contains("<secret:"), "{shown}");
    for redact in [true, false] {
        let refused = app
            .rpc(
                "labs.node.config_set",
                json!({"lab_id": lab_id, "node": "EDGE1", "startup": edit(&shown), "redact": redact}),
            )
            .await
            .expect_err("placeholders where the secrets were are not configured as the secrets");
        assert_eq!(refused.code, "invalid", "{refused:?}");
        // The user's hash, the two communities and the two keys.
        assert!(
            refused.message.contains("lines 3, 10, 11, 12 and 13"),
            "{refused:?}"
        );
        assert!(refused.message.contains("redact: false"), "{refused:?}");
        assert_no_secret("the refusal", &format!("{refused:?}"));
    }
    assert_eq!(read(false).await, EDGE_CONFIG, "the node was touched");
    assert!(audit_entries(&app, "labs.node.config_set").await.is_empty());

    let taken = app
        .rpc(
            "labs.node.config_set",
            json!({"lab_id": lab_id, "node": "EDGE1", "startup": edit(&read(false).await)}),
        )
        .await
        .unwrap();
    assert_eq!(taken["redacted"], true, "{taken}");
    let saved = read(false).await;
    assert!(saved.contains("description To the new core"), "{saved}");
    assert!(
        saved.contains("snmp-server community Qz9NxCommunity RO"),
        "{saved}"
    );
}

/// A lab file exported as it comes has placeholders where its secrets were.
/// Imported as it is, its nodes would boot with the placeholders as their
/// communities, keys and passwords, and nothing afterwards could tell them
/// from real ones. So it is refused, naming the nodes and lines and how to get
/// a faithful file, and nothing is created. The faithful file imports whole,
/// and the copy hides its secrets as the twin did, RouterOS's forms included.
#[tokio::test]
async fn a_lab_file_exported_with_its_secrets_hidden_is_not_imported_as_if_they_were_its_values() {
    let app = app();
    let (edge, ros) = devices_with_secrets(&app).await;
    let job = twin(&app, &[&edge, &ros], "Shared").await;
    let lab_id = job.result.unwrap()["lab_id"].as_str().unwrap().to_string();
    let labs = app.rpc("labs.list", Value::Null).await.unwrap();
    let devices = app.rpc("devices.list", Value::Null).await.unwrap();

    for format in ["json", "yaml"] {
        let file = app
            .rpc("labs.export", json!({"id": lab_id, "format": format}))
            .await
            .unwrap();
        assert_eq!(file["redacted"], true, "{file}");
        let text = file["text"].as_str().unwrap().to_string();
        let mut sent = vec![json!({"name": "Imported", "spec": text})];
        if format == "json" {
            let spec: Value = serde_json::from_str(&text).unwrap();
            sent.push(json!({"name": "Imported", "spec": spec}));
        }
        for params in sent {
            let refused = app
                .rpc("labs.import", params)
                .await
                .expect_err("placeholders where the secrets were are not imported as the secrets");
            assert_eq!(refused.code, "invalid", "{refused:?}");
            assert!(
                refused
                    .message
                    .contains("`EDGE1` lines 3, 10, 11, 12 and 13"),
                "{refused:?}"
            );
            assert!(
                refused.message.contains("`ROS1` lines 2, 4 and 6"),
                "{refused:?}"
            );
            assert!(refused.message.contains("redact: false"), "{refused:?}");
            assert_no_secret("the refusal", &format!("{refused:?}"));
        }
    }
    assert_eq!(app.rpc("labs.list", Value::Null).await.unwrap(), labs);
    assert_eq!(app.rpc("devices.list", Value::Null).await.unwrap(), devices);

    let file = app
        .rpc(
            "labs.export",
            json!({"id": lab_id, "format": "yaml", "redact": false}),
        )
        .await
        .unwrap();
    let copy = app
        .rpc(
            "labs.import",
            json!({"name": "Faithful", "spec": file["text"]}),
        )
        .await
        .unwrap();
    let copy = copy["id"].as_str().unwrap().to_string();
    let config = |node: &'static str, redact: bool| {
        let app = app.clone();
        let copy = copy.clone();
        async move {
            app.rpc(
                "labs.node.config",
                json!({"lab_id": copy, "node": node, "kind": "startup", "redact": redact}),
            )
            .await
            .unwrap()["text"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    assert_eq!(config("EDGE1", false).await, EDGE_CONFIG);
    assert_eq!(config("ROS1", false).await, ROS_CONFIG);
    let shown = config("ROS1", true).await;
    assert!(shown.contains("tcp-md5-key=<secret:"), "{shown}");
    assert_no_secret("the copy's configuration", &shown);
}

/// Type on a console and read what it prints until `until` appears.
async fn typed(console: &mut Connection, input: &'static str, until: &str) -> String {
    console.send(input).await.expect("the console takes input");
    let mut seen = String::new();
    while !seen.contains(until) {
        match tokio::time::timeout(Duration::from_secs(30), console.recv()).await {
            Ok(Some(Output::Data(bytes))) => seen.push_str(&String::from_utf8_lossy(&bytes)),
            other => panic!("the console said {other:?} after {seen:?}"),
        }
    }
    seen
}

/// A console is the device. A person at the twin's console sees its
/// configuration as the device holds it, secrets and all, exactly as at the
/// real router's console: the lab does not rewrite what a device prints,
/// because the terminal, the collectors, a backup and the change pipeline
/// all read through this same console and need the real lines. What is kept
/// of a session is the terminal's (session logs, snapshots) and the evidence
/// feature's, which redact; the lab itself keeps nothing of it.
#[tokio::test]
async fn a_console_on_a_twin_shows_the_device_as_it_is_and_the_lab_keeps_nothing_it_printed() {
    let app = app();
    fast_ticks(&app).await;
    let (edge, _) = devices_with_secrets(&app).await;
    let job = twin(&app, &[&edge], "Console").await;
    let lab_id = job.result.unwrap()["lab_id"].as_str().unwrap().to_string();
    let view = app
        .rpc("labs.start", json!({ "id": lab_id }))
        .await
        .unwrap();
    let events = record_events(&app);

    let device = inventory::get(&app, view["devices"]["EDGE1"].as_str().unwrap()).unwrap();
    let mut console = connect::open(&app, &device, &OpenOptions::default())
        .await
        .expect("a console opens");
    typed(&mut console, "\r", "EDGE1>").await;
    typed(&mut console, "enable\r", "EDGE1#").await;
    typed(&mut console, "terminal length 0\r", "EDGE1#").await;
    let shown = typed(&mut console, "show running-config\r", "\nend").await;
    assert!(
        shown.contains("snmp-server community Qz9NxCommunity RO"),
        "{shown}"
    );
    assert!(shown.contains("secret 5 $1$Xy9z$Qz9NxUserHash"), "{shown}");
    console.close().await;
    // Ticks go by: syslog, autosave, the canvas's events.
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_no_secret("the events", &events_seen(&events));
    let logs = app
        .store()
        .log_query(&LogQuery {
            limit: Some(5000),
            ..LogQuery::default()
        })
        .unwrap();
    assert_no_secret("the log store", &serde_json::to_string(&logs).unwrap());
    let jobs = app.rpc("jobs.list", Value::Null).await.unwrap();
    assert_no_secret("the job history", &jobs.to_string());
}
