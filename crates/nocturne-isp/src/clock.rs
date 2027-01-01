//! Is the clock of this computer to be believed?
//!
//! A bill, a receipt and a credit note carry a date, and unless somebody types
//! another one it is today as this computer has it. A computer whose battery
//! died, or that was set to the wrong year, goes on without a word — and a
//! receipt of 2031 cannot be put right afterwards, because its number is
//! counted in that year and the customer has it in their hand.
//!
//! There is nothing here that knows the time better. What there is, is the
//! books: whoever uses them writes something in them most days. So paper that
//! is dated by the clock is compared with the last that was, and when the two
//! are more than [`FAR_DAYS`] apart the person is asked, once, before anything is
//! written. Either answer can be the true one: a business that closed for the
//! winter says yes and goes on.

use nocturne_app::{AppError, AppResult};
use rusqlite::Connection;
use serde_json::json;

use crate::calendar::Calendar;
use crate::db;

/// A day that is still to come is no day for money that changed hands or for a
/// note that was written: the number on the paper is counted in its year, so a
/// slip of the keyboard would begin the year 2062. Today is any moment of
/// today, which a screen that sends noon relies on.
///
/// The clock is named because it can be the one that is wrong: on a computer
/// that stands in 2019 every true day is one to come.
pub fn has_come(calendar: &Calendar, at: i64, now: i64, what: &str) -> AppResult<()> {
    if calendar.day(at) <= calendar.day(now) {
        return Ok(());
    }
    Err(AppError::invalid(format!(
        "{what} cannot be dated {}: by this computer's clock today is {}. Put the date right, or \
         the clock if it is the one that is wrong",
        calendar.date_text(at),
        calendar.date_text(now)
    )))
}

/// How far the clock may be from the last entry before somebody is asked:
/// more than 31 days, either way. Days of the calendar, which is what the
/// question shows: the hour of either entry has no part in it.
pub const FAR_DAYS: u64 = 31;

/// Ask, or go on. `dated` is the date the paper was asked to carry: one that
/// is not today was typed by a person who read it off something, and the
/// clock has no part in it.
///
/// Call it in the transaction that writes the paper, before it does.
pub fn believed(
    conn: &Connection,
    calendar: &Calendar,
    dated: Option<i64>,
    now: i64,
    confirmed: bool,
) -> AppResult<()> {
    if dated.is_some_and(|at| calendar.day(at) != calendar.day(now)) {
        return Ok(());
    }
    if !confirmed
        && let Some(last) = db::last_entry(conn)?
        && calendar.day(now).abs_diff(calendar.day(last)) > FAR_DAYS
    {
        return Err(AppError::conflict(format!(
            "this computer's clock says {}, and the last entry in these books was made on {}. \
             Nothing was written: say that the date is right, or set the clock first",
            calendar.date_text(now),
            calendar.date_text(last)
        ))
        .with_details(json!({
            "reason": "clock",
            "now": now,
            "last_entry": last,
            "utc_offset_minutes": calendar.offset_minutes(),
        })));
    }
    db::note_entry(conn, now)
}
