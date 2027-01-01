//! One step as it is kept: a line for ever, and every row before and after
//! for as long as it can be taken back.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};

use nocturne_app::store::Store;
use nocturne_app::{AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Body, End, Row};
use nocturne_cabling::rules::Code;
use rusqlite::{OptionalExtension, Row as SqlRow, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::types::Applied;
use crate::picture::{Change, View};

/// The most records a line of the history names.
pub const NAMED: usize = 200;

/// The part of a step that is read for every line of the history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Head {
    /// At most [`NAMED`] of them, by the names they had.
    pub refs: Vec<Named>,
    pub count: usize,
    /// Why it cannot be taken back, where that is so from the beginning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_good: Option<String>,
}

/// What a method answered: what all of them do, and what else this one has to
/// say.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(flatten)]
    pub applied: Applied,
    #[serde(flatten)]
    pub also: Map<String, Value>,
}

/// A record and what it is called.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
}

impl Named {
    pub fn of(view: &View<'_>, of: &Ref) -> Named {
        Named {
            of: of.clone(),
            name: view.name(of),
        }
    }
}

/// The part that goes when the time is over.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Detail {
    pub rows: Vec<StepRow>,
    /// What everything the rows name was called then: both ends of a cable
    /// stay readable when the switch and the cable are long gone.
    pub names: BTreeMap<Ref, String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<SiteWrite>,
    /// Reasons that were asked for and given.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub whys: Vec<Why>,
    /// The sender's clock, where the work was done before it was sent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent: Option<Sent>,
    /// What was answered, for whoever asks the same again (`once`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepRow {
    #[serde(rename = "ref")]
    pub of: Ref,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Value>,
}

/// A Site of the inventory that was written on the way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteWrite {
    pub device_id: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Why {
    /// Of which operation.
    pub i: usize,
    pub code: Code,
    /// What had to be answered.
    pub asked: String,
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// When the work was done by the clock of whoever sent it.
    pub at: i64,
    pub clock: Option<i64>,
}

impl StepRow {
    pub fn of(change: &Change) -> StepRow {
        let body = |row: &Option<std::sync::Arc<Row>>| row.as_ref().map(|row| row.body.to_value());
        StepRow {
            of: change.of.clone(),
            before: body(&change.before),
            after: body(&change.after),
        }
    }

    /// `Err` where this version cannot read what was there.
    pub fn read(&self, value: Option<&Value>) -> Result<Option<Body>, String> {
        value
            .map(|value| Body::read(self.of.kind(), &value.to_string()))
            .transpose()
    }
}

impl Detail {
    pub fn pack(&self) -> AppResult<Vec<u8>> {
        let json = serde_json::to_vec(self)?;
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        packed
            .write_all(&json)
            .and_then(|()| packed.finish())
            .map_err(|err| AppError::internal(format!("a step cannot be packed: {err}")))
    }

    pub fn unpack(packed: &[u8]) -> AppResult<Detail> {
        let mut json = Vec::new();
        flate2::read::ZlibDecoder::new(packed)
            .read_to_end(&mut json)
            .map_err(|err| AppError::internal(format!("a step cannot be read: {err}")))?;
        Ok(serde_json::from_slice(&json)?)
    }
}

/// A line of the history as it is stored.
#[derive(Clone, Debug)]
pub struct Line {
    pub id: i64,
    pub at: i64,
    pub stored_at: i64,
    pub by_id: String,
    pub by: String,
    pub title: String,
    pub how: String,
    pub ticket: Option<String>,
    pub undoes: Option<i64>,
    pub undone_by: Option<i64>,
    pub head: Head,
    pub has_detail: bool,
}

pub const COLUMNS: &str = "id, at, stored_at, by_id, by, title, how, ticket, undoes, undone_by, \
                           head, body IS NOT NULL";

impl Line {
    pub fn read(row: &SqlRow<'_>) -> rusqlite::Result<Line> {
        let head: String = row.get(10)?;
        Ok(Line {
            id: row.get(0)?,
            at: row.get(1)?,
            stored_at: row.get(2)?,
            by_id: row.get(3)?,
            by: row.get(4)?,
            title: row.get(5)?,
            how: row.get(6)?,
            ticket: row.get(7)?,
            undoes: row.get(8)?,
            undone_by: row.get(9)?,
            // One that cannot be read is a line without names, and still a
            // line.
            head: serde_json::from_str(&head).unwrap_or_default(),
            has_detail: row.get(11)?,
        })
    }
}

pub fn line(store: &Store, step: i64) -> AppResult<Option<Line>> {
    store.with(|conn| {
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM places_step WHERE id = ?1"),
            params![step],
            Line::read,
        )
        .optional()
    })
}

/// The step that took this one back, if one did.
pub fn undone_by(store: &Store, step: i64) -> AppResult<Option<i64>> {
    Ok(line(store, step)?.and_then(|line| line.undone_by))
}

