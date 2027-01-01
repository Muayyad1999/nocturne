//! What the switches last said about their ports, ready to be asked: which
//! addresses are on one, who names itself there, what sort of socket it is.
//!
//! Kept from one question to the next and read again for a device only once
//! something new was collected from it, so a list of cameras costs each table
//! once.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use nocturne_app::{App, AppBuilder, AppResult, Event, collect};
use nocturne_cabling::ident::{self, is_bundle, port_key};
use nocturne_cabling::rules::{Heard, Medium, medium};
use nocturne_drivers::model::{Interface, Kind, MacEntry, Neighbor};
use parking_lot::Mutex;
use tokio::sync::broadcast::{self, error::TryRecvError};

use super::look::Look;
use crate::picture::Seen;

/// Somebody who names itself on a port.
#[derive(Clone, Debug)]
pub struct Neighbour {
    pub name: String,
    pub address: String,
    pub heard: Heard,
}

/// One table of addresses.
#[derive(Clone, Debug, Default)]
pub struct Learnt {
    pub at: i64,
    /// By the key of the port. An address once a port, whatever the VLANs.
    pub on: HashMap<String, BTreeSet<String>>,
}

/// Everything one device said.
#[derive(Debug, Default)]
pub struct Said {
    pub learnt: Option<Learnt>,
    pub heard: HashMap<String, Vec<Neighbour>>,
    media: HashMap<String, Medium>,
    /// The link group a port is a member of.
    group: HashMap<String, String>,
    /// Link groups that do not say which ports they are made of.
    closed: HashSet<String>,
    /// Ports with an IP address of their own: none of these is in a group.
    routed: HashSet<String>,
    /// What the table before had: read only when somebody is in none now.
    before: OnceLock<Option<Learnt>>,
}

impl Said {
    /// A port by its key, a member of a link group as the group.
    pub fn port<'a>(&'a self, key: &'a str) -> &'a str {
        self.group.get(key).map_or(key, String::as_str)
    }

    pub fn members(&self, port: &str) -> Vec<String> {
        let mut members: Vec<String> = self
            .group
            .iter()
            .filter(|(_, group)| *group == port)
            .map(|(member, _)| member.clone())
            .collect();
        members.sort_by_cached_key(|member| ident::in_order(member));
        members
    }

    pub fn on(&self, port: &str) -> impl Iterator<Item = &str> {
        self.learnt
            .iter()
            .filter_map(move |learnt| learnt.on.get(port))
            .flatten()
            .map(String::as_str)
    }

    pub fn heard_on(&self, port: &str) -> &[Neighbour] {
        self.heard.get(port).map(Vec::as_slice).unwrap_or_default()
    }

    /// Who may be at the other end of a link group that does not say what it is
    /// made of. Its members learn nothing under their own names, the group does
    /// that for them, and still hear who is there.
    pub fn may_be_behind(&self, port: &str) -> impl Iterator<Item = &Neighbour> {
        self.heard
            .iter()
            .filter(|_| self.closed.contains(port))
            .filter(|(key, _)| {
                !self.closed.contains(*key)
                    && !self.routed.contains(*key)
                    && self.on(key).next().is_none()
            })
            .flat_map(|(_, heard)| heard)
    }

    /// The ports somebody with one of these addresses is on.
    pub fn ports_of<'a>(&'a self, macs: &'a [String]) -> impl Iterator<Item = &'a str> {
        self.learnt
            .iter()
            .flat_map(|learnt| &learnt.on)
            .filter(|(_, on)| macs.iter().any(|mac| on.contains(mac)))
            .map(|(port, _)| port.as_str())
    }

    pub fn medium(&self, port: &str) -> Medium {
        let of = |port: &str| self.media.get(port).copied().unwrap_or(Medium::NotKnown);
        // A group is made of what its members are made of.
        let members = self.members(port);
        match members.first() {
            Some(first) if members.iter().all(|other| of(other) == of(first)) => of(first),
            Some(_) => Medium::NotKnown,
            None => of(port),
        }
    }

