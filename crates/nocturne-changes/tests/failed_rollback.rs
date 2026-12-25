//! A rollback that cannot put a device back, and the order that lets one
//! that can.
//!
//! review:qos-sim ran the WAN template again on a lab router whose policy had
//! a class added by hand. The router refused the change half way, as IOS
//! does (the policy may not reserve more than 99 percent after any line);
//! the plan's own rollback raised voice before it lowered video and was
//! refused too, the second pass worked out from the router the same — and
//! then the dead-man switch was disarmed, throwing away the one way back
//! that was left. Here, through `App::rpc`:
//!
//! * a rollback that moves share back lowers before it raises, and puts the
//!   router back exactly — also when shares change unit between percent and
//!   kbit/s, and when what a share is carved from (a port's `bandwidth`, a
//!   shaper) was cut or set, which goes back first when the share needs it; a
//!   shaper is taken away by its whole line;
//! * the way there is put in such an order too: an intended configuration's
//!   commands, and the lines of a template run again, whose order is the only
//!   thing wrong with them;
//! * lines no order helps are refused before anything is sent, with the way
//!   past them: the reproduction itself, whose shares end over 99 percent, and
//!   shares given in another unit one class at a time;
//! * what a share in kbit/s has to fit in is the device's to say: a plan that
//!   does not fit by the rates the configuration gives warns, the router
//!   refuses the line, and the change is undone;
//! * a rollback that cannot finish leaves the dead-man switch armed, saves
//!   nothing and says when the device will reload — by Nocturne's clock, and
//!   by the device's own where it said — on a lab router, whose reload then
//!   brings it back as it was saved, and on the fake switch, also after a
//!   session lost in the middle of the change.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::testing;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use nocturne_netsim::Lab as SimLab;
use nocturne_transport::{Connection, ConnectionInfo, Input, Output, TransportKind};
use parking_lot::Mutex;
use serde_json::{Value, json};

// ------------------------------------------------------------ the simulator

/// Simulated routers, served to the pipeline as lab devices the way the lab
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
                    // in the lab.
                    _ = tokio::time::sleep(Duration::from_millis(10)) => sim.lock().advance(10_000),
                }
            }
            sim.lock().console_close(console);
            let _ = backend.output.send(Output::Closed { reason: None }).await;
        });
        Ok(connection)
    }
}

struct Routers {
    lab: testing::Lab,
    sim: Arc<Mutex<SimLab>>,
    ids: Vec<(String, String)>,
}

impl Routers {
    fn app(&self) -> &App {
        &self.lab.app
    }

    fn id(&self, name: &str) -> String {
        self.ids
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("no router `{name}`"))
    }

    fn running(&self, name: &str) -> String {
        let sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the router");
        sim.running_config(node).expect("its configuration")
    }

    fn exec(&self, name: &str, command: &str) -> String {
        let mut sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the router");
        sim.exec(node, command).expect("the command")
    }

    /// What the router would come back with after a reload.
    fn startup(&self, name: &str) -> String {
        let sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the router");
        sim.startup_config(node).expect("its saved configuration")
    }

    /// Typed at the router's own console, outside the change pipeline.
    fn by_hand(&self, name: &str, lines: &[String]) {
        let mut sim = self.sim.lock();
        let node = sim.node_by_name(name).expect("the router");
        let outcome = sim.configure(node, lines).expect("configuration mode");
        assert!(
            outcome.ok,
            "the router refused a line typed by hand: {:#?}",
            outcome.lines
        );
    }
}

/// Simulated routers, as lab devices driven with the `cisco_ios` device type,
/// their configuration saved as on any router in service: one with nothing
/// saved gets no reload timer.
async fn routers(names: &[&str]) -> Routers {
    let routers = routers_out_of_the_box(names).await;
    for name in names {
        routers.exec(name, "write memory");
    }
    routers
}

/// The same with nothing ever saved on them.
async fn routers_out_of_the_box(names: &[&str]) -> Routers {
    let mut builder = testing::builder();
    nocturne_changes::init(&mut builder);
    let lab = testing::lab(builder, &[]).await;
    let mut sim = SimLab::new("rollback");
    for name in names {
        sim.add_node("router", Some(name), 0.0, 0.0)
            .unwrap_or_else(|err| panic!("a router: {err}"));
    }
    sim.settle(30_000_000);
    let sim = Arc::new(Mutex::new(sim));
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(Simulator { lab: sim.clone() }));
    let mut ids = Vec::new();
    for name in names {
        let device = lab
            .app
            .rpc(
                "devices.create",
                json!({"name": name, "profile": "cisco_ios", "site": "Lab",
                       "lab": {"lab_id": "rollback", "node": name}}),
            )
            .await
            .expect("a lab router");
        ids.push((
            name.to_string(),
            device["id"].as_str().expect("id").to_string(),
        ));
    }
    Routers { lab, sim, ids }
}

// ---------------------------------------------------------------- helpers

