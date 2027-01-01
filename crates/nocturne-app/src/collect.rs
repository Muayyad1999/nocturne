//! Structured device data: facts, interfaces, neighbours, VLANs, MAC and ARP
//! tables, routes, health, hardware inventory and per-class QoS statistics.
//!
//! Whatever reads a device — the CLI collectors, SNMP polling, the lab
//! simulator — stores what it read here, one document per device and kind,
//! and everything that reasons about the network (topology, IPAM, insights,
//! the assistant) reads it back from here. The previous generation is kept so
//! that "what changed since last time" can be answered.
//!
//! **Which way a kind is read.** A device may have a command line and an SNMP
//! agent, and the two describe the same table a little differently: one says
//! how old an entry is, the other does not. Each kind has one owner, so that
//! what is stored does not change its shape from one read to the next
//! ([`run`]): the command line where the device's profile reads the kind and
//! there is a login for it, the agent for everything else. The other of the
//! two stands in only for an owner that has never brought the kind, or not
//! for so long that what it has brought is worth less than another picture
//! of today ([`good_for`]).
//!
//! **A read that failed** leaves what was stored before, with its age, and is
//! recorded beside it until one works ([`failures`]). A device that **has no
//! such thing** is neither: that is recorded with its reason until somebody
//! reads the kind after all ([`absences`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use nocturne_drivers::collect::Collector;
pub use nocturne_drivers::collect::{Problem, ProblemCode, Snapshot, StepReport};
use nocturne_drivers::model::{Facts, Kind};
use nocturne_drivers::profile::Platform;
use parking_lot::Mutex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::{App, AppBuilder};
use crate::connect::{self, Cli, CliOptions};
use crate::error::{AppError, AppResult};
use crate::jobs::{self, JobSpec};
use crate::model::collections::CREDENTIALS;
use crate::model::{Credential, Device, Transport};
use crate::util::now_ms;
use crate::{inventory, profiles, snmp};

mod kept;

pub use kept::Kept;

fn collection(kind: Kind) -> String {
    format!("collected.{}", kind.as_str())
}

fn previous_collection(kind: Kind) -> String {
    format!("collected_prev.{}", kind.as_str())
}

/// One kind of data as last read from one device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    pub device_id: String,
    pub kind: Kind,
    pub collected_at: i64,
    /// Where it came from: `cli`, `snmp`, `lab`, …
    pub source: String,
    /// Model rows as JSON (`nocturne_drivers::model::*`); single-row kinds hold one.
    /// No rows is an answer — the device has none — and not a missing one:
    /// a kind that could not be read has no document at all.
    pub rows: Vec<Value>,
    /// The rows were read by a profile that has not yet met a real device of
    /// its platform for this kind (`unverified: [<kind>]` in the profile), so
    /// they may be wrong in ways no test has had the chance to show. Said of
    /// the read that produced the rows, when it was made; absent when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unverified: bool,
    /// What is known to be missing from the rows, one sentence each, in the
    /// words of the read that made them: addresses on a port the device ties
    /// to no interface, a step of the profile that failed. Absent when
    /// nothing is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// What the read that made the rows could not say, and an earlier one
    /// made the other way did: it is in the rows, and older than they are.
    /// Absent when there is nothing of the kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<Kept>,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

/// The most sentences a document keeps of what it is missing.
const MOST_MISSING: usize = 5;

/// One kind as it was just read, on its way into the store.
struct Reading {
    kind: Kind,
    rows: Vec<Value>,
    unverified: bool,
    missing: Vec<String>,
    /// When it was read, if that is not just now.
    at: Option<i64>,
}

impl Reading {
    /// Every kind a snapshot holds rows of.
    fn of(snapshot: &Snapshot, unverified: impl Fn(Kind) -> bool) -> Vec<Reading> {
        Kind::ALL
            .into_iter()
            .filter_map(|kind| {
                snapshot.rows(kind).map(|rows| Reading {
                    kind,
                    rows,
                    unverified: unverified(kind),
                    missing: snapshot
                        .problems_for(kind)
                        .filter(|problem| problem.code == ProblemCode::Partial)
                        .map(|problem| problem.message.clone())
                        .take(MOST_MISSING)
                        .collect(),
                    at: None,
                })
            })
            .collect()
    }
}

impl Stored {
    /// The rows as model structs. A row that does not fit the model is skipped.
    pub fn typed<T: DeserializeOwned>(&self) -> Vec<T> {
        self.rows
            .iter()
            .filter_map(|row| T::deserialize(row).ok())
            .collect()
    }

    /// Over what and when one column of one row was read; `row` is the name
    /// of the interface, and nothing for the facts. Whoever says where a value
    /// is from or how old it is, or compares it with another device's, has to
    /// go by this and not by the document ([`Kept`]).
    pub fn read_of(&self, field: &str, row: &str) -> (&str, i64) {
        let kept = self.kept.iter().find(|kept| kept.is_of(field, row));
        kept.map_or((&self.source, self.collected_at), |kept| {
            (&kept.source, kept.at)
        })
    }
}

/// See [`Stored::typed`].
pub fn typed<T: DeserializeOwned>(stored: &Stored) -> Vec<T> {
    stored.typed()
}

fn put(
    app: &App,
    device_id: &str,
    mut reading: Reading,
    source: &str,
    at: i64,
) -> AppResult<Stored> {
    let kind = reading.kind;
    let current = latest(app, device_id, kind)?;
    let kept = match &current {
        Some(before) => kept::keep(kind, source, at, &mut reading.rows, before),
        None => Vec::new(),
    };
    let stored = Stored {
        device_id: device_id.to_string(),
        kind,
        collected_at: at,
        source: source.to_string(),
        rows: reading.rows,
        unverified: reading.unverified,
        missing: reading.missing,
        kept,
    };
    if let Some(current) = current {
        app.store()
            .put(&previous_collection(kind), device_id, &current)?;
    }
    app.store().put(&collection(kind), device_id, &stored)?;
    app.store().delete(&failed_collection(kind), device_id)?;
    app.store().delete(&absent_collection(kind), device_id)?;
    if kind == Kind::Facts
        && let Some(facts) = stored.typed::<Facts>().into_iter().next()
    {
        inventory::update_state(app, device_id, |state| {
            state.facts = Some(facts);
            state.facts_at = Some(at);
        })?;
    }
    Ok(stored)
}

/// Store several kinds read in one go and announce them once.
pub fn store_many(
    app: &App,
    device_id: &str,
    data: Vec<(Kind, Vec<Value>)>,
    source: &str,
) -> AppResult<()> {
    // Whoever hands rows in here read them some other way than through the
    // device's profile, so what the profile says of its own reads does not
    // apply to them.
    let readings = data
        .into_iter()
        .map(|(kind, rows)| Reading {
            kind,
            rows,
            unverified: false,
            missing: Vec::new(),
            at: None,
        })
        .collect();
    store_readings(app, device_id, readings, source)
}

fn store_readings(
    app: &App,
    device_id: &str,
    readings: Vec<Reading>,
    source: &str,
) -> AppResult<()> {
    if readings.is_empty() {
        return Ok(());
    }
    // Refuse to record data for a device that does not exist (it would never be cleaned up).
    inventory::get(app, device_id)?;
    let at = now_ms();
    let mut kinds = Vec::with_capacity(readings.len());
    for reading in readings {
        let read_at = reading.at.unwrap_or(at);
        // Somebody may have logged in and read the kind while a long table
        // was on its way: what is stored never becomes older than it was. (A
        // document from the future is a wrong clock's, and is replaced.)
        if latest(app, device_id, reading.kind)?
            .is_some_and(|stored| (read_at + 1..=at).contains(&stored.collected_at))
        {
            continue;
        }
        kinds.push(reading.kind);
        put(app, device_id, reading, source, read_at)?;
    }
    if kinds.is_empty() {
        return Ok(());
    }
    app.publish(
        "collect.updated",
        &json!({"device_id": device_id, "kinds": kinds, "at": at, "source": source}),
    );
    Ok(())
}

