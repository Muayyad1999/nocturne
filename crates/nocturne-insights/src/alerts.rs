//! The alerts about findings, kept to what the findings say.
//!
//! An alert is raised once, by hand of the monitor (`alerts.raise`), and
//! nobody but this feature can end it: the monitor cannot know that a duplex
//! mismatch was repaired. So the alerts are treated as a state to be reached
//! and not as messages to be sent. There is a list of the findings an alert
//! was raised for, a list of the findings that should have one, and after
//! everything that can change either, [`settle`] does the difference.
//!
//! What should have an alert is an open finding at least as severe as
//! `raise_alerts_from`, of a check that is switched on, about a device the
//! scans cover. Everything else follows:
//!
//! * A finding that is over, was dismissed or belongs to a check that was
//!   switched off ends its alert, and the alert says which it was.
//! * `raise_alerts_from` moved up ends the alerts below it at once; moved
//!   down, it raises them for the findings already open.
//! * A finding that became less severe keeps its alert for one more reading.
//!   Its severity is computed anew each time, and one that sits at a boundary
//!   would otherwise ring at every other one. Scanning the same reading twice
//!   says it no louder, as with the end of a finding ([`crate::readings`]).
//! * An alert a person resolved by hand stays resolved for as long as the
//!   finding is unbroken, because the finding is still on the first list. One
//!   that ends and comes back is a new occurrence, and raises a new alert.
//! * A raise or a clear that fails changes no list, so the next scan does it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};

use nocturne_app::{App, AppError, AppResult, inventory};
use serde_json::{Value, json};

use crate::catalogue;
use crate::db::{self, Told};
use crate::model::{Insight, State};
use crate::readings::{ReadAt, Reading};
use crate::settings::{self, Settings};
use crate::words;

/// How the monitor names whoever raised one of ours.
const RULE: &str = "insight: ";
/// The mark that the alerts of versions that kept no list were taken over.
const TAKEN_OVER: &str = "insights.alerts_taken_over";
const DEVICE_GONE: &str = "The device it was about is not in the inventory any more.";
/// How many alerts are asked for at a time…
const PAGE: usize = 500;
/// …and more pages than there are alerts: what is still full after them does
/// not page.
const PAGES: usize = 200;
/// How often a list of several pages is read before it is left to the next
/// scan: it takes an alert that ends during every one of them.
const READINGS: usize = 10;

#[derive(Default)]
pub(crate) struct Alerts {
    /// One at a time: two would raise one alert twice, or end what the other
    /// has just raised.
    settling: tokio::sync::Mutex<()>,
    /// Whether the alerts that were open when this started were looked
    /// through. Once a start: afterwards the list is kept.
    looked_through: AtomicBool,
}

/// What made the lists worth comparing.
#[derive(Clone, Copy, Debug)]
pub(crate) enum After<'a> {
    /// The scan of this time, and when what it went by was read: the one thing
    /// that says anew how severe a finding is, for the findings it saw.
    Scan(i64, &'a ReadAt),
    /// A person or a setting.
    Decision,
}

/// Versions before the list existed raised alerts and kept no record of them.
/// What was open and severe enough then has had its alert, whether it is
/// still firing or somebody resolved it by hand since; raising it again at
/// the first scan after an upgrade would be the one thing nobody asked for.
/// Called before the first scan, so that what that scan opens is not meant —
/// and before the first comparison of any kind, which may be because somebody
/// dismissed a finding or changed a setting before there was a scan.
pub(crate) async fn take_over(app: &App) -> AppResult<()> {
    let state = app.state::<Alerts>();
    let _one_at_a_time = state.settling.lock().await;
    take_over_now(app)
}

fn take_over_now(app: &App) -> AppResult<()> {
    if !app.methods().contains(&"alerts.raise") || app.store().kv_get(TAKEN_OVER)? == Some(true) {
        return Ok(());
    }
    let settings = settings::load(app)?;
    for insight in db::open_from(app.store(), settings.raise_alerts_from)? {
        let told = Told {
            severity: insight.severity,
            below: None,
        };
        db::tell(app.store(), &insight.id, &told)?;
    }
    app.store().kv_set(TAKEN_OVER, &true)
}

/// Bring the alerts in line with the findings. What goes wrong is logged and
/// tried again next time; it never fails what the caller was doing.
pub(crate) async fn settle(app: &App, after: After<'_>) {
    if !app.methods().contains(&"alerts.raise") {
        return;
    }
    let state = app.state::<Alerts>();
    let _one_at_a_time = state.settling.lock().await;
    if let Err(err) = compare(app, &state, after).await {
        tracing::warn!(error = %err.message, "the alerts about findings could not be looked at");
    }
}