fn texts(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

fn lines(lines: &[String]) -> Value {
    json!({"type": "lines", "lines": lines})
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

fn error_of(change: &Value) -> String {
    change["targets"][0]["result"]["error"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The step called `name` in the first target; the test fails when there is
/// none.
fn step<'a>(change: &'a Value, name: &str) -> &'a Value {
    change["targets"][0]["result"]["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["name"] == name))
        .unwrap_or_else(|| panic!("no `{name}` step:{}", story(change)))
}

/// The WAN policy as the template puts it on `GigabitEthernet0/1`, with the
/// given shares for voice, video and critical data — and, when `other` is
/// given, the class somebody added to it by hand.
fn wan_policy(voice: u32, video: u32, critical: u32, other: Option<u32>) -> Vec<String> {
    let mut out = texts(&[
        "class-map match-any WAN-EDGE-VOICE",
        " match dscp ef",
        "class-map match-any WAN-EDGE-VIDEO",
        " match dscp af41 af42 af43",
        "class-map match-any WAN-EDGE-CRITICAL",
        " match dscp af21 af22 af23 cs3",
        "class-map match-any OTHER",
        " match dscp cs1",
        "policy-map WAN-EDGE",
        " class WAN-EDGE-VOICE",
    ]);
    out.push(format!("  priority percent {voice}"));
    out.push(" class WAN-EDGE-VIDEO".into());
    out.push(format!("  bandwidth percent {video}"));
    out.push(" class WAN-EDGE-CRITICAL".into());
    out.push(format!("  bandwidth percent {critical}"));
    if let Some(other) = other {
        out.push(" class OTHER".into());
        out.push(format!("  bandwidth percent {other}"));
    }
    out.extend(texts(&[
        "interface GigabitEthernet0/1",
        " service-policy output WAN-EDGE",
    ]));
    out
}

/// The lines `ios_qos_wan_edge` renders for `interface: Gi0/1`, its default
/// markings and the given shares (written out as in
/// `tests/qos_template_reruns.rs`: a feature crate does not link another).
fn wan_template(voice: u32, video: u32, critical: u32) -> Vec<String> {
    let classes: [(&str, &str, &[u8]); 3] = [
        ("VOICE", "ef", &[46]),
        ("VIDEO", "af41 af42 af43", &[34, 36, 38]),
        ("CRITICAL", "af21 af22 af23 cs3", &[18, 20, 22, 24]),
    ];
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

/// The shares of `policy-map WAN-EDGE` in `config`, class by class.
fn shares(config: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut class = None;
    let mut inside = false;
    for line in config.lines() {
        if !line.starts_with(' ') {
            inside = line == "policy-map WAN-EDGE";
            continue;
        }
        if !inside {
            continue;
        }
        let text = line.trim();
        if let Some(name) = text.strip_prefix("class ") {
            class = Some(name.to_string());
        } else if text.starts_with("priority") || text.starts_with("bandwidth") {
            out.push((class.clone().unwrap_or_default(), text.to_string()));
        }
    }
    out
}

/// `2026-12-04 14:05:12` → seconds since 1970, worked out here (the days of
/// a civil date, Howard Hinnant's `days_from_civil`) and not with the code
/// under test.
fn epoch_seconds(text: &str) -> i64 {
    let number = |range: std::ops::Range<usize>| -> i64 {
        text[range]
            .parse()
            .unwrap_or_else(|_| panic!("`{text}` is not a time"))
    };
    let (year, month, day) = (number(0..4), number(5..7), number(8..10));
    let (hour, minute, second) = (number(11..13), number(14..16), number(17..19));
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + of_cycle - 719_468;
    days * 86_400 + hour * 3600 + minute * 60 + second
}

/// The time the words give for the reload, by Nocturne's clock, in seconds
/// since 1970.
fn reload_by_nocturne(words: &str) -> i64 {
    let marker = " UTC by Nocturne's clock";
    let end = words
        .find(marker)
        .unwrap_or_else(|| panic!("no time by Nocturne's clock in: {words}"));
    epoch_seconds(&words[end - "2026-12-04 14:05:12".len()..end])
}

/// What a person is told once the rollback has failed with the dead-man
/// switch armed for `minutes`, armed between `started` and `finished` (ms).
fn says_when_it_reloads(words: &str, minutes: i64, started: i64, finished: i64) {
    let at = reload_by_nocturne(words);
    assert!(
        started / 1000 + minutes * 60 <= at && at <= finished / 1000 + minutes * 60,
        "the reload is not {minutes} minutes after the guard was armed: {words}"
    );
    for says in [
        "comes back with its saved",
        "Nothing has been saved",
        "only once the configuration has been put right by hand",
        "`reload cancel`",
    ] {
        assert!(words.contains(says), "`{says}` is not in: {words}");
    }
}

// --------------------------------------------- the order of a policy's shares

/// The reproduction's way back, through the rollback inside an apply: a
/// change moves share from voice to video on a policy with a class added by
/// hand, and fails its checks. Going back, video has to come down before
/// voice goes up (110 percent the other way, which the router refuses).
#[tokio::test]
async fn a_rollback_that_moves_share_back_lowers_before_it_raises_and_puts_the_router_back() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand("R1", &wan_policy(30, 10, 10, Some(20)));
    let before = r.running("R1");

    let change = planned(
        app,
        &r.id("R1"),
        lines(&texts(&[
            "policy-map WAN-EDGE",
            " class WAN-EDGE-VOICE",
            "  priority percent 10",
            "  exit",
            " class WAN-EDGE-VIDEO",
            "  bandwidth percent 50",
        ])),
        // Nothing answers there: the checks fail once the shares are moved.
        json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
    )
    .await;
    let back = rollback(&change);
    let at = |line: &str| {
        back.iter()
            .position(|sent| sent == line)
            .unwrap_or_else(|| panic!("`{line}` is not in {back:#?}"))
    };
    assert!(
        at("bandwidth percent 10") < at("priority percent 30"),
        "video comes down before voice goes up: {back:#?}"
    );

    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert_eq!(
        step(&change, "rollback")["detail"],
        "the running configuration is back to what it was before the change",
        "{}",
        story(&change)
    );
    let after = r.running("R1");
    pretty_assertions::assert_eq!(canonical(&after), canonical(&before));
    assert_eq!(
        shares(&after),
        [
            ("WAN-EDGE-VOICE", "priority percent 30"),
            ("WAN-EDGE-VIDEO", "bandwidth percent 10"),
            ("WAN-EDGE-CRITICAL", "bandwidth percent 10"),
            ("OTHER", "bandwidth percent 20"),
        ]
        .map(|(class, line)| (class.to_string(), line.to_string()))
    );
    assert!(steps(&change).iter().any(|name| name == "disarm guard"));
    assert_eq!(r.exec("R1", "show reload"), "No reload is scheduled.\n");
}

/// The same across sections: a share in kbit/s is carved from the
/// interface's `bandwidth`. A change that cut both and then failed its
/// checks went back by raising the share first (a policy map comes before
/// the interface), while the port still had the smaller rate; the router
/// refused it (`I/f … requested bandwidth 15000 (kbps) Available only 9900
/// (kbps)`), twice.
#[tokio::test]
async fn a_rollback_raises_the_interface_bandwidth_before_the_share_carved_from_it() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand(
        "R1",
        &texts(&[
            "class-map match-any BULK",
            " match dscp cs1",
            "policy-map P",
            " class BULK",
            "  bandwidth 15000",
            "interface GigabitEthernet0/1",
            " bandwidth 20000",
            " service-policy output P",
        ]),
    );
    let before = r.running("R1");
    let change = planned(
        app,
        &r.id("R1"),
        lines(&texts(&[
            "policy-map P",
            " class BULK",
            "  bandwidth 5000",
            "  exit",
            " exit",
            "interface GigabitEthernet0/1",
            " bandwidth 10000",
        ])),
        json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
    )
    .await;
    let back = rollback(&change);
    let at = |line: &str| {
        back.iter()
            .position(|sent| sent == line)
            .unwrap_or_else(|| panic!("`{line}` is not in {back:#?}"))
    };
    assert!(at("bandwidth 20000") < at("bandwidth 15000"), "{back:#?}");

    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert_eq!(
        step(&change, "rollback")["detail"],
        "the running configuration is back to what it was before the change",
        "{}",
        story(&change)
    );
    pretty_assertions::assert_eq!(canonical(&r.running("R1")), canonical(&before));
    assert_eq!(r.exec("R1", "show reload"), "No reload is scheduled.\n");
}

/// A rate that is taken away rather than changed: without its `bandwidth` a
/// port shares out its own rate, and without its `shape` a class gives the
/// policy inside it the rate above it — figures the configuration does not
/// give, larger here. A change that set one and cut the kbit/s share carved
/// from it went back by raising the share while the smaller figure was still
/// there; the router refused it (`… Available only 9900 (kbps)`), and the
/// pass worked out from it, the same.
#[tokio::test]
async fn a_rollback_takes_a_rate_away_before_it_raises_a_share_that_needs_the_room() {
    let r = routers(&["R1", "R2"]).await;
    let app = r.app();
    let cases = [
        (
            "R1",
            texts(&[
                "class-map match-any BULK",
                " match dscp cs1",
                "policy-map P",
                " class BULK",
                "  bandwidth 150000",
                "interface GigabitEthernet0/1",
                " service-policy output P",
            ]),
            texts(&[
                "policy-map P",
                " class BULK",
                "  bandwidth 5000",
                "  exit",
                " exit",
                "interface GigabitEthernet0/1",
                " bandwidth 10000",
            ]),
            ("no bandwidth", "bandwidth 150000"),
        ),
        (
            "R2",
            texts(&[
                "class-map match-any BULK",
                " match dscp cs1",
                "policy-map CHILD",
                " class BULK",
                "  bandwidth 15000",
                "policy-map PARENT",
                " class class-default",
                "  service-policy CHILD",
                "interface GigabitEthernet0/1",
                " service-policy output PARENT",
            ]),
            texts(&[
                "policy-map CHILD",
                " class BULK",
                "  bandwidth 5000",
                "  exit",
                " exit",
                "policy-map PARENT",
                " class class-default",
                "  shape average 10000000",
            ]),
            ("no shape average 10000000", "bandwidth 15000"),
        ),
    ];
    for (name, start, typed, (room, share)) in cases {
        r.by_hand(name, &start);
        let before = r.running(name);
        let change = planned(
            app,
            &r.id(name),
            lines(&typed),
            json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
        )
        .await;
        let back = rollback(&change);
        let at = |line: &str| {
            back.iter()
                .position(|sent| sent == line)
                .unwrap_or_else(|| panic!("{name}: `{line}` is not in {back:#?}"))
        };
        assert!(at(room) < at(share), "{name}: {back:#?}");

        let change = apply(app, &change).await;
        assert_eq!(
            target_state(&change),
            "rolled_back",
            "{name}:{}",
            story(&change)
        );
        assert_eq!(
            step(&change, "rollback")["detail"],
            "the running configuration is back to what it was before the change",
            "{name}:{}",
            story(&change)
        );
        pretty_assertions::assert_eq!(canonical(&r.running(name)), canonical(&before));
        assert_eq!(r.exec(name, "show reload"), "No reload is scheduled.\n");
    }
}

/// A priority class may give its rate in kbit/s beside bandwidth in percent.
/// A change that moved voice from percent to kbit/s and video the other way
/// was undone in class order — voice back to 60 percent while video still
/// held 40 — which the router refuses, and the plan said so. Which of the two
/// has to move first depends on the port's rate, which this configuration does
/// not give, so video's share is off while voice changes: voice is served all
/// along.
#[tokio::test]
async fn a_rollback_takes_a_share_off_while_another_crosses_from_kbit_s_to_percent() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand(
        "R1",
        &texts(&[
            "class-map match-any VOICE",
            " match dscp ef",
            "class-map match-any VIDEO",
            " match dscp af41",
            "policy-map P",
            " class VOICE",
            "  priority percent 60",
            " class VIDEO",
            "  bandwidth 3000",
            "interface GigabitEthernet0/1",
            " service-policy output P",
        ]),
    );
    let before = r.running("R1");
    let change = planned(
        app,
        &r.id("R1"),
        lines(&texts(&[
            "policy-map P",
            " class VOICE",
            "  priority 5000",
            "  exit",
            " class VIDEO",
            "  bandwidth percent 40",
        ])),
        json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
    )
    .await;
    let warnings = plan(&change)["warnings"].to_string();
    assert!(!warnings.contains("would be refused"), "{warnings}");
    assert!(
        warnings.contains(
            "Undoing this change: `policy-map P` gives shares in another unit (percent or kbit/s) than it did"
        ) && warnings.contains("`class VIDEO` is without its share for a moment"),
        "{warnings}"
    );
    let back = rollback(&change);
    let at = |line: &str| {
        back.iter()
            .position(|sent| sent == line)
            .unwrap_or_else(|| panic!("`{line}` is not in {back:#?}"))
    };
    assert!(
        at("no bandwidth") < at("priority percent 60")
            && at("priority percent 60") < at("bandwidth 3000"),
        "{back:#?}"
    );
    assert!(!back.contains(&"no priority".to_string()), "{back:#?}");

    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    pretty_assertions::assert_eq!(canonical(&r.running("R1")), canonical(&before));
    assert_eq!(r.exec("R1", "show reload"), "No reload is scheduled.\n");
}

/// A policy given in kbit/s instead of percent. The router takes one unit for
/// the bandwidth of a policy's classes, so the first class set in the new one
/// was refused beside the others — there, and on the way back, in the plan's
/// rollback and in the pass worked out from the router. The old shares go off
/// first, voice's excepted.
#[tokio::test]
async fn a_policy_moved_from_percent_to_kbit_s_gets_there_and_is_undone_without_a_line_refused() {
    let r = routers(&["R1", "R2"]).await;
    let app = r.app();
    let in_kbps = |config: &str| {
        let mut out = config.to_string();
        for (percent, kbps) in [
            ("priority percent 30", "priority 30000"),
            ("bandwidth percent 10", "bandwidth 10000"),
            ("bandwidth percent 20", "bandwidth 20000"),
        ] {
            assert!(out.contains(percent), "`{percent}` is not in {out}");
            out = out.replace(percent, kbps);
        }
        out
    };
    for (name, options, state) in [
        ("R1", json!({"guard_minutes": 5}), "applied"),
        // Nothing answers there: undone once the shares are in.
        (
            "R2",
            json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
            "rolled_back",
        ),
    ] {
        r.by_hand(name, &wan_policy(30, 10, 10, Some(20)));
        let before = r.running(name);
        let wanted = in_kbps(&before);
        let change = planned(
            app,
            &r.id(name),
            json!({"type": "intended", "config": wanted, "exact": true}),
            options,
        )
        .await;
        assert!(
            !commands(&change).contains(&"no priority".to_string()),
            "voice keeps its priority: {:#?}",
            commands(&change)
        );
        let change = apply(app, &change).await;
        assert_eq!(target_state(&change), state, "{name}:{}", story(&change));
        let refused: Vec<String> = change["targets"][0]["result"]["sent"]
            .as_array()
            .expect("the lines sent")
            .iter()
            .filter(|line| !line["error"].is_null())
            .map(|line| line.to_string())
            .collect();
        assert!(refused.is_empty(), "{name}: {refused:#?}");
        let now = r.running(name);
        let expected = if state == "applied" { &wanted } else { &before };
        pretty_assertions::assert_eq!(canonical(&now), canonical(expected));
    }
}

/// The same typed by hand, class by class: no order of those lines works, so
/// it is refused before anything is sent, naming the change to make first —
/// and that one, then the lines as they were, go through. A class the lines
/// leave in the old unit is named instead.
#[tokio::test]
async fn shares_typed_in_another_unit_are_refused_with_the_change_that_goes_first() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand("R1", &wan_policy(30, 10, 10, Some(20)));
    let before = r.running("R1");
    let typed = |classes: &[(&str, u32)]| {
        let mut out = vec!["policy-map WAN-EDGE".to_string()];
        for (class, kbps) in classes {
            out.push(format!(" class {class}"));
            out.push(format!("  bandwidth {kbps}"));
            out.push("  exit".into());
        }
        out
    };
    let preview = |typed: Vec<String>| {
        let intent = lines(&typed);
        let id = r.id("R1");
        async move {
            app.rpc(
                "changes.preview",
                json!({"device_id": id, "intent": intent}),
            )
            .await
        }
    };

    // Somebody's class stays in percent.
    let refused = preview(typed(&[
        ("WAN-EDGE-VIDEO", 10_000),
        ("WAN-EDGE-CRITICAL", 10_000),
    ]))
    .await
    .expect_err("two units in one policy");
    assert_eq!(refused.code, "invalid", "{refused}");
    for says in [
        "`bandwidth 10000` would be refused by `R1`",
        "the device takes one unit, percent or kbit/s, for the bandwidth of all the classes of a policy",
        "once every line of this change is in, `class OTHER` keeps `bandwidth percent 20`",
        "give all of them their bandwidth in one unit",
    ] {
        assert!(
            refused.message.contains(says),
            "`{says}` is not in: {}",
            refused.message
        );
    }

    let all = typed(&[
        ("WAN-EDGE-VIDEO", 10_000),
        ("WAN-EDGE-CRITICAL", 10_000),
        ("OTHER", 20_000),
    ]);
    let refused = preview(all.clone()).await.expect_err("one at a time");
    for says in [
        "no order of these lines works",
        "first `policy-map WAN-EDGE / class WAN-EDGE-CRITICAL / no bandwidth`, `policy-map WAN-EDGE / class OTHER / no bandwidth`, then this one",
    ] {
        assert!(
            refused.message.contains(says),
            "`{says}` is not in: {}",
            refused.message
        );
    }
    pretty_assertions::assert_eq!(canonical(&r.running("R1")), canonical(&before));

    for step in [
        texts(&[
            "policy-map WAN-EDGE",
            " class WAN-EDGE-CRITICAL",
            "  no bandwidth",
            "  exit",
            " class OTHER",
            "  no bandwidth",
        ]),
        all,
    ] {
        let change = planned(app, &r.id("R1"), lines(&step), json!({"guard_minutes": 5})).await;
        let change = apply(app, &change).await;
        assert_eq!(target_state(&change), "applied", "{}", story(&change));
    }
    assert_eq!(
        shares(&r.running("R1")),
        [
            ("WAN-EDGE-VOICE", "priority percent 30"),
            ("WAN-EDGE-VIDEO", "bandwidth 10000"),
            ("WAN-EDGE-CRITICAL", "bandwidth 10000"),
            ("OTHER", "bandwidth 20000"),
        ]
        .map(|(class, line)| (class.to_string(), line.to_string()))
    );
}

