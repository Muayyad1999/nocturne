//! Incidents: what is broken, who is on it, and what happened when.
//!
//! An incident is a thin record — a title, a severity, a state, the devices
//! it touches — around a **timeline** that gathers itself. The timeline is
//! the point: every entry on it is a record that exists somewhere else and
//! says where it came from (see [`crate::timeline`]). Nothing here reaches a
//! device; the whole module reads.
//!
//! Every change to a stored incident reads it and writes it back inside one
//! transaction ([`modify`]). The ones that first ask other features what
//! happened — `update`, `link`, `sync` — do the asking before, on a copy,
//! and then apply their change to whatever the incident has become in the
//! meantime: a note written while a link was gathering its events is still
//! there afterwards.

use std::collections::{BTreeMap, HashSet};

use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, AppBuilder, AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::evidence;
use crate::model::{
    EntryKind, FollowUp, Incident, IncidentHead, Severity, State, TimeFrom, TimeSet, Written,
};
use crate::propose;
use crate::records::{self, Kind, Query, Record, Tx};
use crate::refs::{Devices, Period, Ref};
use crate::render::{Cell, Document, Exhibit, Format, Section, Table};
use crate::settings;
use crate::sources;
use crate::text;
use crate::timefmt::{self, Zone};
use crate::timeline::{self, Gathered};
use crate::times::{self, Given, Moment};

const WHAT: &str = "incident";

/// The facet a list filters on: both state and severity, so either (or both)
/// can be narrowed in SQL.
fn facet(state: State, severity: Severity) -> String {
    format!("{}:{}", state.as_str(), severity.as_str())
}

fn record(incident: &Incident) -> AppResult<Record> {
    Ok(Record {
        id: incident.id.clone(),
        sort: incident.started_at,
        facet: facet(incident.state, incident.severity),
        head: serde_json::to_string(&incident.head())?,
        search: incident.search_text(),
        body: serde_json::to_string(incident)?,
        links: incident.links(),
    })
}

pub(crate) fn parse(body: &str) -> AppResult<Incident> {
    let mut incident: Incident = serde_json::from_str(body)?;
    forget_ledger(&mut incident);
    timeline::tell_once(&mut incident);
    Ok(incident)
}

/// Take off the timeline the lines of the ISP ledger's audit trail that a
/// version before this one gathered onto it; returns how many there were.
///
/// Every read of a stored incident goes through [`parse`], so nothing shown
/// or made from one holds such a line — `incidents.get`, the review, the
/// assistant's reading of an incident — and the next write stores the
/// incident without them. The search text of an incident nobody writes again
/// is put right by [`forget_ledger_entries`] when the feature starts.
fn forget_ledger(incident: &mut Incident) -> usize {
    let before = incident.timeline.len();
    incident
        .timeline
        .retain(|entry| !timeline::from_ledger(entry));
    before - incident.timeline.len()
}

/// What [`forget_ledger_entries`] did.
#[derive(Debug, Default)]
pub struct Forgotten {
    /// The incidents it rewrote, as a list shows them now.
    pub incidents: Vec<IncidentHead>,
    /// The timeline entries it took off, over all of them.
    pub entries: usize,
}

/// Rewrite every stored incident whose timeline holds a line of the ISP
/// ledger's audit trail, without it. Its head (the entry count) and its
/// search text go with it: a search for a customer's name must not find the
/// incident a line about that customer was once gathered onto.
pub fn forget_ledger_entries(store: &nocturne_app::store::Store) -> AppResult<Forgotten> {
    records::transaction(store, |tx| {
        let mut forgotten = Forgotten::default();
        // Every such line names its action in its evidence (`audit entry 6
        // (`isp.customer.state`)`), which is in the stored body as written:
        // the incidents to look at are found in SQL, not by parsing them all.
        let marker = format!("(`{}", crate::audit::LEDGER);
        for id in tx.holding(Kind::Incident, &marker)? {
            let Some(body) = tx.body(Kind::Incident, &id)? else {
                continue;
            };
            let mut incident: Incident = serde_json::from_str(&body)?;
            let removed = forget_ledger(&mut incident);
            if removed == 0 {
                continue;
            }
            // Nobody edited it, so `updated_at` stays what it was.
            tx.put(Kind::Incident, &record(&incident)?)?;
            forgotten.entries += removed;
            forgotten.incidents.push(incident.head());
        }
        Ok(forgotten)
    })
}

/// [`forget_ledger_entries`] at start, announced and recorded. A failure is
/// logged and does not stop the application: every read leaves the lines
/// out regardless, and only the search text of an untouched incident would
/// still hold them.
pub fn forget_ledger_entries_at_start(app: &App) {
    match forget_ledger_entries(app.store()) {
        Ok(forgotten) if forgotten.incidents.is_empty() => {}
        Ok(forgotten) => {
            for head in &forgotten.incidents {
                app.publish("incidents.changed", head);
            }
            let ids: Vec<&str> = forgotten
                .incidents
                .iter()
                .map(|head| head.id.as_str())
                .collect();
            app.audit(
                "incidents.forget_ledger",
                None,
                format!(
                    "Took {} of the ISP ledger's audit trail off the timeline of {}: a customer's account is not part of a network incident's history",
                    if forgotten.entries == 1 {
                        "1 line".to_string()
                    } else {
                        format!("{} lines", forgotten.entries)
                    },
                    if ids.len() == 1 {
                        "1 incident".to_string()
                    } else {
                        format!("{} incidents", ids.len())
                    }
                ),
                json!({"incident_ids": ids, "entries": forgotten.entries}),
            );
        }
        Err(err) => tracing::warn!(
            error = %err.message,
            "the ISP ledger's lines could not be taken off the stored incidents; reads leave them out regardless"
        ),
    }
}

pub fn load(app: &App, id: &str) -> AppResult<Incident> {
    let body = records::body(app.store(), Kind::Incident, id)?
        .ok_or_else(|| AppError::not_found(format!("{WHAT} `{id}`")))?;
    parse(&body)
}

/// Store a new incident and announce it. An incident that exists already is
/// changed with [`modify`], never written over with a copy read earlier.
fn save_new(app: &App, incident: &mut Incident) -> AppResult<()> {
    incident.updated_at = now_ms();
    incident.sort_timeline();
    records::save(app.store(), Kind::Incident, &record(incident)?)?;
    app.publish("incidents.changed", &incident.head());
    Ok(())
}

/// Read the incident, change it and write it back, as part of a step that
/// may move other records too. `change` sees the incident as it is stored
/// now; when it refuses, nothing is written.
pub(crate) fn modify_in<T>(
    tx: &Tx<'_>,
    id: &str,
    change: impl FnOnce(&mut Incident) -> AppResult<T>,
) -> AppResult<(Incident, T)> {
    let body = tx
        .body(Kind::Incident, id)?
        .ok_or_else(|| AppError::not_found(format!("{WHAT} `{id}`")))?;
    let mut incident = parse(&body)?;
    let before = fields(&incident)?;
    // Before the change, which stamps what it writes with it; and later than
    // the one before it on any clock, because "has somebody written since"
    // is asked of this number.
    incident.updated_at = now_ms().max(incident.updated_at + 1);
    let value = change(&mut incident)?;
    stamp(&mut incident, &before)?;
    incident.sort_timeline();
    tx.put(Kind::Incident, &record(&incident)?)?;
    Ok((incident, value))
}

/// [`modify_in`] as a step of its own, announced once it is committed.
pub(crate) fn modify<T>(
    app: &App,
    id: &str,
    change: impl FnOnce(&mut Incident) -> AppResult<T>,
) -> AppResult<(Incident, T)> {
    let (incident, value) = records::transaction(app.store(), |tx| modify_in(tx, id, change))?;
    app.publish("incidents.changed", &incident.head());
    Ok((incident, value))
}

