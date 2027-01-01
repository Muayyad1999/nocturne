//! Dates as people write them.

use crate::ident::fold;

use super::{number, plain_digits};

/// A day, and nothing about the hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

/// Which comes first in `3/4/2023`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    DayFirst,
    MonthFirst,
}

const MONTHS: [&[&str]; 12] = [
    &[
        "january",
        "januar",
        "janvier",
        "enero",
        "jan",
        "janv",
        "ene",
        "janner",
        "يناير",
    ],
    &[
        "february",
        "februar",
        "fevrier",
        "febrero",
        "feb",
        "fev",
        "fevr",
        "فبراير",
    ],
    &[
        "march", "marz", "maerz", "mars", "marzo", "mar", "mrz", "مارس",
    ],
    &["april", "avril", "abril", "apr", "avr", "abr", "ابريل"],
    &["may", "mai", "mayo", "مايو"],
    &["june", "juni", "juin", "junio", "jun", "يونيو"],
    &["july", "juli", "juillet", "julio", "jul", "juil", "يوليو"],
    &["august", "aout", "agosto", "aug", "ago", "اغسطس"],
    &[
        "september",
        "septembre",
        "septiembre",
        "sep",
        "sept",
        "سبتمبر",
    ],
    &[
        "october",
        "oktober",
        "octobre",
        "octubre",
        "oct",
        "okt",
        "اكتوبر",
    ],
    &["november", "novembre", "noviembre", "nov", "نوفمبر"],
    &[
        "december",
        "dezember",
        "decembre",
        "diciembre",
        "dec",
        "dez",
        "dic",
        "ديسمبر",
    ],
];

/// The number of a month by its name.
pub(super) fn month(word: &str) -> Option<u32> {
    let folded = fold(word);
    let at = MONTHS
        .iter()
        .position(|names| folded.keys().any(|key| names.contains(&key)))?;
    u32::try_from(at + 1).ok()
}

/// The day a text names. `order` is for those that can be read two ways;
/// without it such a text is no answer.
pub fn day(text: &str, order: Option<Order>) -> Option<Day> {
    let text = plain_digits(text.trim());
    // `2023-04-03 00:00:00`, `2023-04-03T00:00`: the day is what counts.
    let text = match text.split_once(['T', ' ']) {
        Some((day, time)) if time.contains(':') => day,
        _ => text.as_str(),
    };
    let parts: Vec<&str> = text
        .split(|ch: char| matches!(ch, '-' | '/' | '.' | ',' | ' '))
        .filter(|part| !part.is_empty())
        .collect();
    let numbers: Vec<Option<u32>> = parts.iter().map(|part| part.parse().ok()).collect();
    match (parts.as_slice(), numbers.as_slice()) {
        ([first, ..], [Some(year), Some(month), Some(day)]) if first.len() == 4 => {
            real(*year, *month, *day)
        }
        ([_, _, last], [Some(one), Some(other), Some(year)]) => {
            let year = whole_year(*year, last.len())?;
            // With dots between them the day comes first, wherever that is
            // written.
            let order = if text.contains('.') || *one > 12 {
                Order::DayFirst
            } else if *other > 12 {
                Order::MonthFirst
            } else if one == other {
                Order::DayFirst
            } else {
                order?
            };
            match order {
                Order::DayFirst => real(year, *other, *one),
                Order::MonthFirst => real(year, *one, *other),
            }
        }
        // `3 Apr 2023`, `Apr 3, 2023`.
        ([_, name, last], [Some(day), None, Some(year)]) => {
            real(whole_year(*year, last.len())?, month(name)?, *day)
        }
        ([name, _, last], [None, Some(day), Some(year)]) => {
            real(whole_year(*year, last.len())?, month(name)?, *day)
        }
        // A date that lost its form: spreadsheets count the days since 1900.
        ([_], [Some(days)]) if (20_000..80_000).contains(days) => since_1900(*days),
        _ => None,
    }
}

/// How the dates of a whole column are meant: one of them that can be read
/// one way only decides for all. `Err`: they contradict each other.
pub fn order_of_days<'t>(all: impl Iterator<Item = &'t str>) -> Result<Option<Order>, ()> {
    let mut found = None;
    for text in all {
        let text = plain_digits(text.trim());
        let numbers: Vec<u32> = text
            .split(['/', '-'])
            .map_while(|part| part.trim().parse().ok())
            .collect();
        let order = match numbers.as_slice() {
            [one, other, _] if *one <= 31 && *other <= 31 => match (*one > 12, *other > 12) {
                (true, false) => Order::DayFirst,
                (false, true) => Order::MonthFirst,
                _ => continue,
            },
            _ => continue,
        };
        match found {
            None => found = Some(order),
            Some(before) if before != order => return Err(()),
            Some(_) => {}
        }
    }
    Ok(found)
}

