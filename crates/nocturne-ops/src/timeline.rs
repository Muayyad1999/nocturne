//! Gathering an incident's timeline from what really happened.
//!
//! Nothing in here writes a sentence of its own about the network. Every
//! entry is one record read from one place — an alert from the monitor, a
//! change from the change pipeline, a configuration version from the core's
//! snapshot table, a line of the audit trail — and carries a
//! [`Provenance`](crate::model::Provenance) saying which record and which of
//! its fields it came from, so the timeline can be checked rather than
//! believed.
//!
//! Two rules decide the shape of this module:
//!
//! * **Nothing is invented.** A fact with no timestamp in its source is not
//!   placed at a guessed time; it is left out, and the source's own field
//!   names are quoted in the entry's `evidence`.
//! * **Nothing is lost quietly.** A source that could not be read becomes an
//!   entry of kind `gap` at the time of the attempt, saying what is therefore
//!   possibly missing. Gaps are identified by source and reason, so a source
//!   that keeps failing leaves one mark, not one per attempt.

use std::collections::{BTreeMap, HashSet};

use nocturne_app::App;
use nocturne_app::store::{LogEntry, LogQuery};
use serde_json::json;

use crate::configs::{self, ConfigChange};
use crate::coverage::{self, MadeBy};
use crate::model::{Entry, EntryKind, Incident, Provenance};
use crate::propose;
use crate::refs::{DeviceRef, Devices, Period, Ref};
use crate::shiftlog;
use crate::sources::{self, Alert, ChangeDetail, Gap, Unavailable};
use crate::trail;

/// What one pass over the sources produced.
#[derive(Debug, Default)]
pub struct Gathered {
    /// Entries for things that happened.
    pub entries: Vec<Entry>,
    /// Entries of kind `gap`, one per source that could not be read.
    pub gaps: Vec<Entry>,
    /// What the linked alerts and changes are called, by `alert:<id>` and
    /// `change:<id>`.
    pub titles: BTreeMap<String, String>,
}

impl Gathered {
    fn gap(&mut self, source: &str, what: &str, gap: &Gap, at: i64) {
        self.gaps.push(Entry {
            id: format!("gap:{source}:{}", gap.reason.as_str()),
            ts: at,
            kind: EntryKind::Gap,
            text: format!(
                "{what} could not be read, so this timeline may be missing entries: {}",
                gap.message
            ),
            reference: None,
            author: String::new(),
            source: Provenance::read(source, gap.message.clone(), at),
        });
    }

    /// Everything, gaps included, which is what goes onto a timeline.
    pub fn all(self) -> Vec<Entry> {
        let mut all = self.entries;
        all.extend(self.gaps);
        all
    }
}

/// Read everything the incident points at and turn it into timeline entries.
///
/// `now` is the moment of the read: gap entries and every entry's
/// `gathered_at` are stamped with it.
pub async fn gather(app: &App, incident: &Incident, devices: &Devices, now: i64) -> Gathered {
    let mut out = Gathered::default();
    alerts_of(app, incident, devices, now, &mut out).await;
    changes_of(app, incident, devices, now, &mut out).await;
    configs_of(app, incident, devices, now, &mut out);
    audit_of(app, incident, devices, now, &mut out);
    log_of(app, incident, now, &mut out);
    out
}

/// The ids of the lines that are on the timeline only because of these
/// devices: their configurations and what the trail has filed under them. A
/// device that was added by mistake takes them with it. What people wrote
/// stays.
pub fn brought_by(app: &App, incident: &Incident, device_ids: &[String]) -> HashSet<String> {
    let only = Incident {
        device_ids: device_ids.to_vec(),
        ..incident.clone()
    };
    let mut out = Gathered::default();
    configs_of(app, &only, &Devices::empty(), 0, &mut out);
    audit_of(app, &only, &Devices::empty(), 0, &mut out);
    out.entries.into_iter().map(|entry| entry.id).collect()
}

// ------------------------------------------------------------------- alerts

/// Somebody took an alert, or ended it by hand, as the trail has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Act {
    /// The audit entry.
    pub id: i64,
    pub at: i64,
    pub by: String,
    pub note: String,
}

/// How far the time on a record and the time of its audit entry may lie
/// apart and still be the same act: the trail is written right after it.
const SAME_ACT_MS: i64 = 5_000;

fn same_act(a: i64, b: i64) -> bool {
    (a - b).abs() <= SAME_ACT_MS
}

