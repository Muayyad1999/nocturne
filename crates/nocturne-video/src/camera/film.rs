//! What a camera or recorder plays back: which picture follows which, with
//! holes, forwards and backwards (ONVIF Streaming Specification, 6).

use std::ops::Range;

use chrono::{DateTime, Utc};

/// One picture that is to be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shot {
    /// Counted from 1970 at the stream's own rate: a moment has one number.
    pub(super) number: i64,
    pub(super) key: bool,
    /// When it was filmed.
    pub(super) at: DateTime<Utc>,
    /// It does not follow the one before.
    pub(super) after_gap: bool,
    /// What follows it is missing.
    pub(super) before_gap: bool,
    /// Nothing follows.
    pub(super) last: bool,
}

/// A piece of what was recorded, in the order in which it is sent.
pub(super) struct Film {
    /// The numbers that were recorded, in order, each stretch beginning with a
    /// whole picture.
    stretches: Vec<Range<i64>>,
    fps: i64,
    every: i64,
    backwards: bool,
    /// Whole pictures only, so many numbers apart at least.
    whole: Option<i64>,
    /// What is left of the present group, forwards.
    group: Range<i64>,
    /// Where the film ends: the last number forwards, the first backwards.
    end: i64,
    before: Option<i64>,
}

impl Film {
    /// `None` when nothing was recorded from there on.
    pub(super) fn new(
        recorded: &[(DateTime<Utc>, DateTime<Utc>)],
        fps: u32,
        every: u32,
        start: DateTime<Utc>,
        end: Option<DateTime<Utc>>,
        backwards: bool,
        whole_ms: Option<i64>,
    ) -> Option<Self> {
        let fps = i64::from(fps.max(1));
        let number = |at: DateTime<Utc>| (at.timestamp_millis() * fps).div_euclid(1000);
        let stretches: Vec<Range<i64>> = recorded
            .iter()
            .map(|(from, to)| number(*from)..number(*to))
            .filter(|stretch| !stretch.is_empty())
            .collect();
        let start = number(start);
        // Inside a hole it begins at the next stretch in the direction it
        // plays.
        let start = if backwards {
            let stretch = stretches.iter().rev().find(|s| s.start <= start)?;
            start.min(stretch.end - 1)
        } else {
            let stretch = stretches.iter().find(|s| s.end > start)?;
            start.max(stretch.start)
        };
        let mut film = Self {
            fps,
            every: i64::from(every.max(1)),
            backwards,
            // Asked for by whoever looks, so it can be any number.
            whole: whole_ms.map(|ms| ms.saturating_mul(fps) / 1000),
            group: 0..0,
            end: end.map_or(if backwards { i64::MIN } else { i64::MAX }, number),
            before: None,
            stretches,
        };
        film.group = film.group_at(start)?;
        let over = if backwards {
            film.group.end <= film.end
        } else {
            film.group.start > film.end
        };
        (!over).then_some(film)
    }

    /// The group a recorded picture belongs to: from its whole picture to the
    /// next one.
    fn group_at(&self, number: i64) -> Option<Range<i64>> {
        let stretch = self.stretches.iter().find(|s| s.contains(&number))?;
        let begin = number - number.rem_euclid(self.every);
        Some(begin.max(stretch.start)..(begin + self.every).min(stretch.end))
    }

    /// The picture after `number` in time, or before it.
    fn beside(&self, number: i64, backwards: bool) -> Option<i64> {
        if backwards {
            let mut before = self.stretches.iter().rev().filter(|s| s.start < number);
            before.next().map(|s| (number - 1).min(s.end - 1))
        } else {
            let mut after = self.stretches.iter().filter(|s| s.end > number + 1);
            after.next().map(|s| (number + 1).max(s.start))
        }
    }

    /// The group that is sent after the one that begins at `from` and ends
    /// before `to`.
    fn after(&self, group: &Range<i64>) -> Option<Range<i64>> {
        let edge = if self.backwards {
            self.beside(group.start, true)
        } else {
            self.beside(group.end - 1, false)
        };
        let next = self.group_at(edge?)?;
        let inside = if self.backwards {
            next.end > self.end
        } else {
            next.start <= self.end
        };
        inside.then_some(next)
    }
}

impl Iterator for Film {
    type Item = Shot;

