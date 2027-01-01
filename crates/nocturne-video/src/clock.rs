//! Time: from the timestamps of packets to one line of time for the whole
//! stream, to the moment a picture was filmed, and to how late it arrives.

use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};

use crate::media::micros;

/// Two timestamps further apart than this belong to two different clocks: the
/// camera's was set. Cameras that send few pictures send one in five seconds.
const JUMP_US: i64 = 10_000_000;
/// How far a picture may be shown before the one sent before it.
const REORDERED_US: i64 = 2_000_000;

/// The time of one track.
///
/// The camera's timestamps begin anywhere, turn over, jump when its clock is
/// set, and sometimes step back. What comes out runs on, whatever they do.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    /// Ticks a second.
    rate: u32,
    last: Option<Last>,
}

#[derive(Clone, Copy, Debug)]
struct Last {
    ticks: u32,
    /// The same without turning over, since the last beginning.
    whole: i64,
    /// Where on the stream's line that beginning lies.
    from_us: i64,
    /// The furthest place that was given out.
    highest_us: i64,
}

/// How far a track had come when its timestamps jumped.
pub(crate) type Reached = i64;

impl Clock {
    pub(crate) fn new(rate: u32) -> Self {
        Self { rate, last: None }
    }

    pub(crate) fn rate(&self) -> u32 {
        self.rate
    }

    /// The place of a timestamp. `anew` says where the track is when it
    /// begins, or when its timestamps make no sense after the last one: then
    /// it is told how far the track had come. `reordered` when a later picture
    /// may come before an earlier one.
    pub(crate) fn place(
        &mut self,
        ticks: u32,
        reordered: bool,
        anew: impl FnOnce(Option<Reached>) -> i64,
    ) -> i64 {
        let back = if reordered { -REORDERED_US } else { 0 };
        if let Some(last) = &mut self.last {
            let step = i64::from(ticks.wrapping_sub(last.ticks) as i32);
            if (back..=JUMP_US).contains(&micros(step, self.rate)) {
                last.whole += step;
                last.ticks = ticks;
                let place = last.from_us + micros(last.whole, self.rate);
                last.highest_us = last.highest_us.max(place);
                return place;
            }
        }
        let reached = self.last.map(|last| last.highest_us);
        let place = anew(reached);
        self.last = Some(Last {
            ticks,
            whole: 0,
            from_us: place,
            highest_us: reached.map_or(place, |reached| reached.max(place)),
        });
        place
    }

    /// Where a timestamp near the last one lies.
    fn near(&self, ticks: u32) -> Option<i64> {
        let last = self.last?;
        let step = i64::from(ticks.wrapping_sub(last.ticks) as i32);
        Some(last.from_us + micros(last.whole + step, self.rate))
    }

    /// Moves everything that comes from now on.
    pub(crate) fn shift(&mut self, by_us: i64) {
        if let Some(last) = &mut self.last {
            last.from_us += by_us;
        }
    }
}

/// Which moment by the camera's clock belongs to which place, from its own
/// reports.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Filmed {
    known: Option<(i64, DateTime<Utc>)>,
    agree: u8,
}

/// Reports that have to agree. The first ones of a stream are wrong in some
/// cameras, as if its clock had not been asked yet.
const AGREE: u8 = 3;
/// How far apart two reports may be and still agree.
const APART: TimeDelta = TimeDelta::milliseconds(500);

impl Filmed {
    /// A report: the moment `at` belongs to the timestamp `ticks`.
    pub(crate) fn report(&mut self, clock: &Clock, ticks: u32, at: Option<DateTime<Utc>>) {
        let Some((place, at)) = clock.near(ticks).zip(at) else {
            return;
        };
        let agrees = self
            .moment(place)
            .is_some_and(|expected| (expected - at).abs() <= APART);
        self.agree = if agrees {
            (self.agree + 1).min(AGREE)
        } else {
            1
        };
        self.known = Some((place, at));
    }

    /// The timestamps jumped: what was known of them is worth nothing.
    pub(crate) fn forget(&mut self) {
        *self = Self::default();
    }

    /// Goes along when the clock is moved.
    pub(crate) fn shift(&mut self, by_us: i64) {
        if let Some((place, _)) = &mut self.known {
            *place += by_us;
        }
    }

    /// When the picture at this place was filmed.
    pub(crate) fn at(&self, place: i64) -> Option<DateTime<Utc>> {
        self.moment(place).filter(|_| self.agree >= AGREE)
    }

    fn moment(&self, place: i64) -> Option<DateTime<Utc>> {
        let (known, at) = self.known?;
        at.checked_add_signed(TimeDelta::microseconds(place - known))
    }
}

/// How far the arrival has fallen behind the stream since it began.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Lag {
    /// The earliest any unit ever came, against its own time, and when that
    /// was.
    least: Option<(i64, i64)>,
    /// The same of the last unit.
    last: i64,
}

/// How much faster or slower than ours a camera's clock may run, in millionths.
/// A plain quartz is wrong by up to 100, ours too; more than both is a queue.
const DRIFT: i64 = 200;

impl Lag {
    /// How much later the last unit came than its own time says.
    pub(crate) fn now(&self) -> i64 {
        self.last
    }

