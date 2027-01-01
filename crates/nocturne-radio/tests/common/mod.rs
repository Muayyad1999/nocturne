//! An inventory with radios in it, and the neighbours this feature asks.
//!
//! **The radios are data.** The feature reads no device: it goes by what
//! the core has stored. So a test stores a read, in the core's own way and
//! with rows of the drivers' own model, and asks the feature what it makes
//! of it. No recording of a real radio exists yet; every row here is
//! written by hand and says so by coming from [`master`], [`slave`] and
//! [`peer`]. The refresh is the one method that has something read, and its
//! tests read a fake device over a command-line session.
//!
//! **The neighbours are stubs.** `changes.*` and `monitor.radio` belong to
//! other features, which a feature crate must not link, not even in a test.
//! [`Others`] registers handlers under the names this feature calls and
//! answers the shapes their specifications state. [`Net::alone`] leaves them
//! out, because "this build has no change engine" is a state the feature has
//! to cope with.

#![allow(dead_code)] // Each test binary uses a different part of this module.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nocturne_app::testing::LAB_IOS;
use nocturne_app::{App, AppBuilder, AppConfig, AppError, AppResult, Event, collect, profiles};
use nocturne_drivers::model::Kind;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

// ---------------------------------------------------------------- the network

/// The device type of the radios here: the core's test device with a
/// command for each of the two radio kinds, which prints the rows as they
/// are.
pub fn radio_type() -> String {
    let named = LAB_IOS
        .replace("id: test_ios", "id: test_radio")
        .replace("name: Test IOS", "name: Test radio");
    assert_ne!(named, LAB_IOS, "the core's test device type has another id");
    let stacks = "\nradio:\n  stacks:\n    wireless: {}\ncollect:\n";
    let with_radios = named.replace("\ncollect:\n", stacks);
    assert_ne!(with_radios, named, "what it collects stands elsewhere");
    format!(
        "{with_radios}  radio:\n    - command: show radios\n      stack: wireless\n      \
         parser: json\n  radio_peers:\n    - command: show radio peers\n      \
         stack: wireless\n      parser: json\n"
    )
}

pub struct Net {
    pub app: App,
    pub others: Arc<Others>,
}

impl Net {
    /// With a change engine and a monitor beside the feature.
    pub async fn start() -> Net {
        Net::build(AppConfig::in_memory(), true)
    }

    /// The feature and the core, and nobody else.
    pub async fn alone() -> Net {
        Net::build(AppConfig::in_memory(), false)
    }

    /// On a data directory, for what has to outlive the process.
    pub async fn on(dir: &Path) -> Net {
        Net::build(AppConfig::at(dir), true)
    }

    fn build(config: AppConfig, others: bool) -> Net {
        let mut builder = AppBuilder::new(config).expect("an app");
        nocturne_app::init(&mut builder);
        // Shipped and not saved: every save builds all the device types
        // twice, which would be most of what these tests do.
        profiles::register(&mut builder, &radio_type());
        nocturne_radio::init(&mut builder);
        let stubs = Arc::new(Others::default());
        if others {
            stubs.clone().register(&mut builder);
        }
        let app = builder.build();
        profiles::platform(&app, "test_radio").expect("the test device type loads");
        Net { app, others: stubs }
    }

    /// A device of the network whose radios can be read; answers its id.
    pub async fn device(&self, name: &str) -> String {
        self.add(name, json!({"address": address(name), "transport": "ssh"}))
            .await
    }

    /// The same in a lab.
    pub async fn lab_device(&self, name: &str, lab: &str) -> String {
        self.add(name, json!({"lab": {"lab_id": lab, "node": name}}))
            .await
    }

    pub async fn add(&self, name: &str, extra: Value) -> String {
        let device = with(json!({"name": name, "profile": "test_radio"}), extra);
        let made = self.call("devices.create", device).await;
        made["id"].as_str().expect("an id").to_string()
    }

    // ------------------------------------------------------------ the reads

    // Reads are minutes apart, and the feature looks at every one of them.
    // Here a method is called after each, which does the same without the
    // minutes.

    /// Both kinds of a device as read now, as a collector stores them.
    pub async fn read(&self, device: &str, radios: &[Value], peers: &[Value]) {
        self.read_unseen(device, radios, peers);
        self.list().await;
    }

    pub async fn read_radios(&self, device: &str, radios: &[Value]) {
        self.store(device, vec![(Kind::Radio, radios.to_vec())]);
        self.list().await;
    }

    pub async fn read_peers(&self, device: &str, peers: &[Value]) {
        self.store(device, vec![(Kind::RadioPeers, peers.to_vec())]);
        self.list().await;
    }

    pub async fn read_interfaces(&self, device: &str, rows: &[Value]) {
        self.store(device, vec![(Kind::Interfaces, rows.to_vec())]);
        self.list().await;
    }

