//! The three forms an answer comes in: JSON, XML, and numbered pieces (TLV).
//!
//! Whoever hears the question can answer it with any bytes, and somebody who
//! only listens on the port can send them unasked. So nothing here believes a
//! length, and everything has an end.

use quick_xml::Reader;
use quick_xml::events::Event;
use serde_json::Value;

use crate::observation::{FIELD_MAX, cut};

/// The most one datagram can carry over IPv4: 65,535 without the headers of
/// IP and UDP. What is longer never came as one answer.
pub const ANSWER_MAX: usize = 65_507;

/// How deep the elements of an XML answer may stand. The makers' answers are
/// flat; the standard ones stay below ten.
pub const DEPTH_MAX: usize = 32;

/// How many elements or pieces of one answer are looked at. The longest real
/// one has about eighty.
const PIECES_MAX: usize = 4096;

/// What an answer holds, ready to be asked for a field.
#[derive(Debug)]
pub(super) enum Content {
    Json(Value),
    /// Local names of elements and their text, in the order they came.
    Xml(Vec<(String, String)>),
    Tlv(Vec<(u16, Vec<u8>)>),
}

/// How many bytes a piece's number or length has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Width {
    U8,
    U16Be,
}

pub(super) fn json(bytes: &[u8]) -> Result<Content, String> {
    // Only the first value: some firmware leaves a zero byte or a line behind
    // it. The reader stops by itself at a depth of 128.
    let mut values = serde_json::Deserializer::from_slice(bytes).into_iter::<Value>();
    match values.next() {
        Some(Ok(value @ Value::Object(_))) => Ok(Content::Json(value)),
        Some(Ok(_)) => Err("it is JSON, and not a list of names and values".to_owned()),
        Some(Err(error)) => Err(format!("it is not JSON: {error}")),
        None => Err("it is empty".to_owned()),
    }
}

/// Reads elements by their local names. No entity is looked up and none can be
/// declared: a document with a DTD is refused, so there is nothing that could
/// grow or name a file.
pub(super) fn xml(bytes: &[u8]) -> Result<Content, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_matches(['\u{feff}', '\0', ' ', '\r', '\n', '\t']);
    let mut reader = Reader::from_str(text);
    let mut found: Vec<(String, String)> = Vec::new();
    // The elements that are open: where each stands in `found`.
    let mut open: Vec<usize> = Vec::new();
    loop {
        let event = reader
            .read_event()
            .map_err(|error| format!("it is not XML: {error}"))?;
        match event {
            Event::Start(start) => {
                if open.len() >= DEPTH_MAX {
                    return Err(format!("its elements stand more than {DEPTH_MAX} deep"));
                }
                if found.len() >= PIECES_MAX {
                    return Err(format!("it has more than {PIECES_MAX} elements"));
                }
                open.push(found.len());
                found.push((start.local_name().as_ref().to_owned(), String::new()));
            }
            Event::End(_) => {
                open.pop();
            }
            Event::Text(piece) => add(&mut found, &open, &piece.xml10_content()),
            Event::CData(piece) => add(&mut found, &open, &piece.xml10_content()),
            Event::GeneralRef(name) => {
                let letter = match name.as_ref() {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => name.resolve_char_ref().ok().flatten(),
                };
                let Some(letter) = letter else {
                    return Err("it uses an entity it did not explain".to_owned());
                };
                add(&mut found, &open, letter.encode_utf8(&mut [0; 4]));
            }
            Event::DocType(_) => return Err("it declares its own document type".to_owned()),
            Event::Eof => break,
            Event::Empty(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) => {}
        }
    }
    if !open.is_empty() {
        return Err("it breaks off in the middle".to_owned());
    }
    if found.is_empty() {
        return Err("it has no element".to_owned());
    }
    return Ok(Content::Xml(found));

    fn add(found: &mut [(String, String)], open: &[usize], piece: &str) {
        if let Some(&at) = open.last() {
            let text = &mut found[at].1;
            // One element that never ends costs no more than one field.
            let room = FIELD_MAX.saturating_sub(text.len());
            text.push_str(cut(piece, room));
        }
    }
}

/// Reads numbered pieces until the bytes end. A length that promises more than
/// there is ends the reading: what stood before it is kept, because that is
/// what a datagram cut on its way looks like.
pub(super) fn tlv(bytes: &[u8], number: Width, length: Width) -> Result<Content, String> {
    let mut pieces = Vec::new();
    let mut rest = bytes;
    while pieces.len() < PIECES_MAX {
        let Some((kind, after)) = take(rest, number) else {
            break;
        };
        let Some((size, after)) = take(after, length) else {
            break;
        };
        let Some((piece, after)) = after.split_at_checked(usize::from(size)) else {
            break;
        };
        pieces.push((kind, cut_bytes(piece).to_vec()));
        rest = after;
    }
    if pieces.is_empty() {
        return Err("it has no piece that can be read".to_owned());
    }
    return Ok(Content::Tlv(pieces));

    fn take(bytes: &[u8], width: Width) -> Option<(u16, &[u8])> {
        match width {
            Width::U8 => {
                let (first, rest) = bytes.split_first()?;
                Some((u16::from(*first), rest))
            }
            Width::U16Be => {
                let (two, rest) = bytes.split_first_chunk::<2>()?;
                Some((u16::from_be_bytes(*two), rest))
            }
        }
    }

    fn cut_bytes(piece: &[u8]) -> &[u8] {
        &piece[..piece.len().min(FIELD_MAX)]
    }
}

