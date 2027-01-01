//! What the last handover told already.
//!
//! Twenty-four alerts that were taken a week ago with "not tonight" are in
//! every handover from then on, and by the third night nobody reads the page
//! they fill. A thing the handover before this one told, and that has not
//! moved since, is therefore marked as known, and the sheet folds it into one
//! line that names where it stands.
//!
//! "Told" is read from what that handover stored, record by record and state
//! by state, never worked out from times: only what somebody could read there
//! may be left out here. What is still going on — an open incident, a device
//! that is down, a change that waits for approval — is never known in this
//! sense, however often it was told.

use std::collections::{HashMap, HashSet};

use nocturne_app::store::Store;
use nocturne_app::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::happened::Event;
use crate::model::{HandoverHead, SavedHandover};
use crate::planned::{Down, PlannedWork};
use crate::records::{self, Kind, Query};
use crate::refs::{AlertRef, ChangeRef, Period};
use crate::sources::Severity;

/// Two readings of one outage may put its beginning and its end this far
/// apart: the store answers in slices whose width depends on the period that
/// is asked for, and two handovers never ask for the same one.
const SAME_MS: i64 = 60_000;

/// Two people who both write about "the last eight hours" chose them a few
/// minutes apart.
const TOGETHER_MS: i64 = 15 * 60_000;

fn same(a: i64, b: i64) -> bool {
    (a - b).abs() <= SAME_MS
}

/// Whether two handovers are about one shift: they share hours, and the other
/// began no earlier than this one.
fn is_beside(other: Period, this: Period) -> bool {
    other.until > this.since && other.since >= this.since - TOGETHER_MS
}

/// The handover before this one, as a handover names it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Last {
    pub id: String,
    pub author: String,
    pub period: Period,
    pub saved_at: i64,
}

/// What it told, by what tells one record from another. Without a last
/// handover all of this is empty and nothing is known.
#[derive(Debug, Default)]
pub struct Before {
    pub last: Option<Last>,
    alerts: HashMap<String, Value>,
    takes: HashSet<(String, i64)>,
    resolved: HashSet<String>,
    changes: HashSet<(String, String)>,
    versions: HashSet<i64>,
    /// When the outages of a device began that were over.
    outages: HashMap<String, Vec<i64>>,
    planned: HashMap<(String, i64), Value>,
    added: HashSet<String>,
    removed: HashSet<(String, i64)>,
    backups: HashSet<(String, String)>,
    jobs: HashSet<String>,
    evidence: HashSet<String>,
    log: HashSet<String>,
}

impl Before {
    /// The handover before one about `period`: the latest that ended before
    /// it and was saved before `saved_before`, other than `not`.
    ///
    /// One that began with this one is not before it but beside it. Two people
    /// who write about the same night want all of it in both, and only the
    /// newest of them calls for whoever comes in: a sheet that says "the other
    /// one has it" would leave that person without the night.
    pub fn find(
        store: &Store,
        period: Period,
        saved_before: i64,
        not: Option<&str>,
    ) -> AppResult<Before> {
        // A handover saved later with an earlier period is rare, and so is
        // more than one of them: a few heads are enough to look past those.
        let page = records::page(
            store,
            Kind::Handover,
            &Query {
                until: Some(period.until),
                limit: 20,
                ..Query::default()
            },
        )?;
        for head in &page.heads {
            let head: HandoverHead = serde_json::from_str(head)?;
            if head.created_at >= saved_before
                || Some(head.id.as_str()) == not
                || is_beside(head.period, period)
            {
                continue;
            }
            let body = records::body(store, Kind::Handover, &head.id)?
                .ok_or_else(|| AppError::not_found(format!("handover `{}`", head.id)))?;
            return Ok(Before::told(&serde_json::from_str(&body)?));
        }
        Ok(Before::default())
    }

