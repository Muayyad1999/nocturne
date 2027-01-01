//! What time it is, for the whole application.
//!
//! The computer's clock is wrong more often than one thinks: an empty battery
//! starts it in 2015, a virtual machine wakes up in last month, a slip of the
//! hand makes it 2036. Whatever follows it then stamps records with a day that
//! is not, moves every schedule years away, and deletes by age what is not
//! old. So [`now_ms`] is the one place that asks the computer, and it does not
//! take every answer.
//!
//! Nocturne counts the time itself: the last time it believed, and what has
//! gone by since on the monotonic clock. Two numbers come of that, kept in the
//! store so that they outlive a restart:
//!
//! * `now` — **the time Nocturne goes by**. It is the computer's clock for as
//!   long as that can be believed, and Nocturne's own count otherwise.
//! * `sure` — **the time that has certainly come**, never later than `now`.
//!   Deleting by age is measured from this one ([`for_deleting`]). It grows by
//!   what really went by, and only slowly by what a clock merely says, so
//!   that no single wrong clock can make anything look old.
//!
//! The computer's clock is not believed when it is **behind** (earlier than
//! this program was written, or than `sure` by more than [`SLACK_MS`]) or
//! **ahead** (of Nocturne's count by more than three days while running, or
//! by more than sixty after a pause). A person is then asked, once, in a band
//! on every screen (`clock.status`, `clock.confirm`); a clock that is put
//! right is believed again by itself.
//!
//! The judging ([`Count`]) is arithmetic on two numbers handed in, so the
//! tests live whole years with it. `docs/ARCHITECTURE.md`, "What time it is",
//! has the rule in words and what it costs.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::store::Store;

pub(crate) mod rpc;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

/// How far `sure` may be from the truth, and therefore how much longer than
/// asked for everything is kept that is deleted by age.
pub const SLACK_MS: i64 = 3 * DAY;

/// How long a pause is taken for a pause: six weeks of holiday ask nobody
/// anything.
const PAUSE_MS: i64 = 60 * DAY;

/// A clock that says an earlier day than this is wrong: this was not written
/// yet. 1 December 2026.
const WRITTEN: i64 = 1_796_083_200_000;

/// How much of a step of the computer's clock `sure` takes at once. An evening
/// and a night closed cost nothing this way.
const STEP_MS: i64 = DAY;

/// How many extra days `sure` makes up for each day of running with a clock
/// that is believed, until it has caught up with `now`. Without this, every
/// long pause would keep old records longer for good.
///
/// Together with [`STEP_MS`] this is what one day of a wrongly believed clock
/// can move `sure` by: one day at once and two while it runs, which is
/// exactly [`SLACK_MS`]. Neither can be made larger without the other, or
/// that day deletes something.
const CATCH_UP: i64 = 2;

/// How long a clock that is ahead after a pause has to run evenly, with
/// Nocturne running beside it, to be believed without anybody's press. A
/// server that was switched off for three months is looked at by nobody.
const SETTLED_MS: i64 = 3 * DAY;

/// How far the two clocks may drift apart in that time and still run evenly.
/// A time server that corrects by more starts the three days again.
const DRIFT_MS: i64 = 10 * 60_000;

const KEY: &str = "clock";

/// Why the computer's clock is not believed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Doubt {
    Ahead,
    Behind,
}

/// How the last doubt ended, for the audit trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    /// The computer's clock came back to where it can be believed.
    PutRight,
    /// It ran evenly for [`SETTLED_MS`].
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Own {
    now: i64,
    sure: i64,
}

/// How long a clock that is not believed has been running evenly.
#[derive(Clone, Copy, Debug, Default)]
struct Steady {
    /// From before `from`: earlier runs of the program.
    before: i64,
    /// The computer's clock and the monotonic one, when this stretch began.
    from: Option<(i64, i64)>,
    /// The computer's clock at the last reading.
    seen: i64,
}

impl Steady {
    /// Take one more reading; answers with how long it has been even.
    fn reading(&mut self, wall: i64, mono: i64) -> i64 {
        let even = self
            .from
            .is_some_and(|(wall_0, mono_0)| ((wall - wall_0) - (mono - mono_0)).abs() <= DRIFT_MS);
        if !even {
            // A new run of the program goes on from the last one, if the
            // clock did: it was closed, and time went by.
            let goes_on = self.from.is_none() && (0..=PAUSE_MS).contains(&(wall - self.seen));
            if !goes_on {
                self.before = 0;
            }
            self.from = Some((wall, mono));
        }
        self.seen = wall;
        self.so_far(mono)
    }