    /// The same as [`read`](Self::read), and nobody has asked for anything
    /// since.
    pub fn read_unseen(&self, device: &str, radios: &[Value], peers: &[Value]) {
        self.store(
            device,
            vec![
                (Kind::Radio, radios.to_vec()),
                (Kind::RadioPeers, peers.to_vec()),
            ],
        );
    }

    fn store(&self, device: &str, data: Vec<(Kind, Vec<Value>)>) {
        // Two reads are told apart by when they were made, to the
        // millisecond, and that is the machine's own clock.
        std::thread::sleep(Duration::from_millis(2));
        collect::store_many(&self.app, device, data, "test").expect("the read is stored");
    }

    // ----------------------------------------------------------- the methods

    pub async fn call(&self, method: &str, params: Value) -> Value {
        let shown = params.to_string();
        match self.app.rpc(method, params).await {
            Ok(value) => value,
            Err(err) => panic!("{method} {shown}: {err:?}"),
        }
    }

    pub async fn refused(&self, method: &str, params: Value) -> AppError {
        let shown = params.to_string();
        match self.app.rpc(method, params).await {
            Ok(value) => panic!("{method} {shown} was not refused: {value}"),
            Err(err) => err,
        }
    }

    /// The answer of `radio.links`, unfiltered.
    pub async fn list(&self) -> Value {
        self.call("radio.links", json!({})).await
    }

    /// Its rows.
    pub async fn links(&self) -> Vec<Value> {
        rows(&self.list().await)
    }

    /// The one link there is, whole.
    pub async fn link(&self) -> Value {
        let links = self.links().await;
        assert_eq!(links.len(), 1, "one link: {links:#?}");
        self.detail(&links[0]).await["link"].clone()
    }

    /// The answer of `radio.link.get` for a row of the list, or a link.
    pub async fn detail(&self, link: &Value) -> Value {
        self.call("radio.link.get", json!({"id": link["id"]})).await
    }

    /// Why a radio is no end of a link, by the names of its device and its
    /// interface.
    pub async fn unpaired(&self, device: &str, interface: &str) -> String {
        let page = self.list().await;
        let row = page["unpaired"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|row| row["device_name"] == device && row["interface"] == interface);
        match row {
            Some(row) => row["why"].as_str().expect("a reason").to_string(),
            None => panic!("{device} {interface} is not listed as unpaired: {page:#}"),
        }
    }

    pub async fn history(&self, link: &Value) -> Vec<Value> {
        let page = self
            .call("radio.history", json!({"link_id": link["id"]}))
            .await;
        rows(&page)
    }

    /// What the audit trail says of an action, oldest first.
    pub async fn audited(&self, action: &str) -> Vec<Value> {
        let trail = self.call("audit.list", json!({"text": action})).await;
        let mut entries = trail["entries"].as_array().expect("entries").clone();
        entries.retain(|entry| entry["source"] == action);
        entries.sort_by_key(|entry| entry["id"].as_i64());
        entries
    }

    pub fn listen(&self) -> Heard {
        Heard(self.app.subscribe())
    }
}

pub fn rows(page: &Value) -> Vec<Value> {
    page["rows"].as_array().expect("rows").clone()
}

/// What was announced since the test began to listen.
pub struct Heard(Receiver<Event>);

impl Heard {
    /// The payloads of one topic, oldest first; everything else is let go.
    pub fn of(&mut self, topic: &str) -> Vec<Value> {
        let mut found = Vec::new();
        while let Ok(event) = self.0.try_recv() {
            if event.topic == topic {
                found.push(event.payload);
            }
        }
        found
    }
}

/// An address for a device of this name, so that no two have the same.
pub fn address(name: &str) -> String {
    format!("{}.example.net", name.to_lowercase().replace(' ', "-"))
}

// ------------------------------------------------------------------- the rows

/// `row` with the fields of `changes` put over it. `null` takes one away.
pub fn with(mut row: Value, changes: Value) -> Value {
    for (key, value) in changes.as_object().expect("an object") {
        row[key] = value.clone();
    }
    row
}

/// A master on 5180 MHz, 20 MHz wide, as a read of the older stack has it,
/// in the mode that takes one station only.
pub fn master(interface: &str, mac: &str) -> Value {
    json!({
        "interface": interface, "stack": "wireless", "role": "master", "mode": "bridge",
        "single_peer": true, "enabled": true, "mac": mac, "frequency_mhz": 5180, "width_mhz": 20,
        "offset_mhz": 0, "configured_frequency": "5180", "configured_width": "20mhz",
        "managed_by": "none",
    })
}

/// The same as an ordinary access point, of which nobody can tell how many
/// it serves.
pub fn access_point(interface: &str, mac: &str) -> Value {
    let ordinary = json!({"mode": "ap-bridge", "single_peer": null});
    with(master(interface, mac), ordinary)
}

