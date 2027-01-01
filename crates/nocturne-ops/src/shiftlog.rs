//! The shift log: one line, written the moment something happens.
//!
//! "04:15 called the guard of Building B, no light on the rack." It is worth
//! something because it costs nothing: no title, no record to open first. The
//! line knows the time, who wrote it, and the device or the alert that was on
//! the screen; from there it finds its way into the handover of the shift,
//! into the incident it belongs to and into the search.
//!
//! A line goes into an incident in two ways, and both write the same entry.
//! Written about something an open incident already has, it is put there at
//! once. Written before anybody opened an incident, it is taken up when the
//! incident gathers its events ([`entries_for`]).

use nocturne_app::store::Store;
use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, AppBuilder, AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::incidents;
use crate::model::{Entry, EntryKind, Incident, Provenance};
use crate::records::{self, Kind, Query, Record};
use crate::refs::{DeviceRef, Devices, Period, Ref};
use crate::sources;
use crate::text;

const WHAT: &str = "line of the shift log";

/// A line, not a page. What is longer belongs in an incident or in a note.
pub const MAX_CHARS: usize = 2_000;

/// The most lines one answer of `ops.log.list` holds.
const MAX_PAGE: usize = 1_000;

/// The clock of the browser that sent `at` may be a little ahead of ours.
const AHEAD_MS: i64 = 120_000;

/// How long before an incident's own beginning a line may lie and still be
/// about it: "users call, no network in B" comes before anybody opens one.
const LEAD_MS: i64 = 900_000;

/// The alert a line is about, with its title as it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct About {
    pub id: String,
    /// Empty when the alert could not be read as the line was written: a line
    /// is never held up by another feature.
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogLine {
    pub id: String,
    /// When it happened.
    pub at: i64,
    pub text: String,
    /// Whom somebody rang; `text` is then what they said.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub called: String,
    pub author: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alert: Option<About>,
    /// The incidents it went into as it was written.
    pub incident_ids: Vec<String>,
    pub created_at: i64,
}

impl LogLine {
    /// The line as a sentence, without its time and its author.
    pub fn words(&self) -> String {
        match (self.called.is_empty(), self.text.is_empty()) {
            (true, _) => self.text.clone(),
            (false, true) => format!("Called {}", self.called),
            (false, false) => format!("Called {}: {}", self.called, self.text),
        }
    }

    fn record(&self) -> AppResult<Record> {
        let body = serde_json::to_string(self)?;
        let mut links = Vec::new();
        if let Some(device) = &self.device {
            links.push(format!("device:{}", device.id));
        }
        if let Some(alert) = &self.alert {
            links.push(format!("alert:{}", alert.id));
        }
        for id in &self.incident_ids {
            links.push(format!("incident:{id}"));
        }
        Ok(Record {
            id: self.id.clone(),
            sort: self.at,
            facet: String::new(),
            // A line is its own head.
            head: body.clone(),
            search: format!(
                "{} {} {} {}",
                self.words(),
                self.author,
                self.device
                    .as_ref()
                    .map(|device| device.name.as_str())
                    .unwrap_or_default(),
                self.alert
                    .as_ref()
                    .map(|alert| alert.title.as_str())
                    .unwrap_or_default(),
            )
            .to_lowercase(),
            body,
            links,
        })
    }

    /// The line on an incident's timeline.
    fn entry(&self, now: i64) -> Entry {
        Entry {
            id: entry_id(&self.id),
            ts: self.at,
            kind: EntryKind::Note,
            text: self.words(),
            reference: self
                .device
                .as_ref()
                .map(|device| Ref::new("device", device.id.clone())),
            author: self.author.clone(),
            source: Provenance::read(
                "ops.log",
                format!("line `{}` of the shift log", self.id),
                now,
            ),
        }
    }
}

fn entry_id(line_id: &str) -> String {
    format!("log:{line_id}")
}

