//! Everything this feature asks of the rest of Nocturne, by method name.
//!
//! The feature links to no other feature, opens no session to a device and
//! sends no line to one. It reads through `collect.*`, `monitor.radio` and
//! `metrics.query` and proposes through `changes.create`. Its background
//! work acts with nobody watching, and nothing at the RPC layer tells a
//! feature from a person, so what it can reach is this closed list
//! ([`Method`]) and `tests/boundaries.rs` holds it: the list is exactly the
//! one in `docs/dev/spec-radio.md` ("Links"), no other file of the crate
//! calls a method, and none reaches the core's module for device sessions.
//!
//! Nothing on the list can approve, apply, roll back or cancel a change,
//! change a setting, open a maintenance window, edit a device or save a
//! profile.
//!
//! Every answer is one of three things: the data, "that method is not in
//! this build" ([`Gap::Absent`]) or "it is, and it did not answer"
//! ([`Gap::Failed`]). The three are never confused: how a radio is reached
//! must not be concluded from a change engine that is missing.

use std::time::Duration;

use nocturne_app::collect::Stored;
use nocturne_app::model::DeviceRow;
use nocturne_app::{App, AppError};
use nocturne_drivers::model::Kind;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::air::Table;
use crate::model::{DeviceCoverage, Reach};

/// The methods this feature may call, and no others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Create a radio change, planned and waiting for a person.
    ChangesCreate,
    /// A link's changes, for its history.
    ChangesGet,
    ChangesList,
    /// How each end is reached, for display.
    ChangesReach,
    /// The ledger of reverts, and a closing read of it.
    ChangesGuards,
    ChangesGuardsCheck,
    /// The ladder.
    ChangesProofs,
    /// The two radios' present figures.
    MonitorRadio,
    /// The series the evaluation and probation read.
    MetricsQuery,
    /// The alerts the feature derives.
    AlertsRaise,
    AlertsResolve,
    /// The two kinds and the tables pairing reads; a refresh.
    CollectGet,
    CollectRun,
    /// Names, sites and the lab marker.
    DevicesList,
    DevicesGet,
}

impl Method {
    pub const ALL: [Method; 15] = [
        Method::ChangesCreate,
        Method::ChangesGet,
        Method::ChangesList,
        Method::ChangesReach,
        Method::ChangesGuards,
        Method::ChangesGuardsCheck,
        Method::ChangesProofs,
        Method::MonitorRadio,
        Method::MetricsQuery,
        Method::AlertsRaise,
        Method::AlertsResolve,
        Method::CollectGet,
        Method::CollectRun,
        Method::DevicesList,
        Method::DevicesGet,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Method::ChangesCreate => "changes.create",
            Method::ChangesGet => "changes.get",
            Method::ChangesList => "changes.list",
            Method::ChangesReach => "changes.reach",
            Method::ChangesGuards => "changes.guards",
            Method::ChangesGuardsCheck => "changes.guards.check",
            Method::ChangesProofs => "changes.proofs",
            Method::MonitorRadio => "monitor.radio",
            Method::MetricsQuery => "metrics.query",
            Method::AlertsRaise => "alerts.raise",
            Method::AlertsResolve => "alerts.resolve",
            Method::CollectGet => "collect.get",
            Method::CollectRun => "collect.run",
            Method::DevicesList => "devices.list",
            Method::DevicesGet => "devices.get",
        }
    }

    /// What a copy of Nocturne without this method does not do. Whoever
    /// reads it looks at a link and has no use for the name of a method.
    fn without(self) -> String {
        let cannot = match self {
            Method::MonitorRadio => "does not read radios by itself",
            Method::ChangesReach => "does not work out how a device is reached",
            Method::ChangesProofs => "keeps no record of that",
            other => return format!("this version of Nocturne has no `{}`", other.name()),
        };
        format!("this version of Nocturne {cannot}")
    }
}

/// How long another method gets to answer. These are calls inside the
/// process over a local database; one that takes longer is stuck, and a
/// stuck neighbour must not stop this feature from answering.
const BUDGET: Duration = Duration::from_secs(10);

/// Why a method gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gap {
    /// The method is not registered in this build.
    Absent(Method),
    /// The method is there and did not give a usable answer.
    Failed {
        method: Method,
        /// The code of the error it gave, as [`AppError::code`].
        code: &'static str,
        message: String,
    },
}

impl Gap {
    fn failed(method: Method, message: impl Into<String>) -> Gap {
        Gap::Failed {
            method,
            code: "unavailable",
            message: message.into(),
        }
    }

    pub fn is_absent(&self) -> bool {
        matches!(self, Gap::Absent(_))
    }

