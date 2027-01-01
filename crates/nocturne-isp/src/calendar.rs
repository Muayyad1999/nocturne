//! The business's calendar: where midnight is.
//!
//! A billing period is a calendar month, an invoice falls due on a day, and
//! it is overdue when that day is over. Each of those needs to know where a
//! day begins, and there are three candidates: UTC, the zone of whichever
//! browser happens to be open, and the zone the ISP does business in. Only
//! the last one is the same for every operator and every script, and only
//! the last one is the day the customer was told.
//!
//! Getting it wrong is not cosmetic. With month boundaries in UTC and a plan
//! that "starts on the 1st" at local midnight, an ISP three hours east of
//! UTC bills three hours of the month *before* the service began, and one
//! four hours west under-charges the first month — both on an invoice that
//! is then frozen and numbered.
//!
//! So there is one calendar, it is a setting (`utc_offset_minutes` in the
//! `isp` section), and everything in this crate that asks "which day?" asks
//! here. It is a **fixed offset** from UTC, not a named zone: daylight-saving
//! rules are not modelled. A business that moves its clocks either keeps its
//! books on standard time all year or changes the setting twice a year — and
//! an invoice remembers the offset it was written under
//! ([`crate::model::Invoice::utc_offset_minutes`]), and a plan the one it was
//! agreed under, so changing the setting moves no date on anything that
//! already exists.
//!
//! What is charged is counted in **whole days** ([`Days`]) and never in
//! milliseconds: twenty-four of the month's thirty-one days is a sum anybody
//! can do again on paper, and 2,073,600,000 of 2,678,400,000 is not.

use chrono::{DateTime, Datelike, Months, NaiveDate, TimeDelta};
use nocturne_app::{AppError, AppResult, clock};

use crate::model::Settings;

pub const DAY_MS: i64 = 86_400_000;
const MINUTE_MS: i64 = 60_000;

/// UTC−12:00, the westernmost offset anybody keeps.
pub const MIN_OFFSET_MINUTES: i32 = -720;
/// UTC+14:00, the easternmost.
pub const MAX_OFFSET_MINUTES: i32 = 840;

/// The furthest two valid calendars can disagree about where a day begins.
/// A month named under one offset and the same month named under another are
/// never further apart than this.
pub const WIDEST_SHIFT_MS: i64 = (MAX_OFFSET_MINUTES - MIN_OFFSET_MINUTES) as i64 * MINUTE_MS;

/// The moment a paper carries: the one somebody gave, or `now`. While nobody
/// knows for sure what day it is there is no `now` to put on it. An invoice,
/// a payment and the terms of a plan keep their day for good and money is
/// counted by it, so it has to be typed then.
pub fn dated(given: Option<i64>, now: i64) -> AppResult<i64> {
    if let Some(at) = given {
        return Ok(at);
    }
    clock::believed().map_err(|mut doubt| {
        doubt
            .message
            .push_str(" Or type the date this is to carry: it keeps that for good.");
        doubt
    })?;
    Ok(now)
}

/// Whole days, `[first, end)`: `end` is the day after the last one, where
/// the next stretch begins. Counted from 1 January 1970, as [`Calendar::day`]
/// counts them, so two stretches read in two calendars can be compared: the
/// 1st of October is the same day in both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Days {
    pub first: i64,
    pub end: i64,
}

impl Days {
    pub fn new(first: i64, end: i64) -> Days {
        Days { first, end }
    }

    /// How many days there are. Never less than none.
    pub fn count(self) -> i64 {
        self.end.saturating_sub(self.first).max(0)
    }

    pub fn is_empty(self) -> bool {
        self.end <= self.first
    }

    /// The last day in it.
    pub fn last(self) -> i64 {
        self.end.saturating_sub(1)
    }

    /// The days that are in both.
    pub fn meet(self, other: Days) -> Days {
        Days {
            first: self.first.max(other.first),
            end: self.end.min(other.end),
        }
    }

