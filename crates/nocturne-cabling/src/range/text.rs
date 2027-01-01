//! The text of a range, counted and spelled out.

use std::fmt;

use super::MOST;

/// Why a range was not spelled out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TooMany {
    /// It would be this many (or more than can be counted).
    Count(Option<u64>),
    /// It is no range at all: what does not fit.
    Not(String),
}

impl fmt::Display for TooMany {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TooMany::Count(Some(count)) => {
                write!(
                    formatter,
                    "that would be {count}; {MOST} is the most at once"
                )
            }
            TooMany::Count(None) => {
                write!(
                    formatter,
                    "that would be more than anybody can count; {MOST} is the most at once"
                )
            }
            TooMany::Not(why) => formatter.write_str(why),
        }
    }
}

impl std::error::Error for TooMany {}

/// One run: `1-24`, `24-1`, `01-12`, `a-d`, with a step, or the odd ones of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    from: u32,
    to: u32,
    step: u32,
    /// `Some(1)` for the odd ones, `Some(0)` for the even ones.
    only: Option<u32>,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// How many digits at least: `01-12` keeps its zeros.
    Number {
        width: usize,
    },
    Letter,
}

impl Run {
    /// Counted, not spelled out.
    fn count(self) -> u64 {
        let span = u64::from(self.from.abs_diff(self.to));
        match self.only {
            None => span / u64::from(self.step) + 1,
            Some(rest) => {
                // The first of the wanted sort at or after the start.
                let skip = u64::from(self.from % 2 != rest);
                if span < skip {
                    0
                } else {
                    (span - skip) / 2 + 1
                }
            }
        }
    }

    fn spell(self, into: &mut Vec<String>) {
        let step = if self.only.is_some() { 2 } else { self.step };
        let skip = self.only.map_or(0, |rest| u32::from(self.from % 2 != rest));
        for at in 0..self.count() {
            // `count` keeps it inside `from ..= to`, so nothing overflows.
            let distance = skip + (at as u32) * step;
            let value = if self.from <= self.to {
                self.from + distance
            } else {
                self.from - distance
            };
            into.push(match self.kind {
                Kind::Number { width } => format!("{value:0width$}"),
                Kind::Letter => char::from_u32(value).map(String::from).unwrap_or_default(),
            });
        }
    }
}

/// The largest number a range may name. Far more than any port or room, and
/// no overflow anywhere below.
const LARGEST: u32 = 99_999_999;

fn number(text: &str) -> Option<(u32, usize)> {
    if text.is_empty() || text.len() > 8 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value: u32 = text.parse().ok()?;
    (value <= LARGEST).then_some((value, text.len()))
}

/// The two dashes people type, and the one their word processor makes of it.
fn split_dash(text: &str) -> Option<(&str, &str)> {
    text.split_once(['-', '–', '—'])
}

/// `7`, `1-24`, `24-1`, `1-47/2`, `a-d`; with `only`, the odd or even ones.
fn run(text: &str, only: Option<u32>) -> Option<Run> {
    let text = text.trim();
    let (span, step) = match text.split_once('/') {
        Some((span, step)) => (span.trim(), number(step.trim())?.0),
        None => (text, 1),
    };
    // A step is of a run: `7/2` is a port of module 7, not a range.
    if step == 0
        || (step != 1 && split_dash(span).is_none())
        || (text.contains('/') && split_dash(span).is_none())
    {
        return None;
    }
    let (from, to) = match split_dash(span) {
        Some((from, to)) => (from.trim(), to.trim()),
        None => (span, span),
    };
    if let (Some((first, digits)), Some((last, digits_last))) = (number(from), number(to)) {
        // `01-12` counts with zeros; `1-012` was meant as neither.
        let padded =
            (from.len() > 1 && from.starts_with('0')) || (to.len() > 1 && to.starts_with('0'));
        return Some(Run {
            from: first,
            to: last,
            step,
            only,
            kind: Kind::Number {
                width: if padded { digits.max(digits_last) } else { 1 },
            },
        });
    }
    let letter = |text: &str| {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(only), None) if only.is_ascii_alphabetic() => Some(only),
            _ => None,
        }
    };
    let (first, last) = (letter(from)?, letter(to)?);
    if first.is_ascii_uppercase() != last.is_ascii_uppercase() || only.is_some() {
        return None;
    }
    Some(Run {
        from: first as u32,
        to: last as u32,
        step,
        only: None,
        kind: Kind::Letter,
    })
}

