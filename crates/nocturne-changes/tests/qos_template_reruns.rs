//! The built-in QoS templates run again on a device that already has what an
//! earlier run put there, through the real change pipeline, against the lab
//! simulator: plan, approve, back up, arm the dead-man switch, send, verify,
//! disarm, save — and the device must end exactly as the plan predicted.
//!
//! * h2-qos-templates-and-sim-7: the WAN template run again with a marking
//!   moved from voice to video used to leave it in both class maps.
//! * h2-qos-templates-and-sim-10: the access-port template could not re-mark
//!   a port (a second input policy is refused) nor move it to `trust` (the
//!   marking policy stayed on and went on re-marking).
//! * h2-qos-templates-and-sim-11: a lab device could not arm the IOS reload
//!   timer, so a change the planner rates high risk — QoS on a port nothing
//!   says is not an uplink is one — failed at "arm guard" before sending.
//! * A run that moves share between the WAN classes sets them in the
//!   template's order, voice first, without knowing the shares the device
//!   has, and would pass through more than 99 percent, which the device
//!   refuses half way: the plan sends the share that comes down first, says
//!   so, and the run is applied as one change. One whose shares end over 99
//!   percent is refused at planning, before anything is sent
//!   (`tests/failed_rollback.rs`).
//!
//! A feature crate does not link another, so the template lines are written
//! out here; `nocturne-automation`'s `tests/qos_templates.rs` holds the
//! templates to exactly these lines.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::testing;
use nocturne_app::{App, AppError, AppResult};
use nocturne_drivers::hier::{ConfigTree, Syntax};
use nocturne_netsim::Lab as SimLab;
use nocturne_transport::{Connection, ConnectionInfo, Input, Output, TransportKind};
use parking_lot::Mutex;
use serde_json::{Value, json};

// ------------------------------------------------------------ the simulator

/// Simulated devices, served to the pipeline as lab devices the way the lab
/// feature serves them (as in `tests/qos.rs`).
struct Simulator {
    lab: Arc<Mutex<SimLab>>,
}

#[async_trait::async_trait]
impl SimConnector for Simulator {
    async fn open(&self, _app: &App, lab: &LabRef, cols: u16, rows: u16) -> AppResult<Connection> {
        let console = {
            let mut sim = self.lab.lock();
            let node = sim
                .node_by_name(&lab.node)
                .ok_or_else(|| AppError::not_found(format!("lab node `{}`", lab.node)))?;
            let console = sim
                .console_open(node)
                .map_err(|err| AppError::unavailable(err.to_string()))?;
            sim.console_resize(console, cols.max(1), rows.max(1));
            console
        };
        let info = ConnectionInfo {
            kind: Some(TransportKind::Sim),
            peer: format!("lab:{}", lab.node),
            ..ConnectionInfo::default()
        };
        let (connection, mut backend) = Connection::pair(info, Connection::DEFAULT_BUFFER);
        let sim = self.lab.clone();
        tokio::spawn(async move {
            loop {
                let output = sim.lock().console_output(console);
                if !output.is_empty()
                    && backend
                        .output
                        .send(Output::Data(output.into()))
                        .await
                        .is_err()
                {
                    break;
                }
                tokio::select! {
                    input = backend.input.recv() => match input {
                        Some(Input::Data(bytes)) => {
                            let mut sim = sim.lock();
                            sim.console_input(console, &bytes);
                            sim.advance(2_000);
                        }
                        Some(Input::Break) => sim.lock().console_input(console, &[0x03]),
                        Some(Input::Resize { cols, rows }) => {
                            sim.lock().console_resize(console, cols.max(1), rows.max(1));
                        }
                        Some(Input::Close) | None => break,
                    },
                    // The simulated clock runs while the console is open, as
                    // in the lab: a reload the pipeline forgot would come.
                    _ = tokio::time::sleep(Duration::from_millis(10)) => sim.lock().advance(10_000),
                }
            }
            sim.lock().console_close(console);
            let _ = backend.output.send(Output::Closed { reason: None }).await;
        });
        Ok(connection)
    }
}

struct Devices {
    lab: testing::Lab,
    sim: Arc<Mutex<SimLab>>,
    ids: Vec<(String, String)>,
}

impl Devices {
    fn app(&self) -> &App {
        &self.lab.app
    }

    fn id(&self, name: &str) -> String {
        self.ids
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("no device `{name}`"))
    }

    fn running(&self, name: &str) -> String {
        let sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.running_config(node).expect("its configuration")
    }

    fn exec(&self, name: &str, command: &str) -> String {
        let mut sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the device");
        sim.exec(node, command).expect("the command")
    }
}