    /// Is every day of `other` in this one? A stretch of no days is.
    pub fn holds(self, other: Days) -> bool {
        other.is_empty() || (self.first <= other.first && other.end <= self.end)
    }

    /// The days of this one that are in none of `taken`, in order.
    pub fn without(self, taken: &[Days]) -> Vec<Days> {
        let mut left = Vec::new();
        let mut taken: Vec<Days> = taken
            .iter()
            .map(|days| days.meet(self))
            .filter(|days| !days.is_empty())
            .collect();
        taken.sort_by_key(|days| days.first);
        let mut from = self.first;
        for days in taken {
            if days.first > from {
                left.push(Days::new(from, days.first));
            }
            from = from.max(days.end);
        }
        if from < self.end {
            left.push(Days::new(from, self.end));
        }
        left
    }

    /// `2025-10-01 to 2025-10-31`, or the one date of a single day.
    pub fn text(self) -> String {
        if self.count() == 1 {
            day_text(self.first)
        } else {
            format!("{} to {}", day_text(self.first), day_text(self.last()))
        }
    }
}

/// The date of a day, or `None` for one no calendar has a year for.
pub fn date_of(day: i64) -> Option<NaiveDate> {
    NaiveDate::default().checked_add_signed(TimeDelta::try_days(day)?)
}

fn day_of(date: NaiveDate) -> i64 {
    date.signed_duration_since(NaiveDate::default()).num_days()
}

/// A day for a sentence, and for a caller: `2025-10-01`.
pub fn day_text(day: i64) -> String {
    match date_of(day) {
        Some(date) => date.format("%Y-%m-%d").to_string(),
        None => format!("day {day}"),
    }
}

/// The day a caller named: `2025-10-01`, and nothing shorter or looser. A
/// date that was read generously is a bill for days nobody meant.
pub fn parse_day(text: &str) -> AppResult<i64> {
    let text = text.trim();
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let written_out = text.len() == 10
        && text.is_ascii()
        && digits(&text[..4])
        && &text[4..5] == "-"
        && digits(&text[5..7])
        && &text[7..8] == "-"
        && digits(&text[8..]);
    if written_out && let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Ok(day_of(date));
    }
    Err(AppError::invalid(format!(
        "“{text}” is not a date: write the year, the month and the day, like 2025-10-01"
    )))
}

/// The same day so many months later, or the last day of that month when it
/// has no such day: three months after 30 November is the end of February.
pub fn add_months(day: i64, months: i64) -> Option<i64> {
    let months = Months::new(u32::try_from(months).ok()?);
    date_of(day)?.checked_add_months(months).map(day_of)
}

/// The calendar month a day is in, whole.
pub fn month_of(day: i64) -> Option<Days> {
    let first = day_of(date_of(day)?.with_day(1)?);
    Some(Days::new(first, add_months(first, 1)?))
}

/// A fixed offset from UTC, east positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calendar {
    offset_minutes: i32,
}

impl Calendar {
    /// The business's calendar as the settings have it.
    ///
    /// `settings.set` is the core's and takes any value, so the range is
    /// checked here, where the value is used. An offset outside it is
    /// refused rather than clamped: a calendar that was guessed would move
    /// every month boundary and every due day without anybody being told.
    pub fn of(settings: &Settings) -> AppResult<Calendar> {
        let minutes = settings.utc_offset_minutes;
        if !(MIN_OFFSET_MINUTES..=MAX_OFFSET_MINUTES).contains(&minutes) {
            return Err(AppError::invalid(format!(
                "the business's calendar (the setting utc_offset_minutes) is {minutes} minutes \
                 ahead of UTC, and it has to be between {MIN_OFFSET_MINUTES} and \
                 {MAX_OFFSET_MINUTES}, which is UTC-12:00 to UTC+14:00. Nothing is billed, aged \
                 or called overdue until it is put right, because every one of those depends on \
                 where a day begins."
            )));
        }
        Ok(Calendar {
            offset_minutes: minutes,
        })
    }