/// `1,3,7-12`; `None` where a part of it is no run.
fn runs(text: &str) -> Option<Vec<Run>> {
    let text = text.trim();
    let lower = text.to_ascii_lowercase();
    let (only, rest) = if let Some(rest) = lower.strip_prefix("odd ") {
        (Some(1), &text[text.len() - rest.len()..])
    } else if let Some(rest) = lower.strip_prefix("even ") {
        (Some(0), &text[text.len() - rest.len()..])
    } else {
        (None, text)
    };
    rest.split([',', ';'])
        .map(|part| run(part, only))
        .collect::<Option<Vec<_>>>()
        .filter(|runs| !runs.is_empty())
}

fn count_of(runs: &[Run]) -> Option<u64> {
    runs.iter()
        .try_fold(0u64, |sum, run| sum.checked_add(run.count()))
}

/// A text cut at its brackets.
enum Piece<'a> {
    Plain(&'a str),
    Runs(Vec<Run>),
}

/// `A-[101-124]`: brackets are ranges, everything else is itself. Brackets
/// that hold no range are itself too: `Room [old]` is a name.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let (mut rest, mut from) = (text, 0);
    while let Some(open) = rest[from..].find('[').map(|at| at + from) {
        let inside = rest[open + 1..]
            .find(']')
            .and_then(|length| Some((length, runs(&rest[open + 1..open + 1 + length])?)));
        match inside {
            Some((length, runs)) => {
                if open > 0 {
                    pieces.push(Piece::Plain(&rest[..open]));
                }
                pieces.push(Piece::Runs(runs));
                rest = &rest[open + length + 2..];
                from = 0;
            }
            None => from = open + 1,
        }
    }
    if !rest.is_empty() {
        pieces.push(Piece::Plain(rest));
    }
    pieces
}