/// Store one kind of data read from a device.
pub fn store(
    app: &App,
    device_id: &str,
    kind: Kind,
    rows: Vec<Value>,
    source: &str,
) -> AppResult<()> {
    store_many(app, device_id, vec![(kind, rows)], source)
}

/// What was last read, or `None` if this kind was never collected from the device.
pub fn latest(app: &App, device_id: &str, kind: Kind) -> AppResult<Option<Stored>> {
    app.store().get(&collection(kind), device_id)
}

/// The generation before [`latest`], for "what changed" questions.
pub fn previous(app: &App, device_id: &str, kind: Kind) -> AppResult<Option<Stored>> {
    app.store().get(&previous_collection(kind), device_id)
}

/// One kind across every device that has it.
pub fn latest_all(app: &App, kind: Kind) -> AppResult<Vec<Stored>> {
    app.store().list(&collection(kind))
}

/// When each device's `kind` was read, by device id. Without the rows: the
/// address tables of two hundred switches are hundreds of thousands of them,
/// and most questions are only how old they are.
pub fn read_at_all(app: &App, kind: Kind) -> AppResult<HashMap<String, i64>> {
    #[derive(Deserialize)]
    struct ReadAt {
        device_id: String,
        collected_at: i64,
    }
    let all: Vec<ReadAt> = app.store().list(&collection(kind))?;
    Ok(all
        .into_iter()
        .map(|one| (one.device_id, one.collected_at))
        .collect())
}

/// Drop everything collected from a device (when it is deleted).
pub fn forget(app: &App, device_id: &str) -> AppResult<()> {
    for kind in Kind::ALL {
        app.store().delete(&collection(kind), device_id)?;
        app.store().delete(&previous_collection(kind), device_id)?;
        app.store().delete(&failed_collection(kind), device_id)?;
        app.store().delete(&absent_collection(kind), device_id)?;
    }
    Ok(())
}

// --------------------------------------------------------------- failures

fn failed_collection(kind: Kind) -> String {
    format!("collected_failed.{}", kind.as_str())
}

/// A kind that could not be read, kept until it can be.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    pub device_id: String,
    pub kind: Kind,
    /// How it was asked for: `cli`, `snmp` or `lab`.
    pub source: String,
    /// The latest attempt, and the first of the ones that have failed since
    /// the last that worked.
    pub at: i64,
    pub since: i64,
    pub attempts: u32,
    /// Why, in the words of the latest attempt.
    pub message: String,
    /// When what is stored for the kind was read. `None` when nothing is: it
    /// has never worked.
    #[serde(default, skip_deserializing)]
    pub last_good_at: Option<i64>,
}

/// Record that `failed` could not be read, and say so once.
fn record_failures(
    app: &App,
    device_id: &str,
    failed: &[(Kind, String)],
    source: &str,
) -> AppResult<()> {
    if failed.is_empty() {
        return Ok(());
    }
    // As for what was read: nothing is recorded about a device that is gone.
    inventory::get(app, device_id)?;
    let at = now_ms();
    for (kind, message) in failed {
        let before: Option<Failure> = app.store().get(&failed_collection(*kind), device_id)?;
        let failure = Failure {
            device_id: device_id.to_string(),
            kind: *kind,
            source: source.to_string(),
            at,
            since: before.as_ref().map_or(at, |before| before.since),
            attempts: before.map_or(0, |before| before.attempts).saturating_add(1),
            message: message.clone(),
            last_good_at: None,
        };
        app.store()
            .put(&failed_collection(*kind), device_id, &failure)?;
    }
    let kinds: Vec<Kind> = failed.iter().map(|(kind, _)| *kind).collect();
    app.publish(
        "collect.failed",
        &json!({"device_id": device_id, "kinds": kinds, "at": at, "source": source}),
    );
    Ok(())
}

/// Drop what is recorded of failures of `source` for the kinds it now says
/// the device does not have. That is an answer, and with it the failure is
/// over: nothing would ever be read for the kind that could end it.
fn forgive(app: &App, device_id: &str, snapshot: &Snapshot, source: &str) -> AppResult<()> {
    for problem in &snapshot.problems {
        if problem.code != ProblemCode::Unsupported {
            continue;
        }
        let collection = failed_collection(problem.kind);
        let failure: Option<Failure> = app.store().get(&collection, device_id)?;
        if failure.is_some_and(|failure| failure.source == source) {
            app.store().delete(&collection, device_id)?;
        }
    }
    Ok(())
}

// --------------------------------------------------------------- absences

fn absent_collection(kind: Kind) -> String {
    format!("collected_absent.{}", kind.as_str())
}

/// A kind the device was asked for and does not have, kept until it is read
/// after all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Absence {
    pub device_id: String,
    pub kind: Kind,
    /// Who said so: `cli`, `snmp` or `lab`, as for a [`Failure`].
    pub source: String,
    /// When it was last asked.
    pub at: i64,
    /// What exactly it does not have.
    pub message: String,
    /// When the command line last had none to give, where the agent was asked
    /// after that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nor_over_cli: Option<i64>,
    /// The agent has no such table, and the command line might: the device's
    /// type reads the kind there, the device has a login, and nobody has
    /// looked there in vain.
    #[serde(default, skip_deserializing)]
    pub over_cli: bool,
}

/// Record what a device said it does not have. `source` is who was asked.
fn record_absences(
    app: &App,
    device_id: &str,
    snapshot: &Snapshot,
    its_own: &[Kind],
    source: &str,
) -> AppResult<()> {
    let at = now_ms();
    let mut news = Vec::new();
    for kind in Kind::ALL {
        let messages: Vec<&str> = snapshot
            .problems_for(kind)
            .filter(|problem| problem.code == ProblemCode::Unsupported)
            .map(|problem| problem.message.as_str())
            .collect();
        if messages.is_empty() || snapshot.has(kind) || its_own.contains(&kind) {
            continue;
        }
        let collection = absent_collection(kind);
        let before: Option<Absence> = app.store().get(&collection, device_id)?;
        // The agent is asked every few minutes, and nobody is to be sent to a
        // command line that has just said that it has none.
        let nor_over_cli = before
            .as_ref()
            .filter(|_| source == OVER_SNMP)
            .and_then(|before| match before.source.as_str() {
                OVER_SNMP => before.nor_over_cli,
                _ => Some(before.at),
            });
        let absence = Absence {
            device_id: device_id.to_string(),
            kind,
            source: source.to_string(),
            at,
            message: messages.join("; "),
            nor_over_cli,
            over_cli: false,
        };
        app.store().put(&collection, device_id, &absence)?;
        if before.is_none_or(|before| before.message != absence.message) {
            news.push(kind);
        }
    }
    if !news.is_empty() {
        app.publish(
            "collect.absent",
            &json!({"device_id": device_id, "kinds": news, "at": at, "source": source}),
        );
    }
    Ok(())
}

/// What devices said they do not have when they were last asked for it, of
/// one device or of all, of one kind or of every.
pub fn absences(app: &App, device_id: Option<&str>, kind: Option<Kind>) -> AppResult<Vec<Absence>> {
    let mut found = Vec::new();
    for each in Kind::ALL {
        if kind.is_some_and(|kind| kind != each) {
            continue;
        }
        let of_kind: Vec<Absence> = match device_id {
            Some(id) => app
                .store()
                .get(&absent_collection(each), id)?
                .into_iter()
                .collect(),
            None => app.store().list(&absent_collection(each))?,
        };
        for mut absence in of_kind {
            let Ok(device) = inventory::get(app, &absence.device_id) else {
                continue;
            };
            if absence.source == OVER_SNMP {
                // What an agent said that nobody asks any more is history.
                if !has_agent(&device) {
                    continue;
                }
                // A device of a type that is not installed any more is read
                // over no command line.
                absence.over_cli = absence.nor_over_cli.is_none()
                    && has_login(app, &device)?
                    && connect::which_platform(app, &device)
                        .ok()
                        .flatten()
                        .is_some_and(|platform| supported_kinds(&platform).contains(&each));
            }
            found.push(absence);
        }
    }
    Ok(found)
}

