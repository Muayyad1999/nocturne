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
/// set, and sometimes step back. What comes out begins where the track begins
/// and runs on, whatever they do.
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
    /// The furthest place that was given out, and when.
    highest_us: i64,
    arrived_us: i64,
}

impl Clock {
    pub(crate) fn new(rate: u32) -> Self {
        Self { rate, last: None }
    }

    /// The place of a timestamp that arrived at `arrived_us`, and whether the
    /// camera's clock jumped before it. `begins_us` is where the track begins,
    /// `reordered` whether a later picture may come before an earlier one.
    pub(crate) fn place(
        &mut self,
        ticks: u32,
        arrived_us: i64,
        begins_us: i64,
        reordered: bool,
    ) -> (i64, bool) {
        let Some(last) = &mut self.last else {
            self.last = Some(Last {
                ticks,
                whole: 0,
                from_us: begins_us,
                highest_us: begins_us,
                arrived_us,
            });
            return (begins_us, false);
        };
        let step = i64::from(ticks.wrapping_sub(last.ticks) as i32);
        let step_us = micros(step, self.rate);
        let back = if reordered { -REORDERED_US } else { 0 };
        let jumped = step_us > JUMP_US || step_us < back;
        if jumped {
            // How much time passed is what our own clock says.
            let passed = (arrived_us - last.arrived_us).max(0);
            last.from_us = last.highest_us + passed;
            last.whole = 0;
        } else {
            last.whole += step;
        }
        last.ticks = ticks;
        let place = last.from_us + micros(last.whole, self.rate);
        last.highest_us = last.highest_us.max(place);
        last.arrived_us = arrived_us;
        (place, jumped)
    }

    /// The timestamp and the place it was given last.
    pub(crate) fn last(&self) -> Option<(u32, i64)> {
        self.last
            .map(|last| (last.ticks, last.from_us + micros(last.whole, self.rate)))
    }

    /// Where a timestamp near the last one lies.
    fn near(&self, ticks: u32) -> Option<i64> {
        let (last, place) = self.last()?;
        let step = i64::from(ticks.wrapping_sub(last) as i32);
        Some(place + micros(step, self.rate))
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

    /// The camera's clock jumped: what was known of it is worth nothing.
    pub(crate) fn forget(&mut self) {
        *self = Self::default();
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
    /// The earliest any unit ever came, against its own time.
    least: Option<i64>,
    at_us: i64,
}

/// How much faster or slower than ours a camera's clock may run, in millionths.
/// A plain quartz is wrong by up to 100, ours too; more than both is a queue.
const DRIFT: i64 = 200;

impl Lag {
    pub(crate) fn behind(&mut self, arrived_us: i64, place: i64) -> Duration {
        let ahead = arrived_us - place;
        let least = match self.least {
            Some(least) => {
                let drifted = (arrived_us - self.at_us).max(0) * DRIFT / 1_000_000;
                ahead.min(least + drifted)
            }
            None => ahead,
        };
        self.least = Some(least);
        self.at_us = arrived_us;
        Duration::from_micros((ahead - least).unsigned_abs())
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
        let mut place = |ticks: u32, arrived: i64| clock.place(ticks, arrived, 0, false);
        // It begins anywhere and turns over.
        assert_eq!(place(u32::MAX - 44_999, 0), (0, false));
        assert_eq!(place(45_000, S), (S, false));
        assert_eq!(place(45_000 + 90_000, 2 * S), (2 * S, false));
        // Set forward by an hour, set back by a second: our clock says how
        // much time passed.
        let hour = 45_000 + 90_000 + 90_000 * 3600;
        assert_eq!(place(hour, 3 * S), (3 * S, true));
        assert_eq!(place(hour + 90_000, 4 * S), (4 * S, false));
        assert_eq!(place(hour, 5 * S), (5 * S, true));
        // Few pictures are not a jump.
        assert_eq!(place(hour + 9 * 90_000, 14 * S), (14 * S, false));
    }

    #[test]
    fn pictures_out_of_order_keep_their_places() {
        let mut clock = Clock::new(90_000);
        let places: Vec<i64> = [0, 2, 1, 4, 3]
            .map(|n: u32| clock.place(n * 3600, i64::from(n) * 40_000, 0, true))
            .map(|(place, jumped)| {
                assert!(!jumped);
                place / 40_000
            })
            .into();
        assert_eq!(places, [0, 2, 1, 4, 3]);
    }

    #[test]
    fn the_moment_of_filming_is_known_after_three_reports_that_agree() {
        let start = Utc.with_ymd_and_hms(2026, 12, 25, 14, 7, 32).unwrap();
        let mut clock = Clock::new(90_000);
        let mut filmed = Filmed::default();
        clock.place(0, 0, 0, false);
        // Not asked yet, then right.
        filmed.report(&clock, 0, Some(start - TimeDelta::days(9000)));
        for second in 1..=3 {
            clock.place(second * 90_000, i64::from(second) * S, 0, false);
            assert_eq!(filmed.at(0), None, "second {second}");
            // The report names a moment a little after the last picture.
            let at = start + TimeDelta::milliseconds(i64::from(second) * 1000 + 20);
            filmed.report(&clock, second * 90_000 + 1800, Some(at));
        }
        assert_eq!(filmed.at(0), Some(start));
        assert_eq!(filmed.at(3 * S), Some(start + TimeDelta::seconds(3)));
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
    }
}
