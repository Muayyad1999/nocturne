//! Whether the clock of this computer can be believed.
//!
//! An empty battery sends a computer to an old year, and a typing mistake to
//! a coming one. Everything this feature keeps for some time — who had an
//! address, a conflict put aside until a day, a sighting that grows old — is
//! measured with that clock, so a wrong one would end or delete what nobody
//! can bring back. Three rules follow.
//!
//! * **A clock that is surely wrong decides nothing.** It is surely wrong when
//!   it says a time before this version was made, or more than a day before
//!   the newest reading on record ([`Doubt`]). Until it is right nothing is
//!   added to the history, moved in it or struck off, no stay ends and no
//!   alert is raised or cleared. Tables read meanwhile say who is there now
//!   and not since when.
//! * **A jump ahead is believed when it has lasted.** An application that was
//!   closed for a month and a clock that is a month ahead look the same. What
//!   grows old therefore goes on from the time before the jump for a week
//!   ([`Clock::ageing`]).
//! * **Which of the two was wrong, only a person knows.** "It was ahead for a
//!   while" and "it is behind now" leave the same rows behind. Nothing moves
//!   until somebody says that the clock is right now ([`confirm`]), and that
//!   can be taken back ([`undo`]).

use std::sync::atomic::{AtomicI64, Ordering};

use chrono::{Local, TimeZone};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use serde::{Deserialize, Serialize};

use crate::holders::{self, DAY_MS, HOUR_MS};
use crate::{collected, conflicts, db, sync};

/// The day this version was made: 2027-01-01, 00:00 UTC. No clock that says an
/// earlier time is right. To be moved on with every release; a test says so
/// when the version number has changed and this has not.
pub const MADE: i64 = 1_798_761_600_000;

/// How far before the newest reading on record the clock may be. A time zone
/// set wrong and a correction over the network are hours, and the history
/// simply waits for them.
const MAY_BE_BEHIND: i64 = DAY_MS;

/// A step that is longer than this since the last look is a jump: nobody
/// knows whether the time has passed.
const A_JUMP: i64 = 7 * DAY_MS;

/// How long a jump, or what somebody said about the clock, has to last before
/// anything grows old by it. So long it can be taken back.
const BELIEVED_AFTER: i64 = 7 * DAY_MS;

/// What the clock said when it was last believed.
const KEPT: &str = "ipam.clock";
/// What was moved when somebody said that the clock is right now.
const MOVED: &str = "ipam.clock.moved";

/// Where "now" comes from. A test moves it; nothing else does.
#[derive(Debug, Default)]
pub struct ClockState {
    ahead_by: AtomicI64,
    /// Whether the last sync doubted the clock, for the screen to hear when
    /// that changes.
    doubted: std::sync::atomic::AtomicBool,
}

pub fn now(app: &App) -> i64 {
    now_ms() + app.state::<ClockState>().ahead_by.load(Ordering::Relaxed)
}

/// Have the clock of this application be wrong by so much. For tests.
#[doc(hidden)]
pub fn be_wrong_by(app: &App, ms: i64) {
    app.state::<ClockState>()
        .ahead_by
        .store(ms, Ordering::Relaxed);
}

/// Take note of what a sync found. `true` when that is news.
pub fn is_news(app: &App, doubted: bool) -> bool {
    app.state::<ClockState>()
        .doubted
        .swap(doubted, Ordering::Relaxed)
        != doubted
}

/// Why the clock is not believed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Doubt {
    /// The time this computer's clock says it is.
    pub says: i64,
    /// The newest reading on record. `None` when there is none, and the clock
    /// is merely earlier than this version of the application.
    pub on_record: Option<i64>,
    /// The clock may be right, and the readings of later times may have been
    /// made while it was wrong: `ipam.clock.confirm` says so.
    pub can_confirm: bool,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    last: Option<i64>,
    #[serde(default)]
    held: Option<Held>,
}

/// What grows old does so by `at`, until the clock has reached `until`
/// without another jump.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Held {
    at: i64,
    until: i64,
}

/// One look at the clock.
#[derive(Clone, Debug)]
pub struct Clock {
    /// What it says, right or wrong.
    pub now: i64,
    pub doubt: Option<Doubt>,
    kept: Kept,
    next: Kept,
}

