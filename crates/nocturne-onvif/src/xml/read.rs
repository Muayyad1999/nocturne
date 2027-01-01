//! Bytes to a tree, with the limits that make it safe to read what a stranger
//! sends.

use std::collections::HashMap;
use std::sync::Arc;

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::write::{fits, is_xml};
use super::{Attribute, Element, Node};
use super::{MAX_ATTRIBUTES, MAX_BYTES, MAX_DEPTH, MAX_ELEMENTS, MAX_TEXT};
use crate::ns;

/// Why an answer could not be read, in words a person can act on. Nothing of
/// the answer is quoted: whoever knows which secrets may be in it does that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    #[error("the answer is empty")]
    Empty,
    #[error("a web page came back, not an answer of the standard")]
    WebPage,
    #[error("the answer declares a document type, which is refused")]
    DocumentType,
    #[error("the answer is not XML")]
    NotXml,
    #[error("the answer breaks off in the middle")]
    CutOff,
    #[error("the answer is longer than {} MB", MAX_BYTES / 1024 / 1024)]
    TooLong,
    #[error("the answer is nested deeper than {MAX_DEPTH} levels")]
    TooDeep,
    #[error(
        "the answer has more than {MAX_ELEMENTS} elements, or {MAX_ATTRIBUTES} attributes on one \
         of them"
    )]
    TooMany,
    #[error("the answer holds one text of more than {} KB", MAX_TEXT / 1024)]
    TextTooLong,
}

/// Reads one document. What follows its outermost element is ignored.
pub fn read(bytes: &[u8]) -> Result<Element, Unreadable> {
    if bytes.len() > MAX_BYTES {
        return Err(Unreadable::TooLong);
    }
    // Names in a maker's own encoding come out with a mark where a letter
    // was, which is honest; refusing the whole answer for one name is not.
    let text = String::from_utf8_lossy(bytes);
    let Some(start) = text.find('<') else {
        return Err(if text.trim().is_empty() {
            Unreadable::Empty
        } else {
            Unreadable::NotXml
        });
    };
    let text = &text[start..];

    let mut reader = Reader::from_str(text);
    let config = reader.config_mut();
    config.allow_dangling_amp = true;
    config.expand_empty_elements = false;

    let mut tree = Tree::default();
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => tree.open(&start)?,
            Ok(Event::Empty(start)) => {
                tree.open(&start)?;
                if let Some(root) = tree.close() {
                    return Ok(root);
                }
            }
            Ok(Event::End(_)) => {
                if let Some(root) = tree.close() {
                    return Ok(root);
                }
            }
            Ok(Event::Text(piece)) => tree.text(&plain_text(&piece))?,
            Ok(Event::CData(piece)) => tree.text(&piece)?,
            Ok(Event::GeneralRef(name)) => tree.text(&reference(&name))?,
            Ok(Event::DocType(name)) => {
                return Err(if name.trim_start().to_lowercase().starts_with("html") {
                    Unreadable::WebPage
                } else {
                    Unreadable::DocumentType
                });
            }
            Ok(Event::Decl(_) | Event::Comment(_) | Event::PI(_)) => {}
            Ok(Event::Eof) => {
                return Err(if tree.elements == 0 {
                    Unreadable::NotXml
                } else {
                    Unreadable::CutOff
                });
            }
            // An error at the very end is a document that was not finished;
            // anywhere else it is one that was never well formed.
            Err(_) => {
                return Err(if reader.buffer_position() as usize >= text.len() {
                    Unreadable::CutOff
                } else {
                    Unreadable::NotXml
                });
            }
        }
    }
}

/// What is being read: the elements that are still open, and what each prefix
/// means at this point.
#[derive(Default)]
struct Tree {
    open: Vec<Element>,
    elements: usize,
    /// A prefix and its meanings, the innermost last, each with the level it
    /// was declared at. A map, because a hostile answer can declare a prefix
    /// on every level and use it in every element.
    prefixes: HashMap<Arc<str>, Vec<(usize, Arc<str>)>>,
    /// The prefixes declared at each open level, to be forgotten with it.
    declared: Vec<Vec<Arc<str>>>,
    /// Every name and namespace once: a list of profiles repeats a hundred
    /// names thousands of times.
    words: HashMap<Box<str>, Arc<str>>,
}

