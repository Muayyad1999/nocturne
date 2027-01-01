//! An application with the cameras in it, and a network that says where they
//! hang.
//!
//! The network is topology's part, and a feature does not link to another. So
//! `locate.hosts` is answered here from a table of addresses each test writes,
//! in the shape `docs/dev/features/topology.md` gives. That the two agree is
//! tested where both are, in `nocturne-suite/tests/cameras.rs`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::Arc;

use nocturne_app::jobs::{self, JobState};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppBuilder, AppConfig, collect};
use nocturne_drivers::model::Kind;
use parking_lot::Mutex;
use serde_json::{Value, json};

/// Where an address was learnt: switch, port, how many are there, what kind of
/// port topology takes it for.
#[derive(Clone)]
pub struct Learnt {
    pub switch: String,
    pub port: &'static str,
    pub macs: usize,
    pub kind: &'static str,
    pub at: i64,
}

#[derive(Default)]
pub struct Wires {
    /// By MAC address, or by IP address where a router lists it.
    pub learnt: BTreeMap<String, Vec<Learnt>>,
    /// IP address → MAC address, in the real network (none) or in a lab.
    pub arp: BTreeMap<(Option<String>, String), String>,
    /// By IP address: when the router was read that lists it, and what the
    /// other routers list there.
    pub routers: BTreeMap<String, (i64, Vec<(String, i64)>)>,
    pub links: Vec<Value>,
    /// Topology does not come to an end: a table as long as a phone book.
    pub stuck: bool,
    /// Every address the network was asked for, in order.
    pub asked: Vec<String>,
}

pub struct Net {
    pub app: App,
    pub wires: Arc<Mutex<Wires>>,
}

pub fn net() -> Net {
    net_in(AppConfig::in_memory())
}

pub fn net_in(config: AppConfig) -> Net {
    let mut builder = AppBuilder::new(config).expect("an app");
    nocturne_app::init(&mut builder);
    nocturne_cameras::init(&mut builder);
    let wires = Arc::new(Mutex::new(Wires::default()));
    let asked = wires.clone();
    builder
        .router
        .add("locate.hosts", move |app: App, params: Value| {
            let asked = asked.clone();
            async move {
                if asked.lock().stuck {
                    asked.lock().asked.push("stuck".into());
                    std::future::pending::<()>().await;
                }
                let mut wires = asked.lock();
                let lab = params["lab_id"].as_str().map(str::to_string);
                let rows: Vec<Value> = params["queries"]
                    .as_array()
                    .expect("queries")
                    .iter()
                    .map(|query| {
                        let query = query.as_str().expect("a text");
                        wires.asked.push(query.to_string());
                        answer(&app, &wires, &lab, query)
                    })
                    .collect();
                Ok(rows)
            }
        });
    let drawn = wires.clone();
    builder
        .router
        .add("topology.manual.list", move |_: App, _: Value| {
            let links = drawn.lock().links.clone();
            async move { Ok(links) }
        });
    let drawn = wires.clone();
    builder
        .router
        .add("topology.manual.save", move |app: App, link: Value| {
            drawn.lock().links.push(link.clone());
            app.publish("topology.changed", &json!({"reason": "manual"}));
            async move { Ok(link) }
        });
    Net {
        app: builder.build(),
        wires,
    }
}

/// One network answers, as topology's does: the lab that was named, else the
/// real one.
fn answer(app: &App, wires: &Wires, lab: &Option<String>, query: &str) -> Value {
    let (mac, ip) = match query.parse::<std::net::IpAddr>() {
        Ok(_) => match wires.arp.get(&(lab.clone(), query.to_string())) {
            Some(mac) => (mac.clone(), Some(query)),
            None => {
                return json!({"query": query, "error": {
                    "code": "not_found",
                    "message": format!("{query} is in no collected ARP table"),
                    "details": {"step": "arp"},
                }});
            }
        },
        Err(_) => (query.to_string(), None),
    };
    let locations: Vec<Value> = wires
        .learnt
        .get(&mac)
        .into_iter()
        .flatten()
        .filter_map(|one| {
            let device = nocturne_app::inventory::get(app, &one.switch).expect("a switch");
            (device.network() == *lab).then(|| {
                json!({
                    "device_id": one.switch, "device": device.name, "interface": one.port,
                    "kind": one.kind, "seen_at": one.at, "macs_on_port": one.macs,
                    "entry_kind": "dynamic", "why": "a test says so",
                })
            })
        })
        .collect();
    let best = (!locations.is_empty()).then_some(0);
    let (mac_at, others) = match ip {
        Some(ip) => match wires.routers.get(ip) {
            Some((at, others)) => (json!(at), others.clone()),
            None => (json!(now_ms()), Vec::new()),
        },
        None => (Value::Null, Vec::new()),
    };
    let other_macs: Vec<Value> = others
        .iter()
        .map(|(mac, at)| json!({"mac": mac, "at": at}))
        .collect();
    json!({"query": query, "found": {
        "mac_at": mac_at, "other_macs": other_macs,
        "mac": mac, "ip": ip, "locations": locations, "best": best,
        "how": [format!("{query} was looked for")],
    }})
}