/// A slave that says whom it is connected to. It has no width of its own.
pub fn slave(interface: &str, mac: &str, master: &str) -> Value {
    json!({
        "interface": interface, "stack": "wireless", "role": "slave", "mode": "station-bridge",
        "enabled": true, "mac": mac, "bssid": master, "frequency_mhz": 5180,
        "configured_frequency": "5180", "managed_by": "none",
    })
}

/// One station registered on `interface`, or the master of a slave.
pub fn peer(interface: &str, mac: &str, name: &str) -> Value {
    json!({"interface": interface, "peer_mac": mac, "peer_name": name, "signal_dbm": -61})
}

pub const A: &str = "4C:5E:0C:00:00:0A";
pub const B: &str = "4C:5E:0C:00:00:0B";
pub const C: &str = "4C:5E:0C:00:00:0C";
pub const D: &str = "4C:5E:0C:00:00:0D";

/// The two devices of one link: `master` with `slave` as its one station,
/// each on `wlan1`, with the addresses [`A`] and [`B`].
pub struct Pair {
    pub master: String,
    pub slave: String,
}

impl Net {
    /// Two devices that have been read three times each and are a link.
    pub async fn pair(&self, master: &str, slave: &str) -> Pair {
        let pair = Pair {
            master: self.device(master).await,
            slave: self.device(slave).await,
        };
        self.reads_of(&pair, 3, 5180).await;
        pair
    }

    /// So many reads of both ends on a channel the radios were set to.
    pub async fn reads_of(&self, pair: &Pair, times: usize, mhz: u32) {
        for _ in 0..times {
            let tuned = json!({"frequency_mhz": mhz, "configured_frequency": mhz.to_string()});
            self.read(
                &pair.master,
                &[with(master("wlan1", A), tuned.clone())],
                &[peer("wlan1", B, "HOUSE")],
            )
            .await;
            self.read(
                &pair.slave,
                &[with(slave("wlan1", B, A), tuned)],
                &[peer("wlan1", A, "TOWER")],
            )
            .await;
        }
    }
}

// ------------------------------------------------------------- the neighbours

/// What the change engine and the monitor answer, as a test sets them up.
#[derive(Default)]
pub struct Others {
    /// Whole changes, newest first.
    changes: Mutex<Vec<Value>>,
    /// (device id, interface) → the answer of `changes.reach`.
    reaches: Mutex<BTreeMap<(String, String), Value>>,
    proofs: Mutex<Vec<Value>>,
    /// The rows and the coverage `monitor.radio` answers from.
    monitored: Mutex<(Vec<Value>, Vec<Value>)>,
    /// Methods that fail, and with what: by name, or by name and the device
    /// or the change they are asked about (`changes.get c1`).
    failing: Mutex<BTreeMap<String, AppError>>,
    /// Methods that never answer.
    stuck: Mutex<BTreeSet<String>>,
    /// Every call, in order: the method and its parameters.
    asked: Mutex<Vec<(String, Value)>>,
}

impl Others {
    fn register(self: Arc<Others>, builder: &mut AppBuilder) {
        for method in [
            "changes.list",
            "changes.get",
            "changes.reach",
            "changes.proofs",
            "monitor.radio",
        ] {
            let others = self.clone();
            builder.router.add(method, move |_app: App, params: Value| {
                let others = others.clone();
                async move { others.answer(method, params).await }
            });
        }
    }

