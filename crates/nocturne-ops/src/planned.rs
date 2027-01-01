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

/// Work that begins a little before its slot is still that work.
const EARLY_MS: i64 = 900_000;

/// The span in which what the work covered was down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Down {
    pub from: i64,
    /// Absent while something it covered is still down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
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
    /// told by itself: it took devices along that this does not cover, it is
    /// another window's, or it began long before. Nobody may read here that
    /// they stayed up.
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
}

/// The planned work of a period, and with every event the slot it belongs to.
pub async fn in_period(
    app: &App,
    devices: &Devices,
    unseen: &Unseen,
    period: Period,
    events: &mut [Event],
) -> Result<Vec<PlannedWork>, Gap> {
    let windows = sources::windows(app).await?;
    let trail = saves(app.store()).map_err(|err| Gap::failed(err.message))?;
    let mut work: Vec<PlannedWork> = Vec::new();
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
        for (from, until) in slots(window, period) {
            let mut slot = slot(window, from, until, &history);
            slot.devices = covered.len();
            let among =
                |ids: &HashSet<String>| covered.iter().filter(|id| ids.contains(**id)).count();
            slot.unwatched = among(&unseen.unwatched);
            slot.not_measured = among(&unseen.not_measured);
            slot.down = claim(&slot, &covered, events);
            slot.also_down = also_down(&slot, &covered, events);
            work.push(slot);
        }
    }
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
fn slots(window: &Window, period: Period) -> Vec<(i64, i64)> {
    let length = window.ends_at - window.starts_at;
    if length <= 0 {
        return Vec::new();
    }
    let touches = |from: i64| from < period.until && from + length > period.since;
    if !window.weekly() {
        return Some((window.starts_at, window.ends_at))
            .filter(|(from, _)| touches(*from))
            .into_iter()
            .collect();
    }
    // The first week whose slot can still reach into the period.
    let first = ((period.since - length - window.starts_at) / WEEK_MS).max(0);
    (first..)
        .map(|week| window.starts_at + week * WEEK_MS)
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

/// Give every event that lies in the slot its name, and say from when to when
/// what the slot covers was down.
fn claim(slot: &PlannedWork, covered: &[&str], events: &mut [Event]) -> Option<Down> {
    let mut down: Option<Down> = None;
    for event in events.iter_mut() {
        if event.planned.is_some() || event.from >= slot.until {
            continue;
        }
        let inside = event
            .devices
            .iter()
            .filter(|part| covered.contains(&part.device.id.as_str()))
            .count();
        if inside == 0 {
            continue;
        }
        let reference = PlannedRef {
            id: slot.id.clone(),
            name: slot.name.clone(),
            from: slot.agreed_from,
        };
        let ran_into_it = event.to.is_none_or(|to| to > slot.agreed_from);
        if inside == event.devices.len() && ran_into_it && event.from >= slot.agreed_from - EARLY_MS
        {
            event.planned = Some(reference);
            down = Some(match down {
                None => Down {
                    from: event.from,
                    to: event.to,
                },
                Some(so_far) => Down {
                    from: so_far.from.min(event.from),
                    to: so_far.to.zip(event.to).map(|(a, b)| a.max(b)),
                },
            });
        } else if event.from >= slot.agreed_from {
            event.partly_planned = Some(reference);
        }
    }
    down
}

/// How many devices of a slot were down while it ran, apart from those whose
/// event [`claim`] gave to it.
fn also_down(slot: &PlannedWork, covered: &[&str], events: &[Event]) -> usize {
    let (own, others): (Vec<&Event>, Vec<&Event>) = events.iter().partition(|event| {
        event
            .planned
            .as_ref()
            .is_some_and(|planned| planned.id == slot.id && planned.from == slot.agreed_from)
    });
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
        if windows.iter().any(|window| window.id == id)
            || last.starts_at >= period.until
            || last.ends_at <= period.since
            // Called off before it began: there was no work.
            || entry.ts < last.starts_at
        {
            continue;
        }
        work.push(PlannedWork {
            id,
            name: trail::quoted(&entry.message).unwrap_or_else(|| name.clone()),
            agreed_from: last.starts_at,
            agreed_until: last.ends_at,
            until: last.ends_at,
            deleted_at: Some(entry.ts),
            ..PlannedWork::default()
        });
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
            },
            Saved {
                at: 30 * MINUTE + 15_000,
                starts_at: 30 * MINUTE,
                ends_at: 36 * MINUTE,
            },
            Saved {
                at: 36 * MINUTE + 33_000,
                starts_at: 30 * MINUTE,
                ends_at: 56 * MINUTE,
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
            &weekly,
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
                &weekly,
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

    #[test]
    fn the_work_ends_when_the_last_device_it_covered_answers_again() {
        let mut found = events(
            &[down("AGG", 31, 6), down("SW1", 31, 7)],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        let slot = slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &[]);
        let down = claim(&slot, &["agg", "sw1", "sw2"], &mut found);
        assert_eq!(
            down,
            Some(Down {
                from: 31 * MINUTE,
                to: Some(38 * MINUTE)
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
        assert_eq!(claim(&slot, &["agg"], &mut found), None);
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

    #[test]
    fn what_was_down_long_before_the_window_is_not_its_work() {
        let mut found = events(&[down("AGG", 1, 60)], &Map::default(), SAME_MINUTES_MS);
        let slot = slot(&window(json!({})), 30 * MINUTE, 36 * MINUTE, &[]);
        assert_eq!(claim(&slot, &["agg"], &mut found), None);
        assert_eq!(
            (
                found[0].planned.is_none(),
                found[0].partly_planned.is_none()
            ),
            (true, true)
        );
        // But it was down while the work ran.
        assert_eq!(also_down(&slot, &["agg"], &found), 1);
        // Begun ten minutes early is still the same work.
        let mut early = events(&[down("AGG", 20, 12)], &Map::default(), SAME_MINUTES_MS);
        assert!(claim(&slot, &["agg"], &mut early).is_some());
        assert_eq!(also_down(&slot, &["agg"], &early), 0, "it is told here");
        // Over before the slot began: not it.
        let mut before = events(&[down("AGG", 20, 5)], &Map::default(), SAME_MINUTES_MS);
        assert_eq!(claim(&slot, &["agg"], &mut before), None);
        assert_eq!(also_down(&slot, &["agg"], &before), 0);
    }
}