/// The kinds a snapshot could not read although the device should have them.
fn failed_in(snapshot: &Snapshot) -> Vec<(Kind, String)> {
    let mut failed: Vec<(Kind, String)> = Vec::new();
    for problem in &snapshot.problems {
        if problem.code == ProblemCode::Failed
            && !snapshot.has(problem.kind)
            && failed.iter().all(|(kind, _)| *kind != problem.kind)
        {
            failed.push((problem.kind, problem.message.clone()));
        }
    }
    failed
}

/// What could not be read the last time it was tried, of one device or of
/// all, of one kind or of every.
pub fn failures(app: &App, device_id: Option<&str>, kind: Option<Kind>) -> AppResult<Vec<Failure>> {
    let mut found = Vec::new();
    for each in Kind::ALL {
        if kind.is_some_and(|kind| kind != each) {
            continue;
        }
        let of_kind: Vec<Failure> = match device_id {
            Some(id) => app
                .store()
                .get(&failed_collection(each), id)?
                .into_iter()
                .collect(),
            None => app.store().list(&failed_collection(each))?,
        };
        for mut failure in of_kind {
            // An agent nobody asks any more has nothing to make good: with
            // SNMP switched off for the device, its failures are history.
            if failure.source == OVER_SNMP
                && !inventory::get(app, &failure.device_id).is_ok_and(|device| has_agent(&device))
            {
                continue;
            }
            failure.last_good_at =
                latest(app, &failure.device_id, each)?.map(|stored| stored.collected_at);
            found.push(failure);
        }
    }
    Ok(found)
}

/// Whether what the device's profile reads for `kind` has yet to be checked
/// against a real device of its platform. For saying so about a device that
/// has nothing stored yet; a stored document says it of itself
/// ([`Stored::unverified`]).
pub fn unverified(app: &App, device_id: &str, kind: Kind) -> AppResult<bool> {
    let device = inventory::get(app, device_id)?;
    Ok(profiles::platform(app, &device.profile)?
        .profile
        .is_unverified(kind))
}

/// The kinds a platform's profile knows how to collect.
pub fn supported_kinds(platform: &Platform) -> Vec<Kind> {
    Kind::ALL
        .into_iter()
        .filter(|kind| {
            platform
                .profile
                .collect
                .get(kind)
                .is_some_and(|steps| !steps.is_empty())
        })
        .collect()
}

/// Collect over a CLI session the caller already holds, store what was read
/// and announce it. `kinds` empty = everything the platform's profile defines.
///
/// The snapshot says per kind whether it was read (`Some`), and why not when
/// it was not (`problems`): a kind that could not be read is never stored as
/// empty, and what was stored before stays.
pub async fn run_on(app: &App, cli: &mut Cli, kinds: &[Kind]) -> AppResult<Snapshot> {
    let platform = cli.platform.clone();
    let kinds: Vec<Kind> = if kinds.is_empty() {
        supported_kinds(&platform)
    } else {
        kinds.to_vec()
    };
    let collector = Collector::new(profiles::expressions(app));
    let snapshot = collector.collect(cli.session(), &platform, &kinds).await;
    let mut readings = Reading::of(&snapshot, |kind| platform.profile.is_unverified(kind));
    let mut failed = failed_in(&snapshot);
    // Whoever holds the session sees what it says. What is stored stays the
    // agent's, where it has told more than a command does.
    let its_own = kinds_of_the_agent(app, &cli.device)?;
    readings.retain(|reading| !its_own.contains(&reading.kind));
    failed.retain(|(kind, _)| !its_own.contains(kind));
    let source = over_a_command_line(&cli.device);
    store_readings(app, &cli.device.id, readings, source)?;
    record_failures(app, &cli.device.id, &failed, source)?;
    forgive(app, &cli.device.id, &snapshot, source)?;
    record_absences(app, &cli.device.id, &snapshot, &its_own, source)?;
    Ok(snapshot)
}

/// The kinds of [`AGENT_FIRST`] that the device's agent has brought, and
/// which the command line is not to replace.
fn kinds_of_the_agent(app: &App, device: &Device) -> AppResult<Vec<Kind>> {
    let mut its_own = Vec::new();
    if has_agent(device) {
        for kind in AGENT_FIRST {
            if latest(app, &device.id, kind)?
                .is_some_and(|stored| !from_a_command_line(&stored) && !is_old(&stored))
            {
                its_own.push(kind);
            }
        }
    }
    Ok(its_own)
}

/// How long what the owner of a kind has brought is not replaced by the
/// other way's picture of it, when the owner can bring no newer one.
///
/// Three rounds of the monitor's: one login that failed changes nothing, and
/// a password that was changed does not leave the addresses of a building
/// where they were last week.
fn good_for(kind: Kind) -> Duration {
    const MINUTE: Duration = Duration::from_secs(60);
    match kind {
        // What changes when somebody configures the device or moves a cable,
        // and the routes, which the monitor reads as seldom.
        Kind::Facts | Kind::Neighbors | Kind::Vlans | Kind::Inventory | Kind::Routes => {
            180 * MINUTE
        }
        _ => 15 * MINUTE,
    }
}

/// Whether a stored document is older than it is [`good_for`]. One from the
/// future is too: the machine's clock was wrong when it was made.
fn is_old(stored: &Stored) -> bool {
    let age = now_ms().abs_diff(stored.collected_at);
    u128::from(age) >= good_for(stored.kind).as_millis()
}

/// What a document an agent was asked for says it came from.
const OVER_SNMP: &str = "snmp";

/// What a document read over the device's command line says it came from.
fn over_a_command_line(device: &Device) -> &'static str {
    if device.lab.is_some() { "lab" } else { "cli" }
}

/// Whether a stored document came off a command line.
fn from_a_command_line(stored: &Stored) -> bool {
    matches!(stored.source.as_str(), "cli" | "lab")
}

/// Whether a read may open a command-line session on a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// It may, and waits this long for another one there to finish.
    Within(Duration),
    /// Not this time. The command line brings what is its another time, and
    /// what it has brought is left alone.
    NotNow,
    /// Nobody wants this kind of read to log in. The agent brings whatever
    /// it can, and what somebody has collected by hand over the command line
    /// stays until it has grown old ([`good_for`]).
    Unwanted,
    /// The command line is of no use: the agent brings whatever it can, also
    /// what the command line has brought before.
    Never,
}

impl Line {
    /// Whether the command line is asked in this read.
    pub fn is_tried(self) -> bool {
        matches!(self, Line::Within(_))
    }
}

/// How far a read may go for what it wants.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub line: Line,
    /// Nobody asked for this read, and it comes round again: the command
    /// line is not probed for what the device is, and not asked for the
    /// routing table, which on a border router is a million lines of paging.
    pub unattended: bool,
}

impl Default for Reach {
    fn default() -> Reach {
        Reach {
            line: Line::Within(CliOptions::default().wait),
            unattended: false,
        }
    }
}

impl Reach {
    /// Whether the command line brings `kind` in reads like this one at all.
    fn has_on_the_line(&self, kind: Kind) -> bool {
        !(self.unattended && kind == Kind::Routes)
    }

    /// Whether the agent leaves alone what the command line has `stored`,
    /// which is the command line's to bring and which it has not brought in
    /// this read.
    fn keeps(&self, stored: &Stored) -> bool {
        match self.line {
            Line::Never => false,
            Line::NotNow if self.has_on_the_line(stored.kind) => true,
            Line::NotNow | Line::Within(_) | Line::Unwanted => !is_old(stored),
        }
    }
}

/// What [`run_within`] brought, and what came of each of the two ways to the
/// device: `None` for one that was not to be asked, an error for one that
/// was and was not there.
#[derive(Debug, Default)]
pub struct Collected {
    pub snapshot: Snapshot,
    /// The command-line session.
    pub line: Option<AppResult<()>>,
    /// The SNMP agent.
    pub agent: Option<AppResult<()>>,
}