pub fn detail(store: &Store, step: i64) -> AppResult<Option<Detail>> {
    let packed: Option<Vec<u8>> = store
        .with(|conn| {
            conn.query_row(
                "SELECT body FROM places_step WHERE id = ?1",
                params![step],
                |row| row.get(0),
            )
            .optional()
        })?
        .flatten();
    packed.map(|packed| Detail::unpack(&packed)).transpose()
}

/// The last step that touched a record.
pub fn last_of(store: &Store, of: &Ref) -> AppResult<Option<Line>> {
    store.with(|conn| {
        conn.query_row(
            &format!(
                "SELECT {COLUMNS} FROM places_step WHERE id = (
                     SELECT MAX(step) FROM places_step_ref WHERE ref = ?1 AND inside = 0)"
            ),
            params![of.as_str()],
            Line::read,
        )
        .optional()
    })
}

/// The answer that was given when this was sent the first time.
pub fn answered(store: &Store, once: &str, ops_hash: &str) -> AppResult<Option<Answer>> {
    let known: Option<(i64, String, Option<Vec<u8>>)> = store.with(|conn| {
        conn.query_row(
            "SELECT id, ops_hash, body FROM places_step WHERE once = ?1",
            params![once],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
    })?;
    let Some((step, known, packed)) = known else {
        return Ok(None);
    };
    if known != ops_hash {
        return Err(AppError::conflict(format!(
            "“{once}” was sent before with other operations, as step {step}. Use a new text for \
             something new."
        )));
    }
    let answer = packed
        .map(|packed| Detail::unpack(&packed))
        .transpose()?
        .and_then(|detail| detail.answer);
    let mut answer = answer.unwrap_or_default();
    answer.applied.step = Some(step);
    answer.applied.again = true;
    Ok(Some(answer))
}

/// Everything a change is about, for the history of each of them: itself, and
/// what it happened in or at.
pub fn about(
    also: &[Ref],
    changes: &[Change],
    before: View<'_>,
    after: View<'_>,
) -> Vec<(Ref, bool)> {
    let mut own: BTreeSet<Ref> = also.iter().cloned().collect();
    let mut inside: BTreeSet<Ref> = BTreeSet::new();
    for change in changes {
        own.insert(change.of.clone());
        for (row, view) in [(&change.before, before), (&change.after, after)] {
            let Some(row) = row else { continue };
            let mut at = |of: Ref| {
                if inside.contains(&of) {
                    return;
                }
                let above = view.above(&of);
                inside.insert(of);
                inside.extend(above);
            };
            match &row.body {
                Body::Place(_) | Body::Contact(_) | Body::Decision(_) => {}
                Body::Gear(_) | Body::Port(_) => {
                    if let Some(gear) = row.of.gear_of_port() {
                        at(gear);
                    }
                }
                Body::Cable(cable) => {
                    for (_, _, end) in cable.ends() {
                        match end {
                            End::Port { port } => {
                                inside.insert(port.clone());
                            }
                            End::Text {
                                place: Some(place), ..
                            } => {
                                inside.insert(place.clone());
                                inside.extend(view.above(place));
                            }
                            _ => {}
                        }
                    }
                    for gear in cable.things() {
                        if !inside.contains(&gear) {
                            let above = view.above(&gear);
                            inside.insert(gear);
                            inside.extend(above);
                        }
                    }
                }
                Body::Remark(remark) => at(remark.of.clone()),
            }
            inside.extend(view.above(&row.of));
        }
    }
    let within: Vec<Ref> = inside.difference(&own).cloned().collect();
    own.into_iter()
        .map(|of| (of, false))
        .chain(within.into_iter().map(|of| (of, true)))
        .collect()
}

/// What a record and everything it names was called.
pub fn names(
    also: &[Ref],
    changes: &[Change],
    before: View<'_>,
    after: View<'_>,
) -> BTreeMap<Ref, String> {
    let mut names = BTreeMap::new();
    let mut add = |of: &Ref| {
        if !names.contains_key(of) {
            let view = if after.canonical(of).is_some() {
                after
            } else {
                before
            };
            names.insert(of.clone(), view.name(of));
        }
    };
    also.iter().for_each(&mut add);
    for change in changes {
        add(&change.of);
        for (row, view) in [(&change.before, before), (&change.after, after)] {
            let Some(row) = row else { continue };
            for of in crate::picture::whom_it_names(&row.body) {
                add(&of);
            }
            if let Body::Cable(cable) = &row.body {
                for (_, _, end) in cable.ends() {
                    match end {
                        End::Port { port } => add(port),
                        End::Gear { gear } => add(gear),
                        End::Text { .. } => {}
                    }
                }
            }
            if let Some(at) = view.inside(&row.of).filter(|at| !at.is(RefKind::Port)) {
                add(&at);
            }
        }
    }
    names
}