    /// The port an address was on, in the table before the last one.
    pub fn before(&self, app: &App, device: &Seen, mac: &str) -> Option<(i64, String)> {
        let before = self.before.get_or_init(|| {
            collect::previous(app, &device.id, Kind::MacTable)
                .inspect_err(|err| tracing::warn!("an earlier table cannot be read: {err}"))
                .ok()
                .flatten()
                .map(|stored| {
                    let rows: Vec<MacEntry> = stored.typed();
                    learnt(stored.collected_at, rows, device.long, &self.group)
                })
        });
        let before = before.as_ref()?;
        let (port, _) = before.on.iter().find(|(_, macs)| macs.contains(mac))?;
        Some((before.at, port.clone()))
    }
}

fn learnt(at: i64, rows: Vec<MacEntry>, long: bool, group: &HashMap<String, String>) -> Learnt {
    let mut learnt = Learnt {
        at,
        ..Learnt::default()
    };
    for row in rows {
        let (Some(mac), false) = (ident::mac(&row.mac), row.interface.trim().is_empty()) else {
            continue;
        };
        let key = port_key(&row.interface, long);
        let port = group.get(&key).cloned().unwrap_or(key);
        learnt.on.entry(port).or_default().insert(mac);
    }
    learnt
}

/// What one reading of every kind comes to.
#[derive(Default)]
struct Raw {
    macs: Option<(i64, Vec<MacEntry>)>,
    heard: Vec<Neighbor>,
    ports: Vec<Interface>,
}

impl Raw {
    fn said(self, long: bool) -> Said {
        let mut group = HashMap::new();
        let mut media = HashMap::new();
        let (mut closed, mut routed) = (HashSet::new(), HashSet::new());
        for port in &self.ports {
            let key = port_key(&port.name, long);
            if port.members.is_none() && is_bundle(&port.name) {
                closed.insert(key.clone());
            }
            if !port.ipv4.is_empty() || !port.ipv6.is_empty() {
                routed.insert(key.clone());
            }
            for member in port.members.iter().flatten() {
                group.insert(port_key(member, long), key.clone());
            }
            media.insert(key, medium(&port.name, &port.kind));
        }
        let mut heard: HashMap<String, Vec<Neighbour>> = HashMap::new();
        for one in self.heard {
            let key = port_key(&one.local_interface, long);
            let port = group.get(&key).cloned().unwrap_or(key);
            heard.entry(port).or_default().push(Neighbour {
                heard: Heard::of(&one.protocol, &one.capabilities),
                name: one.device.trim().to_owned(),
                address: one.address.trim().to_owned(),
            });
        }
        Said {
            learnt: self.macs.map(|(at, rows)| learnt(at, rows, long, &group)),
            heard,
            media,
            group,
            closed,
            routed,
            before: OnceLock::new(),
        }
    }
}

/// The tables, and what the map answered from them.
#[derive(Default)]
pub struct Tables(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    events: Option<broadcast::Receiver<Event>>,
    devices: HashMap<String, Arc<Said>>,
    /// Counts the changes: an answer that was asked for before one and comes
    /// after it is not kept.
    turn: u64,
    looked: HashMap<(String, Option<String>), Look>,
}

impl Kept {
    /// Forget what somebody has said something new about.
    fn catch_up(&mut self) {
        let Some(events) = self.events.as_mut() else {
            return;
        };
        loop {
            let event = match events.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Lagged(_)) => {
                    self.devices.clear();
                    self.looked.clear();
                    self.turn += 1;
                    continue;
                }
                Err(TryRecvError::Empty | TryRecvError::Closed) => return,
            };
            // The monitor collects something every few seconds, and the map
            // takes its time with every address: its answers are dropped only
            // for what they are made from.
            let moved = match event.topic.as_str() {
                "collect.updated" => {
                    let (here, elsewhere) = kinds_of(&event);
                    if let Some(id) = event.payload["device_id"].as_str()
                        && here
                    {
                        self.devices.remove(id);
                    }
                    elsewhere
                }
                "devices.changed" => {
                    for id in event.payload["ids"].as_array().into_iter().flatten() {
                        self.devices.remove(id.as_str().unwrap_or_default());
                    }
                    event.payload["change"] != "created"
                }
                _ => false,
            };
            if moved {
                self.looked.clear();
                self.turn += 1;
            }
        }
    }
}