impl Net {
    pub async fn rpc(&self, method: &str, params: Value) -> Value {
        match self.app.rpc(method, params.clone()).await {
            Ok(value) => value,
            Err(err) => panic!("{method} {params}: {err:?}"),
        }
    }

    pub async fn refused(&self, method: &str, params: Value) -> nocturne_app::error::AppError {
        match self.app.rpc(method, params.clone()).await {
            Ok(value) => panic!("{method} {params} was not refused: {value}"),
            Err(err) => err,
        }
    }

    /// A switch that was read, in a building.
    pub async fn switch(&self, name: &str, building: &str) -> String {
        let id = self.unread_switch(name, building).await;
        collect::store(&self.app, &id, Kind::MacTable, Vec::new(), "test").unwrap();
        // `collect.run` tells everybody; what is stored behind its back is not
        // told.
        nocturne_cameras::place::throw_away(&self.app);
        id
    }

    /// A switch that could be read and was not.
    pub async fn unread_switch(&self, name: &str, building: &str) -> String {
        let count = nocturne_app::inventory::list(&self.app, &Default::default())
            .unwrap()
            .len();
        let device = self
            .rpc(
                "devices.create",
                json!({"name": name, "address": format!("198.51.100.{}", count + 1),
                       "profile": "cisco_ios", "site": building, "role": "access"}),
            )
            .await;
        device["id"].as_str().unwrap().to_string()
    }

    /// Something has learnt an address; and whoever asks is told again.
    pub fn learn(&self, address: &str, learnt: Vec<Learnt>) {
        self.wires.lock().learnt.insert(address.to_string(), learnt);
        nocturne_cameras::place::throw_away(&self.app);
    }

    pub fn arp(&self, ip: &str, mac: &str) {
        self.wires.lock().arp.insert((None, ip.into()), mac.into());
        nocturne_cameras::place::throw_away(&self.app);
    }

    /// The router that lists an address was read so many minutes ago, and
    /// others list another device there.
    pub fn routers(&self, ip: &str, minutes: i64, others: &[(String, i64)]) {
        let ago = |minutes: i64| now_ms() - minutes * 60_000;
        let others = others
            .iter()
            .map(|(mac, minutes)| (mac.clone(), ago(*minutes)))
            .collect();
        self.wires
            .lock()
            .routers
            .insert(ip.into(), (ago(minutes), others));
        nocturne_cameras::place::throw_away(&self.app);
    }

    pub fn arp_in(&self, lab: &str, ip: &str, mac: &str) {
        self.wires
            .lock()
            .arp
            .insert((Some(lab.into()), ip.into()), mac.into());
        nocturne_cameras::place::throw_away(&self.app);
    }

    /// What was read from a device, as its collector keeps it.
    pub fn read(&self, device_id: &str, kind: Kind, rows: Vec<Value>) {
        collect::store(&self.app, device_id, kind, rows, "test").unwrap();
        nocturne_cameras::place::throw_away(&self.app);
    }

    /// The device is one of a lab.
    pub fn put_into_lab(&self, device_id: &str, lab: &str) {
        nocturne_app::inventory::update(
            &self.app,
            device_id,
            nocturne_app::inventory::DeviceInput {
                lab: Some(nocturne_app::model::LabRef {
                    lab_id: lab.into(),
                    node: "copy".into(),
                }),
                ..Default::default()
            },
        )
        .unwrap();
        nocturne_cameras::place::throw_away(&self.app);
    }