/// Every act of one kind on one of these alerts since `since`, by alert and
/// oldest first. The alert keeps only the last note; the trail has each.
fn acts_on(
    app: &App,
    action: &str,
    since: i64,
    now: i64,
) -> nocturne_app::AppResult<Vec<(String, Act)>> {
    let period = Period {
        since,
        until: now.saturating_add(SAME_ACT_MS),
    };
    let mut acts: Vec<(String, Act)> = trail::entries(app.store(), action, Some(period))?
        .iter()
        .filter_map(|entry| {
            let field = |name: &str| Some(entry.body.as_ref()?.get(name)?.as_str()?.trim());
            Some((
                field("alert_id")?.to_string(),
                Act {
                    id: entry.id,
                    at: entry.ts,
                    by: field("author").unwrap_or_default().to_string(),
                    note: field("note").unwrap_or_default().to_string(),
                },
            ))
        })
        .collect();
    acts.sort_by_key(|(_, act)| (act.at, act.id));
    Ok(acts)
}

/// The entries one alert contributes: it fired, somebody took it, it
/// resolved. Only the times the alert and the trail carry; each act is one
/// entry, with what was written at it.
pub fn alert_entries(
    alert: &Alert,
    taken: &[Act],
    ended_by_hand: &[Act],
    devices: &Devices,
    now: i64,
) -> Vec<Entry> {
    // The inventory's name is the current one; the alert's own is what it
    // recorded at the time, and is used when the device is gone. A title that
    // says it already does not need it twice.
    let on = alert
        .device_id
        .as_deref()
        .and_then(|id| devices.get(id).map(|row| row.device.name.clone()))
        .or_else(|| alert.device.clone())
        .or_else(|| alert.device_id.clone())
        .filter(|name| !alert.title.contains(name.as_str()))
        .map(|name| format!(" on {name}"))
        .unwrap_or_default();
    let rule = alert
        .rule_name
        .as_deref()
        .map(|rule| format!(" [rule: {rule}]"))
        .unwrap_or_default();
    let said = |note: &str| match note.trim() {
        "" => String::new(),
        note => format!(": {note}"),
    };
    let reference = Some(Ref::new("alert", alert.id.clone()));
    let mut entries = vec![Entry {
        id: format!("alert:{}:fired", alert.id),
        ts: alert.started_at,
        kind: EntryKind::Alert,
        text: format!(
            "{} alert fired: {}{on}{rule}",
            alert.severity.as_str(),
            alert.title
        ),
        reference: reference.clone(),
        author: "nocturne".into(),
        source: Provenance::read(
            "alerts.get",
            format!("alert `{}`: started_at, severity, title", alert.id),
            now,
        ),
    }];
    for act in taken {
        entries.push(Entry {
            id: format!("alert:{}:taken:{}", alert.id, act.id),
            ts: act.at,
            kind: EntryKind::Alert,
            text: format!("Alert taken: {}{on}{}", alert.title, said(&act.note)),
            reference: reference.clone(),
            author: act.by.clone(),
            source: Provenance::read(
                "store.logs",
                format!(
                    "audit entry {} (`alert.ack`) of alert `{}`",
                    act.id, alert.id
                ),
                now,
            ),
        });
    }
    // The trail is cleared after a while, and an alert can come with its own
    // history from elsewhere: then the alert's own words are what there is.
    if let Some(at) = alert
        .acked_at
        .filter(|at| !taken.iter().any(|act| same_act(act.at, *at)))
    {
        entries.push(Entry {
            id: format!("alert:{}:acknowledged", alert.id),
            ts: at,
            kind: EntryKind::Alert,
            text: format!(
                "Alert taken: {}{on}{}",
                alert.title,
                said(alert.ack_note.as_deref().unwrap_or_default())
            ),
            reference: reference.clone(),
            author: alert.acked_by.clone().unwrap_or_default(),
            source: Provenance::read(
                "alerts.get",
                format!("alert `{}`: acked_at, ack_note", alert.id),
                now,
            ),
        });
    }
    if let Some(at) = alert.resolved_at {
        let by_hand = ended_by_hand.iter().find(|act| same_act(act.at, at));
        entries.push(Entry {
            id: format!("alert:{}:resolved", alert.id),
            ts: at,
            kind: EntryKind::Alert,
            text: match by_hand {
                Some(act) => format!(
                    "Alert ended by hand: {}{on}{}",
                    alert.title,
                    said(&act.note)
                ),
                None => format!("Alert resolved: {}{on}", alert.title),
            },
            reference,
            author: by_hand.map_or_else(|| "nocturne".into(), |act| act.by.clone()),
            source: Provenance::read(
                "alerts.get",
                match by_hand {
                    Some(act) => format!(
                        "alert `{}`: resolved_at; audit entry {} (`alert.resolve`)",
                        alert.id, act.id
                    ),
                    None => format!("alert `{}`: resolved_at", alert.id),
                },
                now,
            ),
        });
    }
    entries
}

