//! What the network says, kept until something it follows from has changed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nocturne_app::collect;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::{Device, DeviceRow, Transport};
use nocturne_app::util::now_ms;
use nocturne_app::{App, profiles};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Interface, Kind as Table, MacEntry, Neighbor};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};

use super::rules;
use crate::changed::{self, What};
use crate::db::{self, LastSeen, World};
use crate::model::{Kind, mac};

/// A page opens with what is known. What takes longer than this comes after
/// it, with an event.
const PATIENCE: Duration = Duration::from_millis(700);
/// The most `locate.hosts` takes at once.
const AT_ONCE: usize = 1_000;
/// A camera seen where it was seen before is written again this seldom.
const REMEMBER_EVERY_MS: i64 = 10 * 60 * 1_000;

/// The real network, or the lab a device is simulated in. A lab is often a copy
/// of the real one, names, addresses and all, so nothing read in the one is
/// held against a device of the other.
pub type Network = Option<String>;

/// One place an address was learnt, as topology says it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Sighting {
    pub device_id: String,
    pub interface: String,
    /// `access`, `trunk` or `uplink`.
    pub kind: String,
    pub seen_at: i64,
    pub macs_on_port: usize,
}

/// What became of one question.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// The MAC address it was looked for by; none where no router lists the
    /// IP address.
    pub mac: Option<String>,
    pub sightings: Vec<Sighting>,
    pub how: Vec<String>,
}

/// A switch that could say what hangs on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    pub device_id: String,
    /// The lab it is simulated in; none for a real one.
    pub network: Network,
    pub read_at: Option<i64>,
}

/// One end of a drawn link.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct End {
    pub device: Option<String>,
    pub interface: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Link {
    pub a: End,
    pub b: End,
}

/// Everything the rules look at besides the inventory.
#[derive(Clone, Debug, Default)]
pub struct Tables {
    pub found: HashMap<Network, HashMap<String, Found>>,
    pub switches: Vec<Switch>,
    /// What each switch said of its neighbours.
    pub neighbours: HashMap<String, Vec<Neighbor>>,
    pub links: Vec<Link>,
    pub last: HashMap<String, LastSeen>,
    /// The MAC addresses read from the interfaces of a device itself.
    pub own_macs: HashMap<String, Vec<String>>,
    /// The ports of a switch that have learnt the address of another switch,
    /// by the short name of the port: whatever else is there is on the way to
    /// that one, or beyond it, and not on the port.
    pub leads: HashMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// Ports with glass in them, by switch and short name. Copper ends after a
    /// hundred metres; the far end of a fibre is often another building.
    pub fibre: HashSet<(String, String)>,
    /// Nothing has been read yet, and the reading is on its way.
    pub asking: bool,
    /// The build has nobody who answers.
    pub missing: Option<String>,
}

#[derive(Default)]
pub struct Asked {
    kept: Mutex<Option<(u64, Arc<Tables>)>>,
    /// Goes up with every change of a source.
    now: AtomicU64,
    /// One reading at a time; whoever comes meanwhile waits for the same one.
    reading: tokio::sync::Mutex<()>,
}

impl Tables {
    pub fn answer(&self, network: &Network, question: &str) -> Option<&Found> {
        self.found.get(network)?.get(question)
    }

    /// The other switches a port is known to lead to by their own address.
    pub fn led_to(&self, switch_id: &str, port: &str) -> impl Iterator<Item = &str> {
        self.leads
            .get(switch_id)
            .and_then(|ports| ports.get(&ifname::short(port)))
            .into_iter()
            .flatten()
            .map(String::as_str)
    }
}

/// Something the place of a camera follows from is not as it was.
pub fn throw_away(app: &App) {
    app.state::<Asked>().now.fetch_add(1, Ordering::SeqCst);
}

/// The MAC addresses a camera is known by: what it said itself, then what
/// stands on its label.
pub fn macs_of(device: &Device, world: &World, own: &HashMap<String, Vec<String>>) -> Vec<String> {
    let mut macs: Vec<String> = Vec::new();
    let label = world.camera(&device.id).label.as_ref();
    for mac in own
        .get(&device.id)
        .into_iter()
        .flatten()
        .chain(label.and_then(|label| label.mac.as_ref()))
    {
        if !macs.contains(mac) {
            macs.push(mac.clone());
        }
    }
    macs
}

/// Its IP address, where it has one. A host name is not looked up: that would
/// be a question to a name server every time a list is opened.
pub fn ip_of(device: &Device) -> Option<String> {
    device
        .address
        .parse::<std::net::IpAddr>()
        .ok()
        .filter(|ip| !ip.is_unspecified())
        .map(|ip| ip.to_string())
}

/// What a camera is looked for by: what names the thing before what names the
/// place in the network it has today.
pub fn questions(
    device: &Device,
    world: &World,
    own: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let mut questions = macs_of(device, world, own);
    questions.extend(ip_of(device));
    questions
}