async fn compare(app: &App, state: &Alerts, after: After<'_>) -> AppResult<()> {
    take_over_now(app)?;
    let settings = settings::load(app)?;
    let devices: BTreeSet<String> = inventory::list(app, &Default::default())?
        .into_iter()
        .map(|row| row.device.id)
        .collect();
    let wanted: BTreeMap<String, Insight> = db::open_from(app.store(), settings.raise_alerts_from)?
        .into_iter()
        .filter(|insight| {
            switched_on(&settings, &insight.check)
                && devices.contains(&insight.device_id)
                && (settings.include_lab || !insight.lab)
        })
        .map(|insight| (insight.id.clone(), insight))
        .collect();

    let mut failed = 0_usize;
    let mut first_error: Option<AppError> = None;
    let mut note_failure = |err: AppError| {
        failed += 1;
        first_error.get_or_insert(err);
    };

    if !state.looked_through.load(Ordering::Acquire) {
        match left_open(app).await {
            Ok(open) => {
                let told = db::told(app.store())?;
                for (id, severity) in open {
                    if told.contains_key(&id) {
                        continue;
                    }
                    // Nobody kept a record of this one: written down, it is
                    // ended below if nothing stands behind it any more.
                    let severity = wanted.get(&id).map_or(severity, |insight| insight.severity);
                    let told = Told {
                        severity,
                        below: None,
                    };
                    db::tell(app.store(), &id, &told)?;
                }
                state.looked_through.store(true, Ordering::Release);
            }
            Err(err) => note_failure(err),
        }
    }

    let told = db::told(app.store())?;
    for (id, insight) in &wanted {
        match told.get(id) {
            Some(Told { below: None, .. }) => {}
            // It was on its way below the level, and is back above it.
            Some(Told { severity, .. }) => {
                let told = Told {
                    severity: *severity,
                    below: None,
                };
                db::tell(app.store(), id, &told)?;
            }
            None => match raise(app, insight).await {
                Ok(()) => {
                    let told = Told {
                        severity: insight.severity,
                        below: None,
                    };
                    db::tell(app.store(), id, &told)?;
                }
                Err(err) => note_failure(err),
            },
        }
    }
    for (id, told) in &told {
        if wanted.contains_key(id) {
            continue;
        }
        let finding = match db::get(app.store(), id) {
            Ok(insight) => Some(insight),
            Err(err) if err.code == "not_found" => None,
            Err(err) => return Err(err),
        };
        let why = match finding {
            // Findings are kept when they are over, and deleted with their
            // device only.
            None => DEVICE_GONE.to_string(),
            Some(insight) => match why_not(&settings, &insight, told) {
                Why::Ended(why) => why,
                Why::LessSevere(why) => {
                    let After::Scan(at, read_at) = after else {
                        continue;
                    };
                    if insight.last_seen < at {
                        continue;
                    }
                    let reading = Reading::behind(&insight, read_at);
                    match &told.below {
                        None => {
                            let told = Told {
                                severity: told.severity,
                                below: Some(reading),
                            };
                            db::tell(app.store(), id, &told)?;
                            continue;
                        }
                        // Samples and log lines are about now: nothing has to
                        // be read again for the second look.
                        Some(first) if first.is_empty() && reading.is_empty() => {}
                        Some(first) if reading.is_after(first) => {}
                        Some(_) => continue,
                    }
                    why
                }
            },
        };
        match clear(app, id, &why).await {
            Ok(()) => db::untell(app.store(), id)?,
            Err(err) => note_failure(err),
        }
    }
    if let Some(err) = first_error {
        tracing::warn!(
            failed,
            error = %err.message,
            "some alerts about findings could not be raised or ended; the next scan tries again"
        );
    }
    Ok(())
}

fn switched_on(settings: &Settings, check: &str) -> bool {
    // A switch that cannot be read is the user's to put right, and no reason
    // to take an alert away; a check this version does not have is not one
    // anybody can switch on.
    catalogue::get(check).is_some() && (!settings.switch_readable(check) || settings.enabled(check))
}

enum Why {
    Ended(String),
    LessSevere(String),
}