impl Collected {
    /// The snapshot, or why nothing could be asked at all.
    fn or_nothing(self) -> AppResult<Snapshot> {
        match (self.line, self.agent) {
            (Some(Err(line)), Some(Err(agent))) => Err(AppError::new(
                line.code,
                format!("{}; over SNMP: {}", line.message, agent.message),
            )),
            (Some(Err(err)), None) | (None, Some(Err(err))) => Err(err),
            _ => Ok(self.snapshot),
        }
    }
}

/// The kinds an agent knows more of than any command prints: what a port
/// that gives power draws is measured, and `show power inline` has only what
/// was set aside for it.
const AGENT_FIRST: [Kind; 2] = [Kind::Poe, Kind::PoeBudget];

/// Read `kinds` from the device and store them; none given = everything that
/// can be read of it.
///
/// The command line is asked for what the device's profile reads, where there
/// is a login for it, and the device's SNMP agent for the rest, where SNMP is
/// switched on. The agent stands in for a kind of the command line's as long
/// as the command line has never brought it. From the first time it has, a
/// failed login leaves the last good document and its age rather than
/// replacing it with another picture of the same thing, until that document
/// is older than it is [`good_for`].
///
/// For the kinds of [`AGENT_FIRST`] it is the other way round: the command
/// line stands in for an agent that has not brought them.
///
/// An error means that nothing could be asked at all; what one of the two
/// could not bring is in the snapshot's problems.
pub async fn run(app: &App, device_id: &str, kinds: &[Kind]) -> AppResult<Snapshot> {
    run_within(app, device_id, kinds, Reach::default())
        .await?
        .or_nothing()
}

/// [`run`], going no further than `reach`. An error means that there was
/// nothing to ask about: no such device, a profile that does not exist.
pub async fn run_within(
    app: &App,
    device_id: &str,
    kinds: &[Kind],
    reach: Reach,
) -> AppResult<Collected> {
    let device = inventory::get(app, device_id)?;
    let agent = has_agent(&device);
    let login = !agent || has_login(app, &device)?;
    let mut platform = connect::which_platform(app, &device)?;
    if platform.is_none() && agent {
        // The agent says what the device is for one request, which spares the
        // command line the probing.
        // One that cannot be asked (no community, a host name for an address)
        // is no reason to leave the command line alone: what is wrong with it
        // is said where its own kinds are read.
        platform = snmp::identify(app, &device).await.ok().flatten();
    }

    let wants = |kind: &Kind| kinds.is_empty() || kinds.contains(kind);
    let mut collected = Collected::default();
    // What the agent has been asked for already, and what is its own
    // whatever the command line reads.
    let mut asked: Vec<Kind> = Vec::new();
    let mut its_own = kinds_of_the_agent(app, &device)?;
    if agent
        && login
        && reach.line.is_tried()
        && let Some(platform) = &platform
    {
        let line = supported_kinds(platform);
        let trying: Vec<Kind> = AGENT_FIRST
            .into_iter()
            .filter(|kind| wants(kind) && line.contains(kind) && !its_own.contains(kind))
            .collect();
        if !trying.is_empty() {
            // Together with what nobody else can bring: one read of the
            // agent, and not two.
            asked = snmp::KINDS
                .into_iter()
                .filter(|kind| {
                    trying.contains(kind)
                        || wants(kind) && (!line.contains(kind) || its_own.contains(kind))
                })
                .collect();
            over_snmp(
                app,
                &device,
                Some(platform),
                &asked,
                &trying,
                &mut collected,
            )
            .await?;
            its_own.extend(
                trying
                    .into_iter()
                    .filter(|kind| collected.snapshot.has(*kind)),
            );
        }
    }

    // What is asked of the command line; `None` as long as only the session
    // itself can say what it reads.
    let of_the_line = |platform: &Platform| -> Vec<Kind> {
        supported_kinds(platform)
            .into_iter()
            .filter(|kind| wants(kind) && !its_own.contains(kind))
            .filter(|kind| reach.has_on_the_line(*kind))
            .collect()
    };
    let probing = platform.is_none();
    if login
        && !(probing && reach.unattended)
        && let Line::Within(wait) = reach.line
    {
        // A device with a command line and nothing else is asked for
        // everything on it, and answers for what it does not have.
        let wanted = match &platform {
            Some(platform) if agent || reach.unattended => Some(of_the_line(platform)),
            _ => None,
        };
        if wanted.as_ref().is_none_or(|wanted| !wanted.is_empty()) {
            let asked = wanted.as_deref().unwrap_or(kinds);
            match over_cli(app, &device, asked, &its_own, wait).await {
                Ok((read, found)) => {
                    collected.snapshot.absorb(read);
                    collected.line = Some(Ok(()));
                    platform = Some(found);
                }
                Err(err) => {
                    let failed: Vec<(Kind, String)> = match (&platform, asked) {
                        (Some(platform), []) => supported_kinds(platform),
                        (_, asked) => asked.to_vec(),
                    }
                    .into_iter()
                    .map(|kind| (kind, err.message.clone()))
                    .collect();
                    if !err.is_vault_locked() {
                        record_failures(app, &device.id, &failed, over_a_command_line(&device))?;
                    }
                    collected.snapshot.problems.extend(as_problems(failed));
                    collected.line = Some(Err(err));
                }
            }
        }
    }
    if !agent {
        return Ok(collected);
    }

    // What is left for the agent.
    let line: Vec<Kind> = match &platform {
        Some(platform) if login => supported_kinds(platform),
        _ => Vec::new(),
    };
    let mut wanted = Vec::new();
    for kind in snmp::KINDS {
        if collected.snapshot.has(kind) || !wants(&kind) || asked.contains(&kind) {
            continue;
        }
        let owned =
            !AGENT_FIRST.contains(&kind) && (line.contains(&kind) || (login && platform.is_none()));
        if !owned
            || latest(app, &device.id, kind)?
                .is_none_or(|stored| !from_a_command_line(&stored) || !reach.keeps(&stored))
        {
            wanted.push(kind);
        }
    }
    for kind in kinds {
        // Asked for by name, and there is nobody to ask.
        if !line.contains(kind)
            && !snmp::KINDS.contains(kind)
            && collected.snapshot.problems_for(*kind).next().is_none()
        {
            collected.snapshot.problems.push(Problem {
                kind: *kind,
                code: ProblemCode::Unsupported,
                message: "this is not read over SNMP, and the device's type has no commands for it"
                    .into(),
            });
        }
    }
    if !wanted.is_empty() {
        over_snmp(
            app,
            &device,
            platform.as_deref(),
            &wanted,
            &[],
            &mut collected,
        )
        .await?;
    }
    Ok(collected)
}

/// Failed kinds as a snapshot words them.
fn as_problems(failed: Vec<(Kind, String)>) -> Vec<Problem> {
    failed
        .into_iter()
        .map(|(kind, message)| Problem {
            kind,
            code: ProblemCode::Failed,
            message,
        })
        .collect()
}

/// Whether the device has an SNMP agent to ask. A lab's devices have none:
/// their address belongs to nobody, or to somebody else.
fn has_agent(device: &Device) -> bool {
    device.monitor.snmp && device.lab.is_none()
}

/// Whether there is a way to log in to the device. A credential that only
/// holds a community is not one.
fn has_login(app: &App, device: &Device) -> AppResult<bool> {
    if device.transport == Transport::None {
        return Ok(false);
    }
    if device.lab.is_some() {
        return Ok(true);
    }
    let Some(id) = &device.credential_id else {
        return Ok(false);
    };
    let credential: Option<Credential> = app.store().get(CREDENTIALS, id)?;
    Ok(credential.is_some_and(|credential| {
        !credential.username.is_empty() || credential.has_password || credential.has_private_key
    }))
}

/// Open a CLI session to the device, collect, and close it. Gives the
/// platform the device turned out to be as well. `kinds` empty = everything
/// that has commands but `except`, which the agent brings.
async fn over_cli(
    app: &App,
    device: &Device,
    kinds: &[Kind],
    except: &[Kind],
    wait: Duration,
) -> AppResult<(Snapshot, Arc<Platform>)> {
    let options = CliOptions {
        wait,
        ..CliOptions::default()
    };
    let mut cli = connect::cli(app, &device.id, options).await?;
    let platform = cli.platform.clone();
    let kinds: Vec<Kind> = if kinds.is_empty() && !except.is_empty() {
        supported_kinds(&platform)
    } else {
        kinds.to_vec()
    }
    .into_iter()
    .filter(|kind| !except.contains(kind))
    .collect();
    let snapshot = run_on(app, &mut cli, &kinds).await;
    cli.close().await;
    Ok((snapshot?, platform))
}

