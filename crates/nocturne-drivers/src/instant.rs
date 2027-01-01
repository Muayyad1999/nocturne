//! A moment as a device prints it, read by the formats its profile declares.
//!
//! How a platform writes a date is data: a list of formats in a small set of
//! tokens (`%Y %m %d %e %b %a %H %M %S` and literal text), tried in order.
//! This is the one place that reads them, and it knows no vendor's dates.
//!
//! What comes out is a number of seconds on the device's own clock. It means
//! nothing beside any other clock, Nocturne's included, and is only ever
//! compared with another moment of the same device: a zone, or a clock that is
//! years out, changes nothing about the difference of two readings.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Weekday};
use serde::{Deserialize, Serialize};

/// A moment on a device's own clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInstant {
    /// As the device printed it.
    pub text: String,
    pub seconds: i64,
}

/// The tokens of a format, each with the part of a moment it gives. `%a` is
/// the day of the week, which the rest says already.
pub(crate) const TOKENS: [(char, &str); 9] = [
    ('Y', "the year"),
    ('m', "the month"),
    ('b', "the month"),
    ('d', "the day"),
    ('e', "the day"),
    ('H', "the hour"),
    ('M', "the minute"),
    ('S', "the second"),
    ('a', ""),
];

/// The parts of a date, and those of a time of day.
pub(crate) const DATE: &[&str] = &["the year", "the month", "the day"];
pub(crate) const TIME: &[&str] = &["the hour", "the minute", "the second"];

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [(&str, Weekday); 7] = [
    ("mon", Weekday::Mon),
    ("tue", Weekday::Tue),
    ("wed", Weekday::Wed),
    ("thu", Weekday::Thu),
    ("fri", Weekday::Fri),
    ("sat", Weekday::Sat),
    ("sun", Weekday::Sun),
];

/// A year a format leaves out is looked for up to here: 29 February comes
/// again after eight years at most.
const YEARS: i32 = 8;

/// Reads `text` by the first format the whole of it fits.
///
/// `now` is the device's clock, for a format that leaves out the year or the
/// whole date (RouterOS 6 prints `05:22:26` for today and `jan/02 11:20:43`
/// for another day): the text is then the next such moment from `now` on, over
/// midnight and over the New Year. Without `now` such a format reads nothing.
///
/// A moment that has passed therefore reads as one far ahead. Whoever knows
/// how far ahead it can be must tell the two apart (`guard::Guard::due`).
pub(crate) fn read(
    text: &str,
    formats: &[String],
    now: Option<&DeviceInstant>,
) -> Option<DeviceInstant> {
    let now = now.and_then(|now| {
        chrono::DateTime::from_timestamp(now.seconds, 0).map(|now| now.naive_utc())
    });
    formats.iter().find_map(|format| {
        let parts = Parts::of(text.trim(), format)?;
        Some(DeviceInstant {
            text: text.trim().to_string(),
            seconds: parts.moment(now)?.and_utc().timestamp(),
        })
    })
}

/// What a text gives by one format.
#[derive(Default)]
struct Parts {
    year: Option<i32>,
    month: Option<u32>,
    day: Option<u32>,
    weekday: Option<Weekday>,
    hour: u32,
    minute: u32,
    second: u32,
}