/// Take off what is on the timeline twice: the trail's line about something
/// the record tells itself. Returns how many there were.
///
/// Versions before this one gathered both, and [`gather`] still does for
/// what it cannot know beforehand, so this is done wherever an incident is
/// read and wherever something is added to it.
pub fn tell_once(incident: &mut Incident) -> usize {
    let ids: HashSet<&str> = incident
        .timeline
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    let alert_told = |id: &str, what: &str, at: i64| {
        let start = format!("alert:{id}:{what}");
        incident
            .timeline
            .iter()
            .any(|entry| entry.id.starts_with(&start) && same_act(entry.ts, at))
    };
    let change_told = |id: &str, ends: &[&str]| {
        let start = format!("change:{id}:");
        ids.iter().any(|known| {
            known
                .strip_prefix(&start)
                .is_some_and(|rest| ends.iter().any(|end| rest.ends_with(end)))
        })
    };
    let twice = |entry: &Entry| -> bool {
        // Read from the alert before its line in the trail was.
        if let Some(alert) = entry
            .id
            .strip_prefix("alert:")
            .and_then(|rest| rest.strip_suffix(":acknowledged"))
        {
            return alert_told(alert, "taken:", entry.ts);
        }
        let Some(action) = audit_action(entry) else {
            return false;
        };
        if action.starts_with("ops.log.") {
            return true;
        }
        let Some(reference) = &entry.reference else {
            return false;
        };
        let id = reference.id.as_str();
        match (reference.kind.as_str(), action) {
            ("alert", "alert.ack") => {
                alert_told(id, "taken:", entry.ts) || alert_told(id, "acknowledged", entry.ts)
            }
            ("alert", "alert.resolve" | "alert.clear") => alert_told(id, "resolved", entry.ts),
            ("change", "changes.create") => change_told(id, &["created"]),
            ("change", "changes.approve") => change_told(id, &["approved"]),
            ("change", "changes.apply") => {
                change_told(id, &[":started", ":applied", ":failed", ":rolled_back"])
            }
            ("change", "changes.rollback") => {
                change_told(id, &[":rolled_back", ":rollback_failed"])
            }
            ("evidence", action) if action.starts_with("evidence.") => {
                ids.contains(format!("evidence:{id}").as_str())
            }
            _ => false,
        }
    };
    let twice: HashSet<String> = incident
        .timeline
        .iter()
        .filter(|entry| twice(entry))
        .map(|entry| entry.id.clone())
        .collect();
    incident.timeline.retain(|entry| !twice.contains(&entry.id));
    twice.len()
}

async fn alerts_of(
    app: &App,
    incident: &Incident,
    devices: &Devices,
    now: i64,
    out: &mut Gathered,
) {
    let mut alerts: Vec<Alert> = Vec::new();
    for id in &incident.alert_ids {
        match sources::alert(app, id).await {
            Ok(Some(alert)) => alerts.push(alert),
            // The alert is linked but the monitor no longer has it. That is a
            // hole in the evidence and is said so, at the time of the read.
            Ok(None) => out.gaps.push(Entry {
                id: format!("gap:alert:{id}"),
                ts: now,
                kind: EntryKind::Gap,
                text: format!(
                    "{} is linked to this incident but the alert store no longer has it, so when it fired and resolved cannot be shown.",
                    named(incident, "alert", id)
                ),
                reference: Some(Ref::new("alert", id.clone())),
                author: String::new(),
                source: Provenance::read("alerts.get", format!("alert `{id}`: not found"), now),
            }),
            Err(gap) => {
                out.gap("alerts.get", "The alert store", &gap, now);
                // One unreadable feed is one gap, not one per alert.
                break;
            }
        }
    }
    let Some(since) = alerts.iter().map(|alert| alert.started_at).min() else {
        return;
    };
    let mut acts = |action: &str| match acts_on(app, action, since, now) {
        Ok(acts) => acts,
        Err(err) => {
            out.gap(
                "store.logs",
                "The audit trail",
                &Gap::failed(err.message),
                now,
            );
            Vec::new()
        }
    };
    let (taken, ended) = (acts("alert.ack"), acts("alert.resolve"));
    let of = |acts: &[(String, Act)], alert: &Alert| -> Vec<Act> {
        acts.iter()
            .filter(|(id, _)| *id == alert.id)
            .map(|(_, act)| act.clone())
            .collect()
    };
    for alert in &alerts {
        out.titles
            .insert(format!("alert:{}", alert.id), alert.title.clone());
        out.entries.extend(alert_entries(
            alert,
            &of(&taken, alert),
            &of(&ended, alert),
            devices,
            now,
        ));
    }
}

/// A linked record as a sentence begins with it: its name when it was ever
/// read, and never its id.
fn named(incident: &Incident, kind: &str, id: &str) -> String {
    match (incident.titles.get(&format!("{kind}:{id}")), kind) {
        (Some(title), _) => format!("The {kind} “{title}”"),
        (None, "alert") => "An alert".to_string(),
        (None, _) => format!("A {kind}"),
    }
}

// ------------------------------------------------------------------ changes