/// Whether a line about something this incident has belongs to it: the
/// incident was going on, or was about to be opened.
fn belongs(line: &LogLine, incident: &Incident) -> bool {
    let named = line
        .device
        .as_ref()
        .is_some_and(|device| incident.device_ids.contains(&device.id))
        || line
            .alert
            .as_ref()
            .is_some_and(|alert| incident.alert_ids.contains(&alert.id));
    named
        && line.at >= incident.started_at - LEAD_MS
        && incident.resolved_at.is_none_or(|end| line.at <= end)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AddParams {
    pub text: String,
    /// When it happened; now when it is left out.
    pub at: Option<i64>,
    pub called: String,
    pub author: String,
    pub device_id: Option<String>,
    pub alert_id: Option<String>,
    /// An incident to put it into, whatever it is about.
    pub incident_id: Option<String>,
}

pub async fn add(app: &App, params: AddParams) -> AppResult<Value> {
    let now = now_ms();
    let words = text::one_line(&params.text);
    let called = text::one_line(&params.called);
    if words.is_empty() && called.is_empty() {
        return Err(AppError::invalid("write what happened, or whom you called"));
    }
    let length = words.chars().count() + called.chars().count();
    if length > MAX_CHARS {
        return Err(AppError::invalid(format!(
            "a line of the shift log is at most {MAX_CHARS} characters, and this is {length}: \
             put the long version into an incident or a note, and a line about it here"
        ))
        .with_details(json!({"limit": "log_chars", "max": MAX_CHARS, "actual": length})));
    }
    let author = text::name(&params.author)?;
    let at = params.at.unwrap_or(now);
    if at > now + AHEAD_MS {
        return Err(AppError::invalid(
            "the shift log is about what has happened: the time is in the future",
        ));
    }
    if at < 0 {
        return Err(AppError::invalid("that is not the time of a shift"));
    }
    let devices = Devices::load(app)?;
    let known_device = |id: &str| -> AppResult<DeviceRef> {
        devices
            .get(id)
            .map(DeviceRef::from)
            .ok_or_else(|| AppError::not_found(format!("device `{id}`")))
    };
    let mut device = match params.device_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => Some(known_device(id)?),
        None => None,
    };
    let alert = match params.alert_id.as_deref().filter(|id| !id.is_empty()) {
        None => None,
        Some(id) => Some(match sources::alert(app, id).await {
            Ok(Some(alert)) => {
                // A line about an alert is about its device too, unless
                // another one was named.
                if device.is_none() {
                    device = alert
                        .device_id
                        .as_deref()
                        .and_then(|id| known_device(id).ok());
                }
                About {
                    id: id.to_string(),
                    title: alert.title,
                }
            }
            Ok(None) => return Err(AppError::not_found(format!("alert `{id}`"))),
            Err(_) => About {
                id: id.to_string(),
                title: String::new(),
            },
        }),
    };
    let mut line = LogLine {
        id: new_id(),
        at: at.min(now),
        text: words,
        called,
        author,
        device,
        alert,
        incident_ids: Vec::new(),
        created_at: now,
    };
    let named = params.incident_id.filter(|id| !id.is_empty());
    let (line, incidents) = records::transaction(app.store(), |tx| {
        let mut wanted: Vec<String> = Vec::new();
        for target in line.record()?.links {
            for id in tx.linked(Kind::Incident, &target)? {
                let Some(body) = tx.body(Kind::Incident, &id)? else {
                    continue;
                };
                if belongs(&line, &incidents::parse(&body)?) {
                    wanted.push(id);
                }
            }
        }
        wanted.extend(named);
        wanted.sort();
        wanted.dedup();
        let mut changed = Vec::new();
        for id in &wanted {
            let (incident, ()) = incidents::modify_in(tx, id, |incident| {
                incident.absorb(vec![line.entry(now)]);
                Ok(())
            })?;
            changed.push(incident);
        }
        line.incident_ids = wanted;
        tx.put(Kind::ShiftLog, &line.record()?)?;
        Ok((line, changed))
    })?;
    app.publish("ops.log.changed", &line);
    for incident in &incidents {
        app.publish("incidents.changed", &incident.head());
    }
    // Not the words: a line can be taken back, and the trail cannot.
    app.audit(
        "ops.log.add",
        line.device.as_ref().map(|device| device.id.as_str()),
        match line.author.as_str() {
            "" => "Wrote a line in the shift log".to_string(),
            author => format!("{author} wrote a line in the shift log"),
        },
        json!({
            "log_id": line.id,
            "alert_id": line.alert.as_ref().map(|alert| &alert.id),
            "incident_id": line.incident_ids.first(),
            "by": line.author,
        }),
    );
    Ok(serde_json::to_value(&line)?)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListParams {
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub device_id: Option<String>,
    pub alert_id: Option<String>,
    pub query: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

pub fn list(app: &App, params: &ListParams) -> AppResult<Value> {
    let mut links = Vec::new();
    if let Some(id) = params.device_id.as_deref().filter(|id| !id.is_empty()) {
        links.push(format!("device:{id}"));
    }
    if let Some(id) = params.alert_id.as_deref().filter(|id| !id.is_empty()) {
        links.push(format!("alert:{id}"));
    }
    let page = records::page(
        app.store(),
        Kind::ShiftLog,
        &Query {
            words: params
                .query
                .as_deref()
                .map(records::words)
                .unwrap_or_default(),
            links,
            since: params.since,
            until: params.until,
            cursor: params.cursor.clone(),
            limit: params.limit.unwrap_or(100).clamp(1, MAX_PAGE),
            ..Query::default()
        },
    )?;
    Ok(json!({"lines": parse(&page.heads)?, "next_cursor": page.next_cursor}))
}

fn parse(heads: &[String]) -> AppResult<Vec<LogLine>> {
    heads
        .iter()
        .map(|head| serde_json::from_str(head).map_err(AppError::from))
        .collect()
}

/// The lines of a period, oldest first: a shift is read forwards.
pub fn written_in(store: &Store, period: Period) -> AppResult<Vec<LogLine>> {
    let mut lines = parse(&records::all(
        store,
        Kind::ShiftLog,
        Query {
            since: Some(period.since),
            until: Some(period.until),
            ..Query::default()
        },
    )?)?;
    lines.reverse();
    Ok(lines)
}

/// The newest lines that hold every word, for the global search.
pub fn search(store: &Store, words: &[String], limit: usize) -> AppResult<Vec<LogLine>> {
    parse(
        &records::page(
            store,
            Kind::ShiftLog,
            &Query {
                words: words.to_vec(),
                limit,
                ..Query::default()
            },
        )?
        .heads,
    )
}

/// The lines that belong on an incident's timeline, whenever they were
/// written: about one of its devices or alerts, while it was going on.
pub fn entries_for(store: &Store, incident: &Incident, now: i64) -> AppResult<Vec<Entry>> {
    let window = Period {
        since: incident.started_at - LEAD_MS,
        until: incident.window(now).until,
    };
    Ok(written_in(store, window)?
        .iter()
        .filter(|line| belongs(line, incident))
        .map(|line| line.entry(now))
        .collect())
}

pub fn delete(app: &App, id: &str) -> AppResult<Value> {
    let (line, incidents) = records::transaction(app.store(), |tx| {
        let body = tx
            .body(Kind::ShiftLog, id)?
            .ok_or_else(|| AppError::not_found(format!("{WHAT} `{id}`")))?;
        let line: LogLine = serde_json::from_str(&body)?;
        let entry = entry_id(id);
        let mut changed = Vec::new();
        // Not only where it went as it was written: an incident may have
        // taken it up later.
        for incident_id in tx.holding(Kind::Incident, &format!("\"{entry}\""))? {
            let (incident, ()) = incidents::modify_in(tx, &incident_id, |incident| {
                incident.timeline.retain(|known| known.id != entry);
                Ok(())
            })?;
            changed.push(incident);
        }
        tx.delete(Kind::ShiftLog, id)?;
        Ok((line, changed))
    })?;
    app.publish("ops.log.changed", &json!({"id": id, "deleted": true}));
    for incident in &incidents {
        app.publish("incidents.changed", &incident.head());
    }
    app.audit(
        "ops.log.delete",
        line.device.as_ref().map(|device| device.id.as_str()),
        "Took a line out of the shift log",
        // Who wrote it, which need not be who took it out.
        json!({"log_id": id, "at": line.at, "written_by": line.author}),
    );
    Ok(json!({"deleted": true}))
}

#[derive(Debug, Deserialize)]
pub struct IdParams {
    pub id: String,
}

pub fn register(builder: &mut AppBuilder) {
    let router = &mut builder.router;
    router.add("ops.log.add", |app: App, params: AddParams| async move {
        add(&app, params).await
    });
    router.add("ops.log.list", |app: App, params: ListParams| async move {
        list(&app, &params)
    });
    router.add("ops.log.delete", |app: App, params: IdParams| async move {
        delete(&app, &params.id)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn line(called: &str, text: &str) -> LogLine {
        LogLine {
            called: called.into(),
            text: text.into(),
            ..LogLine::default()
        }
    }

    #[test]
    fn a_call_reads_as_whom_and_what_they_said() {
        assert_eq!(line("", "Lights are out").words(), "Lights are out");
        assert_eq!(
            line("the guard", "no light on the rack").words(),
            "Called the guard: no light on the rack"
        );
        assert_eq!(line("the guard", "").words(), "Called the guard");
    }

    #[test]
    fn a_line_belongs_to_what_was_going_on_when_it_was_written() {
        let incident = Incident {
            started_at: 10_000_000,
            resolved_at: Some(20_000_000),
            device_ids: vec!["d1".into()],
            alert_ids: vec!["a1".into()],
            ..Incident::default()
        };
        let about = |device: &str, alert: &str, at: i64| LogLine {
            at,
            device: (!device.is_empty()).then(|| DeviceRef {
                id: device.into(),
                name: device.into(),
                site: String::new(),
                lab: false,
                deleted: false,
            }),
            alert: (!alert.is_empty()).then(|| About {
                id: alert.into(),
                title: String::new(),
            }),
            ..LogLine::default()
        };
        assert!(belongs(&about("d1", "", 15_000_000), &incident));
        assert!(belongs(&about("", "a1", 15_000_000), &incident));
        assert!(
            belongs(&about("d1", "", 10_000_000 - LEAD_MS), &incident),
            "the call that came before anybody opened it"
        );
        assert!(!belongs(&about("d1", "", 9_999_999 - LEAD_MS), &incident));
        assert!(!belongs(&about("d1", "", 20_000_001), &incident));
        assert!(!belongs(&about("d2", "a2", 15_000_000), &incident));
        assert!(!belongs(&about("", "", 15_000_000), &incident));
    }
}