    async fn answer(&self, method: &str, params: Value) -> AppResult<Value> {
        self.asked
            .lock()
            .expect("the stub's lock")
            .push((method.to_string(), params.clone()));
        if self.stuck.lock().expect("the stub's lock").contains(method) {
            std::future::pending::<()>().await;
        }
        let about = params["device_id"].as_str().or(params["id"].as_str());
        let failing = self.failing.lock().expect("the stub's lock");
        let of_it = about.and_then(|about| failing.get(&format!("{method} {about}")));
        if let Some(err) = failing.get(method).or(of_it) {
            return Err(err.clone());
        }
        drop(failing);
        let of_device = |row: &Value| {
            let asked = params["device_id"].as_str();
            let radio = params["interface"].as_str();
            asked.is_none_or(|id| row["device_id"] == id)
                && radio.is_none_or(|name| row["interface"] == name)
        };
        let all = |rows: &Mutex<Vec<Value>>| rows.lock().expect("the stub's lock").clone();
        match method {
            "changes.list" => {
                let changes = all(&self.changes).into_iter().filter(|change| {
                    let targets = change["targets"].as_array().expect("targets");
                    let state = params["state"].as_str();
                    state.is_none_or(|state| change["state"] == state)
                        && targets.iter().any(of_device)
                });
                // The list is of summaries, which name no intent, and comes
                // in pages: what follows the change the last one ended with.
                let summary = |change: Value| {
                    json!({"id": change["id"], "title": change["title"], "state": change["state"],
                           "created_at": change["created_at"], "updated_at": change["updated_at"]})
                };
                let mut rows: Vec<Value> = changes.map(summary).collect();
                if let Some(cursor) = params["cursor"].as_str() {
                    let last = rows.iter().position(|row| row["id"] == cursor);
                    let last = last.ok_or_else(|| AppError::invalid("a cursor of no change"))?;
                    rows.drain(..=last);
                }
                let limit = params["limit"].as_u64().unwrap_or(50).clamp(1, 500);
                rows.truncate(limit as usize);
                Ok(rows.into())
            }
            "changes.get" => all(&self.changes)
                .into_iter()
                .find(|change| change["id"] == params["id"])
                .ok_or_else(|| AppError::not_found("change")),
            "changes.reach" => {
                let asked = |key: &str| params[key].as_str().unwrap_or_default().to_string();
                let reaches = self.reaches.lock().expect("the stub's lock");
                let known = reaches.get(&(asked("device_id"), asked("interface")));
                Ok(known.cloned().unwrap_or_else(|| {
                    json!({"reach": "unknown", "evidence": [], "not_seen": ["no table of it"],
                           "as_of": 1})
                }))
            }
            "changes.proofs" => Ok(all(&self.proofs).into_iter().filter(of_device).collect()),
            "monitor.radio" => {
                let (rows, coverage) = self.monitored.lock().expect("the stub's lock").clone();
                let rows: Vec<Value> = rows.into_iter().filter(of_device).collect();
                let about = |entry: &Value| {
                    let asked = params["device_id"].as_str();
                    asked.is_none_or(|id| entry["device_id"] == id)
                };
                let devices: Vec<Value> = coverage.into_iter().filter(about).collect();
                Ok(json!({"rows": rows, "coverage": {"devices": devices}}))
            }
            other => panic!("no answer to {other}"),
        }
    }

    /// Put a change before all others.
    pub fn change(&self, change: Value) {
        self.changes
            .lock()
            .expect("the stub's lock")
            .insert(0, change);
    }

    pub fn forget_changes(&self) {
        self.changes.lock().expect("the stub's lock").clear();
    }

    pub fn reach(&self, device: &str, interface: &str, answer: Value) {
        self.reaches
            .lock()
            .expect("the stub's lock")
            .insert((device.to_string(), interface.to_string()), answer);
    }

    pub fn proof(&self, proof: Value) {
        self.proofs.lock().expect("the stub's lock").push(proof);
    }

    pub fn monitored(&self, rows: Vec<Value>, coverage: Vec<Value>) {
        *self.monitored.lock().expect("the stub's lock") = (rows, coverage);
    }

    pub fn fails(&self, method: &str, err: AppError) {
        self.failing
            .lock()
            .expect("the stub's lock")
            .insert(method.to_string(), err);
    }

    pub fn is_stuck(&self, method: &str) {
        self.stuck
            .lock()
            .expect("the stub's lock")
            .insert(method.to_string());
    }

    pub fn works_again(&self, method: &str) {
        self.failing.lock().expect("the stub's lock").remove(method);
        self.stuck.lock().expect("the stub's lock").remove(method);
    }

    /// The parameters of every call to a method so far.
    pub fn asked(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().expect("the stub's lock");
        let of_it = asked.iter().filter(|(name, _)| name == method);
        of_it.map(|(_, params)| params.clone()).collect()
    }
}

/// A change with one target, in the shape `changes.get` answers.
pub fn change(
    id: &str,
    state: &str,
    device: &str,
    intent: Value,
    ran: Option<(i64, i64)>,
) -> Value {
    let result = ran.map(|(from, to)| {
        json!({"state": state, "started_at": from, "finished_at": to, "steps": [], "sent": []})
    });
    json!({
        "id": id, "title": format!("change {id}"), "description": "", "origin": "user",
        "state": state, "created_at": 1, "updated_at": ran.map_or(1, |(_, to)| to),
        "created_by": "user",
        "targets": [{"device_id": device, "intent": intent, "plan": null, "result": result}],
    })
}

/// What a process that ends this instant leaves behind: a copy of its data
/// directory, without the lock a dead process would not hold.
pub fn crash_copy(dir: &Path) -> tempfile::TempDir {
    let copy = tempfile::tempdir().expect("a directory for the copy");
    for entry in std::fs::read_dir(dir).expect("the data directory") {
        let entry = entry.expect("an entry");
        if entry.file_name() == "nocturne.lock" || !entry.path().is_file() {
            continue;
        }
        std::fs::copy(entry.path(), copy.path().join(entry.file_name())).expect("copied");
    }
    copy
}