    fn so_far(&self, mono: i64) -> i64 {
        self.before + self.from.map_or(0, |(_, mono_0)| mono - mono_0)
    }
}

/// What is written down, and read at the next start.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Saved {
    now: i64,
    sure: i64,
    /// How far ahead the computer's clock may be at the next start.
    limit: i64,
    /// Whether what it will be ahead by then may be a pause.
    after_pause: bool,
    doubt: Option<Doubt>,
    steady: i64,
    seen: i64,
}

/// The count itself. Pure: both clocks are handed in.
struct Count {
    /// `None` while nothing is known: a new installation on a computer whose
    /// clock is before [`WRITTEN`].
    own: Option<Own>,
    /// The monotonic clock at the last reading.
    at: i64,
    limit: i64,
    /// Nothing was believed since the program was started, or since the
    /// pause that began the present doubt.
    after_pause: bool,
    doubt: Option<Doubt>,
    steady: Steady,
    ended: Option<Ended>,
}

impl Count {
    const fn new() -> Count {
        Count {
            own: None,
            at: 0,
            limit: SLACK_MS,
            after_pause: false,
            doubt: None,
            steady: Steady {
                before: 0,
                from: None,
                seen: 0,
            },
            ended: None,
        }
    }

    /// Go on from what an earlier run wrote down.
    fn resume(saved: Saved, mono: i64) -> Count {
        Count {
            own: Some(Own {
                now: saved.now,
                sure: saved.sure.min(saved.now),
            }),
            at: mono,
            limit: saved.limit,
            after_pause: saved.after_pause,
            doubt: saved.doubt,
            steady: Steady {
                before: saved.steady,
                from: None,
                seen: saved.seen,
            },
            ended: None,
        }
    }

    /// Go on from the newest thing on record: the first start of the version
    /// that began to count.
    fn from_evidence(at: i64, mono: i64) -> Count {
        Count {
            own: Some(Own { now: at, sure: at }),
            at: mono,
            limit: PAUSE_MS,
            after_pause: true,
            ..Count::new()
        }
    }

    fn saved(&self) -> Option<Saved> {
        let own = self.own?;
        let believed = self.doubt.is_none();
        Some(Saved {
            now: own.now,
            sure: own.sure,
            // Saved while all is well, the next start comes after a pause.
            // Saved in doubt, it changes nothing: a jump that was refused
            // while running would otherwise pass for a pause by starting the
            // program again.
            limit: if believed { PAUSE_MS } else { self.limit },
            after_pause: believed || self.after_pause,
            doubt: self.doubt,
            steady: self.steady.so_far(self.at),
            seen: self.steady.seen,
        })
    }

    /// The time, given what the computer's clock (`wall`) and the monotonic
    /// one (`mono`) say at this moment.
    fn read(&mut self, wall: i64, mono: i64) -> i64 {
        let gone = (mono - self.at).max(0);
        self.at = mono;
        let Some(last) = self.own else {
            if wall < WRITTEN {
                self.doubt = Some(Doubt::Behind);
                return wall;
            }
            self.believe(Own {
                now: wall,
                sure: wall,
            });
            return wall;
        };
        let own = last.now + gone;
        // What is made up for was believed the whole time, so it never goes
        // past Nocturne's own count, whatever `wall` says now.
        let sure = match self.doubt {
            None => (last.sure + gone + CATCH_UP * gone).min(own),
            Some(_) => last.sure + gone,
        };

        if wall < WRITTEN || wall < sure - SLACK_MS {
            self.doubt = Some(Doubt::Behind);
            // Coming back from there can be a long way: an empty battery
            // says 2015 until somebody sets the clock.
            self.limit = PAUSE_MS;
            self.steady = Steady::default();
            self.own = Some(Own { now: own, sure });
            return own;
        }
        if wall > own + self.limit {
            let even_for = self.steady.reading(wall, mono);
            if !self.after_pause || even_for < SETTLED_MS {
                self.doubt = Some(Doubt::Ahead);
                self.own = Some(Own { now: own, sure });
                return own;
            }
            // Followed, and nothing is deleted for it: `sure` takes no step.
            self.believe(Own { now: wall, sure });
            self.ended = Some(Ended::Settled);
            return wall;
        }
        // Both ways, or every millisecond by which the two clocks tremble
        // against each other would be added and never taken off again.
        let step = (wall - own).clamp(-STEP_MS, STEP_MS);
        self.believe(Own {
            now: wall,
            sure: (sure + step).min(wall),
        });
        wall
    }