/// What a share in kbit/s has to fit in is the rate of the place it applies
/// in, and what counts there is the device's own. So a plan that does not fit
/// by the configuration's figures is not refused: it says what does not fit,
/// and the router's own refusal — which the driver knows — undoes the change.
#[tokio::test]
async fn a_share_in_kbit_s_that_does_not_fit_is_said_in_the_plan_and_undone_when_the_router_refuses_it()
 {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand(
        "R1",
        &texts(&[
            "class-map match-any BULK",
            " match dscp cs1",
            "policy-map P",
            " class BULK",
            "  bandwidth 5000",
            "interface GigabitEthernet0/1",
            " bandwidth 10000",
            " service-policy output P",
        ]),
    );
    let before = r.running("R1");
    let typed = |kbps: u32| {
        lines(&texts(&[
            "policy-map P",
            " class BULK",
            &format!("  bandwidth {kbps}"),
        ]))
    };
    let fits = planned(app, &r.id("R1"), typed(9_000), json!({"guard_minutes": 5})).await;
    let warnings = plan(&fits)["warnings"].to_string();
    assert!(!warnings.contains("needs"), "{warnings}");

    let change = planned(app, &r.id("R1"), typed(12_000), json!({"guard_minutes": 5})).await;
    let warnings = plan(&change)["warnings"].to_string();
    for says in [
        "`policy-map P / class BULK / bandwidth 12000` needs 12000 kbit/s where `interface GigabitEthernet0/1 / bandwidth 10000` leaves 9900",
        "`R1` may refuse that line, and the change is then rolled back",
    ] {
        assert!(warnings.contains(says), "`{says}` is not in: {warnings}");
    }
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert!(
        error_of(&change).contains("requested bandwidth 12000 (kbps) Available only 9900 (kbps)"),
        "{}",
        error_of(&change)
    );
    pretty_assertions::assert_eq!(canonical(&r.running("R1")), canonical(&before));
}