impl Clock {
    /// The time by which things grow old. It is never one that may turn out
    /// not to have come yet.
    pub fn ageing(&self) -> i64 {
        match (self.next.held, &self.doubt) {
            (Some(held), _) => held.at,
            (None, None) => self.now,
            (None, Some(_)) => self.next.last.unwrap_or(self.now),
        }
    }

    /// What to write down as the time of something that happens now.
    pub fn present(&self) -> i64 {
        if self.doubt.is_some() {
            self.ageing()
        } else {
            self.now
        }
    }

    /// Remember that the clock was believed at this time.
    pub fn keep(&self, app: &App) -> AppResult<()> {
        if self.doubt.is_some() {
            return Ok(());
        }
        let settled = |moved: Moved| moved.way_back.finished;
        if self.next.held.is_none() && app.store().kv_get(MOVED)?.is_some_and(settled) {
            app.store().kv_delete(MOVED)?;
            holders::forget_the_way_back(app.store())?;
        }
        let step = self.next.last.unwrap_or(0) - self.kept.last.unwrap_or(0);
        if self.next.held != self.kept.held || !(0..HOUR_MS).contains(&step) {
            app.store().kv_set(KEPT, &self.next)?;
        }
        Ok(())
    }
}

pub fn look(app: &App) -> AppResult<Clock> {
    Ok(judge(
        app.store().kv_get(KEPT)?.unwrap_or_default(),
        holders::newest_reading(app.store())?,
        now(app),
    ))
}

/// The time by which things grow old, for a question asked between two syncs.
pub fn ageing(app: &App) -> AppResult<i64> {
    Ok(look(app)?.ageing())
}

fn judge(kept: Kept, newest: Option<i64>, now: i64) -> Clock {
    let on_record = newest.filter(|newest| now < newest - MAY_BE_BEHIND);
    // A database that has never asked this was last right at its last reading.
    let last = kept.last.or(newest);
    if now < MADE || on_record.is_some() {
        return Clock {
            now,
            doubt: Some(doubt(now, on_record)),
            next: Kept { last, ..kept },
            kept,
        };
    }
    let held = match last {
        Some(last) if now - last > A_JUMP => Some(Held {
            at: last,
            until: now + BELIEVED_AFTER,
        }),
        _ => kept.held.filter(|held| now < held.until),
    };
    Clock {
        now,
        doubt: None,
        next: Kept {
            last: Some(now),
            held,
        },
        kept,
    }
}

fn doubt(now: i64, on_record: Option<i64>) -> Doubt {
    let earlier_than = match on_record {
        Some(newest) => format!("what is on record ({})", day(newest)),
        None => format!("the day this version was made ({})", day(MADE)),
    };
    Doubt {
        says: now,
        on_record,
        can_confirm: on_record.is_some() && now >= MADE,
        detail: format!(
            "This computer's clock says {}, earlier than {earlier_than}. Nothing is added to the \
             history until it is right.",
            day(now)
        ),
    }
}

/// A day as people write it, on this computer's own calendar.
fn day(at: i64) -> String {
    Local.timestamp_millis_opt(at).single().map_or_else(
        || "a day no calendar has".to_string(),
        |at| at.format("%-d %B %Y").to_string(),
    )
}

/// What was moved when somebody said that the clock is right now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub at: i64,
    /// How far back the newest of it went.
    pub by_ms: i64,
    /// Who had an address, by the number of stays whose times changed.
    pub holders: u64,
    pub readings: u64,
    pub detail: String,
    way_back: WayBack,
}

/// The marks as they were.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct WayBack {
    clock: Kept,
    marks: sync::Marks,
    newest_holder: i64,
    put_aside: Vec<serde_json::Value>,
    /// Every time was moved. What an older version kept was.
    #[serde(default = "yes")]
    finished: bool,
}

fn yes() -> bool {
    true
}

/// What a person gets to see of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MovedRow {
    pub at: i64,
    pub by_ms: i64,
    pub holders: u64,
    pub readings: u64,
    pub detail: String,
}

