//! The tables of this feature's own, and the whole inventory as it is at
//! one moment.
//!
//! `camera` holds one record a device, `camera_step` and `camera_edit` what
//! was written to them when and by whom (what *Undo* takes back, and how two
//! people find out that they wrote in the same cell), `camera_doing` what a
//! step that is being written has to put back if it is cut off
//! ([`crate::save::whole`]), `camera_last` where a
//! camera was last seen: a switch forgets a silent camera within minutes, and
//! a silent camera is the one somebody is looking for.

use std::collections::HashMap;

use nocturne_app::error::AppResult;
use nocturne_app::inventory::{self, DeviceFilter};
use nocturne_app::model::{Device, DeviceRow};
use nocturne_app::{App, AppBuilder};
use parking_lot::Mutex;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Camera, Kind};
use crate::save::whole::Before;

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS camera (
    device_id TEXT PRIMARY KEY,
    rev       INTEGER NOT NULL,
    device_at INTEGER NOT NULL,
    body      TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS camera_step (
    id     TEXT PRIMARY KEY,
    at     INTEGER NOT NULL,
    who    TEXT NOT NULL,
    title  TEXT NOT NULL,
    undoes TEXT,
    undone TEXT,
    added  TEXT NOT NULL,
    logins TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS camera_edit (
    id        INTEGER PRIMARY KEY,
    step      TEXT NOT NULL,
    at        INTEGER NOT NULL,
    who       TEXT NOT NULL,
    device_id TEXT NOT NULL,
    field     TEXT NOT NULL,
    before    TEXT NOT NULL,
    after     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS camera_edit_device ON camera_edit (device_id, at);
CREATE INDEX IF NOT EXISTS camera_edit_step ON camera_edit (step);
CREATE TABLE IF NOT EXISTS camera_doing (
    step   TEXT PRIMARY KEY,
    before TEXT
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS camera_last (
    device_id TEXT PRIMARY KEY,
    switch_id TEXT NOT NULL,
    port      TEXT NOT NULL,
    others    INTEGER NOT NULL,
    at        INTEGER NOT NULL,
    mac       TEXT NOT NULL,
    address   TEXT NOT NULL
) WITHOUT ROWID;
";

/// One writer at a time, from reading what a cell holds to writing it: two
/// people saving the same cell must meet here, not in the table.
#[derive(Default)]
pub struct Writing(pub Mutex<()>);

/// What one field was and became.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    pub device_id: String,
    pub field: String,
    pub before: Value,
    pub after: Value,
    #[serde(default)]
    pub at: i64,
    #[serde(default)]
    pub who: String,
}

/// What one press of *Save* or *Take in* did.
#[derive(Clone, Debug, Default)]
pub struct Step {
    pub id: String,
    pub at: i64,
    pub who: String,
    pub title: String,
    /// The step this one took back.
    pub undoes: Option<String>,
    /// The step that took this one back.
    pub undone: Option<String>,
    /// Devices that did not exist before it, with the moment they were made.
    pub added: Vec<Added>,
    /// Entries of the vault it made, by id.
    pub logins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Added {
    pub device_id: String,
    /// `updated_at` of the device when the step was done. A later one means
    /// that somebody has worked on it since.
    pub at: i64,
}

/// A camera's record with the moment its device was last written from here.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    pub camera: Camera,
    /// `updated_at` of the device after our last write. Another one now means
    /// that somebody changed the device elsewhere.
    pub device_at: i64,
}

/// The port a camera was last seen on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastSeen {
    pub switch_id: String,
    pub port: String,
    /// How many more were learnt there: on a port with several the building of
    /// the switch says nothing about the camera, then as now.
    pub others: u32,
    pub at: i64,
    /// What it was found by. Somebody may correct either, and then that was
    /// the port of another device.
    pub mac: String,
    pub address: String,
}

fn json_of<T: serde::de::DeserializeOwned>(text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn text<T: Serialize>(value: &T) -> rusqlite::Result<String> {
    serde_json::to_string(value)
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))
}

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// Every record.
pub fn records(app: &App) -> AppResult<HashMap<String, Kept>> {
    app.store().with(|conn| {
        conn.prepare_cached("SELECT device_id, device_at, body FROM camera")?
            .query_map([], |row| {
                let mut camera: Camera = json_of(&row.get::<_, String>(2)?)?;
                camera.device_id = row.get(0)?;
                Ok((
                    camera.device_id.clone(),
                    Kept {
                        camera,
                        device_at: row.get(1)?,
                    },
                ))
            })?
            .collect()
    })
}

/// The record of one device. One that nobody has written anything in is an
/// empty record, not a missing one: a device becomes a camera by its role.
pub fn record(app: &App, device_id: &str) -> AppResult<Kept> {
    let found = app.store().with(|conn| {
        conn.prepare_cached("SELECT device_at, body FROM camera WHERE device_id = ?1")?
            .query_row([device_id], |row| {
                Ok(Kept {
                    camera: json_of(&row.get::<_, String>(1)?)?,
                    device_at: row.get(0)?,
                })
            })
            .optional()
    })?;
    Ok(found.unwrap_or_else(|| Kept {
        camera: Camera::new(device_id),
        device_at: 0,
    }))
}

/// Write a step with everything it changed, or nothing of it.
pub fn commit(app: &App, step: &Step, edits: &[Edit], kept: &[Kept]) -> AppResult<()> {
    app.store().transaction(|tx| {
        for one in kept {
            tx.prepare_cached(
                "INSERT INTO camera (device_id, rev, device_at, body) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (device_id) DO UPDATE SET rev = ?2, device_at = ?3, body = ?4",
            )?
            .execute(params![
                one.camera.device_id,
                one.camera.rev,
                one.device_at,
                text(&one.camera)?
            ])?;
        }
        tx.prepare_cached(
            "INSERT INTO camera_step (id, at, who, title, undoes, added, logins)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?
        .execute(params![
            step.id,
            step.at,
            step.who,
            step.title,
            step.undoes,
            text(&step.added)?,
            text(&step.logins)?
        ])?;
        tx.prepare_cached("DELETE FROM camera_doing WHERE step = ?1")?
            .execute([&step.id])?;
        if let Some(undoes) = &step.undoes {
            tx.prepare_cached("UPDATE camera_step SET undone = ?2 WHERE id = ?1")?
                .execute(params![undoes, step.id])?;
            // What that step had added is still to go.
            tx.prepare_cached(
                "INSERT OR REPLACE INTO camera_doing (step, before) VALUES (?1, NULL)",
            )?
            .execute([undoes])?;
        }
        for edit in edits {
            tx.prepare_cached(
                "INSERT INTO camera_edit (step, at, who, device_id, field, before, after)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                step.id,
                step.at,
                step.who,
                edit.device_id,
                edit.field,
                text(&edit.before)?,
                text(&edit.after)?
            ])?;
        }
        Ok(())
    })
}

/// Put down what a step has to put back if it is cut off.
pub fn begin(app: &App, step: &str, before: &Before) -> AppResult<()> {
    app.store().with(|conn| {
        conn.prepare_cached("INSERT OR REPLACE INTO camera_doing (step, before) VALUES (?1, ?2)")?
            .execute(params![step, text(before)?])
            .map(|_| ())
    })
}

/// Nothing of this step is left to do or to put back.
pub fn finished(app: &App, step: &str) -> AppResult<()> {
    app.store().with(|conn| {
        conn.prepare_cached("DELETE FROM camera_doing WHERE step = ?1")?
            .execute([step])
            .map(|_| ())
    })
}

/// The steps that were cut off, with what to put back; none for one that was
/// being taken back.
pub fn unfinished(app: &App) -> AppResult<Vec<(String, Option<Before>)>> {
    app.store().with(|conn| {
        conn.prepare_cached("SELECT step, before FROM camera_doing")?
            .query_map([], |row| {
                let before: Option<String> = row.get(1)?;
                let before = before.map(|text| json_of(&text)).transpose()?;
                Ok((row.get(0)?, before))
            })?
            .collect()
    })
}

pub fn step(app: &App, id: &str) -> AppResult<Option<Step>> {
    app.store().with(|conn| {
        conn.prepare_cached(
            "SELECT at, who, title, undoes, undone, added, logins FROM camera_step WHERE id = ?1",
        )?
        .query_row([id], |row| {
            Ok(Step {
                id: id.to_string(),
                at: row.get(0)?,
                who: row.get(1)?,
                title: row.get(2)?,
                undoes: row.get(3)?,
                undone: row.get(4)?,
                added: json_of(&row.get::<_, String>(5)?)?,
                logins: json_of(&row.get::<_, String>(6)?)?,
            })
        })
        .optional()
    })
}

fn edit_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<Edit> {
    Ok(Edit {
        device_id: row.get(0)?,
        field: row.get(1)?,
        before: value(&row.get::<_, String>(2)?),
        after: value(&row.get::<_, String>(3)?),
        at: row.get(4)?,
        who: row.get(5)?,
    })
}

pub fn edits_of_step(app: &App, step: &str) -> AppResult<Vec<Edit>> {
    app.store().with(|conn| {
        conn.prepare_cached(
            "SELECT device_id, field, before, after, at, who FROM camera_edit
             WHERE step = ?1 ORDER BY id",
        )?
        .query_map([step], edit_of)?
        .collect()
    })
}

/// The last edit of one field after `since`: whoever read the camera before
/// it does not know of it.
pub fn edited_since(
    app: &App,
    device_id: &str,
    field: &str,
    since: i64,
) -> AppResult<Option<Edit>> {
    app.store().with(|conn| {
        conn.prepare_cached(
            "SELECT device_id, field, before, after, at, who FROM camera_edit
             WHERE device_id = ?1 AND at > ?2 AND field = ?3 ORDER BY id DESC LIMIT 1",
        )?
        .query_row(params![device_id, since, field], edit_of)
        .optional()
    })
}

pub fn last_seen(app: &App) -> AppResult<HashMap<String, LastSeen>> {
    app.store().with(|conn| {
        conn.prepare_cached(
            "SELECT device_id, switch_id, port, others, at, mac, address FROM camera_last",
        )?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                LastSeen {
                    switch_id: row.get(1)?,
                    port: row.get(2)?,
                    others: row.get(3)?,
                    at: row.get(4)?,
                    mac: row.get(5)?,
                    address: row.get(6)?,
                },
            ))
        })?
        .collect()
    })
}