/// A shaper put on a class that stays is taken off again by its whole line.
/// The way back used to say `no shape average`, which the router refuses
/// without the rate, so every change that added a shaper, undone, stopped
/// there.
#[tokio::test]
async fn a_rollback_takes_a_shaper_away_by_its_whole_line() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand(
        "R1",
        &texts(&[
            "class-map match-any BULK",
            " match dscp cs1",
            "policy-map CHILD",
            " class BULK",
            "  bandwidth 5000",
            "policy-map PARENT",
            " class class-default",
            "  service-policy CHILD",
            "interface GigabitEthernet0/1",
            " service-policy output PARENT",
        ]),
    );
    let before = r.running("R1");
    let change = planned(
        app,
        &r.id("R1"),
        lines(&texts(&[
            "policy-map PARENT",
            " class class-default",
            "  shape average 20000000",
        ])),
        json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
    )
    .await;
    assert!(
        rollback(&change).contains(&"no shape average 20000000".to_string()),
        "{:#?}",
        rollback(&change)
    );

    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    pretty_assertions::assert_eq!(canonical(&r.running("R1")), canonical(&before));
    assert_eq!(r.exec("R1", "show reload"), "No reload is scheduled.\n");
}

/// The reproduction itself: the WAN template run again with 10/50/30 over a
/// policy with a class added by hand at 20. Every line in, it would reserve
/// 110 percent; the router refuses the line that gets there, and the change
/// would have been left half made. It is refused before anything is sent,
/// saying what is over and what to do.
#[tokio::test]
async fn the_wan_template_run_again_over_a_class_added_by_hand_is_refused_at_planning() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand("R1", &wan_policy(30, 10, 10, Some(20)));
    let before = r.running("R1");

    let typed = wan_template(10, 50, 30);
    let refused = app
        .rpc(
            "changes.preview",
            json!({"device_id": r.id("R1"), "intent": lines(&typed)}),
        )
        .await
        .expect_err("110 percent once the critical share is in");
    assert_eq!(refused.code, "invalid", "{refused}");
    for says in [
        "`bandwidth percent 30` would be refused by `R1`",
        "would reserve 110 percent (WAN-EDGE-VOICE 10, WAN-EDGE-VIDEO 50, WAN-EDGE-CRITICAL 30, OTHER 20)",
        "the device takes 99 percent at most",
        "still reserve 110 percent once every line of this change is in",
        "OTHER keeps 20",
    ] {
        assert!(
            refused.message.contains(says),
            "`{says}` is not in: {}",
            refused.message
        );
    }
    let details = refused.details.clone().expect("the line");
    assert_eq!(details["line"], "bandwidth percent 30");
    let index = details["index"].as_u64().expect("its index") as usize;
    assert_eq!(typed[index].trim(), "bandwidth percent 30");

    // Planned as a change, it stays a draft and nothing reaches the router.
    let created = app
        .rpc(
            "changes.create",
            json!({"title": "WAN template again", "targets": [{"device_id": r.id("R1"), "intent": lines(&typed)}],
                   "options": {"guard_minutes": 5}}),
        )
        .await
        .expect("create");
    let planning = try_job(app, "changes.plan", json!({"id": created["id"]}))
        .await
        .expect("a planning job");
    assert_eq!(planning.state, nocturne_app::jobs::JobState::Failed);
    let draft = app
        .rpc("changes.get", json!({"id": created["id"]}))
        .await
        .expect("get");
    assert_eq!(draft["state"], "draft");
    assert_eq!(canonical(&r.running("R1")), canonical(&before));
    assert_eq!(r.exec("R1", "show reload"), "No reload is scheduled.\n");
}