/// The entries one change contributes, from the times the change pipeline
/// stamped itself. A target with no result has not run and gets no entry.
pub fn change_entries(change: &ChangeDetail, devices: &Devices, now: i64) -> Vec<Entry> {
    let reference = Some(Ref::new("change", change.id.clone()));
    let origin = change
        .origin
        .as_deref()
        .map(|origin| format!(" (origin {origin})"))
        .unwrap_or_default();
    let ticket = change
        .ticket
        .as_deref()
        .filter(|ticket| !ticket.is_empty())
        .map(|ticket| format!(" [{ticket}]"))
        .unwrap_or_default();
    let evidence = |field: &str| format!("change `{}`: {field}", change.id);
    let mut entries = vec![Entry {
        id: format!("change:{}:created", change.id),
        ts: change.created_at,
        kind: EntryKind::Change,
        text: format!("Change created: {}{origin}{ticket}", change.title),
        reference: reference.clone(),
        author: change.created_by.clone().unwrap_or_default(),
        source: Provenance::read("changes.get", evidence("created_at"), now),
    }];
    if let Some(approval) = &change.approval
        && let Some(at) = approval.at.filter(|at| *at > 0)
    {
        entries.push(Entry {
            id: format!("change:{}:approved", change.id),
            ts: at,
            kind: EntryKind::Change,
            text: format!("Change approved: {}", change.title),
            reference: reference.clone(),
            author: approval.by.clone().unwrap_or_default(),
            source: Provenance::read("changes.get", evidence("approval.at"), now),
        });
    }
    let mut touched = false;
    for target in &change.targets {
        let Some(result) = &target.result else {
            continue;
        };
        if !result.touched_device() {
            continue;
        }
        let name = devices.name(&target.device_id);
        if let Some(at) = result.started() {
            touched = true;
            entries.push(Entry {
                id: format!("change:{}:{}:started", change.id, target.device_id),
                ts: at,
                kind: EntryKind::Change,
                text: format!("Started applying `{}` on {name}", change.title),
                reference: reference.clone(),
                author: change.created_by.clone().unwrap_or_default(),
                source: Provenance::read(
                    "changes.get",
                    evidence(&format!("targets[{}].result.started_at", target.device_id)),
                    now,
                ),
            });
        }
        if let Some(at) = result.finished() {
            touched = true;
            let what = match result.state.as_str() {
                "applied" => format!("Applied `{}` on {name}", change.title),
                "rolled_back" => format!("Rolled back `{}` on {name}", change.title),
                "rollback_failed" => format!(
                    "Rollback of `{}` FAILED on {name}: {}",
                    change.title,
                    result.error.as_deref().unwrap_or("no reason recorded")
                ),
                "guard_fired" => format!(
                    "`{}` was left to the dead-man switch of {name}, which takes it back",
                    change.title
                ),
                "failed" => format!(
                    "Applying `{}` failed on {name}: {}",
                    change.title,
                    result.error.as_deref().unwrap_or("no reason recorded")
                ),
                other => format!("`{}` finished on {name} as {other}", change.title),
            };
            entries.push(Entry {
                id: format!("change:{}:{}:{}", change.id, target.device_id, result.state),
                ts: at,
                kind: EntryKind::Change,
                text: what,
                reference: reference.clone(),
                author: change.created_by.clone().unwrap_or_default(),
                source: Provenance::read(
                    "changes.get",
                    evidence(&format!(
                        "targets[{}].result.{{state, finished_at}}",
                        target.device_id
                    )),
                    now,
                ),
            });
        }
    }
    // A change that reached a device but whose targets carry no times still
    // moved; its own `updated_at` is the only time there is, and the entry
    // says that is where it comes from.
    if !touched && change.state != "draft" && change.state != "planned" {
        entries.push(Entry {
            id: format!("change:{}:state:{}", change.id, change.state),
            ts: change.updated_at,
            kind: EntryKind::Change,
            text: format!("Change `{}` is {}", change.title, change.state),
            reference,
            author: change.created_by.clone().unwrap_or_default(),
            source: Provenance::read(
                "changes.get",
                evidence("state, updated_at (no per-device times recorded)"),
                now,
            ),
        });
    }
    entries
}

async fn changes_of(
    app: &App,
    incident: &Incident,
    devices: &Devices,
    now: i64,
    out: &mut Gathered,
) {
    for id in &incident.change_ids {
        match sources::change(app, id).await {
            Ok(Some(change)) => {
                out.titles
                    .insert(format!("change:{}", change.id), change.title.clone());
                out.entries.extend(change_entries(&change, devices, now));
            }
            Ok(None) => out.gaps.push(Entry {
                id: format!("gap:change:{id}"),
                ts: now,
                kind: EntryKind::Gap,
                text: format!(
                    "{} is linked to this incident but the change pipeline no longer has it, so what it did and when cannot be shown.",
                    named(incident, "change", id)
                ),
                reference: Some(Ref::new("change", id.clone())),
                author: String::new(),
                source: Provenance::read("changes.get", format!("change `{id}`: not found"), now),
            }),
            Err(gap) => {
                out.gap("changes.get", "The change pipeline", &gap, now);
                break;
            }
        }
    }
}

