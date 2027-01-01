//! The shift handover: what happened on my shift, what is still open, what
//! the next person has to watch.
//!
//! It belongs to whoever wrote it. It is read by somebody who has just come
//! in, on one sheet, in two minutes, and it waits until that person has said
//! *I have taken over*.
//!
//! The period is half-open, `[since, until)`, so two consecutive handovers
//! neither overlap nor leave a minute unaccounted for. Everything in the data
//! is a real record with its id; what a person reads of it is the sheet that
//! [`crate::sheet`] makes, and the page and the paper show the same one.
//!
//! The prose (`notes`) is the only part a person — or a model asked to tidy
//! the wording — may write. `handover.save` therefore **makes the data from
//! the period** instead of storing what the client sent. Once saved, the data
//! stays as it was that night: changing a word in the notes the next morning
//! must not turn a night's handover into a morning's.

use std::collections::{BTreeMap, HashSet};

use nocturne_app::jobs::{self, JobFilter, JobState};
use nocturne_app::store::Store;
use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, AppBuilder, AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::before::Before;
use crate::configs::{self, ConfigChange};
use crate::coverage::{self, MadeBy, Verdict};
use crate::evidence::{self, Evidence};
use crate::happened::{self, Event, Map, SAME_MINUTES_MS, Said, WentDown};
use crate::incidents;
use crate::model::{HandoverHead, IncidentHead, SavedHandover, TakenOver};
use crate::overview;
use crate::planned::{self, Unseen};
use crate::reach;
use crate::records::{self, Kind, Query, Record};
use crate::refs::{AlertRef, ChangeRef, DeviceRef, Devices, JobRef, Period, is_false};
use crate::render::{self, Document, Format, Section};
use crate::settings;
use crate::sheet::{self, Sheet};
use crate::shiftlog::{self, LogLine};
use crate::sources::{self, Alert, Gap, Unavailable};
use crate::text;
use crate::timefmt::Zone;
use crate::trail;

const WHAT: &str = "handover";
const SCAN: usize = 1_000;

/// An alert is part of an outage of its device when it was raised while the
/// device was down, give or take the poll that noticed.
const RAISED_AROUND_MS: i64 = 60_000;

// ------------------------------------------------------------ what is stored

/// A thing, and whether the handover before this one told it already and it
/// has not moved since (see [`crate::before`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Told<T> {
    #[serde(flatten)]
    pub item: T,
    #[serde(default, skip_serializing_if = "is_false")]
    pub known: bool,
}

impl<T> Told<T> {
    fn new(item: T, known: bool) -> Told<T> {
        Told { item, known }
    }
}

/// Somebody took an alert, once. An alert that two people took has two.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Taken {
    pub alert_id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceRef>,
    pub at: i64,
    /// What they wrote; empty when they wrote nothing.
    pub note: String,
    /// The alert was still open when the handover was made.
    pub open: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub fired: usize,
    pub resolved: usize,
    pub still_open: Vec<Told<AlertRef>>,
    /// Every acknowledgement of the period, those overwritten since included.
    pub taken: Vec<Told<Taken>>,
    /// There were more than one read holds.
    pub truncated: bool,
}

/// An incident as the handover tells it: with what was found out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandedIncident {
    #[serde(flatten)]
    pub head: IncidentHead,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cause: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Incidents {
    pub opened: Vec<Told<HandedIncident>>,
    pub resolved: Vec<Told<HandedIncident>>,
    pub open: Vec<Told<HandedIncident>>,
}

impl Incidents {
    /// Every one of them, once.
    pub fn heads(&self) -> Vec<IncidentHead> {
        let mut heads: BTreeMap<&str, &IncidentHead> = BTreeMap::new();
        for told in self.opened.iter().chain(&self.resolved).chain(&self.open) {
            heads.insert(&told.item.head.id, &told.item.head);
        }
        heads.into_values().cloned().collect()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangesMade {
    pub applied: Vec<Told<ChangeRef>>,
    pub failed_or_rolled_back: Vec<Told<ChangeRef>>,
    /// Waiting now, whenever it was planned: this is what the next shift has
    /// to deal with.
    pub awaiting_approval: Vec<ChangeRef>,
    pub truncated: bool,
}

/// A configuration that moved, and whose doing it was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigMoved {
    /// The device's name.
    pub device: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub lab: bool,
    #[serde(flatten)]
    pub change: ConfigChange,
    /// The change that wrote this version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_by: Option<MadeBy>,
    /// No change made here wrote it. These are the interesting ones: somebody
    /// was on the console.
    #[serde(default)]
    pub unplanned: bool,
    /// It was settled whose doing it was. `false` for the first capture of a
    /// device, which is nobody's change and is not asked about.
    #[serde(default)]
    pub checked: bool,
    /// Why it was not settled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Whom the device's own log names for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Removed {
    pub device_id: Option<String>,
    pub name: String,
    pub at: i64,
    pub from: String,
}

/// Devices added, removed, that went down, and that are down now.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicesMoved {
    pub added: Vec<Told<DeviceRef>>,
    pub removed: Vec<Told<Removed>>,
    pub went_down: Vec<WentDown>,
    pub unreachable_now: Vec<DeviceRef>,
    /// Honesty about the measurement: these have no reachability samples at
    /// all, so they cannot appear in `went_down`.
    pub without_reachability_samples: usize,
    pub not_measured: usize,
    /// These are watched, and there is no sample of them in the period:
    /// monitoring was off, or the samples are gone by now.
    pub not_recorded: usize,
    /// How many were observed at all. "Nothing went down" is only true of
    /// them; absent in a handover of a version that did not count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FailedBackup {
    pub device_id: String,
    pub device: String,
    pub error: String,
    pub last_backup_at: Option<i64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Backups {
    pub failed: Vec<Told<FailedBackup>>,
}

/// What was captured, oldest first: the items with their ids and hashes, not
/// their content. A handover points at what there is to read.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub captured: Vec<Told<Evidence>>,
}