/// The WAN template run again to move share from critical data to voice: it
/// ends at 90 percent, but it sets voice first and would pass through 130. The
/// plan sends critical data's line first and says so; its checks fail, and
/// the way back moves the share back without going over either.
#[tokio::test]
async fn a_re_run_that_moves_share_to_an_earlier_class_is_put_in_order_and_undone_exactly() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    r.by_hand("R1", &wan_policy(10, 20, 60, None));
    let before = r.running("R1");

    let typed = wan_template(50, 20, 20);
    let change = planned(
        app,
        &r.id("R1"),
        lines(&typed),
        json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
    )
    .await;
    let sent = commands(&change);
    assert_eq!(
        sent[..5],
        texts(&[
            "policy-map WAN-EDGE",
            "class WAN-EDGE-CRITICAL",
            "bandwidth percent 20",
            "exit",
            "exit",
        ]),
        "what makes room goes first"
    );
    // The same lines, none more and none less.
    let setting = |lines: &[String]| {
        let mut kept: Vec<String> = lines
            .iter()
            .map(|line| line.trim().to_string())
            .filter(|line| {
                line != "exit" && !line.starts_with("policy-map ") && !line.starts_with("class ")
            })
            .collect();
        kept.sort();
        kept
    };
    pretty_assertions::assert_eq!(setting(&sent), setting(&typed));
    let warnings = plan(&change)["warnings"].to_string();
    for says in [
        "These lines are sent in another order than they were given",
        "after `priority percent 50` `policy-map WAN-EDGE` would reserve 130 percent (WAN-EDGE-VOICE 50, WAN-EDGE-VIDEO 20, WAN-EDGE-CRITICAL 60), and the device takes 99 percent at most",
        "what makes room goes first (`policy-map WAN-EDGE / class WAN-EDGE-CRITICAL / bandwidth percent 20`)",
    ] {
        assert!(warnings.contains(says), "`{says}` is not in: {warnings}");
    }

    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert_eq!(
        step(&change, "apply")["ok"],
        true,
        "every line was taken: {}",
        story(&change)
    );
    assert_eq!(
        step(&change, "rollback")["detail"],
        "the running configuration is back to what it was before the change",
        "{}",
        story(&change)
    );
    pretty_assertions::assert_eq!(canonical(&r.running("R1")), canonical(&before));
    assert_eq!(r.exec("R1", "show reload"), "No reload is scheduled.\n");
}

