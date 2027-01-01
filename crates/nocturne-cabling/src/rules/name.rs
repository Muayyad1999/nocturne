//! What a name and a note may be.

use crate::model::{MAX_NAME, MAX_NOTE};

use super::{Code, Problem};

/// A name as it is kept: spaces and line breaks are one space each, nothing
/// around it, control characters gone. Any other character stays what it is;
/// a device called `<script>` is called that.
///
/// `what` it names, for the sentence: "the name", "the label".
pub fn clean_name(what: &str, text: &str) -> Result<String, Box<Problem>> {
    let mut clean = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            if !clean.is_empty() && !clean.ends_with(' ') {
                clean.push(' ');
            }
        } else {
            clean.push(ch);
        }
    }
    clean.truncate(clean.trim_end().len());
    if !clean.chars().any(is_seen) {
        return Err(Box::new(Problem::new(
            Code::NoName,
            format!("{} is empty.", capital(what)),
        )));
    }
    let long = clean.chars().count();
    if long > MAX_NAME {
        return Err(Box::new(Problem::new(
            Code::TooLong,
            format!(
                "{} has {long} characters; {MAX_NAME} is the most.",
                capital(what)
            ),
        )));
    }
    Ok(clean)
}

/// A note may have lines, and is refused only when it is a book.
pub fn clean_note(what: &str, text: &str) -> Result<String, Box<Problem>> {
    if text.len() > MAX_NOTE {
        return Err(Box::new(Problem::new(
            Code::TooLong,
            format!(
                "{}: {} KiB is too long; {} KiB is the most.",
                capital(what),
                text.len().div_ceil(1024),
                MAX_NOTE / 1024
            ),
        )));
    }
    let clean: String = text
        .replace("\r\n", "\n")
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        .collect();
    Ok(clean.trim_end().to_owned())
}

/// Whether anybody sees it: a name of a zero-width space is no name.
fn is_seen(ch: char) -> bool {
    !ch.is_whitespace() && !crate::ident::is_invisible(ch)
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `Ann, Bob and 3 more`: a few by name, the others by number.
pub fn listing(names: &[String], most: usize) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        _ if names.len() <= most => {
            let (last, rest) = names
                .split_last()
                .map_or(("", &[][..]), |(last, rest)| (last.as_str(), rest));
            format!("{} and {last}", rest.join(", "))
        }
        _ => format!(
            "{} and {} more",
            names[..most].join(", "),
            names.len() - most
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_line_and_somebody_can_see_it() {
        assert_eq!(
            clean_name("the name", "  Closet\n 2A\t").unwrap(),
            "Closet 2A"
        );
        assert_eq!(
            clean_name("the name", "<script>alert(1)</script>").unwrap(),
            "<script>alert(1)</script>"
        );
        for empty in ["", " \n", "\u{200B}\u{202E}"] {
            assert_eq!(
                clean_name("the name", empty).unwrap_err().code,
                Code::NoName
            );
        }
        assert!(
            clean_name("the name", &"ä".repeat(200)).is_ok(),
            "characters, not bytes"
        );
        let long = clean_name("the label", &"a".repeat(201)).unwrap_err();
        assert_eq!(
            (long.code, long.text.as_str()),
            (
                Code::TooLong,
                "The label has 201 characters; 200 is the most."
            )
        );
    }

    #[test]
    fn a_note_keeps_its_lines() {
        assert_eq!(
            clean_note("the note", "one\r\n\ttwo\u{7}\n\n").unwrap(),
            "one\n\ttwo"
        );
        assert!(clean_note("the note", &"a".repeat(MAX_NOTE)).is_ok());
        assert_eq!(
            clean_note("the note", &"a".repeat(MAX_NOTE + 1))
                .unwrap_err()
                .code,
            Code::TooLong
        );
    }

    #[test]
    fn a_long_list_names_the_first_and_counts_the_rest() {
        let names = |count: usize| (1..=count).map(|n| format!("P{n}")).collect::<Vec<_>>();
        assert_eq!(listing(&names(1), 3), "P1");
        assert_eq!(listing(&names(3), 3), "P1, P2 and P3");
        assert_eq!(listing(&names(5), 3), "P1, P2, P3 and 2 more");
    }
}