    fn believe(&mut self, own: Own) {
        if self.doubt.is_some() {
            self.ended = Some(Ended::PutRight);
        }
        self.own = Some(own);
        self.doubt = None;
        self.limit = SLACK_MS;
        self.after_pause = false;
        self.steady = Steady::default();
    }

    /// A person says that the computer's clock is right. `seen` is what it
    /// said when they were asked.
    fn confirm(&mut self, seen: i64, wall: i64, mono: i64) -> AppResult<Status> {
        if wall < WRITTEN {
            return Err(AppError::conflict(format!(
                "The computer Nocturne runs on says it is {}, and that cannot be: this version \
                 of Nocturne did not exist then. Set the computer's clock right; nothing has to \
                 be pressed here.",
                day_text(wall)
            )));
        }
        if (wall - seen).abs() > HOUR {
            return Err(AppError::conflict(format!(
                "The computer's clock has changed since you were asked: it says {} now. Look \
                 again and say whether that is right.",
                day_text(wall)
            )));
        }
        self.at = mono;
        self.believe(Own {
            now: wall,
            sure: wall,
        });
        Ok(self.status(wall))
    }

    fn status(&self, wall: i64) -> Status {
        Status {
            doubt: self.doubt,
            computer: wall,
            counted: self.own.map(|own| own.now),
            kept_longer_ms: self.own.map_or(0, |own| own.now - own.sure),
            can_confirm: wall >= WRITTEN,
        }
    }

    /// From where age is measured when something is deleted for it.
    fn for_deleting(&self) -> Option<i64> {
        self.own.map(|own| own.sure - SLACK_MS)
    }
}

/// What `clock.status` answers and `clock.changed` carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Why the computer's clock is not believed; `None` while it is.
    pub doubt: Option<Doubt>,
    /// What the computer's clock says.
    pub computer: i64,
    /// The time Nocturne goes by; `None` while it has nothing to go by but a
    /// clock that is surely wrong.
    pub counted: Option<i64>,
    /// How much longer than set old records are kept at present, beyond the
    /// three days that are always added.
    pub kept_longer_ms: i64,
    /// Whether the computer's date can be right at all.
    pub can_confirm: bool,
}

static COUNT: Mutex<Count> = Mutex::new(Count::new());

/// What the computer's clock and the monotonic one say. The only place in the
/// application that asks for the time of day (`tests/one_clock.rs`).
fn read_computer() -> (i64, i64) {
    static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
    let mono = ORIGIN.elapsed().as_millis() as i64;
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0);
    (wall, mono)
}

/// Read both clocks into the one count and do something with it. The clocks
/// are read under the lock, so that no reading arrives after a later one.
fn with_count<T>(work: impl FnOnce(&mut Count, i64, i64) -> T) -> T {
    let mut count = COUNT.lock();
    let (wall, mono) = read_computer();
    work(&mut count, wall, mono)
}

/// Milliseconds since the Unix epoch, by the time the application goes by.
pub fn now_ms() -> i64 {
    with_count(|count, wall, mono| count.read(wall, mono))
}

/// The moment from which the age of something is measured that is deleted when
/// it is too old: whatever is older than *this* less the time it is to be
/// kept may go. Never `now_ms()` instead: that follows the computer's clock.
///
/// Valid while the clock is in doubt as well, so a server nobody looks at
/// does not fill its disk. `None` only for a new installation on a computer
/// whose clock is surely wrong: then nothing is known to be old.
pub fn for_deleting() -> Option<i64> {
    with_count(|count, wall, mono| {
        count.read(wall, mono);
        count.for_deleting()
    })
}

pub fn status() -> Status {
    with_count(|count, wall, mono| {
        count.read(wall, mono);
        count.status(wall)
    })
}

/// A refusal while the clock is in doubt, for what may not carry a date
/// nobody is sure of: an invoice keeps the one it was given for good.
pub fn believed() -> AppResult<()> {
    let status = status();
    if status.doubt.is_none() {
        return Ok(());
    }
    let counted = match status.counted {
        Some(counted) => format!(
            ", and by the time Nocturne has counted itself it is {}",
            day_text(counted)
        ),
        None => ", which cannot be right".to_string(),
    };
    Err(AppError::conflict(format!(
        "The computer Nocturne runs on says it is {}{counted}. Say first which is right: confirm \
         the computer's date at the top of the page, or set the computer's clock right.",
        day_text(status.computer)
    ))
    .with_details(serde_json::json!({ "clock": status })))
}