/// Collects sections and the reasons the missing ones are missing.
#[derive(Default)]
struct Sections {
    object: serde_json::Map<String, Value>,
    unavailable: Vec<Unavailable>,
}

impl Sections {
    fn set(&mut self, name: &str, value: impl Serialize) -> AppResult<()> {
        self.object
            .insert(name.to_string(), serde_json::to_value(value)?);
        Ok(())
    }

    fn missing(&mut self, name: &str, gap: Gap) {
        self.object.insert(name.to_string(), Value::Null);
        self.unavailable.push(gap.for_section(name));
    }

    fn failed(&mut self, name: &str, message: String) {
        self.missing(name, Gap::failed(message));
    }
}

// ------------------------------------------------------------------ gathering

#[derive(Debug, Deserialize)]
pub struct GenerateParams {
    /// The start of the shift, in ms since the epoch.
    pub since: i64,
    /// The end; now when it is left out.
    #[serde(default)]
    pub until: Option<i64>,
}

/// A shift ends when it is told, and not later. One that was saved at a
/// quarter to eight "until eight" would tell nothing of that quarter, and
/// neither would the next, which begins where it ends.
fn period_of(since: i64, until: Option<i64>) -> AppResult<Period> {
    let now = now_ms();
    let until = until.unwrap_or(now).min(now);
    // No shift was worked before the epoch, and a time that far off is a slip
    // of whoever asks: the arithmetic on it would not hold either.
    if since < 0 || until <= since {
        return Err(AppError::invalid(
            "a handover period needs `until` after `since`, and a `since` that has passed",
        ));
    }
    Ok(Period { since, until })
}

pub async fn generate(app: &App, params: &GenerateParams) -> AppResult<Value> {
    let period = period_of(params.since, params.until)?;
    let before = Before::find(app.store(), period, i64::MAX, None)?;
    with_sheet(app.store(), gather(app, period, &before).await?, period)
}

/// The data with the sheet that is made of it.
fn with_sheet(store: &Store, mut data: Value, period: Period) -> AppResult<Value> {
    data["sheet"] = serde_json::to_value(sheet_of(store, &data, period)?)?;
    Ok(data)
}

fn sheet_of(store: &Store, data: &Value, period: Period) -> AppResult<Sheet> {
    // "The last handover has it already" is worth something as long as that
    // one is there to be opened. When it was deleted, this one tells it all.
    let last_is_there = match data.pointer("/last/id").and_then(Value::as_str) {
        Some(id) => records::head(store, Kind::Handover, id)?.is_some(),
        None => false,
    };
    Ok(sheet::compose(data, period, last_is_there))
}