/// What a person can write into an incident, by the name of the field.
fn fields(incident: &Incident) -> AppResult<BTreeMap<&'static str, Value>> {
    Ok(BTreeMap::from([
        ("title", json!(incident.title)),
        ("severity", json!(incident.severity)),
        ("state", json!(incident.state)),
        ("started_at", json!(incident.started_at)),
        ("mitigated_at", json!(incident.mitigated_at)),
        ("resolved_at", json!(incident.resolved_at)),
        ("assignee", json!(incident.assignee)),
        ("device_ids", json!(incident.device_ids)),
        ("summary", json!(incident.summary)),
        ("impact", json!(incident.impact)),
        ("root_cause", json!(incident.root_cause)),
        ("follow_ups", serde_json::to_value(&incident.follow_ups)?),
    ]))
}

/// The fields that are not what they were.
fn changed(
    incident: &Incident,
    before: &BTreeMap<&'static str, Value>,
) -> AppResult<Vec<&'static str>> {
    Ok(fields(incident)?
        .into_iter()
        .filter(|(field, value)| before.get(field) != Some(value))
        .map(|(field, _)| field)
        .collect())
}

/// Write down when each changed field was changed. Whoever did it has
/// already put their name there ([`signed`]).
fn stamp(incident: &mut Incident, before: &BTreeMap<&'static str, Value>) -> AppResult<()> {
    let at = incident.updated_at;
    for field in changed(incident, before)? {
        let written = incident
            .written
            .entry(field.to_string())
            .or_insert_with(|| Written {
                at,
                by: String::new(),
            });
        if written.at != at {
            *written = Written {
                at,
                by: String::new(),
            };
        }
    }
    Ok(())
}

/// Put `by` under every field that is not what it was before.
fn signed(
    incident: &mut Incident,
    before: &BTreeMap<&'static str, Value>,
    by: &str,
) -> AppResult<Vec<&'static str>> {
    let at = incident.updated_at;
    let changed = changed(incident, before)?;
    for field in &changed {
        let by = by.trim().to_string();
        incident
            .written
            .insert(field.to_string(), Written { at, by });
    }
    Ok(changed)
}

/// An incident as `get` returns it: the record, with its devices resolved
/// against the inventory as it is now, and its links by name.
fn detailed(app: &App, incident: &Incident) -> AppResult<Value> {
    let mut value = serde_json::to_value(incident)?;
    let devices = Devices::load(app)?;
    value["devices"] = serde_json::to_value(
        incident
            .device_ids
            .iter()
            .map(|id| devices.reference(id))
            .collect::<Vec<_>>(),
    )?;
    let named = |kind: &str, ids: &[String]| -> Value {
        ids.iter()
            .map(|id| json!({"id": id, "title": incident.titles.get(&format!("{kind}:{id}"))}))
            .collect()
    };
    value["alerts"] = named("alert", &incident.alert_ids);
    value["changes"] = named("change", &incident.change_ids);
    if let Some(value) = value.as_object_mut() {
        value.remove("titles");
    }
    value["gaps"] = json!(gaps(incident));
    Ok(value)
}

/// `incidents.get`. An incident an earlier version stored has links and no
/// names for them: they are asked for, and stay unknown when nobody answers.
async fn get(app: &App, id: &str) -> AppResult<Value> {
    let mut incident = load(app, id)?;
    for id in &incident.alert_ids {
        let key = format!("alert:{id}");
        if incident.titles.contains_key(&key) {
            continue;
        }
        match sources::alert(app, id).await {
            Ok(Some(alert)) => incident.titles.insert(key, alert.title),
            Ok(None) => continue,
            Err(_) => break,
        };
    }
    for id in &incident.change_ids {
        let key = format!("change:{id}");
        if incident.titles.contains_key(&key) {
            continue;
        }
        match sources::change(app, id).await {
            Ok(Some(change)) => incident.titles.insert(key, change.title),
            Ok(None) => continue,
            Err(_) => break,
        };
    }
    detailed(app, &incident)
}

/// Ask every source what happened to the things `incident` points at.
///
/// This waits for other features, so it is never done inside a transaction:
/// the entries are gathered for the incident as the caller means it to be,
/// and absorbed afterwards into the incident as it then is.
async fn gather(app: &App, incident: &Incident) -> Gathered {
    let devices = Devices::load(app).unwrap_or_else(|_| Devices::empty());
    timeline::gather(app, incident, &devices, now_ms()).await
}

/// Put what was gathered onto the incident; returns how many entries are new.
fn absorb(incident: &mut Incident, mut gathered: Gathered) -> usize {
    incident.titles.append(&mut gathered.titles);
    incident.absorb(gathered.all())
}

fn gaps(incident: &Incident) -> usize {
    incident
        .timeline
        .iter()
        .filter(|entry| entry.kind == EntryKind::Gap)
        .count()
}

