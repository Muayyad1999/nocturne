//! The camera's own clock, its zone, and the many ways devices write a time.
//!
//! The clock comes before everything else: a login inside a message is
//! compared with it, and a camera whose clock is an hour off refuses the right
//! password with the words it has for a wrong one.

use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use crate::call::Now;
use crate::xml::Element;

/// How far a clock may have moved between two readings before we say that
/// somebody set it. Above what two answers of whole seconds and a slow
/// network can explain, below what any device lets a login be off.
const MOVED_MS: i64 = 5_000;

/// What the camera's clock says beside ours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// The camera's time less ours: negative when it is behind.
    pub off_ms: i64,
    /// Half the way there and back, and the second the answer is rounded to.
    pub give_or_take_ms: i64,
    /// `false` when the device told its local time only and the rest was
    /// worked out from its zone.
    pub sure: bool,
    /// Minutes, when it is off by whole or half hours: then the zone is wrong
    /// or local time stands where UTC belongs, and setting the clock would be
    /// the wrong repair.
    pub off_by_zone_min: Option<i64>,
    /// `true` when it takes its time from a server; `None` when it did not say.
    pub ntp: Option<bool>,
    /// Whether summer time is switched on, which says nothing about today.
    pub summer: Option<bool>,
    /// The zone as the device wrote it.
    pub zone: Option<String>,
}

impl Clock {
    /// Reads the answer that came between `asked` and `came`.
    ///
    /// `None` when there is no usable time in it, which happens: a device that
    /// lost its battery has been seen answering with the month 0.
    pub fn read(answer: &Element, asked: Now, came: Now) -> Option<Clock> {
        let told = answer.find("SystemDateAndTime").unwrap_or(answer);
        let summer = told.said("DaylightSavings").and_then(truth);
        let zone = told.said("TimeZone/TZ").map(str::to_owned);
        let (camera, sure) = device_moment(told)?;
        let round_trip = came.steady.saturating_sub(asked.steady);
        let round_trip = i64::try_from(round_trip.as_millis()).unwrap_or(i64::MAX / 4);
        // Said in whole seconds: on the average it is half a second later.
        let said = camera.timestamp_millis() + 500;
        let off_ms = said - (asked.utc.timestamp_millis() + round_trip / 2);
        Some(Clock {
            off_ms,
            give_or_take_ms: round_trip / 2 + 500,
            sure,
            off_by_zone_min: by_half_hours(off_ms),
            ntp: told
                .said("DateTimeType")
                .map(|kind| kind.eq_ignore_ascii_case("NTP")),
            summer,
            zone,
        })
    }

    /// The camera's time at `now`.
    pub fn time(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        moved_by(now, self.off_ms)
    }
}

/// `at` with some milliseconds more or less. Where that is no moment any more
/// (the number may come from a device, or from a store) it stays as it was.
pub(crate) fn moved_by(at: DateTime<Utc>, ms: i64) -> DateTime<Utc> {
    TimeDelta::try_milliseconds(ms)
        .and_then(|by| at.checked_add_signed(by))
        .unwrap_or(at)
}

/// The time a device told, and whether it told it in UTC: from the local time
/// alone it is worked out with the zone, which may be wrong itself.
pub(crate) fn device_moment(told: &Element) -> Option<(DateTime<Utc>, bool)> {
    if let Some(utc) = told.child("UTCDateTime").and_then(read_parts) {
        return Some((utc.and_utc(), true));
    }
    let local = told.child("LocalDateTime").and_then(read_parts)?;
    let zone = Zone::read(told.said("TimeZone/TZ")?)?;
    let summer = told.said("DaylightSavings").and_then(truth);
    Some((zone.to_utc(local, summer.unwrap_or(false)), false))
}

/// `Some(minutes)` when a difference is a number of half hours, give or take a
/// minute: no zone is off by less, and no battery fails that neatly.
fn by_half_hours(off_ms: i64) -> Option<i64> {
    const HALF: i64 = 30 * 60 * 1000;
    let halves = (off_ms + off_ms.signum() * HALF / 2) / HALF;
    let near = (off_ms - halves * HALF).abs() <= 60_000;
    // Zones reach from UTC-12 to UTC+14.
    (near && halves != 0 && halves.abs() <= 28).then_some(halves * 30)
}