/// Why a finding that had an alert has none now.
fn why_not(settings: &Settings, insight: &Insight, told: &Told) -> Why {
    let level = settings.raise_alerts_from;
    Why::Ended(match insight.state {
        State::Resolved => match &insight.ended {
            Some(ended) => format!("The finding is over: {ended}."),
            None => "The finding is over.".to_string(),
        },
        State::Dismissed => {
            let until = match insight.dismissed_until {
                Some(until) => format!("until {}", words::utc(until)),
                None => "for good".to_string(),
            };
            match &insight.dismiss_note {
                Some(note) => format!("The finding was dismissed {until}: {note}"),
                None => format!("The finding was dismissed {until}."),
            }
        }
        State::Open if !switched_on(settings, &insight.check) => {
            // The setting was written a moment ago, and the finding is about
            // to end for it. Whichever of the two is noticed first, the alert
            // says the same.
            format!("The finding is over: {}.", db::CHECK_OFF)
        }
        State::Open if insight.lab && !settings.include_lab => {
            "Simulated devices are left out of the findings now.".to_string()
        }
        State::Open if told.severity < level => format!(
            "Findings raise an alert from {} up now, and this one is {}.",
            level.as_str(),
            insight.severity.as_str()
        ),
        State::Open if insight.severity < level => {
            return Why::LessSevere(format!(
                "The finding is {} now, and an alert is raised from {} up.",
                insight.severity.as_str(),
                level.as_str()
            ));
        }
        State::Open => DEVICE_GONE.to_string(),
    })
}

/// The insight id is the dedup key, so one problem is one alert however often
/// it is seen.
async fn raise(app: &App, insight: &Insight) -> AppResult<()> {
    let params = json!({
        "rule": format!("{RULE}{}", insight.check),
        "device_id": insight.device_id,
        "instance": insight.subject,
        "severity": insight.severity,
        "title": insight.title,
        "detail": insight.detail,
        "dedup_key": insight.id,
    });
    app.rpc("alerts.raise", params).await.map(drop)
}

/// End an alert. One that is not open — somebody resolved it — is as ended as
/// it can be, and the monitor says so without an error.
async fn clear(app: &App, id: &str, why: &str) -> AppResult<()> {
    match app
        .rpc("alerts.clear", json!({"dedup_key": id, "note": why}))
        .await
    {
        Ok(_) => Ok(()),
        // A monitor that cannot end an alert will not be able to next time.
        Err(err) if err.code == "unknown_method" => Ok(()),
        Err(err) => Err(err),
    }
}

/// The open alerts that carry our name, by finding. Without the method there
/// is nothing to look through.
///
/// The pages count the rows received, so an alert that ends between two of
/// them moves the later ones up and one is passed over — for good, because
/// this is read once a start. A list of more than one page is therefore read
/// again until a reading brings nothing new.
async fn left_open(app: &App) -> AppResult<BTreeMap<String, crate::model::Severity>> {
    let mut ours = BTreeMap::new();
    if !app.methods().contains(&"alerts.list") {
        return Ok(ours);
    }
    for _ in 0..READINGS {
        let known = ours.len();
        let pages = read_open(app, &mut ours).await?;
        if pages == 1 || ours.len() == known {
            return Ok(ours);
        }
    }
    Err(AppError::internal(
        "`alerts.list` had something new at every reading, so it was not read to the end",
    ))
}

/// One reading of the open alerts from the newest to the oldest: how many
/// pages it had.
async fn read_open(
    app: &App,
    ours: &mut BTreeMap<String, crate::model::Severity>,
) -> AppResult<usize> {
    let mut cursor = Value::Null;
    let mut received = 0_usize;
    for page_number in 1..=PAGES {
        let params = json!({"state": "open", "limit": PAGE, "cursor": cursor});
        let answer = app.rpc("alerts.list", params).await?;
        let page = answer.as_array().map(Vec::as_slice).unwrap_or_default();
        for alert in page {
            let rule = alert["rule_name"].as_str().unwrap_or_default();
            let by_a_rule = alert["rule_id"].as_str().is_some();
            if let Some(id) = alert["dedup_key"].as_str()
                && rule.starts_with(RULE)
                && !by_a_rule
            {
                let severity = serde_json::from_value(alert["severity"].clone())
                    .unwrap_or(crate::model::Severity::High);
                ours.insert(id.to_string(), severity);
            }
        }
        if page.len() < PAGE {
            return Ok(page_number);
        }
        received += page.len();
        cursor = Value::String(received.to_string());
    }
    Err(AppError::internal(
        "`alerts.list` kept answering with full pages, so it was not read to the end",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, Finding, Severity};

    /// Between the setting and the end of the findings it ends, a scan that
    /// has just run may compare the lists.
    #[test]
    fn an_alert_ends_in_the_words_of_its_finding_whichever_notices_the_switch_first() {
        let high = Severity::High;
        let finding = Finding::new("duplex_mismatch", "a", "Gi0/1", "Gi0/1 is half duplex");
        let insight = crate::scan::to_insight(&finding, Category::Physical, high, "SW1", false, 1);
        let mut settings = Settings::default();
        settings
            .enabled_checks
            .insert("duplex_mismatch".into(), false);
        let told = Told {
            severity: high,
            below: None,
        };
        let Why::Ended(why) = why_not(&settings, &insight, &told) else {
            panic!("it is not about how severe the finding is");
        };
        assert_eq!(why, format!("The finding is over: {}.", db::CHECK_OFF));
    }
}