// --------------------------------------------------------------------- list

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListParams {
    /// `open`, `mitigated`, `resolved`, or `unresolved` for the two that are
    /// not resolved.
    pub state: Option<String>,
    pub severity: Option<Severity>,
    pub device_id: Option<String>,
    pub query: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

fn states_of(state: Option<&str>) -> AppResult<Vec<State>> {
    Ok(match state {
        None | Some("") | Some("any") => vec![State::Open, State::Mitigated, State::Resolved],
        Some("unresolved") | Some("active") => vec![State::Open, State::Mitigated],
        Some("open") => vec![State::Open],
        Some("mitigated") => vec![State::Mitigated],
        Some("resolved") => vec![State::Resolved],
        Some(other) => {
            return Err(AppError::invalid(format!(
                "`state` must be open, mitigated, resolved, unresolved or any, not `{other}`"
            )));
        }
    })
}

#[derive(Debug, Serialize)]
pub struct Listed {
    pub incidents: Vec<IncidentHead>,
    pub counts: Counts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct Counts {
    pub total: u64,
    pub by_state: serde_json::Map<String, Value>,
    pub by_severity: serde_json::Map<String, Value>,
}

/// Counts by state and by severity, from the facet index.
pub fn counts(app: &App) -> AppResult<Counts> {
    let mut counts = Counts::default();
    for state in [State::Open, State::Mitigated, State::Resolved] {
        counts.by_state.insert(state.as_str().into(), json!(0));
    }
    for severity in Severity::ALL {
        counts
            .by_severity
            .insert(severity.as_str().into(), json!(0));
    }
    for (facet, count) in records::facet_counts(app.store(), Kind::Incident)? {
        counts.total += count;
        let (state, severity) = facet.split_once(':').unwrap_or((facet.as_str(), ""));
        for (map, key) in [
            (&mut counts.by_state, state),
            (&mut counts.by_severity, severity),
        ] {
            let total = map.get(key).and_then(Value::as_u64).unwrap_or(0) + count;
            map.insert(key.to_string(), json!(total));
        }
    }
    Ok(counts)
}

pub fn list(app: &App, params: &ListParams) -> AppResult<Listed> {
    let states = states_of(params.state.as_deref())?;
    let severities = match params.severity {
        Some(severity) => vec![severity],
        None => Severity::ALL.to_vec(),
    };
    let facets = states
        .iter()
        .flat_map(|state| {
            severities
                .iter()
                .map(move |severity| facet(*state, *severity))
        })
        .collect();
    let page = records::page(
        app.store(),
        Kind::Incident,
        &Query {
            facets,
            words: params
                .query
                .as_deref()
                .map(records::words)
                .unwrap_or_default(),
            links: params
                .device_id
                .iter()
                .map(|id| format!("device:{id}"))
                .collect(),
            cursor: params.cursor.clone(),
            limit: params.limit.unwrap_or(50).clamp(1, 500),
            ..Query::default()
        },
    )?;
    let devices = Devices::load(app)?;
    let incidents: Vec<IncidentHead> = page
        .heads
        .iter()
        .map(|head| {
            let mut head: IncidentHead = serde_json::from_str(head)?;
            head.devices = head
                .device_ids
                .iter()
                .map(|id| devices.reference(id))
                .collect();
            Ok(head)
        })
        .collect::<AppResult<_>>()?;
    Ok(Listed {
        incidents,
        counts: counts(app)?,
        next_cursor: page.next_cursor,
    })
}

// ------------------------------------------------------------------- create

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CreateParams {
    pub title: Option<String>,
    pub severity: Option<Severity>,
    pub started_at: Option<i64>,
    pub device_ids: Vec<String>,
    pub alert_ids: Vec<String>,
    pub change_ids: Vec<String>,
    pub summary: String,
    pub impact: String,
    /// Open the incident from an alert: its title, time, severity and device
    /// become the incident's, and the alert is linked.
    pub from_alert: Option<String>,
    /// Who is opening it. The core has no notion of a user, so this is
    /// whatever the caller says, and empty when it says nothing.
    pub author: String,
    pub assignee: String,
}

pub async fn create(app: &App, params: CreateParams) -> AppResult<Value> {
    text::prose("an incident's summary", &params.summary)?;
    text::prose("an incident's impact", &params.impact)?;
    let now = now_ms();
    let mut incident = Incident {
        id: new_id(),
        title: params.title.clone().unwrap_or_default(),
        severity: params.severity.unwrap_or(Severity::Sev3),
        state: State::Open,
        started_at: params.started_at.unwrap_or(now),
        device_ids: params.device_ids,
        alert_ids: params.alert_ids,
        change_ids: params.change_ids,
        summary: params.summary,
        impact: params.impact,
        assignee: params.assignee,
        opened_by: params.author.clone(),
        created_at: now,
        updated_at: now,
        ..Incident::default()
    };
    let by = params.author.trim().to_string();
    incident.times.started = Some(match params.started_at {
        Some(at) => {
            times::not_ahead(at, "the beginning", now)?;
            times::known_by(at, &by, &[], now)
        }
        None => times::by_the_clock(&by, now),
    });
    let mut from = String::new();
    if let Some(alert_id) = &params.from_alert {
        let alert = sources::alert(app, alert_id)
            .await
            .map_err(sources::Gap::into_error)?
            .ok_or_else(|| AppError::not_found(format!("alert `{alert_id}`")))?;
        if incident.title.is_empty() {
            incident.title = alert.title.clone();
        }
        if params.severity.is_none() {
            let proposal = propose::of_alert(app, &alert, &Devices::load(app)?).await?;
            incident.severity = proposal.severity;
        }
        if params.started_at.is_none() {
            incident.started_at = alert.started_at;
        }
        if incident.started_at == alert.started_at {
            incident.times.started = Some(TimeSet {
                from: TimeFrom::Record,
                set_at: now,
                by,
                reference: Some(Ref::new("alert", alert.id.clone())),
                what: Some(format!("“{}” was raised", alert.title)),
            });
        }
        if let Some(device_id) = &alert.device_id
            && !incident.device_ids.contains(device_id)
        {
            incident.device_ids.push(device_id.clone());
        }
        if !incident.alert_ids.contains(alert_id) {
            incident.alert_ids.push(alert_id.clone());
        }
        from = format!(" from the alert “{}”", alert.title);
    }
    if incident.title.trim().is_empty() {
        return Err(AppError::invalid(
            "an incident needs a title, or an alert to take one from",
        ));
    }
    incident.timeline.push(timeline::status_entry(
        &format!("{}:opened", incident.id),
        &format!(
            "Opened{from} as {}{}",
            incident.severity.label(),
            // The alert's title says it already when it was taken over.
            match params.from_alert.is_some() && params.title.is_none() {
                true => String::new(),
                false => format!(": {}", incident.title),
            }
        ),
        &params.author,
        now,
        now,
    ));
    let gathered = gather(app, &incident).await;
    absorb(&mut incident, gathered);
    let gaps = gaps(&incident);
    save_new(app, &mut incident)?;
    app.audit(
        "incidents.create",
        incident.device_ids.first().map(String::as_str),
        format!(
            "Opened {} incident `{}`",
            incident.severity.label(),
            incident.title
        ),
        json!({
            "incident_id": incident.id,
            "severity": incident.severity,
            "device_ids": incident.device_ids,
            "alert_ids": incident.alert_ids,
            "timeline_entries": incident.timeline.len(),
            "timeline_gaps": gaps,
        }),
    );
    detailed(app, &incident)
}

// ------------------------------------------------------------------- update

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct UpdateParams {
    pub id: String,
    /// The `updated_at` of what the person was looking at. What somebody
    /// else has written into the same field since is then a conflict.
    pub seen_at: Option<i64>,
    pub title: Option<String>,
    pub severity: Option<Severity>,
    pub state: Option<State>,
    pub summary: Option<String>,
    pub impact: Option<String>,
    pub root_cause: Option<String>,
    /// The whole list.
    pub follow_ups: Option<Vec<FollowUp>>,
    /// One of them: added, or ticked when it is there by the same words.
    pub follow_up: Option<FollowUp>,
    pub assignee: Option<String>,
    /// The whole list.
    pub device_ids: Option<Vec<String>>,
    /// Devices that have nothing to do with it after all.
    pub remove_device_ids: Vec<String>,
    pub started_at: Option<i64>,
    pub mitigated_at: Option<i64>,
    /// When it was over, which is not when somebody says so.
    pub resolved_at: Option<i64>,
    /// Why, for a state change that wants a reason (reopening).
    pub note: Option<String>,
    pub author: String,
}

impl UpdateParams {
    fn given(&self) -> Given {
        Given {
            started: self.started_at,
            mitigated: self.mitigated_at,
            resolved: self.resolved_at,
        }
    }
}

/// The fields this would write over that somebody has written since the
/// person looked, with something else than they now want there.
fn overtaken(incident: &Incident, params: &UpdateParams) -> Vec<&'static str> {
    let Some(seen_at) = params.seen_at else {
        return Vec::new();
    };
    let since = |field: &str| {
        incident
            .written
            .get(field)
            .is_some_and(|written| written.at > seen_at)
    };
    let other =
        |wanted: &Option<String>, is: &str| wanted.as_ref().is_some_and(|wanted| wanted != is);
    // One that is mitigated by now can still be resolved: that goes on from
    // what the other did and takes nothing back.
    let back = params.state.is_some_and(|state| {
        let step = |state| match state {
            State::Open => 0,
            State::Mitigated => 1,
            State::Resolved => 2,
        };
        step(state) < step(incident.state)
    });
    [
        ("title", other(&params.title, &incident.title)),
        (
            "severity",
            params
                .severity
                .is_some_and(|severity| severity != incident.severity),
        ),
        ("state", back),
        ("summary", other(&params.summary, &incident.summary)),
        ("impact", other(&params.impact, &incident.impact)),
        (
            "root_cause",
            other(&params.root_cause, &incident.root_cause),
        ),
        (
            "follow_ups",
            params
                .follow_ups
                .as_ref()
                .is_some_and(|wanted| *wanted != incident.follow_ups),
        ),
        ("assignee", other(&params.assignee, &incident.assignee)),
        (
            "device_ids",
            params
                .device_ids
                .as_ref()
                .is_some_and(|wanted| *wanted != incident.device_ids),
        ),
        (
            "started_at",
            params
                .started_at
                .is_some_and(|at| at != incident.started_at),
        ),
        (
            "mitigated_at",
            incident.mitigated_at.is_some()
                && params.mitigated_at.is_some()
                && params.mitigated_at != incident.mitigated_at,
        ),
        (
            "resolved_at",
            incident.resolved_at.is_some()
                && params.resolved_at.is_some()
                && params.resolved_at != incident.resolved_at,
        ),
    ]
    .into_iter()
    .filter(|(field, differs)| *differs && since(field))
    .map(|(field, _)| field)
    .collect()
}

/// A field as a sentence names it.
fn in_words(field: &str) -> &'static str {
    match field {
        "title" => "title",
        "severity" => "severity",
        "state" => "state",
        "summary" => "summary",
        "impact" => "impact",
        "root_cause" => "cause",
        "follow_ups" => "follow-ups",
        "assignee" => "who has it",
        "device_ids" => "devices",
        "started_at" => "beginning",
        "mitigated_at" => "mitigation",
        "resolved_at" => "end",
        _ => "something",
    }
}

