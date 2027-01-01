//! TEMPORARY probes of a verifier. Never part of the track.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use nocturne_app::App;
use serde_json::{Value, json};

use crate::clock::{Clock, VirtualClock};
use crate::model::Severity;
use crate::state::MonitorState;
use crate::testing::{FakeProbe, FakeSnmp, Harness, HostState};

fn app_at(dir: &Path, clock: Arc<dyn Clock>, probe: Arc<FakeProbe>) -> App {
    let mut builder = nocturne_app::AppBuilder::new(nocturne_app::AppConfig::at(dir)).unwrap();
    nocturne_app::init(&mut builder);
    crate::init(&mut builder);
    builder.state(MonitorState::fake(clock, probe, Arc::new(FakeSnmp::default())));
    builder.build()
}

async fn call(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params.clone())
        .await
        .unwrap_or_else(|err| panic!("{method} {params}: {err}"))
}

// ------------------------------------------------------------- slow poll

#[tokio::test(start_paused = true)]
async fn probe_a_slow_poll() {
    let harness = Harness::new().await;
    harness.only_rule("none").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "Slow", "severity": "high", "for_s": 0,
                   "condition": {"type": "threshold", "metric": "icmp.rtt_ms", "op": "gt", "value": 100.0}}),
        )
        .await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.set(
        "10.0.0.1",
        HostState {
            rtt_ms: 900.0,
            delay: Duration::from_secs(180),
            ..HostState::default()
        },
    );
    let set_out = harness.now();
    harness.poll_and_evaluate(&device).await;
    let alert = harness.open_alerts().remove(0);
    println!(
        "PROBE slow poll: set out 0, now +{} ms, notified_at +{} ms, screens {:?}",
        harness.now() - set_out,
        alert.notified_at.unwrap() - set_out,
        alert.screens
    );
}

// ------------------------------------------------------------- the walk

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        if of.is_empty() {
            None
        } else {
            Some(&of[self.below(of.len())])
        }
    }
}

const SEVERITIES: [&str; 5] = ["info", "low", "medium", "high", "critical"];

fn rank(severity: &Value) -> usize {
    SEVERITIES
        .iter()
        .position(|known| severity == known)
        .unwrap_or_else(|| panic!("a severity: {severity}"))
}

/// What decides who is told, as the lists answer it.
#[derive(Clone, Default)]
struct Shot {
    channels: Vec<Value>,
    rules: Vec<Value>,
    lab_told: bool,
}