impl Parts {
    /// `None` unless the whole text is of this form.
    fn of(text: &str, format: &str) -> Option<Parts> {
        let mut parts = Parts::default();
        let mut rest = text;
        let mut format = format.trim().chars();
        while let Some(ch) = format.next() {
            if ch.is_whitespace() {
                // Devices line figures up: `Jan  1` is `Jan 1`.
                let left = rest.trim_start();
                if left.len() == rest.len() {
                    return None;
                }
                rest = left;
                continue;
            }
            if ch != '%' {
                rest = rest.strip_prefix(ch)?;
                continue;
            }
            match format.next()? {
                'Y' => parts.year = Some(digits(&mut rest, 4, 4)? as i32),
                'm' => parts.month = Some(digits(&mut rest, 1, 2)?),
                'b' => {
                    let name = name(&mut rest)?;
                    let at = MONTHS.iter().position(|month| *month == name)?;
                    parts.month = Some(at as u32 + 1);
                }
                'd' | 'e' => parts.day = Some(digits(&mut rest, 1, 2)?),
                'a' => {
                    let name = name(&mut rest)?;
                    parts.weekday = Some(DAYS.iter().find(|(day, _)| *day == name)?.1);
                }
                'H' => parts.hour = digits(&mut rest, 1, 2)?,
                'M' => parts.minute = digits(&mut rest, 2, 2)?,
                'S' => parts.second = digits(&mut rest, 2, 2)?,
                _ => return None,
            }
        }
        rest.is_empty().then_some(parts)
    }

    fn moment(&self, now: Option<NaiveDateTime>) -> Option<NaiveDateTime> {
        let at = |date: NaiveDate| {
            date.and_hms_opt(self.hour, self.minute, self.second)
                // A day of the week that the date does not have says that the
                // date was read wrongly (the day taken for the month).
                .filter(|moment| self.weekday.is_none_or(|day| day == moment.weekday()))
        };
        match (self.year, self.month, self.day) {
            (Some(year), Some(month), Some(day)) => at(NaiveDate::from_ymd_opt(year, month, day)?),
            (None, Some(month), Some(day)) => {
                let now = now?;
                (now.year()..=now.year().checked_add(YEARS)?)
                    .filter_map(|year| at(NaiveDate::from_ymd_opt(year, month, day)?))
                    .find(|moment| *moment >= now)
            }
            (None, None, None) => {
                let now = now?;
                let today = at(now.date());
                today
                    .filter(|moment| *moment >= now)
                    .or_else(|| at(now.date().succ_opt()?))
            }
            _ => None,
        }
    }
}

/// Between `least` and `most` digits, as many as there are.
fn digits(text: &mut &str, least: usize, most: usize) -> Option<u32> {
    let length = text
        .bytes()
        .take(most)
        .take_while(u8::is_ascii_digit)
        .count();
    if length < least {
        return None;
    }
    let (number, rest) = text.split_at(length);
    *text = rest;
    number.parse().ok()
}

