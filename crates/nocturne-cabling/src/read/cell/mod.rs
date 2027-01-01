//! What people write into one cell, and what is meant by it.
//!
//! Every reader here answers with what a text says beyond doubt, or not at
//! all. Whoever asks shows the text again and asks a person.

mod colour;
mod count;
mod day;
mod mac;
mod measure;

pub use colour::{cable_type, colour};
pub use count::sockets;
pub use day::{Day, Order as DayOrder, day, order_of_days};
pub use mac::{Mac, macs};
pub use measure::{length_mm, number, unit, vlan};

use crate::ident::fold;

/// What a port can have been called before a spreadsheet took it for a day.
pub fn was_a_port(text: &str) -> Vec<String> {
    day::was_a_port(text)
}

/// Whether a cell says anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    Something,
    /// Empty, or a dash, or "unknown": nobody wrote it.
    Nothing,
    /// "as above", a ditto mark: what the row above says.
    AsAbove,
    /// The spreadsheet had an error there, `#REF!`.
    Error,
}

/// Words for "nobody knows", folded.
const NOT_KNOWN: &[&str] = &[
    "n/a",
    "n.a.",
    "n.a",
    "na",
    "none",
    "nil",
    "null",
    "nan",
    "tbd",
    "tba",
    "tbc",
    "unknown",
    "notknown",
    "notset",
    "unbekannt",
    "k.a.",
    "k.a",
    "keine",
    "keineangabe",
    "nichtbekannt",
    "inconnu",
    "aucun",
    "nonconnu",
    "s/o",
    "ninguno",
    "desconocido",
    "nose",
    "غيرمعروف",
    "لايوجد",
];

/// Words for "the same as in the row above", folded.
const AS_ABOVE: &[&str] = &[
    "ditto",
    "dito",
    "dto",
    "dto.",
    "do.",
    "same",
    "sameasabove",
    "asabove",
    "seeabove",
    "sameasprevious",
    "s.o.",
    "s.o",
    "sieheoben",
    "wieoben",
    "wievor",
    "gleich",
    "idem",
    "id.",
    "comecidessus",
    "commecidessus",
    "voircidessus",
    "pareil",
    "igual",
    "igualquearriba",
    "lomismo",
    "نفسه",
    "نفسالسابق",
    "كماسبق",
    "كمااعلاه",
];

pub fn says(text: &str) -> Says {
    let text = text.trim();
    if text.is_empty() {
        return Says::Nothing;
    }
    if text.starts_with('#') && is_error(text) {
        return Says::Error;
    }
    // A mark, and not a word: every one of them reads as a row of quotation
    // marks, or one between dashes.
    let marks = |ch: char| matches!(ch, '"' | '”' | '“' | '„' | '\'' | '’' | '‘' | '〃' | '″');
    let filler = |ch: char| matches!(ch, '-' | '–' | '—' | '/' | '.' | '_' | '…' | ' ');
    if text.chars().any(marks) && text.chars().all(|ch| marks(ch) || filler(ch)) {
        return Says::AsAbove;
    }
    if matches!(text, "-//-" | "//" | "↑" | "^") {
        return Says::AsAbove;
    }
    if text.chars().all(|ch| filler(ch) || ch == '?' || ch == '¿') {
        return Says::Nothing;
    }
    if text.len() > 40 {
        return Says::Something;
    }
    let key = fold(text).key;
    if NOT_KNOWN.contains(&key.as_str()) {
        Says::Nothing
    } else if AS_ABOVE.contains(&key.as_str()) {
        Says::AsAbove
    } else {
        Says::Something
    }
}

/// What spreadsheets show instead of a value, in the languages they come in.
/// A row of `#` is a column that was too narrow while it was copied.
fn is_error(text: &str) -> bool {
    const ERRORS: &[&str] = &[
        "#n/a",
        "#nv",
        "#ref!",
        "#bezug!",
        "#value!",
        "#wert!",
        "#name?",
        "#div/0!",
        "#null!",
        "#num!",
        "#zahl!",
        "#valeur!",
        "#nom?",
        "#nombre!",
        "#valor!",
        "#¿nombre?",
        "#¡ref!",
        "#¡valor!",
    ];
    let lower = text.to_lowercase();
    ERRORS.contains(&lower.as_str()) || (text.len() > 2 && text.chars().all(|ch| ch == '#'))
}

/// A text in one line: what stood in several lines of a cell, with single
/// spaces.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The whole text as a number, `12`, and nothing else.
pub fn whole(text: &str) -> Option<u32> {
    let digits = plain_digits(text.trim());
    (!digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// The digits of other scripts as ours; everything else as it is.
fn plain_digits(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_ascii() || !ch.is_numeric() {
                return ch;
            }
            // The table of digits is the one names are folded with.
            let key = fold(ch.encode_utf8(&mut [0; 4])).key;
            key.chars()
                .next()
                .filter(char::is_ascii_digit)
                .unwrap_or(ch)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn nothing_the_same_and_an_error_are_told_apart() {
        for text in [
            "",
            "-",
            "--",
            "—",
            "...",
            "?",
            "???",
            "n/a",
            "N.A.",
            "unknown",
            "unbekannt",
            "TBD",
            "none",
            "k.A.",
            "غير معروف",
        ] {
            assert_eq!(says(text), Says::Nothing, "{text:?}");
        }
        for text in [
            "\"",
            "''",
            "”",
            "〃",
            "-\"-",
            "- \" -",
            "-//-",
            "ditto",
            "Same as above",
            "s.o.",
            "siehe oben",
            "idem",
            "dto.",
            "نفس السابق",
        ] {
            assert_eq!(says(text), Says::AsAbove, "{text:?}");
        }
        for text in ["#N/A", "#REF!", "#BEZUG!", "########"] {
            assert_eq!(says(text), Says::Error, "{text:?}");
        }
        for text in [
            "B",
            "0",
            "#12",
            "No 4",
            "same rack as SW-1",
            "do not touch",
            "SW-B2",
            "19\"",
            "5'",
            "Building \"B\"",
        ] {
            assert_eq!(says(text), Says::Something, "{text:?}");
        }
    }

    #[test]
    fn a_number_is_one_in_any_digits() {
        assert_eq!(whole("12"), Some(12));
        assert_eq!(whole("١٢"), Some(12));
        assert_eq!(whole("12a"), None);
        assert_eq!(whole(""), None);
        assert_eq!(whole("99999999999999"), None);
    }
}