/// Everything the records say about a period.
async fn gather(app: &App, period: Period, before: &Before) -> AppResult<Value> {
    let now = now_ms();
    let config = settings::get(app)?;
    let devices = Devices::load(app)?;
    let mut sections = Sections::default();
    sections.set("period", period)?;

    let (seen, open, changes, backups) = tokio::join!(
        // Those that made themselves heard in the period…
        sources::alerts(app, json!({"since": period.since, "limit": SCAN})),
        // …and those that are open and have been silent since before it. An
        // alert nobody has looked at for two days is the one to hand over.
        sources::alerts(app, json!({"state": "open", "limit": SCAN})),
        sources::all_changes(app),
        sources::config_devices(app, None),
    );

    // -------- alerts
    let mut taken: Vec<Taken> = Vec::new();
    let mut listed: Vec<Alert> = Vec::new();
    match both(seen, open).and_then(|(alerts, truncated)| {
        let takes = acknowledged(app.store(), &alerts, &devices, period)
            .map_err(|err| Gap::failed(err.message))?;
        Ok((alerts, truncated, takes))
    }) {
        Ok((alerts, truncated, takes)) => {
            sections.set(
                "alerts",
                Alerts {
                    fired: alerts
                        .iter()
                        .filter(|alert| period.contains(alert.started_at))
                        .count(),
                    resolved: alerts
                        .iter()
                        .filter(|alert| alert.resolved_at.is_some_and(|at| period.contains(at)))
                        .count(),
                    still_open: alerts
                        .iter()
                        .filter(|alert| alert.is_open() && alert.started_at < period.until)
                        .map(|alert| {
                            let mut alert = AlertRef::new(alert, &devices);
                            alert.worse_than = before.worse_than(&alert);
                            let known = before.knows_alert(&alert);
                            Told::new(alert, known)
                        })
                        .collect(),
                    taken: takes
                        .iter()
                        .map(|take| {
                            Told::new(take.clone(), before.knows_take(&take.alert_id, take.at))
                        })
                        .collect(),
                    truncated,
                },
            )?;
            taken = takes;
            listed = alerts;
        }
        Err(gap) => sections.missing("alerts", gap),
    }

    // -------- incidents: our own records, always there
    let heads = incidents::in_period(app, period.since, period.until)?;
    let mut handed: Vec<Told<HandedIncident>> = Vec::new();
    for head in &heads {
        handed.push(Told::new(
            HandedIncident {
                cause: incidents::load(app, &head.id)?.root_cause,
                head: head.clone(),
            },
            !head.state.is_open() && before.knows_resolved(&head.id),
        ));
    }
    let pick = |want: &dyn Fn(&IncidentHead) -> bool| -> Vec<Told<HandedIncident>> {
        handed
            .iter()
            .filter(|told| want(&told.item.head))
            .cloned()
            .collect()
    };
    sections.set(
        "incidents",
        Incidents {
            opened: pick(&|head| period.contains(head.started_at)),
            resolved: pick(&|head| head.resolved_at.is_some_and(|at| period.contains(at))),
            open: pick(&|head| head.state.is_open()),
        },
    )?;

    // -------- devices, what happened to them, and the work that was planned
    match devices_section(
        app,
        &devices,
        period,
        config.availability_max_devices,
        before,
    ) {
        Ok((moved, unseen, slowest)) => {
            let mut events = events_of(app, &moved.went_down, slowest).await;
            match planned::in_period(app, &devices, &unseen, period, &mut events).await {
                Ok(mut work) => {
                    for work in &mut work {
                        work.known = before.knows_planned(work);
                    }
                    sections.set("planned", work)?;
                }
                Err(gap) => sections.missing("planned", gap),
            }
            happened::name_incidents(&mut events, &heads);
            attach_notes(&mut events, &listed, &taken);
            for event in &mut events {
                event.known = before.knows_event(event);
            }
            sections.set("happened", happened::fold_repeats(events))?;
            sections.set("devices", moved)?;
        }
        // Without the samples nobody knows what went down, and planned work
        // of which that is not known is not told as if nothing had.
        Err(err) => {
            for section in ["devices", "happened", "planned"] {
                sections.failed(section, err.message.clone());
            }
        }
    }

    // -------- configurations that moved, and whose doing that was
    let device_ids: Vec<String> = devices
        .rows()
        .iter()
        .map(|row| row.device.id.clone())
        .collect();
    match configs::changes_in(app.store(), &device_ids, period) {
        Ok((moved, cut)) => {
            sections.set(
                "config_changes",
                config_section(app, &devices, moved, period, &changes, before).await,
            )?;
            if !cut.is_empty() {
                let cut: Vec<String> = cut.iter().map(|id| devices.name(id)).collect();
                sections.set("config_changes_cut", cut)?;
            }
        }
        Err(err) => sections.failed("config_changes", err.message),
    }

    // -------- changes
    match changes {
        Ok((changes, truncated)) => {
            let keep = |want: fn(&sources::ChangeSummary) -> bool| {
                changes
                    .iter()
                    .filter(|change| want(change) && period.contains(change.updated_at))
                    .map(|change| {
                        let change = ChangeRef::from(change);
                        let known = before.knows_change(&change);
                        Told::new(change, known)
                    })
                    .collect()
            };
            sections.set(
                "changes",
                ChangesMade {
                    applied: keep(sources::ChangeSummary::is_applied),
                    failed_or_rolled_back: keep(sources::ChangeSummary::is_failure),
                    awaiting_approval: changes
                        .iter()
                        .filter(|change| change.is_awaiting_approval())
                        .map(ChangeRef::from)
                        .collect(),
                    truncated,
                },
            )?;
        }
        Err(gap) => sections.missing("changes", gap),
    }

    // -------- what failed
    match backups {
        Ok(rows) => sections.set(
            "backups",
            Backups {
                failed: rows
                    .iter()
                    .filter_map(|row| {
                        let error = row
                            .last_error
                            .as_deref()
                            .filter(|error| !error.is_empty())?;
                        Some(Told::new(
                            FailedBackup {
                                device_id: row.device_id.clone(),
                                device: row
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| devices.name(&row.device_id)),
                                error: error.to_string(),
                                last_backup_at: row.running.as_ref().map(|head| head.fetched_at),
                            },
                            before.knows_backup(&row.device_id, error),
                        ))
                    })
                    .collect(),
            },
        )?,
        Err(gap) => sections.missing("backups", gap),
    }
    match jobs::list(
        app,
        &JobFilter {
            state: Some("finished".into()),
            limit: Some(SCAN),
            ..JobFilter::default()
        },
    ) {
        Ok(finished) => {
            sections.set(
                "jobs_failed",
                finished
                    .iter()
                    .filter(|job| job.state == JobState::Failed || JobRef::failed_for_some(job))
                    .filter(|job| job.finished_at.is_some_and(|at| period.contains(at)))
                    .map(|job| Told::new(JobRef::from(job), before.knows_job(&job.id)))
                    .collect::<Vec<_>>(),
            )?;
            if let Some(from) = kept_from(&finished).filter(|from| *from > period.since) {
                sections.set("jobs_kept_from", from)?;
            }
        }
        Err(err) => sections.failed("jobs_failed", err.message),
    }

    // -------- our own records again: what was captured and what was written
    match evidence::captured_in(app, period) {
        Ok(captured) => sections.set(
            "evidence",
            Kept {
                captured: captured
                    .into_iter()
                    .map(|item| {
                        let known = before.knows_evidence(&item.id);
                        Told::new(item, known)
                    })
                    .collect(),
            },
        )?,
        Err(err) => sections.failed("evidence", err.message),
    }
    match shiftlog::written_in(app.store(), period) {
        Ok(lines) => sections.set(
            "log",
            lines
                .into_iter()
                .map(|line: LogLine| {
                    let known = before.knows_line(&line.id);
                    Told::new(line, known)
                })
                .collect::<Vec<_>>(),
        )?,
        Err(err) => sections.failed("log", err.message),
    }

    if let Some(last) = &before.last {
        sections.set("last", last)?;
    }
    sections.set("notes", "")?;
    sections.set("generated_at", now)?;
    let unavailable = std::mem::take(&mut sections.unavailable);
    sections.set("unavailable", unavailable)?;
    Ok(Value::Object(sections.object))
}