async fn shot(app: &App) -> Shot {
    Shot {
        channels: call(app, "notify.channels.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .clone(),
        rules: call(app, "alerts.rules.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .clone(),
        lab_told: crate::settings::MonitorSettings::load(app).notify_for_lab,
    }
}

/// The spec's words, written a second time.
fn expected(shot: &Shot, alert: &Value) -> Vec<String> {
    let audience: Option<Vec<Value>> = if let Some(named) = alert["notify"].as_array() {
        Some(named.clone())
    } else if alert["rule_id"].is_null() {
        None
    } else {
        shot.rules
            .iter()
            .find(|rule| rule["id"] == alert["rule_id"])
            .and_then(|rule| rule["notify"].as_array())
            .filter(|named| !named.is_empty())
            .cloned()
    };
    let mut reached: Vec<&Value> = shot
        .channels
        .iter()
        .filter(|channel| channel["kind"] == "screen" && channel["enabled"] == true)
        .filter(|channel| rank(&alert["severity"]) >= rank(&channel["min_severity"]))
        .filter(|channel| {
            audience
                .as_ref()
                .is_none_or(|named| named.contains(&channel["id"]))
        })
        .collect();
    reached.sort_by_key(|channel| {
        (
            std::cmp::Reverse(rank(&channel["min_severity"])),
            channel["name"].as_str().unwrap().to_lowercase(),
            channel["id"].as_str().unwrap().to_string(),
        )
    });
    reached
        .iter()
        .map(|channel| channel["id"].as_str().unwrap().to_string())
        .collect()
}

#[derive(Default)]
struct Told {
    announced: Option<(Value, Value)>,
    resolved: bool,
}

#[derive(Default)]
struct Ledger {
    alerts: HashMap<String, Told>,
    announced: usize,
    ended: usize,
    silent: usize,
}

impl Ledger {
    fn take(&mut self, payload: &Value, shots: &[Shot], trace: &str) {
        let alert = &payload["alert"];
        let id = alert["id"].as_str().unwrap().to_string();
        let told = self.alerts.entry(id).or_default();
        assert!(!told.resolved, "something after the end: {payload}\n{trace}");
        let notification = payload["notification"].as_str();
        match notification {
            Some("firing") => {
                assert!(told.announced.is_none(), "announced twice: {payload}\n{trace}");
                assert_eq!(alert["state"], "firing", "{payload}\n{trace}");
                assert!(alert["notified_at"].is_number(), "{payload}\n{trace}");
                assert_ne!(alert["notify"], json!([]), "told nobody: {payload}\n{trace}");
                assert!(
                    alert["lab"] == false || shots.iter().any(|shot| shot.lab_told),
                    "a lab device announced: {payload}\n{trace}"
                );
                let reached: Vec<String> = alert["screens"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| id.as_str().unwrap().to_string())
                    .collect();
                let wanted: Vec<Vec<String>> =
                    shots.iter().map(|shot| expected(shot, alert)).collect();
                assert!(
                    wanted.contains(&reached),
                    "screens {reached:?}, not one of {wanted:?}: {payload}\n{trace}"
                );
                told.announced = Some((alert["screens"].clone(), alert["notified_at"].clone()));
                self.announced += 1;
            }
            Some("resolved") => {
                assert!(told.announced.is_some(), "an end nobody heard begin: {payload}\n{trace}");
                assert_eq!(alert["state"], "resolved", "{payload}\n{trace}");
                self.ended += 1;
            }
            Some(other) => panic!("a notification `{other}`"),
            None if alert["state"] == "resolved" => {
                assert!(told.announced.is_none(), "an end kept quiet: {payload}\n{trace}");
                self.silent += 1;
            }
            None => {}
        }
        match &told.announced {
            Some((screens, at)) => assert_eq!(
                (&alert["screens"], &alert["notified_at"]),
                (screens, at),
                "changed after the notice: {payload}\n{trace}"
            ),
            None => assert_eq!(
                (&alert["screens"], &alert["notified_at"]),
                (&json!([]), &Value::Null),
                "{payload}\n{trace}"
            ),
        }
        told.resolved = alert["state"] == "resolved";
    }
}

fn drain(
    events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>,
    ledger: &mut Ledger,
    shots: &[Shot],
    trace: &str,
) {
    use tokio::sync::broadcast::error::TryRecvError;
    loop {
        match events.try_recv() {
            Ok(event) => {
                if event.topic == "alerts.changed" {
                    ledger.take(&event.payload, shots, trace);
                }
            }
            Err(TryRecvError::Lagged(count)) => panic!("the walk itself lagged by {count}"),
            Err(_) => return,
        }
    }
}

async fn look(app: &App, ledger: &Ledger, trace: &str) {
    let all = call(app, "alerts.list", json!({"limit": 2000})).await;
    let rules = call(app, "alerts.rules.list", json!({})).await;
    let rows = call(app, "devices.list", json!({})).await;
    let channels = call(app, "notify.channels.list", json!({})).await;
    let devices: HashMap<&str, &Value> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap(), row))
        .collect();
    let on: HashSet<&str> = channels
        .as_array()
        .unwrap()
        .iter()
        .filter(|channel| channel["kind"] == "screen" && channel["enabled"] == true)
        .map(|channel| channel["id"].as_str().unwrap())
        .collect();
    let builtin = channels
        .as_array()
        .unwrap()
        .iter()
        .filter(|channel| channel["builtin"] == true)
        .count();
    assert_eq!(builtin, 1, "{channels}\n{trace}");
    let (mut open, mut firing, mut worst) = (0, 0, None);
    let mut by_severity: BTreeMap<String, u64> = BTreeMap::new();
    for alert in all.as_array().unwrap() {
        let id = alert["id"].as_str().unwrap();
        let told = ledger
            .alerts
            .get(id)
            .unwrap_or_else(|| panic!("never published: {alert}\n{trace}"));
        assert_eq!(told.resolved, alert["state"] == "resolved", "{alert}\n{trace}");
        assert_eq!(told.announced.is_some(), alert["notified_at"].is_number(), "{alert}\n{trace}");
        if alert["state"] == "resolved" {
            continue;
        }
        open += 1;
        *by_severity
            .entry(alert["severity"].as_str().unwrap().to_string())
            .or_default() += 1;
        if alert["state"] == "firing"
            && alert["screens"]
                .as_array()
                .unwrap()
                .iter()
                .any(|id| on.contains(id.as_str().unwrap()))
        {
            firing += 1;
            worst = worst.max(Some(rank(&alert["severity"])));
        }
        let Some(device_id) = alert["device_id"].as_str() else {
            continue;
        };
        let device = devices
            .get(device_id)
            .unwrap_or_else(|| panic!("open about a deleted device: {alert}\n{trace}"));
        if alert["rule_id"].is_null() {
            continue;
        }
        let rule = rules
            .as_array()
            .unwrap()
            .iter()
            .find(|rule| rule["id"] == alert["rule_id"])
            .unwrap_or_else(|| panic!("open under a deleted rule: {alert}\n{trace}"));
        if rule["condition"]["type"] == "config_changed" {
            continue;
        }
        let covered = rule["scope"]["device_ids"].as_array().unwrap();
        assert!(
            rule["enabled"] == true
                && device["monitor"]["enabled"] == true
                && (covered.is_empty() || covered.contains(&alert["device_id"]))
                && (device["lab"].is_null() || rule["scope"]["include_lab"] == true),
            "open and nobody watches it: {alert}\nrule {rule}\ndevice {device}\n{trace}"
        );
    }
    let summary = call(app, "alerts.summary", json!({})).await;
    assert_eq!(summary["open"], json!(open), "{summary}\n{trace}");
    assert_eq!(summary["by_severity"], json!(by_severity), "{summary}\n{trace}");
    assert_eq!(
        summary["on_screens"],
        json!({"firing": firing, "worst": worst.map(|rank| SEVERITIES[rank])}),
        "{summary}\n{trace}"
    );
}

