//! Planned work, as it was agreed and as it went.
//!
//! A maintenance window is stored with the times it has *now*. Somebody who
//! needs twenty minutes more moves its end, and with that the end everybody
//! had agreed to is gone from the record. The audit trail still has it: every
//! save of a window left its times there. So the agreed end is the one that
//! was in force when the work began, and what came later is an extension.
//!
//! The work's real end is not in any record: it is when the last device it
//! covered answered again.

use std::collections::HashSet;

use nocturne_app::store::{LogEntry, Store};
use nocturne_app::{App, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::happened::{Event, PlannedRef};
use crate::refs::{Devices, Period, is_false};
use crate::sources::{self, Gap, Window};
use crate::trail;

const WEEK_MS: i64 = 7 * 86_400_000;

/// People save a window and pull the cable, or pull it and then save. A save
/// this close after the window's own beginning still says what was agreed.
const JUST_AFTER_MS: i64 = 60_000;

/// Work that begins a little before its slot, or ends a little after it, is
/// still that work. What lies further out is an outage of its own: nobody had
/// agreed to it.
const AROUND_MS: i64 = 900_000;

/// The span in which what the work covered was down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Down {
    pub from: i64,
    /// Absent while something it covered is still down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
    /// Something of it did not answer again at `to`, where the window ended,
    /// and is told as an outage from there on.
    #[serde(skip_serializing_if = "is_false")]
    pub goes_on: bool,
}

/// One slot of planned work inside a period.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlannedWork {
    pub id: String,
    pub name: String,
    pub note: String,
    pub agreed_from: i64,
    /// The end that was in force when it began.
    pub agreed_until: i64,
    /// The end it has now.
    pub until: i64,
    /// When the end was moved, if it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extended_at: Option<i64>,
    /// The window was removed. What it covered went with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<i64>,
    /// How many devices of the inventory it covers.
    pub devices: usize,
    /// How many of those nobody watched in the period, so that whether they
    /// went down is not known.
    #[serde(skip_serializing_if = "is_zero")]
    pub unwatched: usize,
    /// How many of them are past what one handover measures.
    #[serde(skip_serializing_if = "is_zero")]
    pub not_measured: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down: Option<Down>,
    /// How many more of them were down while it ran, in something that is
    /// told by itself: it took devices along that this does not cover, or it
    /// is another window's. Nobody may read here that they stayed up.
    #[serde(skip_serializing_if = "is_zero")]
    pub also_down: usize,
    /// The handover before this one told it already.
    #[serde(skip_serializing_if = "is_false")]
    pub known: bool,
}

fn is_zero(count: &usize) -> bool {
    *count == 0
}

/// The devices of which nobody can say whether they went down.
#[derive(Debug, Default)]
pub struct Unseen {
    /// Nobody watched them, ever or in this period.
    pub unwatched: HashSet<String>,
    /// There are more devices than one handover measures, and these are the
    /// ones past that.
    pub not_measured: HashSet<String>,
}

/// A window's times as one save left them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Saved {
    at: i64,
    starts_at: i64,
    ends_at: i64,
    /// Every week at that time. A save of an earlier version did not write it
    /// down and counts as once.
    weekly: bool,
}