fn words_of(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|field| in_words(field))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What an update did.
#[derive(Debug, Default)]
struct Moved {
    /// What goes onto the timeline, one line for each.
    words: Vec<String>,
    /// The fields that are not what they were.
    fields: Vec<&'static str>,
    /// The times that were corrected: from, to.
    times: BTreeMap<&'static str, (i64, i64)>,
}

/// A line of the timeline that is about to be written: its words, when it
/// was, and what its id ends with.
struct Line {
    text: String,
    at: i64,
    mark: &'static str,
}

/// Move the line that says the incident reached this state to when it did.
fn move_line(incident: &mut Incident, mark: &str, at: i64) {
    let ending = format!(":{mark}");
    // An earlier version's line names it by its arrow.
    let arrow = format!("→ {mark}");
    let line = incident
        .timeline
        .iter_mut()
        .filter(|entry| entry.kind == EntryKind::Status)
        .filter(|entry| entry.id.ends_with(&ending) || entry.text.contains(&arrow))
        // Reopened and resolved again: the last one is the one that holds.
        .max_by_key(|entry| entry.source.gathered_at);
    if let Some(line) = line {
        line.ts = at;
    }
}

/// Apply the changes, set the times a state change implies, and leave a
/// `status` entry for each thing that moved.
fn apply_update(
    incident: &mut Incident,
    params: &UpdateParams,
    moments: &[Moment],
    now: i64,
) -> AppResult<Moved> {
    for (what, prose) in [
        ("an incident's summary", &params.summary),
        ("an incident's impact", &params.impact),
        ("an incident's root cause", &params.root_cause),
        ("the reason for a state change", &params.note),
    ] {
        if let Some(prose) = prose {
            text::prose(what, prose)?;
        }
    }
    let overtaken = overtaken(incident, params);
    if !overtaken.is_empty() {
        return Err(AppError::conflict(format!(
            "this incident has been changed since it was read: {}",
            words_of(&overtaken)
        ))
        .with_details(json!({"fields": overtaken})));
    }
    let before = fields(incident)?;
    let author = params.author.trim();
    let mut lines: Vec<Line> = Vec::new();
    let mut say = |text: String| {
        lines.push(Line {
            text,
            at: now,
            mark: "",
        })
    };
    if let Some(title) = &params.title {
        if title.trim().is_empty() {
            return Err(AppError::invalid("an incident needs a title"));
        }
        if *title != incident.title {
            say(format!("Renamed from “{}” to “{title}”", incident.title));
            incident.title = title.clone();
        }
    }
    if let Some(severity) = params.severity
        && severity != incident.severity
    {
        say(format!(
            "{} instead of {}",
            severity.label(),
            incident.severity.label()
        ));
        incident.severity = severity;
    }
    if let Some(to) = &params.assignee {
        let to = to.trim();
        let from = incident.assignee.trim().to_string();
        // Taking it is the one act of saying "I am looking at it" and of
        // having it, and is told as one.
        let takes = !to.is_empty() && to == author;
        let acks = takes
            && incident.acked_at.is_none()
            && params.state.unwrap_or(incident.state).is_open();
        if to != from || acks {
            say(match (to, from.as_str()) {
                ("", from) => format!("{from} does not have it any more"),
                (to, from) if takes && !from.is_empty() && from != to => {
                    format!("Taken by {to}, from {from}")
                }
                (to, _) if takes => format!("Taken by {to}"),
                (to, _) => format!("Given to {to}"),
            });
        }
        if to != from {
            incident.assignee = to.to_string();
        }
        if acks {
            incident.acked_at = Some(now);
            incident.acked_by = to.to_string();
        }
    }
    if let Some(summary) = &params.summary {
        incident.summary = summary.clone();
    }
    if let Some(impact) = &params.impact {
        incident.impact = impact.clone();
    }
    if let Some(root_cause) = &params.root_cause {
        incident.root_cause = root_cause.clone();
    }
    if let Some(follow_ups) = &params.follow_ups {
        incident.follow_ups = follow_ups.clone();
    }
    if let Some(follow_up) = &params.follow_up {
        let words = follow_up.text.trim();
        if words.is_empty() {
            return Err(AppError::invalid("a follow-up needs some text"));
        }
        text::prose("a follow-up", words)?;
        match incident
            .follow_ups
            .iter_mut()
            .find(|known| known.text.trim() == words)
        {
            Some(known) => known.done = follow_up.done,
            None => incident.follow_ups.push(FollowUp {
                text: words.to_string(),
                done: follow_up.done,
            }),
        }
    }
    if let Some(device_ids) = &params.device_ids {
        let mut ids = device_ids.clone();
        ids.sort();
        ids.dedup();
        incident.device_ids = ids;
    }
    incident
        .device_ids
        .retain(|id| !params.remove_device_ids.contains(id));

    // ---- the state, and when it was reached
    let (was, state) = (incident.state, params.state.unwrap_or(incident.state));
    if state == State::Resolved && state != was && incident.root_cause.trim().is_empty() {
        return Err(AppError::invalid(
            "an incident is resolved with a cause: set `root_cause` in the same call",
        ));
    }
    let placed = times::place(incident, state, params.given(), author, moments, now)?;
    let why = params
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(|note| format!(": {note}"))
        .unwrap_or_default();
    if state != was {
        let at = |time: Option<i64>| time.unwrap_or(now);
        let (text, at, mark) = match state {
            State::Mitigated if was == State::Resolved => {
                ("Not resolved after all, but mitigated", now, "")
            }
            State::Mitigated => ("Mitigated", at(placed.mitigated), "mitigated"),
            State::Resolved => ("Resolved", at(placed.resolved), "resolved"),
            State::Open => ("Reopened", now, ""),
        };
        // Said on the way from open to resolved: two things happened.
        if state == State::Resolved
            && was == State::Open
            && params.mitigated_at.is_some()
            && let Some(at) = placed.mitigated.filter(|at| Some(*at) != placed.resolved)
        {
            lines.push(Line {
                text: "Mitigated".into(),
                at,
                mark: "mitigated",
            });
        }
        lines.push(Line {
            text: format!("{text}{why}"),
            at,
            mark,
        });
        incident.state = state;
    }
    let mut corrected = BTreeMap::new();
    let pairs = [
        (
            "started_at",
            Some(incident.started_at),
            Some(placed.started),
            &placed.times.started,
        ),
        (
            "mitigated_at",
            incident.mitigated_at,
            placed.mitigated,
            &placed.times.mitigated,
        ),
        (
            "resolved_at",
            incident.resolved_at,
            placed.resolved,
            &placed.times.resolved,
        ),
    ];
    for (field, from, to, set) in pairs {
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        if from == to {
            continue;
        }
        if field != "started_at" {
            move_line(incident, field.trim_end_matches("_at"), to);
        }
        // A mitigation that nobody spoke of only follows the end.
        if field == "mitigated_at" && params.mitigated_at.is_none() {
            continue;
        }
        corrected.insert(field, (from, to));
        let by_record = set
            .as_ref()
            .and_then(|set| set.what.as_deref())
            .map(|what| format!(", when {what}"))
            .unwrap_or_default();
        lines.push(Line {
            text: format!(
                "The {} was corrected: {} {}{by_record}",
                in_words(field),
                timefmt::duration((to - from).abs()),
                if to < from { "earlier" } else { "later" },
            ),
            at: now,
            mark: "",
        });
    }
    incident.started_at = placed.started;
    incident.mitigated_at = placed.mitigated;
    incident.resolved_at = placed.resolved;
    incident.times = placed.times;

    // The position in the timeline is part of the id, so that two updates
    // landing in the same millisecond — resolved and reopened at once, in a
    // test or on a fast machine — cannot collide and lose one of the two.
    let already = incident.timeline.len();
    let mut moved = Moved {
        times: corrected,
        ..Moved::default()
    };
    for (index, line) in lines.into_iter().enumerate() {
        let mark = match line.mark {
            "" => String::new(),
            mark => format!(":{mark}"),
        };
        incident.timeline.push(timeline::status_entry(
            &format!("{}:{now}:{}{mark}", incident.id, already + index),
            &line.text,
            author,
            line.at,
            now,
        ));
        moved.words.push(line.text);
    }
    moved.fields = signed(incident, &before, author)?;
    Ok(moved)
}