pub async fn tables(app: &App, world: &World) -> AppResult<Arc<Tables>> {
    let asked = app.state::<Asked>();
    let wanted = asked.now.load(Ordering::SeqCst);
    let kept = asked.kept.lock().clone();
    if let Some((of, tables)) = &kept
        && *of == wanted
        && covers(tables, world)
    {
        return Ok(tables.clone());
    }
    let task = tokio::spawn(read(app.clone(), wanted));
    match tokio::time::timeout(PATIENCE, task).await {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(_)) => Err(AppError::internal(
            "looking for the cameras in the switches' tables stopped unexpectedly",
        )),
        // It goes on, and tells when it is done. Until then what was known
        // before is better than nothing, and says that it is being read.
        Err(_) => Ok(Arc::new(match kept {
            Some((_, old)) => Tables {
                asking: true,
                ..(*old).clone()
            },
            None => Tables {
                asking: true,
                ..Tables::default()
            },
        })),
    }
}

/// Whether every camera there is now was asked about.
fn covers(tables: &Tables, world: &World) -> bool {
    tables.missing.is_some()
        || world.cameras().all(|row| {
            let network = row.device.network();
            questions(&row.device, world, &tables.own_macs)
                .iter()
                .all(|question| tables.answer(&network, question).is_some())
        })
}

async fn read(app: App, wanted: u64) -> AppResult<Arc<Tables>> {
    let asked = app.state::<Asked>();
    let started = tokio::time::Instant::now();
    let _reading = asked.reading.lock().await;
    let world = World::load(&app)?;
    if let Some((of, tables)) = asked.kept.lock().clone()
        && of >= wanted
        && covers(&tables, &world)
    {
        return Ok(tables);
    }
    // Before the reading: what changes while it runs is not in it.
    let of = asked.now.load(Ordering::SeqCst);
    let tables = Arc::new(load(&app, &world).await?);
    *asked.kept.lock() = Some((of, tables.clone()));
    remember(&app, &world, &tables)?;
    if started.elapsed() >= PATIENCE {
        // Whoever asked has gone on without it.
        changed::tell(&app, &[], What::Where);
    }
    Ok(tables)
}

async fn load(app: &App, world: &World) -> AppResult<Tables> {
    let mut tables = Tables {
        switches: switches(app, world)?,
        last: db::last_seen(app)?,
        ..Tables::default()
    };
    for stored in collect::latest_all(app, Table::Neighbors)? {
        tables
            .neighbours
            .insert(stored.device_id.clone(), stored.typed());
    }
    own_addresses(app, world, &mut tables)?;
    ways(app, world, &mut tables)?;

    match app.rpc("topology.manual.list", json!({})).await {
        Ok(links) => tables.links = serde_json::from_value(links).unwrap_or_default(),
        Err(err) if err.code == "unknown_method" => {}
        Err(err) => return Err(err),
    }

    // Each network is asked for its own cameras. Asked without naming it, an
    // address that both have would be answered for the real one alone.
    let mut asked: BTreeMap<Network, Vec<String>> = BTreeMap::new();
    let mut known = HashSet::new();
    for row in world.cameras() {
        let network = row.device.network();
        for question in questions(&row.device, world, &tables.own_macs) {
            if known.insert((network.clone(), question.clone())) {
                asked.entry(network.clone()).or_default().push(question);
            }
        }
    }
    for (network, questions) in asked {
        let mut answers = HashMap::new();
        for some in questions.chunks(AT_ONCE) {
            let mut params = json!({"queries": some});
            if let Some(lab) = &network {
                params["lab_id"] = json!(lab);
            }
            match app.rpc("locate.hosts", params).await {
                Ok(Value::Array(rows)) => {
                    for row in &rows {
                        let Some(query) = row["query"].as_str() else {
                            continue;
                        };
                        answers.insert(query.to_string(), found(row));
                    }
                }
                Ok(_) => {}
                Err(err) if err.code == "unknown_method" => {
                    tables.missing = Some("This build has no map of the network, so nobody can say on which port a camera hangs. Building and box can be written by hand.".into());
                    return Ok(tables);
                }
                // A lab nobody has read yet, or one that is gone: nothing is
                // known of its cameras, and all of the others.
                Err(err) if network.is_some() && err.code == "not_found" => {}
                Err(err) => return Err(err),
            }
        }
        for question in questions {
            answers.entry(question).or_default();
        }
        tables.found.insert(network, answers);
    }
    Ok(tables)
}

/// Six bytes that name one interface: no zeroes, and no group of receivers.
fn names_one(mac: &str) -> bool {
    mac != "00:00:00:00:00:00"
        && u8::from_str_radix(&mac[..2], 16).is_ok_and(|first| first & 1 == 0)
}

/// Whose MAC address is whose, and which ports end in glass.
fn own_addresses(app: &App, world: &World, tables: &mut Tables) -> AppResult<()> {
    for stored in collect::latest_all(app, Table::Interfaces)? {
        let Some(device) = world.device(&stored.device_id) else {
            continue;
        };
        let mut macs: Vec<String> = Vec::new();
        for interface in stored.typed::<Interface>() {
            if fibre(&interface.kind) {
                tables
                    .fibre
                    .insert((device.id.clone(), ifname::short(&interface.name)));
            }
            if let Some(mac) = mac(&interface.mac).filter(|mac| names_one(mac))
                && !macs.contains(&mac)
            {
                macs.push(mac);
            }
        }
        if !macs.is_empty() {
            tables.own_macs.insert(device.id.clone(), macs);
        }
    }
    Ok(())
}