/// The planned work of a period, and with every event the slot it belongs to.
pub async fn in_period(
    app: &App,
    devices: &Devices,
    unseen: &Unseen,
    period: Period,
    events: &mut Vec<Event>,
) -> Result<Vec<PlannedWork>, Gap> {
    let windows = sources::windows(app).await?;
    let trail = saves(app.store()).map_err(|err| Gap::failed(err.message))?;
    let mut found: Vec<(PlannedWork, Vec<&str>)> = Vec::new();
    for window in &windows {
        let covered: Vec<&str> = devices
            .rows()
            .iter()
            .filter(|row| window.covers(&row.device))
            .map(|row| row.device.id.as_str())
            .collect();
        let history: Vec<Saved> = trail
            .iter()
            .filter(|(id, _, _)| *id == window.id)
            .map(|(_, _, saved)| *saved)
            .collect();
        for (from, until) in slots(window.starts_at, window.ends_at, window.weekly(), period) {
            let mut slot = slot(window, from, until, &history);
            slot.devices = covered.len();
            let among =
                |ids: &HashSet<String>| covered.iter().filter(|id| ids.contains(**id)).count();
            slot.unwatched = among(&unseen.unwatched);
            slot.not_measured = among(&unseen.not_measured);
            found.push((slot, covered.clone()));
        }
    }
    claim(&found, events, period.until);
    let mut work: Vec<PlannedWork> = found
        .into_iter()
        .map(|(slot, covered)| PlannedWork {
            down: down_in(&slot, events),
            also_down: also_down(&slot, &covered, events),
            ..slot
        })
        .collect();
    let removed =
        removed(app.store(), &windows, &trail, period).map_err(|err| Gap::failed(err.message))?;
    work.extend(removed);
    work.sort_by(|a, b| {
        a.agreed_from
            .cmp(&b.agreed_from)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(work)
}

/// The slots of a window that touch the period: one, or for a weekly one as
/// many as there are weeks in it.
fn slots(starts_at: i64, ends_at: i64, weekly: bool, period: Period) -> Vec<(i64, i64)> {
    let length = ends_at - starts_at;
    if length <= 0 {
        return Vec::new();
    }
    let touches = |from: i64| from < period.until && from + length > period.since;
    if !weekly {
        return Some((starts_at, ends_at))
            .filter(|(from, _)| touches(*from))
            .into_iter()
            .collect();
    }
    // The first week whose slot can still reach into the period.
    let first = ((period.since - length - starts_at) / WEEK_MS).max(0);
    (first..)
        .map(|week| starts_at + week * WEEK_MS)
        .take_while(|from| *from < period.until)
        .filter(|from| touches(*from))
        .map(|from| (from, from + length))
        .collect()
}

/// The slot somebody means who asks about the window at `now`: the only one,
/// or of a weekly window the one that is on or nearest.
pub fn nearest_slot(window: &Window, now: i64) -> (i64, i64) {
    let length = (window.ends_at - window.starts_at).max(0);
    if !window.weekly() {
        return (window.starts_at, window.ends_at);
    }
    let week = ((now - window.starts_at) / WEEK_MS).max(0);
    let last = window.starts_at + week * WEEK_MS;
    let next = last + WEEK_MS;
    let from = if now - (last + length) > next - now {
        next
    } else {
        last
    };
    (from, from + length)
}

/// One slot with the end that was agreed. `history` is every save of the
/// window that the trail still has, oldest first.
fn slot(window: &Window, from: i64, until: i64, history: &[Saved]) -> PlannedWork {
    let same_slot: Vec<&Saved> = history
        .iter()
        .filter(|saved| {
            saved.starts_at == window.starts_at
                || (window.weekly() && (saved.starts_at - window.starts_at) % WEEK_MS == 0)
        })
        .collect();
    let in_force = same_slot
        .iter()
        .rev()
        .find(|saved| saved.at <= from + JUST_AFTER_MS)
        // Saved for the first time after it had begun: that is what it was
        // agreed as.
        .or(same_slot.first());
    let agreed_until = in_force.map_or(until, |saved| from + (saved.ends_at - saved.starts_at));
    let extended_at = same_slot
        .iter()
        .rev()
        .find(|saved| {
            saved.at > from + JUST_AFTER_MS
                && saved.at < until.max(agreed_until)
                && from + (saved.ends_at - saved.starts_at) != agreed_until
        })
        .map(|saved| saved.at);
    PlannedWork {
        id: window.id.clone(),
        name: window.name.clone(),
        note: window.note.clone(),
        agreed_from: from,
        // Without a save during the slot nothing was moved while it ran: a
        // later one is about next week.
        agreed_until: if extended_at.is_some() {
            agreed_until
        } else {
            until
        },
        until,
        extended_at,
        ..PlannedWork::default()
    }
}

/// Give every event the slot it lies in. One that reaches out of it is cut:
/// its part inside is the work's, and what lies outside stays an outage.
/// `now` is the last moment that is known of what is still down.
fn claim(slots: &[(PlannedWork, Vec<&str>)], events: &mut Vec<Event>, now: i64) {
    // In the order of the night: what lies between two of them did not answer
    // yet when the second began, and is named after that one.
    let mut slots: Vec<&(PlannedWork, Vec<&str>)> = slots.iter().collect();
    slots.sort_by_key(|(slot, _)| slot.agreed_from);
    // Of two windows over the same hours the one that has all of it, before
    // the other cuts it.
    for cutting in [false, true] {
        for (slot, covered) in &slots {
            let mut outside: Vec<Event> = Vec::new();
            for event in events.iter_mut() {
                outside.extend(claim_one(slot, covered, event, now, cutting));
            }
            events.extend(outside);
        }
    }
    events.sort_by_key(|event| event.from);
}

/// The same for one of each. What is left over outside the slot is returned.
fn claim_one(
    slot: &PlannedWork,
    covered: &[&str],
    event: &mut Event,
    now: i64,
    cutting: bool,
) -> Vec<Event> {
    let end = event.to.unwrap_or(now);
    if event.planned.is_some() || event.from >= slot.until || end <= slot.agreed_from {
        return Vec::new();
    }
    let inside = event
        .devices
        .iter()
        .filter(|part| covered.contains(&part.device.id.as_str()))
        .count();
    let reference = || {
        Some(PlannedRef {
            id: slot.id.clone(),
            name: slot.name.clone(),
            from: slot.agreed_from,
        })
    };
    if inside < event.devices.len() {
        if inside > 0 && event.from >= slot.agreed_from {
            event.partly_planned = reference();
        }
        return Vec::new();
    }
    let early = event.from < slot.agreed_from - AROUND_MS;
    let late = end > slot.until + AROUND_MS;
    if !early && !late {
        event.planned = reference();
        return Vec::new();
    }
    if !cutting {
        return Vec::new();
    }
    let from = if early { slot.agreed_from } else { event.from };
    let to = if late { slot.until } else { i64::MAX };
    let Some(mine) = event.between(from, to, now) else {
        return Vec::new();
    };
    let rest = [
        early.then(|| event.between(i64::MIN, from, now)).flatten(),
        late.then(|| event.between(to, i64::MAX, now)).flatten(),
    ];
    *event = Event {
        planned: reference(),
        beside: None,
        ..mine
    };
    rest.into_iter()
        .flatten()
        .map(|part| Event {
            beside: reference(),
            ..part
        })
        .collect()
}

impl PlannedWork {
    /// Whether an event is this slot's.
    pub fn has(&self, event: &Event) -> bool {
        event
            .planned
            .as_ref()
            .is_some_and(|planned| planned.id == self.id && planned.from == self.agreed_from)
    }

    /// Whether one of its events did not end with the window.
    pub fn outlasted_by(&self, event: &Event) -> bool {
        event.goes_on && event.to == Some(self.until)
    }

    /// Whether what one of its events took down was down before it began.
    pub fn preceded_by(&self, event: &Event) -> bool {
        event.from_before && event.from == self.agreed_from
    }
}

/// From when to when what belongs to the slot was down.
fn down_in(slot: &PlannedWork, events: &[Event]) -> Option<Down> {
    events
        .iter()
        .filter(|event| slot.has(event))
        .map(|event| Down {
            from: event.from,
            to: event.to,
            goes_on: slot.outlasted_by(event),
        })
        .reduce(|so_far, next| Down {
            from: so_far.from.min(next.from),
            to: so_far.to.zip(next.to).map(|(a, b)| a.max(b)),
            goes_on: so_far.goes_on || next.goes_on,
        })
}

/// How many devices of a slot were down while it ran, apart from those whose
/// event [`claim`] gave to it.
fn also_down(slot: &PlannedWork, covered: &[&str], events: &[Event]) -> usize {
    let (own, others): (Vec<&Event>, Vec<&Event>) =
        events.iter().partition(|event| slot.has(event));
    let told: HashSet<&str> = own
        .iter()
        .flat_map(|event| &event.devices)
        .map(|part| part.device.id.as_str())
        .collect();
    others
        .iter()
        .flat_map(|event| &event.devices)
        .filter(|part| part.at < slot.until && part.to.is_none_or(|to| to > slot.agreed_from))
        .map(|part| part.device.id.as_str())
        .filter(|id| covered.contains(id) && !told.contains(id))
        .collect::<HashSet<&str>>()
        .len()
}

/// Every save of a window the trail still has: the window's id, the name it
/// was saved under and its times, oldest first.
fn saves(store: &Store) -> AppResult<Vec<(String, String, Saved)>> {
    Ok(trail::entries(store, "maintenance.save", None)?
        .iter()
        .rev()
        .filter_map(|entry| {
            let field = |name: &str| entry.body.as_ref()?.get(name)?.as_i64();
            Some((
                window_id(entry)?,
                trail::quoted(&entry.message).unwrap_or_default(),
                Saved {
                    at: entry.ts,
                    starts_at: field("starts_at")?,
                    ends_at: field("ends_at")?,
                    weekly: entry
                        .body
                        .as_ref()
                        .and_then(|body| body.get("recurring"))
                        .and_then(Value::as_str)
                        == Some("weekly"),
                },
            ))
        })
        .collect())
}

fn window_id(entry: &LogEntry) -> Option<String> {
    entry
        .body
        .as_ref()?
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Windows that were removed during the period or after it, with the times
/// they had. Deleting one is how some people say "we are done".
fn removed(
    store: &Store,
    windows: &[Window],
    saves: &[(String, String, Saved)],
    period: Period,
) -> AppResult<Vec<PlannedWork>> {
    let mut work = Vec::new();
    // A handover of last night is also made this morning, and the window may
    // have been tidied away since: the work was done all the same.
    let since_then = Period {
        since: period.since,
        until: i64::MAX,
    };
    for entry in trail::entries(store, "maintenance.delete", Some(since_then))? {
        let Some(id) = window_id(&entry) else {
            continue;
        };
        let Some((_, name, last)) = saves.iter().rev().find(|(saved, _, _)| *saved == id) else {
            continue;
        };
        if windows.iter().any(|window| window.id == id) {
            continue;
        }
        let name = trail::quoted(&entry.message).unwrap_or_else(|| name.clone());
        for (from, until) in slots(last.starts_at, last.ends_at, last.weekly, period) {
            // Called off before it began: there was no work.
            if entry.ts < from {
                continue;
            }
            work.push(PlannedWork {
                id: id.clone(),
                name: name.clone(),
                agreed_from: from,
                agreed_until: until,
                until,
                deleted_at: Some(entry.ts),
                ..PlannedWork::default()
            });
        }
    }
    Ok(work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::happened::{Map, SAME_MINUTES_MS, WentDown, events};
    use crate::refs::DeviceRef;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    const MINUTE: i64 = 60_000;

    fn window(fields: Value) -> Window {
        let mut row = json!({"id": "w1", "name": "Fibre cleaning", "starts_at": 30 * MINUTE,
                             "ends_at": 36 * MINUTE, "scope": {"sites": ["Building B"]}});
        for (key, value) in fields.as_object().unwrap() {
            row[key] = value.clone();
        }
        serde_json::from_value(row).unwrap()
    }

    fn saved(at: i64, from: i64, to: i64) -> Saved {
        Saved {
            at: at * MINUTE,
            starts_at: from * MINUTE,
            ends_at: to * MINUTE,
            weekly: false,
        }
    }

    fn down(name: &str, at: i64, minutes: i64) -> WentDown {
        WentDown {
            device: DeviceRef {
                id: name.to_lowercase(),
                name: name.into(),
                site: "Building B".into(),
                lab: false,
                deleted: false,
            },
            at: at * MINUTE,
            down_ms: minutes * MINUTE,
            ongoing: false,
            from: String::new(),
        }
    }

    #[test]
    fn the_agreed_end_is_the_one_in_force_when_the_work_began() {
        // Planned for later, moved to half past a moment after half past, and
        // given twenty minutes more when it ran over: the tester's night.
        let history = [
            Saved {
                at: 9 * MINUTE,
                starts_at: 44 * MINUTE,
                ends_at: 54 * MINUTE,
                weekly: false,
            },
            Saved {
                at: 30 * MINUTE + 15_000,
                starts_at: 30 * MINUTE,
                ends_at: 36 * MINUTE,
                weekly: false,
            },
            Saved {
                at: 36 * MINUTE + 33_000,
                starts_at: 30 * MINUTE,
                ends_at: 56 * MINUTE,
                weekly: false,
            },
        ];
        let window = window(json!({"ends_at": 56 * MINUTE}));
        let slot = slot(&window, 30 * MINUTE, 56 * MINUTE, &history);
        assert_eq!(slot.agreed_until, 36 * MINUTE);
        assert_eq!(slot.until, 56 * MINUTE);
        assert_eq!(slot.extended_at, Some(36 * MINUTE + 33_000));
    }

    #[test]
    fn a_window_nobody_touched_while_it_ran_was_not_extended() {
        // Its end was moved the day before: that is what was agreed.
        let history = [saved(-900, 30, 33), saved(-800, 30, 36)];
        let slot = slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &history);
        assert_eq!((slot.agreed_until, slot.extended_at), (36 * MINUTE, None));
        // And with nothing left in the trail, its times are what is known.
        let bare = super::slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &[]);
        assert_eq!((bare.agreed_until, bare.extended_at), (36 * MINUTE, None));
    }

    #[test]
    fn a_weekly_window_has_one_slot_for_every_week_of_the_period() {
        let weekly = window(json!({"recurring": "weekly"}));
        let slots = slots(
            weekly.starts_at,
            weekly.ends_at,
            weekly.weekly(),
            Period {
                since: WEEK_MS,
                until: 3 * WEEK_MS,
            },
        );
        assert_eq!(
            slots,
            [
                (WEEK_MS + 30 * MINUTE, WEEK_MS + 36 * MINUTE),
                (2 * WEEK_MS + 30 * MINUTE, 2 * WEEK_MS + 36 * MINUTE),
            ]
        );
        // The slot that is running when the period begins belongs to it, the
        // one that ended as it began does not, and none lies before the first.
        let running = |since: i64| {
            super::slots(
                weekly.starts_at,
                weekly.ends_at,
                weekly.weekly(),
                Period {
                    since,
                    until: since + MINUTE,
                },
            )
            .len()
        };
        assert_eq!(running(WEEK_MS + 35 * MINUTE), 1);
        assert_eq!(running(WEEK_MS + 36 * MINUTE), 0);
        assert_eq!(running(-WEEK_MS + 31 * MINUTE), 0);
    }

    #[test]
    fn a_question_about_a_weekly_window_is_about_the_nearest_week() {
        let hour = 60 * MINUTE;
        let weekly = window(json!({
            "starts_at": 10 * WEEK_MS, "ends_at": 10 * WEEK_MS + hour, "recurring": "weekly",
        }));
        let slot = |week: i64| (week * WEEK_MS, week * WEEK_MS + hour);
        for (now, week) in [
            // Before the first one ever, during one, just after it, and when
            // the next is nearer than the last.
            (9 * WEEK_MS, 10),
            (12 * WEEK_MS + 5 * MINUTE, 12),
            (12 * WEEK_MS + 2 * hour, 12),
            (13 * WEEK_MS - hour, 13),
        ] {
            assert_eq!(nearest_slot(&weekly, now), slot(week), "{now}");
        }
        let once = window(json!({"starts_at": 1_000, "ends_at": 2_000}));
        assert_eq!(nearest_slot(&once, 50 * WEEK_MS), (1_000, 2_000));
    }

    /// Every one of these slots against these events, a day later.
    fn claimed(slot: &PlannedWork, covered: &[&str], events: &mut Vec<Event>) -> Option<Down> {
        claim(
            &[(slot.clone(), covered.to_vec())],
            events,
            24 * 60 * MINUTE,
        );
        down_in(slot, events)
    }

    #[test]
    fn the_work_ends_when_the_last_device_it_covered_answers_again() {
        let mut found = events(
            &[down("AGG", 31, 6), down("SW1", 31, 7)],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        let slot = slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &[]);
        let down = claimed(&slot, &["agg", "sw1", "sw2"], &mut found);
        assert_eq!(
            down,
            Some(Down {
                from: 31 * MINUTE,
                to: Some(38 * MINUTE),
                goes_on: false,
            })
        );
        assert_eq!(
            found[0].planned.as_ref().map(|planned| &planned.name),
            Some(&"Fibre cleaning".to_string())
        );
    }

    #[test]
    fn a_device_the_window_forgot_is_not_hidden_behind_it() {
        let mut found = events(
            &[down("AGG", 31, 6), down("SW1", 31, 7)],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        let slot = slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &[]);
        assert_eq!(claimed(&slot, &["agg"], &mut found), None);
        assert_eq!(found[0].planned, None);
        assert_eq!(
            found[0]
                .partly_planned
                .as_ref()
                .map(|planned| planned.id.as_str()),
            Some("w1")
        );
        // And the window does not say of the one it has that it stayed up.
        assert_eq!(also_down(&slot, &["agg"], &found), 1);
        assert_eq!(also_down(&slot, &["sw2"], &found), 0);
    }

    /// From, until, whose, and at which ends it is cut, in minutes.
    fn pieces(events: &[Event]) -> Vec<(i64, Option<i64>, &str, bool, bool)> {
        events
            .iter()
            .map(|event| {
                (
                    event.from / MINUTE,
                    event.to.map(|to| to / MINUTE),
                    match (&event.planned, &event.beside) {
                        (Some(_), None) => "the work",
                        (None, Some(_)) => "an outage beside it",
                        (None, None) => "an outage",
                        (Some(_), Some(_)) => "told twice",
                    },
                    event.from_before,
                    event.goes_on,
                )
            })
            .collect()
    }

    #[test]
    fn an_outage_partly_outside_its_window_is_cut_where_the_window_begins_and_ends() {
        let slot = slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &[]);
        let beside = "an outage beside it";
        let one = |at: i64, minutes: i64| {
            let mut found = events(
                &[down("AGG", at, minutes)],
                &Map::default(),
                SAME_MINUTES_MS,
            );
            let work = claimed(&slot, &["agg"], &mut found);
            // Whoever reads the work is not told of it a second time.
            assert_eq!(also_down(&slot, &["agg"], &found), 0);
            (work, found)
        };
        let (work, found) = one(1, 60);
        assert_eq!(
            pieces(&found),
            [
                (1, Some(30), beside, false, true),
                (30, Some(36), "the work", true, true),
                (36, Some(61), beside, true, false),
            ]
        );
        // Every minute of it is told, and none of them twice.
        assert_eq!(
            found.iter().map(|event| event.longest_ms).sum::<i64>(),
            60 * MINUTE
        );
        assert_eq!(
            work,
            Some(Down {
                from: 30 * MINUTE,
                to: Some(36 * MINUTE),
                goes_on: true,
            })
        );
        // Out at one end only: long before it, or long after it.
        assert_eq!(
            pieces(&one(1, 33).1),
            [
                (1, Some(30), beside, false, true),
                (30, Some(34), "the work", true, false),
            ]
        );
        assert_eq!(
            pieces(&one(31, 60).1),
            [
                (31, Some(36), "the work", false, true),
                (36, Some(91), beside, true, false),
            ]
        );
        // A few minutes before and after belong to the work itself.
        assert_eq!(
            pieces(&one(20, 30).1),
            [(20, Some(50), "the work", false, false)]
        );
        // Over before the slot began, or begun after it: not its work.
        assert_eq!(pieces(&one(20, 5).1)[0].2, "an outage");
        assert_eq!(pieces(&one(36, 5).1)[0].2, "an outage");

        // Still down a day later: the work is over, and the outage is not.
        let mut still = [down("AGG", 31, 24 * 60 - 31)];
        still[0].ongoing = true;
        let mut found = events(&still, &Map::default(), SAME_MINUTES_MS);
        claimed(&slot, &["agg"], &mut found);
        assert_eq!(
            pieces(&found),
            [
                (31, Some(36), "the work", false, true),
                (36, None, beside, true, false),
            ]
        );
        assert!(found[1].ongoing && found[1].devices[0].ongoing);
    }

    #[test]
    fn of_two_windows_the_one_that_has_all_of_it_gets_it() {
        let slots = [(30, 36), (30, 90)].map(|(from, until)| {
            let slot = slot(&window(json!({})), from * MINUTE, until * MINUTE, &[]);
            (slot, vec!["agg"])
        });
        let mut found = events(&[down("AGG", 31, 55)], &Map::default(), SAME_MINUTES_MS);
        let mut slots = slots.to_vec();
        slots[1].0.id = "long".into();
        claim(&slots, &mut found, 24 * 60 * MINUTE);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].planned.as_ref().unwrap().id, "long");
    }

    #[test]
    fn what_lies_between_two_windows_is_named_after_the_one_that_follows() {
        // Down from the first minute to the hundredth, through both of them.
        // The list has them as they were made, the later one first.
        let mut slots = [("second", 60, 70), ("first", 30, 36)].map(|(id, from, until)| {
            let mut slot = slot(&window(json!({})), from * MINUTE, until * MINUTE, &[]);
            slot.id = id.into();
            (slot, vec!["agg"])
        });
        for _ in 0..2 {
            let mut found = events(&[down("AGG", 1, 99)], &Map::default(), SAME_MINUTES_MS);
            claim(&slots, &mut found, 24 * 60 * MINUTE);
            let id = |of: &Option<PlannedRef>| of.as_ref().map(|slot| slot.id.clone());
            let told: Vec<(i64, String)> = found
                .iter()
                .map(|event| {
                    let whose = match (id(&event.planned), id(&event.beside)) {
                        (Some(work), None) => work,
                        (None, Some(work)) => format!("beside the {work}"),
                        other => panic!("{other:?}"),
                    };
                    (event.from / MINUTE, whose)
                })
                .collect();
            assert_eq!(
                told,
                [
                    (1, "beside the first"),
                    (30, "first"),
                    // It "did not answer yet when the second began".
                    (36, "beside the second"),
                    (60, "second"),
                    (70, "beside the second"),
                ]
                .map(|(from, whose)| (from, whose.to_string()))
            );
            slots.reverse();
        }
    }
}