    /// The calendar an existing document was written in, from the offset it
    /// recorded. That offset was checked when it was written; this does not
    /// refuse it again, because a document that cannot be read is worse than
    /// one read exactly as it was stored.
    pub fn stored(offset_minutes: i32) -> Calendar {
        Calendar { offset_minutes }
    }

    pub fn offset_minutes(&self) -> i32 {
        self.offset_minutes
    }

    fn offset_ms(&self) -> i64 {
        i64::from(self.offset_minutes) * MINUTE_MS
    }

    /// The moment as this calendar's wall clock reads it, in milliseconds
    /// since its own epoch.
    fn local(&self, at: i64) -> i64 {
        at.saturating_add(self.offset_ms())
    }

    /// Which day a moment falls on, counted in whole days from 1 January
    /// 1970 in this calendar. Two moments are on the same day exactly when
    /// this is equal.
    pub fn day(&self, at: i64) -> i64 {
        self.local(at).div_euclid(DAY_MS)
    }

    /// The first moment of a day.
    pub fn first_moment_of(&self, day: i64) -> i64 {
        day.saturating_mul(DAY_MS).saturating_sub(self.offset_ms())
    }

    /// The days a window from one moment up to another is for. The day the
    /// end falls on is where the next window begins, so it is not one of
    /// them, whatever the hour: from nine in the morning of 1 October to nine
    /// in the morning of 1 November is October, and thirty-one days back from
    /// now are the thirty-one days before today.
    pub fn days(&self, from: i64, to: i64) -> Days {
        Days::new(self.day(from), self.day(to))
    }

    /// Every day something that ran from one moment up to another touched,
    /// the first and the last included. This is how a plan counts: the day it
    /// began is a day of it, and so is the day it ended, at whatever hour
    /// either was.
    pub fn touched(&self, from: i64, to: i64) -> Days {
        let first = self.day(from);
        if to <= from {
            Days::new(first, first)
        } else {
            Days::new(first, self.day(to.saturating_sub(1)).saturating_add(1))
        }
    }

    /// The date a moment falls on, or `None` for a moment no calendar has a
    /// year for.
    pub fn date(&self, at: i64) -> Option<NaiveDate> {
        DateTime::from_timestamp_millis(self.local(at)).map(|moment| moment.date_naive())
    }

    /// The year an invoice or credit note number is counted in.
    pub fn year(&self, at: i64) -> AppResult<i32> {
        self.date(at).map(|date| date.year()).ok_or_else(|| {
            AppError::invalid(format!(
                "{at} milliseconds since the epoch is outside any calendar year"
            ))
        })
    }

    /// A date for a sentence: `2025-10-01`.
    pub fn date_text(&self, at: i64) -> String {
        match self.date(at) {
            Some(date) => date.format("%Y-%m-%d").to_string(),
            None => format!("{at} ms"),
        }
    }

    /// `UTC+03:00`.
    pub fn name(&self) -> String {
        let minutes = self.offset_minutes.unsigned_abs();
        format!(
            "UTC{}{:02}:{:02}",
            if self.offset_minutes < 0 { '-' } else { '+' },
            minutes / 60,
            minutes % 60
        )
    }