/// A camera's clock as a running program keeps it: tied to the stopwatch, so
/// that a step of our own clock does not turn into a wrong login.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Running {
    camera: DateTime<Utc>,
    at: Duration,
    /// `false` as long as the camera has not told its time.
    pub(crate) told: bool,
}

impl Running {
    pub(crate) fn new(clock: Option<&Clock>, now: Now) -> Running {
        Running {
            camera: clock.map_or(now.utc, |clock| clock.time(now.utc)),
            at: now.steady,
            told: clock.is_some(),
        }
    }

    pub(crate) fn time(&self, now: Now) -> DateTime<Utc> {
        let since = now.steady.saturating_sub(self.at);
        TimeDelta::from_std(since)
            .ok()
            .and_then(|since| self.camera.checked_add_signed(since))
            .unwrap_or(self.camera)
    }

    /// How far the camera's clock has moved against what it said before, when
    /// that is more than reading it twice can explain.
    pub(crate) fn moved(&self, clock: &Clock, now: Now) -> Option<i64> {
        let moved = (clock.time(now.utc) - self.time(now)).num_milliseconds();
        (moved.abs() > MOVED_MS + clock.give_or_take_ms).then_some(moved)
    }
}

fn read_parts(moment: &Element) -> Option<NaiveDateTime> {
    let part = |path: &str| moment.said(path)?.parse::<u32>().ok();
    let year = moment.said("Date/Year")?.parse::<i32>().ok()?;
    // Before the first of these cameras and after the last: a register full of
    // rubbish, not a time.
    if !(1970..=2200).contains(&year) {
        return None;
    }
    NaiveDate::from_ymd_opt(year, part("Date/Month")?, part("Date/Day")?)?.and_hms_opt(
        part("Time/Hour")?,
        part("Time/Minute")?,
        // A leap second, which a camera may well pass on.
        part("Time/Second")?.min(59),
    )
}

/// Reads a yes or a no in the spellings devices use.
pub(crate) fn truth(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => Some(true),
        "false" | "0" | "off" | "no" => Some(false),
        _ => None,
    }
}

/// Reads a moment as devices write it.
///
/// The standard's form is `2026-12-25T09:30:00Z`. Also seen, and clear enough:
/// `2024-08-17-12:30:45Z`, `2023-05-15T-07:10:32Z`, `2010-01-01-00:00:00`, a
/// space for the `T`. Not a moment: `0000-00-00T00:00:00Z`, 61 minutes. One
/// that names no zone is taken for UTC, which the standard asks for.
pub fn read_moment(text: &str) -> Option<DateTime<Utc>> {
    let text = text.trim();
    let mut rest = text;
    let mut number = |digits: std::ops::RangeInclusive<usize>| -> Option<i64> {
        rest = rest.trim_start_matches(['-', 'T', 't', ':', ' ']);
        let len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !digits.contains(&len) {
            return None;
        }
        let (value, after) = rest.split_at(len);
        rest = after;
        value.parse().ok()
    };
    let year = i32::try_from(number(4..=4)?).ok()?;
    let month = u32::try_from(number(1..=2)?).ok()?;
    let day = u32::try_from(number(1..=2)?).ok()?;
    let hour = u32::try_from(number(1..=2)?).ok()?;
    let minute = u32::try_from(number(1..=2)?).ok()?;
    let second = u32::try_from(number(1..=2)?).ok()?;

    let mut nanos = 0;
    if let Some(after) = rest.strip_prefix(['.', ',']) {
        let len = after.bytes().take_while(u8::is_ascii_digit).count();
        let digits: String = after[..len]
            .chars()
            .chain("000000000".chars())
            .take(9)
            .collect();
        nanos = digits.parse().ok()?;
        rest = &after[len..];
    }
    let rest = rest.trim();
    let offset_min = if rest.is_empty() || rest.eq_ignore_ascii_case("z") {
        0
    } else {
        let sign = match rest.chars().next()? {
            '+' => 1,
            '-' => -1,
            _ => return None,
        };
        let digits: String = rest[1..].chars().filter(char::is_ascii_digit).collect();
        if !matches!(digits.len(), 2 | 4) {
            return None;
        }
        let hours: i64 = digits[..2].parse().ok()?;
        let minutes: i64 = digits
            .get(2..)
            .filter(|m| !m.is_empty())
            .map_or(Some(0), |m| m.parse().ok())?;
        sign * (hours * 60 + minutes)
    };
    NaiveDate::from_ymd_opt(year, month, day)?
        .and_hms_nano_opt(hour, minute, second.min(59), nanos)?
        .and_utc()
        .checked_sub_signed(TimeDelta::minutes(offset_min))
}