/// The three letters of a month or a day, whatever their case.
fn name(text: &mut &str) -> Option<String> {
    let (name, rest) = text.split_at_checked(3)?;
    *text = rest;
    Some(name.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formats(formats: &[&str]) -> Vec<String> {
        formats.iter().map(|format| format.to_string()).collect()
    }

    fn at(text: &str) -> i64 {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
            .unwrap()
            .and_utc()
            .timestamp()
    }

    fn clock(text: &str) -> DeviceInstant {
        DeviceInstant {
            text: text.into(),
            seconds: at(text),
        }
    }

    /// The four ways RouterOS 7.16.2 and 6.49.17 print a next run (Cloud Hosted
    /// Router, 1 January 2027).
    fn routeros() -> Vec<String> {
        formats(&[
            "%Y-%m-%d %H:%M:%S",
            "%b/%d/%Y %H:%M:%S",
            "%b/%d %H:%M:%S",
            "%H:%M:%S",
        ])
    }

    #[test]
    fn a_date_in_either_declared_format_is_the_same_instant() {
        let both = formats(&["%b/%d/%Y %H:%M:%S", "%Y-%m-%d %H:%M:%S"]);
        let six = read("mar/04/2020 05:11:12", &both, None).unwrap();
        let seven = read("2020-03-04 05:11:12", &both, None).unwrap();
        assert_eq!(six.seconds, seven.seconds);
        assert_eq!(seven.seconds, at("2020-03-04 05:11:12"));
        assert_eq!(six.text, "mar/04/2020 05:11:12", "kept as it was printed");

        // The lab radio writes its clock in one form and a next run in another.
        let lab = formats(&["%H:%M:%S %a %b %e %Y", "%Y/%m/%d-%H:%M:%S"]);
        let clock = read("02:33:00 Mon Jan 1 2024", &lab, None).unwrap();
        let next = read("2024/01/01-02:34:40", &lab, None).unwrap();
        assert_eq!(next.seconds - clock.seconds, 100);
        // Lined up, in capitals: one moment still.
        let padded = read("  02:33:00 MON JAN  1 2024 ", &lab, None).unwrap();
        assert_eq!(padded.seconds, clock.seconds);
    }

    #[test]
    fn a_date_in_no_declared_format_is_not_an_instant() {
        let formats = formats(&["%Y-%m-%d %H:%M:%S", "%H:%M:%S %a %b %e %Y"]);
        for text in [
            "",
            "never",
            "2020-03-04",
            "2020-03-04 05:11",
            "2020-03-04 05:11:12 UTC",
            "x2020-03-04 05:11:12",
            "20-03-04 05:11:12",
            "2020-03-0405:11:12",
            // No such day, month, hour, minute or second.
            "2021-02-29 05:11:12",
            "2020-13-04 05:11:12",
            "2020-00-04 05:11:12",
            "2020-03-04 24:00:00",
            "2020-03-04 05:60:12",
            "2020-03-04 05:11:60",
            // The first of January 2024 was a Monday.
            "02:33:00 Tue Jan 1 2024",
            "02:33:00 Mon Foo 1 2024",
            "02:33:00 Mo\u{e9} Jan 1 2024",
        ] {
            assert_eq!(read(text, &formats, None), None, "{text:?}");
        }
    }

    #[test]
    fn a_moment_without_its_date_is_the_next_one_from_the_devices_clock_on() {
        for (now, text, is) in [
            // Today, tomorrow, and the same second.
            ("2027-01-01 05:11:12", "05:22:26", "2027-01-01 05:22:26"),
            ("2027-01-01 23:59:30", "00:01:10", "2027-01-02 00:01:10"),
            ("2027-01-01 05:22:26", "05:22:26", "2027-01-01 05:22:26"),
            // Over the New Year, and over the end of a February.
            ("2026-12-31 23:59:30", "00:01:10", "2027-01-01 00:01:10"),
            ("2028-02-28 23:59:30", "00:01:10", "2028-02-29 00:01:10"),
            // The day is given and the year is not.
            (
                "2027-01-01 05:11:12",
                "jan/02 11:20:43",
                "2027-01-02 11:20:43",
            ),
            (
                "2026-12-31 23:59:30",
                "jan/01 00:01:10",
                "2027-01-01 00:01:10",
            ),
            (
                "2027-03-01 00:00:00",
                "feb/29 10:00:00",
                "2028-02-29 10:00:00",
            ),
            // All of it is given: nothing is guessed, and it may have passed.
            (
                "2027-01-01 05:11:12",
                "jan/01/2026 00:00:27",
                "2026-01-01 00:00:27",
            ),
        ] {
            let read = read(text, &routeros(), Some(&clock(now))).unwrap();
            assert_eq!(read.seconds, at(is), "{text} from {now}");
        }
        // Without the clock nothing says which day it is.
        assert_eq!(read("05:22:26", &routeros(), None), None);
        assert_eq!(read("jan/02 11:20:43", &routeros(), None), None);
    }

    #[test]
    fn a_moment_that_has_just_passed_is_read_as_far_ahead() {
        // An entry of RouterOS 6 that is overdue goes on printing its time of
        // today. That it is overdue is for whoever knows its interval to say.
        let now = clock("2027-01-01 13:00:01");
        let read = read("12:00:42", &routeros(), Some(&now)).unwrap();
        assert_eq!(read.seconds - now.seconds, 86_400 - 3_559);
    }
}