fn whole_year(year: u32, digits: usize) -> Option<u32> {
    match digits {
        4 => Some(year),
        // Nothing that hangs in a building now is from before 1970.
        2 if year < 70 => Some(2000 + year),
        2 => Some(1900 + year),
        _ => None,
    }
}

fn real(year: u32, month: u32, day: u32) -> Option<Day> {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    ((1970..2200).contains(&year) && (1..=days).contains(&day)).then_some(Day {
        year: i32::try_from(year).ok()?,
        month,
        day,
    })
}

fn since_1900(days: u32) -> Option<Day> {
    // Day 25,569 is the first of January 1970.
    let mut left = days.checked_sub(25_569)?;
    for year in 1970..2200 {
        for month in 1..=12 {
            let in_month = (28..=31)
                .rev()
                .find(|day| real(year, month, *day).is_some())?;
            if left < in_month {
                return real(year, month, left + 1);
            }
            left -= in_month;
        }
    }
    None
}

/// What a port was called before a spreadsheet took its name for a day: `1/5`
/// is the fifth of January to one and the first of May to another.
pub(super) fn was_a_port(text: &str) -> Vec<String> {
    let Some((month, day)) = day_and_month(text) else {
        return Vec::new();
    };
    let mut names = vec![format!("{month}/{day}"), format!("{day}/{month}")];
    names.dedup();
    names
}

fn day_and_month(text: &str) -> Option<(u32, u32)> {
    let (one, other) = text
        .trim()
        .trim_end_matches('.')
        .split_once(['-', ' ', '.', '/'])?;
    let other = other.trim_matches(['.', ' ', '-', '/']);
    let (month, day) = match (month(one), month(other)) {
        (Some(month), None) => (month, number(other)?),
        (None, Some(month)) => (month, number(one)?),
        _ => return None,
    };
    let (day, rest) = day;
    (rest.is_empty() && (1.0..=31.0).contains(&day)).then_some((month, day as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn said(text: &str) -> Option<String> {
        day(text, None).map(|day| format!("{}-{:02}-{:02}", day.year, day.month, day.day))
    }

    #[test]
    fn a_date_is_read_where_it_can_be_read_one_way_only() {
        for (text, says) in [
            ("2023-04-03", "2023-04-03"),
            ("2023/4/3", "2023-04-03"),
            ("03.04.2023", "2023-04-03"),
            ("3.4.23", "2023-04-03"),
            ("25/4/2023", "2023-04-25"),
            ("4/25/2023", "2023-04-25"),
            ("3 Apr 2023", "2023-04-03"),
            ("Apr 3, 2023", "2023-04-03"),
            ("3. April 2023", "2023-04-03"),
            ("3 avril 2023", "2023-04-03"),
            ("2023-04-03 00:00:00", "2023-04-03"),
            ("45019", "2023-04-03"),
            ("5/5/2023", "2023-05-05"),
        ] {
            assert_eq!(said(text).as_deref(), Some(says), "{text}");
        }
        for text in [
            "3/4/2023",
            "2021",
            "April 2023",
            "31.2.2023",
            "soon",
            "",
            "12",
        ] {
            assert_eq!(said(text), None, "{text}");
        }
        let april = Some(Day {
            year: 2023,
            month: 4,
            day: 3,
        });
        assert_eq!(day("3/4/2023", Some(Order::DayFirst)), april);
        assert_eq!(day("4/3/2023", Some(Order::MonthFirst)), april);
    }

    #[test]
    fn one_date_decides_for_its_column() {
        let order = |all: &[&str]| order_of_days(all.iter().copied());
        assert_eq!(order(&["3/4/2023", "25/4/2023"]), Ok(Some(Order::DayFirst)));
        assert_eq!(
            order(&["3/4/2023", "4/25/2023"]),
            Ok(Some(Order::MonthFirst))
        );
        assert_eq!(order(&["3/4/2023"]), Ok(None));
        assert_eq!(order(&["25/4/2023", "4/25/2023"]), Err(()));
    }

    #[test]
    fn a_port_that_became_a_date_is_known_for_one() {
        for (text, port) in [
            ("01-Jan", vec!["1/1"]),
            ("Jan 01", vec!["1/1"]),
            ("02. Mrz", vec!["3/2", "2/3"]),
            ("01. Mai", vec!["5/1", "1/5"]),
            ("Gi1/0/1", vec![]),
            ("Mar", vec![]),
            ("24", vec![]),
        ] {
            assert_eq!(was_a_port(text), port, "{text}");
        }
    }
}