/// Ask the device's agent, store what it said, announce it and add it to
/// what is `collected`.
///
/// What it does not have of the kinds in `trying` is not worth a word: the
/// command line is asked for those next. An error is one of the store's.
async fn over_snmp(
    app: &App,
    device: &Device,
    platform: Option<&Platform>,
    kinds: &[Kind],
    trying: &[Kind],
    collected: &mut Collected,
) -> AppResult<()> {
    // An agent that has not answered once in this read is not waited for
    // another time.
    let read = match &collected.agent {
        Some(Err(before)) => Err(before.clone()),
        _ => snmp::read(app, device, platform, kinds).await,
    };
    match read {
        Ok(snmp::Read {
            snapshot: mut read,
            began,
        }) => {
            record_absences(app, &device.id, &read, &[], OVER_SNMP)?;
            let without: Vec<Kind> = trying
                .iter()
                .filter(|kind| !read.has(**kind))
                .copied()
                .collect();
            read.problems.retain(|problem| {
                // Why the command line did not bring a kind matters more than
                // that the agent has none of it either.
                let known = collected
                    .snapshot
                    .problems_for(problem.kind)
                    .next()
                    .is_some();
                !(without.contains(&problem.kind)
                    || known && problem.code == ProblemCode::Unsupported)
            });
            // The reader asks the standard MIBs, which no profile has a say in.
            let mut readings = Reading::of(&read, |_| false);
            for reading in &mut readings {
                let began = began.iter().find(|(kind, _)| *kind == reading.kind);
                reading.at = began.map(|(_, at)| *at);
            }
            store_readings(app, &device.id, readings, OVER_SNMP)?;
            record_failures(app, &device.id, &failed_in(&read), OVER_SNMP)?;
            forgive(app, &device.id, &read, OVER_SNMP)?;
            collected.snapshot.absorb(read);
            collected.agent = Some(Ok(()));
        }
        Err(err) => {
            let failed: Vec<(Kind, String)> = kinds
                .iter()
                .filter(|kind| !trying.contains(kind))
                .map(|kind| (*kind, err.message.clone()))
                .collect();
            // Behind a locked vault nobody was asked, and nobody has failed.
            if !err.is_vault_locked() {
                record_failures(app, &device.id, &failed, OVER_SNMP)?;
            }
            collected.snapshot.problems.extend(as_problems(failed));
            collected.agent = Some(Err(err));
        }
    }
    Ok(())
}

/// The outcome of collecting from one device, for job results.
#[derive(Debug, Serialize)]
pub struct DeviceOutcome {
    pub device_id: String,
    pub name: String,
    pub collected: Vec<Kind>,
    pub problems: Vec<Problem>,
    /// Set when nothing came back: the device could not be reached or logged
    /// in to, or not one of the reads worked.
    pub error: Option<String>,
}

/// What to say of a device that let us in and of which nothing was read all
/// the same. A kind its platform does not have is no failure, also where that
/// is all there was to ask for.
fn nothing_read(collected: &[Kind], problems: &[Problem]) -> Option<String> {
    let first = problems
        .iter()
        .find(|problem| problem.code != ProblemCode::Unsupported)?;
    collected
        .is_empty()
        .then(|| format!("nothing could be read: {}: {}", first.kind, first.message))
}