impl From<Moved> for MovedRow {
    fn from(moved: Moved) -> MovedRow {
        MovedRow {
            at: moved.at,
            by_ms: moved.by_ms,
            holders: moved.holders,
            readings: moved.readings,
            detail: moved.detail,
        }
    }
}

/// What was moved and can still be taken back.
pub fn moved(app: &App) -> AppResult<Option<MovedRow>> {
    Ok(app.store().kv_get::<Moved>(MOVED)?.map(MovedRow::from))
}

/// Somebody says that the clock is right now and the later times were wrong:
/// move them back to where they can have been.
pub fn confirm(app: &App) -> AppResult<MovedRow> {
    sync::alone(app, || {
        let store = app.store();
        // A power cut in the middle of the last one left times that are half
        // moved. They go back before anybody looks: with all of them moved
        // nothing is left to doubt, and what is half moved is no way back.
        if let Some(half) = store
            .kv_get::<Moved>(MOVED)?
            .filter(|moved| !moved.way_back.finished)
        {
            take_back(app, &half)?;
        }
        let clock = look(app)?;
        let Some(doubt) = &clock.doubt else {
            return Err(AppError::conflict(
                "nothing on record is later than this computer's clock: there is nothing to move",
            ));
        };
        let Some(newest) = doubt.on_record.filter(|_| doubt.can_confirm) else {
            return Err(AppError::conflict(format!(
                "this computer's clock says {}, and this version was made on {}: set the clock \
                 first",
                day(clock.now),
                day(MADE)
            )));
        };
        let (stays, looks) = holders::later_than(store, clock.now)?;
        // The note first and the times after it: whatever stops this, what was
        // moved can be taken back.
        let mut moved = Moved {
            at: clock.now,
            by_ms: newest - clock.now,
            holders: stays,
            readings: looks,
            detail: format!(
                "Somebody said that the clock is right. What was on record for later, up to {}, \
                 was moved to before {}.",
                day(newest),
                day(clock.now)
            ),
            way_back: WayBack {
                newest_holder: holders::keep_a_way_back(store, clock.now)?,
                clock: clock.kept,
                marks: sync::Marks::of(app)?,
                put_aside: conflicts::put_aside_after(store, clock.now)?,
                finished: false,
            },
        };
        store.kv_set(MOVED, &moved)?;
        store.kv_set(
            KEPT,
            &Kept {
                last: Some(clock.now),
                held: Some(Held {
                    at: clock.ageing().min(clock.now),
                    until: clock.now + BELIEVED_AFTER,
                }),
            },
        )?;
        // A table read since the clock was put right says more exactly until
        // when the wrong times lasted.
        for device in &collected::harvest(app, &[])?.coverage {
            for (kind, at) in device.tables() {
                if let Some(at) = at.filter(|at| *at <= clock.now) {
                    let of = Some((device.device_id.as_str(), kind));
                    holders::settle_the_clock(store, of, at - 1, clock.now)?;
                }
            }
        }
        holders::settle_the_clock(store, None, clock.now, clock.now)?;
        // Those tables were read by a clock that is right, as is known now.
        holders::forget_untimed(store, clock.now)?;
        conflicts::settle_put_aside(store, clock.now)?;
        moved.way_back.finished = true;
        store.kv_set(MOVED, &moved)?;
        Ok(moved.into())
    })
}

/// The clock was not right after all: everything is as it was before
/// [`confirm`]. What was read in between had wrong times and goes.
pub fn undo(app: &App) -> AppResult<MovedRow> {
    sync::alone(app, || {
        let store = app.store();
        let Some(moved) = store.kv_get::<Moved>(MOVED)? else {
            return Err(AppError::new(
                "not_found",
                "no times were moved lately: there is nothing to take back",
            ));
        };
        take_back(app, &moved)?;
        Ok(moved.into())
    })
}