/// A conflict with the record as it is now, so that a page can show both.
fn with_the_record(app: &App, id: &str, err: AppError) -> AppError {
    let Some(fields) = err
        .details
        .as_ref()
        .filter(|_| err.code == "conflict")
        .and_then(|details| details.get("fields").cloned())
    else {
        return err;
    };
    match load(app, id).and_then(|incident| detailed(app, &incident)) {
        Ok(incident) => err.with_details(json!({"fields": fields, "incident": incident})),
        Err(_) => err,
    }
}

pub async fn update(app: &App, params: UpdateParams) -> AppResult<Value> {
    let now = now_ms();
    // On a copy first: it refuses what cannot be done before anything is
    // asked of another feature, and it says which devices to gather for — a
    // device added to the incident brings its own history with it.
    let stored = load(app, &params.id)?;
    let refuse = |err| with_the_record(app, &params.id, err);
    let mut draft = stored.clone();
    apply_update(&mut draft, &params, &[], now).map_err(refuse)?;
    let moments = match params.given().any() {
        true => times::look(app, &draft).await?.moments,
        false => Vec::new(),
    };
    let gathered = gather(app, &draft).await;
    let gone: Vec<String> = stored
        .device_ids
        .iter()
        .filter(|id| !draft.device_ids.contains(id))
        .cloned()
        .collect();
    let stays: HashSet<String> = gathered
        .entries
        .iter()
        .map(|entry| entry.id.clone())
        .collect();
    let mut brought = match gone.is_empty() {
        true => HashSet::new(),
        false => timeline::brought_by(app, &stored, &gone),
    };
    brought.retain(|id| !stays.contains(id));
    let (incident, (moved, gaps)) = modify(app, &params.id, |incident| {
        let moved = apply_update(incident, &params, &moments, now)?;
        incident
            .timeline
            .retain(|entry| !brought.contains(&entry.id));
        absorb(incident, gathered);
        Ok((moved, gaps(incident)))
    })
    .map_err(refuse)?;
    if moved.words.is_empty() && moved.fields.is_empty() {
        // Nothing is different, so nobody did anything.
        return detailed(app, &incident);
    }
    let times: BTreeMap<&str, Value> = moved
        .times
        .iter()
        .map(|(field, (from, to))| (*field, json!({"from": from, "to": to})))
        .collect();
    app.audit(
        "incidents.update",
        incident.device_ids.first().map(String::as_str),
        if moved.words.is_empty() {
            format!(
                "Edited incident `{}`: {}",
                incident.title,
                words_of(&moved.fields)
            )
        } else {
            format!(
                "Updated incident `{}`: {}",
                incident.title,
                moved.words.join("; ")
            )
        },
        json!({
            "incident_id": incident.id,
            "by": params.author,
            "state": incident.state,
            "severity": incident.severity,
            "changed": moved.words,
            "fields": moved.fields,
            "times": times,
            "timeline_gaps": gaps,
        }),
    );
    detailed(app, &incident)
}