// Every job that is kept fits into the one read.
const _: () = assert!(jobs::HISTORY <= SCAN);

/// When the oldest job that is kept ended, once older ones are given up for
/// newer ones: what ended before that is not known.
fn kept_from(finished: &[jobs::Job]) -> Option<i64> {
    (finished.len() >= jobs::HISTORY)
        .then(|| finished.iter().filter_map(|job| job.finished_at).min())
        .flatten()
}

/// Two reads of the alert list as one, each alert once, and whether either
/// was cut short.
fn both(
    seen: Result<Vec<Alert>, Gap>,
    open: Result<Vec<Alert>, Gap>,
) -> Result<(Vec<Alert>, bool), Gap> {
    let (mut alerts, open) = (seen?, open?);
    let truncated = alerts.len() >= SCAN || open.len() >= SCAN;
    let known: HashSet<String> = alerts.iter().map(|alert| alert.id.clone()).collect();
    alerts.extend(open.into_iter().filter(|alert| !known.contains(&alert.id)));
    Ok((alerts, truncated))
}

/// Who took an alert in the period, oldest first. The alert keeps only the
/// last note; the trail has every one.
fn acknowledged(
    store: &Store,
    alerts: &[Alert],
    devices: &Devices,
    period: Period,
) -> AppResult<Vec<Taken>> {
    let mut taken: Vec<Taken> = trail::entries(store, "alert.ack", Some(period))?
        .iter()
        .filter_map(|entry| {
            let field = |name: &str| entry.body.as_ref()?.get(name)?.as_str();
            let alert_id = field("alert_id")?;
            let alert = alerts.iter().find(|alert| alert.id == alert_id);
            Some(Taken {
                alert_id: alert_id.to_string(),
                title: alert
                    .map(|alert| alert.title.clone())
                    .or_else(|| trail::quoted(&entry.message))
                    .unwrap_or_else(|| "an alert that is gone".to_string()),
                device: entry.device_id.as_deref().map(|id| devices.reference(id)),
                at: entry.ts,
                note: field("note").unwrap_or_default().trim().to_string(),
                open: alert.is_some_and(Alert::is_open),
            })
        })
        .collect();
    taken.sort_by_key(|take| take.at);
    Ok(taken)
}

/// The outages put together into events, by time, site and what is plugged
/// into what.
async fn events_of(app: &App, went_down: &[WentDown], slowest: i64) -> Vec<Event> {
    // One device is one event without a map. A build without a topology, or
    // one that does not answer, loses nothing but the wiring: time and site
    // still say what belongs together.
    let map = if went_down.len() > 1 {
        sources::physical_map(app).await.unwrap_or_default()
    } else {
        Map::default()
    };
    // Devices that are asked every ten minutes notice one cut ten minutes
    // apart.
    happened::events(went_down, &map, SAME_MINUTES_MS.max(slowest * 3 / 2))
}

/// What people wrote when they took an alert of an event stands with it.
fn attach_notes(events: &mut [Event], alerts: &[Alert], taken: &[Taken]) {
    for event in events {
        // Where planned work has the other part of an outage, an alert
        // belongs to the one part it was raised in.
        let from = match event.from_before {
            true => event.from,
            false => event.from - RAISED_AROUND_MS,
        };
        let until = match (event.to, event.goes_on) {
            (None, _) => i64::MAX,
            (Some(to), true) => to - 1,
            (Some(to), false) => to.saturating_add(RAISED_AROUND_MS),
        };
        for take in taken.iter().filter(|take| !take.note.is_empty()) {
            let of_this_event = alerts
                .iter()
                .find(|alert| alert.id == take.alert_id)
                .is_some_and(|alert| {
                    (from..=until).contains(&alert.started_at)
                        && event
                            .devices
                            .iter()
                            .any(|part| Some(part.device.id.as_str()) == alert.device_id.as_deref())
                });
            if of_this_event {
                event.notes.push(Said {
                    at: take.at,
                    text: take.note.clone(),
                    alert_id: take.alert_id.clone(),
                });
            }
        }
    }
}

/// The configurations that moved, each with whose doing it was.
async fn config_section(
    app: &App,
    devices: &Devices,
    moved: Vec<ConfigChange>,
    period: Period,
    changes: &Result<(Vec<sources::ChangeSummary>, bool), Gap>,
    before: &Before,
) -> Vec<Told<ConfigMoved>> {
    let listed = match changes {
        Ok((listed, cut)) => coverage::Changes {
            listed: Ok(listed),
            cut: *cut,
        },
        Err(gap) => coverage::Changes {
            listed: Err(gap),
            cut: false,
        },
    };
    coverage::judge(app, moved, period, &listed)
        .await
        .into_iter()
        .map(|judged| {
            let known = before.knows_version(judged.change.version_id);
            Told::new(
                ConfigMoved {
                    device: devices.name(&judged.change.device_id),
                    lab: devices
                        .get(&judged.change.device_id)
                        .is_some_and(|row| row.device.lab.is_some()),
                    unplanned: judged.verdict == Some(Verdict::Outside),
                    checked: matches!(judged.verdict, Some(Verdict::Outside | Verdict::Change(_))),
                    made_by: judged.made_by().cloned(),
                    why: judged.why().map(str::to_string),
                    who: judged.who,
                    change: judged.change,
                },
                known,
            )
        })
        .collect()
}