impl Tree {
    fn word(&mut self, text: &str) -> Arc<str> {
        if let Some(word) = self.words.get(text) {
            return word.clone();
        }
        let word: Arc<str> = text.into();
        self.words.insert(text.into(), word.clone());
        word
    }

    fn open(&mut self, start: &BytesStart<'_>) -> Result<(), Unreadable> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(Unreadable::TooMany);
        }
        if self.open.len() >= MAX_DEPTH {
            return Err(Unreadable::TooDeep);
        }
        if self.open.is_empty() && start.local_name().as_ref().eq_ignore_ascii_case("html") {
            return Err(Unreadable::WebPage);
        }
        let level = self.open.len();
        let mut declared = Vec::new();
        let mut plain: Vec<(String, String)> = Vec::new();

        // Without the parser's own check, which refuses the element for an
        // attribute given twice; the first of the two is taken here.
        for attribute in start.attributes().with_checks(false) {
            let Ok(attribute) = attribute else {
                // `<a b=c>`, `<a b>`: the element is still there and may be
                // all that was asked for.
                continue;
            };
            if plain.len() + declared.len() >= MAX_ATTRIBUTES {
                return Err(Unreadable::TooMany);
            }
            let key = attribute.key.as_ref().to_owned();
            let value = plain_value(&attribute.value)?;
            if key == "xmlns" || key.starts_with("xmlns:") {
                let prefix = self.word(key.strip_prefix("xmlns:").unwrap_or(""));
                let space = self.word(value.trim());
                let meanings = self.prefixes.entry(prefix.clone()).or_default();
                if meanings.last().is_none_or(|(at, _)| *at != level) {
                    meanings.push((level, space));
                    declared.push(prefix);
                }
            } else if is_name(&key) {
                plain.push((key, value));
            }
        }
        self.declared.push(declared);

        if !is_name(start.name().as_ref()) {
            return Err(Unreadable::NotXml);
        }
        let (space, local) = self.resolve(start.name().as_ref(), true);
        let mut element = Element {
            space,
            local,
            attributes: Vec::with_capacity(plain.len()),
            children: Vec::new(),
            leans_on: Vec::new(),
        };
        for (key, value) in plain {
            let (space, local) = self.resolve(&key, false);
            // By address, which the one copy of each word allows: with several
            // hundred attributes on every element this comparison is what a
            // hostile answer would make expensive.
            if element
                .attributes
                .iter()
                .any(|a| Arc::ptr_eq(&a.local, &local) && Arc::ptr_eq(&a.space, &space))
            {
                continue;
            }
            self.lean(&mut element, &value);
            element.attributes.push(Attribute {
                space,
                local,
                value,
            });
        }
        self.open.push(element);
        Ok(())
    }

    /// Closes the innermost element; the outermost one is the document.
    fn close(&mut self) -> Option<Element> {
        let mut element = self.open.pop()?;
        // Space between elements is layout. Space inside an element that has
        // nothing else is what it says.
        if element
            .children
            .iter()
            .any(|node| matches!(node, Node::Element(_)))
        {
            element
                .children
                .retain(|node| !matches!(node, Node::Text(text) if text.trim().is_empty()));
        } else if let Some(Node::Text(text)) = element.children.first() {
            let text = text.clone();
            self.lean(&mut element, &text);
        }
        for prefix in self.declared.pop().unwrap_or_default() {
            if let Some(meanings) = self.prefixes.get_mut(&prefix) {
                meanings.pop();
            }
        }
        match self.open.last_mut() {
            Some(parent) => {
                parent.children.push(Node::Element(element));
                None
            }
            None => Some(element),
        }
    }

    fn text(&mut self, piece: &str) -> Result<(), Unreadable> {
        let Some(element) = self.open.last_mut() else {
            // Rubbish between the declaration and the first element.
            return Ok(());
        };
        if let Some(Node::Text(text)) = element.children.last_mut() {
            if text.len() + piece.len() > MAX_TEXT {
                return Err(Unreadable::TextTooLong);
            }
            text.push_str(piece);
        } else {
            if piece.len() > MAX_TEXT {
                return Err(Unreadable::TextTooLong);
            }
            element.children.push(Node::Text(piece.to_owned()));
        }
        Ok(())
    }

    /// A name as it stands to its namespace and its local part. A prefix that
    /// was never declared means what everybody means by it; one that nobody
    /// knows leaves the element without a namespace, and it is found by its
    /// name all the same.
    fn resolve(&mut self, name: &str, is_element: bool) -> (Arc<str>, Arc<str>) {
        let (prefix, local) = name.split_once(':').unwrap_or(("", name));
        let space = if prefix.is_empty() && !is_element {
            // An attribute without a prefix belongs to its element.
            None
        } else {
            self.meaning(prefix)
        };
        let space = match space {
            Some(space) => space,
            None => self.word(ns::usually(prefix).unwrap_or("")),
        };
        (space, self.word(local))
    }

    fn meaning(&self, prefix: &str) -> Option<Arc<str>> {
        let meanings = self.prefixes.get(prefix)?;
        meanings.last().map(|(_, space)| space.clone())
    }

    /// Notes the prefix of a value like `tt:CellMotionEngine`, so that the
    /// value still means the same when the element is written again.
    fn lean(&self, element: &mut Element, value: &str) {
        let Some((prefix, rest)) = value.trim().split_once(':') else {
            return;
        };
        if prefix.len() > 64
            || !is_name(prefix)
            || !rest.starts_with(|c: char| c.is_alphabetic() || c == '_')
        {
            return;
        }
        let Some((prefix, meanings)) = self.prefixes.get_key_value(prefix) else {
            return;
        };
        let Some((_, space)) = meanings.last() else {
            return;
        };
        if !element.leans_on.iter().any(|(p, _)| Arc::ptr_eq(p, prefix)) {
            element.leans_on.push((prefix.clone(), space.clone()));
        }
    }
}