// ---------------------------------------------------------- the usual verbs

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct IdParams {
    pub id: String,
    pub author: String,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AssignParams {
    pub id: String,
    /// Whom to. An empty string unassigns.
    pub to: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub seen_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ResolveParams {
    pub id: String,
    pub root_cause: String,
    /// When it was over. Without it, now.
    #[serde(default)]
    pub at: Option<i64>,
    #[serde(default)]
    pub mitigated_at: Option<i64>,
    #[serde(default)]
    pub seen_at: Option<i64>,
    #[serde(default)]
    pub follow_ups: Option<Vec<FollowUp>>,
    #[serde(default)]
    pub author: String,
}

#[derive(Debug, Deserialize)]
pub struct ReopenParams {
    pub id: String,
    /// Why it is being reopened. Required: a reopened incident whose reason
    /// nobody wrote down is the one nobody can explain a week later.
    pub why: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub seen_at: Option<i64>,
}

pub fn acknowledge(app: &App, params: IdParams) -> AppResult<Value> {
    let now = now_ms();
    let (incident, ()) = modify(app, &params.id, |incident| {
        if !incident.state.is_open() {
            return Err(AppError::conflict(
                "this incident is resolved: there is nothing left to acknowledge",
            ));
        }
        if incident.acked_at.is_some() {
            return Err(AppError::conflict(format!(
                "this incident was already acknowledged{}",
                match incident.acked_by.as_str() {
                    "" => String::new(),
                    who => format!(" by {who}"),
                }
            )));
        }
        let who = match params.author.as_str() {
            "" => String::new(),
            who => format!(" by {who}"),
        };
        let before = fields(incident)?;
        incident.acked_at = Some(now);
        incident.acked_by = params.author.clone();
        if incident.assignee.trim().is_empty() && !params.author.trim().is_empty() {
            incident.assignee = params.author.clone();
        }
        let note = params
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
            .map(|note| format!(": {note}"))
            .unwrap_or_default();
        incident.timeline.push(timeline::status_entry(
            &format!("{}:acknowledged", incident.id),
            &format!("Acknowledged{who}{note}"),
            &params.author,
            now,
            now,
        ));
        signed(incident, &before, &params.author)?;
        Ok(())
    })?;
    app.audit(
        "incidents.acknowledge",
        incident.device_ids.first().map(String::as_str),
        format!("Acknowledged incident `{}`", incident.title),
        json!({"incident_id": incident.id, "by": params.author}),
    );
    detailed(app, &incident)
}

pub async fn assign(app: &App, params: AssignParams) -> AppResult<Value> {
    update(
        app,
        UpdateParams {
            id: params.id,
            assignee: Some(params.to),
            author: params.author,
            seen_at: params.seen_at,
            ..UpdateParams::default()
        },
    )
    .await
}

pub async fn resolve(app: &App, params: ResolveParams) -> AppResult<Value> {
    if params.root_cause.trim().is_empty() {
        return Err(AppError::invalid(
            "say what the cause was: an incident resolved without one teaches nobody anything",
        ));
    }
    update(
        app,
        UpdateParams {
            id: params.id,
            state: Some(State::Resolved),
            root_cause: Some(params.root_cause),
            follow_ups: params.follow_ups,
            resolved_at: params.at,
            mitigated_at: params.mitigated_at,
            author: params.author,
            seen_at: params.seen_at,
            ..UpdateParams::default()
        },
    )
    .await
}

pub async fn reopen(app: &App, params: ReopenParams) -> AppResult<Value> {
    if params.why.trim().is_empty() {
        return Err(AppError::invalid(
            "say why it is being reopened; it goes on the timeline",
        ));
    }
    update(
        app,
        UpdateParams {
            id: params.id,
            state: Some(State::Open),
            note: Some(params.why),
            author: params.author,
            seen_at: params.seen_at,
            ..UpdateParams::default()
        },
    )
    .await
}

pub fn delete(app: &App, id: &str) -> AppResult<Value> {
    // The evidence that was attached stays, and stops saying it is attached
    // to an incident that is gone.
    let (incident, removed, detached) = records::transaction(app.store(), |tx| {
        let body = tx
            .body(Kind::Incident, id)?
            .ok_or_else(|| AppError::not_found(format!("{WHAT} `{id}`")))?;
        let detached = evidence::forget_incident(tx, id)?;
        Ok((parse(&body)?, tx.delete(Kind::Incident, id)?, detached))
    })?;
    app.publish("incidents.changed", &json!({"id": id, "deleted": true}));
    for item in &detached {
        app.publish("evidence.changed", item);
    }
    app.audit(
        "incidents.delete",
        incident.device_ids.first().map(String::as_str),
        format!("Deleted incident `{}`", incident.title),
        json!({"incident_id": id, "state": incident.state, "entries": incident.timeline.len()}),
    );
    Ok(json!({"deleted": removed}))
}

// -------------------------------------------------------------------- notes

#[derive(Debug, Deserialize)]
pub struct NoteParams {
    pub id: String,
    pub text: String,
    /// When what is being noted happened; defaults to now.
    #[serde(default)]
    pub ts: Option<i64>,
    #[serde(default)]
    pub author: String,
}

pub fn note(app: &App, params: NoteParams) -> AppResult<Value> {
    if params.text.trim().is_empty() {
        return Err(AppError::invalid("a note needs some text"));
    }
    text::prose("a note on an incident", &params.text)?;
    let now = now_ms();
    let (incident, ()) = modify(app, &params.id, |incident| {
        incident.timeline.push(timeline::note_entry(
            &new_id(),
            params.text.trim(),
            &params.author,
            params.ts.unwrap_or(now),
            now,
        ));
        Ok(())
    })?;
    app.audit(
        "incidents.note",
        incident.device_ids.first().map(String::as_str),
        format!("Added a note to incident `{}`", incident.title),
        json!({"incident_id": incident.id, "by": params.author}),
    );
    detailed(app, &incident)
}

// --------------------------------------------------------------------- link

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LinkParams {
    pub id: String,
    pub alert_ids: Vec<String>,
    pub change_ids: Vec<String>,
    pub device_ids: Vec<String>,
    pub author: String,
}

/// Add the ids that are not linked yet; returns what was added, as `(kind,
/// id)`.
fn apply_links(incident: &mut Incident, params: &LinkParams) -> Vec<(&'static str, String)> {
    let mut added = Vec::new();
    for (ids, into, what) in [
        (&params.alert_ids, &mut incident.alert_ids, "alert"),
        (&params.change_ids, &mut incident.change_ids, "change"),
        (&params.device_ids, &mut incident.device_ids, "device"),
    ] {
        for id in ids {
            if !into.contains(id) {
                into.push(id.clone());
                added.push((what, id.clone()));
            }
        }
    }
    added
}

pub async fn link(app: &App, params: LinkParams) -> AppResult<Value> {
    // What the linked things have to say is read for the incident as it
    // will be, without holding anything: other features are being asked.
    let mut draft = load(app, &params.id)?;
    apply_links(&mut draft, &params);
    let gathered = gather(app, &draft).await;
    let (incident, (added, entries, gaps)) = modify(app, &params.id, |incident| {
        let before = fields(incident)?;
        let added = apply_links(incident, &params);
        signed(incident, &before, &params.author)?;
        let entries = absorb(incident, gathered);
        Ok((added, entries, gaps(incident)))
    })?;
    let devices = Devices::load(app)?;
    let added: Vec<String> = added
        .iter()
        .map(|(what, id)| match *what {
            "device" => devices.name(id),
            what => match incident.titles.get(&format!("{what}:{id}")) {
                Some(title) => format!("the {what} “{title}”"),
                None => format!("the {what} `{id}`, which could not be read"),
            },
        })
        .collect();
    if !added.is_empty() {
        app.audit(
            "incidents.link",
            incident.device_ids.first().map(String::as_str),
            format!(
                "Linked {} to incident `{}`",
                added.join(", "),
                incident.title
            ),
            json!({
                "incident_id": incident.id,
                "linked": added,
                "by": params.author,
                "timeline_entries_added": entries,
                "timeline_gaps": gaps,
            }),
        );
    }
    let mut value = detailed(app, &incident)?;
    value["linked"] = json!(added);
    value["timeline_entries_added"] = json!(entries);
    Ok(value)
}

/// Read every source again without linking anything new.
pub async fn resync(app: &App, id: &str) -> AppResult<Value> {
    let gathered = gather(app, &load(app, id)?).await;
    let (incident, added) = modify(app, id, |incident| Ok(absorb(incident, gathered)))?;
    let mut value = detailed(app, &incident)?;
    value["timeline_entries_added"] = json!(added);
    Ok(value)
}

// ----------------------------------------------------------- suggest links

pub async fn suggest_links(app: &App, id: &str) -> AppResult<Value> {
    let incident = load(app, id)?;
    let config = settings::get(app)?;
    let devices = Devices::load(app)?;
    let suggestions = timeline::suggest(
        app,
        &incident,
        &devices,
        now_ms(),
        i64::from(config.suggest_lead_minutes) * 60_000,
    )
    .await;
    Ok(serde_json::to_value(suggestions)?)
}

// ------------------------------------------------------------------- export

#[derive(Debug, Deserialize)]
pub struct ExportParams {
    pub id: String,
    #[serde(default = "markdown")]
    pub format: Format,
    #[serde(default)]
    pub utc_offset_minutes: Option<i32>,
}

fn markdown() -> Format {
    Format::Markdown
}

/// A time with how it is known. One that an earlier version set does not say:
/// that version did not keep it.
fn time_fact(zone: &Zone, at: i64, set: &Option<TimeSet>, clock: &str) -> String {
    let time = zone.datetime(at);
    let Some(set) = set else {
        return time;
    };
    let how = match (set.from, set.what.as_deref(), set.by.trim()) {
        (TimeFrom::Record, Some(what), _) => format!("when {what}"),
        (TimeFrom::Clock, _, _) => clock.to_string(),
        (_, _, "") => "typed".to_string(),
        (_, _, by) => format!("typed by {by}"),
    };
    format!("{time} ({how})")
}

/// The post-incident review document. `evidence` is the appendix: the items
/// on the timeline, each with its content (see [`evidence::exhibits`]).
pub fn review(
    incident: &Incident,
    devices: &Devices,
    evidence: Vec<Exhibit>,
    zone: &Zone,
    now: i64,
) -> Document {
    let mut document = Document::new(format!("Incident review: {}", incident.title));
    document
        .fact("Incident", incident.id.clone())
        .fact("Severity", incident.severity.label())
        .fact("State", incident.state.as_str())
        .fact(
            "Started",
            time_fact(
                zone,
                incident.started_at,
                &incident.times.started,
                "when it was opened",
            ),
        );
    if let Some(at) = incident.mitigated_at {
        document.fact(
            "Mitigated",
            time_fact(zone, at, &incident.times.mitigated, "when it was marked so"),
        );
    }
    match incident.resolved_at {
        Some(at) => {
            document
                .fact(
                    "Resolved",
                    time_fact(zone, at, &incident.times.resolved, "when it was marked so"),
                )
                .fact("Duration", timefmt::duration(at - incident.started_at));
        }
        None => {
            document.fact("Open for", timefmt::duration(now - incident.started_at));
        }
    }
    if !incident.assignee.trim().is_empty() {
        document.fact("Assigned to", incident.assignee.clone());
    }
    let device_names: Vec<String> = incident
        .device_ids
        .iter()
        .map(|id| devices.name(id))
        .collect();
    document
        .fact(
            "Devices",
            if device_names.is_empty() {
                "none recorded".to_string()
            } else {
                device_names.join(", ")
            },
        )
        .fact("Times shown in", zone.label())
        .fact("Generated", crate::render::generated_fact(zone, now));

    document.section(Section::text("Summary", paragraphs(&incident.summary)));
    document.section(Section::text("Impact", paragraphs(&incident.impact)));

    let mut table = Table::new(&[
        ("ts", "Time"),
        ("kind", "Kind"),
        ("text", "What happened"),
        ("author", "Who"),
        ("source", "Evidence"),
    ]);
    for entry in &incident.timeline {
        table.push(vec![
            Cell::time(zone, entry.ts),
            Cell::text(entry.kind.as_str()),
            Cell::text(&entry.text),
            if entry.author.is_empty() {
                Cell::unknown()
            } else {
                Cell::text(&entry.author)
            },
            Cell::text(format!("{} — {}", entry.source.from, entry.source.evidence)),
        ]);
    }
    document.section(Section::table("Timeline", table).with_note(
        "Every line is one record read from one place; the evidence column says which, so each line can be checked.",
    ));

    let gaps: Vec<String> = incident
        .timeline
        .iter()
        .filter(|entry| entry.kind == EntryKind::Gap)
        .map(|entry| format!("{} — {}", zone.datetime(entry.ts), entry.text))
        .collect();
    if !gaps.is_empty() {
        document.section(Section::list("Gaps in the evidence", gaps).with_note(
            "A source that could not be read. The timeline above may be missing entries from it.",
        ));
    }

    document.section(Section::text(
        "Root cause",
        paragraphs(&incident.root_cause),
    ));

    let mut follow_ups = Table::new(&[("done", "Done"), ("text", "Follow-up")]);
    for follow_up in &incident.follow_ups {
        follow_ups.push(vec![
            Cell::text(if follow_up.done { "yes" } else { "no" }),
            Cell::text(&follow_up.text),
        ]);
    }
    document.section(Section::table("Follow-ups", follow_ups));

    let mut links: Vec<String> = Vec::new();
    for (kind, ids) in [
        ("alert", &incident.alert_ids),
        ("change", &incident.change_ids),
    ] {
        for id in ids {
            links.push(match incident.titles.get(&format!("{kind}:{id}")) {
                Some(title) => format!("{kind}: {title}"),
                // Nobody knows its name any more, and the id still finds its
                // traces in the audit trail.
                None => format!("{kind} that could not be read ({id})"),
            });
        }
    }
    if !links.is_empty() {
        document.section(Section::list("Linked records", links));
    }
    document.section(Section::exhibits("Appendix: evidence", evidence).with_note(
        "What was captured and attached to this incident, as it is stored: redacted before it was kept, with its source, the time it was read and the SHA-256 of the stored content. Device output is shown exactly as it was printed.",
    ));
    document
}

fn paragraphs(text: &str) -> Vec<String> {
    text.split("\n\n")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn export(app: &App, params: &ExportParams) -> AppResult<Value> {
    let incident = load(app, &params.id)?;
    let zone = Zone::resolve(params.utc_offset_minutes)?;
    let now = now_ms();
    let devices = Devices::load(app)?;
    let evidence = evidence::exhibits(app, &incident, &zone)?;
    let document = review(&incident, &devices, evidence, &zone, now);
    Ok(json!({
        "title": document.title,
        "format": params.format.as_str(),
        "filename": format!(
            "incident-{}-{}.{}",
            crate::text::slug(&incident.title, 40),
            zone.stamp(incident.started_at),
            params.format.extension()
        ),
        "content": document.render(params.format),
        "rows": document.rows(),
        "generated_at": now,
    }))
}

// --------------------------------------------------------- for other views

/// The unresolved incidents, for the overview and the handover.
pub fn unresolved(app: &App) -> AppResult<Vec<IncidentHead>> {
    Ok(list(
        app,
        &ListParams {
            state: Some("unresolved".into()),
            limit: Some(500),
            ..ListParams::default()
        },
    )?
    .incidents)
}

/// Incidents that started in `[since, until)`, were resolved in it, or were
/// open for the whole of it.
pub fn in_period(app: &App, since: i64, until: i64) -> AppResult<Vec<IncidentHead>> {
    let heads = records::all(app.store(), Kind::Incident, Query::default())?;
    let devices = Devices::load(app)?;
    let mut all: Vec<IncidentHead> = heads
        .iter()
        .map(|head| serde_json::from_str::<IncidentHead>(head).map_err(AppError::from))
        .collect::<AppResult<_>>()?;
    all.retain(|head| {
        let started = (since..until).contains(&head.started_at);
        let resolved = head.ended_in(Period { since, until });
        let spans = head.started_at < until && head.state.is_open();
        started || resolved || spans
    });
    for head in &mut all {
        head.devices = head
            .device_ids
            .iter()
            .map(|id| devices.reference(id))
            .collect();
    }
    Ok(all)
}

// ----------------------------------------------------------------- registry

pub fn register(builder: &mut AppBuilder) {
    let router = &mut builder.router;
    router.add(
        "incidents.list",
        |app: App, params: ListParams| async move { list(&app, &params) },
    );
    router.add("incidents.get", |app: App, params: IdParams| async move {
        get(&app, &params.id).await
    });
    router.add(
        "incidents.propose",
        |app: App, params: propose::ProposeParams| async move {
            propose::propose(&app, params).await
        },
    );
    router.add("incidents.times", |app: App, params: IdParams| async move {
        times::of_incident(&app, &load(&app, &params.id)?).await
    });
    router.add(
        "incidents.create",
        |app: App, params: CreateParams| async move { create(&app, params).await },
    );
    router.add(
        "incidents.update",
        |app: App, params: UpdateParams| async move { update(&app, params).await },
    );
    router.add(
        "incidents.delete",
        |app: App, params: IdParams| async move { delete(&app, &params.id) },
    );
    router.add(
        "incidents.note",
        |app: App, params: NoteParams| async move { note(&app, params) },
    );
    router.add(
        "incidents.link",
        |app: App, params: LinkParams| async move { link(&app, params).await },
    );
    router.add("incidents.sync", |app: App, params: IdParams| async move {
        resync(&app, &params.id).await
    });
    router.add(
        "incidents.acknowledge",
        |app: App, params: IdParams| async move { acknowledge(&app, params) },
    );
    router.add(
        "incidents.assign",
        |app: App, params: AssignParams| async move { assign(&app, params).await },
    );
    router.add(
        "incidents.resolve",
        |app: App, params: ResolveParams| async move { resolve(&app, params).await },
    );
    router.add(
        "incidents.reopen",
        |app: App, params: ReopenParams| async move { reopen(&app, params).await },
    );
    router.add(
        "incidents.suggest_links",
        |app: App, params: IdParams| async move { suggest_links(&app, &params.id).await },
    );
    router.add(
        "incidents.export",
        |app: App, params: ExportParams| async move { export(&app, &params) },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Entry, Provenance};
    use crate::render::Body;
    use pretty_assertions::assert_eq;

    fn incident() -> Incident {
        Incident {
            id: "i1".into(),
            title: "Core switch down".into(),
            severity: Severity::Sev2,
            started_at: 1_000,
            ..Incident::default()
        }
    }

    #[test]
    fn a_state_change_stamps_the_time_and_leaves_a_status_entry() {
        let mut incident = incident();
        let moved = apply_update(
            &mut incident,
            &UpdateParams {
                id: "i1".into(),
                state: Some(State::Mitigated),
                author: "mo".into(),
                ..UpdateParams::default()
            },
            &[],
            5_000,
        )
        .unwrap();
        assert_eq!(moved.words, ["Mitigated"]);
        assert_eq!(incident.mitigated_at, Some(5_000));
        assert_eq!(incident.state, State::Mitigated);
        assert_eq!(incident.timeline.len(), 1);
        assert_eq!(incident.timeline[0].kind, EntryKind::Status);
        assert_eq!(incident.timeline[0].author, "mo");

        // Resolving without a cause is refused, and nothing else moves.
        let refused = apply_update(
            &mut incident,
            &UpdateParams {
                id: "i1".into(),
                state: Some(State::Resolved),
                ..UpdateParams::default()
            },
            &[],
            6_000,
        )
        .unwrap_err();
        assert_eq!(refused.code, "invalid");
        assert!(
            refused.message.contains("root_cause"),
            "{}",
            refused.message
        );
        assert_eq!(incident.state, State::Mitigated);

        apply_update(
            &mut incident,
            &UpdateParams {
                id: "i1".into(),
                state: Some(State::Resolved),
                root_cause: Some("a cut fibre".into()),
                ..UpdateParams::default()
            },
            &[],
            7_000,
        )
        .unwrap();
        assert_eq!(incident.resolved_at, Some(7_000));
        assert_eq!(incident.mitigated_at, Some(5_000), "not overwritten");

        // Reopening clears both times and records why.
        apply_update(
            &mut incident,
            &UpdateParams {
                id: "i1".into(),
                state: Some(State::Open),
                note: Some("it is down again".into()),
                ..UpdateParams::default()
            },
            &[],
            9_000,
        )
        .unwrap();
        assert_eq!((incident.resolved_at, incident.mitigated_at), (None, None));
        incident.sort_timeline();
        assert!(
            incident
                .timeline
                .last()
                .unwrap()
                .text
                .contains("Reopened: it is down again")
        );
    }

    #[test]
    fn several_edits_in_one_call_each_leave_their_own_entry() {
        let mut incident = incident();
        let moved = apply_update(
            &mut incident,
            &UpdateParams {
                id: "i1".into(),
                title: Some("Core switch SW1 down".into()),
                severity: Some(Severity::Sev1),
                assignee: Some("mo".into()),
                summary: Some("the whole of HQ".into()),
                ..UpdateParams::default()
            },
            &[],
            5_000,
        )
        .unwrap();
        assert_eq!(
            moved.words.len(),
            3,
            "the summary is prose, not a status change"
        );
        assert_eq!(incident.timeline.len(), 3);
        assert_eq!(
            incident
                .timeline
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["status:i1:5000:0", "status:i1:5000:1", "status:i1:5000:2"]
        );
        assert_eq!(incident.summary, "the whole of HQ");
        assert_eq!(
            apply_update(
                &mut incident,
                &UpdateParams {
                    id: "i1".into(),
                    title: Some("  ".into()),
                    ..UpdateParams::default()
                },
                &[],
                6_000,
            )
            .unwrap_err()
            .code,
            "invalid"
        );
    }

    #[test]
    fn the_list_facet_narrows_by_state_and_by_severity() {
        assert_eq!(facet(State::Open, Severity::Sev1), "open:sev1");
        assert_eq!(states_of(Some("unresolved")).unwrap().len(), 2);
        assert_eq!(states_of(None).unwrap().len(), 3);
        assert_eq!(states_of(Some("resolved")).unwrap(), [State::Resolved]);
        let bad = states_of(Some("broken")).unwrap_err();
        assert_eq!(bad.code, "invalid");
        assert!(bad.message.contains("`broken`"));
    }

    #[test]
    fn the_review_document_proves_where_each_line_came_from() {
        let mut incident = incident();
        incident.resolved_at = Some(4_600_000);
        incident.root_cause = "A cut fibre between HQ and the data centre.".into();
        incident.summary = "First paragraph.\n\nSecond paragraph.".into();
        incident.follow_ups = vec![FollowUp {
            text: "order a spare".into(),
            done: false,
        }];
        incident.timeline = vec![
            Entry {
                id: "alert:a1:fired".into(),
                ts: 1_000,
                kind: EntryKind::Alert,
                text: "critical alert fired: SW1 is down".into(),
                reference: None,
                author: "nocturne".into(),
                source: Provenance::read("alerts.get", "alert `a1`: started_at", 9_000),
            },
            Entry {
                id: "gap:changes.get:timeout".into(),
                ts: 9_000,
                kind: EntryKind::Gap,
                text: "The change pipeline could not be read".into(),
                reference: None,
                author: String::new(),
                source: Provenance::read("changes.get", "timeout", 9_000),
            },
        ];
        let zone = Zone::resolve(Some(0)).unwrap();
        let document = review(&incident, &Devices::empty(), Vec::new(), &zone, 9_000);
        let markdown = document.render(Format::Markdown);
        assert!(markdown.contains("# Incident review: Core switch down"));
        assert!(markdown.contains("**Severity:** Sev 2"));
        assert!(markdown.contains("**Duration:** 1 h 16 min"));
        assert!(
            markdown.contains(r"alerts.get — alert \`a1\`: started_at"),
            "{markdown}"
        );
        assert!(
            markdown.contains("## Gaps in the evidence"),
            "a hole in the evidence has its own section: {markdown}"
        );
        assert!(markdown.contains("## Root cause\n\nA cut fibre"));
        assert!(markdown.contains("First paragraph."));
        assert!(markdown.contains("| no | order a spare |"));
        assert!(
            markdown.contains("## Appendix: evidence\n")
                && markdown.trim_end().ends_with("Nothing attached."),
            "an incident without evidence says so: {markdown}"
        );
        // Two timeline rows, one gap line, one follow-up.
        assert_eq!(document.rows(), 2 + 1 + 1);
    }

    #[test]
    fn an_unresolved_incident_shows_how_long_it_has_been_open() {
        let zone = Zone::resolve(Some(0)).unwrap();
        let document = review(&incident(), &Devices::empty(), Vec::new(), &zone, 100_000);
        assert!(
            document
                .meta
                .iter()
                .any(|(name, value)| name == "Open for" && value == "1 min 39 s")
        );
        assert!(
            document
                .meta
                .iter()
                .all(|(name, _)| name != "Resolved" && name != "Duration")
        );
        // Empty prose is said to be empty rather than left out.
        let summary = document
            .sections
            .iter()
            .find(|section| section.heading == "Summary")
            .unwrap();
        assert_eq!(summary.body, Body::Text(Vec::new()));
    }

    #[test]
    fn taking_an_incident_is_one_line_that_says_who_had_it() {
        let mut incident = incident();
        let take = |incident: &mut Incident, who: &str, now| {
            apply_update(
                incident,
                &UpdateParams {
                    assignee: Some(who.into()),
                    author: who.into(),
                    ..UpdateParams::default()
                },
                &[],
                now,
            )
            .unwrap()
            .words
        };
        assert_eq!(take(&mut incident, "Hasan", 5_000), ["Taken by Hasan"]);
        assert_eq!(
            (incident.acked_at, incident.acked_by.as_str()),
            (Some(5_000), "Hasan")
        );
        assert_eq!(
            take(&mut incident, "Mehmet", 6_000),
            ["Taken by Mehmet, from Hasan"]
        );
        assert_eq!(
            incident.acked_at,
            Some(5_000),
            "it was acknowledged when somebody first looked"
        );
        assert!(take(&mut incident, "Mehmet", 7_000).is_empty());

        // Given by somebody else: the one it was given to has not looked yet.
        let mut given = Incident {
            id: "i2".into(),
            started_at: 1_000,
            ..Incident::default()
        };
        let moved = apply_update(
            &mut given,
            &UpdateParams {
                assignee: Some("Mehmet".into()),
                author: "Hasan".into(),
                ..UpdateParams::default()
            },
            &[],
            5_000,
        )
        .unwrap();
        assert_eq!(moved.words, ["Given to Mehmet"]);
        assert_eq!(given.acked_at, None);
        assert_eq!(take(&mut given, "Mehmet", 6_000), ["Taken by Mehmet"]);
        assert_eq!(given.acked_at, Some(6_000));
    }

    #[test]
    fn the_review_says_where_each_time_came_from() {
        let zone = Zone::resolve(Some(0)).unwrap();
        let set = |from, by: &str, what: Option<&str>| {
            Some(TimeSet {
                from,
                set_at: 9_000,
                by: by.into(),
                reference: None,
                what: what.map(str::to_string),
            })
        };
        let fact = |set| time_fact(&zone, 1_000, &set, "when it was opened");
        assert!(fact(set(TimeFrom::Typed, "Hasan", None)).ends_with(" (typed by Hasan)"));
        assert!(fact(set(TimeFrom::Typed, "", None)).ends_with(" (typed)"));
        assert!(
            fact(set(TimeFrom::Record, "Hasan", Some("B-AGG answered again")))
                .ends_with(" (when B-AGG answered again)")
        );
        assert!(fact(set(TimeFrom::Clock, "Hasan", None)).ends_with(" (when it was opened)"));
        // Stored by an earlier version: nothing is claimed.
        assert_eq!(fact(None), zone.datetime(1_000));
    }
}