/// Reads a length of time, `PT60S`, `PT1M30.5S`, `P1DT2H`. Months and years
/// have no length and are not one.
pub fn read_lasting(text: &str) -> Option<Duration> {
    let mut rest = text.trim().strip_prefix('P')?;
    let mut seconds = 0f64;
    let mut in_time = false;
    let mut any = false;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('T') {
            in_time = true;
            rest = after;
            continue;
        }
        let len = rest
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'.')
            .count();
        let number: f64 = rest[..len].parse().ok()?;
        let unit = rest[len..].chars().next()?;
        let each = match (in_time, unit) {
            (false, 'W') => 7.0 * 86_400.0,
            (false, 'D') => 86_400.0,
            (true, 'H') => 3_600.0,
            (true, 'M') => 60.0,
            (true, 'S') => 1.0,
            // `P0Y0M0DT0H1M0S`: written by devices that write every place.
            (false, 'Y' | 'M') if number == 0.0 => 0.0,
            _ => return None,
        };
        seconds += number * each;
        any = true;
        rest = &rest[len + unit.len_utf8()..];
    }
    (any && seconds.is_finite() && seconds < 1e9).then(|| Duration::from_secs_f64(seconds))
}

/// A zone as the standard has it, the POSIX text `CET-1CEST,M3.5.0/2,M10.5.0/3`,
/// in our words: minutes east of UTC, and the rule of summer time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Minutes to add to UTC. POSIX writes it the other way round.
    pub offset_min: i32,
    pub summer: Option<Summer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summer {
    pub shift_min: i32,
    pub from: Turn,
    pub to: Turn,
}

/// The moment in a year when the clock is moved: a weekday of a month at a
/// time, by the clock as it was before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    /// 1 to 12.
    pub month: u32,
    /// 1 to 4, and 5 for the last of its month.
    pub week: u32,
    /// 0 is Sunday.
    pub day: u32,
    /// Minutes after midnight.
    pub minute: i32,
}

impl Zone {
    /// Reads the POSIX text. `None` for anything else: some devices give the
    /// name of a city, and guessing its rule would be inventing it.
    pub fn read(text: &str) -> Option<Zone> {
        let mut rest = text.trim();
        name(&mut rest)?;
        let offset_min = -offset(&mut rest)?;
        if rest.is_empty() {
            return Some(Zone {
                offset_min,
                summer: None,
            });
        }
        name(&mut rest)?;
        let shift_min = if rest.is_empty() || rest.starts_with(',') {
            60
        } else {
            -offset(&mut rest)? - offset_min
        };
        let mut turns = rest.strip_prefix(',')?.split(',').map(turn);
        let summer = Summer {
            shift_min,
            from: turns.next()??,
            to: turns.next()??,
        };
        Some(Zone {
            offset_min,
            summer: Some(summer),
        })
    }

