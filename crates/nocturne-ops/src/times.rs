//! When an incident began, when it was mitigated and when it was over.
//!
//! Somebody writes an incident down after they have dealt with it. The
//! moment of their click is not when the power came back, and a length worked
//! out from clicks is worth nothing in a report. So the three times can be
//! said, when the state changes and afterwards ([`place`]); what the records
//! know of them is offered to whoever says them ([`look`]); and how each was
//! set is kept, so that a review can tell a typed time from a recorded one.

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use serde::Serialize;
use serde_json::{Value, json};

use crate::model::{Incident, State, TimeFrom, TimeSet, Times};
use crate::reach::{self, Resolution, Series};
use crate::refs::{DeviceRef, Devices, Ref};
use crate::sources::{self, Unavailable};

/// A browser's clock may be a little ahead of the server's.
const AHEAD_MS: i64 = 120_000;
const MINUTE_MS: i64 = 60_000;
/// How long before the incident's beginning a device may have stopped
/// answering and still be what it was opened for: an alert waits for several
/// polls, and people look before they write.
pub(crate) const LEAD_MS: i64 = 30 * MINUTE_MS;
/// What a day of raw samples is read in, roughly.
const DAY_STEP_MS: i64 = 20_000;
/// The most moments one answer offers. More than that is a device that comes
/// and goes, and then the latest ones are the ones to choose from.
const MAX_MOMENTS: usize = 40;

// ------------------------------------------------------------ setting them

/// The times somebody gave.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Given {
    pub started: Option<i64>,
    pub mitigated: Option<i64>,
    pub resolved: Option<i64>,
}

impl Given {
    pub fn any(&self) -> bool {
        self.started.or(self.mitigated).or(self.resolved).is_some()
    }
}

/// The three times as they are after a change.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub started: i64,
    pub mitigated: Option<i64>,
    pub resolved: Option<i64>,
    pub times: Times,
}

/// `at` brought to `floor` when it lies in the same minute and was given
/// without its seconds: "04:06" is no claim that it was before 04:06:30.
fn settle(at: i64, floor: i64) -> i64 {
    if at < floor && at % MINUTE_MS == 0 && floor - at < MINUTE_MS {
        floor
    } else {
        at
    }
}

/// A time somebody gave, unless it has not come yet.
pub fn not_ahead(at: i64, what: &str, now: i64) -> AppResult<i64> {
    if at > now + AHEAD_MS {
        return Err(AppError::invalid(format!("{what} lies in the future"))
            .with_details(json!({"limit": "future", "at": at})));
    }
    if at <= 0 {
        return Err(AppError::invalid(format!("{what} is not a time")));
    }
    Ok(at)
}

fn in_order(earlier: (&str, &str, i64), later: (&str, &str, i64)) -> AppResult<()> {
    if earlier.2 <= later.2 {
        return Ok(());
    }
    Err(AppError::invalid(format!(
        "{} of an incident cannot lie before {}",
        later.1, earlier.1
    ))
    .with_details(json!({
        "limit": "order",
        "earlier": earlier.0, "earlier_at": earlier.2,
        "later": later.0, "later_at": later.2,
    })))
}

/// How a time somebody gave is known: a record that holds exactly this
/// moment vouches for it, otherwise it is their word.
pub fn known_by(at: i64, by: &str, moments: &[Moment], now: i64) -> TimeSet {
    let record = moments.iter().find(|moment| moment.at == at);
    TimeSet {
        from: match record {
            Some(_) => TimeFrom::Record,
            None => TimeFrom::Typed,
        },
        set_at: now,
        by: by.to_string(),
        reference: record.and_then(|moment| moment.reference.clone()),
        what: record.map(|moment| moment.text.clone()),
    }
}

/// Nobody said when: the moment it was written down.
pub fn by_the_clock(by: &str, now: i64) -> TimeSet {
    TimeSet {
        from: TimeFrom::Clock,
        set_at: now,
        by: by.to_string(),
        reference: None,
        what: None,
    }
}

