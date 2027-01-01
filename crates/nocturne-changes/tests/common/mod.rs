//! Shared scaffolding: an in-memory app with the change pipeline registered
//! and a handful of fake switches to point it at.

#![allow(dead_code)]

pub mod answering;
pub mod router;
pub mod simulator;

use nocturne_app::jobs::{self, Job, JobState};
use nocturne_app::testing::{self, Lab};
use nocturne_app::{App, AppResult};
use nocturne_transport::Connection;
use nocturne_transport::serve::{ServerHandle, SessionHandler, SshServerConfig, serve_ssh};
use serde_json::{Value, json};

/// The configuration the fake switch starts with, as `FakeDevice::new` loads
/// it. Tests that need a different starting point load a variant of it.
pub const BASE_CONFIG: &str = "\
hostname SW1
ip domain-name lab.example
vlan 10
 name users
vlan 20
 name voice
interface GigabitEthernet0/1
 description uplink
 switchport mode trunk
interface GigabitEthernet0/2
 description desk 12
 switchport mode access
 switchport access vlan 10
interface Vlan1
 ip address 10.0.0.2 255.255.255.0
ip default-gateway 10.0.0.1
line vty 0 4
 transport input ssh
";

/// Replace a fake device's configuration (running and startup).
pub fn load(lab: &Lab, name: &str, config: &str) {
    lab.fake(name).with(|state| state.load(config));
}

/// The device type the fake switches are driven with in most tests: the
/// one `nocturne_app::testing` ships, marked `verified` so that the risk of
/// an ordinary change is not raised for "nobody has ever checked this device
/// type". `test_ios` itself (experimental) is still there for the tests that
/// want an unverified platform.
pub const VERIFIED_PROFILE: &str = "test_ios_verified";

pub fn verified_profile() -> String {
    format!(
        "{}\nmaturity: verified\n",
        testing::LAB_IOS.replace("id: test_ios", &format!("id: {VERIFIED_PROFILE}"))
    )
}

/// A device type for the fake switch that reads its configuration in another
/// grammar (`syntax`) and hides what the built-in `secrets_of` hides: its
/// `config.secrets` are taken from that device type as it ships, not copied,
/// so a test written with it follows the profile when the profile changes.
/// The fake keeps any line it does not know as a line of its own, which is
/// enough of a RouterOS export, a Junos `set` listing or a file of
/// `key=value` for the change pipeline to plan, send and read back.
pub fn styled_profile(id: &str, syntax: &str, secrets_of: &str) -> String {
    let (registry, _) = nocturne_drivers::profile::Registry::builtin();
    let secrets = &registry
        .get(secrets_of)
        .unwrap_or_else(|| panic!("no built-in device type `{secrets_of}`"))
        .profile
        .config
        .secrets;
    assert!(!secrets.is_empty(), "`{secrets_of}` hides nothing");
    let list: String = secrets
        .iter()
        .map(|pattern| format!("\n    - '{}'", pattern.replace('\'', "''")))
        .collect();
    let yaml = testing::LAB_IOS
        .replace("id: test_ios", &format!("id: {id}"))
        .replace(
            "  syntax: ios",
            &format!("  syntax: {syntax}\n  secrets:{list}"),
        )
        // The fake frames its listing the way IOS does; in another grammar
        // those two lines would be read as configuration.
        .replace(
            r"ignore: ['^Building configuration', '^Current configuration\s*:']",
            r"ignore: ['^Building configuration', '^Current configuration\s*:', '^!$', '^end$']",
        );
    assert!(
        yaml.contains(&format!("id: {id}"))
            && yaml.contains(&format!("syntax: {syntax}"))
            && yaml.contains("'^end$'"),
        "the fake's device type no longer has the shape this expects:\n{yaml}"
    );
    format!("{yaml}\nmaturity: verified\n")
}

/// An app with `nocturne-changes` registered and `names` as fake devices.
pub async fn lab(names: &[&str]) -> Lab {
    lab_with(names, &[]).await
}

/// [`lab`], with more device types (whole profiles) registered beside the
/// verified IOS one.
pub async fn lab_with(names: &[&str], profiles: &[String]) -> Lab {
    let mut builder = testing::builder();
    nocturne_changes::init(&mut builder);
    // Registered as a built-in: only built-in device types may call
    // themselves verified.
    nocturne_app::profiles::register(&mut builder, &verified_profile());
    for profile in profiles {
        nocturne_app::profiles::register(&mut builder, profile);
    }
    let lab = testing::lab(builder, names).await;
    for name in names {
        lab.app
            .rpc(
                "devices.update",
                json!({"id": lab.id(name), "profile": VERIFIED_PROFILE}),
            )
            .await
            .expect("the verified device type");
    }
    lab
}

