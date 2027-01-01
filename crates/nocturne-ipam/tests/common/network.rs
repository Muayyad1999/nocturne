//! A few devices whose tables were read at times the test chooses.
//!
//! `mod.rs` beside this has a simulated campus that is read through its own
//! command line, and what it says is as of now. A question about 04:32 needs
//! a table of 04:32, so these are written the way a collection stores them.

use nocturne_app::collect::Stored;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppBuilder};
use nocturne_drivers::model::{Facts, Kind};
use serde_json::{Value, json};

pub const MINUTE: i64 = 60_000;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

/// So many minutes before this test process began: the same moment however
/// often it is asked for.
pub fn minutes_ago(minutes: i64) -> i64 {
    static BEGAN: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *BEGAN.get_or_init(now_ms) - minutes * MINUTE
}

/// Does this text carry a raw millisecond timestamp where a person reads it?
pub fn says_an_epoch(text: &str) -> bool {
    let characters: Vec<char> = text.chars().collect();
    characters
        .windows(13)
        .any(|run| run.iter().all(char::is_ascii_digit))
}

/// The id of a lab, which no person should ever read.
pub const LAB: &str = "x3yf9q";

pub struct Network {
    pub app: App,
    devices: Vec<(String, String)>,
}

impl Network {
    /// An application with this feature, and these routers in its inventory.
    pub async fn with(names: &[&str]) -> Network {
        Network::build(names, |_| {}).await
    }

    /// The same, with something else registered beside it: a neighbour this
    /// feature calls by name.
    pub async fn build(names: &[&str], beside: impl FnOnce(&mut AppBuilder)) -> Network {
        let mut builder = nocturne_app::testing::builder();
        nocturne_ipam::init(&mut builder);
        beside(&mut builder);
        Network::of(builder.build(), names).await
    }

    /// The devices put into an application that is already there.
    pub async fn of(app: App, names: &[&str]) -> Network {
        // These tests say when the tables are worked through; a watcher that
        // does the same beside them would take the news out of their answers.
        app.rpc(
            "settings.set",
            json!({"section": "ipam", "value": {"sync_on_collect": false}}),
        )
        .await
        .expect("the settings are declared");
        let mut network = Network {
            app,
            devices: Vec::new(),
        };
        for name in names {
            network.add(name, None).await;
        }
        network
    }

    /// One more device, in a lab when one is named.
    pub async fn add(&mut self, name: &str, lab: Option<&str>) {
        let mut device = json!({
            "name": name,
            "address": format!("192.0.2.{}", self.devices.len() + 1),
            "profile": "cisco_ios",
            "site": "Campus",
        });
        if let Some(lab_id) = lab {
            device["lab"] = json!({"lab_id": lab_id, "node": name});
            device["transport"] = json!("sim");
        }
        let device = self.ok("devices.create", device).await;
        let id = device["id"].as_str().expect("an id").to_string();
        self.devices.push((name.to_string(), id));
    }

    /// Store a configuration of a device, as a backup does.
    pub fn keep_configuration(&self, name: &str, text: &str) {
        self.app
            .store()
            .config_insert(&self.id(name), "running", text, "test", "")
            .expect("the store");
    }

    pub fn id(&self, name: &str) -> String {
        self.devices
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, id)| id.clone())
            .unwrap_or_else(|| panic!("a device called {name}"))
    }

    /// Store a table as the collection that read it at `at` would have.
    pub fn store(&self, name: &str, kind: Kind, at: i64, rows: Vec<Value>) {
        let (store, id) = (self.app.store(), self.id(name));
        let (newest, before) = (
            format!("collected.{}", kind.as_str()),
            format!("collected_prev.{}", kind.as_str()),
        );
        if let Some(last) = store.get::<Stored>(&newest, &id).expect("the store") {
            store.put(&before, &id, &last).expect("the store");
        }
        let table = Stored {
            device_id: id.clone(),
            kind,
            collected_at: at,
            source: "cli".to_string(),
            rows,
            unverified: false,
            missing: Vec::new(),
            kept: Vec::new(),
        };
        store.put(&newest, &id, &table).expect("the store");
    }

    /// What a device says it is: `(serial, base MAC, model, host name)`.
    pub fn facts(&self, name: &str, (serial, base_mac, model, host): (&str, &str, &str, &str)) {
        nocturne_app::inventory::update_state(&self.app, &self.id(name), |state| {
            let mut facts = Facts {
                serial: serial.to_string(),
                model: model.to_string(),
                hostname: host.to_string(),
                ..Facts::default()
            };
            if !base_mac.is_empty() {
                facts.extra.insert("base_mac".into(), base_mac.into());
            }
            state.facts = Some(facts);
        })
        .expect("the store");
    }

    /// The ARP table of a router, read at `at`: `(address, MAC, age)`.
    pub fn write_arp(&self, name: &str, at: i64, entries: &[(&str, &str, &str)]) {
        let rows = entries
            .iter()
            .map(|(ip, mac, age)| json!({"ip": ip, "mac": mac, "interface": "Vlan10", "age": age}))
            .collect();
        self.store(name, Kind::Arp, at, rows);
    }

    /// The same, and worked through as after a collection.
    pub async fn arp(&self, name: &str, at: i64, entries: &[(&str, &str, &str)]) {
        self.write_arp(name, at, entries);
        self.ok("ipam.sync", json!({})).await;
    }

    /// The interfaces of a device with their addresses, read at `at`.
    pub async fn configured(&self, name: &str, at: i64, interfaces: &[(&str, &str)]) {
        let rows = interfaces
            .iter()
            .enumerate()
            .map(|(number, (interface, cidr))| {
                json!({
                    "name": interface,
                    // A card of its own on every interface of every device.
                    "mac": format!("00:1b:21:aa:{:02x}:{number:02x}", self.devices.iter()
                        .position(|(known, _)| known == name).unwrap_or(99)),
                    // None, as from a reading that leaves addresses out.
                    "ipv4": Some(cidr).filter(|cidr| !cidr.is_empty()).into_iter().collect::<Vec<_>>(),
                    "admin_up": true,
                    "oper_up": true,
                })
            })
            .collect();
        self.store(name, Kind::Interfaces, at, rows);
        self.ok("ipam.sync", json!({})).await;
    }

    /// A method that must work.
    pub async fn ok(&self, method: &str, params: Value) -> Value {
        self.app
            .rpc(method, params)
            .await
            .unwrap_or_else(|err| panic!("{method}: {err}"))
    }

    pub async fn address(&self, ip: &str) -> Value {
        self.ok("ipam.address.get", json!({"ip": ip})).await
    }

    /// The conflicts that still want attention.
    pub async fn conflict_count(&self) -> usize {
        self.ok("ipam.conflicts", json!({}))
            .await
            .as_array()
            .map_or(0, Vec::len)
    }

    /// Wait for something that happens by itself.
    pub async fn until<Seen: Future<Output = bool>>(&self, what: &str, seen: impl Fn() -> Seen) {
        for _ in 0..200 {
            if seen().await {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("after ten seconds not yet: {what}");
    }
}
