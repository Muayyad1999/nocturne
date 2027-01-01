//! The lab radio's schedule: an entry runs exec lines some time after it was
//! added, or after the node started with it, and again every time that long has
//! passed. This is the platform's own way back from a change that cut it off
//! (`docs/dev/spec-netsim.md`, *The schedule and the marks*).
//!
//! Here is what an entry is and how its text is written. Typing one is
//! `device/ios/schedule.rs`; running it is `sim/schedule.rs`.

use crate::device::radio::plain_word;

/// The longest an entry may wait, in seconds: a year.
pub(crate) const LONGEST_INTERVAL_S: u32 = 31_536_000;
const NAME_MAX: usize = 64;

/// What an entry does and how often. Its name is the key it is kept under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Schedule {
    pub(crate) interval_s: u32,
    /// Exec lines separated by `;`, as they are run: without the quotes.
    pub(crate) body: String,
}

impl Schedule {
    /// The entry's line in the configuration, which is also how one is typed
    /// there.
    pub(crate) fn export(&self, name: &str) -> String {
        format!(
            "schedule {name} startup interval {} run {}",
            self.interval_s,
            quoted(&self.body)
        )
    }
}

/// Is this a line `Schedule::export` writes? The stored configuration is
/// rewritten line by line, and a banner that begins with the same word is not
/// an entry.
pub(crate) fn is_entry(line: &str) -> bool {
    let mut words = line.splitn(7, ' ');
    words.next() == Some("schedule")
        && words.next().is_some_and(name_valid)
        && words.next() == Some("startup")
        && words.next() == Some("interval")
        && words.next().is_some_and(|s| s.parse::<u32>().is_ok())
        && words.next() == Some("run")
        && words.next().is_some_and(|text| unquoted(text).is_some())
}

pub(crate) fn name_valid(name: &str) -> bool {
    plain_word(name, NAME_MAX)
}

/// The text between the quotes: `\"` is a quote in it and `\\` a backslash.
/// `None` when the quotes are not there, do not close at the very end, or hold
/// nothing that could be printed on one line and typed back.
pub(crate) fn unquoted(word: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = word.strip_prefix('"')?.chars();
    loop {
        match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                c @ ('"' | '\\') => out.push(c),
                _ => return None,
            },
            c if c.is_control() => return None,
            c => out.push(c),
        }
    }
    (chars.next().is_none() && !out.trim().is_empty()).then_some(out)
}

pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The lines of a body, in order. A `;` inside quotes separates nothing.
pub(crate) fn lines(body: &str) -> Vec<&str> {
    split_outside_quotes(body, ';')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// Cut a line at every `at` that does not stand between double quotes.
pub(crate) fn split_outside_quotes(text: &str, at: char) -> impl Iterator<Item = &str> {
    let (mut inside, mut escaped) = (false, false);
    text.split(move |c: char| {
        let was_escaped = std::mem::take(&mut escaped);
        match c {
            '"' if !was_escaped => inside = !inside,
            '\\' if inside && !was_escaped => escaped = true,
            _ => {}
        }
        c == at && !inside
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_between_quotes_reads_back_as_it_was() {
        for text in [
            "show clock",
            "log mark \"a\"",
            "a\\",
            "\\\"",
            "x \\ \"y; z\" ; w",
            "schedule add b startup interval 1 run \"log mark \\\"c;d\\\"\"",
            "a | b ünï",
        ] {
            assert_eq!(unquoted(&quoted(text)).as_deref(), Some(text));
        }
    }

    #[test]
    fn a_text_that_is_not_one_quoted_text_is_refused() {
        for text in [
            "", "\"", "\"\"", "\"  \"", "plain", "\"open", "\"a\" b", "\"a\"b\"", "\"a\\\"",
            "\"a\\n\"", "\"a\tb\"", "a\"b\"",
        ] {
            assert_eq!(unquoted(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_semicolon_inside_quotes_is_part_of_its_line() {
        assert_eq!(
            lines("one; log mark \"a; \\\"b;c\\\"\" ;; two;"),
            ["one", "log mark \"a; \\\"b;c\\\"\"", "two"]
        );
    }

    #[test]
    fn a_line_that_only_begins_like_an_entry_is_not_one() {
        let entry = Schedule {
            interval_s: 5,
            body: "log mark \"a b\"".to_string(),
        };
        assert!(is_entry(&entry.export("x")));
        for line in [
            "schedule",
            "schedule maintenance window on Sunday",
            "schedule x startup interval 5 run us",
            " schedule x startup interval 5 run \"a\"",
            "schedule x startup interval five run \"a\"",
        ] {
            assert!(!is_entry(line), "{line}");
        }
    }
}