/// Simulated devices of the given catalogue models, driven with the device
/// type the lab feature gives them (`cisco_ios`), their configuration saved
/// as on any device in service: one with nothing saved gets no reload timer.
async fn lab_nodes(nodes: &[(&str, &str)]) -> Devices {
    let mut builder = testing::builder();
    nocturne_changes::init(&mut builder);
    let lab = testing::lab(builder, &[]).await;
    let mut sim = SimLab::new("reruns");
    for (name, model) in nodes {
        sim.add_node(model, Some(name), 0.0, 0.0)
            .unwrap_or_else(|err| panic!("a {model}: {err}"));
    }
    sim.settle(30_000_000);
    for (name, _) in nodes {
        let node = sim.node_by_name(name).expect("the device");
        sim.exec(node, "write memory").expect("it is saved");
    }
    let sim = Arc::new(Mutex::new(sim));
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(Simulator { lab: sim.clone() }));
    let mut ids = Vec::new();
    for (name, _) in nodes {
        let device = lab
            .app
            .rpc(
                "devices.create",
                json!({"name": name, "profile": "cisco_ios", "site": "Lab",
                       "lab": {"lab_id": "reruns", "node": name}}),
            )
            .await
            .expect("a lab device");
        ids.push((
            name.to_string(),
            device["id"].as_str().expect("id").to_string(),
        ));
    }
    Devices { lab, sim, ids }
}

// ---------------------------------------------------------------- helpers

fn texts(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

/// Every step of the first target with its detail, for a failure message.
fn story(change: &Value) -> String {
    let result = &change["targets"][0]["result"];
    let mut out = String::new();
    for step in result["steps"].as_array().cloned().unwrap_or_default() {
        out.push_str(&format!(
            "\n  {} {} — {}",
            step["name"].as_str().unwrap_or_default(),
            if step["ok"] == true { "ok" } else { "FAILED" },
            step["detail"].as_str().unwrap_or_default()
        ));
    }
    out.push_str(&format!("\n  error: {}", result["error"]));
    out
}

/// The check called `name` in the first target's verification.
fn check<'a>(change: &'a Value, name: &str) -> &'a Value {
    change["targets"][0]["result"]["verification"]
        .as_array()
        .and_then(|checks| checks.iter().find(|check| check["name"] == name))
        .unwrap_or_else(|| panic!("no `{name}` check:{}", story(change)))
}

/// How a change gets its dead-man switch.
enum Guard {
    /// The planner arms it by itself: it rates the change high risk.
    Planned,
    /// The change asks for it (`guard_minutes`), whatever its risk.
    Asked,
}

/// Plan `lines` for `name`, apply them, and require that the change went
/// through the whole pipeline with the dead-man switch armed and disarmed,
/// and left the device exactly as the plan predicted. The change as it then
/// reads.
async fn applied_with_the_guard(
    devices: &Devices,
    name: &str,
    lines: &[String],
    guard: Guard,
    label: &str,
) -> Value {
    let app = devices.app();
    let options = match guard {
        Guard::Planned => json!({}),
        Guard::Asked => json!({"guard_minutes": 5}),
    };
    let change = planned(
        app,
        &devices.id(name),
        json!({"type": "lines", "lines": lines}),
        options,
    )
    .await;
    assert!(
        plan(&change)["guard"].is_object(),
        "{label}: the plan arms no dead-man switch: {}",
        plan(&change)
    );
    let change = apply(app, &change).await;
    assert_eq!(
        target_state(&change),
        "applied",
        "{label}:{}",
        story(&change)
    );
    let names = steps(&change);
    for step in ["arm guard", "disarm guard"] {
        assert!(
            names.iter().any(|name| name == step),
            "{label}: no `{step}`:{}",
            story(&change)
        );
    }
    assert_eq!(
        check(&change, "configuration")["ok"],
        json!(true),
        "{label}: the device is not what the plan predicted:{}",
        story(&change)
    );
    assert_eq!(
        devices.exec(name, "show reload"),
        "No reload is scheduled.\n",
        "{label}: the dead-man switch was left armed"
    );
    change
}

/// The template's own markings: (class suffix, markings as the router spells
/// them, code points).
const DEFAULT_MARKINGS: [(&str, &str, &[u8]); 3] = [
    ("VOICE", "ef", &[46]),
    ("VIDEO", "af41 af42 af43", &[34, 36, 38]),
    ("CRITICAL", "af21 af22 af23 cs3", &[18, 20, 22, 24]),
];

/// EF moved from voice to video, CS5 voice now, critical data keeping AF21.
const MOVED_MARKINGS: [(&str, &str, &[u8]); 3] = [
    ("VOICE", "cs5", &[40]),
    ("VIDEO", "af41 ef", &[34, 46]),
    ("CRITICAL", "af21", &[18]),
];

/// The template's own shares: voice, video, critical data.
const DEFAULT_SHARES: [u8; 3] = [10, 20, 25];