/// Where the three times stand when the incident goes to `state` with what
/// somebody gave. Nothing is changed when it is refused.
pub fn place(
    incident: &Incident,
    state: State,
    given: Given,
    by: &str,
    moments: &[Moment],
    now: i64,
) -> AppResult<Placed> {
    let mut out = Placed {
        started: incident.started_at,
        mitigated: incident.mitigated_at,
        resolved: incident.resolved_at,
        times: incident.times.clone(),
    };
    if let Some(at) = given.started
        && at != incident.started_at
    {
        out.started = not_ahead(at, "the beginning", now)?;
        out.times.started = Some(known_by(at, by, moments, now));
    }
    let not_reached = |what: &str, state: &str| {
        AppError::invalid(format!(
            "an incident that is not {state} has no time of {what}: set the state with it"
        ))
    };
    if given.resolved.is_some() && state != State::Resolved {
        return Err(not_reached("its end", "resolved"));
    }
    if given.mitigated.is_some() && state == State::Open {
        return Err(not_reached("its mitigation", "mitigated"));
    }

    // One that was only the moment of a click: it says that it was mitigated
    // by then, and nothing of when.
    let loose = incident
        .times
        .mitigated
        .as_ref()
        .is_none_or(|set| set.from == TimeFrom::Clock);
    let mitigated = match given.mitigated {
        Some(at) if Some(at) != incident.mitigated_at => {
            let at = settle(not_ahead(at, "the mitigation", now)?, out.started);
            Some((at.min(now.max(out.started)), known_by(at, by, moments, now)))
        }
        _ => None,
    };
    if let Some((at, set)) = &mitigated {
        out.mitigated = Some(*at);
        out.times.mitigated = Some(set.clone());
    }
    match state {
        State::Open => {
            out.mitigated = None;
            out.resolved = None;
            out.times.mitigated = None;
            out.times.resolved = None;
        }
        State::Mitigated => {
            out.resolved = None;
            out.times.resolved = None;
            if out.mitigated.is_none() {
                out.mitigated = Some(now.max(out.started));
                out.times.mitigated = Some(by_the_clock(by, now));
            }
        }
        State::Resolved => {
            let was = incident.resolved_at;
            match given.resolved {
                Some(at) if Some(at) != was => {
                    let mut at = settle(not_ahead(at, "the end", now)?, out.started);
                    if mitigated.is_some() || !loose {
                        at = settle(at, out.mitigated.unwrap_or(at));
                    }
                    let at = at.min(now.max(out.started));
                    out.resolved = Some(at);
                    out.times.resolved = Some(known_by(at, by, moments, now));
                }
                _ if was.is_none() => {
                    let floor = out.started.max(out.mitigated.unwrap_or(out.started));
                    out.resolved = Some(now.max(floor));
                    out.times.resolved = Some(by_the_clock(by, now));
                }
                _ => {}
            }
            // Nobody ever said when it was mitigated: then it was by the end.
            let came_with_the_end = was.is_some()
                && incident.mitigated_at == was
                && incident.times.mitigated == incident.times.resolved;
            let follows = match incident.mitigated_at {
                None => true,
                Some(_) if came_with_the_end => true,
                Some(at) => loose && Some(at) > out.resolved,
            };
            if mitigated.is_none() && follows {
                out.mitigated = out.resolved;
                out.times.mitigated = out.times.resolved.clone();
            }
        }
    }

    let started = ("started", "its beginning", out.started);
    let mitigated = out.mitigated.map(|at| ("mitigated", "its mitigation", at));
    let resolved = out.resolved.map(|at| ("resolved", "its end", at));
    for (earlier, later) in [
        (Some(started), resolved),
        (Some(started), mitigated),
        (mitigated, resolved),
    ] {
        if let (Some(earlier), Some(later)) = (earlier, later) {
            in_order(earlier, later)?;
        }
    }
    Ok(out)
}