    fn told(saved: &SavedHandover) -> Before {
        let rows = |pointer: &str| -> &[Value] {
            saved
                .data
                .pointer(pointer)
                .and_then(Value::as_array)
                .map_or(&[], Vec::as_slice)
        };
        let text = |row: &Value, field: &str| -> String {
            row.get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let number = |row: &Value, field: &str| row.get(field).and_then(Value::as_i64);
        let ids = |pointer: &str| rows(pointer).iter().map(|row| text(row, "id")).collect();
        let mut outages: HashMap<String, Vec<i64>> = HashMap::new();
        for row in rows("/devices/went_down") {
            if row.get("ongoing").and_then(Value::as_bool) == Some(false)
                && let Some(at) = number(row, "at")
            {
                outages.entry(text(row, "id")).or_default().push(at);
            }
        }
        // What planned work has the first part of begins on the sheet where
        // its window ends, and nowhere among the outages as they were read.
        for event in rows("/happened") {
            let parts = event.get("devices").and_then(Value::as_array);
            for part in parts.into_iter().flatten() {
                if part.get("to").is_some_and(Value::is_i64)
                    && let Some(at) = number(part, "at")
                {
                    outages.entry(text(part, "id")).or_default().push(at);
                }
            }
        }
        Before {
            last: Some(Last {
                id: saved.id.clone(),
                author: saved.author.clone(),
                period: saved.period,
                saved_at: saved.created_at,
            }),
            alerts: rows("/alerts/still_open")
                .iter()
                .map(|row| (text(row, "id"), row.clone()))
                .collect(),
            takes: rows("/alerts/taken")
                .iter()
                .filter_map(|row| Some((text(row, "alert_id"), number(row, "at")?)))
                .collect(),
            resolved: ids("/incidents/resolved"),
            changes: rows("/changes/applied")
                .iter()
                .chain(rows("/changes/failed_or_rolled_back"))
                .map(|row| (text(row, "id"), text(row, "state")))
                .collect(),
            versions: rows("/config_changes")
                .iter()
                .filter_map(|row| number(row, "version_id"))
                .collect(),
            outages,
            planned: rows("/planned")
                .iter()
                .filter_map(|row| {
                    Some(((text(row, "id"), number(row, "agreed_from")?), row.clone()))
                })
                .collect(),
            added: ids("/devices/added"),
            removed: rows("/devices/removed")
                .iter()
                .filter_map(|row| Some((text(row, "name"), number(row, "at")?)))
                .collect(),
            backups: rows("/backups/failed")
                .iter()
                .map(|row| (text(row, "device_id"), text(row, "error")))
                .collect(),
            jobs: ids("/jobs_failed"),
            evidence: ids("/evidence/captured"),
            log: ids("/log"),
        }
    }

    /// An open alert that stands exactly where it stood: nobody took it
    /// since, nobody wrote anything new, it is as quiet and as bad as it was.
    pub fn knows_alert(&self, alert: &AlertRef) -> bool {
        self.alerts
            .get(&alert.id)
            .and_then(|row| serde_json::from_value::<AlertRef>(row.clone()).ok())
            .is_some_and(|told| {
                told.state == alert.state
                    && told.severity == alert.severity
                    && told.acked_at == alert.acked_at
                    && told.snoozed_until == alert.snoozed_until
            })
    }

    /// How bad it was called there, when it is worse now.
    pub fn worse_than(&self, alert: &AlertRef) -> Option<Severity> {
        let told = self.alerts.get(&alert.id)?.get("severity")?;
        serde_json::from_value::<Severity>(told.clone())
            .ok()
            .filter(|told| *told < alert.severity)
    }

    pub fn knows_take(&self, alert_id: &str, at: i64) -> bool {
        self.takes.contains(&(alert_id.to_string(), at))
    }

    pub fn knows_resolved(&self, incident_id: &str) -> bool {
        self.resolved.contains(incident_id)
    }

    pub fn knows_change(&self, change: &ChangeRef) -> bool {
        self.changes
            .contains(&(change.id.clone(), change.state.clone()))
    }

    pub fn knows_version(&self, version_id: i64) -> bool {
        self.versions.contains(&version_id)
    }

    /// An event that was over by the end of the last handover and of which
    /// every outage stands there.
    pub fn knows_event(&self, event: &Event) -> bool {
        let Some(last) = &self.last else {
            return false;
        };
        event.to.is_some_and(|to| to <= last.period.until)
            && event.devices.iter().all(|part| {
                self.outages
                    .get(&part.device.id)
                    .is_some_and(|told| told.iter().any(|at| same(*at, part.at)))
            })
    }

    /// Planned work that was over and whose end nobody has moved since.
    pub fn knows_planned(&self, work: &PlannedWork) -> bool {
        let Some(last) = &self.last else {
            return false;
        };
        let Some(told) = self.planned.get(&(work.id.clone(), work.agreed_from)) else {
            return false;
        };
        let over = work.until <= last.period.until
            && work
                .down
                .as_ref()
                .is_none_or(|down| down.to.is_some_and(|to| to <= last.period.until));
        let down: Option<Down> = told
            .get("down")
            .and_then(|down| serde_json::from_value(down.clone()).ok());
        let same_down = match (&down, &work.down) {
            (Some(told), Some(now)) => {
                same(told.from, now.from)
                    && told.goes_on == now.goes_on
                    && match (told.to, now.to) {
                        (Some(told), Some(now)) => same(told, now),
                        (told, now) => told == now,
                    }
            }
            (told, now) => told == now,
        };
        over && told.get("until").and_then(Value::as_i64) == Some(work.until)
            && told.get("deleted_at").and_then(Value::as_i64) == work.deleted_at
            && told.get("also_down").and_then(Value::as_u64).unwrap_or(0) == work.also_down as u64
            && same_down
    }

    pub fn knows_added(&self, device_id: &str) -> bool {
        self.added.contains(device_id)
    }

    pub fn knows_removed(&self, name: &str, at: i64) -> bool {
        self.removed.contains(&(name.to_string(), at))
    }

    pub fn knows_backup(&self, device_id: &str, error: &str) -> bool {
        self.backups
            .contains(&(device_id.to_string(), error.to_string()))
    }

    pub fn knows_job(&self, id: &str) -> bool {
        self.jobs.contains(id)
    }

    pub fn knows_evidence(&self, id: &str) -> bool {
        self.evidence.contains(id)
    }

    pub fn knows_line(&self, id: &str) -> bool {
        self.log.contains(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::happened::Part;
    use crate::refs::DeviceRef;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn alert(state: &str, acked_at: Option<i64>) -> AlertRef {
        AlertRef {
            id: "a1".into(),
            severity: Severity::High,
            worse_than: None,
            title: "SW1 is down".into(),
            state: state.into(),
            started_at: 1_000,
            acked_at,
            ack_note: None,
            snoozed_until: None,
            resolved_at: None,
            device_id: None,
            device: None,
            rule: None,
            lab: false,
        }
    }

    fn event(at: i64, to: Option<i64>) -> Event {
        Event {
            from: at,
            to,
            ongoing: to.is_none(),
            times: 1,
            devices: vec![Part {
                device: DeviceRef {
                    id: "d1".into(),
                    name: "SW1".into(),
                    site: String::new(),
                    lab: false,
                    deleted: false,
                },
                at,
                to,
                down_ms: 60_000,
                ongoing: to.is_none(),
            }],
            ..Event::default()
        }
    }

    fn before(data: Value) -> Before {
        Before::told(&SavedHandover {
            id: "h1".into(),
            author: "Hasan".into(),
            period: Period {
                since: 0,
                until: 10_000_000,
            },
            data,
            ..SavedHandover::default()
        })
    }

    #[test]
    fn without_a_handover_before_it_nothing_is_known() {
        let store = Store::in_memory().unwrap();
        records::ensure_schema(&store).unwrap();
        let before = Before::find(
            &store,
            Period {
                since: 0,
                until: i64::MAX,
            },
            i64::MAX,
            None,
        )
        .unwrap();
        assert_eq!(before.last, None);
        assert!(!before.knows_alert(&alert("firing", None)));
        assert!(!before.knows_event(&event(1_000, Some(2_000))));
    }

    #[test]
    fn an_alert_is_known_until_somebody_moves_it() {
        let before = before(json!({"alerts": {"still_open": [alert("firing", None)]}}));
        assert!(before.knows_alert(&alert("firing", None)));
        // Taken since: who comes in now has to hear that.
        assert!(!before.knows_alert(&alert("acknowledged", Some(5_000))));
        // Worse since.
        let worse = AlertRef {
            severity: Severity::Critical,
            ..alert("firing", None)
        };
        assert!(!before.knows_alert(&worse));
        // Quiet since.
        let quiet = AlertRef {
            snoozed_until: Some(9_000),
            ..alert("firing", None)
        };
        assert!(!before.knows_alert(&quiet));
    }

    #[test]
    fn an_outage_is_known_only_when_it_was_over_by_then() {
        let told = |ongoing: bool| {
            before(json!({"devices": {"went_down": [
                {"id": "d1", "name": "SW1", "at": 1_000, "down_ms": 60_000, "ongoing": ongoing},
            ]}}))
        };
        assert!(told(false).knows_event(&event(1_000, Some(61_000))));
        // Read again for another period it begins some seconds later, and is
        // the same one. Two minutes later is another.
        assert!(told(false).knows_event(&event(9_600, Some(61_000))));
        assert!(!told(false).knows_event(&event(121_000, Some(181_000))));
        // It was still going on when that handover was written, so its end is
        // news; and while it goes on it is never old.
        assert!(!told(true).knows_event(&event(1_000, Some(61_000))));
        assert!(!told(false).knows_event(&event(1_000, None)));
        // Down again since: the same beginning, another end.
        assert!(!told(false).knows_event(&event(1_000, Some(10_000_001))));
    }

    #[test]
    fn the_last_handover_is_the_latest_one_that_was_there_by_then() {
        let store = Store::in_memory().unwrap();
        records::ensure_schema(&store).unwrap();
        const HOUR: i64 = 3_600_000;
        let hours = |since: i64, until: i64| Period {
            since: since * HOUR,
            until: until * HOUR,
        };
        for (id, period, created_at) in [
            ("h1", hours(0, 8), 8 * HOUR + 1),
            ("h2", hours(8, 16), 16 * HOUR + 1),
            ("h3", hours(4, 12), 30 * HOUR),
        ] {
            let saved = SavedHandover {
                id: id.into(),
                period,
                created_at,
                ..SavedHandover::default()
            };
            records::save(
                &store,
                Kind::Handover,
                &records::Record {
                    id: id.into(),
                    sort: period.until,
                    head: serde_json::to_string(&saved.head()).unwrap(),
                    body: serde_json::to_string(&saved).unwrap(),
                    ..records::Record::default()
                },
            )
            .unwrap();
        }
        let last = |period: Period, saved_before: i64, not: Option<&str>| {
            Before::find(&store, period, saved_before, not)
                .unwrap()
                .last
                .map(|last| last.id)
        };
        let late = i64::MAX;
        assert_eq!(last(hours(16, 24), late, None).as_deref(), Some("h2"));
        // Hours that reach back into the shift before, as "the last twelve
        // hours" do: that one is still the one before.
        assert_eq!(last(hours(12, 24), late, None).as_deref(), Some("h2"));
        // One that is being changed is not the one before itself, and what
        // was saved after it did not exist when it was written.
        assert_eq!(
            last(hours(8, 16), 16 * HOUR + 1, Some("h2")).as_deref(),
            Some("h1")
        );
        assert_eq!(last(hours(0, 8), late, None), None);
        // A colleague's of the same shift stands beside this one, also when
        // he chose its beginning some minutes earlier. The one before both of
        // them is the one before this.
        let mine = Period {
            since: 8 * HOUR + 10 * 60_000,
            until: 16 * HOUR + 10 * 60_000,
        };
        assert_eq!(last(mine, 30 * HOUR, None).as_deref(), Some("h1"));
        // A short one that was over when this began is before it, however
        // short it was.
        let after = Period {
            since: 16 * HOUR,
            until: 24 * HOUR,
        };
        assert!(!is_beside(
            Period {
                since: 16 * HOUR - 60_000,
                until: 16 * HOUR,
            },
            after
        ));
    }
}