// ------------------------------------------------ a rollback that cannot finish

/// vty lines 5 to 15 do not exist on a router until they are named, and the
/// engine never takes a `line vty` section away by itself (it is how people
/// get in). A change that creates them and then fails its checks cannot be
/// rolled back by the pipeline: what puts the router back is its reload
/// timer, so it has to stay armed — and the person has to be told when it
/// fires, by the router's clock and by Nocturne's, and what not to do.
#[tokio::test]
async fn a_rollback_a_lab_router_cannot_finish_leaves_its_reload_timer_armed_to_put_it_back() {
    let r = routers(&["R1"]).await;
    let app = r.app();
    // Saved, so that what the reload comes back with is what it had.
    r.exec("R1", "write memory");
    let before = r.running("R1");

    let change = planned(
        app,
        &r.id("R1"),
        lines(&texts(&["line vty 5 15", " exec-timeout 30 0"])),
        json!({"guard_minutes": 5, "verify": {"pings": ["192.0.2.250"]}}),
    )
    .await;
    let started = now_ms();
    let change = apply(app, &change).await;
    let finished = now_ms();
    assert_eq!(
        target_state(&change),
        "rollback_failed",
        "{}",
        story(&change)
    );
    assert_eq!(change["state"], "failed");

    // Left armed, and said so; nothing cancelled it, nothing saved.
    let names = steps(&change);
    assert!(
        !names
            .iter()
            .any(|name| name == "disarm guard" || name == "save"),
        "{}",
        story(&change)
    );
    let guard = step(&change, "guard");
    assert_eq!(guard["ok"], true, "{}", story(&change));
    let scheduled = r.exec("R1", "show reload");
    assert!(
        scheduled.starts_with("Reload scheduled for "),
        "the reload timer is still armed: {scheduled}"
    );
    assert_eq!(
        canonical(&r.startup("R1")),
        canonical(&before),
        "the change was not saved"
    );
    assert_ne!(canonical(&r.running("R1")), canonical(&before));

    // The words: what failed, what is left, when it reloads by both clocks.
    let error = error_of(&change);
    for words in [&error, guard["detail"].as_str().unwrap_or_default()] {
        says_when_it_reloads(words, 5, started, finished);
        // The router's own words when it was armed, by its clock (the lab's
        // routers start in 1993, as IOS does with no clock set).
        assert!(
            words.contains("`Reload scheduled for ") && words.contains(" 1993 (in 5 minutes)"),
            "the router's own time is not given: {words}"
        );
    }
    assert!(error.contains("The rollback failed"), "{error}");
    assert!(error.contains("`line vty 5 15`"), "what is left: {error}");

    // And it does: the router reloads into what was saved before the change.
    {
        let mut sim = r.sim.lock();
        sim.advance(6 * 60 * 1_000_000);
        sim.settle(30_000_000);
    }
    assert_eq!(
        canonical(&r.running("R1")),
        canonical(&before),
        "the reload put the router back"
    );
}