/// Whether a moment on record has not come yet, and so cannot be when
/// something happened. An hour is left to records that are dated a moment
/// before or after one another.
pub fn not_yet(at: i64, now: i64) -> bool {
    at > now + HOUR
}

/// Which of `items` to let go to keep the newest `keep`, the oldest first.
/// Those dated on a day that has not come are neither counted nor let go:
/// they would otherwise be the newest for years and push out everything that
/// is recorded after them.
pub fn surplus<T>(items: Vec<T>, keep: usize, now: i64, at: impl Fn(&T) -> i64) -> Vec<T> {
    let mut dated: Vec<T> = items
        .into_iter()
        .filter(|item| !not_yet(at(item), now))
        .collect();
    dated.sort_by_key(|item| at(item));
    dated.truncate(dated.len().saturating_sub(keep));
    dated
}

/// Go on from what is on record in `store`. There is one time in a process,
/// so only the first store that is opened in it has a say.
pub(crate) fn open(store: &Store) {
    static OPENED: AtomicBool = AtomicBool::new(false);
    if OPENED.swap(true, Ordering::SeqCst) {
        return;
    }
    let saved = store.kv_get::<Saved>(KEY).unwrap_or_else(|err| {
        tracing::error!(%err, "the time Nocturne had counted cannot be read");
        None
    });
    let (wall, mono) = read_computer();
    let count = match saved {
        Some(saved) => Some(Count::resume(saved, mono)),
        None => match newest_on_record(store, wall) {
            Ok(at) => at.map(|at| Count::from_evidence(at, mono)),
            Err(err) => {
                tracing::error!(%err, "the newest thing on record cannot be looked up");
                None
            }
        },
    };
    // Instead of what was counted in this process before: that was the
    // computer's word alone.
    if let Some(count) = count {
        *COUNT.lock() = count;
    }
}

/// When the newest thing on record happened: the last log line, trap or audit
/// entry, by the order they were written in, or the last sample.
///
/// What is dated later than the computer's clock is passed over, if that
/// clock can be right at all. An earlier version wrote such dates whenever
/// the clock was wrong for an hour, and going on from one would put a
/// healthy computer into the very year this is here to keep out.
fn newest_on_record(store: &Store, wall: i64) -> AppResult<Option<i64>> {
    let until = if wall < WRITTEN { i64::MAX } else { wall };
    store.with(|conn| {
        let logged: Option<i64> = conn
            .query_row(
                "SELECT ts FROM logs WHERE ts <= ?1 ORDER BY id DESC LIMIT 1",
                [until],
                |row| row.get(0),
            )
            .optional()?;
        // One look per series: the samples have no order of their own across them.
        let measured: Option<i64> = conn.query_row(
            "SELECT MAX((SELECT ts FROM samples WHERE series_id = series.id AND ts <= ?1
                         ORDER BY ts DESC LIMIT 1)) FROM series",
            [until],
            |row| row.get(0),
        )?;
        Ok(logged.max(measured))
    })
}

/// Write the count down, for the next start.
fn save(store: &Store) -> AppResult<()> {
    let saved = with_count(|count, wall, mono| {
        count.read(wall, mono);
        count.saved()
    });
    match saved {
        Some(saved) => store.kv_set(KEY, &saved),
        None => Ok(()),
    }
}

/// What a run that ended `days` ago, with its clock believed, leaves in `store`.
#[cfg(any(test, feature = "testing"))]
pub(crate) fn closed_for(store: &Store, days: i64) {
    let (wall, _) = read_computer();
    let now = wall - days * DAY;
    let saved = Saved {
        now,
        sure: now,
        limit: PAUSE_MS,
        after_pause: true,
        doubt: None,
        steady: 0,
        seen: 0,
    };
    store.kv_set(KEY, &saved).expect("the count is written");
}

/// `14 February 2036`, in UTC.
fn day_text(at: i64) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    // Howard Hinnant's `civil_from_days`: years that begin in March have
    // their odd day at the end.
    let days = at.div_euclid(DAY) + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let from_march = (5 * of_year + 2) / 153;
    let day = of_year - (153 * from_march + 2) / 5 + 1;
    let month = (from_march + 2) % 12;
    let year = year_of_era + era * 400 + i64::from(month < 2);
    format!("{day} {} {year}", MONTHS[month as usize])
}

#[cfg(test)]
mod tests;
