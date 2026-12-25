//! A file's bytes as text: whatever program wrote it, on whatever system.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252};
use encoding_rs::{WINDOWS_1253, WINDOWS_1254, WINDOWS_1255, WINDOWS_1256};

/// The text of a file, and how its bytes were understood.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub text: String,
    /// As it is called in a menu: `UTF-8`, `Windows-1252`.
    pub encoding: &'static str,
    /// The bytes do not say in which script they were written, and this is
    /// only the likeliest one. The others are in [`OTHERS`].
    pub doubtful: bool,
}

/// What can be chosen where the bytes do not tell.
pub const OTHERS: [(&str, &str); 7] = [
    ("Windows-1252", "Western"),
    ("Windows-1250", "Central European"),
    ("Windows-1251", "Cyrillic"),
    ("Windows-1253", "Greek"),
    ("Windows-1254", "Turkish"),
    ("Windows-1255", "Hebrew"),
    ("Windows-1256", "Arabic"),
];

/// What a file begins with that is no list, and what to do instead.
const NOT_TEXT: &[(&[u8], &str)] = &[
    (
        b"PK\x03\x04",
        "This is a workbook, or another packed file. Save it as CSV, or select the rows there \
         and paste them here.",
    ),
    (
        b"\xD0\xCF\x11\xE0",
        "This is a workbook of an old kind. Save it as CSV, or select the rows there and paste \
         them here.",
    ),
    (
        b"%PDF",
        "This is a PDF. Select the table in it, copy it and paste it here.",
    ),
    (b"\x89PNG", PICTURE),
    (b"\xFF\xD8\xFF", PICTURE),
    (b"GIF8", PICTURE),
    (
        b"\x1F\x8B",
        "This file is packed. Unpack it first, then choose the list in it.",
    ),
];

const PICTURE: &str = "This is a picture, and a list is needed: a CSV or a text file.";

/// Read a file's bytes. `wanted` is an encoding somebody chose from the menu.
///
/// The error is a sentence that says what to do.
pub fn decode(bytes: &[u8], wanted: Option<&str>) -> Result<Decoded, String> {
    if let Some((_, why)) = NOT_TEXT.iter().find(|(head, _)| bytes.starts_with(head)) {
        return Err((*why).into());
    }
    if let Some(wanted) = wanted {
        let encoding = Encoding::for_label(wanted.as_bytes())
            .ok_or_else(|| format!("“{wanted}” is no encoding this version knows."))?;
        return Ok(taken(bytes, encoding, false));
    }
    let marked = Encoding::for_bom(bytes).map(|(encoding, _)| encoding);
    let encoding = marked.or_else(|| wide(bytes));
    if let Some(encoding) = encoding {
        return Ok(taken(bytes, encoding, false));
    }
    if bytes.contains(&0) {
        return Err("This is no text: a CSV or a text file is needed.".into());
    }
    if std::str::from_utf8(bytes).is_ok() {
        return Ok(taken(bytes, UTF_8, false));
    }
    // One byte a letter, then, and nothing in the file says which letters. In
    // a Western text an accent stands alone among plain letters; where whole
    // words are made of such bytes the script is another one.
    let other_script = longest_words(bytes) >= 3.0;
    let encoding = if other_script {
        likeliest(bytes)
    } else {
        WINDOWS_1252
    };
    Ok(taken(bytes, encoding, other_script))
}

fn taken(bytes: &[u8], encoding: &'static Encoding, doubtful: bool) -> Decoded {
    let (text, _, _) = encoding.decode(bytes);
    Decoded {
        text: text.into_owned(),
        encoding: spelled(encoding),
        doubtful,
    }
}

fn spelled(encoding: &'static Encoding) -> &'static str {
    let name = encoding.name();
    OTHERS
        .iter()
        .map(|(spelled, _)| *spelled)
        .find(|spelled| spelled.eq_ignore_ascii_case(name))
        .unwrap_or(name)
}

/// Two bytes a letter without a mark in front: every other byte of plain text
/// is zero then.
fn wide(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(4_096) & !1];
    if head.len() < 4 {
        return None;
    }
    let zeros = |at: usize| head.iter().skip(at).step_by(2).filter(|b| **b == 0).count();
    let half = head.len() / 2;
    match (zeros(0), zeros(1)) {
        (even, odd) if odd * 10 >= half * 4 && even * 10 < half => Some(UTF_16LE),
        (even, odd) if even * 10 >= half * 4 && odd * 10 < half => Some(UTF_16BE),
        _ => None,
    }
}

/// How many letters outside ASCII stand together, on average.
fn longest_words(bytes: &[u8]) -> f64 {
    let runs: Vec<usize> = bytes
        .split(|byte| *byte < 0xC0)
        .map(<[u8]>::len)
        .filter(|len| *len > 0)
        .collect();
    if runs.is_empty() {
        return 0.0;
    }
    runs.iter().sum::<usize>() as f64 / runs.len() as f64
}