/// A reload is a way back only to what is saved. A router that was never saved
/// would come back empty, which is worse than any change that went wrong: no
/// timer is armed on it, not for the risk and not because one was asked for.
/// The plan says so, and how to have one.
#[tokio::test]
async fn a_router_with_nothing_saved_gets_no_reload_timer_because_it_would_come_back_empty() {
    let r = routers_out_of_the_box(&["R1"]).await;
    let app = r.app();
    assert_eq!(
        r.exec("R1", "show startup-config").trim(),
        "startup-config is not present"
    );
    let warnings = |change: &Value| {
        plan(change)["warnings"]
            .as_array()
            .expect("the plan's warnings")
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    };
    let why = "Nothing is saved on `R1`: its reload timer would bring it back empty, so this change arms none. Save the running configuration and plan again to have a dead-man switch.";

    // Asked for, on a change with hardly any risk.
    let asked = planned(
        app,
        &r.id("R1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    assert!(plan(&asked)["guard"].is_null(), "{}", plan(&asked));
    assert!(warnings(&asked).contains(why), "{}", warnings(&asked));

    // By the risk, on a change to the way in — one whose rollback cannot
    // finish, which is when an armed timer is left to fire.
    let vty = lines(&texts(&["line vty 5 15", " exec-timeout 30 0"]));
    let pings = json!({"verify": {"pings": ["192.0.2.250"]}});
    let change = planned(app, &r.id("R1"), vty.clone(), pings.clone()).await;
    assert!(plan(&change)["guard"].is_null(), "{}", plan(&change));
    let said = warnings(&change);
    assert!(said.contains(why), "{said}");
    assert!(
        said.contains("if it cuts the session, the device will not undo it by itself"),
        "{said}"
    );
    assert!(
        !said.contains("guard_minutes"),
        "no setting arms one here: {said}"
    );
    let reasons = plan(&change)["risk"]["reasons"].to_string();
    assert!(
        reasons.contains("nothing is saved on this device for a dead-man switch to go back to, so a change that cuts the session cannot undo itself"),
        "{reasons}"
    );

    let applied = apply(app, &change).await;
    assert_eq!(
        target_state(&applied),
        "rollback_failed",
        "{}",
        story(&applied)
    );
    let scheduled = r.exec("R1", "show reload");
    assert!(
        !scheduled.contains("Reload scheduled"),
        "nothing is going to take the router's configuration away: {scheduled}"
    );
    let left = r.running("R1");
    {
        let mut sim = r.sim.lock();
        sim.advance(30 * 60 * 1_000_000);
        sim.settle(30_000_000);
    }
    assert_eq!(canonical(&r.running("R1")), canonical(&left));

    // Saved, it has something to come back with.
    r.exec("R1", "write memory");
    let again = planned(app, &r.id("R1"), vty, pings).await;
    assert_eq!(plan(&again)["guard"]["name"], "reload timer");
    assert!(
        !warnings(&again).contains("saved"),
        "what it runs is what it has saved: {}",
        warnings(&again)
    );
}

/// A low-risk change to a port.
fn desk_change() -> Value {
    json!({"type": "lines", "lines": [
        "interface GigabitEthernet0/2",
        "description desk 14",
        "exit",
    ]})
}

/// The same on the fake switch, with the cause made by hand: the change fails
/// its ping, and the switch refuses the line that would put the old
/// description back, in the plan's rollback and in the pass worked out from
/// the switch.
#[tokio::test]
async fn a_rollback_the_device_refuses_leaves_the_dead_man_switch_armed_and_says_when_it_fires() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10, "verify": {"pings": ["192.0.2.7"]}}),
    )
    .await;
    lab.fake("SW1").with(|state| {
        state.unreachable.push("192.0.2.7".into());
        state.reject.push("desk 12".into());
    });
    let started = now_ms();
    let applied = apply(app, &change).await;
    let finished = now_ms();
    assert_eq!(
        target_state(&applied),
        "rollback_failed",
        "{}",
        story(&applied)
    );
    assert_eq!(applied["state"], "failed");
    assert_eq!(step(&applied, "guard")["ok"], true);
    assert!(
        !steps(&applied).iter().any(|name| name == "disarm guard"),
        "{}",
        story(&applied)
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10), "the guard is still armed");
        assert_eq!(state.reload_cancelled, 0, "and was never cancelled");
        assert!(!state.saved(), "nothing was saved");
    });
    let seen = lab.fake("SW1").seen();
    assert!(
        !seen
            .iter()
            .any(|line| line == "reload cancel" || line == "write memory"),
        "{seen:?}"
    );

    let error = error_of(&applied);
    says_when_it_reloads(&error, 10, started, finished);
    for says in [
        "The rollback failed",
        "`interface GigabitEthernet0/2 / description desk 12`",
        // The switch's own words when it was armed.
        "`Reload scheduled in 10 minutes`",
    ] {
        assert!(error.contains(says), "`{says}` is not in: {error}");
    }
}