    fn next(&mut self) -> Option<Shot> {
        if self.group.is_empty() {
            return None;
        }
        let number = self.group.start;
        let whole_group = self.group_at(number)?;
        let key = number == whole_group.start;
        self.group.start += 1;
        if !self.backwards && self.group.start > self.end {
            self.group.end = self.group.start;
        }
        let only_whole = self.whole.is_some();
        if self.group.is_empty() || only_whole {
            let mut next = self.after(&whole_group);
            if !self.backwards && number >= self.end {
                next = None;
            }
            if let Some(apart) = self.whole {
                while let Some(far) = next.clone()
                    && (far.start - number).abs() < apart
                {
                    next = self.after(&far);
                }
            }
            self.group = next.unwrap_or(0..0);
        }
        let follows = self.before.is_none_or(|before| before + 1 == number);
        let goes_on = self.stretches.iter().any(|s| s.contains(&(number + 1)));
        self.before = Some(number);
        Some(Shot {
            number,
            key,
            at: DateTime::from_timestamp_millis(
                (number * 1000 + self.fps - 1).div_euclid(self.fps),
            )?,
            after_gap: !follows,
            before_gap: !goes_on,
            last: self.group.is_empty(),
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone};

    use super::*;

    /// Two stretches at 10 pictures a second with a hole of a minute between,
    /// a whole picture every half second; numbers counted from the first.
    fn film(
        from: f64,
        to: Option<f64>,
        backwards: bool,
        whole_ms: Option<i64>,
    ) -> Option<Vec<(i64, bool)>> {
        let begin = Utc.with_ymd_and_hms(2026, 12, 25, 9, 30, 0).unwrap();
        let at = |seconds: f64| begin + TimeDelta::milliseconds((seconds * 1000.0) as i64);
        let recorded = [(at(0.0), at(1.0)), (at(61.0), at(62.0))];
        let film = Film::new(&recorded, 10, 5, at(from), to.map(at), backwards, whole_ms)?;
        let first = begin.timestamp() * 10;
        let shots: Vec<Shot> = film.collect();
        let last = shots.iter().filter(|shot| shot.last).count();
        assert_eq!((last, shots.last().unwrap().last), (1, true));
        for shot in &shots {
            assert_eq!(shot.at, at((shot.number - first) as f64 / 10.0));
        }
        Some(shots.iter().map(|s| (s.number - first, s.key)).collect())
    }

    fn numbers(shots: Option<Vec<(i64, bool)>>) -> Vec<i64> {
        shots
            .unwrap()
            .into_iter()
            .map(|(number, _)| number)
            .collect()
    }

    #[test]
    fn a_film_begins_at_the_whole_picture_before_and_goes_on_behind_a_hole() {
        let shots = film(0.7, None, false, None).unwrap();
        let expected: Vec<i64> = (5..10).chain(610..620).collect();
        assert_eq!(numbers(Some(shots.clone())), expected);
        let keys: Vec<i64> = shots.iter().filter(|s| s.1).map(|s| s.0).collect();
        assert_eq!(keys, [5, 610, 615]);
        // Asked for a moment in the hole, and up to a moment.
        assert_eq!(
            numbers(film(30.0, Some(61.2), false, None)),
            [610, 611, 612]
        );
        assert_eq!(film(70.0, None, false, None), None);
        assert_eq!(film(10.0, Some(20.0), false, None), None);
    }

    #[test]
    fn backwards_the_groups_come_newest_first_and_each_runs_forwards() {
        let expected: Vec<i64> = (615..620)
            .chain(610..615)
            .chain(5..10)
            .chain(0..5)
            .collect();
        assert_eq!(numbers(film(61.9, None, true, None)), expected);
        assert_eq!(
            numbers(film(61.2, Some(61.0), true, None)),
            (610..615).collect::<Vec<_>>()
        );
    }

    #[test]
    fn whole_pictures_alone_are_sent_as_far_apart_as_was_asked() {
        assert_eq!(numbers(film(0.0, None, false, Some(0))), [0, 5, 610, 615]);
        assert_eq!(numbers(film(0.0, None, false, Some(900))), [0, 610]);
        assert_eq!(numbers(film(61.9, None, true, Some(0))), [615, 610, 5, 0]);
    }
}