/// The lines `ios_qos_wan_edge` renders for `interface: Gi0/1`, the given
/// markings (as `DEFAULT_MARKINGS` gives them) and the given shares (voice,
/// video, critical data).
fn wan_edge(classes: [(&str, &str, &[u8]); 3], [voice, video, critical]: [u8; 3]) -> Vec<String> {
    let mut out = Vec::new();
    for (suffix, spelled, _) in classes {
        out.push(format!("class-map match-any WAN-EDGE-{suffix}"));
        out.push(format!(" match dscp {spelled}"));
    }
    for (suffix, _, codes) in classes {
        out.push(format!("class-map match-any WAN-EDGE-{suffix}"));
        out.extend(
            (0..64_u8)
                .filter(|code| !codes.contains(code))
                .map(|code| format!(" no match dscp {code}")),
        );
    }
    out.extend([
        "policy-map WAN-EDGE".to_string(),
        " class WAN-EDGE-VOICE".to_string(),
        format!("  priority percent {voice}"),
        "  exit".to_string(),
        " class WAN-EDGE-VIDEO".to_string(),
        format!("  bandwidth percent {video}"),
        "  exit".to_string(),
        " class WAN-EDGE-CRITICAL".to_string(),
        format!("  bandwidth percent {critical}"),
        "interface GigabitEthernet0/1".to_string(),
        " service-policy output WAN-EDGE".to_string(),
    ]);
    out
}

/// The markings the class map `name` matches in `config`, by name.
fn markings(config: &str, name: &str) -> Vec<String> {
    let mut found: Vec<String> = ConfigTree::parse(config, Syntax::Ios)
        .roots
        .iter()
        .filter(|node| {
            node.text.starts_with("class-map ") && node.text.split_whitespace().last() == Some(name)
        })
        .flat_map(|node| node.children.iter())
        .filter_map(|statement| statement.text.trim().strip_prefix("match dscp "))
        .flat_map(|values| values.split_whitespace().map(str::to_string))
        .collect();
    found.sort();
    found.dedup();
    found
}

// -------------------------------------------------------------- the reruns

#[tokio::test]
async fn the_wan_template_run_again_with_moved_markings_leaves_each_in_one_class_as_planned() {
    let devices = lab_nodes(&[("R1", "router")]).await;
    applied_with_the_guard(
        &devices,
        "R1",
        &wan_edge(DEFAULT_MARKINGS, DEFAULT_SHARES),
        // Nothing is known of the router's ports yet, so QoS on one is taken
        // for QoS on an uplink: high risk, and the switch goes with it.
        Guard::Planned,
        "the defaults",
    )
    .await;
    applied_with_the_guard(
        &devices,
        "R1",
        &wan_edge(MOVED_MARKINGS, DEFAULT_SHARES),
        // Collected by now, the port is known not to be an uplink.
        Guard::Asked,
        "markings moved",
    )
    .await;
    let running = devices.running("R1");
    for (class, wanted) in [
        ("WAN-EDGE-VOICE", vec!["cs5"]),
        ("WAN-EDGE-VIDEO", vec!["af41", "ef"]),
        ("WAN-EDGE-CRITICAL", vec!["af21"]),
    ] {
        assert_eq!(markings(&running, class), wanted, "{class} in:\n{running}");
    }
}

