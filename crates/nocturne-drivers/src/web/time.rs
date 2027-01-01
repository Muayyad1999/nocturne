//! A device's own time: its zone, its summer rule, and the ways makes write a
//! moment. Nothing here reads a clock.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveDateTime, TimeDelta, Timelike, Utc};
use serde::{Deserialize, Serialize};

/// When summer time turns: the last Sunday in March at two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    /// 1 to 12.
    pub month: u32,
    /// 1 to 4, and 5 for the last.
    pub week: u32,
    /// 0 is Sunday.
    pub day: u32,
    pub hour: u32,
}

impl Turn {
    fn in_year(self, year: i32) -> Option<NaiveDateTime> {
        let first = NaiveDate::from_ymd_opt(year, self.month, 1)?;
        let ahead = (7 + self.day - first.weekday().num_days_from_sunday()) % 7;
        let mut date = first.checked_add_days(Days::new(u64::from(
            ahead + 7 * (self.week.clamp(1, 5) - 1),
        )))?;
        while date.month() != self.month {
            date = date.checked_sub_days(Days::new(7))?;
        }
        date.and_hms_opt(self.hour.min(23), 0, 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summer {
    pub shift_min: i32,
    pub from: Turn,
    pub to: Turn,
}

/// What a device adds to UTC to show its own time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zone {
    pub offset_min: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summer: Option<Summer>,
}

impl Zone {
    pub fn local(&self, utc: DateTime<Utc>) -> Option<NaiveDateTime> {
        utc.naive_utc()
            .checked_add_signed(TimeDelta::minutes(i64::from(self.ahead_min(utc))))
    }

    /// The offset at that moment, summer time with it.
    pub fn ahead_min(&self, utc: DateTime<Utc>) -> i32 {
        self.offset_min
            + self.summer.map_or(0, |summer| {
                if self.is_summer(summer, utc) {
                    summer.shift_min
                } else {
                    0
                }
            })
    }

    fn is_summer(&self, summer: Summer, utc: DateTime<Utc>) -> bool {
        let offset = TimeDelta::minutes(i64::from(self.offset_min));
        let Some(standard) = utc.naive_utc().checked_add_signed(offset) else {
            return false;
        };
        let shift = TimeDelta::minutes(i64::from(summer.shift_min));
        let (Some(from), Some(to)) = (
            summer.from.in_year(standard.year()),
            // The end is said in summer time, as people read it off the wall.
            summer
                .to
                .in_year(standard.year())
                .and_then(|to| to.checked_sub_signed(shift)),
        ) else {
            return false;
        };
        if from <= to {
            from <= standard && standard < to
        } else {
            standard >= from || standard < to
        }
    }

    /// A moment the device wrote without a zone. In the hour that comes twice
    /// it is the first of the two; one that never was is read as if the clock
    /// had not been turned yet.
    pub fn utc(&self, local: NaiveDateTime) -> Option<DateTime<Utc>> {
        let back = |minutes: i32| {
            local
                .checked_sub_signed(TimeDelta::minutes(i64::from(minutes)))
                .map(|naive| naive.and_utc())
        };
        if let Some(summer) = self.summer {
            let early = back(self.offset_min + summer.shift_min)?;
            if self.is_summer(summer, early) {
                return Some(early);
            }
        }
        back(self.offset_min)
    }
}

/// Whether a text writes a moment when it is used as a format.
pub fn is_format(format: &str) -> bool {
    let mut fields = 0;
    for item in chrono::format::StrftimeItems::new(format) {
        match item {
            chrono::format::Item::Error => return false,
            chrono::format::Item::Numeric(..) => fields += 1,
            _ => {}
        }
    }
    fields >= 6
}

/// A moment in a `format` of a file: `epoch`, or strftime.
pub fn written(moment: NaiveDateTime, format: &str) -> String {
    if format == "epoch" {
        moment.and_utc().timestamp().to_string()
    } else {
        moment.format(format).to_string()
    }
}

/// `2011-7-3 21:02:32`, with or without the zeros.
pub fn device_local(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S").ok()
}

/// A moment in the spelling of ISO 8601, with its zone where it has one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Iso {
    Sure(DateTime<chrono::FixedOffset>),
    Local(NaiveDateTime),
}

pub fn iso(text: &str) -> Option<Iso> {
    let text = text.trim();
    if let Ok(moment) = DateTime::parse_from_rfc3339(text) {
        return Some(Iso::Sure(moment));
    }
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .map(Iso::Local)
}

/// How a moment of ours is written: UTC, whole seconds.
pub fn ours(utc: DateTime<Utc>) -> String {
    utc.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A device's own time whose zone nobody knows: without the `Z`, so that it
/// cannot be taken for a moment.
pub fn ours_local(local: NaiveDateTime) -> String {
    local.format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// `GMT+08:00` → 480.
pub fn gmt_text(text: &str) -> Option<i32> {
    let rest = text.trim().strip_prefix("GMT")?;
    if rest.is_empty() {
        return Some(0);
    }
    let (sign, rest) = match rest.split_at_checked(1)? {
        ("+", rest) => (1, rest),
        ("-", rest) => (-1, rest),
        _ => return None,
    };
    let (hours, minutes) = rest.split_once(':')?;
    let (hours, minutes) = (two_digits(hours)?, two_digits(minutes)?);
    (hours <= 15 && minutes < 60).then_some(sign * (hours * 60 + minutes) as i32)
}

fn two_digits(text: &str) -> Option<u32> {
    let plain = (1..=2).contains(&text.len()) && text.bytes().all(|sign| sign.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten()
}

pub fn as_gmt_text(offset_min: i32) -> String {
    let sign = if offset_min < 0 { '-' } else { '+' };
    let minutes = offset_min.unsigned_abs();
    format!("GMT{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

/// One text for the zone and the summer rule, in the spelling of POSIX
/// (`CET-1CEST,M3.5.0,M10.5.0/3`) or in the one a maker made of it
/// (`CST-8:00:00DST01:00:00,M4.1.0/02:00:00,M10.5.0/02:00:00`), where the
/// second number is the shift and not an offset.
#[derive(Clone, Debug, PartialEq)]
pub struct Posix {
    name: String,
    offset_min: i32,
    /// How many parts the offset is written with: `8`, `8:00`, `8:00:00`.
    parts: usize,
    /// Everything behind the offset, as it came.
    tail: String,
    summer: Option<Summer>,
}

impl Posix {
    pub fn read(text: &str) -> Option<Posix> {
        let text = text.trim();
        let (name, rest) = zone_name(text)?;
        let (west, parts, tail) = offset(rest)?;
        let summer = if tail.is_empty() {
            None
        } else {
            Some(summer(tail, west)?)
        };
        Some(Posix {
            name: name.to_string(),
            offset_min: -west,
            parts,
            tail: tail.to_string(),
            summer,
        })
    }

    pub fn zone(&self) -> Zone {
        Zone {
            offset_min: self.offset_min,
            summer: self.summer,
        }
    }

    /// The same text with another offset; the summer rule stays as it came.
    pub fn with_offset(&self, offset_min: i32) -> String {
        let west = -offset_min;
        let sign = if west < 0 { "-" } else { "" };
        let minutes = west.unsigned_abs();
        let (hours, rest) = (minutes / 60, minutes % 60);
        let offset = match self.parts {
            1 if rest == 0 => format!("{hours}"),
            1 | 2 => format!("{hours}:{rest:02}"),
            _ => format!("{hours}:{rest:02}:00"),
        };
        let text = format!("{}{sign}{offset}{}", self.name, self.tail);
        // By the book the tail may hold the offset in summer, which goes along
        // with the other one: else `CET-1CEST-2` an hour further east has no
        // summer time any more.
        let same = Posix::read(&text).is_some_and(|read| read.summer == self.summer);
        if same || self.tail.is_empty() {
            return text;
        }
        Posix {
            offset_min,
            ..self.clone()
        }
        .with_summer(self.summer)
    }

    /// The same zone with another summer rule, or none.
    pub fn with_summer(&self, summer: Option<Summer>) -> String {
        let bare = Posix {
            tail: String::new(),
            ..self.clone()
        };
        let head = bare.with_offset(self.offset_min);
        let Some(summer) = summer else {
            return head;
        };
        let turn = |turn: Turn| {
            let hour = if self.parts == 3 {
                format!("{:02}:00:00", turn.hour)
            } else {
                turn.hour.to_string()
            };
            format!(",M{}.{}.{}/{hour}", turn.month, turn.week, turn.day)
        };
        let shift = if self.parts == 3 {
            format!(
                "{:02}:{:02}:00",
                summer.shift_min / 60,
                summer.shift_min % 60
            )
        } else if summer.shift_min == 60 {
            String::new()
        } else {
            let west = -(self.offset_min + summer.shift_min);
            let sign = if west < 0 { "-" } else { "" };
            format!(
                "{sign}{}:{:02}",
                west.unsigned_abs() / 60,
                west.unsigned_abs() % 60
            )
        };
        format!("{head}DST{shift}{}{}", turn(summer.from), turn(summer.to))
    }
}

fn zone_name(text: &str) -> Option<(&str, &str)> {
    let end = if text.starts_with('<') {
        text.find('>')? + 1
    } else {
        text.find(|sign: char| !sign.is_ascii_alphabetic())
            .unwrap_or(text.len())
    };
    (3..=32).contains(&end).then(|| text.split_at(end))
}

/// `-8:30:00,…` → minutes west, the number of its parts, the rest.
fn offset(text: &str) -> Option<(i32, usize, &str)> {
    let (sign, text) = match text.as_bytes().first()? {
        b'-' => (-1, &text[1..]),
        b'+' => (1, &text[1..]),
        _ => (1, text),
    };
    let end = text
        .find(|sign: char| !sign.is_ascii_digit() && sign != ':')
        .unwrap_or(text.len());
    let (clock, rest) = text.split_at(end);
    let parts: Vec<u32> = clock.split(':').map(two_digits).collect::<Option<_>>()?;
    let (hours, minutes) = (*parts.first()?, parts.get(1).copied().unwrap_or(0));
    if parts.len() > 3 || hours > 24 || minutes > 59 {
        return None;
    }
    Some((sign * (hours * 60 + minutes) as i32, parts.len(), rest))
}

fn summer(tail: &str, west: i32) -> Option<Summer> {
    let (_, rest) = zone_name(tail)?;
    let (shift_min, rest) = if rest.starts_with(',') {
        (60, rest)
    } else {
        let (said, _, rest) = offset(rest)?;
        // By the book this is the offset in summer; one make writes the shift
        // itself there. In the west of the Atlantic both could be meant:
        // `AST4:00:00DST01:00:00` is an hour and not three. So the reading that
        // gives an hour goes first, then the book.
        let readings = [west - said, said];
        let shift = *readings
            .iter()
            .find(|shift| **shift == 60)
            .or_else(|| readings.iter().find(|shift| (1..=180).contains(*shift)))?;
        (shift, rest)
    };
    let mut turns = rest.strip_prefix(',')?.split(',').map(turn);
    let (from, to) = (turns.next()??, turns.next()??);
    if turns.next().is_some() {
        return None;
    }
    Some(Summer {
        shift_min,
        from,
        to,
    })
}

fn turn(text: &str) -> Option<Turn> {
    let (rule, hour) = match text.split_once('/') {
        Some((rule, clock)) => (rule, {
            let mut parts = clock.split(':');
            let hour = two_digits(parts.next()?)?;
            if parts.any(|part| two_digits(part) != Some(0)) {
                return None;
            }
            hour
        }),
        None => (text, 2),
    };
    let numbers: Vec<u32> = rule
        .strip_prefix('M')?
        .split('.')
        .map(two_digits)
        .collect::<Option<_>>()?;
    let [month, week, day] = numbers.as_slice() else {
        return None;
    };
    let fits = (1..=12).contains(month) && (1..=5).contains(week) && *day <= 6 && hour <= 23;
    fits.then_some(Turn {
        month: *month,
        week: *week,
        day: *day,
        hour,
    })
}

/// Seconds since midnight of `8:30`, `08:30:00`; `24:00` is the end of the day.
pub fn clock(text: &str) -> Option<u32> {
    let parts: Vec<u32> = text
        .trim()
        .split(':')
        .map(two_digits)
        .collect::<Option<_>>()?;
    let (hours, minutes, seconds) = match parts.as_slice() {
        [hours, minutes] => (*hours, *minutes, 0),
        [hours, minutes, seconds] => (*hours, *minutes, *seconds),
        _ => return None,
    };
    let all = hours * 3600 + minutes * 60 + seconds;
    (minutes < 60 && seconds < 60 && all <= 86_400).then_some(all)
}

/// As people write it: seconds only where there are any.
pub fn as_clock(seconds: u32) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if rest == 0 {
        format!("{hours:02}:{minutes:02}")
    } else {
        format!("{hours:02}:{minutes:02}:{rest:02}")
    }
}

pub fn as_long_clock(seconds: u32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// Moments a request can hold: a device that is asked for the year 20000
/// answers anything.
pub fn is_usable(moment: DateTime<Utc>) -> bool {
    (1970..=2099).contains(&moment.year()) && moment.nanosecond() < 2_000_000_000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(text: &str) -> DateTime<Utc> {
        text.parse().expect("a moment")
    }

    fn central_europe() -> Zone {
        Posix::read("CET-1CEST,M3.5.0,M10.5.0/3")
            .expect("a zone")
            .zone()
    }

    #[test]
    fn a_local_time_and_utc_are_one_moment_on_both_sides_of_a_turn() {
        let zone = central_europe();
        for (utc, local) in [
            ("2026-01-15T11:00:00Z", "2026-1-15 12:00:00"),
            ("2026-03-29T00:59:59Z", "2026-3-29 1:59:59"),
            ("2026-03-29T01:00:00Z", "2026-3-29 3:00:00"),
            ("2026-07-01T10:00:00Z", "2026-7-1 12:00:00"),
            ("2026-10-25T00:59:59Z", "2026-10-25 2:59:59"),
            ("2026-10-25T02:00:00Z", "2026-10-25 3:00:00"),
        ] {
            let there = device_local(local).expect("a local time");
            assert_eq!(zone.local(moment(utc)), Some(there), "{utc}");
            assert_eq!(zone.utc(there), Some(moment(utc)), "{local}");
        }
        // This hour comes twice: the first of the two.
        assert_eq!(
            zone.utc(device_local("2026-10-25 2:30:00").expect("a local time")),
            Some(moment("2026-10-25T00:30:00Z"))
        );
    }

    #[test]
    fn summer_in_the_south_goes_over_the_new_year() {
        let zone = Posix::read("AEST-10AEDT,M10.1.0,M4.1.0/3")
            .expect("a zone")
            .zone();
        assert_eq!(zone.ahead_min(moment("2026-01-15T00:00:00Z")), 660);
        assert_eq!(zone.ahead_min(moment("2026-06-15T00:00:00Z")), 600);
        assert_eq!(zone.ahead_min(moment("2026-12-15T00:00:00Z")), 660);
    }

    #[test]
    fn each_half_of_a_zone_text_changes_alone() {
        // The form of the maker's guide, ISAPI (General Application), `timeZone`.
        let text = "CST-8:00:00DST01:00:00,M4.1.0/02:00:00,M10.5.0/02:00:00";
        let read = Posix::read(text).expect("a zone");
        assert_eq!(read.zone().offset_min, 480);
        let summer = read.zone().summer.expect("a summer rule");
        assert_eq!(summer.shift_min, 60);
        assert_eq!((summer.from.month, summer.from.week), (4, 1));
        assert_eq!(read.with_offset(480), text);
        assert_eq!(read.with_summer(Some(summer)), text);
        assert_eq!(
            read.with_offset(-210),
            "CST3:30:00DST01:00:00,M4.1.0/02:00:00,M10.5.0/02:00:00"
        );
        assert_eq!(read.with_summer(None), "CST-8:00:00");
        let bare = Posix::read("CST-8:00:00").expect("a zone");
        assert_eq!(bare.with_summer(Some(summer)), text);
        let book = Posix::read("CET-1").expect("a zone");
        assert_eq!(
            Posix::read(&book.with_summer(Some(summer)))
                .expect("what was written is read")
                .zone()
                .summer,
            Some(summer)
        );
    }

    #[test]
    fn a_clock_at_the_beginning_of_time_is_no_fault_of_ours() {
        for day in 0..7 {
            let turn = |month| Turn {
                month,
                week: 1,
                day,
                hour: 0,
            };
            let zone = Zone {
                offset_min: -600,
                summer: Some(Summer {
                    shift_min: 120,
                    from: turn(10),
                    to: turn(1),
                }),
            };
            assert!(zone.utc(NaiveDateTime::MIN).is_some());
        }
    }

    #[test]
    fn summer_time_turns_the_clock_by_an_hour_west_of_the_atlantic_too() {
        for (text, offset, shift) in [
            (
                "AST4:00:00DST01:00:00,M3.2.0/02:00:00,M11.1.0/02:00:00",
                -240,
                60,
            ),
            (
                "BRT3:00:00DST01:00:00,M10.3.0/00:00:00,M2.3.0/00:00:00",
                -180,
                60,
            ),
            (
                "NST3:30:00DST01:00:00,M3.2.0/02:00:00,M11.1.0/02:00:00",
                -210,
                60,
            ),
            ("AST4ADT3,M3.2.0,M11.1.0", -240, 60),
            ("EST5EDT,M3.2.0,M11.1.0", -300, 60),
            ("<+1030>-10:30<+11>-11,M10.1.0,M4.1.0", 630, 30),
        ] {
            let zone = Posix::read(text).expect(text).zone();
            assert_eq!(zone.offset_min, offset, "{text}");
            assert_eq!(zone.summer.expect(text).shift_min, shift, "{text}");
        }
    }

    #[test]
    fn another_offset_leaves_the_summer_rule_as_it_was() {
        for text in [
            "CET-1CEST-2,M3.5.0,M10.5.0/3",
            "EST5EDT4,M3.2.0,M11.1.0",
            "CST-8:00:00DST01:00:00,M4.1.0/02:00:00,M10.5.0/02:00:00",
        ] {
            let read = Posix::read(text).expect(text);
            for offset in [-300, -210, 0, 60, 120, 345, 780] {
                let other = read.with_offset(offset);
                let zone = Posix::read(&other).expect(&other).zone();
                assert_eq!(zone.offset_min, offset, "{other}");
                assert_eq!(zone.summer, read.zone().summer, "{other}");
            }
        }
    }

    #[test]
    fn a_zone_that_is_none_is_not_guessed() {
        for text in [
            "",
            "CST",
            "-8",
            "CST-99",
            "CST-8DST99,M4.1.0,M10.5.0",
            "CST-8DST,M13.1.0,M1.1.0",
            "CST-8DST,M1.1.0",
        ] {
            assert_eq!(Posix::read(text), None, "{text}");
        }
        assert_eq!(gmt_text("GMT+08:00"), Some(480));
        assert_eq!(gmt_text("GMT-03:30"), Some(-210));
        assert_eq!(gmt_text("UTC+8"), None);
        for offset in [-720, -210, 0, 345, 840] {
            assert_eq!(gmt_text(&as_gmt_text(offset)), Some(offset));
        }
    }

    #[test]
    fn a_format_must_write_a_whole_moment() {
        assert!(is_format("%Y_%m_%d_%H_%M_%S"));
        assert!(is_format("%Y%m%dT%H%M%SZ"));
        assert!(!is_format("%Y-%m-%d"));
        assert!(!is_format("%Q"));
        assert!(!is_format("now"));
    }
}