/// The session is lost in the middle of the change; the switch answers again,
/// and the rollback cannot finish there either. The reload timer is what is
/// left, so it stays armed.
#[tokio::test]
async fn a_rollback_that_fails_after_a_lost_session_leaves_the_dead_man_switch_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    lab.fake("SW1").with(|state| {
        state.drop_on = Some("switchport voice vlan 20".into());
        state.reject.push("desk 12".into());
    });
    let change = planned(
        app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": [
            "interface GigabitEthernet0/2",
            "description desk 14",
            "switchport voice vlan 20",
            "exit",
        ]}),
        json!({"guard_minutes": 10}),
    )
    .await;
    let started = now_ms();
    let applied = apply(app, &change).await;
    let finished = now_ms();
    assert_eq!(
        target_state(&applied),
        "rollback_failed",
        "{}",
        story(&applied)
    );
    assert!(steps(&applied).iter().any(|name| name == "reconnect"));
    assert!(
        !steps(&applied).iter().any(|name| name == "disarm guard"),
        "{}",
        story(&applied)
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10), "the guard is still armed");
        assert_eq!(state.reload_cancelled, 0);
        assert!(!state.saved());
    });
    let error = error_of(&applied);
    assert!(error.contains("session was lost"), "{error}");
    says_when_it_reloads(&error, 10, started, finished);
}