/// Of the scripts with one byte a letter the one whose commonest letters are
/// the commonest bytes here.
fn likeliest(bytes: &[u8]) -> &'static Encoding {
    // The ten or so commonest letters of the script, as each of the code pages
    // writes them.
    const COMMON: [(&Encoding, &str); 4] = [
        (WINDOWS_1256, "ابتدرسلمنهويةعقى"),
        (WINDOWS_1251, "оеаинтсрвлкмдпу"),
        (WINDOWS_1253, "αοιετσνηυρπκλμς"),
        (WINDOWS_1255, "יוהלארתמבשנע"),
    ];
    COMMON
        .iter()
        .map(|(encoding, letters)| {
            let (common, _, _) = encoding.encode(letters);
            let hits = bytes.iter().filter(|byte| common.contains(byte)).count();
            // Each list is of another length, and a longer one hits more.
            (hits * 100 / letters.chars().count(), *encoding)
        })
        .max_by_key(|(hits, _)| *hits)
        .map_or(WINDOWS_1252, |(_, encoding)| encoding)
}

/// The encodings that could be meant instead, each with how it would read the
/// first words that are not plain letters.
pub fn readings(bytes: &[u8]) -> Vec<(&'static str, &'static str, String)> {
    let sample = first_words(bytes);
    let all: [&'static Encoding; 7] = [
        WINDOWS_1252,
        WINDOWS_1250,
        WINDOWS_1251,
        WINDOWS_1253,
        WINDOWS_1254,
        WINDOWS_1255,
        WINDOWS_1256,
    ];
    all.iter()
        .zip(OTHERS)
        .map(|(encoding, (name, script))| {
            let (text, _, _) = encoding.decode(sample);
            (name, script, text.trim().to_owned())
        })
        .collect()
}

/// Some forty bytes around the first letter that is not ASCII.
fn first_words(bytes: &[u8]) -> &[u8] {
    let Some(at) = bytes.iter().position(|byte| *byte >= 0x80) else {
        return &[];
    };
    let is_edge = |byte: &u8| matches!(byte, b'\n' | b'\r' | b'\t' | b';' | b',' | b'"');
    let from = bytes[..at].iter().rposition(is_edge).map_or(0, |at| at + 1);
    let from = from.max(at.saturating_sub(20));
    let to = bytes[at..]
        .iter()
        .position(is_edge)
        .map_or(bytes.len(), |to| at + to);
    &bytes[from..to.min(from + 40)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn text(bytes: &[u8]) -> (String, &'static str) {
        let decoded = decode(bytes, None).unwrap();
        (decoded.text, decoded.encoding)
    }

    #[test]
    fn a_file_is_read_whatever_wrote_it() {
        let list = "SW-1\tGebäude Süd\r\n";
        assert_eq!(text(list.as_bytes()), (list.into(), "UTF-8"));
        let marked = [b"\xEF\xBB\xBF", list.as_bytes()].concat();
        assert_eq!(text(&marked), (list.into(), "UTF-8"), "the mark goes");
        let western = b"SW-1;Geb\xE4ude S\xFCd\r\n";
        assert_eq!(
            text(western),
            ("SW-1;Gebäude Süd\r\n".into(), "Windows-1252")
        );
        let wide: Vec<u8> = list.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(
            text(&[b"\xFF\xFE".as_slice(), &wide].concat()),
            (list.into(), "UTF-16LE")
        );
        assert_eq!(
            text(&wide),
            (list.into(), "UTF-16LE"),
            "without its mark, too"
        );
        let other_way: Vec<u8> = list.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(text(&other_way), (list.into(), "UTF-16BE"));
    }

    #[test]
    fn where_the_bytes_do_not_say_the_script_it_is_asked() {
        let (arabic, _, _) = WINDOWS_1256.encode("SW-1;المبنى الرئيسي\nSW-2;المستودع\n");
        let decoded = decode(&arabic, None).unwrap();
        assert_eq!(decoded.encoding, "Windows-1256");
        assert!(decoded.doubtful);
        assert!(decoded.text.contains("المستودع"));
        let offered = readings(&arabic);
        assert_eq!(offered.len(), OTHERS.len());
        let arabic_one = offered.iter().find(|(name, ..)| *name == "Windows-1256");
        assert_eq!(arabic_one.unwrap().2, "المبنى الرئيسي");

        let (russian, _, _) = WINDOWS_1251.encode("Коммутатор;Здание\nSW-2;Главное здание\n");
        assert_eq!(decode(&russian, None).unwrap().encoding, "Windows-1251");
        assert_eq!(
            decode(&russian, Some("Windows-1252")).unwrap().text[..2],
            *"Ê",
            "whoever chooses is right"
        );
    }

    #[test]
    fn what_is_no_text_is_refused_with_what_to_do() {
        for (bytes, says) in [
            (b"PK\x03\x04\x14\0\x06".as_slice(), "Save it as CSV"),
            (b"%PDF-1.7\n", "paste it here"),
            (b"\x89PNG\r\n\x1a\n", "picture"),
            (b"\x01\0\0\0\x05\x07\x01\0\x01", "no text"),
        ] {
            let why = decode(bytes, None).unwrap_err();
            assert!(why.contains(says), "{why}");
        }
        assert!(decode(b"SW-1", Some("klingon")).is_err());
    }
}