pub fn remember_seen(app: &App, seen: &[(String, LastSeen)]) -> AppResult<()> {
    if seen.is_empty() {
        return Ok(());
    }
    app.store().transaction(|tx| {
        for (device_id, last) in seen {
            tx.prepare_cached(
                "INSERT INTO camera_last (device_id, switch_id, port, others, at, mac, address)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (device_id) DO UPDATE
                 SET switch_id = ?2, port = ?3, others = ?4, at = ?5, mac = ?6, address = ?7",
            )?
            .execute(params![
                device_id,
                last.switch_id,
                last.port,
                last.others,
                last.at,
                last.mac,
                last.address
            ])?;
        }
        Ok(())
    })
}

/// A device is gone: its record goes with it. Its edits stay, because a step
/// that is taken back must be able to say what it cannot bring back.
pub fn forget(app: &App, device_ids: &[String]) -> AppResult<()> {
    app.store().transaction(|tx| {
        for id in device_ids {
            tx.prepare_cached("DELETE FROM camera WHERE device_id = ?1")?
                .execute([id])?;
            tx.prepare_cached("DELETE FROM camera_last WHERE device_id = ?1")?
                .execute([id])?;
        }
        Ok(())
    })
}

/// The inventory and the records beside it, read once for one question.
pub struct World {
    pub rows: Vec<DeviceRow>,
    index: HashMap<String, usize>,
    records: HashMap<String, Kept>,
    empty: Camera,
}