/// What happened to the inventory and to its reachability, the devices of
/// which the latter is not known, and how often the one of those that went
/// down was asked that is asked least.
fn devices_section(
    app: &App,
    devices: &Devices,
    period: Period,
    max_measured: usize,
    before: &Before,
) -> AppResult<(DevicesMoved, Unseen, i64)> {
    let added = devices
        .rows()
        .iter()
        .filter(|row| period.contains(row.device.created_at))
        .map(|row| Told::new(DeviceRef::from(row), before.knows_added(&row.device.id)))
        .collect();

    // A deleted device leaves no record but the audit trail, so that is
    // where "removed" comes from, name and all.
    let removed = trail::entries(app.store(), "device.delete", Some(period))?
        .iter()
        .map(|entry| {
            let name = trail::quoted(&entry.message)
                .or_else(|| entry.device_id.clone())
                .unwrap_or_default();
            let known = before.knows_removed(&name, entry.ts);
            Told::new(
                Removed {
                    device_id: entry.device_id.clone(),
                    name,
                    at: entry.ts,
                    from: format!("audit entry {}", entry.id),
                },
                known,
            )
        })
        .collect();

    let mut went_down: Vec<WentDown> = Vec::new();
    let mut slowest = 0;
    // Whether these went down is unknown — not "no".
    let mut unseen = Unseen::default();
    let (mut measured, mut not_recorded, mut never) = (0, 0, 0);
    for (index, row) in devices.rows().iter().enumerate() {
        if index >= max_measured {
            unseen.not_measured.insert(row.device.id.clone());
            continue;
        }
        let Some((series, analysis)) =
            reach::of_device(app, &row.device, period.since, period.until)?
        else {
            never += 1;
            unseen.unwatched.insert(row.device.id.clone());
            continue;
        };
        if analysis.observations == 0 {
            // One that came after the period is nobody's gap in it.
            not_recorded += usize::from(row.device.created_at < period.until);
            unseen.unwatched.insert(row.device.id.clone());
            continue;
        }
        measured += 1;
        if !analysis.outages.is_empty() {
            slowest = slowest.max(analysis.asked_every_ms);
        }
        for (index, outage) in analysis.outages.iter().enumerate() {
            // The first one may have been going on when the shift began.
            let at = match index {
                0 => reach::began(app, &row.device, outage.start)?,
                _ => outage.start,
            };
            went_down.push(WentDown {
                device: DeviceRef::from(row),
                at,
                down_ms: outage.down_ms + (outage.start - at),
                ongoing: outage.ongoing,
                from: format!(
                    "`{}` samples of device `{}` ({})",
                    reach::METRIC,
                    row.device.id,
                    series.resolution.label()
                ),
            });
        }
    }
    went_down.sort_by_key(|down| down.at);

    Ok((
        DevicesMoved {
            added,
            removed,
            went_down,
            unreachable_now: devices
                .rows()
                .iter()
                .filter(|row| row.state.reachable == Some(false))
                .map(DeviceRef::from)
                .collect(),
            without_reachability_samples: never,
            not_measured: unseen.not_measured.len(),
            not_recorded,
            measured: Some(measured),
        },
        unseen,
        slowest,
    ))
}

// ----------------------------------------------------------- a saved handover

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SaveParams {
    /// The generated document. Only its `period` is read: the data sections
    /// are made here, so nothing a client or a model wrote can end up in them.
    pub handover: Option<Value>,
    /// The period, when the whole document is not being sent back.
    pub since: Option<i64>,
    pub until: Option<i64>,
    /// The human part. The only field that is stored as sent; left out, the
    /// words of a handover that is being changed stay as they are.
    pub notes: Option<String>,
    /// Who writes it, or, with `id`, who changes it. Never without.
    pub author: String,
    /// The handover to change. Without it, saving makes a new one, whatever
    /// else is there.
    pub id: Option<String>,
    /// With `id`: the `updated_at` it was opened with.
    pub seen_at: Option<i64>,
    /// The clock of whoever saves it, for the sentence in the audit trail.
    pub utc_offset_minutes: Option<i32>,
}

impl SaveParams {
    fn period(&self) -> AppResult<Option<Period>> {
        let from_document = self
            .handover
            .as_ref()
            .and_then(|document| document.get("period").cloned())
            .and_then(|period| serde_json::from_value::<Period>(period).ok());
        match (from_document, self.since) {
            (Some(period), _) => period_of(period.since, Some(period.until)).map(Some),
            (None, Some(since)) => period_of(since, self.until).map(Some),
            (None, None) => Ok(None),
        }
    }
}

pub async fn save(app: &App, params: SaveParams) -> AppResult<Value> {
    if let Some(notes) = &params.notes {
        text::prose("a handover's notes", notes)?;
    }
    let zone = Zone::resolve(params.utc_offset_minutes)?;
    let author = text::name(&params.author)?;
    let period = params.period()?;
    let saved = match params.id.as_deref().filter(|id| !id.is_empty()) {
        None => write(app, period, params.notes, author, &zone).await?,
        Some(id) => change(app, id, params.seen_at, period, params.notes, author, &zone).await?,
    };
    shown(app.store(), saved)
}