// ------------------------------------------------------------------ configs

/// The entry a configuration version contributes.
pub fn config_entry(change: &ConfigChange, devices: &Devices, now: i64) -> Entry {
    Entry {
        id: format!("config:{}:{}", change.device_id, change.version_id),
        ts: change.at,
        kind: EntryKind::Log,
        // The first snapshot of a device is a baseline, not a change, and
        // must not be reported as one.
        text: if change.first {
            format!(
                "Running configuration of {} recorded for the first time: {} lines ({})",
                devices.name(&change.device_id),
                change.lines,
                change.source
            )
        } else {
            format!(
                "Running configuration of {} changed: {}",
                devices.name(&change.device_id),
                change.describe()
            )
        },
        reference: Some(Ref::new("config_version", change.version_id.to_string())),
        author: String::new(),
        source: Provenance::read(
            "store.configs",
            format!(
                "configuration version {} of device `{}`: taken_at, source, note{}",
                change.version_id,
                change.device_id,
                match change.previous_version_id {
                    Some(previous) => format!("; line counts diffed against version {previous}"),
                    None => String::new(),
                }
            ),
            now,
        ),
    }
}

fn configs_of(app: &App, incident: &Incident, devices: &Devices, now: i64, out: &mut Gathered) {
    let window = incident.window(now);
    match configs::changes_in(app.store(), &incident.device_ids, window) {
        Ok((changes, truncated)) => {
            out.entries
                .extend(changes.iter().map(|change| config_entry(change, devices, now)));
            for device_id in truncated {
                out.gaps.push(Entry {
                    id: format!("gap:configs:{device_id}"),
                    ts: now,
                    kind: EntryKind::Gap,
                    text: format!(
                        "{} has more than {} stored configuration versions in this window; only the newest {} are on the timeline.",
                        devices.name(&device_id),
                        configs::MAX_PER_DEVICE,
                        configs::MAX_PER_DEVICE
                    ),
                    reference: None,
                    author: String::new(),
                    source: Provenance::read(
                        "store.configs",
                        format!("device `{device_id}`: versions truncated"),
                        now,
                    ),
                });
            }
        }
        Err(err) => out.gaps.push(Entry {
            id: "gap:configs:failed".into(),
            ts: now,
            kind: EntryKind::Gap,
            text: format!(
                "The stored configurations could not be read, so configuration changes may be missing from this timeline: {}",
                err.message
            ),
            reference: None,
            author: String::new(),
            source: Provenance::read("store.configs", err.message.clone(), now),
        }),
    }
}

// ---------------------------------------------------------------- shift log

/// What people wrote down about its devices and alerts while it was going
/// on, before anybody had opened an incident to write it into.
fn log_of(app: &App, incident: &Incident, now: i64, out: &mut Gathered) {
    match shiftlog::entries_for(app.store(), incident, now) {
        Ok(entries) => out.entries.extend(entries),
        Err(err) => out.gap("ops.log", "The shift log", &Gap::failed(err.message), now),
    }
}

// -------------------------------------------------------------------- audit

/// Audit entries made against a device by hand are commands; everything else
/// is a record of something Nocturne did.
fn audit_kind(action: &str) -> EntryKind {
    if action.starts_with("terminal.") || action == "devices.exec" || action.ends_with(".exec") {
        EntryKind::Command
    } else {
        EntryKind::Log
    }
}

/// How many audit entries one device may contribute to one timeline.
const AUDIT_PER_DEVICE: u32 = 200;

/// Where an audit entry came from, as its timeline entry records it.
fn audit_evidence(entry: &LogEntry) -> String {
    format!("audit entry {} (`{}`)", entry.id, entry.source)
}

/// The action of the audit entry a timeline entry was read from, read back
/// out of what [`audit_evidence`] wrote; `None` for any other entry.
fn audit_action(entry: &Entry) -> Option<&str> {
    if !entry.id.starts_with("audit:") || entry.source.from != "store.logs" {
        return None;
    }
    let (_, action) = entry
        .source
        .evidence
        .strip_prefix("audit entry ")?
        .split_once(" (`")?;
    action.strip_suffix("`)")
}

/// Whether a timeline entry is a line of the ISP ledger's audit trail.
/// Versions before this one gathered them like any other entry filed under
/// one of the incident's devices, and stored them on its timeline.
pub fn from_ledger(entry: &Entry) -> bool {
    audit_action(entry).is_some_and(crate::audit::is_ledger)
}