/// Wait for the job an RPC started and return it.
pub async fn finish(app: &App, started: &Value) -> Job {
    let job_id = started["job_id"]
        .as_str()
        .unwrap_or_else(|| panic!("a job id in {started}"))
        .to_string();
    jobs::wait(app, &job_id).await.expect("the job record")
}

/// Run an RPC that starts a job and wait for it; panics if the job failed.
pub async fn run_job(app: &App, method: &str, params: Value) -> Job {
    let started = app
        .rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err}"));
    let job = finish(app, &started).await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "{method} failed: {:?}\n{:#?}",
        job.error,
        job.log
    );
    job
}

/// Run a job and give back its record whatever happened.
pub async fn try_job(app: &App, method: &str, params: Value) -> AppResult<Job> {
    let started = app.rpc(method, params).await?;
    Ok(finish(app, &started).await)
}

/// Create a change with one device and one intent, and plan it.
pub async fn planned(app: &App, device_id: &str, intent: Value, options: Value) -> Value {
    let created = app
        .rpc(
            "changes.create",
            json!({
                "title": "test change",
                "targets": [{"device_id": device_id, "intent": intent}],
                "options": options,
            }),
        )
        .await
        .expect("create");
    let id = created["id"].as_str().expect("id").to_string();
    run_job(app, "changes.plan", json!({"id": id})).await;
    app.rpc("changes.get", json!({"id": id}))
        .await
        .expect("get")
}

/// The plan of the first target.
pub fn plan(change: &Value) -> &Value {
    &change["targets"][0]["plan"]
}