/// A new handover. It never touches one that is there: two people who hand
/// over the same night write two.
async fn write(
    app: &App,
    period: Option<Period>,
    notes: Option<String>,
    author: String,
    zone: &Zone,
) -> AppResult<SavedHandover> {
    let period = period.ok_or_else(|| {
        AppError::invalid(
            "say which period to save: send the generated handover back, or `since` and `until`",
        )
    })?;
    if author.is_empty() {
        return Err(AppError::invalid(
            "say who writes it: the next shift has to know whom to ask",
        ));
    }
    let now = now_ms();
    let before = Before::find(app.store(), period, now, None)?;
    let saved = SavedHandover {
        id: new_id(),
        period,
        data: gather(app, period, &before).await?,
        notes: notes.unwrap_or_default(),
        author,
        created_at: now,
        updated_at: now,
        ..SavedHandover::default()
    };
    records::save(app.store(), Kind::Handover, &record(&saved)?)?;
    announce(app, &saved);
    app.audit(
        "handover.save",
        None,
        format!("Saved {}", described(&saved, zone)),
        json!({
            "handover_id": saved.id,
            "period": saved.period,
            "data_regenerated": true,
            "by": saved.author,
        }),
    );
    Ok(saved)
}

/// Change one that is there. The words change; what the records said that
/// night stays, unless it is to be about other hours.
async fn change(
    app: &App,
    id: &str,
    seen_at: Option<i64>,
    period: Option<Period>,
    notes: Option<String>,
    author: String,
    zone: &Zone,
) -> AppResult<SavedHandover> {
    let Some(seen_at) = seen_at else {
        return Err(AppError::invalid(
            "to change a handover, send `seen_at`: the `updated_at` it was opened with",
        ));
    };
    // Without one it would read as if its writer had changed it.
    if author.is_empty() {
        return Err(AppError::invalid(
            "say who changes it: a handover tells whose words are in it",
        ));
    }
    let stored = load(app, id)?;
    if stored.updated_at != seen_at {
        return Err(changed_meanwhile(app, stored)?);
    }
    let data = match period.filter(|period| *period != stored.period) {
        Some(period) => {
            let before = Before::find(app.store(), period, stored.created_at, Some(id))?;
            Some((period, gather(app, period, &before).await?))
        }
        None => None,
    };
    let regenerated = data.is_some();
    // Making the data took a moment, and somebody may have saved meanwhile:
    // what counts is the record as it is when this is written.
    let written = records::update(app.store(), Kind::Handover, id, WHAT, |body| {
        let mut saved: SavedHandover = serde_json::from_str(body)?;
        if saved.updated_at != seen_at {
            return Ok((None, Err(saved)));
        }
        if let Some((period, data)) = data {
            saved.period = period;
            saved.data = data;
        }
        if let Some(notes) = notes {
            saved.notes = notes;
        }
        saved.changed_by = (!same_name(&author, &saved.author)).then_some(author);
        // Never the moment it was opened with, however quick the hand.
        saved.updated_at = now_ms().max(seen_at + 1);
        Ok((Some(record(&saved)?), Ok(saved)))
    })?;
    let saved = match written {
        Ok(saved) => saved,
        Err(stored) => return Err(changed_meanwhile(app, stored)?),
    };
    announce(app, &saved);
    app.audit(
        "handover.save",
        None,
        match &saved.changed_by {
            Some(who) => format!("{who} changed {}", described(&saved, zone)),
            None => format!("Changed {}", described(&saved, zone)),
        },
        json!({
            "handover_id": saved.id,
            "period": saved.period,
            "data_regenerated": regenerated,
            "by": saved.changed_by.as_ref().unwrap_or(&saved.author),
        }),
    );
    Ok(saved)
}

