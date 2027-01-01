//! What is sent to the door, and what it answers.

use std::collections::BTreeMap;
use std::sync::Arc;

use nocturne_app::{AppError, AppResult};
use nocturne_cabling::ident::Ref;
use nocturne_cabling::model::{How, Who};
use nocturne_cabling::op::{MAX_OPS, Op};
use nocturne_cabling::read::Held;
use nocturne_cabling::rules::{Level, Problem};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::shelf::{FromReading, Items, Sheet, Shelf};
use super::too_many;

/// The parameters of `places.apply`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ApplyParams {
    /// Read one by one, so a wrong one is named by its number.
    pub ops: Option<Vec<Value>>,
    pub reading: Option<FromReading>,
    pub title: Option<String>,
    pub dry_run: bool,
    pub hash: Option<String>,
    pub skip_stopped: bool,
    pub ticket: Option<String>,
    pub run: Option<String>,
    pub at: Option<i64>,
    pub clock: Option<i64>,
    pub once: Option<String>,
    pub whys: BTreeMap<usize, String>,
    pub fill_site: Option<bool>,
}

/// One operation, and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub op: Op,
    /// The row of the reading it was made from.
    pub row: Option<u32>,
    /// The words of that row, kept with what is made of them.
    pub quote: Option<String>,
}

impl From<Op> for Item {
    fn from(op: Op) -> Item {
        Item {
            op,
            row: None,
            quote: None,
        }
    }
}

/// A list for the door, from whichever part of the application.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub items: Vec<Item>,
    pub how: How,
    /// What the history says; made from the operations where it is missing.
    pub title: Option<String>,
    /// Check everything and write nothing.
    pub dry_run: bool,
    /// Of the preview it was made from.
    pub hash: Option<String>,
    /// Write the others when some are stopped.
    pub skip_stopped: bool,
    pub ticket: Option<String>,
    pub run: Option<String>,
    /// When the work was done, by the sender's clock.
    pub at: Option<i64>,
    /// What the sender's clock said while sending.
    pub clock: Option<i64>,
    /// Sent twice, it is done once.
    pub once: Option<String>,
    /// For what passes with a reason only, by the number of the operation.
    pub whys: BTreeMap<usize, String>,
    /// Fill the inventory's Site where it is empty. Missing: where the
    /// settings say so and nothing selects by that text yet.
    pub fill_site: Option<bool>,
    /// Devices whose Site is written over with that of their place, although a
    /// person typed it: what somebody chose in Review.
    pub site_over: Vec<Ref>,
    /// Texts of a list that go to the vault or to Credentials, with the
    /// number of their row.
    pub held: Vec<(u32, Held)>,
    /// The list it was read from, and what of it is wanted: to see whether it
    /// still does the same when somebody wrote something since.
    pub list: Option<(Arc<Sheet>, FromReading)>,
}

impl ApplyParams {
    pub fn request(self, shelf: &Shelf, who: &Who) -> AppResult<Request> {
        let mut held = Vec::new();
        let mut list = None;
        let (items, how) = match (self.ops, self.reading) {
            (Some(ops), None) => {
                if ops.len() > MAX_OPS {
                    return Err(too_many(ops.len()));
                }
                let items = ops
                    .into_iter()
                    .enumerate()
                    .map(|(i, op)| {
                        Op::read(op)
                            .map(Item::from)
                            .map_err(|why| AppError::invalid(format!("Operation {}: {why}", i + 1)))
                    })
                    .collect::<AppResult<Vec<_>>>()?;
                (items, How::Typed)
            }
            (None, Some(reading)) => {
                let sheet = shelf.get(who, &reading.id)?.sheet;
                let all: Items = sheet.items(&reading)?;
                if all.items.is_empty() && all.held.is_empty() {
                    return Err(AppError::invalid(
                        "Nothing of this list would be written: what it says is there already, \
                         is left out, or waits for an answer",
                    ));
                }
                held = all.held;
                list = Some((sheet, reading));
                (all.items, How::Import)
            }
            _ => return Err(AppError::invalid("send either `ops` or a `reading`")),
        };
        Ok(Request {
            items,
            how: if self.ticket.is_some() {
                How::Ticket
            } else {
                how
            },
            title: self.title,
            dry_run: self.dry_run,
            hash: self.hash,
            skip_stopped: self.skip_stopped,
            ticket: self.ticket,
            run: self.run,
            at: self.at,
            clock: self.clock,
            once: self.once,
            whys: self.whys,
            fill_site: self.fill_site,
            site_over: Vec::new(),
            held,
            list,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    New,
    Changed,
    Same,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub new: usize,
    pub changed: usize,
    pub same: usize,
    pub stopped: usize,
}

impl Counts {
    pub fn count(&mut self, status: Status) {
        *match status {
            Status::New => &mut self.new,
            Status::Changed => &mut self.changed,
            Status::Same => &mut self.same,
            Status::Stopped => &mut self.stopped,
        } += 1;
    }
}

/// What became of one operation, or would.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppliedOp {
    pub i: usize,
    /// The row of the reading it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<u32>,
    pub status: Status,
    /// What it made or changed; the first where it was several.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Ref>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

/// The inventory's Site, where it is empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteFill {
    /// What would stand in it.
    pub text: String,
    /// How many have none now.
    pub devices: usize,
    /// Of how many that go there.
    pub of: usize,
    /// Whether they get it: as was asked for, else as it is ticked beforehand.
    pub fill: bool,
}

/// The answer of the door.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    /// Missing where nothing was written: a preview, or everything the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
    pub hash: String,
    pub counts: Counts,
    pub ops: Vec<AppliedOp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<SiteFill>,
    /// What else will notice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub touches: Vec<String>,
    /// It had been written before, with the same `once`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub again: bool,
}

impl Applied {
    /// The first thing that keeps the list from being written.
    pub fn first_stop(&self) -> Option<&Problem> {
        self.ops
            .iter()
            .filter(|op| op.status == Status::Stopped)
            .flat_map(|op| &op.problems)
            .find(|problem| problem.level != Level::Look)
    }
}

/// A row that moved since it was looked at, for `details.rows` of a
/// `conflict`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MovedRow {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<i64>,
}

/// A day in a sentence of ours: "3 Mar 2026".
pub fn day(at: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(at).single().map_or_else(
        || "some day".into(),
        |at| at.format("%-d %b %Y").to_string(),
    )
}