async fn walk(seed: u64, steps: usize, restarts: bool) -> (usize, usize, usize) {
    let directory = tempfile::tempdir_in("/dev/shm").unwrap();
    let clock: Arc<dyn Clock> = Arc::new(VirtualClock::new(crate::testing::epoch()));
    let probe = Arc::new(FakeProbe::default());
    let mut app = app_at(directory.path(), clock.clone(), probe.clone());
    let mut events = app.subscribe();
    crate::scheduler::spawn(&app);
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ledger = Ledger::default();
    let mut trace = format!("seed {seed}\n");
    let mut before = shot(&app).await;
    let mut made = 0usize;
    let mut devices: Vec<(String, String)> = Vec::new();
    let mut version = 0i64;
    for step in 0..steps {
        let mut wait = 2u64;
        let open: Vec<String> = call(&app, "alerts.list", json!({"state": "open", "limit": 2000}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .map(|alert| alert["id"].as_str().unwrap().to_string())
            .collect();
        let others: Vec<String> = before
            .channels
            .iter()
            .filter(|channel| channel["builtin"] == false)
            .map(|channel| channel["id"].as_str().unwrap().to_string())
            .collect();
        let mut every = others.clone();
        every.push("builtin.screens".into());
        let rules: Vec<(String, bool)> = before
            .rules
            .iter()
            .map(|rule| {
                (
                    rule["id"].as_str().unwrap().to_string(),
                    rule["builtin"] == true,
                )
            })
            .collect();
        let some = |rng: &mut Rng, of: &[String]| -> Vec<String> {
            of.iter().filter(|_| rng.chance(40)).cloned().collect()
        };
        let done: (String, Value) = match rng.below(24) {
            0 | 1 if devices.len() < 5 => {
                made += 1;
                let address = format!("10.0.0.{made}");
                let lab = rng.chance(25);
                let mut params = json!({"name": format!("SW{made}"), "address": address, "transport": "none",
                    "monitor": {"enabled": true, "icmp": true, "snmp": false, "interval_s": 60}});
                if lab {
                    params["lab"] = json!({"lab_id": "l", "node": format!("n{made}")});
                }
                let device = call(&app, "devices.create", params.clone()).await;
                devices.push((device["id"].as_str().unwrap().into(), address));
                ("devices.create".into(), params)
            }
            2 | 3 => {
                let Some((_, address)) = rng.pick(&devices) else { continue };
                if rng.chance(60) {
                    probe.down(address);
                    (format!("{address} down"), Value::Null)
                } else {
                    probe.up(address);
                    (format!("{address} up"), Value::Null)
                }
            }
            4 => {
                let Some((id, _)) = rng.pick(&devices).cloned() else { continue };
                let params = json!({"id": id, "monitor": {"enabled": rng.chance(50), "icmp": true, "snmp": false, "interval_s": 60}});
                call(&app, "devices.update", params.clone()).await;
                ("devices.update".into(), params)
            }
            5 if rng.chance(40) => {
                let Some((id, _)) = rng.pick(&devices).cloned() else { continue };
                devices.retain(|(known, _)| known != &id);
                call(&app, "devices.delete", json!({"ids": [id]})).await;
                ("devices.delete".into(), json!(id))
            }
            6..=8 => {
                let mut params = json!({"severity": SEVERITIES[rng.below(5)], "title": "By hand",
                    "dedup_key": format!("k{}", rng.below(4))});
                if rng.chance(50)
                    && let Some((id, _)) = rng.pick(&devices)
                {
                    params["device_id"] = json!(id);
                    // A rule's own key, sometimes.
                    if rng.chance(30)
                        && let Some((rule, _)) = rng.pick(&rules)
                    {
                        params["dedup_key"] = json!(format!("rule:{rule}:{id}:"));
                    }
                }
                match rng.below(4) {
                    0 => params["notify"] = json!([]),
                    1 => params["notify"] = json!(some(&mut rng, &every)),
                    _ => {}
                }
                call(&app, "alerts.raise", params.clone()).await;
                ("alerts.raise".into(), params)
            }
            9 => {
                let params = json!({"dedup_key": format!("k{}", rng.below(4))});
                call(&app, "alerts.clear", params.clone()).await;
                ("alerts.clear".into(), params)
            }
            10 => {
                let Some(id) = rng.pick(&open) else { continue };
                call(&app, "alerts.ack", json!({"id": id})).await;
                ("alerts.ack".into(), json!(id))
            }
            11 => {
                let Some(id) = rng.pick(&open).cloned() else { continue };
                let params = json!({"id": id, "minutes": ([0, 1, 5][rng.below(3)])});
                call(&app, "alerts.snooze", params.clone()).await;
                ("alerts.snooze".into(), params)
            }
            12 => {
                let Some(id) = rng.pick(&open) else { continue };
                call(&app, "alerts.resolve", json!({"id": id})).await;
                ("alerts.resolve".into(), json!(id))
            }
            13 => {
                let now = clock.now_ms();
                let mut params = json!({"name": "Work", "starts_at": now - 1, "ends_at": now + 60_000 * (1 + rng.below(5) as i64)});
                if rng.chance(50)
                    && let Some((id, _)) = rng.pick(&devices)
                {
                    params["scope"] = json!({"device_ids": [id]});
                }
                call(&app, "maintenance.save", params.clone()).await;
                ("maintenance.save".into(), params)
            }
            14 => {
                let listed = call(&app, "maintenance.list", json!({})).await;
                let Some(window) = rng.pick(listed.as_array().unwrap()).cloned() else { continue };
                call(&app, "maintenance.delete", json!({"id": window["id"]})).await;
                ("maintenance.delete".into(), window["id"].clone())
            }
            15 | 16 => {
                let Some((id, _)) = rng.pick(&rules).cloned() else { continue };
                let mut params = json!({"id": id});
                match rng.below(5) {
                    0 => params["enabled"] = json!(rng.chance(50)),
                    1 => params["notify"] = json!(some(&mut rng, &every)),
                    2 => params["severity"] = json!(SEVERITIES[rng.below(5)]),
                    3 => {
                        let ids: Vec<String> = devices.iter().map(|(id, _)| id.clone()).collect();
                        params["scope"] = json!({"device_ids": some(&mut rng, &ids), "include_lab": rng.chance(60)});
                    }
                    _ => params["for_s"] = json!(rng.below(3) * 60),
                }
                call(&app, "alerts.rules.save", params.clone()).await;
                ("alerts.rules.save".into(), params)
            }
            17 if rules.len() < 14 => {
                let condition = [
                    json!({"type": "device_down"}),
                    json!({"type": "config_changed"}),
                    json!({"type": "threshold", "metric": "icmp.loss_pct", "op": "gt", "value": 50.0}),
                ][rng.below(3)]
                .clone();
                let params = json!({"name": format!("Rule {step}"), "severity": SEVERITIES[rng.below(5)],
                    "scope": {"include_lab": rng.chance(60)}, "condition": condition,
                    "notify": some(&mut rng, &every)});
                call(&app, "alerts.rules.save", params.clone()).await;
                ("alerts.rules.save".into(), params)
            }
            18 => {
                let own: Vec<String> = rules.iter().filter(|(_, builtin)| !builtin).map(|(id, _)| id.clone()).collect();
                let Some(id) = rng.pick(&own) else { continue };
                call(&app, "alerts.rules.delete", json!({"id": id})).await;
                ("alerts.rules.delete".into(), json!(id))
            }
            19 if every.len() < 6 => {
                let params = if rng.chance(75) {
                    json!({"name": (["wall", "Desk", "NOC", "a"][rng.below(4)]), "kind": "screen", "min_severity": SEVERITIES[rng.below(5)]})
                } else {
                    json!({"name": "Hook", "kind": "webhook", "url": "http://127.0.0.1:9/x", "own_network": true})
                };
                call(&app, "notify.channels.save", params.clone()).await;
                ("notify.channels.save".into(), params)
            }
            20 | 21 => {
                let id = rng.pick(&every).unwrap().clone();
                let it = before.channels.iter().find(|channel| channel["id"] == json!(id)).unwrap();
                let mut params = json!({"id": id, "kind": it["kind"], "name": it["name"]});
                match rng.below(3) {
                    0 => params["enabled"] = json!(rng.chance(50)),
                    1 => params["min_severity"] = json!(SEVERITIES[rng.below(5)]),
                    _ => params["name"] = json!(["Zulu", "alpha", "Mike"][rng.below(3)]),
                }
                call(&app, "notify.channels.save", params.clone()).await;
                ("notify.channels.save".into(), params)
            }
            22 if rng.chance(40) => {
                let Some(id) = rng.pick(&others) else { continue };
                call(&app, "notify.channels.delete", json!({"id": id})).await;
                ("notify.channels.delete".into(), json!(id))
            }
            23 if restarts && rng.chance(40) => {
                drain(&mut events, &mut ledger, std::slice::from_ref(&before), &trace);
                app.shutdown();
                drop(app);
                tokio::time::sleep(Duration::from_millis(200)).await;
                // What was published while it closed.
                drain(&mut events, &mut ledger, std::slice::from_ref(&before), &trace);
                app = app_at(directory.path(), clock.clone(), probe.clone());
                events = app.subscribe();
                crate::scheduler::spawn(&app);
                ("restart".into(), Value::Null)
            }
            other => {
                if other % 2 == 0
                    && let Some((id, _)) = rng.pick(&devices)
                {
                    version += 1;
                    app.publish("config.changed", &json!({"device_id": id, "version_id": version, "kind": "running", "added": 1, "removed": 0}));
                }
                wait = 15 * (1 + rng.below(12) as u64);
                (format!("wait {wait} s"), Value::Null)
            }
        };
        trace.push_str(&format!("{step}: {} {}\n", done.0, done.1));
        let after = shot(&app).await;
        let shots = [before.clone(), after.clone()];
        let mut waited = 0;
        while waited < wait {
            let pause = (wait - waited).min(5);
            tokio::time::sleep(Duration::from_secs(pause)).await;
            waited += pause;
            drain(&mut events, &mut ledger, &shots, &trace);
        }
        before = after;
        look(&app, &ledger, &trace).await;
        // The look awaits, and so lets the scheduler on.
        drain(&mut events, &mut ledger, std::slice::from_ref(&before), &trace);
    }
    app.shutdown();
    (ledger.announced, ledger.ended, ledger.silent)
}

fn walks(from: u64, count: u64, restarts: bool) {
    let mut told = (0, 0, 0);
    for seed in from..from + count {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        let (announced, ended, silent) = runtime.block_on(walk(seed, 250, restarts));
        told = (told.0 + announced, told.1 + ended, told.2 + silent);
    }
    println!("PROBE walks {from}..{}: announced, ended, silent {told:?}", from + count);
}

#[test]
fn probe_walk_a() {
    walks(1, 15, false);
}
#[test]
fn probe_walk_b() {
    walks(1_000, 15, false);
}
#[test]
fn probe_walk_c() {
    walks(2_000, 15, true);
}
#[test]
fn probe_walk_d() {
    walks(3_000, 15, true);
}

// ---------------------------------------------------------------- a large site

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn probe_a_large_site() {
    let directory = tempfile::tempdir().unwrap();
    let probe = Arc::new(FakeProbe::default());
    let app = app_at(directory.path(), Arc::new(crate::clock::SystemClock), probe);
    let rule = call(
        &app,
        "alerts.rules.save",
        json!({"name": "Mine", "severity": "critical", "condition": {"type": "device_down"}}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut ids = Vec::new();
    for index in 0..300 {
        let device = call(
            &app,
            "devices.create",
            json!({"name": format!("SW{index}"), "address": format!("10.0.{}.{}", index / 250, index % 250),
                   "transport": "none", "monitor": {"enabled": true, "icmp": true, "snmp": false, "interval_s": 3600}}),
        )
        .await;
        ids.push(device["id"].as_str().unwrap().to_string());
    }
    let started = std::time::Instant::now();
    let now = app.state::<MonitorState>().now();
    let per_device = 10;
    for id in &ids {
        for port in 0..per_device {
            crate::alerts::fire(
                &app,
                &crate::alerts::AlertSpec {
                    dedup_key: format!("rule:{rule}:{id}:Gi0/{port}"),
                    rule_id: Some(rule.clone()),
                    rule_name: "Mine".into(),
                    device_id: Some(id.clone()),
                    instance: Some(format!("Gi0/{port}")),
                    severity: Severity::Critical,
                    title: "Something".into(),
                    ..Default::default()
                },
                now,
            )
            .unwrap();
        }
    }
    let total = ids.len() * per_device;
    println!("PROBE large: raising {total} took {:?}", started.elapsed());
    let started = std::time::Instant::now();
    for _ in 0..20 {
        call(&app, "alerts.summary", json!({})).await;
    }
    println!("PROBE large: one summary {:?}", started.elapsed() / 20);
    let started = std::time::Instant::now();
    crate::scheduler::spawn(&app);
    // Its first look at everything, with nothing to end.
    tokio::time::sleep(Duration::from_secs(5)).await;
    println!("PROBE large: started {:?}", started.elapsed());
    let started = std::time::Instant::now();
    call(&app, "alerts.rules.save", json!({"id": rule, "enabled": false})).await;
    println!("PROBE large: switching the rule off answered in {:?}", started.elapsed());
    let (mut slowest, mut asked) = (Duration::ZERO, 0u32);
    loop {
        let one = std::time::Instant::now();
        let open = call(&app, "alerts.summary", json!({})).await["open"].as_u64().unwrap();
        slowest = slowest.max(one.elapsed());
        asked += 1;
        if open == 0 {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(400), "{open} still open");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    println!(
        "PROBE large: ending {total} took {:?}; {asked} summaries meanwhile, the slowest {slowest:?}",
        started.elapsed()
    );
    app.shutdown();
}
