//! One alert for an address with two holders.
//!
//! Insights finds some of these too, from the same tables. Whoever speaks
//! first speaks: a conflict waits here for a moment, and when Insights has a
//! finding about the same address by then, this file keeps quiet. What
//! Insights cannot see — an address that goes back and forth behind a single
//! router — is said here.
//!
//! An alert is raised when a conflict opens and cleared when it is over. It is
//! never raised a second time while the conflict lasts, because every raise
//! counts as one more occurrence, and one that a person has closed by hand
//! would come back with every reading.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use nocturne_app::{App, AppResult, inventory};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::model::{Conflict, Holder, ObservationKind, Settings};
use crate::{clock, conflicts, db, identity, prefixes};

/// What was said about which conflict, as a document a conflict. It outlives
/// a restart, or every start would tell everything again.
const TOLD: &str = "ipam.told";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Told {
    id: String,
    scope: String,
    ip: String,
    /// When the conflict was first seen here.
    since: i64,
    raised: bool,
}

#[derive(Default)]
pub struct Alerts {
    /// Two at a time would both find a conflict that nobody has told yet.
    settling: tokio::sync::Mutex<()>,
    /// When somebody will look again, so that ten syncs leave one timer.
    next_look: Mutex<Option<i64>>,
}

/// Raise what has opened and clear what is over.
pub async fn settle(app: &App, settings: &Settings) -> AppResult<()> {
    let state = app.state::<Alerts>();
    let _one_at_a_time = state.settling.lock().await;
    let store = app.store();
    let clock = clock::look(app)?;
    if clock.doubt.is_some() {
        // What is old and what has lasted is not known. What is open stays
        // open, and nothing is said that may not be so.
        return Ok(());
    }
    let now = clock.now;
    let entries = prefixes::load(app)?;
    let all = conflicts::duplicates(app, settings, &entries)?;
    let open: BTreeMap<&str, &Conflict> = all
        .iter()
        .filter(|conflict| settings.alert_on_duplicates && conflict.dismissed.is_none())
        .map(|conflict| (conflict.id.as_str(), conflict))
        .collect();
    let known: BTreeMap<String, Told> = store
        .list::<Told>(TOLD)?
        .into_iter()
        .map(|told| (told.id.clone(), told))
        .collect();

    for told in known.values() {
        if open.contains_key(told.id.as_str()) {
            continue;
        }
        if told.raised {
            let still_there = all.iter().find(|conflict| conflict.id == told.id);
            let note = why_over(app, settings, told, still_there)?;
            let cleared = app
                .rpc("alerts.clear", json!({"dedup_key": told.id, "note": note}))
                .await;
            if let Err(err) = cleared
                && err.code != "unknown_method"
            {
                // Forgetting it now would leave the alert open for good.
                tracing::warn!(conflict = %told.id, %err, "ipam: an alert that is over could not be cleared");
                continue;
            }
        }
        store.delete(TOLD, &told.id)?;
    }

    let mut look_again: Option<i64> = None;
    for (id, conflict) in open {
        let told = match known.get(id) {
            Some(told) if told.raised => continue,
            // First seen on a day that is not here yet: the clock was ahead,
            // and this would be told on that day.
            Some(told) if told.since > now => {
                let told = Told {
                    since: now,
                    ..told.clone()
                };
                store.put(TOLD, id, &told)?;
                told
            }
            Some(told) => told.clone(),
            None => {
                let told = Told {
                    id: id.to_string(),
                    scope: conflict.scope.clone(),
                    ip: conflict.subject.clone(),
                    since: now,
                    raised: false,
                };
                store.put(TOLD, id, &told)?;
                told
            }
        };
        let due = told.since + i64::from(settings.alert_delay_ms);
        if now < due {
            look_again = Some(look_again.map_or(due, |at| at.min(due)));
            continue;
        }
        if insights_said_it(app, conflict).await {
            continue;
        }
        match raise(app, conflict).await {
            Ok(()) => store.put(
                TOLD,
                id,
                &Told {
                    raised: true,
                    ..told
                },
            )?,
            // Nobody keeps alerts here. The conflict is on the screen.
            Err(err) if err.code == "unknown_method" => {}
            Err(err) => {
                tracing::warn!(conflict = %id, %err, "ipam: an alert could not be raised");
            }
        }
    }
    if let Some(at) = look_again {
        look_later(app, at);
    }
    Ok(())
}