/// Put everything back. Each step can be done again, and the note goes last:
/// what a power cut stops halfway is finished by asking once more.
fn take_back(app: &App, moved: &Moved) -> AppResult<()> {
    let store = app.store();
    holders::go_back(store, moved.way_back.newest_holder)?;
    // Who left the inventory meanwhile is not read again.
    let there = collected::devices(app)?;
    for device_id in holders::read_from(store)? {
        if !there.iter().any(|device| device.id == device_id) {
            db::forget_device(store, &device_id)?;
            holders::nobody_looks(store, &device_id)?;
        }
    }
    // A router that was read for the first time in between was not there
    // at the time that clock gave.
    if let Some(newest) = holders::newest_reading(store)? {
        for device in &collected::harvest(app, &[])?.coverage {
            for (kind, at) in device.tables() {
                if let Some(at) = at.filter(|at| (moved.at..newest).contains(at)) {
                    holders::note_untimed(store, &device.device_id, kind, at, newest)?;
                }
            }
        }
    }
    moved.way_back.marks.put_back(app)?;
    conflicts::unsettle_put_aside(store, &moved.way_back.put_aside)?;
    store.kv_set(KEPT, &moved.way_back.clock)?;
    store.kv_delete(MOVED)?;
    holders::forget_the_way_back(store)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const T: i64 = MADE + 400 * DAY_MS;

    /// Look once more with what the look before left behind.
    fn again(before: &Clock, newest: i64, now: i64) -> Clock {
        let kept = if before.doubt.is_some() {
            before.kept
        } else {
            before.next
        };
        judge(kept, Some(newest), now)
    }

    #[test]
    fn the_day_this_was_made_moves_on_with_the_version() {
        assert_eq!(
            env!("CARGO_PKG_VERSION"),
            "0.1.0",
            "a new version: set MADE to the day it is made, and this to its number"
        );
        assert!(MADE <= now_ms(), "made on a day that has not come yet");
    }

    #[test]
    fn an_hour_back_is_no_doubt_and_a_month_back_is_one() {
        let first = judge(Kept::default(), Some(T), T);
        assert_eq!((first.doubt.clone(), first.ageing()), (None, T));
        assert_eq!(again(&first, T, T - HOUR_MS).doubt, None);

        let month = T - 30 * DAY_MS;
        let behind = again(&first, T, month);
        assert_eq!((behind.ageing(), behind.present()), (T, T));
        let doubt = behind.doubt.expect("a month before the newest reading");
        assert_eq!(
            (doubt.says, doubt.on_record, doubt.can_confirm),
            (month, Some(T), true)
        );
        for day in [day(month), day(T)] {
            assert!(doubt.detail.contains(&day), "{}", doubt.detail);
        }
    }

    #[test]
    fn a_clock_from_before_this_version_cannot_be_right_whatever_anybody_says() {
        let with_nothing = judge(Kept::default(), None, 0).doubt.expect("1970");
        assert_eq!(
            (with_nothing.on_record, with_nothing.can_confirm),
            (None, false)
        );
        assert!(with_nothing.detail.contains(&day(MADE)), "{with_nothing:?}");
        let with_readings = judge(Kept::default(), Some(T), MADE - 1).doubt;
        assert!(!with_readings.expect("before it was made").can_confirm);
    }

    #[test]
    fn nothing_grows_old_by_a_jump_ahead_until_it_has_lasted_a_week() {
        let first = judge(Kept::default(), Some(T), T);
        let year = T + 365 * DAY_MS;
        let ahead = again(&first, year, year);
        assert_eq!((ahead.ageing(), ahead.present()), (T, year));
        // Back again: the time before it all is the one that counts.
        let right = again(&ahead, year, T + HOUR_MS);
        assert!(right.doubt.is_some());
        assert_eq!(right.ageing(), T);

        let mut lasting = ahead;
        for day in 1..=6 {
            lasting = again(&lasting, year, year + day * DAY_MS);
            assert_eq!(lasting.ageing(), T, "after {day} days");
        }
        lasting = again(&lasting, year, year + 8 * DAY_MS);
        assert_eq!(lasting.ageing(), year + 8 * DAY_MS);
    }

    #[test]
    fn whoever_opens_it_once_a_fortnight_still_has_things_grow_old() {
        let mut clock = judge(Kept::default(), Some(T), T);
        for visit in 1..=5 {
            let day = T + visit * 14 * DAY_MS;
            clock = again(&clock, day, day);
            assert_eq!(clock.ageing(), day - 14 * DAY_MS, "visit {visit}");
        }
    }
}
