//! The formats, one function each.

use std::fmt::Write as _;

use serde::Serialize;

use crate::ident::in_ascii;

/// Characters that turn the writing direction for whatever comes after them.
/// In a sheet that is printed or sent, that is somebody else's text; there it
/// is no part of a name, and none of these formats has another way to end it.
fn turns(ch: char) -> bool {
    matches!(ch, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// What ends a line, in one program or another.
fn ends_a_line(ch: char) -> bool {
    matches!(
        ch,
        '\n' | '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// A text in one line: a break is a space, and what nobody can see is gone.
fn in_one_line(text: &str) -> impl Iterator<Item = char> {
    text.chars()
        .map(|ch| {
            if ends_a_line(ch) || ch == '\t' {
                ' '
            } else {
                ch
            }
        })
        .filter(|ch| !ch.is_control() && !turns(*ch) && !is_no_character(*ch))
}

/// Not in XML, not in HTML, and nothing to see anywhere.
fn is_no_character(ch: char) -> bool {
    matches!(ch as u32 & 0xFFFF, 0xFFFE | 0xFFFF) || matches!(ch, '\u{FDD0}'..='\u{FDEF}')
}

/// Text on a page, and the value of an attribute between double or single
/// quotes. A line break stays one, for whoever shows a note as it was written.
pub fn html(text: &str) -> String {
    marked_up(text)
}

/// The same in a drawing. An SVG is XML: one character that XML does not have,
/// and nothing of the drawing is shown.
pub fn svg(text: &str) -> String {
    marked_up(text)
}

fn marked_up(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for ch in text.replace("\r\n", "\n").chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\t' => out.push('\t'),
            ch if ends_a_line(ch) => out.push('\n'),
            ch if ch.is_control() || turns(ch) || is_no_character(ch) => {}
            ch => out.push(ch),
        }
    }
    out
}

/// Data inside a page's `<script>`. Whatever is in it, it cannot end the
/// script, and it is still JSON that says the same.
pub fn json_in_script<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let json = serde_json::to_string(value)?;
    let mut out = String::with_capacity(json.len() + json.len() / 16);
    for ch in json.chars() {
        // Outside a string JSON has none of these.
        if matches!(ch, '<' | '>' | '&' | '\u{2028}' | '\u{2029}') || turns(ch) {
            let _ = write!(out, "\\u{:04x}", ch as u32);
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

/// One cell of a file that a spreadsheet opens.
///
/// A text that would be calculated gets an apostrophe before it, which is how
/// a spreadsheet marks a text; a number stays a number, also below zero.
/// `+49 30 1234` is a telephone number and no sum.
pub fn csv_cell(text: &str) -> String {
    let mut clean = String::with_capacity(text.len() + 2);
    for ch in text.replace("\r\n", "\n").chars() {
        match ch {
            '\t' => clean.push(' '),
            ch if ends_a_line(ch) => clean.push('\n'),
            ch if ch.is_control() || turns(ch) || is_no_character(ch) => {}
            ch => clean.push(ch),
        }
    }
    let calculates = clean
        .trim_start()
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']);
    let is_a_number = clean.starts_with('-')
        && clean[1..].starts_with(|ch: char| ch.is_ascii_digit())
        && clean.parse::<f64>().is_ok();
    if calculates && !is_a_number {
        clean.insert(0, '\'');
    }
    let quoted = clean.contains([',', ';', '"', '\n', '|']) || clean.trim() != clean;
    if quoted {
        format!("\"{}\"", clean.replace('"', "\"\""))
    } else {
        clean
    }
}

/// A line of such a file, with its end.
pub fn csv_row<S: AsRef<str>>(cells: impl IntoIterator<Item = S>) -> String {
    let cells: Vec<String> = cells
        .into_iter()
        .map(|cell| csv_cell(cell.as_ref()))
        .collect();
    // One empty cell alone is an empty line, and an empty line is no row.
    if cells.len() == 1 && cells[0].is_empty() {
        return "\"\"\r\n".into();
    }
    cells.join(",") + "\r\n"
}

/// A field of a label printer's own language, whole: the text cannot be put
/// in without the mark that says how it is written (`^FH_`). The printer has
/// to be told once that it is UTF-8 (`^CI28`).
pub fn zpl(text: &str) -> String {
    let mut out = String::from("^FH_^FD");
    for byte in in_one_line(text).collect::<String>().bytes() {
        if (byte.is_ascii_graphic() || byte == b' ') && !matches!(byte, b'^' | b'~' | b'_' | b'\\')
        {
            out.push(byte as char);
        } else {
            let _ = write!(out, "_{byte:02X}");
        }
    }
    out.push_str("^FS");
    out
}

/// A line of a calendar with its end: a property and a text. Long ones are
/// folded, as the format asks for: 75 bytes a line and not one more.
pub fn ics(property: &str, text: &str) -> String {
    let mut value = String::with_capacity(text.len() + 8);
    for ch in text.replace("\r\n", "\n").chars() {
        match ch {
            '\\' => value.push_str("\\\\"),
            ';' => value.push_str("\\;"),
            ',' => value.push_str("\\,"),
            '\t' => value.push(' '),
            ch if ends_a_line(ch) => value.push_str("\\n"),
            ch if ch.is_control() || turns(ch) || is_no_character(ch) => {}
            ch => value.push(ch),
        }
    }
    let mut out = format!("{property}:");
    let mut long = out.len();
    for ch in value.chars() {
        if long + ch.len_utf8() > 75 {
            out.push_str("\r\n ");
            long = 1;
        }
        out.push(ch);
        long += ch.len_utf8();
    }
    out + "\r\n"
}

/// A text as the description of a port or a device, for any make.
///
/// Every make has characters of its own that are no text to it: `?` asks one
/// for help, `$[…]` is a command another one runs, a quote or a semicolon ends
/// the value. What is left here is what all of them take for text; letters
/// they do not have are written in those they have.
pub fn on_a_device(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in in_ascii(&in_one_line(text).collect::<String>()).chars() {
        let plain = ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '/' | ':' | ',' | '+' | '(' | ')');
        match ch {
            // `Ann's desk` is one word less if it becomes `Ann s desk`.
            '\'' => {}
            ch if plain => out.push(ch),
            _ if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// A wireless network as the text of a code that a telephone scans.
pub fn wifi(name: &str, text: &str) -> String {
    let escaped = |text: &str| {
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(ch);
        }
        out
    };
    format!("WIFI:T:WPA;S:{};P:{};;", escaped(name), escaped(text))
}

#[cfg(test)]
mod tests {
    use super::super::HOSTILE;
    use super::*;
    use pretty_assertions::assert_eq;

    /// What a page shows of it: each mark is one of ours and stands for one
    /// character.
    fn shown(markup: &str) -> String {
        let mut out = String::new();
        let mut rest = markup;
        while let Some(at) = rest.find('&') {
            out.push_str(&rest[..at]);
            let end = rest[at..].find(';').expect("a mark has an end") + at;
            out.push(match &rest[at..=end] {
                "&amp;" => '&',
                "&lt;" => '<',
                "&gt;" => '>',
                "&quot;" => '"',
                "&#39;" => '\'',
                other => panic!("{other} is no mark of ours"),
            });
            rest = &rest[end + 1..];
        }
        out + rest
    }

    /// The characters a reader can see of it, spaces and breaks aside.
    fn seen(text: &str) -> String {
        text.chars()
            .filter(|ch| {
                !ch.is_whitespace() && !ch.is_control() && !turns(*ch) && !is_no_character(*ch)
            })
            .collect()
    }

    #[test]
    fn every_hostile_string_is_plain_text_on_a_page_and_in_a_drawing() {
        for hostile in HOSTILE {
            for markup in [html(hostile), svg(hostile)] {
                assert!(
                    !markup.contains(['<', '>', '"', '\'']),
                    "{hostile:?} -> {markup}"
                );
                assert_eq!(seen(&shown(&markup)), seen(hostile));
                assert!(
                    markup
                        .chars()
                        .all(|ch| ch == '\n' || ch == '\t' || (!ch.is_control() && !turns(ch))),
                    "{markup:?}"
                );
            }
        }
        assert_eq!(html("two\r\nlines"), "two\nlines");
        assert_eq!(svg("Tür „3“ & <b>"), "Tür „3“ &amp; &lt;b&gt;");
    }

    #[test]
    fn every_hostile_string_is_plain_text_inside_a_script() {
        for hostile in HOSTILE {
            let value = serde_json::json!({ *hostile: [hostile] });
            let script = json_in_script(&value).unwrap();
            assert!(
                !script.contains(['<', '>', '&', '\u{2028}', '\u{202E}']),
                "{script}"
            );
            let back: serde_json::Value = serde_json::from_str(&script).unwrap();
            assert_eq!(back, value, "and it says the same");
        }
    }

    #[test]
    fn every_hostile_string_is_one_cell_and_none_is_calculated() {
        let file: String = HOSTILE
            .iter()
            .map(|hostile| csv_row(["before", hostile, "after"]))
            .collect();
        let mut reader = csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(file.as_bytes());
        let rows: Vec<csv::StringRecord> = reader.records().map(Result::unwrap).collect();
        assert_eq!(rows.len(), HOSTILE.len(), "no text is a row of its own");
        for (row, hostile) in rows.iter().zip(HOSTILE) {
            assert_eq!(
                (row.len(), &row[0], &row[2]),
                (3, "before", "after"),
                "{hostile:?}"
            );
            let cell = &row[1];
            assert!(
                !cell.trim_start().starts_with(['=', '+', '-', '@', '＝']),
                "{cell}"
            );
            assert_eq!(
                seen(cell.trim_start_matches('\'')),
                seen(hostile.trim_start_matches('\''))
            );
        }
        for number in ["-71.5", "-5", "12", "0.5"] {
            assert_eq!(csv_cell(number), number, "a number stays one");
        }
        assert_eq!(csv_cell("+49 30 1234"), "'+49 30 1234");
        assert_eq!(csv_cell("-5-3"), "'-5-3");
        assert_eq!(csv_cell("Closet 2A"), "Closet 2A");
        assert_eq!(csv_cell("2, left"), "\"2, left\"");
        assert_eq!(csv_row([""]), "\"\"\r\n");
    }

    #[test]
    fn every_hostile_string_is_one_field_of_a_label() {
        for hostile in HOSTILE {
            let field = zpl(hostile);
            let text = field
                .strip_prefix("^FH_^FD")
                .and_then(|field| field.strip_suffix("^FS"))
                .unwrap();
            assert!(!text.contains(['^', '~', '\n', '\r']), "{hostile:?}");
            // As the printer reads it: `_` and two digits are one byte.
            let mut bytes = Vec::new();
            let mut rest = text.as_bytes();
            while let [first, others @ ..] = rest {
                if *first == b'_' {
                    let digits = std::str::from_utf8(&others[..2]).unwrap();
                    bytes.push(u8::from_str_radix(digits, 16).unwrap());
                    rest = &others[2..];
                } else {
                    bytes.push(*first);
                    rest = others;
                }
            }
            assert_eq!(seen(&String::from_utf8(bytes).unwrap()), seen(hostile));
        }
        assert_eq!(zpl("Tür 3"), "^FH_^FDT_C3_BCr 3^FS");
    }

    #[test]
    fn every_hostile_string_is_one_line_of_a_calendar() {
        let long = "Gebäude ".repeat(40);
        for text in HOSTILE.iter().chain([&long.as_str()]) {
            let line = ics("SUMMARY", text);
            let lines: Vec<&str> = line.strip_suffix("\r\n").unwrap().split("\r\n").collect();
            for (n, part) in lines.iter().enumerate() {
                assert!(part.len() <= 75, "{part}");
                assert_eq!(part.starts_with(' '), n > 0, "it goes on, or is the first");
                assert!(!part.contains(['\n', '\r']), "{part:?}");
            }
            let whole = lines
                .iter()
                .enumerate()
                .map(|(n, part)| if n > 0 { &part[1..] } else { part })
                .collect::<String>();
            let value = whole.strip_prefix("SUMMARY:").unwrap();
            let mut back = String::new();
            let mut chars = value.chars();
            while let Some(ch) = chars.next() {
                match ch {
                    '\\' => match chars.next().unwrap() {
                        'n' => back.push('\n'),
                        other => back.push(other),
                    },
                    ';' | ',' => panic!("{value} is more than one value"),
                    ch => back.push(ch),
                }
            }
            assert_eq!(seen(&back), seen(text));
        }
    }

    #[test]
    fn every_hostile_string_is_a_harmless_description_on_any_make() {
        for hostile in HOSTILE {
            let text = on_a_device(hostile);
            assert!(
                text.chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || " -_./:,+()".contains(ch)),
                "{hostile:?} -> {text}"
            );
            assert_eq!(text.trim(), text);
        }
        assert_eq!(
            on_a_device("$[/system reset-configuration]"),
            "/system reset-configuration"
        );
        for (text, on_it) in [
            ("to SW-CORE Gi1/0/5", "to SW-CORE Gi1/0/5"),
            ("Tür Süd, Gebäude 3", "Tuer Sued, Gebaeude 3"),
            ("GEBÄUDE Ä", "GEBAEUDE Ae"),
            ("Ann's desk (left)", "Anns desk (left)"),
            ("Étage 3 ; café", "Etage 3 cafe"),
            ("one\r\nno switchport", "one no switchport"),
        ] {
            assert_eq!(on_a_device(text), on_it);
        }
    }

    /// As a telephone reads it: fields end at a `;` that nothing stands
    /// before.
    fn scanned(code: &str) -> Vec<(String, String)> {
        let mut rest = code.strip_prefix("WIFI:").unwrap().chars();
        let mut fields = Vec::new();
        let mut field = String::new();
        let mut key: Option<String> = None;
        while let Some(ch) = rest.next() {
            match ch {
                '\\' => field.push(rest.next().unwrap()),
                ':' if key.is_none() => key = Some(std::mem::take(&mut field)),
                ';' => {
                    if let Some(key) = key.take() {
                        fields.push((key, std::mem::take(&mut field)));
                    }
                }
                ch => field.push(ch),
            }
        }
        fields
    }

    #[test]
    fn a_code_to_scan_holds_the_networks_name_and_password_escaped() {
        assert_eq!(
            wifi("Guests; 2nd floor", r#"a\b;c,d:e"f"#),
            r#"WIFI:T:WPA;S:Guests\; 2nd floor;P:a\\b\;c\,d\:e\"f;;"#
        );
        for hostile in HOSTILE {
            assert_eq!(
                scanned(&wifi(hostile, "p\\;")),
                [
                    ("T".to_owned(), "WPA".to_owned()),
                    ("S".to_owned(), (*hostile).to_owned()),
                    ("P".to_owned(), "p\\;".to_owned())
                ]
            );
        }
    }
}