    pub(crate) fn behind(&mut self, arrived_us: i64, place: i64) -> Duration {
        let ahead = arrived_us - place;
        self.last = ahead;
        if let Some((least, since)) = self.least {
            // From then until now, not from one unit to the next: they can come
            // so fast that a share of each step is less than a microsecond.
            let drifted = (arrived_us - since).max(0) * DRIFT / 1_000_000;
            if ahead > least + drifted {
                return Duration::from_micros((ahead - least - drifted).unsigned_abs());
            }
        }
        self.least = Some((ahead, arrived_us));
        Duration::ZERO
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    const S: i64 = 1_000_000;

    #[test]
    fn the_time_of_a_stream_runs_on_whatever_the_cameras_clock_does() {
        let mut clock = Clock::new(90_000);
        // A jump is bridged by a second here.
        let mut place = |ticks: u32| {
            let mut jumped = false;
            let place = clock.place(ticks, false, |reached| {
                jumped = reached.is_some();
                reached.map_or(0, |reached| reached + S)
            });
            (place, jumped)
        };
        // It begins anywhere and turns over.
        assert_eq!(place(u32::MAX - 44_999), (0, false));
        assert_eq!(place(45_000), (S, false));
        assert_eq!(place(45_000 + 90_000), (2 * S, false));
        // Set forward by an hour, set back by a second.
        let hour = 45_000 + 90_000 + 90_000 * 3600;
        assert_eq!(place(hour), (3 * S, true));
        assert_eq!(place(hour + 90_000), (4 * S, false));
        assert_eq!(place(hour), (5 * S, true));
        // Few pictures are not a jump.
        assert_eq!(place(hour + 9 * 90_000), (14 * S, false));
    }

    #[test]
    fn pictures_out_of_order_keep_their_places() {
        let mut clock = Clock::new(90_000);
        let mut jumps = 0;
        let places: Vec<i64> = [0, 2, 1, 4, 3, 300_000, 300_002, 300_001]
            .map(|n: u32| {
                let place = clock.place(n * 3600, true, |reached| {
                    jumps += 1;
                    reached.map_or(0, |reached| reached + 40_000)
                });
                place / 40_000
            })
            .into();
        assert_eq!(places, [0, 2, 1, 4, 3, 5, 7, 6]);
        assert_eq!(jumps, 2, "the beginning, and one jump");
    }

    #[test]
    fn the_moment_of_filming_is_known_after_three_reports_that_agree() {
        let start = Utc.with_ymd_and_hms(2026, 12, 25, 14, 7, 32).unwrap();
        let mut clock = Clock::new(90_000);
        let mut filmed = Filmed::default();
        clock.place(0, false, |_| 0);
        // Not asked yet, then right.
        filmed.report(&clock, 0, Some(start - TimeDelta::days(9000)));
        for second in 1..=3 {
            clock.place(second * 90_000, false, |_| 0);
            assert_eq!(filmed.at(0), None, "second {second}");
            // The report names a moment a little after the last picture.
            let at = start + TimeDelta::milliseconds(i64::from(second) * 1000 + 20);
            filmed.report(&clock, second * 90_000 + 1800, Some(at));
        }
        assert_eq!(filmed.at(0), Some(start));
        assert_eq!(filmed.at(3 * S), Some(start + TimeDelta::seconds(3)));
        // Moved, and still right.
        clock.shift(-S);
        filmed.shift(-S);
        assert_eq!(filmed.at(2 * S), Some(start + TimeDelta::seconds(3)));
        filmed.report(&clock, 270_000, Some(start + TimeDelta::seconds(3)));
        assert_eq!(filmed.at(2 * S), Some(start + TimeDelta::seconds(3)));
        // Its clock is set: three more reports, none of them believed alone.
        filmed.report(&clock, 270_000, Some(start + TimeDelta::hours(1)));
        assert_eq!(filmed.at(3 * S), None);
        filmed.forget();
        filmed.report(&clock, 270_000, None);
        assert_eq!(filmed.at(3 * S), None);
    }

    #[test]
    fn a_queue_before_us_is_seen_and_a_slow_clock_is_not_taken_for_one() {
        let mut lag = Lag::default();
        // Some waiting is usual: the least there was is what counts as none.
        assert_eq!(lag.behind(300_000, 0), Duration::ZERO);
        assert_eq!(lag.behind(S + 200_000, S), Duration::ZERO);
        assert_eq!(lag.behind(2 * S + 250_000, 2 * S).as_millis(), 49);
        // The way becomes too slow: every second one tenth more.
        let mut late = Duration::ZERO;
        for second in 3..63 {
            late = lag.behind(second * 1_100_000, second * S);
        }
        assert!((5900..6200).contains(&late.as_millis()), "{late:?}");
        // It catches up again.
        assert!(lag.behind(63 * S + 300_000, 63 * S).as_millis() < 120);

        // A camera whose clock runs slow by 100 millionths for a day.
        let mut lag = Lag::default();
        for second in 0..86_400 {
            let arrived = second * S + second * 100;
            assert!(lag.behind(arrived, second * S).as_millis() < 1);
        }
        // The same with pictures and sound two milliseconds apart.
        let mut lag = Lag::default();
        for unit in 0..3600 * 500 {
            let place = unit * 2000;
            assert!(lag.behind(place + place / 10_000, place).as_millis() < 1);
        }
    }
}
