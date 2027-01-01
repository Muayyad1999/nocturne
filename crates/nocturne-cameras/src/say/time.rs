//! Moments as somebody would say them: `17:42`, `Tuesday 14:10`,
//! `3 March 14:10`.

use chrono::{DateTime, Datelike, Local, TimeZone};

/// When it was, seen from `now`, in the time of this computer.
pub fn when(at: i64, now: i64) -> String {
    when_in(&Local, at, now)
}

/// The day something was written: `today`, `Tuesday`, `3 March`, `3 March 2025`.
pub fn day(at: i64, now: i64) -> String {
    day_in(&Local, at, now)
}

fn local<Z: TimeZone>(zone: &Z, at: i64) -> Option<DateTime<Z>> {
    zone.timestamp_millis_opt(at).single()
}

fn when_in<Z: TimeZone>(zone: &Z, at: i64, now: i64) -> String
where
    Z::Offset: std::fmt::Display,
{
    let Some(moment) = local(zone, at) else {
        return "an unknown time".into();
    };
    let clock = moment.format("%H:%M").to_string();
    match day_in(zone, at, now).as_str() {
        "today" => clock,
        day => format!("{day} {clock}"),
    }
}

fn day_in<Z: TimeZone>(zone: &Z, at: i64, now: i64) -> String
where
    Z::Offset: std::fmt::Display,
{
    let (Some(moment), Some(today)) = (local(zone, at), local(zone, now)) else {
        return "an unknown day".into();
    };
    let days = (today.date_naive() - moment.date_naive()).num_days();
    match days {
        0 => "today".into(),
        // A weekday names one day of the last week and no other.
        1..=6 => moment.format("%A").to_string(),
        _ if moment.year() == today.year() => moment.format("%-d %B").to_string(),
        _ => moment.format("%-d %B %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn a_moment_is_said_as_shortly_as_it_stays_unmistakable() {
        let at = |text: &str| {
            DateTime::parse_from_rfc3339(text)
                .expect("a date")
                .timestamp_millis()
        };
        let now = at("2026-12-04T17:42:00Z");
        for (moment, said) in [
            ("2026-12-04T10:05:00Z", "10:05"),
            ("2026-12-01T14:10:00Z", "Tuesday 14:10"),
            // Seven days ago has today's name.
            ("2026-11-27T14:10:00Z", "27 November 14:10"),
            ("2025-03-03T08:00:00Z", "3 March 2025 08:00"),
        ] {
            assert_eq!(when_in(&Utc, at(moment), now), said);
        }
    }
}