impl World {
    pub fn load(app: &App) -> AppResult<World> {
        let rows = inventory::list(app, &DeviceFilter::default())?;
        let index = rows
            .iter()
            .enumerate()
            .map(|(at, row)| (row.device.id.clone(), at))
            .collect();
        Ok(World {
            rows,
            index,
            records: records(app)?,
            empty: Camera::default(),
        })
    }

    pub fn row(&self, device_id: &str) -> Option<&DeviceRow> {
        self.index.get(device_id).map(|at| &self.rows[*at])
    }

    pub fn device(&self, device_id: &str) -> Option<&Device> {
        self.row(device_id).map(|row| &row.device)
    }

    /// The record of a device; empty where nobody wrote one.
    pub fn camera(&self, device_id: &str) -> &Camera {
        self.records
            .get(device_id)
            .map_or(&self.empty, |kept| &kept.camera)
    }

    /// Whether anything was ever written about it here.
    pub fn has_record(&self, device_id: &str) -> bool {
        self.records.contains_key(device_id)
    }

    pub fn kept(&self, device_id: &str) -> Kept {
        self.records
            .get(device_id)
            .cloned()
            .unwrap_or_else(|| Kept {
                camera: Camera::new(device_id),
                device_at: 0,
            })
    }

    /// What a client says it read: the later of our own last write and the
    /// device's, because a device is changed from other screens as well.
    pub fn rev(&self, device_id: &str) -> i64 {
        let device = self.device(device_id).map_or(0, |device| device.updated_at);
        self.camera(device_id).rev.max(device)
    }

    /// Every camera, recorder, encoder and intercom.
    pub fn cameras(&self) -> impl Iterator<Item = &DeviceRow> {
        self.rows
            .iter()
            .filter(|row| Kind::of(&row.device).is_some())
    }

    /// A device by its name, whichever network it is in: a name is given once.
    pub fn named(&self, name: &str) -> Option<&Device> {
        self.rows
            .iter()
            .map(|row| &row.device)
            .find(|device| device.name.eq_ignore_ascii_case(name.trim()))
    }

    /// The device of one network a neighbour calls by this name, or by the
    /// first part of a fully qualified one: `SW-B2.campus.example`. A copy of
    /// that device in a lab is called the same and is another one.
    pub fn neighbour(&self, network: &Option<String>, name: &str) -> Option<&Device> {
        let name = name.trim();
        let called = |name: &str| {
            self.rows.iter().map(|row| &row.device).find(|device| {
                !name.is_empty()
                    && device.name.eq_ignore_ascii_case(name)
                    && device.network() == *network
            })
        };
        called(name).or_else(|| {
            name.parse::<std::net::IpAddr>()
                .is_err()
                .then(|| called(name.split('.').next().unwrap_or_default()))
                .flatten()
        })
    }
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Writing::default());
    if let Err(err) = builder.store().with(|conn| conn.execute_batch(TABLES)) {
        // Every method then says what is wrong; the rest of the program runs.
        tracing::error!(%err, "the tables of the cameras could not be made");
    }
}