/// Come back when the oldest conflict has waited long enough.
fn look_later(app: &App, at: i64) {
    let state = app.state::<Alerts>();
    {
        let mut next = state
            .next_look
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if next.is_some_and(|planned| planned <= at) {
            return;
        }
        *next = Some(at);
    }
    let later = app.clone();
    app.spawn("ipam.alerts", async move {
        let wait = u64::try_from(at - clock::now(&later)).unwrap_or(0) + 1;
        tokio::time::sleep(Duration::from_millis(wait)).await;
        {
            let state = later.state::<Alerts>();
            let mut next = state
                .next_look
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // Only this timer's own turn is over; an earlier one may have been
            // set since.
            if *next == Some(at) {
                *next = None;
            }
        }
        // Boxed, because this is where `settle` started from.
        let settled: std::pin::Pin<Box<dyn Future<Output = AppResult<()>> + Send>> =
            Box::pin(async move {
                let settings = crate::api::config(&later)?;
                settle(&later, &settings).await
            });
        if let Err(err) = settled.await {
            tracing::debug!(%err, "ipam: the conflicts could not be looked at again");
        }
    });
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Findings {
    insights: Vec<Finding>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Finding {
    device_id: String,
    subject: String,
    state: String,
}

/// Has Insights a finding about this address, open or put aside?
async fn insights_said_it(app: &App, conflict: &Conflict) -> bool {
    let answer = app
        .rpc(
            "insights.list",
            json!({
                "check": "duplicate_ip",
                "query": conflict.subject,
                "state": "any",
                "include_lab": true,
                "limit": 100,
            }),
        )
        .await;
    let Ok(answer) = answer else {
        return false;
    };
    let found: Findings = serde_json::from_value(answer).unwrap_or_default();
    found.insights.iter().any(|finding| {
        finding.state != "resolved"
            // `10.1.1.1` and `10.1.1.1 (ARP)`, and not `10.1.1.10`.
            && finding.subject.split(' ').next() == Some(conflict.subject.as_str())
            && scope_of(app, &finding.device_id) == Some(conflict.scope.clone())
    })
}

/// The namespace a device of the inventory lives in.
fn scope_of(app: &App, device_id: &str) -> Option<String> {
    let device = inventory::get(app, device_id).ok()?;
    Some(crate::collected::scope_of(&device))
}

async fn raise(app: &App, conflict: &Conflict) -> AppResult<()> {
    let mut holders: Vec<Holder> = conflict
        .involved
        .iter()
        .filter_map(|side| side.holder.clone())
        .collect();
    identity::find_ports(app, &conflict.scope, &mut holders, None).await;
    let configured = holders
        .iter()
        .all(|holder| holder.kind == ObservationKind::Interface);
    // The device whose table shows it, if it is still there to be named: a
    // lab's device keeps the alert as quiet as everything else of a lab.
    let device_id = conflict
        .involved
        .iter()
        .filter_map(|side| side.device_id.clone())
        .find(|id| inventory::get(app, id).is_ok());
    let mut detail = vec![conflict.detail.clone()];
    detail.extend(holders.iter().map(whereabouts));
    app.rpc(
        "alerts.raise",
        json!({
            "rule": "ipam: duplicate_ip",
            "device_id": device_id,
            "instance": conflict.subject,
            // As Insights rates the same two cases.
            "severity": if configured { "critical" } else { "high" },
            "title": format!("{} has two holders", conflict.subject),
            "detail": detail.join("\n"),
            "dedup_key": conflict.id,
        }),
    )
    .await?;
    Ok(())
}

/// Where to go and look for one of the two.
fn whereabouts(holder: &Holder) -> String {
    let who = identity::label(holder);
    match (&holder.port, &holder.port_unknown) {
        (Some(port), _) => {
            let vlan = port
                .vlan
                .map(|vlan| format!(", VLAN {vlan}"))
                .unwrap_or_default();
            if port.kind == "access" {
                format!("{who} is on {} {}{vlan}", port.device, port.interface)
            } else {
                format!(
                    "{who} is somewhere behind {} {}{vlan}",
                    port.device, port.interface
                )
            }
        }
        (None, Some(why)) => format!("{who}: {why}"),
        (None, None) => who,
    }
}

/// Why an alert ends. "Resolved" means three different things here, and only
/// one of them is that somebody has repaired it.
fn why_over(
    app: &App,
    settings: &Settings,
    told: &Told,
    conflict: Option<&Conflict>,
) -> AppResult<String> {
    if !settings.alert_on_duplicates {
        return Ok("Alerts about addresses with two holders were switched off".to_string());
    }
    if let Some(aside) = conflict.and_then(|conflict| conflict.dismissed.as_ref()) {
        let by = aside
            .by
            .as_ref()
            .map(|by| format!(" by {by}"))
            .unwrap_or_default();
        return Ok(format!("The conflict was put aside{by}"));
    }
    let shown = db::observations_of_ip(app.store(), &told.scope, &told.ip)?
        .into_iter()
        .filter(|sighting| sighting.current)
        .count();
    Ok(if shown > 0 {
        "It is over: the tables show one holder".to_string()
    } else {
        "No table shows the address any more".to_string()
    })
}