    /// Whether the next question to the same method would end the same way,
    /// whatever it is about: it is not there, or it does not come back.
    pub fn is_lasting(&self) -> bool {
        self.is_absent() || matches!(self, Gap::Failed { code, .. } if *code == "timeout")
    }

    /// The method said that what it was asked about does not exist.
    pub fn is_not_found(&self) -> bool {
        matches!(self, Gap::Failed { code, .. } if *code == "not_found")
    }

    pub fn sentence(&self) -> String {
        match self {
            Gap::Absent(method) => method.without(),
            Gap::Failed {
                method, message, ..
            } => format!("`{}` failed: {message}", method.name()),
        }
    }
}

/// For a method that cannot do its work without the answer. What the other
/// method said about the caller's own input (`not_found`, `invalid`) is
/// handed on as it was said.
impl From<Gap> for AppError {
    fn from(gap: Gap) -> AppError {
        match gap {
            Gap::Failed {
                code: code @ ("not_found" | "invalid"),
                message,
                ..
            } => AppError::new(code, message),
            other => AppError::unavailable(other.sentence()),
        }
    }
}

async fn call(app: &App, method: Method, params: Value) -> Result<Value, Gap> {
    match tokio::time::timeout(BUDGET, app.rpc(method.name(), params)).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(err)) if err.code == "unknown_method" => Err(Gap::Absent(method)),
        Ok(Err(err)) => Err(Gap::Failed {
            method,
            code: err.code,
            message: err.message,
        }),
        Err(_) => Err(Gap::Failed {
            method,
            code: "timeout",
            message: format!("no answer within {} seconds", BUDGET.as_secs()),
        }),
    }
}

fn read<T: DeserializeOwned>(method: Method, value: Value) -> Result<T, Gap> {
    serde_json::from_value(value).map_err(|err| {
        Gap::failed(
            method,
            format!("it answered in a shape this feature cannot read ({err})"),
        )
    })
}

// ----------------------------------------------------------------- devices

/// Every device of the inventory, with its state.
pub async fn devices(app: &App) -> Result<Vec<DeviceRow>, Gap> {
    let method = Method::DevicesList;
    read(method, call(app, method, json!({})).await?)
}

// ----------------------------------------------------------------- collect

/// One kind of a device's data as last read, or as read the time before
/// (`previous`). `None`: never read.
pub async fn collected<T: DeserializeOwned>(
    app: &App,
    device_id: &str,
    kind: Kind,
    previous: bool,
) -> Result<Option<Table<T>>, Gap> {
    let method = Method::CollectGet;
    let params = json!({"id": device_id, "kind": kind, "previous": previous});
    let stored: Option<Stored> = read(method, call(app, method, params).await?)?;
    Ok(stored.map(Table::of))
}

/// Start reading `kinds` from `device_ids`; answers the id of the job.
pub async fn collect(
    app: &App,
    device_ids: &[String],
    kinds: &[Kind],
    origin: &str,
) -> Result<String, Gap> {
    #[derive(Deserialize)]
    struct Started {
        job_id: String,
    }
    let method = Method::CollectRun;
    let params = json!({"device_ids": device_ids, "kinds": kinds, "origin": origin});
    let started: Started = read(method, call(app, method, params).await?)?;
    Ok(started.job_id)
}

// ----------------------------------------------------------------- monitor