/// Whether this can be the name of something, prefix and all. The parser cuts
/// at spaces and takes whatever lies between them, and what is read here is
/// written again when a setting goes back to its device.
fn is_name(name: &str) -> bool {
    let is_part = |part: &str| {
        part.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && part
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    };
    match name.split_once(':') {
        Some((prefix, local)) => is_part(prefix) && is_part(local),
        None => is_part(name),
    }
}

/// Text between two marks: line ends as XML has them, and nothing in it that
/// could not be written again.
fn plain_text(raw: &str) -> String {
    clean(&raw.replace("\r\n", "\n").replace('\r', "\n"))
}

/// An attribute's value: every reference resolved, line ends made spaces.
fn plain_value(raw: &str) -> Result<String, Unreadable> {
    if raw.len() > MAX_TEXT {
        return Err(Unreadable::TextTooLong);
    }
    let mut value = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        value.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        // A reference is short. Without this bound a value of 64 KB that is
        // one `&` after the other would be searched to its end for each.
        let end = rest.as_bytes().iter().take(12).position(|b| *b == b';');
        match end {
            Some(end) if rest.is_char_boundary(end) => {
                value.push_str(&reference(&rest[..end]));
                rest = &rest[end + 1..];
            }
            _ => value.push('&'),
        }
    }
    value.push_str(rest);
    Ok(clean(&value.replace(['\t', '\n', '\r'], " ")))
}

/// What `&name;` stands for. Only the five names of XML itself and numbered
/// characters mean anything; every other name is what the device wrote, never
/// something looked up.
fn reference(name: &str) -> String {
    let sign = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let Some(number) = name.strip_prefix('#') else {
                return format!("&{name};");
            };
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            };
            code.and_then(char::from_u32)
                .filter(|sign| is_xml(*sign))
                .unwrap_or('\u{fffd}')
        }
    };
    sign.to_string()
}

/// Signs that XML cannot carry become the mark for "a sign was here".
fn clean(text: &str) -> String {
    if fits(text) {
        text.to_owned()
    } else {
        text.chars()
            .map(|c| if is_xml(c) { c } else { '\u{fffd}' })
            .collect()
    }
}

pub(crate) fn cut(text: &str, signs: usize) -> String {
    match text.char_indices().nth(signs) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}