    /// Take rows in and wait for it.
    pub async fn add(&self, params: Value) -> Value {
        let started = self.rpc("cameras.add", params).await;
        let job = jobs::wait(&self.app, started["job_id"].as_str().expect("a job"))
            .await
            .unwrap();
        assert_eq!(job.state, JobState::Succeeded, "{job:?}");
        job.result.expect("a result")
    }

    /// One camera, and its id.
    pub async fn camera(&self, row: Value) -> String {
        let outcome = self.add(json!({"rows": [row]})).await;
        outcome["added"][0]["device_id"]
            .as_str()
            .unwrap_or_else(|| panic!("nothing was added: {outcome:#}"))
            .to_string()
    }

    pub async fn row(&self, device_id: &str) -> Value {
        let list = self.rpc("cameras.list", json!({"ids": [device_id]})).await;
        list["rows"][0].clone()
    }

    pub async fn line(&self, device_id: &str) -> String {
        self.row(device_id).await["where"]["line"]
            .as_str()
            .unwrap()
            .to_string()
    }

    pub async fn names(&self, filter: Value) -> Vec<String> {
        self.rpc("cameras.list", filter).await["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_string())
            .collect()
    }

    pub async fn save(&self, device_id: &str, set: Value) -> Value {
        let rev = self.row(device_id).await["rev"].clone();
        self.rpc(
            "cameras.save",
            json!({"rows": [{"device_id": device_id, "rev": rev, "set": set}]}),
        )
        .await
    }
}

pub fn alone(switch: &str, port: &'static str) -> Learnt {
    with(switch, port, 1)
}

/// A port with so many addresses on it.
pub fn with(switch: &str, port: &'static str, macs: usize) -> Learnt {
    Learnt {
        switch: switch.into(),
        port,
        macs,
        kind: if macs > 3 { "trunk" } else { "access" },
        at: now_ms(),
    }
}

/// The same, from a table read so many minutes ago.
pub fn ago(minutes: i64, learnt: Learnt) -> Learnt {
    Learnt {
        at: now_ms() - minutes * 60_000,
        ..learnt
    }
}

pub fn uplink(switch: &str, port: &'static str, macs: usize) -> Learnt {
    Learnt {
        kind: "uplink",
        ..with(switch, port, macs)
    }
}

pub fn mac(n: u8) -> String {
    format!("3c:ef:8c:00:01:{n:02x}")
}

/// What no answer, event, log line or file may hold.
pub const PASSWORD: &str = "Zq9-marked-pass";
pub const USER: &str = "zq9-marked-user";

pub fn no_secret(where_it_stands: &str, text: &str) {
    for secret in [PASSWORD, USER] {
        assert!(
            !text.contains(secret),
            "{where_it_stands} says `{secret}`: {text}"
        );
    }
}

/// Every file under the folder a running program keeps, with what is in it.
///
/// One is left out: the `-shm` beside a database. It holds the numbers of
/// pages and the locks on them, never a page, and Windows refuses to read the
/// locked part while the program runs. What was written is in the database
/// and in its `-wal`, and both are read.
pub fn files(folder: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    fn all(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(folder)
            .unwrap()
            .flat_map(|entry| {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    all(&path)
                } else {
                    vec![path]
                }
            })
            .collect()
    }
    let read: Vec<_> = all(folder)
        .into_iter()
        .filter(|path| !path.to_string_lossy().ends_with("-shm"))
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap_or_else(|err| {
                // The file that keeps a second instance away is locked too,
                // and it is empty: there is nothing in it to miss.
                let length = std::fs::metadata(&path).unwrap().len();
                assert_eq!(length, 0, "{} cannot be read: {err}", path.display());
                Vec::new()
            });
            (path, bytes)
        })
        .collect();
    assert!(
        read.iter()
            .any(|(path, bytes)| { path.to_string_lossy().ends_with("-wal") && !bytes.is_empty() }),
        "what the program wrote last is not among {read:?}",
        read = read.iter().map(|(path, _)| path).collect::<Vec<_>>()
    );
    read
}

/// Everything this program logs from here on, at every level.
#[derive(Clone, Default)]
pub struct Logged(Arc<Mutex<Vec<u8>>>);

impl Logged {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock()).into_owned()
    }
}

impl std::io::Write for Logged {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub fn logged() -> Logged {
    let logged = Logged::default();
    let writer = logged.clone();
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .try_init();
    tracing::info!("the log is read");
    assert!(
        logged.text().contains("the log is read"),
        "the log of this test goes elsewhere"
    );
    logged
}