// ------------------------------------------------------- what records know

/// What a moment can be of an incident.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Means {
    /// Something stopped or was raised.
    Began,
    /// Something answered again or ended.
    Ended,
    /// Somebody did something, which can be either.
    Done,
}

/// A moment a record holds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Moment {
    pub at: i64,
    pub means: Means,
    /// What happened then, as the end of "when …".
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none", rename = "ref")]
    pub reference: Option<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<DeviceRef>,
    /// The record is this coarse: old samples are kept in 5-minute steps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within_ms: Option<i64>,
}

/// Something the incident names that has not come back.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StillDown {
    #[serde(flatten)]
    pub device: DeviceRef,
    /// Since when it has not answered.
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Titled {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GoingOn {
    pub devices: Vec<StillDown>,
    pub alerts: Vec<Titled>,
}

/// Everything the incident names is well again.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Over {
    /// When the last of it was.
    pub since: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub within_ms: Option<i64>,
    /// How many devices answer and how many alerts have ended.
    pub devices: usize,
    pub alerts: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct Look {
    /// Oldest first.
    pub moments: Vec<Moment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over: Option<Over>,
    pub going_on: GoingOn,
    /// Watched, and nobody has asked them lately.
    pub not_known: Vec<DeviceRef>,
    /// Nobody ever asked them.
    pub unwatched: Vec<DeviceRef>,
    pub unavailable: Vec<Unavailable>,
}

/// What the samples say about one device.
enum Seen {
    Never,
    NotLately,
    Answers,
    DownSince(i64),
}

struct Spell {
    from: i64,
    to: Option<i64>,
}

/// From when to when the device did not answer. An end is the first answer
/// somebody got, not a guess at when it could have answered.
fn spells(series: &Series) -> Vec<Spell> {
    let mut spells: Vec<Spell> = Vec::new();
    let mut down = false;
    for point in &series.points {
        // A step of a roll-up can hold both: whichever is news.
        let (answered, silent) = (point.max >= 0.5, point.min < 0.5);
        if down && answered {
            down = false;
            if let Some(spell) = spells.last_mut() {
                spell.to = Some(point.ts);
            }
        } else if !down && silent {
            down = true;
            spells.push(Spell {
                from: point.ts,
                to: None,
            });
        }
    }
    spells
}

/// The sample itself inside the step that `at` is the beginning of: a day is
/// read in steps of seconds, and "since 04:22:27" is the poll's own time.
fn sharpen(app: &App, device_id: &str, at: i64, step: i64, answered: bool) -> AppResult<i64> {
    if step <= 1 {
        return Ok(at);
    }
    let Some(id) = reach::series_id(app.store(), device_id)? else {
        return Ok(at);
    };
    let close = reach::read(app.store(), id, at, at + step)?;
    Ok(close
        .points
        .iter()
        .find(|point| point.ts >= at && (point.max >= 0.5) == answered)
        .map_or(at, |point| point.ts))
}

/// Everything the records know about when this incident began and ended, and
/// how the things it names are now.
pub async fn look(app: &App, incident: &Incident) -> AppResult<Look> {
    let now = now_ms();
    let devices = Devices::load(app)?;
    let mut out = Look::default();
    let (mut answering, mut ended) = (0, 0);

    for id in &incident.alert_ids {
        match sources::alert(app, id).await {
            Ok(Some(alert)) => {
                let moment = |at, means, what: &str| Moment {
                    at,
                    means,
                    text: format!("“{}” {what}", alert.title),
                    reference: Some(Ref::new("alert", alert.id.clone())),
                    device: alert.device_id.as_deref().map(|id| devices.reference(id)),
                    within_ms: None,
                };
                out.moments
                    .push(moment(alert.started_at, Means::Began, "was raised"));
                match alert.resolved_at {
                    Some(at) => {
                        ended += 1;
                        out.moments.push(moment(at, Means::Ended, "ended"));
                    }
                    None if alert.is_open() => out.going_on.alerts.push(Titled {
                        id: alert.id.clone(),
                        title: alert.title.clone(),
                    }),
                    None => {}
                }
            }
            // Deleted: it says nothing about when, and it does not go on.
            Ok(None) => {}
            Err(gap) => {
                out.unavailable.push(gap.for_section("alerts"));
                break;
            }
        }
    }

    for id in &incident.change_ids {
        match sources::change(app, id).await {
            Ok(Some(change)) => {
                for target in &change.targets {
                    let Some(at) = target
                        .result
                        .as_ref()
                        .filter(|result| result.touched_device())
                        .and_then(|result| result.finished())
                    else {
                        continue;
                    };
                    let device = devices.reference(&target.device_id);
                    let state = target.result.as_ref().map(|result| result.state.as_str());
                    let text = match state {
                        Some("applied") => {
                            format!("“{}” was applied on {}", change.title, device.name)
                        }
                        Some("rolled_back") => {
                            format!("“{}” was taken back on {}", change.title, device.name)
                        }
                        _ => format!("“{}” ended on {}", change.title, device.name),
                    };
                    out.moments.push(Moment {
                        at,
                        means: Means::Done,
                        text,
                        reference: Some(Ref::new("change", change.id.clone())),
                        device: Some(device),
                        within_ms: None,
                    });
                }
            }
            Ok(None) => {}
            Err(gap) => {
                out.unavailable.push(gap.for_section("changes"));
                break;
            }
        }
    }

    // A resolved one is over: what its devices did weeks later is not about
    // it. What they did until shortly after somebody wrote the end down is.
    let until = match incident.resolved_at {
        None => now,
        Some(at) => {
            let said = incident
                .times
                .resolved
                .as_ref()
                .map_or(at, |set| set.set_at);
            now.min(said.max(at).saturating_add(LEAD_MS))
        }
    };
    let since = (incident.started_at - LEAD_MS).min(until);
    for id in &incident.device_ids {
        let Some(row) = devices.get(id) else {
            continue;
        };
        let name = &row.device.name;
        let device = DeviceRef::from(row);
        let mut seen = Seen::Never;
        if let Some((series, analysis)) = reach::of_device(app, &row.device, since, until + 1)? {
            let within = (series.resolution != Resolution::Raw).then_some(series.bucket_ms);
            let spells = spells(&series);
            // Old samples are kept in steps, and there is nothing inside one.
            let step = match series.resolution {
                Resolution::Raw => series.bucket_ms,
                _ => 0,
            };
            let first = series.points.first().map(|point| point.ts);
            for spell in &spells {
                // Down when this begins to look: since when is further back.
                let from = match first == Some(spell.from) {
                    true => reach::began(app, &row.device, spell.from)?,
                    false => spell.from,
                };
                let from = match from == spell.from {
                    true => sharpen(app, id, from, step, false)?,
                    // That was read in steps of a day's samples.
                    false if step > 0 => sharpen(app, id, from, DAY_STEP_MS, false)?,
                    false => from,
                };
                out.moments.push(Moment {
                    at: from,
                    means: Means::Began,
                    text: format!("{name} stopped answering"),
                    reference: None,
                    device: Some(device.clone()),
                    within_ms: within,
                });
                if let Some(to) = spell.to {
                    let at = sharpen(app, id, to, step, true)?;
                    // One that was over before it began is not its end.
                    if at >= incident.started_at {
                        out.moments.push(Moment {
                            at,
                            means: Means::Ended,
                            text: format!("{name} answered again"),
                            reference: None,
                            device: Some(device.clone()),
                            within_ms: within,
                        });
                    }
                }
            }
            let step = series.bucket_ms.max(analysis.asked_every_ms);
            seen = match series.points.last() {
                Some(last) if until - last.ts <= step * 5 / 2 => match spells.last() {
                    Some(spell) if spell.to.is_none() => Seen::DownSince(spell.from),
                    _ => Seen::Answers,
                },
                _ => Seen::NotLately,
            };
        }
        match seen {
            Seen::Never => out.unwatched.push(device),
            Seen::NotLately => out.not_known.push(device),
            Seen::Answers => answering += 1,
            Seen::DownSince(at) => out.going_on.devices.push(StillDown { device, at }),
        }
    }

    out.moments
        .sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.text.cmp(&b.text)));
    let last = out
        .moments
        .iter()
        .rev()
        .find(|moment| moment.means == Means::Ended && moment.at >= incident.started_at);
    let all_known =
        out.not_known.is_empty() && out.unavailable.iter().all(|gap| gap.section != "alerts");
    let well = out.going_on.devices.is_empty() && out.going_on.alerts.is_empty();
    if let Some(last) = last
        && incident.state.is_open()
        && all_known
        && well
    {
        out.over = Some(Over {
            since: last.at,
            within_ms: last.within_ms,
            devices: answering,
            alerts: ended,
        });
    }
    let too_many = out.moments.len().saturating_sub(MAX_MOMENTS);
    out.moments.drain(..too_many);
    Ok(out)
}

