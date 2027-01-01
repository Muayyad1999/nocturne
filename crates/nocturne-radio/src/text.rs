//! Text that somebody else chose, made fit for a sentence.
//!
//! The name a radio goes by at its other end was typed by whoever runs that
//! radio, and it came over the air: it may be a stranger's. It becomes the
//! name of a link and a part of sentences, announcements and the audit
//! trail, which all keep it. So it is one line there and of a length that
//! fits a list, whatever was sent. The row itself is answered as it was read.

/// Longer than any name a person gives, and short enough for a list.
pub const LONGEST: usize = 120;

/// One line of it, no longer than [`LONGEST`]. `None` when nothing is left.
pub fn one_line(text: &str) -> Option<String> {
    let plain = |ch: char| match ch {
        // Nobody sees them, so nobody misses them: a name in Arabic or
        // Hebrew may well have one in the middle of a word.
        _ if reorders_a_line(ch) => None,
        '\u{2028}' | '\u{2029}' => Some(' '),
        _ if ch.is_control() => Some(' '),
        _ => Some(ch),
    };
    let line: String = text.chars().filter_map(plain).collect();
    let line = line.trim();
    if line.chars().count() > LONGEST {
        return Some(line.chars().take(LONGEST - 1).chain(['…']).collect());
    }
    (!line.is_empty()).then(|| line.to_string())
}

/// The marks that make what follows, or what stands beside them, read in
/// another order than it was written.
fn reorders_a_line(ch: char) -> bool {
    matches!(
        ch,
        '\u{200e}' | '\u{200f}' | '\u{061c}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_from_the_air_is_one_line_of_a_length_that_fits_a_list() {
        for (sent, kept) in [
            (" House 7 ", Some("House 7")),
            ("Haus Müller 家", Some("Haus Müller 家")),
            (
                "house\r\nDeleted device `CORE`",
                Some("house  Deleted device `CORE`"),
            ),
            ("\u{1b}[2Jhouse\u{0}", Some("[2Jhouse")),
            ("house \u{202e}7-REWOT", Some("house 7-REWOT")),
            ("برج\u{200f} 7", Some("برج 7")),
            ("house\u{2028}7", Some("house 7")),
            ("", None),
            ("\n\t\u{0} \u{2028}", None),
        ] {
            assert_eq!(one_line(sent).as_deref(), kept, "{sent:?}");
        }
        let fits = "é".repeat(LONGEST);
        assert_eq!(one_line(&fits).as_deref(), Some(fits.as_str()));
        // What pads a field is no part of the name in it.
        let padding = "\u{0}".repeat(LONGEST);
        let padded = format!("{padding}House 7{padding}");
        assert_eq!(one_line(&padded).as_deref(), Some("House 7"));
        assert_eq!(one_line(&padding.repeat(2)), None);
        let long = one_line(&"é".repeat(100_000)).expect("a name");
        assert_eq!(long.chars().count(), LONGEST);
        assert!(long.ends_with("é…"), "and it says that there was more");
    }
}