/// What this feature reads of `monitor.radio`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Monitored {
    pub rows: Vec<MonitoredRadio>,
    pub coverage: MonitoredCoverage,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MonitoredCoverage {
    pub devices: Vec<DeviceCoverage>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MonitoredRadio {
    pub device_id: String,
    pub interface: String,
    /// Figures this stack or protocol does not have.
    pub not_available: Vec<String>,
}

/// Where the monitor's own reads of the radios stand: of every device it
/// watches, or of one.
pub async fn monitored_coverage(
    app: &App,
    device_id: Option<&str>,
) -> Result<Vec<DeviceCoverage>, Gap> {
    let method = Method::MonitorRadio;
    // The coverage is of every device asked about, whatever the page holds.
    let mut params = json!({"limit": 1});
    if let Some(device_id) = device_id {
        params["device_id"] = json!(device_id);
    }
    let answer: Monitored = read(method, call(app, method, params).await?)?;
    Ok(answer.coverage.devices)
}

/// One radio as the monitor holds it, with where its device stands.
pub async fn monitored_radio(
    app: &App,
    device_id: &str,
    interface: &str,
) -> Result<Monitored, Gap> {
    let method = Method::MonitorRadio;
    let params = json!({"device_id": device_id, "interface": interface});
    read(method, call(app, method, params).await?)
}

// ----------------------------------------------------------------- changes

/// What this feature reads of a change (`docs/dev/features/changes.md`).
/// Everything it does not read is ignored, so the change engine may add
/// fields freely.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Change {
    pub id: String,
    pub title: String,
    pub state: String,
    pub updated_at: i64,
    /// Only in the answer of `changes.get`.
    pub targets: Vec<Target>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Target {
    pub device_id: String,
    /// `{type, ...}`: what the change was meant to do.
    pub intent: Value,
    pub result: Option<Outcome>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub state: String,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

impl Outcome {
    /// Whether the change may have been at work on the device at some moment
    /// between the two. A device it is working on right now is still written
    /// down as `pending`, without a beginning: what it did there is stored
    /// when it has ended.
    pub fn between(&self, from: i64, to: i64) -> bool {
        self.state != "skipped"
            && self.started_at <= to
            && self.finished_at.is_none_or(|end| end >= from)
    }
}

/// The page size `changes.list` allows at most.
const CHANGES_PAGE: usize = 500;
/// More changes of one device than any device has; the bound is there so
/// that a list which never ends cannot hold this feature for ever.
const CHANGES_PAGES: usize = 50;

/// Every change that names a device, newest first; `state` keeps only the
/// changes in it.
pub async fn changes(app: &App, device_id: &str, state: Option<&str>) -> Result<Vec<Change>, Gap> {
    let method = Method::ChangesList;
    let mut changes: Vec<Change> = Vec::new();
    for _ in 0..CHANGES_PAGES {
        let mut params = json!({"device_id": device_id, "limit": CHANGES_PAGE});
        if let Some(state) = state {
            params["state"] = json!(state);
        }
        if let Some(last) = changes.last() {
            params["cursor"] = json!(last.id);
        }
        let page: Vec<Change> = read(method, call(app, method, params).await?)?;
        // Without these two nothing can be decided from a change, and
        // guessing a state would be deciding from nothing.
        if page
            .iter()
            .any(|change| change.id.is_empty() || change.state.is_empty())
        {
            return Err(Gap::failed(
                method,
                "a change came back without an id or a state",
            ));
        }
        let last_page = page.len() < CHANGES_PAGE;
        changes.extend(page);
        if last_page {
            return Ok(changes);
        }
    }
    Err(Gap::failed(
        method,
        "the list of this device's changes did not end",
    ))
}

/// One change, with what it does to each device.
pub async fn change(app: &App, id: &str) -> Result<Change, Gap> {
    let method = Method::ChangesGet;
    read(method, call(app, method, json!({"id": id})).await?)
}

/// How a radio's device is reached, from what was last read.
pub async fn reach(app: &App, device_id: &str, interface: &str) -> Result<Reach, Gap> {
    let method = Method::ChangesReach;
    let params = json!({"device_id": device_id, "interface": interface});
    read(method, call(app, method, params).await?)
}

/// The change engine's records of what was seen to work on a radio.
pub async fn proofs(app: &App, device_id: &str, interface: &str) -> Result<Vec<Value>, Gap> {
    let method = Method::ChangesProofs;
    let params = json!({"device_id": device_id, "interface": interface});
    read(method, call(app, method, params).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_method_and_a_failed_one_are_said_differently() {
        let absent = Gap::Absent(Method::ChangesReach);
        assert!(absent.is_absent() && !absent.is_not_found());
        assert_eq!(
            absent.sentence(),
            "this version of Nocturne does not work out how a device is reached"
        );
        assert_eq!(
            Gap::Absent(Method::CollectRun).sentence(),
            "this version of Nocturne has no `collect.run`"
        );
        let failed = Gap::failed(Method::MonitorRadio, "the database is locked");
        assert!(!failed.is_absent() && !failed.is_not_found());
        assert_eq!(
            failed.sentence(),
            "`monitor.radio` failed: the database is locked"
        );
    }

    #[test]
    fn what_a_method_says_about_the_callers_input_is_handed_on_and_the_rest_is_unavailable() {
        let gap = |code| Gap::Failed {
            method: Method::DevicesGet,
            code,
            message: "device `x` was not found".into(),
        };
        let handed_on = AppError::from(gap("not_found"));
        assert_eq!(handed_on.code, "not_found");
        assert_eq!(handed_on.message, "device `x` was not found");
        assert_eq!(AppError::from(gap("invalid")).code, "invalid");
        // Another feature's internal error is not an internal error here.
        let other = AppError::from(gap("internal"));
        assert_eq!(other.code, "unavailable");
        assert!(other.message.contains("`devices.get` failed"), "{other:?}");
        assert_eq!(
            AppError::from(Gap::Absent(Method::CollectRun)).code,
            "unavailable"
        );
    }
}