impl Content {
    /// The plain value at a dotted path of a JSON answer, or of the first
    /// element of this name in an XML one.
    pub fn at(&self, path: &str) -> Option<Value> {
        match self {
            Content::Json(value) => {
                let mut here = value;
                for step in path.split('.') {
                    here = match here {
                        Value::Array(list) => list.get(step.parse::<usize>().ok()?)?,
                        other => other.get(step)?,
                    };
                }
                match here {
                    Value::String(text) => Some(Value::from(cut(text.trim(), FIELD_MAX))),
                    Value::Bool(_) | Value::Number(_) => Some(here.clone()),
                    Value::Null | Value::Array(_) | Value::Object(_) => None,
                }
            }
            Content::Xml(elements) => elements
                .iter()
                .find(|(name, _)| name == path)
                .map(|(_, text)| Value::from(text.trim())),
            Content::Tlv(_) => None,
        }
    }

    /// The first piece with this number.
    pub fn piece(&self, number: u16) -> Option<&[u8]> {
        match self {
            Content::Tlv(pieces) => pieces
                .iter()
                .find(|(kind, _)| *kind == number)
                .map(|(_, piece)| piece.as_slice()),
            Content::Json(_) | Content::Xml(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn elements_are_found_by_their_local_names_whatever_stands_in_front() {
        let answer = br#"<?xml version="1.0"?><s:Envelope xmlns:s="x"><s:Body><tt:MAC>aa</tt:MAC>
            <Name>Gate &amp; yard &#x33;</Name><Empty/><MAC>second</MAC><T><![CDATA[a<b]]></T></s:Body></s:Envelope>"#;
        let content = xml(answer).unwrap();
        assert_eq!(
            content.at("MAC"),
            Some(json!("aa")),
            "the first of a name counts"
        );
        assert_eq!(content.at("Name"), Some(json!("Gate & yard 3")));
        assert_eq!(content.at("T"), Some(json!("a<b")));
        assert_eq!(content.at("tt:MAC"), None);
    }

    #[test]
    fn xml_that_declares_anything_or_stands_too_deep_is_refused() {
        let bomb = br#"<!DOCTYPE a [<!ENTITY b "bbbbbbbb">]><a>&b;</a>"#;
        assert!(xml(bomb).unwrap_err().contains("document type"));
        assert!(xml(b"<a>&other;</a>").unwrap_err().contains("entity"));
        let deep = |levels: usize| format!("{}{}", "<a>".repeat(levels), "</a>".repeat(levels));
        assert!(xml(deep(DEPTH_MAX).as_bytes()).is_ok());
        assert!(
            xml(deep(DEPTH_MAX + 1).as_bytes())
                .unwrap_err()
                .contains("deep")
        );
        let wide = format!("<a>{}</a>", "<b></b>".repeat(PIECES_MAX));
        assert!(xml(wide.as_bytes()).unwrap_err().contains("elements"));
        assert!(xml(b"<a><b>").is_err());
        assert!(xml(b"").is_err());
    }

    #[test]
    fn a_length_that_lies_ends_the_reading_and_keeps_what_came_before() {
        let bytes = [1, 0, 2, 7, 7, 3, 0xff, 0xff, 9];
        let content = tlv(&bytes, Width::U8, Width::U16Be).unwrap();
        assert_eq!(content.piece(1), Some(&[7, 7][..]));
        assert_eq!(content.piece(3), None);
        assert!(tlv(&[5], Width::U8, Width::U16Be).is_err());
        assert!(tlv(&[], Width::U16Be, Width::U16Be).is_err());
    }

    #[test]
    fn what_stands_behind_the_json_does_not_spoil_it() {
        let content = json(b"{\"a\":{\"b\":[1,{\"c\":\" x \"}]}}\n\0").unwrap();
        assert_eq!(content.at("a.b.1.c"), Some(json!("x")));
        assert_eq!(content.at("a.b.0"), Some(json!(1)));
        assert_eq!(content.at("a.b"), None, "a list is no plain value");
        assert_eq!(content.at("a.b.9"), None);
        assert!(json(b"[1]").is_err());
        assert!(json(b"").is_err());
        let deep = format!("{}1{}", "{\"a\":".repeat(5_000), "}".repeat(5_000));
        assert!(json(deep.as_bytes()).is_err());
    }
}
