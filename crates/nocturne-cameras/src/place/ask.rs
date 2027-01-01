//! What the network says, kept until something it follows from has changed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nocturne_app::collect;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::{Device, DeviceRow, Transport};
use nocturne_app::util::now_ms;
use nocturne_app::{App, profiles};
use nocturne_drivers::model::{Interface, Kind as Table, Neighbor};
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
    pub lab: Option<String>,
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
    pub found: HashMap<String, Found>,
    pub switches: Vec<Switch>,
    /// What each switch said of its neighbours.
    pub neighbours: HashMap<String, Vec<Neighbor>>,
    pub links: Vec<Link>,
    pub last: HashMap<String, LastSeen>,
    /// A MAC address read from the camera itself.
    pub own_macs: HashMap<String, Vec<String>>,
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

/// Something the place of a camera follows from is not as it was.
pub fn throw_away(app: &App) {
    app.state::<Asked>().now.fetch_add(1, Ordering::SeqCst);
}

/// What a camera is looked for by: what names the thing before what names the
/// place in the network it has today.
pub fn questions(
    device: &Device,
    world: &World,
    own: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let mut questions: Vec<String> = Vec::new();
    let mut add = |text: String| {
        if !text.is_empty() && !questions.contains(&text) {
            questions.push(text);
        }
    };
    for mac in own.get(&device.id).into_iter().flatten() {
        add(mac.clone());
    }
    if let Some(label) = &world.camera(&device.id).label
        && let Some(mac) = &label.mac
    {
        add(mac.clone());
    }
    // A host name is not looked up: that would be a question to a name server
    // every time a list is opened.
    if let Ok(ip) = device.address.parse::<std::net::IpAddr>() {
        add(ip.to_string());
    }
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
            questions(&row.device, world, &tables.own_macs)
                .iter()
                .all(|question| tables.found.contains_key(question))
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
    for row in world.cameras() {
        let Some(stored) = collect::latest(app, &row.device.id, Table::Interfaces)? else {
            continue;
        };
        let macs: Vec<String> = stored
            .typed::<Interface>()
            .iter()
            .filter_map(|interface| mac(&interface.mac))
            .collect();
        if !macs.is_empty() {
            tables.own_macs.insert(row.device.id.clone(), macs);
        }
    }

    match app.rpc("topology.manual.list", json!({})).await {
        Ok(links) => tables.links = serde_json::from_value(links).unwrap_or_default(),
        Err(err) if err.code == "unknown_method" => {}
        Err(err) => return Err(err),
    }

    let mut questions: Vec<String> = Vec::new();
    let mut known = HashSet::new();
    for row in world.cameras() {
        for question in self::questions(&row.device, world, &tables.own_macs) {
            if known.insert(question.clone()) {
                questions.push(question);
            }
        }
    }
    for some in questions.chunks(AT_ONCE) {
        match app.rpc("locate.hosts", json!({"queries": some})).await {
            Ok(Value::Array(rows)) => {
                for row in &rows {
                    let Some(query) = row["query"].as_str() else {
                        continue;
                    };
                    tables.found.insert(query.to_string(), found(row));
                }
            }
            Ok(_) => {}
            Err(err) if err.code == "unknown_method" => {
                tables.missing = Some("This build has no map of the network, so nobody can say on which port a camera hangs. Building and box can be written by hand.".into());
                break;
            }
            Err(err) => return Err(err),
        }
    }
    Ok(tables)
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
            lab: row.device.lab.as_ref().map(|lab| lab.lab_id.clone()),
            read_at: read.get(&row.device.id).copied(),
        })
        .collect())
}

/// Keep where each camera was seen, for the day it falls silent.
fn remember(app: &App, world: &World, tables: &Tables) -> AppResult<()> {
    let now = now_ms();
    let seen: Vec<(String, LastSeen)> = world
        .cameras()
        .filter_map(|row| {
            let seen = rules::seen_on(&row.device, world, tables)?;
            let last = LastSeen {
                switch_id: seen.switch_id,
                port: seen.port,
                at: seen.at.min(now),
            };
            let news = tables.last.get(&row.device.id).is_none_or(|known| {
                known.switch_id != last.switch_id
                    || known.port != last.port
                    || last.at - known.at > REMEMBER_EVERY_MS
            });
            news.then(|| (row.device.id.clone(), last))
        })
        .collect();
    db::remember_seen(app, &seen)
}