/// What has been collected from a device, without the rows.
#[derive(Debug, Serialize)]
pub struct KindStatus {
    pub kind: Kind,
    pub collected_at: i64,
    pub source: String,
    pub rows: usize,
    /// See [`Stored::unverified`]; absent when false.
    #[serde(skip_serializing_if = "is_false")]
    pub unverified: bool,
    /// See [`Stored::missing`]; absent when nothing is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

pub fn status(app: &App, device_id: &str) -> AppResult<Vec<KindStatus>> {
    let mut status = Vec::new();
    for kind in Kind::ALL {
        if let Some(stored) = latest(app, device_id, kind)? {
            status.push(KindStatus {
                kind,
                collected_at: stored.collected_at,
                source: stored.source,
                rows: stored.rows.len(),
                unverified: stored.unverified,
                missing: stored.missing,
            });
        }
    }
    Ok(status)
}

#[derive(Deserialize)]
struct GetParams {
    id: String,
    kind: Kind,
    /// Return the previous generation instead of the latest.
    #[serde(default)]
    previous: bool,
}

#[derive(Deserialize)]
struct IdParams {
    id: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WhichParams {
    /// One device; all when absent.
    id: Option<String>,
    kind: Option<Kind>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct RunParams {
    device_ids: Vec<String>,
    /// Convenience for a single device.
    id: Option<String>,
    /// Empty = everything that can be read of each device.
    kinds: Vec<Kind>,
    /// Who asked: `user` (default), `schedule`, `assistant`.
    origin: Option<String>,
}

pub fn init(builder: &mut AppBuilder) {
    let router = &mut builder.router;
    router.add("collect.get", |app: App, params: GetParams| async move {
        let device = inventory::find(&app, &params.id)?;
        if params.previous {
            previous(&app, &device.id, params.kind)
        } else {
            latest(&app, &device.id, params.kind)
        }
    });
    router.add("collect.run", |app: App, params: RunParams| async move {
        let mut ids = Vec::new();
        for reference in params.device_ids.iter().chain(params.id.iter()) {
            let device = inventory::find(&app, reference)?;
            if !ids.contains(&device.id) {
                ids.push(device.id);
            }
        }
        if ids.is_empty() {
            return Err(AppError::invalid("no devices given"));
        }
        let title = match ids.len() {
            1 => format!("Collect from {}", inventory::get(&app, &ids[0])?.name),
            count => format!("Collect from {count} devices"),
        };
        let kinds = params.kinds;
        let spec = JobSpec::new("collect.run", title)
            .devices(&ids)
            .origin(params.origin.as_deref().unwrap_or("user"));
        let job = jobs::start(&app, spec, move |ctx| async move {
            let begun = Arc::new(Mutex::new(HashSet::new()));
            let noted = begun.clone();
            let outcomes = ctx
                .for_each(ids.clone(), 4, move |ctx, id| {
                    let kinds = kinds.clone();
                    let noted = noted.clone();
                    async move {
                        noted.lock().insert(id.clone());
                        let app = ctx.app().clone();
                        let name = inventory::get(&app, &id)
                            .map(|device| device.name)
                            .unwrap_or_default();
                        let outcome = match run(&app, &id, &kinds).await {
                            Ok(snapshot) => {
                                for problem in &snapshot.problems {
                                    let level = if problem.code == ProblemCode::Unsupported {
                                        "info"
                                    } else {
                                        "warn"
                                    };
                                    ctx.device(
                                        &id,
                                        level,
                                        format!("{}: {}", problem.kind, problem.message),
                                    );
                                }
                                let collected: Vec<Kind> = Kind::ALL
                                    .into_iter()
                                    .filter(|kind| snapshot.has(*kind))
                                    .collect();
                                let error = nothing_read(&collected, &snapshot.problems);
                                if let Some(error) = &error {
                                    ctx.device(&id, "error", error.clone());
                                } else if collected.is_empty() {
                                    ctx.skipped(
                                        &id,
                                        "its platform has nothing of what was asked for",
                                    );
                                }
                                DeviceOutcome {
                                    collected,
                                    problems: snapshot.problems,
                                    device_id: id,
                                    name,
                                    error,
                                }
                            }
                            Err(err) => {
                                ctx.device(&id, "error", err.message.clone());
                                DeviceOutcome {
                                    device_id: id,
                                    name,
                                    collected: Vec::new(),
                                    problems: Vec::new(),
                                    error: Some(err.message),
                                }
                            }
                        };
                        Ok(outcome)
                    }
                })
                .await;
            // Each of them ends well, whatever became of the device: the only
            // error there is says that the job was cancelled first.
            let mut devices = Vec::new();
            let (mut not_asked, mut interrupted) = (Vec::new(), Vec::new());
            for (id, outcome) in ids.iter().zip(outcomes) {
                match outcome {
                    Ok(outcome) => devices.push(outcome),
                    Err(_) if begun.lock().contains(id) => {
                        ctx.device(id, "warn", "cancelled while it was being read");
                        interrupted.push(id.clone());
                    }
                    Err(_) => {
                        ctx.device(id, "warn", "not asked: cancelled before its turn");
                        not_asked.push(id.clone());
                    }
                }
            }
            let failed = devices
                .iter()
                .filter(|device| device.error.is_some())
                .count();
            if !not_asked.is_empty() || !interrupted.is_empty() {
                return ctx.cut_short(json!({
                    "devices": devices,
                    "failed": failed,
                    "interrupted": interrupted,
                    "not_asked": not_asked,
                }));
            }
            Ok(json!({"devices": devices, "failed": failed}))
        });
        Ok(jobs::started(&job))
    });
    router.add("collect.status", |app: App, params: IdParams| async move {
        let device = inventory::find(&app, &params.id)?;
        status(&app, &device.id)
    });
    router.add(
        "collect.failures",
        |app: App, params: WhichParams| async move {
            let id = match &params.id {
                Some(reference) => Some(inventory::find(&app, reference)?.id),
                None => None,
            };
            failures(&app, id.as_deref(), params.kind)
        },
    );
    router.add(
        "collect.absent",
        |app: App, params: WhichParams| async move {
            let id = match &params.id {
                Some(reference) => Some(inventory::find(&app, reference)?.id),
                None => None,
            };
            absences(&app, id.as_deref(), params.kind)
        },
    );
}

/// A kind name as the RPC spells it, for error messages.
pub fn kind_from_str(name: &str) -> AppResult<Kind> {
    Kind::ALL
        .into_iter()
        .find(|kind| kind.as_str() == name)
        .ok_or_else(|| {
            AppError::invalid(format!(
                "unknown kind `{name}` (one of: {})",
                Kind::ALL
                    .iter()
                    .map(|kind| kind.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
}

#[cfg(test)]
#[path = "collect_tests.rs"]
mod source_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{builder, lab};
    use nocturne_drivers::model::Interface;
    use serde_json::json;

    #[tokio::test]
    async fn stores_generations_updates_facts_and_announces_once() {
        let lab = lab(builder(), &["SW1"]).await;
        let (app, id) = (&lab.app, lab.id("SW1"));
        let mut events = app.subscribe();

        assert_eq!(latest(app, &id, Kind::Interfaces).unwrap(), None);
        store_many(
            app,
            &id,
            vec![
                (
                    Kind::Facts,
                    vec![json!({"hostname": "SW1", "model": "C2960", "serial": "FOC1"})],
                ),
                (
                    Kind::Interfaces,
                    vec![
                        json!({"name": "GigabitEthernet0/1", "oper_up": true}),
                        json!("not a row"),
                    ],
                ),
            ],
            "cli",
        )
        .unwrap();
        let updates: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
            .filter(|event| event.topic == "collect.updated")
            .collect();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].payload["kinds"], json!(["facts", "interfaces"]));

        // Facts land in the device state the inventory shows.
        let device = app.rpc("devices.get", json!({"id": id})).await.unwrap();
        assert_eq!(device["state"]["facts"]["model"], "C2960");

        // Typed access skips rows that do not fit the model.
        let interfaces = latest(app, &id, Kind::Interfaces).unwrap().unwrap();
        assert_eq!(interfaces.rows.len(), 2);
        let typed: Vec<Interface> = interfaces.typed();
        assert_eq!(typed.len(), 1);
        assert_eq!(typed[0].name, "GigabitEthernet0/1");

        // A second collection keeps the first as the previous generation.
        assert_eq!(previous(app, &id, Kind::Interfaces).unwrap(), None);
        store(
            app,
            &id,
            Kind::Interfaces,
            vec![json!({"name": "GigabitEthernet0/1", "oper_up": false})],
            "snmp",
        )
        .unwrap();
        assert_eq!(
            previous(app, &id, Kind::Interfaces)
                .unwrap()
                .unwrap()
                .rows
                .len(),
            2
        );
        assert_eq!(
            latest(app, &id, Kind::Interfaces).unwrap().unwrap().source,
            "snmp"
        );
        let all = latest_all(app, Kind::Interfaces).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            read_at_all(app, Kind::Interfaces).unwrap(),
            HashMap::from([(id.clone(), all[0].collected_at)])
        );
        assert_eq!(
            read_at_all(app, Kind::MacTable).unwrap(),
            HashMap::new(),
            "what was never read has no time"
        );

        let status = app
            .rpc("collect.status", json!({"id": "sw1"}))
            .await
            .unwrap();
        assert_eq!(status.as_array().unwrap().len(), 2);
        let got = app
            .rpc(
                "collect.get",
                json!({"id": id, "kind": "interfaces", "previous": true}),
            )
            .await
            .unwrap();
        assert_eq!(got["rows"].as_array().unwrap().len(), 2);
        assert_eq!(
            app.rpc("collect.get", json!({"id": id, "kind": "routes"}))
                .await
                .unwrap(),
            Value::Null
        );
        assert_eq!(
            app.rpc("collect.get", json!({"id": id, "kind": "nonsense"}))
                .await
                .unwrap_err()
                .code,
            "invalid"
        );

        // Unknown devices are refused; deleting a device removes what was collected from it.
        assert_eq!(
            store(app, "nope", Kind::Arp, vec![], "cli")
                .unwrap_err()
                .code,
            "not_found"
        );
        app.rpc("devices.delete", json!({"ids": [id]}))
            .await
            .unwrap();
        assert!(latest_all(app, Kind::Interfaces).unwrap().is_empty());
        assert!(latest_all(app, Kind::Facts).unwrap().is_empty());
        assert_eq!(kind_from_str("mac_table").unwrap(), Kind::MacTable);
    }

    #[tokio::test]
    async fn collects_from_a_device_through_its_profile() {
        let lab = lab(builder(), &["SW1", "SW2"]).await;
        let (app, id) = (&lab.app, lab.id("SW1"));

        let snapshot = run(app, &id, &[]).await.unwrap();
        let facts = snapshot.facts.as_ref().expect("facts");
        assert_eq!(
            (
                facts.hostname.as_str(),
                facts.model.as_str(),
                facts.serial.as_str()
            ),
            ("SW1", "WS-C2960-24TT-L", "FOC1234X5YZ")
        );
        assert_eq!(facts.os_version, "15.2(4)E10");
        assert_eq!(
            facts.uptime_s,
            Some(7 * 86_400 + 2 * 86_400 + 3 * 3600 + 4 * 60)
        );
        let interfaces = snapshot.interfaces.as_ref().expect("interfaces");
        assert_eq!(interfaces.len(), 3);
        assert!(
            interfaces
                .iter()
                .all(|interface| interface.oper_up == Some(true))
        );
        let neighbors = snapshot.neighbors.as_ref().expect("neighbors");
        assert_eq!(neighbors.len(), 1);
        assert_eq!(
            (
                neighbors[0].device.as_str(),
                neighbors[0].local_interface.as_str(),
                neighbors[0].address.as_str()
            ),
            ("CORE1.lab.example", "GigabitEthernet0/1", "10.0.0.1")
        );
        assert_eq!(snapshot.vlans.as_ref().map(Vec::len), Some(2));
        // Kinds the profile does not define are reported, not invented.
        assert!(snapshot.routes.is_none());

        // Stored, announced, and visible in the inventory.
        assert_eq!(
            latest(app, &id, Kind::Neighbors).unwrap().unwrap().source,
            "lab"
        );
        assert_eq!(
            app.rpc("devices.get", json!({"id": id})).await.unwrap()["state"]["facts"]["serial"],
            "FOC1234X5YZ"
        );

        // A link goes down and a neighbour disappears: the next collection shows it and keeps the previous one.
        lab.fake("SW1").with(|device| {
            device.link_down.push("GigabitEthernet0/1".into());
            device.neighbors.clear();
        });
        let after = run(app, &id, &[Kind::Interfaces, Kind::Neighbors])
            .await
            .unwrap();
        let uplink = after
            .interfaces
            .unwrap()
            .into_iter()
            .find(|interface| interface.name == "GigabitEthernet0/1")
            .unwrap();
        assert_eq!((uplink.admin_up, uplink.oper_up), (Some(true), Some(false)));
        assert_eq!(after.neighbors.map(|neighbors| neighbors.len()), Some(0));
        assert_eq!(
            previous(app, &id, Kind::Neighbors)
                .unwrap()
                .unwrap()
                .rows
                .len(),
            1
        );

        // Asking for a kind the profile lacks is a recorded problem and leaves stored data alone.
        let unsupported = run(app, &id, &[Kind::Routes]).await.unwrap();
        assert!(unsupported.problems.iter().any(
            |problem| problem.kind == Kind::Routes && problem.code == ProblemCode::Unsupported
        ));
        assert_eq!(latest(app, &id, Kind::Routes).unwrap(), None);
    }

    /// What Nocturne's simulator prints for an input policy with a policer
    /// (the sample `nocturne-drivers` keeps as
    /// `tests/profiles/cisco_ios/captures/qos-lab-policed-input`). Synthetic:
    /// no Cisco device printed it.
    const POLICED_INPUT: &str = " GigabitEthernet0/0\n\n  Service-policy input: LIMIT-USERS\n\n    Class-map: USERS (match-all)\n      7812 packets, 6250000 bytes\n      5 minute offered rate 164000 bps, drop rate 98000 bps\n      Match: access-group name USERS\n      police:\n          cir 2000000 bps, bc 62500 bytes\n        conformed 3125 packets, 2500000 bytes; actions:\n          transmit\n        exceeded 4687 packets, 3750000 bytes; actions:\n          drop\n        conformed 65000 bps, exceed 98000 bps\n\n    Class-map: class-default (match-any)\n      0 packets, 0 bytes\n      5 minute offered rate 0 bps, drop rate 0 bps\n      Match: any\n";

    /// Drive the fake device with the built-in IOS QoS read: the test profile
    /// plus `cisco_ios`'s own `collect.qos` steps, listed as unverified the
    /// way `cisco_ios` lists them.
    async fn read_qos_like_cisco_ios(app: &App, device_id: &str) {
        let ios = profiles::platform(app, "cisco_ios").unwrap();
        assert!(
            ios.profile.is_unverified(Kind::Qos),
            "this test is about a read that is listed as unverified"
        );
        let steps = serde_json::to_string(&ios.profile.collect[&Kind::Qos]).unwrap();
        // JSON is YAML, which spares the template a second round of quoting.
        let profile = format!(
            "id: test_ios_qos\nname: Test IOS with QoS\nextends: test_ios\nunverified: [qos]\ncollect: {{\"qos\": {steps}}}\n"
        );
        profiles::save(app, &profile).expect("the profile loads");
        app.rpc(
            "devices.update",
            json!({"id": device_id, "profile": "test_ios_qos"}),
        )
        .await
        .unwrap();
    }

    /// Run `collect.run` for one device and return its entry of the job's result.
    async fn collect_run(app: &App, device_id: &str, kinds: Value) -> Value {
        let started = app
            .rpc("collect.run", json!({"id": device_id, "kinds": kinds}))
            .await
            .unwrap();
        let job = jobs::wait(app, started["job_id"].as_str().unwrap())
            .await
            .unwrap();
        job.result.unwrap()["devices"][0].clone()
    }

    #[tokio::test]
    async fn no_policy_no_answer_and_never_asked_are_three_different_qos_documents() {
        let lab = lab(builder(), &["R1"]).await;
        let (app, id) = (&lab.app, lab.id("R1"));
        let get = |previous: bool| {
            app.rpc(
                "collect.get",
                json!({"id": id, "kind": "qos", "previous": previous}),
            )
        };

        // A device type that has no QoS read: unsupported, and nothing stored.
        let outcome = collect_run(app, &id, json!(["qos"])).await;
        assert_eq!(outcome["collected"], json!([]));
        assert_eq!(outcome["problems"][0]["code"], "unsupported");
        assert_eq!(get(false).await.unwrap(), Value::Null);
        assert!(!unverified(app, &id, Kind::Qos).unwrap());

        read_qos_like_cisco_ios(app, &id).await;
        assert!(unverified(app, &id, Kind::Qos).unwrap());
        assert!(!unverified(app, &id, Kind::Facts).unwrap());

        // The device refuses the command. That is a failed read: it is in
        // the job's result, and there is still no document — not an empty one.
        let outcome = collect_run(app, &id, json!([])).await;
        assert!(
            outcome["collected"]
                .as_array()
                .unwrap()
                .iter()
                .all(|kind| kind != "qos"),
            "{outcome}"
        );
        let problem = outcome["problems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|problem| problem["kind"] == "qos")
            .unwrap_or_else(|| panic!("a qos problem in {outcome}"));
        assert_eq!(problem["code"], "failed");
        assert!(
            problem["message"]
                .as_str()
                .unwrap()
                .contains("Invalid input"),
            "{problem}"
        );
        assert_eq!(get(false).await.unwrap(), Value::Null);

        // The device answers with nothing: no policy is attached. That is a
        // read, and it is stored — with no rows, and with the caveat.
        lab.fake("R1").with(|device| {
            device
                .outputs
                .insert("show policy-map interface".into(), String::new());
        });
        let outcome = collect_run(app, &id, json!([])).await;
        assert!(
            outcome["collected"]
                .as_array()
                .unwrap()
                .contains(&json!("qos")),
            "{outcome}"
        );
        let empty = get(false).await.unwrap();
        assert_eq!(empty["rows"], json!([]));
        assert_eq!(empty["unverified"], true);
        assert_eq!(empty["source"], "lab");
        assert_eq!(empty["kind"], "qos");

        // A policy is attached: one row per class.
        lab.fake("R1").with(|device| {
            device
                .outputs
                .insert("show policy-map interface".into(), POLICED_INPUT.into());
        });
        collect_run(app, &id, json!(["qos"])).await;
        let shown = get(false).await.unwrap();
        assert_eq!(shown["unverified"], true);
        assert_eq!(
            shown["rows"],
            json!([
                {
                    "interface": "GigabitEthernet0/0",
                    "direction": "in",
                    "policy": "LIMIT-USERS",
                    "class": "USERS",
                    "parent": null,
                    "rate_bps": 2_000_000,
                    "packets": 7812,
                    "bytes": 6_250_000,
                    "dropped_packets": 4687,
                    "dropped_bytes": 3_750_000,
                    "queue_dropped_packets": null,
                    "police_dropped_packets": 4687,
                    "queued_packets": null,
                    "offered_rate_bps": 164_000,
                    "drop_rate_bps": 98_000,
                },
                {
                    "interface": "GigabitEthernet0/0",
                    "direction": "in",
                    "policy": "LIMIT-USERS",
                    "class": "class-default",
                    "parent": null,
                    "rate_bps": null,
                    "packets": 0,
                    "bytes": 0,
                    "dropped_packets": null,
                    "dropped_bytes": null,
                    "queue_dropped_packets": null,
                    "police_dropped_packets": null,
                    "queued_packets": null,
                    "offered_rate_bps": 0,
                    "drop_rate_bps": 0,
                },
            ])
        );
        // The read before it — the empty one — is the previous generation.
        assert_eq!(get(true).await.unwrap()["rows"], json!([]));
        let status = app.rpc("collect.status", json!({"id": id})).await.unwrap();
        let qos = status
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["kind"] == "qos")
            .unwrap_or_else(|| panic!("qos in {status}"));
        assert_eq!(
            (&qos["rows"], &qos["unverified"]),
            (&json!(2), &json!(true))
        );

        // A kind the profile reads with a checked parser says nothing of the sort.
        let facts = app
            .rpc("collect.get", json!({"id": id, "kind": "facts"}))
            .await
            .unwrap();
        assert_eq!(facts["rows"][0]["hostname"], "R1");
        assert_eq!(facts.get("unverified"), None, "{facts}");
        // Neither do rows that were handed in rather than read through the profile.
        store(app, &id, Kind::Arp, vec![], "snmp").unwrap();
        let arp = app
            .rpc("collect.get", json!({"id": id, "kind": "arp"}))
            .await
            .unwrap();
        assert_eq!(arp.get("unverified"), None, "{arp}");

        // The device stops answering. The failure is reported, and what was
        // read before stays — it is not replaced by "no policy".
        lab.fake("R1").with(|device| {
            device.outputs.remove("show policy-map interface");
        });
        let outcome = collect_run(app, &id, json!(["qos"])).await;
        assert_eq!(outcome["collected"], json!([]));
        assert_eq!(outcome["problems"][0]["code"], "failed");
        assert_eq!(get(false).await.unwrap(), shown);

        // A document stored before the caveat existed still reads.
        let old: Stored = serde_json::from_value(json!({
            "device_id": id, "kind": "vlans", "collected_at": 1, "source": "cli", "rows": [],
        }))
        .unwrap();
        assert!(!old.unverified);
    }

    #[tokio::test]
    async fn the_list_of_device_types_says_which_of_their_reads_are_unverified() {
        let lab = lab(builder(), &["R1"]).await;
        let listed = lab.app.rpc("profiles.list", Value::Null).await.unwrap();
        let unverified = |id: &str| {
            listed["profiles"]
                .as_array()
                .expect("profiles")
                .iter()
                .find(|row| row["id"] == id)
                .unwrap_or_else(|| panic!("{id} in {listed}"))["unverified"]
                .clone()
        };
        // The two built-in profiles that read QoS say so about that read…
        assert_eq!(unverified("cisco_ios"), json!(["qos"]));
        assert_eq!(unverified("mikrotik_routeros"), json!(["qos"]));
        // …and a profile with nothing to say has an empty list, not a missing one.
        assert_eq!(unverified("test_ios"), json!([]));
        assert_eq!(unverified("cisco_nxos"), json!([]));
    }

    #[tokio::test]
    async fn collect_run_is_a_job_over_many_devices() {
        let lab = lab(builder(), &["SW1", "SW2"]).await;
        let app = &lab.app;
        let unreachable = app
            .rpc(
                "devices.create",
                json!({"name": "ghost", "address": "192.0.2.9", "transport": "none"}),
            )
            .await
            .unwrap();
        let started = app
            .rpc(
                "collect.run",
                json!({"device_ids": ["SW1", lab.id("SW2"), unreachable["id"]], "kinds": ["facts", "vlans"]}),
            )
            .await
            .unwrap();
        let job = jobs::wait(app, started["job_id"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(job.state, jobs::JobState::Succeeded);
        let result = job.result.unwrap();
        assert_eq!(result["failed"], 1);
        let devices = result["devices"].as_array().unwrap();
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0]["collected"], json!(["facts", "vlans"]));
        assert!(
            devices[2]["error"]
                .as_str()
                .unwrap()
                .contains("monitor-only")
        );
        // Two of three were read: done, and not without a word about the third.
        assert_eq!(job.failed, [unreachable["id"].as_str().unwrap()]);
        assert_eq!(job.message, "1 of 3 failed");

        // Nothing was read at all: failed, and what each device said is kept.
        let started = app
            .rpc("collect.run", json!({"id": unreachable["id"]}))
            .await
            .unwrap();
        let job = jobs::wait(app, started["job_id"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(job.state, jobs::JobState::Failed);
        assert!(job.error.unwrap().contains("monitor-only"));
        let result = job.result.unwrap();
        assert_eq!(result["failed"], 1);
        assert_eq!(result["devices"][0]["name"], "ghost");

        assert_eq!(latest_all(app, Kind::Vlans).unwrap().len(), 2);
        assert_eq!(
            app.rpc("collect.run", json!({})).await.unwrap_err().code,
            "invalid"
        );
    }

    #[tokio::test]
    async fn a_device_that_answers_and_gives_nothing_has_failed() {
        let lab = lab(builder(), &["SW1"]).await;
        let app = &lab.app;
        lab.fake("SW1").with(|state| {
            state.outputs.insert(
                "show vlan brief".into(),
                "% Invalid input detected at '^' marker.".into(),
            );
        });
        let run = async |kinds: Value| {
            let params = json!({"id": lab.id("SW1"), "kinds": kinds});
            let started = app.rpc("collect.run", params).await.unwrap();
            jobs::wait(app, started["job_id"].as_str().unwrap())
                .await
                .unwrap()
        };

        let nothing = run(json!(["vlans"])).await;
        assert_eq!(nothing.state, jobs::JobState::Failed, "{:?}", nothing.log);
        let error = nothing.error.unwrap();
        assert!(
            error.starts_with("nothing could be read: vlans: "),
            "{error}"
        );
        let result = nothing.result.unwrap();
        assert_eq!(result["failed"], 1);
        assert_eq!(result["devices"][0]["error"], json!(error));

        // One of two was read: the other is a problem and no failure.
        let some = run(json!(["facts", "vlans"])).await;
        assert_eq!(some.state, jobs::JobState::Succeeded);
        assert!(some.failed.is_empty());
        assert_eq!(some.result.unwrap()["failed"], 0);

        // What the platform has no read for was never going to come.
        let unsupported = run(json!(["radio"])).await;
        assert_eq!(unsupported.state, jobs::JobState::Succeeded);

        // It was not read either: with the other out of reach, nobody was.
        let ghost = app
            .rpc(
                "devices.create",
                json!({"name": "ghost", "address": "192.0.2.9", "transport": "none"}),
            )
            .await
            .unwrap();
        let params = json!({"device_ids": [lab.id("SW1"), ghost["id"]], "kinds": ["radio"]});
        let started = app.rpc("collect.run", params).await.unwrap();
        let none = jobs::wait(app, started["job_id"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(none.state, jobs::JobState::Failed);
        assert_eq!(
            none.error.as_deref(),
            Some("1 of 2 failed, 1 skipped; it worked for none")
        );
    }

    #[tokio::test]
    async fn a_cancelled_collection_is_cancelled_and_names_who_was_not_asked() {
        let lab = lab(builder(), &["SW1", "SW2", "SW3", "SW4", "SW5", "SW6"]).await;
        let app = &lab.app;
        // Somebody else is at work on four of them, and four are read at a
        // time: with SW1 done, those four wait and SW6 has not had its turn.
        let mut busy = Vec::new();
        for name in ["SW2", "SW3", "SW4", "SW5"] {
            let cli = connect::cli(app, &lab.id(name), CliOptions::default()).await;
            busy.push(cli.unwrap());
        }
        let started = app
            .rpc(
                "collect.run",
                json!({"device_ids": lab.ids(), "kinds": ["vlans"]}),
            )
            .await
            .unwrap();
        let job_id = started["job_id"].as_str().unwrap();
        while jobs::get(app, job_id).unwrap().done == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        app.rpc("jobs.cancel", json!({"id": job_id})).await.unwrap();
        let job = jobs::wait(app, job_id).await.unwrap();

        assert_eq!(job.state, jobs::JobState::Cancelled);
        assert!(job.failed.is_empty(), "nobody failed: {:?}", job.failed);
        let result = job.result.expect("what was read is still said");
        assert_eq!(result["devices"].as_array().unwrap().len(), 1);
        assert_eq!(result["devices"][0]["name"], "SW1");
        assert_eq!(result["not_asked"], json!([lab.id("SW6")]));
        assert_eq!(
            result["interrupted"],
            json!([lab.id("SW2"), lab.id("SW3"), lab.id("SW4"), lab.id("SW5")])
        );
        assert!(job.log.iter().any(|line| {
            line.device_id == Some(lab.id("SW6")) && line.message.starts_with("not asked")
        }));
        for cli in busy {
            cli.close().await;
        }
    }
}