/// Whether something was collected that is read here, and whether it is
/// something the map finds an address by.
fn kinds_of(event: &Event) -> (bool, bool) {
    let Some(kinds) = event.payload["kinds"].as_array() else {
        return (true, true);
    };
    let has = |wanted: &[Kind]| {
        kinds
            .iter()
            .filter_map(|kind| kind.as_str())
            .any(|kind| wanted.iter().any(|wanted| wanted.as_str() == kind))
    };
    (
        has(&[Kind::MacTable, Kind::Neighbors, Kind::Interfaces]),
        has(&[Kind::MacTable, Kind::Arp]),
    )
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Tables::default());
    builder.on_start(|app| {
        app.state::<Tables>().0.lock().events = Some(app.subscribe());
    });
}

/// What these devices said, as of now.
pub fn now(app: &App, devices: &[Arc<Seen>]) -> AppResult<BTreeMap<String, Arc<Said>>> {
    let tables = app.state::<Tables>();
    let mut kept = tables.0.lock();
    kept.catch_up();
    let missing: Vec<&Arc<Seen>> = devices
        .iter()
        .filter(|device| !kept.devices.contains_key(&device.id))
        .collect();
    let read = match missing.as_slice() {
        [] => Vec::new(),
        // Many at once cost one look at each table, and not one each.
        many if many.len() > 20 => all_of(app, many)?,
        few => few
            .iter()
            .map(|device| Ok((device.id.clone(), one_of(app, device)?)))
            .collect::<AppResult<_>>()?,
    };
    kept.devices
        .extend(read.into_iter().map(|(id, said)| (id, Arc::new(said))));
    Ok(devices
        .iter()
        .filter_map(|device| Some((device.id.clone(), kept.devices.get(&device.id)?.clone())))
        .collect())
}

fn one_of(app: &App, device: &Seen) -> AppResult<Said> {
    let of = |kind: Kind| collect::latest(app, &device.id, kind);
    let raw = Raw {
        macs: of(Kind::MacTable)?.map(|stored| (stored.collected_at, stored.typed())),
        heard: of(Kind::Neighbors)?
            .map(|stored| stored.typed())
            .unwrap_or_default(),
        ports: of(Kind::Interfaces)?
            .map(|stored| stored.typed())
            .unwrap_or_default(),
    };
    Ok(raw.said(device.long))
}

fn all_of(app: &App, devices: &[&Arc<Seen>]) -> AppResult<Vec<(String, Said)>> {
    let mut raw: HashMap<String, Raw> = HashMap::new();
    for stored in collect::latest_all(app, Kind::MacTable)? {
        let rows = stored.typed();
        raw.entry(stored.device_id).or_default().macs = Some((stored.collected_at, rows));
    }
    for stored in collect::latest_all(app, Kind::Neighbors)? {
        let rows = stored.typed();
        raw.entry(stored.device_id).or_default().heard = rows;
    }
    for stored in collect::latest_all(app, Kind::Interfaces)? {
        let rows = stored.typed();
        raw.entry(stored.device_id).or_default().ports = rows;
    }
    Ok(devices
        .iter()
        .map(|device| {
            let raw = raw.remove(&device.id).unwrap_or_default();
            (device.id.clone(), raw.said(device.long))
        })
        .collect())
}

/// What the map said to this question, while nothing has changed since; and
/// the turn it is now, to be given back with an answer.
pub fn looked(app: &App, what: &(String, Option<String>)) -> (u64, Option<Look>) {
    let tables = app.state::<Tables>();
    let mut kept = tables.0.lock();
    kept.catch_up();
    (kept.turn, kept.looked.get(what).cloned())
}

pub fn keep(app: &App, turn: u64, what: (String, Option<String>), look: &Look) {
    /// Enough for every row of a long list, and no end of memory for whoever
    /// asks for addresses that are nowhere.
    const MOST: usize = 20_000;
    let tables = app.state::<Tables>();
    let mut kept = tables.0.lock();
    kept.catch_up();
    if kept.turn != turn {
        return;
    }
    if kept.looked.len() >= MOST {
        kept.looked.clear();
    }
    kept.looked.insert(what, look.clone());
}