/// The refusal to write over what somebody else has saved, with what they
/// saved, so that both can be read side by side.
fn changed_meanwhile(app: &App, stored: SavedHandover) -> AppResult<AppError> {
    let who = match (&stored.changed_by, stored.author.as_str()) {
        (Some(who), _) => who.clone(),
        (None, "") => "Somebody".to_string(),
        (None, author) => author.to_string(),
    };
    Ok(AppError::conflict(format!(
        "{who} has changed this handover since you opened it"
    ))
    .with_details(json!({"handover": shown(app.store(), stored)?})))
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// A handover in a sentence of the audit trail: whose it is, and which hours
/// it is about, on a clock that is named.
fn described(saved: &SavedHandover, zone: &Zone) -> String {
    let from = match saved.author.as_str() {
        "" => String::new(),
        author => format!(" from {author}"),
    };
    format!(
        "the shift handover{from} for {} to {} ({})",
        zone.datetime(saved.period.since),
        zone.datetime(saved.period.until),
        zone.label()
    )
}

/// Tell every screen, the first page's "nobody has taken over yet" included.
fn announce(app: &App, saved: &SavedHandover) {
    overview::forget(app);
    app.publish("handover.changed", &saved.head());
}

fn record(saved: &SavedHandover) -> AppResult<Record> {
    Ok(Record {
        id: saved.id.clone(),
        sort: saved.period.until,
        facet: String::new(),
        head: serde_json::to_string(&saved.head())?,
        search: saved.search_text(),
        body: serde_json::to_string(saved)?,
        links: Vec::new(),
    })
}

pub fn load(app: &App, id: &str) -> AppResult<SavedHandover> {
    let body = records::body(app.store(), Kind::Handover, id)?
        .ok_or_else(|| AppError::not_found(format!("{WHAT} `{id}`")))?;
    serde_json::from_str(&body).map_err(AppError::from)
}

/// A saved handover as it is answered: with its sheet, which is made of what
/// was stored each time it is read.
fn shown(store: &Store, mut saved: SavedHandover) -> AppResult<Value> {
    if saved.data.is_object() {
        saved.data = with_sheet(store, saved.data, saved.period)?;
    }
    serde_json::to_value(&saved).map_err(AppError::from)
}

pub fn get(app: &App, id: &str) -> AppResult<Value> {
    shown(app.store(), load(app, id)?)
}

#[derive(Debug, Deserialize)]
pub struct TakeOverParams {
    pub id: String,
    /// Who takes over.
    #[serde(default)]
    pub author: String,
}

/// *I have taken over*: the name and the time stay with the handover, and
/// nobody is asked about it any more.
pub fn take_over(app: &App, params: &TakeOverParams) -> AppResult<Value> {
    let by = text::name(&params.author)?;
    if by.is_empty() {
        return Err(AppError::invalid(
            "say who takes over: whoever wrote it wants to know who has it now",
        ));
    }
    enum Outcome {
        Taken,
        /// Pressed twice, or in two windows.
        Already,
        SomebodyElse(String),
    }
    let (saved, outcome) =
        records::update(app.store(), Kind::Handover, &params.id, WHAT, |body| {
            let mut saved: SavedHandover = serde_json::from_str(body)?;
            if let Some(taken) = &saved.taken_over {
                let outcome = if same_name(&taken.by, &by) {
                    Outcome::Already
                } else {
                    Outcome::SomebodyElse(taken.by.clone())
                };
                return Ok((None, (saved, outcome)));
            }
            saved.taken_over = Some(TakenOver {
                by: by.clone(),
                at: now_ms(),
            });
            Ok((Some(record(&saved)?), (saved, Outcome::Taken)))
        })?;
    match outcome {
        Outcome::Already => {}
        Outcome::SomebodyElse(who) => {
            return Err(
                AppError::conflict(format!("{who} has taken this handover over already"))
                    .with_details(json!({"handover": shown(app.store(), saved)?})),
            );
        }
        Outcome::Taken => {
            announce(app, &saved);
            app.audit(
                "handover.take_over",
                None,
                format!(
                    "{by} took over {}",
                    described(&saved, &Zone::resolve(None)?)
                ),
                json!({"handover_id": saved.id, "by": by}),
            );
        }
    }
    shown(app.store(), saved)
}

/// Pressed by mistake: nobody has taken it over.
pub fn give_back(app: &App, id: &str) -> AppResult<Value> {
    let (saved, was) = records::update(app.store(), Kind::Handover, id, WHAT, |body| {
        let mut saved: SavedHandover = serde_json::from_str(body)?;
        let was = saved.taken_over.take();
        let record = match &was {
            Some(_) => Some(record(&saved)?),
            None => None,
        };
        Ok((record, (saved, was)))
    })?;
    if let Some(was) = was {
        announce(app, &saved);
        app.audit(
            "handover.give_back",
            None,
            format!(
                "{} has not taken over {} after all",
                was.by,
                described(&saved, &Zone::resolve(None)?)
            ),
            json!({"handover_id": saved.id, "was_taken_over_by": was.by, "at": was.at}),
        );
    }
    shown(app.store(), saved)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListParams {
    pub query: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

pub fn list(app: &App, params: &ListParams) -> AppResult<Value> {
    let page = records::page(
        app.store(),
        Kind::Handover,
        &Query {
            words: params
                .query
                .as_deref()
                .map(records::words)
                .unwrap_or_default(),
            cursor: params.cursor.clone(),
            limit: params.limit.unwrap_or(50).clamp(1, 500),
            ..Query::default()
        },
    )?;
    let handovers: Vec<HandoverHead> = page
        .heads
        .iter()
        .map(|head| serde_json::from_str(head).map_err(AppError::from))
        .collect::<AppResult<_>>()?;
    Ok(json!({"handovers": handovers, "next_cursor": page.next_cursor}))
}

/// The newest handovers that hold every word, for the global search: the row
/// `handover.list` returns, and where in the notes the words were found.
pub fn search(store: &Store, words: &[String], limit: usize) -> AppResult<Vec<Value>> {
    /// All that is read of a body, which can carry a whole night.
    #[derive(Deserialize)]
    struct Notes {
        #[serde(default)]
        notes: String,
    }
    let page = records::page(
        store,
        Kind::Handover,
        &Query {
            words: words.to_vec(),
            limit,
            ..Query::default()
        },
    )?;
    let mut found = Vec::new();
    for head in &page.heads {
        let head: HandoverHead = serde_json::from_str(head)?;
        let notes = match records::body(store, Kind::Handover, &head.id)? {
            Some(body) => serde_json::from_str::<Notes>(&body)?.notes,
            None => continue,
        };
        let mut row = serde_json::to_value(&head)?;
        row["excerpt"] = json!(text::excerpt(&notes, words, 240));
        found.push(row);
    }
    Ok(found)
}

/// The latest saved handover, when nobody has said yet that they took it
/// over. Only the latest: whoever writes one has read the one before it, or
/// never will.
pub fn waiting(store: &Store) -> AppResult<Option<HandoverHead>> {
    let page = records::page(
        store,
        Kind::Handover,
        &Query {
            limit: 1,
            ..Query::default()
        },
    )?;
    let Some(head) = page.heads.first() else {
        return Ok(None);
    };
    let head: HandoverHead = serde_json::from_str(head)?;
    Ok(head.waiting.then_some(head))
}

pub fn delete(app: &App, id: &str) -> AppResult<Value> {
    let saved = load(app, id)?;
    let removed = records::delete(app.store(), Kind::Handover, id)?;
    overview::forget(app);
    app.publish("handover.changed", &json!({"id": id, "deleted": true}));
    app.audit(
        "handover.delete",
        None,
        format!("Deleted {}", described(&saved, &Zone::resolve(None)?)),
        // Not `by`: nobody was asked who deletes it, and the trail must not
        // answer with the one whose words are gone.
        json!({"handover_id": id, "period": saved.period, "written_by": saved.author}),
    );
    Ok(json!({"deleted": removed}))
}

// ------------------------------------------------------------------- export

#[derive(Debug, Deserialize)]
pub struct ExportParams {
    /// A saved handover, or `since`/`until` to export one without saving it.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub since: Option<i64>,
    #[serde(default)]
    pub until: Option<i64>,
    #[serde(default = "markdown")]
    pub format: Format,
    /// The reader's clock. The document names it.
    #[serde(default)]
    pub utc_offset_minutes: Option<i32>,
    /// For one that is not saved: its words and its writer.
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
}

fn markdown() -> Format {
    Format::Markdown
}

pub async fn export(app: &App, params: &ExportParams) -> AppResult<Value> {
    if let Some(notes) = &params.notes {
        text::prose("a handover's notes", notes)?;
    }
    let zone = Zone::resolve(params.utc_offset_minutes)?;
    let handover = match &params.id {
        Some(id) => load(app, id)?,
        None => {
            let since = params.since.ok_or_else(|| {
                AppError::invalid("say which handover to export: an `id`, or `since` and `until`")
            })?;
            let period = period_of(since, params.until)?;
            let before = Before::find(app.store(), period, i64::MAX, None)?;
            SavedHandover {
                period,
                data: gather(app, period, &before).await?,
                notes: params.notes.clone().unwrap_or_default(),
                author: text::name(params.author.as_deref().unwrap_or_default())?,
                ..SavedHandover::default()
            }
        }
    };
    let now = now_ms();
    let sheet = sheet_of(app.store(), &handover.data, handover.period)?;
    let document = document(&handover, &sheet, &zone, now);
    Ok(json!({
        "title": document.title,
        "format": params.format.as_str(),
        "filename": format!(
            "handover-{}.{}",
            zone.stamp(handover.period.until),
            params.format.extension()
        ),
        "content": document.render(params.format),
        "rows": document.rows(),
        "generated_at": now,
    }))
}

/// The handover on paper: whose it is, their words, and the same lines the
/// page shows, on the reader's clock.
pub fn document(handover: &SavedHandover, sheet: &Sheet, zone: &Zone, now: i64) -> Document {
    let is_saved = !handover.id.is_empty();
    let mut document = Document::new("Shift handover").on_one_sheet();
    document.fact(
        "Shift",
        render::period_fact(zone, handover.period.since, handover.period.until),
    );
    let mut written = match handover.author.as_str() {
        "" => "nobody signed it".to_string(),
        author => author.to_string(),
    };
    if is_saved {
        written.push_str(&format!(", saved {}", zone.datetime(handover.created_at)));
        if handover.updated_at > handover.created_at {
            written.push_str(&format!(
                ", changed {}{}",
                zone.datetime(handover.updated_at),
                match &handover.changed_by {
                    Some(who) => format!(" by {who}"),
                    None => String::new(),
                }
            ));
        }
    } else {
        written.push_str(", not saved yet");
    }
    document.fact("Written by", written);
    if is_saved {
        document.fact(
            "Taken over by",
            match &handover.taken_over {
                Some(taken) => format!("{}, {}", taken.by, zone.datetime(taken.at)),
                None => "nobody yet".to_string(),
            },
        );
    }
    document.fact("Times shown in", zone.label());
    document.fact("Printed", render::generated_fact(zone, now));

    document.section(Section::text(
        "For the next shift",
        // A person writes a list with line breaks, and reads it as one.
        handover
            .notes
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect(),
    ));
    sheet.print(&mut document, zone);
    document.record = Some(handover.data.clone());
    document
}

pub fn register(builder: &mut AppBuilder) {
    let router = &mut builder.router;
    router.add(
        "handover.generate",
        |app: App, params: GenerateParams| async move { generate(&app, &params).await },
    );
    router.add("handover.save", |app: App, params: SaveParams| async move {
        save(&app, params).await
    });
    router.add("handover.list", |app: App, params: ListParams| async move {
        list(&app, &params)
    });
    router.add("handover.get", |app: App, params: ByIdParams| async move {
        get(&app, &params.id)
    });
    router.add(
        "handover.take_over",
        |app: App, params: TakeOverParams| async move { take_over(&app, &params) },
    );
    router.add(
        "handover.give_back",
        |app: App, params: ByIdParams| async move { give_back(&app, &params.id) },
    );
    router.add(
        "handover.delete",
        |app: App, params: ByIdParams| async move { delete(&app, &params.id) },
    );
    router.add(
        "handover.export",
        |app: App, params: ExportParams| async move { export(&app, &params).await },
    );
}

#[derive(Debug, Deserialize)]
pub struct ByIdParams {
    pub id: String,
}