/// Whether an audit entry is this incident's own paperwork.
fn about_this_incident(entry: &LogEntry, incident_id: &str) -> bool {
    entry
        .body
        .as_ref()
        .and_then(|detail| detail.get("incident_id"))
        .and_then(|id| id.as_str())
        == Some(incident_id)
}

fn audit_entry(entry: &LogEntry, devices: &Devices, now: i64) -> Entry {
    let on = entry
        .device_id
        .as_deref()
        .map(|id| format!(" ({})", devices.name(id)))
        .unwrap_or_default();
    Entry {
        id: format!("audit:{}", entry.id),
        ts: entry.ts,
        kind: audit_kind(&entry.source),
        text: format!("{}{on}", entry.message),
        // Only what the entry's own detail names, and the first of those.
        reference: crate::audit::refs_of(entry).into_iter().next(),
        // `App::audit` records no actor, so there is nobody to name here.
        author: String::new(),
        source: Provenance::read("store.logs", audit_evidence(entry), now),
    }
}

/// The audit entries filed under the incident's devices in its window. The
/// ISP ledger's are not among them: a customer's account and its invoices
/// are not part of a network incident's history, and what the ledger wrote
/// before it named customers by id carries their names and the reasons
/// somebody typed.
fn audit_of(app: &App, incident: &Incident, devices: &Devices, now: i64, out: &mut Gathered) {
    let window = incident.window(now);
    for device_id in &incident.device_ids {
        let query = LogQuery {
            stream: Some("audit".into()),
            device_id: Some(device_id.clone()),
            since: Some(window.since),
            until: Some(window.until),
            ..LogQuery::default()
        };
        match crate::audit::network_entries(app.store(), &query, AUDIT_PER_DEVICE) {
            Ok((entries, cut)) => {
                let kept = entries.len();
                out.entries.extend(
                    entries
                        .iter()
                        // This incident's own audit entries say the same
                        // things as its `status` entries, from one step
                        // further away. Another incident's belong here.
                        .filter(|entry| !about_this_incident(entry, &incident.id))
                        .map(|entry| audit_entry(entry, devices, now)),
                );
                if cut {
                    out.gaps.push(Entry {
                        id: format!("gap:audit:{device_id}"),
                        ts: now,
                        kind: EntryKind::Gap,
                        text: if kept as u32 == AUDIT_PER_DEVICE {
                            format!(
                                "More than {AUDIT_PER_DEVICE} audit entries were recorded against {} in this window; only the newest {AUDIT_PER_DEVICE} are on the timeline.",
                                devices.name(device_id)
                            )
                        } else {
                            format!(
                                "The audit trail of {} in this window is longer than one read goes through; only the newest {kept} of its entries are on the timeline.",
                                devices.name(device_id)
                            )
                        },
                        reference: None,
                        author: String::new(),
                        source: Provenance::read(
                            "store.logs",
                            format!("audit entries of `{device_id}`: truncated"),
                            now,
                        ),
                    });
                }
            }
            Err(err) => {
                out.gaps.push(Entry {
                    id: "gap:audit:failed".into(),
                    ts: now,
                    kind: EntryKind::Gap,
                    text: format!(
                        "The audit trail could not be read, so what people did may be missing from this timeline: {}",
                        err.message
                    ),
                    reference: None,
                    author: String::new(),
                    source: Provenance::read("store.logs", err.message.clone(), now),
                });
                break;
            }
        }
    }
}

// ------------------------------------------------------- operator's own words

/// A note somebody wrote on the incident.
pub fn note_entry(id: &str, text: &str, author: &str, ts: i64, now: i64) -> Entry {
    Entry {
        id: format!("note:{id}"),
        ts,
        kind: EntryKind::Note,
        text: text.to_string(),
        reference: None,
        author: author.to_string(),
        source: Provenance::operator("written on the incident through `incidents.note`", now),
    }
}

/// The incident itself moved: `at` is when it did, `now` when somebody wrote
/// that down.
pub fn status_entry(id: &str, text: &str, author: &str, at: i64, now: i64) -> Entry {
    Entry {
        id: format!("status:{id}"),
        ts: at,
        kind: EntryKind::Status,
        text: text.to_string(),
        reference: None,
        author: author.to_string(),
        source: Provenance::operator("recorded by the operations record itself", now),
    }
}

// ------------------------------------------------------------- suggest links

/// Something inside the incident's window that is not linked to it yet.
#[derive(Debug, Default, serde::Serialize)]
pub struct Suggestions {
    pub window: Period,
    pub alerts: Vec<crate::refs::AlertRef>,
    pub changes: Vec<crate::refs::ChangeRef>,
    pub config_changes: Vec<SuggestedConfig>,
    /// What stopped answering together with one of its devices and is not on
    /// it.
    pub devices: Vec<DeviceRef>,
    pub unavailable: Vec<Unavailable>,
}

