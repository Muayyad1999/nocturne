//! What an incident would be, before somebody opens it.
//!
//! The proposal says what is known and no more: an alert about one device is
//! trouble with one device. That the campus is down is for a person to say.

use std::collections::HashSet;

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use serde::{Deserialize, Serialize};

use crate::handover;
use crate::happened::{Event, WentDown};
use crate::model::{IncidentHead, Severity};
use crate::reach;
use crate::records::{self, Kind, Query};
use crate::refs::{DeviceRef, Devices};
use crate::settings;
use crate::sources::{self, Alert, Severity as AlertSeverity, Unavailable};
use crate::text;
use crate::times::{LEAD_MS, Titled};

/// How long after the alert the others may still go: they hang behind it, and
/// each is asked in its own turn.
const AFTER_MS: i64 = 15 * 60_000;

#[derive(Debug, Serialize)]
pub struct Proposal {
    pub title: String,
    pub started_at: i64,
    pub severity: Severity,
    /// Why this severity, in a sentence.
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceRef>,
    /// What stopped answering together with it. Offered, never added.
    pub together: Vec<DeviceRef>,
    /// The incidents that are open for this alert already.
    pub already: Vec<Titled>,
    pub unavailable: Vec<Unavailable>,
}

/// The devices that stopped answering in the same minutes as one of `of`, at
/// the same site or plugged into the same device, around the moment `around`.
///
/// Empty when none of `of` stopped answering then: an alert about a full disk
/// has nothing to do with a switch of the same site that was restarted.
pub async fn together(
    app: &App,
    devices: &Devices,
    of: &[String],
    around: i64,
) -> AppResult<Vec<DeviceRef>> {
    let (since, until) = (around - LEAD_MS, now_ms().min(around + AFTER_MS) + 1);
    let most = settings::get(app)?.availability_max_devices;
    let mut went: Vec<WentDown> = Vec::new();
    let mut slowest = 0;
    // Its own first: an inventory longer than the limit still has them.
    let own = of.iter().filter_map(|id| devices.get(id));
    let others = devices
        .rows()
        .iter()
        .filter(|row| !of.contains(&row.device.id));
    for row in own.chain(others).take(most) {
        let Some((_, analysis)) = reach::of_device(app, &row.device, since, until)? else {
            continue;
        };
        for outage in &analysis.outages {
            slowest = slowest.max(analysis.asked_every_ms);
            went.push(WentDown {
                device: DeviceRef::from(row),
                at: outage.start,
                down_ms: outage.down_ms,
                ongoing: outage.ongoing,
                from: String::new(),
            });
        }
    }
    if !went.iter().any(|down| of.contains(&down.device.id)) {
        return Ok(Vec::new());
    }
    let events = handover::events_of(app, &went, slowest).await;
    let nearest = |event: &&Event| (event.from - around).abs();
    let event = events
        .iter()
        .filter(|event| of.iter().any(|id| event.has(id)))
        .min_by_key(nearest);
    let mut seen: HashSet<&str> = of.iter().map(String::as_str).collect();
    Ok(event
        .into_iter()
        .flat_map(|event| &event.devices)
        .filter(|part| seen.insert(part.device.id.as_str()))
        .map(|part| part.device.clone())
        .collect())
}

/// How much hangs on it, going by what is known: one device, or several.
fn severity(alert: AlertSeverity, others: usize) -> Severity {
    match (alert, others) {
        (_, 1..) => Severity::Sev2,
        (AlertSeverity::Low | AlertSeverity::Info, 0) => Severity::Sev4,
        (_, 0) => Severity::Sev3,
    }
}

pub async fn of_alert(app: &App, alert: &Alert, devices: &Devices) -> AppResult<Proposal> {
    let mut unavailable = Vec::new();
    let of: Vec<String> = alert.device_id.iter().cloned().collect();
    let found = match together(app, devices, &of, alert.started_at).await {
        Ok(found) => found,
        Err(err) => {
            unavailable.push(sources::Gap::failed(err.message).for_section("devices"));
            Vec::new()
        }
    };
    let severity = severity(alert.severity, found.len());
    let why = match found.len() {
        0 if !unavailable.is_empty() => {
            "What else stopped answering then could not be read.".to_string()
        }
        0 if of.is_empty() => "The alert names no device.".to_string(),
        0 if severity == Severity::Sev4 => "One device, and the alert is a low one.".to_string(),
        0 => "One device. Nothing else stopped answering with it.".to_string(),
        others => format!(
            "{} stopped answering in the same minutes.",
            text::counted(others, "other device", "other devices")
        ),
    };
    let heads = records::all(
        app.store(),
        Kind::Incident,
        Query {
            links: vec![format!("alert:{}", alert.id)],
            ..Query::default()
        },
    )?;
    let mut already = Vec::new();
    for head in &heads {
        let head: IncidentHead = serde_json::from_str(head)?;
        if head.state.is_open() {
            already.push(Titled {
                id: head.id,
                title: head.title,
            });
        }
    }
    Ok(Proposal {
        title: alert.title.clone(),
        started_at: alert.started_at,
        severity,
        why,
        device: alert.device_id.as_deref().map(|id| devices.reference(id)),
        together: found,
        already,
        unavailable,
    })
}

#[derive(Debug, Deserialize)]
pub struct ProposeParams {
    pub alert_id: String,
}

/// `incidents.propose`.
pub async fn propose(app: &App, params: ProposeParams) -> AppResult<Proposal> {
    let alert = sources::alert(app, &params.alert_id)
        .await
        .map_err(sources::Gap::into_error)?
        .ok_or_else(|| AppError::not_found(format!("alert `{}`", params.alert_id)))?;
    of_alert(app, &alert, &Devices::load(app)?).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn one_device_is_never_proposed_as_many_people_who_cannot_work() {
        use AlertSeverity::{Critical, High, Info, Low, Medium};
        for alert in [Critical, High, Medium] {
            assert_eq!(severity(alert, 0), Severity::Sev3, "{alert:?}");
        }
        for alert in [Low, Info] {
            assert_eq!(severity(alert, 0), Severity::Sev4, "{alert:?}");
        }
        for alert in [Critical, High, Medium, Low, Info] {
            assert_eq!(severity(alert, 11), Severity::Sev2, "{alert:?}");
        }
    }
}