    /// Writes it as cameras are known to read it: with plain letters for the
    /// names, because the newer form with brackets is refused by some.
    pub fn write(&self) -> String {
        let offset = |minutes: i32| {
            let (sign, minutes) = if minutes < 0 {
                ("-", -minutes)
            } else {
                ("", minutes)
            };
            match (minutes / 60, minutes % 60) {
                (hours, 0) => format!("{sign}{hours}"),
                (hours, rest) => format!("{sign}{hours}:{rest:02}"),
            }
        };
        let mut text = format!("UTC{}", offset(-self.offset_min));
        if let Some(summer) = &self.summer {
            text.push_str("DST");
            if summer.shift_min != 60 {
                text.push_str(&offset(-self.offset_min - summer.shift_min));
            }
            for turn in [&summer.from, &summer.to] {
                text.push_str(&format!(",M{}.{}.{}", turn.month, turn.week, turn.day));
                // Two in the morning is what is meant when nothing is said.
                if turn.minute != 120 {
                    text.push_str(&format!("/{}", offset(turn.minute)));
                }
            }
        }
        text
    }

    /// UTC for a local time of this zone.
    fn to_utc(self, local: NaiveDateTime, summer_on: bool) -> DateTime<Utc> {
        let mut offset = self.offset_min;
        if let Some(summer) = self.summer.filter(|_| summer_on)
            && summer.holds(local)
        {
            offset += summer.shift_min;
        }
        local
            .and_utc()
            .checked_sub_signed(TimeDelta::minutes(offset.into()))
            .unwrap_or_else(|| local.and_utc())
    }
}

impl Summer {
    /// Whether a local time lies in summer. In the hour that happens twice it
    /// may be wrong, and nobody can know better.
    fn holds(&self, local: NaiveDateTime) -> bool {
        use chrono::Datelike;
        let year = local.date().year();
        let (Some(from), Some(to)) = (self.from.in_year(year), self.to.in_year(year)) else {
            return false;
        };
        if from <= to {
            (from..to).contains(&local)
        } else {
            // South of the equator summer spans the new year.
            local >= from || local < to
        }
    }
}

impl Turn {
    fn in_year(&self, year: i32) -> Option<NaiveDateTime> {
        use chrono::Datelike;
        let first = NaiveDate::from_ymd_opt(year, self.month, 1)?;
        let ahead = (7 + self.day - first.weekday().num_days_from_sunday()) % 7;
        let mut day = 1 + ahead + (self.week - 1) * 7;
        while NaiveDate::from_ymd_opt(year, self.month, day).is_none() {
            day = day.checked_sub(7)?;
        }
        NaiveDate::from_ymd_opt(year, self.month, day)?
            .and_hms_opt(0, 0, 0)?
            .checked_add_signed(TimeDelta::minutes(self.minute.into()))
    }
}

/// The name of a zone: letters, or anything between brackets.
fn name(rest: &mut &str) -> Option<()> {
    let len = if let Some(after) = rest.strip_prefix('<') {
        after.find('>')? + 2
    } else {
        rest.bytes().take_while(u8::is_ascii_alphabetic).count()
    };
    if len < 3 {
        return None;
    }
    *rest = &rest[len..];
    Some(())
}

/// `-1`, `+8:00:00`, `5:30`, in minutes.
fn offset(rest: &mut &str) -> Option<i32> {
    let (sign, after) = match rest.strip_prefix('-') {
        Some(after) => (-1, after),
        None => (1, rest.strip_prefix('+').unwrap_or(rest)),
    };
    let len = after
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b':')
        .count();
    let mut parts = after[..len].split(':').map(|part| part.parse::<i32>().ok());
    let hours = parts.next()??;
    let minutes = parts.next().unwrap_or(Some(0))?;
    if hours > 167 || minutes > 59 {
        return None;
    }
    *rest = &after[len..];
    Some(sign * (hours * 60 + minutes))
}

/// `M3.5.0/2`. The two other forms POSIX has (a day of the year) are left
/// alone: our words cannot say them.
fn turn(text: &str) -> Option<Turn> {
    let (date, mut time) = match text.trim().split_once('/') {
        Some((date, time)) => (date, time),
        None => (text.trim(), "2"),
    };
    let mut parts = date
        .strip_prefix('M')?
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    let (month, week, day) = (parts.next()??, parts.next()??, parts.next()??);
    let minute = offset(&mut time)?;
    let fits = (1..=12).contains(&month) && (1..=5).contains(&week) && day <= 6;
    (fits && time.is_empty()).then_some(Turn {
        month,
        week,
        day,
        minute,
    })
}