/// A run that moves share from critical data to voice: 10/20/60 to 50/20/20.
/// It ends at 90 percent, but the template cannot know the shares the device
/// has, so it sets voice first, and after that line the policy would reserve
/// 130 percent. The device refuses a line after which a policy reserves more
/// than 99 percent ("cannot exceed 99 percent of the total bandwidth
/// available on the interface", Cisco, "Low Latency Queueing with Priority
/// Percentage Support") — with the markings the run moves already in. So the
/// plan sends critical data's line first: the run goes through as one change,
/// every line of it taken, and ends as it was rendered.
#[tokio::test]
async fn the_wan_template_run_again_to_move_share_to_voice_lowers_critical_data_first_and_is_applied()
 {
    let devices = lab_nodes(&[("R1", "router")]).await;
    applied_with_the_guard(
        &devices,
        "R1",
        &wan_edge(DEFAULT_MARKINGS, [10, 20, 60]),
        Guard::Planned,
        "critical data at 60 percent",
    )
    .await;
    let change = applied_with_the_guard(
        &devices,
        "R1",
        &wan_edge(MOVED_MARKINGS, [50, 20, 20]),
        Guard::Asked,
        "share moved to voice",
    )
    .await;
    let sent = commands(&change);
    let at = |line: &str| {
        sent.iter()
            .position(|sent| sent == line)
            .unwrap_or_else(|| panic!("`{line}` is not in {sent:#?}"))
    };
    let lowered = at("class WAN-EDGE-CRITICAL");
    assert_eq!(sent[lowered + 1], "bandwidth percent 20", "{sent:#?}");
    assert!(lowered < at("priority percent 50"), "{sent:#?}");
    let warnings = plan(&change)["warnings"].to_string();
    assert!(
        warnings.contains("These lines are sent in another order than they were given")
            && warnings.contains("would reserve 130 percent"),
        "the plan says its order is not the template's: {warnings}"
    );

    let running = devices.running("R1");
    let tree = ConfigTree::parse(&running, Syntax::Ios);
    for (class, share) in [
        ("WAN-EDGE-VOICE", "priority percent 50"),
        ("WAN-EDGE-VIDEO", "bandwidth percent 20"),
        ("WAN-EDGE-CRITICAL", "bandwidth percent 20"),
    ] {
        let class_line = format!("class {class}");
        assert!(
            tree.find(&["policy-map WAN-EDGE", class_line.as_str(), share])
                .is_some(),
            "no `{share}` for {class} in:\n{running}"
        );
    }
    for (class, wanted) in [
        ("WAN-EDGE-VOICE", vec!["cs5"]),
        ("WAN-EDGE-VIDEO", vec!["af41", "ef"]),
        ("WAN-EDGE-CRITICAL", vec!["af21"]),
    ] {
        assert_eq!(markings(&running, class), wanted, "{class} in:\n{running}");
    }
}

/// The same the other way: what a run takes from voice it takes first anyway,
/// so its lines are sent as the template renders them, and nothing is said of
/// their order.
#[tokio::test]
async fn the_wan_template_run_again_to_take_share_from_voice_is_sent_as_it_is_rendered() {
    let devices = lab_nodes(&[("R1", "router")]).await;
    applied_with_the_guard(
        &devices,
        "R1",
        &wan_edge(DEFAULT_MARKINGS, [50, 20, 20]),
        Guard::Planned,
        "voice at 50 percent",
    )
    .await;
    let lines = wan_edge(DEFAULT_MARKINGS, [10, 20, 60]);
    let change = applied_with_the_guard(
        &devices,
        "R1",
        &lines,
        Guard::Asked,
        "share taken from voice",
    )
    .await;
    let trimmed: Vec<String> = lines.iter().map(|line| line.trim().to_string()).collect();
    pretty_assertions::assert_eq!(commands(&change), trimmed);
    let warnings = plan(&change)["warnings"].to_string();
    assert!(!warnings.contains("another order"), "{warnings}");
}

#[tokio::test]
async fn the_access_port_template_re_marks_a_lab_switch_port_and_moves_it_to_trust_as_planned() {
    let devices = lab_nodes(&[("SW1", "switch")]).await;
    // `ios_qos_access_port_dscp` for `interface: Fa0/5`: mode `set`, `dscp:
    // ef`, `enable_qos: true`.
    applied_with_the_guard(
        &devices,
        "SW1",
        &texts(&[
            "mls qos",
            "policy-map MARK-DSCP-EF",
            " class class-default",
            "  set dscp ef",
            "interface FastEthernet0/5",
            " service-policy input MARK-DSCP-EF",
        ]),
        Guard::Planned,
        "marked EF",
    )
    .await;
    // Mode `set`, `dscp: cs5`, `current_policy: MARK-DSCP-EF`.
    applied_with_the_guard(
        &devices,
        "SW1",
        &texts(&[
            "policy-map MARK-DSCP-CS5",
            " class class-default",
            "  set dscp cs5",
            "interface FastEthernet0/5",
            " no service-policy input MARK-DSCP-EF",
            " service-policy input MARK-DSCP-CS5",
        ]),
        Guard::Asked,
        "marked CS5 instead",
    )
    .await;
    // Mode `trust`, `current_policy: MARK-DSCP-CS5`.
    applied_with_the_guard(
        &devices,
        "SW1",
        &texts(&[
            "interface FastEthernet0/5",
            " no service-policy input MARK-DSCP-CS5",
            " mls qos trust dscp",
        ]),
        Guard::Asked,
        "trusted instead",
    )
    .await;
    let running = devices.running("SW1");
    let tree = ConfigTree::parse(&running, Syntax::Ios);
    let port = tree
        .find(&["interface FastEthernet0/5"])
        .unwrap_or_else(|| panic!("no FastEthernet0/5 in:\n{running}"));
    let lines: Vec<&str> = port.children.iter().map(|line| line.text.trim()).collect();
    assert!(lines.contains(&"mls qos trust dscp"), "{running}");
    assert!(
        !lines.iter().any(|line| line.starts_with("service-policy")),
        "{running}"
    );
    assert!(tree.find(&["mls qos"]).is_some(), "{running}");
}
