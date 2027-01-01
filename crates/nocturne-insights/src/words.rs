//! How a finding says a time, a count and a rate.
//!
//! A finding is read by somebody who was asleep a minute ago. "collected
//! 1798174312042" is a fact nobody can use, "2 line(s)" is a program talking
//! to itself, and "7450311 errors per million packets (3 packets)" is a rate
//! made out of three packets. What the checks write goes through here.

use chrono::DateTime;

/// A moment, to the minute. In UTC and saying so: a finding is text that is
/// stored, sent as an alert and read on machines in other time zones.
pub fn utc(at_ms: i64) -> String {
    match DateTime::from_timestamp_millis(at_ms) {
        Some(at) => at.format("%Y-%m-%d %H:%M UTC").to_string(),
        None => "at a time that cannot be read".to_string(),
    }
}

/// `1 line`, `3 lines`.
pub fn count(number: usize, one: &str) -> String {
    let hisses = ["s", "x", "ch", "sh"].iter().any(|end| one.ends_with(end));
    let suffix = match (number, hisses) {
        (1, _) => "",
        (_, true) => "es",
        (_, false) => "s",
    };
    format!("{} {one}{suffix}", grouped(number as u64))
}

/// `3,200`: a counter with seven digits in a row is not a number anybody
/// reads at night.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (position, digit) in digits.chars().enumerate() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// A stretch of minutes: `45 minutes`, `3 hours`, `2 days`.
pub fn stretch(minutes: i64) -> String {
    let minutes = minutes.max(0) as usize;
    match minutes {
        0 => "less than a minute".to_string(),
        1..=119 => count(minutes, "minute"),
        120..=2_879 => count((minutes + 30) / 60, "hour"),
        _ => count((minutes + 720) / 1_440, "day"),
    }
}

/// The share of packets that were bad: `2.5 % of the packets` or, where a
/// percentage would be all zeros, `1 packet in 3,200`.
pub fn share(bad: u64, of: u64) -> String {
    let of = of.max(1);
    let percent = bad as f64 * 100.0 / of as f64;
    if percent >= 1.0 {
        format!("{percent:.0} % of the packets")
    } else {
        format!("1 packet in {}", grouped((of + bad / 2) / bad.max(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_a_time_and_not_a_number_of_milliseconds() {
        assert_eq!(utc(1_798_174_312_042), "2026-12-25 04:51 UTC");
        assert_eq!(utc(i64::MAX), "at a time that cannot be read");
    }

    #[test]
    fn one_of_a_thing_is_not_one_of_things() {
        assert_eq!(count(1, "line"), "1 line");
        assert_eq!(count(0, "line"), "0 lines");
        assert_eq!(count(2, "switch"), "2 switches");
        assert_eq!(count(1_200, "address"), "1,200 addresses");
    }

    #[test]
    fn stretches_are_said_in_the_unit_a_person_would_use() {
        assert_eq!(stretch(0), "less than a minute");
        assert_eq!(stretch(1), "1 minute");
        assert_eq!(stretch(90), "90 minutes");
        assert_eq!(stretch(180), "3 hours");
        assert_eq!(stretch(9 * 1_440), "9 days");
    }

    #[test]
    fn a_share_is_a_percentage_until_it_would_be_zero() {
        assert_eq!(share(50, 1_000), "5 % of the packets");
        assert_eq!(share(1, 3_200), "1 packet in 3,200");
        assert_eq!(share(3, 9_600), "1 packet in 3,200");
        assert_eq!(grouped(1_000_000), "1,000,000");
        assert_eq!(grouped(999), "999");
    }
}