fn count_pieces(pieces: &[Piece<'_>]) -> Result<u64, TooMany> {
    let count = pieces.iter().try_fold(1u64, |product, piece| match piece {
        Piece::Plain(_) => Some(product),
        Piece::Runs(runs) => product.checked_mul(count_of(runs)?),
    });
    match count {
        Some(count) if count <= MOST as u64 => Ok(count),
        other => Err(TooMany::Count(other)),
    }
}

/// The longest text a range may stand in. What is counted is how many there
/// will be, and twenty thousand times a book is more than any memory holds.
const LONGEST: usize = 1_000;

fn short_enough(text: &str, count: u64) -> Result<(), TooMany> {
    if count > 1 && text.len() > LONGEST {
        return Err(TooMany::Not(format!(
            "a range of {count} in a text of {} characters: {LONGEST} is the most",
            text.chars().count()
        )));
    }
    Ok(())
}

/// How many names a text stands for, without making any of them.
pub fn count_names(text: &str) -> Result<u64, TooMany> {
    count_pieces(&pieces(text))
}

/// `Floor [0-4]` makes five. A text without a range is itself, once.
pub fn names(text: &str) -> Result<Vec<String>, TooMany> {
    let pieces = pieces(text);
    let count = count_pieces(&pieces)?;
    short_enough(text, count)?;
    let mut made = vec![String::new()];
    for piece in &pieces {
        match piece {
            Piece::Plain(plain) => made.iter_mut().for_each(|name| name.push_str(plain)),
            Piece::Runs(runs) => {
                let mut parts = Vec::new();
                runs.iter().for_each(|run| run.spell(&mut parts));
                made = made
                    .iter()
                    .flat_map(|name| parts.iter().map(move |part| format!("{name}{part}")))
                    .collect();
            }
        }
    }
    debug_assert_eq!(made.len() as u64, count);
    if made.is_empty() {
        return Err(TooMany::Not(format!("`{text}` names nothing")));
    }
    Ok(made)
}

/// The ports a text names, one after the other: `1-24`, `24-1`, `1-47/2`,
/// `odd 1-24`, `1,3,7-12`, `Gi1/0/[1-24]`, `Gi1/0/1-24`,
/// `Gi1/0/1-Gi1/0/24`, `ether1-5`, and lists of them. A text without a range
/// is itself, once.
pub fn ports(text: &str) -> Result<Vec<String>, TooMany> {
    let text = text.trim();
    // Numbers alone.
    if let Some(runs) = runs(text) {
        // A letter alone is a port called A, a run of them is a range.
        let count = count_of(&runs);
        return match count {
            Some(0) => Err(TooMany::Not(format!("`{text}` names nothing"))),
            Some(count) if count <= MOST as u64 => {
                let mut made = Vec::new();
                runs.iter().for_each(|run| run.spell(&mut made));
                Ok(made)
            }
            other => Err(TooMany::Count(other)),
        };
    }
    // Names that end in a number, with a run at the end, and lists of them.
    let mut made = Vec::new();
    for part in list(text) {
        let more = if part.contains('[') {
            names(part)?
        } else {
            named_run(part)?.unwrap_or_else(|| vec![part.to_owned()])
        };
        if made.len() + more.len() > MOST {
            return Err(TooMany::Count(Some((made.len() + more.len()) as u64)));
        }
        made.extend(more);
    }
    if made.is_empty() {
        return Err(TooMany::Not("no port is named".into()));
    }
    Ok(made)
}

/// The parts of `Gi1/0/[1,3], Gi2/0/[1-4]`: a comma between brackets is the
/// range's own.
fn list(text: &str) -> impl Iterator<Item = &str> {
    let mut inside = false;
    text.split(move |ch| {
        match ch {
            '[' => inside = true,
            ']' => inside = false,
            _ => {}
        }
        !inside && matches!(ch, ',' | ';')
    })
    .map(str::trim)
    .filter(|part| !part.is_empty())
}

/// `Gi1/0/1-24` and `Gi1/0/1-Gi1/0/24`: the same name with a number that
/// counts up. `None` where the text is one name.
fn named_run(text: &str) -> Result<Option<Vec<String>>, TooMany> {
    let Some(dash) = text.rfind(['-', '–', '—']) else {
        return Ok(None);
    };
    let dash_len = text[dash..].chars().next().map_or(1, char::len_utf8);
    let (left, right) = (
        text[..dash].trim_end(),
        text[dash + dash_len..].trim_start(),
    );
    let digits =
        |text: &str| text.len() - text.trim_end_matches(|ch: char| ch.is_ascii_digit()).len();
    let (left_digits, right_digits) = (digits(left), digits(right));
    if left_digits == 0 || right_digits == 0 {
        return Ok(None);
    }
    let (stem, from) = left.split_at(left.len() - left_digits);
    let (stem_right, to) = right.split_at(right.len() - right_digits);
    // `sfp-sfpplus1` is one name: left of its dash there is no number.
    // `Gi1/0/1-Te1/0/4` is two names, and no run between them.
    if stem.is_empty() || !(stem_right.is_empty() || stem_right.eq_ignore_ascii_case(stem)) {
        return Ok(None);
    }
    let Some(run) = run(&format!("{from}-{to}"), None) else {
        return Ok(None);
    };
    if run.count() > MOST as u64 {
        return Err(TooMany::Count(Some(run.count())));
    }
    short_enough(text, run.count())?;
    let mut parts = Vec::new();
    run.spell(&mut parts);
    Ok(Some(
        parts
            .into_iter()
            .map(|part| format!("{stem}{part}"))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn spelled(text: &str) -> String {
        ports(text).unwrap().join(" ")
    }

    #[test]
    fn ports_as_people_write_them() {
        assert_eq!(spelled("7"), "7");
        assert_eq!(spelled("1-4"), "1 2 3 4");
        assert_eq!(spelled("4-1"), "4 3 2 1");
        assert_eq!(spelled("1-7/2"), "1 3 5 7");
        assert_eq!(spelled("odd 1-8"), "1 3 5 7");
        assert_eq!(spelled("Even 1-8"), "2 4 6 8");
        assert_eq!(spelled("odd 8-1"), "7 5 3 1");
        assert_eq!(spelled("1, 3, 7-9"), "1 3 7 8 9");
        assert_eq!(spelled("01-03"), "01 02 03");
        assert_eq!(spelled("1–3"), "1 2 3", "the dash a word processor makes");
        assert_eq!(spelled("Gi1/0/[1-3]"), "Gi1/0/1 Gi1/0/2 Gi1/0/3");
        assert_eq!(spelled("Gi1/0/1-3"), "Gi1/0/1 Gi1/0/2 Gi1/0/3");
        assert_eq!(spelled("Gi1/0/1-Gi1/0/3"), "Gi1/0/1 Gi1/0/2 Gi1/0/3");
        assert_eq!(
            spelled("ether1-3, sfp-sfpplus1"),
            "ether1 ether2 ether3 sfp-sfpplus1"
        );
        assert_eq!(spelled("sfp-sfpplus1-2"), "sfp-sfpplus1 sfp-sfpplus2");
        // A comma between brackets is the range's, every other one the list's.
        assert_eq!(
            spelled("Gi1/0/[1,3], Gi2/0/[1-2]; Te1/1/1"),
            "Gi1/0/1 Gi1/0/3 Gi2/0/1 Gi2/0/2 Te1/1/1"
        );
    }

    #[test]
    fn a_name_with_a_dash_or_a_slash_is_one_port() {
        for one in [
            "Gi1/0/1",
            "sfp-sfpplus1",
            "1/0/5",
            "7/2",
            "Port-channel3",
            "A",
            "eth0",
            "wan-a",
        ] {
            assert_eq!(spelled(one), one);
        }
        assert_eq!(
            spelled("Gi1/0/1-Te1/0/4"),
            "Gi1/0/1-Te1/0/4",
            "no run between two names"
        );
    }

    #[test]
    fn brackets_count_wherever_a_name_is_typed() {
        assert_eq!(
            names("Floor [0-4]").unwrap(),
            ["Floor 0", "Floor 1", "Floor 2", "Floor 3", "Floor 4"]
        );
        assert_eq!(names("A-[101-103]").unwrap(), ["A-101", "A-102", "A-103"]);
        assert_eq!(names("[A-B][1-2]").unwrap(), ["A1", "A2", "B1", "B2"]);
        assert_eq!(names("Rack [1,3]").unwrap(), ["Rack 1", "Rack 3"]);
        assert_eq!(names("Building B").unwrap(), ["Building B"]);
        assert_eq!(
            names("Room [old]").unwrap(),
            ["Room [old]"],
            "no range, so a name"
        );
        assert_eq!(names("Room [").unwrap(), ["Room ["]);
        assert_eq!(names("[x] [1-2]").unwrap(), ["x 1", "x 2"]);
        assert_eq!(count_names("Floor [0-4]").unwrap(), 5);
    }

    /// Few enough, and each of them as long as a book.
    #[test]
    fn a_range_in_a_very_long_text_is_refused_and_not_tried() {
        let book = "x".repeat(4 << 20);
        for bomb in [format!("{book}[1-20000]"), format!("[1-20000]{book}")] {
            assert!(matches!(names(&bomb), Err(TooMany::Not(_))));
            assert!(matches!(ports(&bomb), Err(TooMany::Not(_))));
        }
        assert!(matches!(
            ports(&format!("{book}1-20000")),
            Err(TooMany::Not(_))
        ));
        assert_eq!(names(&book).unwrap(), [book.as_str()], "no range");
    }

    #[test]
    fn a_range_is_counted_before_it_is_spelled_out() {
        assert_eq!(
            names("[1-1000][1-1000][1-1000]").unwrap_err(),
            TooMany::Count(Some(1_000_000_000))
        );
        let bomb = "[1-99999999]".repeat(40);
        assert_eq!(
            names(&bomb).unwrap_err(),
            TooMany::Count(None),
            "more than can be counted"
        );
        assert_eq!(
            ports("1-99999999").unwrap_err(),
            TooMany::Count(Some(99_999_999))
        );
        assert_eq!(
            ports("Gi1/0/1-99999999").unwrap_err(),
            TooMany::Count(Some(99_999_999))
        );
        assert!(
            ports("1-99999999")
                .unwrap_err()
                .to_string()
                .contains("20000")
        );
        assert_eq!(names(&format!("[1-{MOST}]")).unwrap().len(), MOST);
        assert!(names(&format!("[1-{}]", MOST + 1)).is_err());
        // A number no range can name is a text.
        assert_eq!(spelled("99999999999-1"), "99999999999-1");
    }
}