/// Whether a kind of port, as IEEE 802.3 names it and a switch repeats it, is
/// glass: `1000BaseLX SFP`, `10GBase-SR`.
fn fibre(kind: &str) -> bool {
    let kind = kind.to_ascii_uppercase().replace('-', "");
    kind.split("BASE").skip(1).any(|after| {
        [
            "SX", "LX", "LH", "EX", "ZX", "BX", "FX", "SR", "LR", "ER", "ZR",
        ]
        .iter()
        .any(|glass| after.starts_with(glass))
    })
}

/// Which port of each switch leads to which other one, by the address of that
/// one in its table. It says so also where no neighbour protocol runs.
fn ways(app: &App, world: &World, tables: &mut Tables) -> AppResult<()> {
    let mut switch_of: HashMap<(Network, &str), &str> = HashMap::new();
    for switch in &tables.switches {
        for mac in tables.own_macs.get(&switch.device_id).into_iter().flatten() {
            switch_of.insert((switch.network.clone(), mac), &switch.device_id);
        }
    }
    let mut leads: HashMap<String, BTreeMap<String, BTreeSet<String>>> = HashMap::new();
    for stored in collect::latest_all(app, Table::MacTable)? {
        let Some(device) = world.device(&stored.device_id) else {
            continue;
        };
        let network = device.network();
        for entry in stored.typed::<MacEntry>() {
            let Some(mac) = mac(&entry.mac) else {
                continue;
            };
            if let Some(other) = switch_of.get(&(network.clone(), mac.as_str()))
                && *other != device.id
                && !entry.interface.trim().is_empty()
            {
                leads
                    .entry(device.id.clone())
                    .or_default()
                    .entry(ifname::short(&entry.interface))
                    .or_default()
                    .insert((*other).to_string());
            }
        }
    }
    tables.leads = leads;
    Ok(())
}

fn found(row: &Value) -> Found {
    let answer = &row["found"];
    if answer.is_object() {
        return Found {
            mac: answer["mac"].as_str().map(str::to_string),
            sightings: serde_json::from_value(answer["locations"].clone()).unwrap_or_default(),
            how: serde_json::from_value(answer["how"].clone()).unwrap_or_default(),
        };
    }
    Found {
        mac: None,
        sightings: Vec::new(),
        how: row["error"]["message"]
            .as_str()
            .map(|message| vec![message.to_string()])
            .unwrap_or_default(),
    }
}

/// Who could say what hangs on it: whatever has a table of addresses, a device
/// type that reads one, or the word of somebody that it is a switch. What type
/// that one is, is found out when it is first read.
pub fn switches(app: &App, world: &World) -> AppResult<Vec<Switch>> {
    let read: HashMap<String, i64> = collect::latest_all(app, Table::MacTable)?
        .into_iter()
        .map(|stored| (stored.device_id, stored.collected_at))
        .collect();
    // One look per device type, not per device.
    let mut reads_one: HashMap<String, bool> = HashMap::new();
    let mut could = |row: &DeviceRow| {
        let profile = Some(row.device.profile.as_str())
            .filter(|profile| !profile.is_empty())
            .or(row.state.detected_profile.as_deref())
            .unwrap_or_default();
        *reads_one.entry(profile.to_string()).or_insert_with(|| {
            profiles::platform(app, profile).is_ok_and(|platform| {
                collect::supported_kinds(&platform).contains(&Table::MacTable)
            })
        })
    };
    Ok(world
        .rows
        .iter()
        .filter(|row| Kind::of(&row.device).is_none())
        .filter(|row| {
            read.contains_key(&row.device.id)
                || (row.device.transport != Transport::None
                    && (row.device.role == "switch" || could(row)))
        })
        .map(|row| Switch {
            device_id: row.device.id.clone(),
            network: row.device.network(),
            read_at: read.get(&row.device.id).copied(),
        })
        .collect())
}

/// Keep where each camera was seen, for the day it falls silent.
fn remember(app: &App, world: &World, tables: &Tables) -> AppResult<()> {
    let now = now_ms();
    let looked = rules::Looked::at(world, tables);
    let seen: Vec<(String, LastSeen)> = world
        .cameras()
        .filter_map(|row| {
            let seen = looked.seen_on(&row.device.id)?;
            let last = LastSeen {
                switch_id: seen.switch_id.clone(),
                port: seen.port.clone(),
                others: u32::try_from(seen.others).unwrap_or(u32::MAX),
                at: seen.at.min(now),
            };
            let news = tables.last.get(&row.device.id).is_none_or(|known| {
                known.switch_id != last.switch_id
                    || known.port != last.port
                    || known.others != last.others
                    || last.at - known.at > REMEMBER_EVERY_MS
            });
            news.then(|| (row.device.id.clone(), last))
        })
        .collect();
    db::remember_seen(app, &seen)
}