#[derive(Debug, serde::Serialize)]
pub struct SuggestedConfig {
    #[serde(flatten)]
    pub change: ConfigChange,
    pub device: String,
    /// How long before the incident started this happened. Absent when it
    /// happened after the start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_start_ms: Option<i64>,
    /// The change that wrote this version, so somebody meant it. Without one
    /// this is the interesting case, unless `why` says it is not known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made_by: Option<MadeBy>,
    pub explained_by_change: bool,
    /// Why it could not be settled whose doing it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Whom the device's own log names for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
}

/// Alerts, changes and configuration movement on the incident's devices
/// inside its window (extended `lead_ms` backwards) that are not linked yet.
pub async fn suggest(
    app: &App,
    incident: &Incident,
    devices: &Devices,
    now: i64,
    lead_ms: i64,
) -> Suggestions {
    let incident_window = incident.window(now);
    let window = Period {
        since: incident_window.since - lead_ms,
        until: incident_window.until,
    };
    let mut out = Suggestions {
        window,
        ..Suggestions::default()
    };
    let on_device = |id: &Option<String>| match id {
        Some(id) => incident.device_ids.contains(id),
        // An alert with no device is only relevant to an incident that has
        // no devices either.
        None => incident.device_ids.is_empty(),
    };

    match sources::alerts(app, json!({"since": window.since, "limit": 500})).await {
        Ok(alerts) => {
            out.alerts = alerts
                .iter()
                .filter(|alert| !incident.alert_ids.contains(&alert.id))
                .filter(|alert| on_device(&alert.device_id))
                .filter(|alert| alert.active_in(window.since, window.until))
                .map(|alert| crate::refs::AlertRef::new(alert, devices))
                .collect();
            out.alerts.sort_by_key(|alert| alert.started_at);
        }
        Err(gap) => out.unavailable.push(gap.for_section("alerts")),
    }

    let listed = sources::all_changes(app).await;
    match &listed {
        Ok((changes, _)) => {
            for change in changes {
                let touches = match change.devices() {
                    Some(ids) => ids.iter().any(|id| incident.device_ids.contains(id)),
                    // A change list that does not say which devices a change
                    // touched cannot be matched to the incident's devices;
                    // offering it anyway would be a guess.
                    None => false,
                };
                let in_window = window.contains(change.created_at)
                    || window.contains(change.updated_at)
                    // A change that started before the window and is still
                    // going on inside it counts too.
                    || (change.created_at < window.since && change.updated_at >= window.until);
                if touches && in_window && !incident.change_ids.contains(&change.id) {
                    out.changes.push(crate::refs::ChangeRef::from(change));
                }
            }
            out.changes.sort_by_key(|change| change.updated_at);
            out.changes.dedup_by(|a, b| a.id == b.id);
        }
        Err(gap) => out.unavailable.push(gap.clone().for_section("changes")),
    }

    match configs::changes_in(app.store(), &incident.device_ids, window) {
        Ok((moved, _truncated)) => {
            let known = coverage::Changes {
                cut: listed.as_ref().is_ok_and(|(_, cut)| *cut),
                listed: match &listed {
                    Ok((changes, _)) => Ok(changes),
                    Err(gap) => Err(gap),
                },
            };
            out.config_changes = coverage::judge(app, moved, window, &known)
                .await
                .into_iter()
                .filter(|judged| !judged.change.first)
                .map(|judged| SuggestedConfig {
                    device: devices.name(&judged.change.device_id),
                    before_start_ms: (judged.change.at < incident_window.since)
                        .then(|| incident_window.since - judged.change.at),
                    explained_by_change: judged.made_by().is_some(),
                    made_by: judged.made_by().cloned(),
                    why: judged.why().map(str::to_string),
                    who: judged.who,
                    change: judged.change,
                })
                .collect();
        }
        Err(err) => out.unavailable.push(Unavailable {
            section: "config_changes".into(),
            reason: sources::Reason::Failed,
            message: err.message,
        }),
    }
    match propose::together(app, devices, &incident.device_ids, incident.started_at).await {
        Ok(together) => out.devices = together,
        Err(err) => out
            .unavailable
            .push(Gap::failed(err.message).for_section("devices")),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Severity;
    use pretty_assertions::assert_eq;

    fn devices() -> Devices {
        Devices::empty()
    }

    fn alert(id: &str) -> Alert {
        Alert {
            id: id.into(),
            severity: Severity::Critical,
            title: "SW1 is down".into(),
            started_at: 1_000,
            acked_at: Some(2_000),
            resolved_at: Some(5_000),
            ack_note: None,
            acked_by: None,
            snoozed_until: None,
            state: Some("resolved".into()),
            device_id: Some("d1".into()),
            device: Some("SW1".into()),
            rule_id: Some("r1".into()),
            rule_name: Some("Device down".into()),
            lab: Some(false),
        }
    }

    #[test]
    fn an_alert_contributes_one_entry_per_time_it_carries() {
        let entries = alert_entries(&alert("a1"), &[], &[], &devices(), 9_000);
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.id.as_str(), entry.ts))
                .collect::<Vec<_>>(),
            [
                ("alert:a1:fired", 1_000),
                ("alert:a1:acknowledged", 2_000),
                ("alert:a1:resolved", 5_000)
            ]
        );
        assert!(
            entries[0]
                .text
                .contains("critical alert fired: SW1 is down [rule: Device down]"),
            "the device is named once: {}",
            entries[0].text
        );
        assert_eq!(entries[0].source.from, "alerts.get");
        assert_eq!(
            entries[0].source.evidence,
            "alert `a1`: started_at, severity, title"
        );
        assert_eq!(entries[0].source.gathered_at, 9_000);
        assert_eq!(
            entries[0].reference,
            Some(Ref::new("alert", "a1")),
            "every entry points back at its record"
        );

        // An alert that is still firing contributes only the one entry it can.
        let firing = Alert {
            acked_at: None,
            resolved_at: None,
            ..alert("a2")
        };
        assert_eq!(alert_entries(&firing, &[], &[], &devices(), 9_000).len(), 1);
    }

    #[test]
    fn a_gap_entry_names_the_source_and_what_may_be_missing() {
        let mut gathered = Gathered::default();
        gathered.gap(
            "alerts.get",
            "The alert store",
            &Gap {
                reason: sources::Reason::Timeout,
                message: "`alerts.get` did not answer within 5000 ms".into(),
                code: None,
            },
            7_000,
        );
        let entry = &gathered.gaps[0];
        assert_eq!(entry.id, "gap:alerts.get:timeout");
        assert_eq!(entry.kind, EntryKind::Gap);
        assert_eq!(entry.ts, 7_000);
        assert!(entry.text.starts_with("The alert store could not be read"));
        assert!(entry.text.contains("may be missing entries"));

        // The same source failing the same way again is the same gap.
        let mut again = Gathered::default();
        again.gap(
            "alerts.get",
            "The alert store",
            &Gap {
                reason: sources::Reason::Timeout,
                message: "later".into(),
                code: None,
            },
            9_000,
        );
        assert_eq!(again.gaps[0].id, gathered.gaps[0].id);
    }

    #[test]
    fn audit_entries_keep_their_reference_and_have_no_author() {
        let entry = LogEntry {
            id: 42,
            ts: 3_000,
            stream: "audit".into(),
            device_id: Some("d1".into()),
            severity: Some(6),
            source: "changes.apply".into(),
            message: "Applied change `Shut Gi0/3`".into(),
            body: Some(json!({"change_id": "c7", "devices": 1})),
        };
        let gathered = audit_entry(&entry, &devices(), 8_000);
        assert_eq!(gathered.id, "audit:42");
        assert_eq!(gathered.kind, EntryKind::Log);
        assert_eq!(gathered.reference, Some(Ref::new("change", "c7")));
        assert_eq!(gathered.source.evidence, "audit entry 42 (`changes.apply`)");
        assert_eq!(
            gathered.author, "",
            "the core's audit trail records no actor"
        );
        assert_eq!(audit_kind("terminal.open"), EntryKind::Command);
        assert_eq!(audit_kind("devices.exec"), EntryKind::Command);
        assert_eq!(audit_kind("incidents.create"), EntryKind::Log);
        // A detail without a known reference leaves the entry unreferenced.
        let bare = LogEntry {
            body: Some(json!({"count": 3})),
            ..entry
        };
        assert_eq!(audit_entry(&bare, &devices(), 8_000).reference, None);
    }

    #[test]
    fn a_line_of_the_ledger_on_a_timeline_is_known_by_the_record_it_was_read_from() {
        let read = |action: &str| {
            audit_entry(
                &LogEntry {
                    id: 6,
                    ts: 3_000,
                    stream: "audit".into(),
                    device_id: Some("d1".into()),
                    severity: Some(6),
                    source: action.into(),
                    message: "Set Jane Doe from active to suspended".into(),
                    body: None,
                },
                &devices(),
                8_000,
            )
        };
        assert!(from_ledger(&read("isp.customer.state")));
        assert!(from_ledger(&read("isp.invoice.void")));
        assert!(!from_ledger(&read("changes.apply")));
        assert!(!from_ledger(&read("ispy.thing")), "a prefix, dot included");
        // The same words typed by a person are a note, not a line of the trail.
        let typed = note_entry(
            "n1",
            "audit entry 6 (`isp.customer.state`)",
            "mo",
            3_000,
            8_000,
        );
        assert!(!from_ledger(&typed));
        let mut disguised = read("isp.customer.state");
        disguised.source.from = "operator".into();
        assert!(!from_ledger(&disguised));
    }
}