pub fn commands(change: &Value) -> Vec<String> {
    plan(change)["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .map(|line| line.as_str().unwrap_or_default().to_string())
        .collect()
}

pub fn rollback(change: &Value) -> Vec<String> {
    plan(change)["rollback"]
        .as_array()
        .expect("rollback")
        .iter()
        .map(|line| line.as_str().unwrap_or_default().to_string())
        .collect()
}

pub fn hit_kinds(change: &Value) -> Vec<String> {
    plan(change)["protected_hits"]
        .as_array()
        .expect("protected_hits")
        .iter()
        .map(|hit| hit["kind"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Approve every target of a change, typing out the name of each device that
/// needs it.
pub async fn approve(app: &App, change: &Value) -> AppResult<Value> {
    let id = change["id"].as_str().expect("id");
    let mut hashes = Vec::new();
    let mut confirm = serde_json::Map::new();
    for target in change["targets"].as_array().expect("targets") {
        let plan = &target["plan"];
        hashes.push(plan["plan_hash"].clone());
        if !plan["protected_hits"]
            .as_array()
            .map(Vec::is_empty)
            .unwrap_or(true)
        {
            let device = app
                .rpc("devices.get", json!({"id": target["device_id"]}))
                .await?;
            let name = device["name"].as_str().unwrap_or_default().to_string();
            confirm.insert(name.clone(), json!(name));
        }
    }
    app.rpc(
        "changes.approve",
        json!({"id": id, "plan_hashes": hashes, "confirm": confirm}),
    )
    .await
}

/// Plan, approve and apply one change; returns the change record afterwards.
pub async fn apply(app: &App, change: &Value) -> Value {
    approve(app, change).await.expect("approve");
    let id = change["id"].as_str().expect("id");
    run_job(app, "changes.apply", json!({"id": id})).await;
    app.rpc("changes.get", json!({"id": id}))
        .await
        .expect("get")
}

/// Ask for the undo of a change and wait for the engine to plan it.
pub async fn undo_of(app: &App, id: &str, device_ids: Value) -> Value {
    let answer = app
        .rpc(
            "changes.rollback",
            json!({"id": id, "device_ids": device_ids}),
        )
        .await
        .unwrap_or_else(|err| panic!("changes.rollback: {err}"));
    let undo_id = answer["change"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("the answer names the undo: {answer:#}"))
        .to_string();
    let planning = finish(app, &answer).await;
    assert_eq!(planning.state, JobState::Succeeded, "{:?}", planning.error);
    app.rpc("changes.get", json!({"id": undo_id}))
        .await
        .expect("the undo")
}

/// The state of the first target.
pub fn target_state(change: &Value) -> String {
    change["targets"][0]["result"]["state"]
        .as_str()
        .unwrap_or("(none)")
        .to_string()
}

pub fn steps(change: &Value) -> Vec<String> {
    change["targets"][0]["result"]["steps"]
        .as_array()
        .map(|steps| {
            steps
                .iter()
                .map(|step| step["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The configuration of a fake device as the hierarchy engine sees it, so
/// tests can compare two devices (or two moments) without caring about where
/// the device chose to print a line.
pub fn canonical(text: &str) -> Vec<String> {
    use nocturne_drivers::hier::{ConfigTree, Node, Syntax};
    fn walk(nodes: &[Node], above: &str, out: &mut Vec<String>) {
        for node in nodes {
            let path = format!("{above}{}", node.text.trim());
            walk(&node.children, &format!("{path} / "), out);
            out.push(path);
        }
    }
    let mut lines = Vec::new();
    walk(&ConfigTree::parse(text, Syntax::Ios).roots, "", &mut lines);
    lines.sort();
    lines.dedup();
    lines
}

/// Serve one of the fake switches over a real SSH socket on localhost and
/// put it in the inventory as an ordinary device. It is the only way to have
/// a device the pipeline treats as production rather than as lab gear.
pub async fn production(lab: &Lab, fake: &str, name: &str) -> (String, ServerHandle) {
    struct Handler(nocturne_app::testing::FakeDevice);

    #[async_trait::async_trait]
    impl SessionHandler for Handler {
        async fn open(
            &self,
            _peer: std::net::SocketAddr,
            _user: Option<&str>,
            _cols: u16,
            _rows: u16,
        ) -> Option<Connection> {
            Some(self.0.connection())
        }
    }

    let server = serve_ssh(
        SshServerConfig {
            bind: "127.0.0.1:0".parse().expect("a local address"),
            users: vec![("admin".into(), "pw".into())],
            host_key: None,
            banner: None,
        },
        std::sync::Arc::new(Handler(lab.fake(fake).clone())),
    )
    .await
    .expect("an ssh server");
    let device = lab
        .app
        .rpc(
            "devices.create",
            json!({
                "name": name,
                "address": "127.0.0.1",
                "port": server.local_addr().port(),
                "profile": VERIFIED_PROFILE,
                "credential_id": lab.credential_id,
            }),
        )
        .await
        .expect("a production device");
    (device["id"].as_str().expect("id").to_string(), server)
}

/// Run `work` the first time a step of the apply pipeline is announced, so a
/// test can change the world in the middle of a change (pull a neighbour,
/// take the device away) without racing it.
pub fn when_step(app: &App, step: &str, work: impl FnOnce() + Send + 'static) {
    let mut events = app.subscribe();
    let step = step.to_string();
    tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            if event.topic == "changes.progress" && event.payload["step"] == step.as_str() {
                work();
                return;
            }
        }
    });
}

/// Every audit message recorded so far.
pub fn audit(app: &App) -> Vec<(String, String)> {
    app.store()
        .log_query(&nocturne_app::store::LogQuery {
            stream: Some("audit".into()),
            limit: Some(500),
            ..Default::default()
        })
        .expect("the audit trail")
        .into_iter()
        .map(|entry| (entry.source, entry.message))
        .collect()
}

/// The stored configuration versions of a device, newest first.
pub fn versions(app: &App, device_id: &str) -> Vec<(i64, String, String)> {
    app.store()
        .config_versions(device_id, Some("running"))
        .expect("versions")
        .into_iter()
        .map(|version| (version.id, version.source, version.note))
        .collect()
}

/// Serve the lab's fake devices named `names` through a tap that keeps every
/// byte the engine types to them from now on, so a test can hold what was
/// typed against what was planned and approved. A device not named is no
/// longer reachable.
pub fn tap(lab: &Lab, names: &[&str]) -> std::sync::Arc<parking_lot::Mutex<Vec<u8>>> {
    let typed = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    lab.app
        .state::<nocturne_app::connect::ConnectState>()
        .set_sim_connector(std::sync::Arc::new(Tap {
            fakes: names.iter().map(|name| lab.fake(name).clone()).collect(),
            typed: typed.clone(),
        }));
    typed
}

struct Tap {
    fakes: Vec<nocturne_app::testing::FakeDevice>,
    typed: std::sync::Arc<parking_lot::Mutex<Vec<u8>>>,
}

#[async_trait::async_trait]
impl nocturne_app::connect::SimConnector for Tap {
    async fn open(
        &self,
        _app: &App,
        lab: &nocturne_app::model::LabRef,
        _cols: u16,
        _rows: u16,
    ) -> AppResult<Connection> {
        use nocturne_transport::{Backend, Input};
        let fake = self
            .fakes
            .iter()
            .find(|fake| fake.hostname().eq_ignore_ascii_case(&lab.node))
            .ok_or_else(|| nocturne_app::AppError::not_found(format!("lab node `{}`", lab.node)))?;
        let device = fake.connection();
        let (engine, Backend { mut input, output }) = Connection::pair(device.info().clone(), 256);
        let (writer, mut reader) = device.split();
        let typed = self.typed.clone();
        tokio::spawn(async move {
            while let Some(item) = input.recv().await {
                match item {
                    Input::Data(bytes) => {
                        typed.lock().extend_from_slice(&bytes);
                        if writer.send(bytes).await.is_err() {
                            break;
                        }
                    }
                    Input::Close => {
                        writer.close().await;
                        break;
                    }
                    _ => {}
                }
            }
        });
        tokio::spawn(async move {
            while let Some(item) = reader.recv().await {
                if output.send(item).await.is_err() {
                    break;
                }
            }
        });
        Ok(engine)
    }
}

/// Serve the lab's fake device `name` through a connection that dies when
/// `line` is typed to it, `times` times and then no more: the device never
/// receives it, and what was typed before it stands. It is how a session is
/// lost at one exact point; `reachable` says whether the device answers again
/// afterwards.
pub fn cut_at(lab: &Lab, name: &str, line: &str, times: u32, reachable: bool) {
    cut(lab, name, line, false, 0, times, reachable);
}

/// The same, from the time after the first `spared` times on that `line` is
/// typed: a read that is made before the change and again after it.
pub fn cut_at_later(lab: &Lab, name: &str, line: &str, spared: u32, reachable: bool) {
    cut(lab, name, line, false, spared, 1, reachable);
}

/// The same a moment later: the device receives `line` and does what it says,
/// and nobody hears what it answered.
pub fn cut_after(lab: &Lab, name: &str, line: &str, times: u32, reachable: bool) {
    cut(lab, name, line, true, 0, times, reachable);
}

fn cut(lab: &Lab, name: &str, line: &str, arrives: bool, spared: u32, times: u32, reachable: bool) {
    lab.app
        .state::<nocturne_app::connect::ConnectState>()
        .set_sim_connector(std::sync::Arc::new(Cut {
            fake: lab.fake(name).clone(),
            line: line.to_string(),
            arrives,
            spared: std::sync::Arc::new(parking_lot::Mutex::new(spared)),
            left: std::sync::Arc::new(parking_lot::Mutex::new(times)),
            was_cut: std::sync::Arc::default(),
            reachable,
        }));
}

struct Cut {
    fake: nocturne_app::testing::FakeDevice,
    line: String,
    arrives: bool,
    spared: std::sync::Arc<parking_lot::Mutex<u32>>,
    left: std::sync::Arc<parking_lot::Mutex<u32>>,
    was_cut: std::sync::Arc<parking_lot::Mutex<bool>>,
    reachable: bool,
}

#[async_trait::async_trait]
impl nocturne_app::connect::SimConnector for Cut {
    async fn open(
        &self,
        _app: &App,
        _lab: &nocturne_app::model::LabRef,
        _cols: u16,
        _rows: u16,
    ) -> AppResult<Connection> {
        use nocturne_transport::{Backend, Input, Output};
        if *self.was_cut.lock() && !self.reachable {
            return Err(nocturne_app::AppError::unavailable("no answer"));
        }
        let device = self.fake.connection();
        let (engine, Backend { mut input, output }) = Connection::pair(device.info().clone(), 256);
        let (writer, mut reader) = device.split();
        let (line, left, was_cut) = (self.line.clone(), self.left.clone(), self.was_cut.clone());
        let (arrives, spared) = (self.arrives, self.spared.clone());
        tokio::spawn(async move {
            // Held back until its line is whole, so that a line that cuts the
            // session does not reach the device at all.
            let mut typed: Vec<u8> = Vec::new();
            loop {
                tokio::select! {
                    item = input.recv() => match item {
                        Some(Input::Data(bytes)) => {
                            typed.extend_from_slice(&bytes);
                            let Some(end) = typed.iter().rposition(|byte| matches!(byte, b'\n' | b'\r')) else {
                                continue;
                            };
                            let whole: Vec<u8> = typed.drain(..=end).collect();
                            let cuts = String::from_utf8_lossy(&whole)
                                .lines()
                                .any(|sent| sent.trim() == line);
                            if cuts && *spared.lock() > 0 {
                                *spared.lock() -= 1;
                            } else if cuts && *left.lock() > 0 {
                                *left.lock() -= 1;
                                *was_cut.lock() = true;
                                if arrives {
                                    // It reads this before it reads the end of the session.
                                    let _ = writer.send(whole).await;
                                }
                                writer.close().await;
                                let _ = output.send(Output::Closed { reason: None }).await;
                                break;
                            }
                            if writer.send(whole).await.is_err() {
                                break;
                            }
                        }
                        Some(Input::Close) | None => {
                            writer.close().await;
                            break;
                        }
                        Some(_) => {}
                    },
                    item = reader.recv() => match item {
                        Some(item) => {
                            if output.send(item).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    },
                }
            }
        });
        Ok(engine)
    }
}

/// What was typed between entering and leaving configuration mode, each
/// time, in `typed` (the bytes a [`tap`] kept).
pub fn configuration_sessions(typed: &str) -> Vec<String> {
    let mut sessions = Vec::new();
    let mut rest = typed;
    while let Some(at) = rest.find("configure terminal\n") {
        let inside = &rest[at + "configure terminal\n".len()..];
        let Some(end) = inside.find("\nend\n") else {
            sessions.push(inside.to_string());
            break;
        };
        sessions.push(inside[..=end].to_string());
        rest = &inside[end + 1..];
    }
    sessions
}

/// Make the pipeline give up quickly on a device that has gone away.
pub async fn impatient(app: &App) {
    app.rpc(
        "settings.set",
        json!({"section": "changes", "value": {"reconnect_attempts": 2, "reconnect_interval_s": 1, "connect_wait_s": 2}}),
    )
    .await
    .expect("settings");
}

/// Why nothing is worked out for `test_routeros`.
pub const BY_HAND: &str = "Nocturne cannot work out by itself how to bring this router to a given configuration. Type the lines you want, or compare the two versions and do it by hand.";

/// The device type `test_routeros` for the fake switch: the RouterOS grammar
/// of a type that says nothing worked out is to be sent to it, as somebody's
/// own type may say of any platform. What is saved is as the built-in RouterOS
/// type says. No dead-man switch.
pub fn routeros_profile() -> String {
    let (registry, _) = nocturne_drivers::profile::Registry::builtin();
    let platform = registry.get("mikrotik_routeros").expect("built in");
    let config = &platform.profile.config;
    assert!(config.saves_itself && config.save.is_empty() && config.guard.is_none());
    assert_eq!(config.why_not_computed(), None);
    let said = format!(
        "  save: []\n  saves_itself: true\n  computed: false\n  computed_why: \"{BY_HAND}\"\n  ordered: ['^/ip firewall filter add\\b']\n"
    );
    let yaml = styled_profile("test_routeros", "routeros", "mikrotik_routeros")
        .replace("  save: ['write memory']\n", &said);
    // The fake knows no menus: its `ping` has no slash.
    let ping = platform.profile.cli.ping.trim_start_matches('/');
    let yaml = yaml.replacen("cli:\n", &format!("cli:\n  ping: {ping}\n"), 1);
    assert!(yaml.contains("count="), "{yaml}");
    let (start, rest) = yaml.split_once("  guard:\n").expect("a guard to take out");
    let (_, end) = rest.split_once("policy:\n").expect("what follows it");
    let yaml = format!("{start}policy:\n{end}");
    assert!(yaml.contains("saves_itself: true"), "{yaml}");
    yaml
}

/// Fake devices driven as RouterOS, holding `config`.
pub async fn routers(names: &[&str], config: &str) -> Lab {
    let lab = lab_with(names, &[routeros_profile()]).await;
    for name in names {
        lab.app
            .rpc(
                "devices.update",
                json!({"id": lab.id(name), "profile": "test_routeros"}),
            )
            .await
            .expect("the RouterOS device type");
        load(&lab, name, config);
    }
    lab
}

// ------------------------------------------------ what a change says of itself

/// Every step of the first target with its detail, for a failure message.
pub fn story(change: &Value) -> String {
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

pub fn error_of(change: &Value) -> String {
    change["targets"][0]["result"]["error"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

pub fn warnings(change: &Value) -> String {
    plan(change)["warnings"].to_string()
}

pub fn says(text: &str, wanted: &[&str]) {
    for part in wanted {
        assert!(text.contains(part), "`{part}` is not in: {text}");
    }
}

pub fn texts(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

pub fn lines(lines: &[String]) -> Value {
    json!({"type": "lines", "lines": lines})
}