    /// The month `2025-10` as `[start, end)`: from the first moment of its
    /// first day in this calendar to the first moment of the next month's.
    ///
    /// This is what a billing period is. A caller who names the month gets
    /// the same two instants whatever zone their own clock is in.
    pub fn month(&self, text: &str) -> AppResult<(i64, i64)> {
        let bad = || {
            AppError::invalid(format!(
                "“{}” is not a month: write the year and the month, like 2025-10",
                text.trim()
            ))
        };
        let (year_text, month_text) = text.trim().split_once('-').ok_or_else(bad)?;
        let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if year_text.len() != 4
            || month_text.len() != 2
            || !all_digits(year_text)
            || !all_digits(month_text)
        {
            return Err(bad());
        }
        let year: i32 = year_text.parse().map_err(|_| bad())?;
        let month: u32 = month_text.parse().map_err(|_| bad())?;
        let (next_year, next_month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        let start = self.first_moment(year, month).ok_or_else(bad)?;
        let end = self.first_moment(next_year, next_month).ok_or_else(bad)?;
        Ok((start, end))
    }

    /// The first moment of the first day of a month.
    fn first_moment(&self, year: i32, month: u32) -> Option<i64> {
        let midnight = NaiveDate::from_ymd_opt(year, month, 1)?.and_hms_opt(0, 0, 0)?;
        Some(midnight.and_utc().timestamp_millis() - self.offset_ms())
    }

    /// How many days past its due day something is — the one answer to "is
    /// this overdue?", for the invoice, the arrears report and the summary
    /// alike. `None` until the due day is over.
    ///
    /// A due date is a day, not an instant: an invoice due on the 15th is
    /// not late at any time on the 15th, and is one day late throughout the
    /// 16th. Which day `due_at` is was settled by the calendar the invoice
    /// was `written_in`, and stays settled; what today is, is this
    /// calendar's — the business's, as it is set now.
    pub fn days_overdue(&self, due_at: i64, written_in: Calendar, now: i64) -> Option<i64> {
        let days = self.day(now) - written_in.day(due_at);
        (days > 0).then_some(days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> i64 {
        DateTime::parse_from_rfc3339(text)
            .expect("a moment")
            .timestamp_millis()
    }

    fn offset(minutes: i32) -> Calendar {
        Calendar::of(&Settings {
            utc_offset_minutes: minutes,
            ..Settings::default()
        })
        .expect("an offset in range")
    }

    /// Bills made by an older version can lie inside one another. The days
    /// after the shorter of the two are still on the longer.
    #[test]
    fn a_stretch_inside_another_gives_no_days_back() {
        let month = Days::new(0, 30);
        let whole = Days::new(0, 20);
        let inside = Days::new(5, 10);
        for taken in [[whole, inside], [inside, whole]] {
            assert_eq!(month.without(&taken), [Days::new(20, 30)]);
        }
        assert_eq!(
            month.without(&[inside, Days::new(25, 40)]),
            [Days::new(0, 5), Days::new(10, 25)]
        );
    }

    #[test]
    fn a_month_begins_at_the_business_s_midnight_wherever_that_is() {
        assert_eq!(
            offset(0).month("2025-10").expect("a month"),
            (at("2025-10-01T00:00:00Z"), at("2025-11-01T00:00:00Z"))
        );
        // Baghdad's October begins while UTC is still in September.
        assert_eq!(
            offset(180).month("2025-10").expect("a month"),
            (at("2025-09-30T21:00:00Z"), at("2025-10-31T21:00:00Z"))
        );
        // New York's begins four hours into UTC's.
        assert_eq!(
            offset(-240).month("2025-10").expect("a month"),
            (at("2025-10-01T04:00:00Z"), at("2025-11-01T04:00:00Z"))
        );
        // Offsets are not all whole hours, and December runs into January.
        assert_eq!(
            offset(345).month("2025-12").expect("a month"),
            (
                at("2025-12-01T00:00:00+05:45"),
                at("2026-01-01T00:00:00+05:45")
            )
        );
        // February is as long as that year's February.
        let (start, end) = offset(0).month("2024-02").expect("a month");
        assert_eq!((end - start) / DAY_MS, 29);
        for nonsense in [
            "2025-13",
            "2025-00",
            "2025-1",
            "25-10",
            "October",
            "",
            "2025-10-01",
        ] {
            assert_eq!(
                offset(0).month(nonsense).expect_err(nonsense).code,
                "invalid"
            );
        }
    }

    #[test]
    fn an_offset_outside_the_range_is_refused_and_the_edges_are_not() {
        for minutes in [MIN_OFFSET_MINUTES, 0, 345, MAX_OFFSET_MINUTES] {
            assert_eq!(offset(minutes).offset_minutes(), minutes);
        }
        for minutes in [MIN_OFFSET_MINUTES - 1, MAX_OFFSET_MINUTES + 1, i32::MAX] {
            let err = Calendar::of(&Settings {
                utc_offset_minutes: minutes,
                ..Settings::default()
            })
            .expect_err("out of range");
            assert_eq!(err.code, "invalid");
            assert!(
                err.message.contains("utc_offset_minutes"),
                "{}",
                err.message
            );
        }
        assert_eq!(offset(180).name(), "UTC+03:00");
        assert_eq!(offset(-570).name(), "UTC-09:30");
    }

    #[test]
    fn a_day_is_written_and_read_as_a_date_and_nothing_looser_is_one() {
        assert_eq!(day_text(0), "1970-01-01");
        for text in ["2025-10-01", "2024-02-29", "1969-12-31", "2026-12-25"] {
            assert_eq!(day_text(parse_day(text).expect("a date")), text);
        }
        assert_eq!(
            parse_day(" 2025-10-01 ").expect("a date"),
            offset(180).day(at("2025-10-01T00:00:00+03:00"))
        );
        for nonsense in [
            "2025-02-29",
            "2025-13-01",
            "2025-1-1",
            "01/10/2025",
            "2025-10",
            "٢٠٢٥-١٠-٠١",
            "",
        ] {
            let err = parse_day(nonsense).expect_err(nonsense);
            assert_eq!(err.code, "invalid");
            assert!(err.message.contains("2025-10-01"), "{}", err.message);
        }
        // A day no calendar has a year for is an answer and not a panic.
        assert_eq!(date_of(i64::MAX), None);
        assert_eq!(add_months(i64::MAX, 1), None);
        assert_eq!(month_of(i64::MIN), None);
    }

    #[test]
    fn a_window_is_the_days_it_begins_on_up_to_the_day_it_ends_on() {
        let baghdad = offset(180);
        let (start, end) = baghdad.month("2025-10").expect("a month");
        let october = baghdad.days(start, end);
        assert_eq!(october.count(), 31);
        assert_eq!(october.text(), "2025-10-01 to 2025-10-31");
        assert_eq!(baghdad.first_moment_of(october.first), start);
        assert_eq!(baghdad.first_moment_of(october.end), end);
        // A millisecond or some hours later it is the same thirty-one days.
        for late in [1, 9 * 3_600_000] {
            assert_eq!(baghdad.days(start + late, end + late), october);
        }
        // Something that ran is counted by the days it touched: from two in
        // the afternoon of the 8th to nine in the morning of the 10th is
        // three days, and up to the first moment of the 10th is two.
        let ran = |to: &str| baghdad.touched(at("2025-10-08T14:00:00+03:00"), at(to));
        assert_eq!(
            ran("2025-10-10T09:00:00+03:00").text(),
            "2025-10-08 to 2025-10-10"
        );
        assert_eq!(
            ran("2025-10-10T00:00:00+03:00").text(),
            "2025-10-08 to 2025-10-09"
        );
        assert_eq!(ran("2025-10-08T15:00:00+03:00").text(), "2025-10-08");
        assert!(ran("2025-10-08T14:00:00+03:00").is_empty());
    }

    #[test]
    fn months_are_counted_by_the_calendar_and_not_in_thirty_days() {
        let day = |text: &str| parse_day(text).expect("a date");
        assert_eq!(add_months(day("2026-09-01"), 12), Some(day("2027-09-01")));
        assert_eq!(add_months(day("2025-12-15"), 1), Some(day("2026-01-15")));
        // The 30th of February is the end of February.
        assert_eq!(add_months(day("2025-11-30"), 3), Some(day("2026-02-28")));
        assert_eq!(
            month_of(day("2024-02-17")).expect("a month").text(),
            "2024-02-01 to 2024-02-29"
        );
    }

    #[test]
    fn what_is_left_of_a_stretch_is_the_days_nobody_has_taken() {
        let ten = Days::new(0, 10);
        assert_eq!(ten.without(&[]), [ten]);
        assert_eq!(
            ten.without(&[Days::new(5, 7), Days::new(-3, 2), Days::new(6, 8)]),
            [Days::new(2, 5), Days::new(8, 10)]
        );
        assert_eq!(ten.without(&[Days::new(-1, 99)]), []);
        assert_eq!(ten.without(&[Days::new(20, 30)]), [ten]);
        assert!(ten.holds(Days::new(3, 10)) && !ten.holds(Days::new(3, 11)));
        assert!(ten.meet(Days::new(10, 12)).is_empty());
    }

    #[test]
    fn a_due_day_is_over_at_the_business_s_midnight_and_not_before() {
        let baghdad = offset(180);
        let due = at("2025-10-15T09:00:00+03:00");
        // Any time on the 15th, it is not late — including the hours of the
        // 15th that UTC already calls the 15th and those it still calls the 14th.
        for now in [
            "2025-10-15T00:00:00+03:00",
            "2025-10-15T09:00:01+03:00",
            "2025-10-15T23:59:59+03:00",
        ] {
            assert_eq!(baghdad.days_overdue(due, baghdad, at(now)), None, "{now}");
        }
        assert_eq!(
            baghdad.days_overdue(due, baghdad, at("2025-10-16T00:00:00+03:00")),
            Some(1)
        );
        assert_eq!(
            baghdad.days_overdue(due, baghdad, at("2025-10-16T23:59:59+03:00")),
            Some(1)
        );
        assert_eq!(
            baghdad.days_overdue(due, baghdad, at("2025-11-14T12:00:00+03:00")),
            Some(30)
        );
        // In UTC the same instant of the 16th in Baghdad is still the 15th.
        assert_eq!(
            offset(0).days_overdue(due, offset(0), at("2025-10-16T00:00:00+03:00")),
            None
        );
    }

    #[test]
    fn a_due_day_stays_the_day_it_was_written_as_when_the_calendar_is_changed() {
        // Due on the 15th, typed as the first moment of the 15th in Baghdad —
        // which UTC calls nine in the evening of the 14th.
        let written = offset(180);
        let due = at("2025-10-15T00:00:00+03:00");
        let today = offset(0);
        // The business moves its calendar to UTC. Read in the new calendar
        // alone the invoice would have fallen due on the 14th and be a day
        // late throughout the 15th. It was due on the 15th and still is.
        assert_eq!(today.day(due) + 1, written.day(due));
        assert_eq!(
            today.days_overdue(due, written, at("2025-10-15T12:00:00Z")),
            None
        );
        assert_eq!(
            today.days_overdue(due, written, at("2025-10-16T00:00:00Z")),
            Some(1)
        );
    }

    #[test]
    fn a_moment_no_calendar_reaches_is_an_answer_and_not_a_panic() {
        let calendar = offset(840);
        assert_eq!(
            calendar.year(at("2025-12-31T10:00:00Z")).expect("a year"),
            2026
        );
        assert_eq!(
            offset(-720)
                .year(at("2026-01-01T11:59:59Z"))
                .expect("a year"),
            2025
        );
        assert_eq!(
            calendar.year(i64::MAX).expect_err("no such year").code,
            "invalid"
        );
        assert_eq!(
            calendar.year(i64::MIN).expect_err("no such year").code,
            "invalid"
        );
        // Day arithmetic saturates rather than wrapping round.
        assert!(calendar.day(i64::MAX) > 0);
        assert!(offset(-720).day(i64::MIN) < 0);
        assert_eq!(
            calendar.date_text(at("2025-10-01T00:00:00+14:00")),
            "2025-10-01"
        );
    }
}