/// `incidents.times`.
pub async fn of_incident(app: &App, incident: &Incident) -> AppResult<Value> {
    Ok(serde_json::to_value(look(app, incident).await?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nocturne_app::store::Point;
    use pretty_assertions::assert_eq;

    /// 04:06:30 of some day.
    const BEGAN: i64 = 86_400_000 * 20_000 + 4 * 3_600_000 + 6 * MINUTE_MS + 30_000;
    const NOW: i64 = BEGAN + 4 * 3_600_000;

    fn incident() -> Incident {
        Incident {
            started_at: BEGAN,
            ..Incident::default()
        }
    }

    fn end(at: i64) -> Given {
        Given {
            resolved: Some(at),
            ..Given::default()
        }
    }

    fn set(placed: &Placed) -> Incident {
        Incident {
            state: if placed.resolved.is_some() {
                State::Resolved
            } else {
                State::Mitigated
            },
            started_at: placed.started,
            mitigated_at: placed.mitigated,
            resolved_at: placed.resolved,
            times: placed.times.clone(),
            ..incident()
        }
    }

    #[test]
    fn the_length_of_an_incident_is_from_what_happened_and_not_from_the_clicks() {
        let over = BEGAN + 957_000;
        let placed = place(&incident(), State::Resolved, end(over), "Hasan", &[], NOW).unwrap();
        assert_eq!(
            (placed.mitigated, placed.resolved),
            (Some(over), Some(over))
        );
        let how = placed.times.resolved.unwrap();
        assert_eq!(
            (how.from, how.by.as_str(), how.set_at),
            (TimeFrom::Typed, "Hasan", NOW)
        );

        // Said by nobody, it is the moment of the click, and says so.
        let placed = place(
            &incident(),
            State::Resolved,
            Given::default(),
            "Hasan",
            &[],
            NOW,
        )
        .unwrap();
        assert_eq!(placed.resolved, Some(NOW));
        assert_eq!(placed.times.resolved.unwrap().from, TimeFrom::Clock);
    }

    #[test]
    fn a_time_that_a_record_holds_is_known_by_the_record() {
        let over = BEGAN + 957_123;
        let moments = [Moment {
            at: over,
            means: Means::Ended,
            text: "B-AGG answered again".into(),
            reference: Some(Ref::new("alert", "a1")),
            device: None,
            within_ms: None,
        }];
        let placed = place(
            &incident(),
            State::Resolved,
            end(over),
            "Hasan",
            &moments,
            NOW,
        )
        .unwrap();
        let how = placed.times.resolved.unwrap();
        assert_eq!(how.from, TimeFrom::Record);
        assert_eq!(how.what.as_deref(), Some("B-AGG answered again"));
        assert_eq!(how.reference, Some(Ref::new("alert", "a1")));
    }

    #[test]
    fn times_are_taken_in_their_order_only_and_never_ahead_of_now() {
        let refused = |state, given| {
            place(&incident(), state, given, "", &[], NOW)
                .unwrap_err()
                .details
                .unwrap_or(Value::Null)
        };
        let before = refused(State::Resolved, end(BEGAN - MINUTE_MS));
        assert_eq!(
            before,
            json!({"limit": "order", "earlier": "started", "earlier_at": BEGAN,
                   "later": "resolved", "later_at": BEGAN - MINUTE_MS})
        );
        assert_eq!(
            refused(State::Resolved, end(NOW + 3_600_000))["limit"],
            "future"
        );
        let both = Given {
            mitigated: Some(BEGAN + 3_600_000),
            resolved: Some(BEGAN + 1_800_000),
            ..Given::default()
        };
        assert_eq!(refused(State::Resolved, both)["earlier"], "mitigated");
        // A time of a state it has not reached is not quietly dropped.
        assert_eq!(
            place(&incident(), State::Open, end(NOW), "", &[], NOW)
                .unwrap_err()
                .code,
            "invalid"
        );
        // A clock that runs a minute ahead is not the future.
        let placed = place(
            &incident(),
            State::Resolved,
            end(NOW + MINUTE_MS),
            "",
            &[],
            NOW,
        );
        assert_eq!(placed.unwrap().resolved, Some(NOW));
    }

    #[test]
    fn a_time_typed_without_seconds_is_not_before_what_happened_in_that_minute() {
        let typed = BEGAN - 30_000;
        let placed = place(&incident(), State::Resolved, end(typed), "", &[], NOW).unwrap();
        assert_eq!(placed.resolved, Some(BEGAN));
        // The minute before is before.
        assert!(
            place(
                &incident(),
                State::Resolved,
                end(typed - MINUTE_MS),
                "",
                &[],
                NOW
            )
            .is_err()
        );
    }

    #[test]
    fn a_mitigation_nobody_gave_a_time_for_moves_with_the_end_and_one_somebody_gave_does_not() {
        let clicked = place(
            &incident(),
            State::Mitigated,
            Given::default(),
            "",
            &[],
            NOW - 60 * MINUTE_MS,
        )
        .unwrap();
        let over = BEGAN + 900_000;
        let placed = place(&set(&clicked), State::Resolved, end(over), "", &[], NOW).unwrap();
        assert_eq!(placed.mitigated, Some(over));

        let given = Given {
            mitigated: Some(BEGAN + 3_600_000),
            ..Given::default()
        };
        let said = place(&incident(), State::Mitigated, given, "", &[], NOW).unwrap();
        let refused = place(&set(&said), State::Resolved, end(over), "", &[], NOW).unwrap_err();
        assert_eq!(refused.details.unwrap()["earlier"], "mitigated");

        // It came with the end, so it goes with the end, later as well.
        let first = place(&incident(), State::Resolved, end(over), "", &[], NOW).unwrap();
        let moved = place(
            &set(&first),
            State::Resolved,
            end(over + 600_000),
            "",
            &[],
            NOW,
        )
        .unwrap();
        assert_eq!(moved.mitigated, Some(over + 600_000));
    }

    #[test]
    fn a_spell_ends_with_the_first_answer_and_one_without_an_answer_goes_on() {
        let point = |ts, value: f64| Point {
            ts,
            min: value,
            avg: value,
            max: value,
        };
        let series = Series {
            points: vec![
                point(0, 1.0),
                point(60, 0.0),
                point(120, 0.0),
                point(190, 1.0),
                point(240, 0.0),
            ],
            bucket_ms: 1,
            resolution: Resolution::Raw,
        };
        assert_eq!(
            spells(&series)
                .iter()
                .map(|spell| (spell.from, spell.to))
                .collect::<Vec<_>>(),
            [(60, Some(190)), (240, None)]
        );
    }
}
