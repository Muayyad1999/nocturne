//! A tree to bytes: one line, the same bytes every time for the same tree,
//! every value escaped.

use std::sync::Arc;

use chrono::{DateTime, Datelike, TimeDelta, Timelike, Utc};

use super::{Element, Node};
use crate::ns;

/// What is put into a request only when its bytes are made.
///
/// A plan is shown, approved and compared hours before it is sent. A password
/// must not lie in it all that time, and a clock cannot.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Late {
    /// The secret of this name, which only the caller can fetch.
    Secret {
        name: Arc<str>,
        /// The most signs the device takes, where it says so.
        at_most: Option<u32>,
    },
    /// The moment of sending, moved by this many milliseconds: 0 for our own
    /// time, a camera's own error where its clock is to go on as it was.
    Clock { off_ms: i64 },
}

impl Late {
    /// What stands in its place where a person reads the request.
    pub(crate) fn shown(&self) -> String {
        match self {
            Late::Secret { name, .. } => format!("{{secret:{name}}}"),
            Late::Clock { off_ms: 0 } => "{clock}".to_owned(),
            Late::Clock { .. } => "{its own clock}".to_owned(),
        }
    }
}

/// `true` when every sign of `text` can stand in XML. A control character
/// cannot, not even escaped.
pub fn fits(text: &str) -> bool {
    text.chars().all(is_xml)
}

pub(super) fn is_xml(sign: char) -> bool {
    matches!(sign, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

/// The element as one line of XML that stands alone: every namespace used in
/// it is declared on it.
pub fn write(element: &Element) -> String {
    write_with(element, &|late| escape_text(&late.shown()))
}

/// The same with what comes late put in. `fill` gives ready XML for each.
pub(crate) fn write_with(element: &Element, fill: &dyn Fn(&Late) -> String) -> String {
    let mut writer = Writer {
        out: String::with_capacity(1024),
        scope: Vec::new(),
        made_up: 0,
        fill,
    };
    let mut spaces = Vec::new();
    collect(element, &mut spaces);
    writer.element(element, &spaces);
    writer.out
}

/// The tree with the moment of sending in the places kept for it: time before
/// date, as the standard has them.
pub(crate) fn at_moment(element: &Element, now: DateTime<Utc>) -> Element {
    let mut whole = element.clone();
    settle(&mut whole, now);
    whole
}

fn settle(element: &mut Element, now: DateTime<Utc>) {
    let mut children = Vec::with_capacity(element.children.len());
    for node in element.children.drain(..) {
        match node {
            Node::Late(Late::Clock { off_ms }) => {
                let at = now
                    .checked_add_signed(TimeDelta::milliseconds(off_ms))
                    .unwrap_or(now);
                let part = |name: &str, parts: [(&str, i64); 3]| {
                    Node::Element(Element::new(ns::TT, name).with_all(
                        parts.map(|(name, n)| Element::new(ns::TT, name).with_text(n.to_string())),
                    ))
                };
                children.push(part(
                    "Time",
                    [
                        ("Hour", at.hour().into()),
                        ("Minute", at.minute().into()),
                        ("Second", at.second().into()),
                    ],
                ));
                children.push(part(
                    "Date",
                    [
                        ("Year", at.year().into()),
                        ("Month", at.month().into()),
                        ("Day", at.day().into()),
                    ],
                ));
            }
            Node::Element(mut child) => {
                settle(&mut child, now);
                children.push(Node::Element(child));
            }
            other => children.push(other),
        }
    }
    element.children = children;
}

/// Every namespace a name in this tree belongs to, in order of appearance.
fn collect<'e>(element: &'e Element, spaces: &mut Vec<&'e Arc<str>>) {
    let mut note = |space: &'e Arc<str>| {
        if !space.is_empty() && !spaces.contains(&space) {
            spaces.push(space);
        }
    };
    note(&element.space);
    for attribute in &element.attributes {
        note(&attribute.space);
    }
    for child in element.elements() {
        collect(child, spaces);
    }
}

struct Writer<'f> {
    out: String,
    /// The declarations in effect, the innermost last.
    scope: Vec<(String, String)>,
    made_up: usize,
    fill: &'f dyn Fn(&Late) -> String,
}

impl Writer<'_> {
    fn element(&mut self, element: &Element, declare: &[&Arc<str>]) {
        let before = self.scope.len();
        let mut declared: Vec<(String, String)> = Vec::new();

        // First the prefixes a value leans on, because those are not ours to
        // choose; then whatever names still lack one.
        for (prefix, space) in &element.leans_on {
            if self.meaning(prefix) != Some(&**space) {
                self.scope.push((prefix.to_string(), space.to_string()));
                declared.push((prefix.to_string(), space.to_string()));
            }
        }
        let own =
            std::iter::once(&element.space).chain(element.attributes.iter().map(|a| &a.space));
        for space in declare.iter().copied().chain(own) {
            if !space.is_empty() && self.prefix_of(space).is_none() {
                let prefix = self.new_prefix(space);
                self.scope.push((prefix.clone(), space.to_string()));
                declared.push((prefix, space.to_string()));
            }
        }

        let name = self.named(&element.space, &element.local);
        self.out.push('<');
        self.out.push_str(&name);
        for (prefix, space) in &declared {
            self.attribute(&format!("xmlns:{prefix}"), space);
        }
        for attribute in &element.attributes {
            let name = self.named(&attribute.space, &attribute.local);
            self.attribute(&name, &attribute.value);
        }
        if element.children.is_empty() {
            self.out.push_str("/>");
        } else {
            self.out.push('>');
            for child in &element.children {
                match child {
                    Node::Element(child) => self.element(child, &[]),
                    Node::Text(text) => self.out.push_str(&escape_text(text)),
                    Node::Late(late) => self.out.push_str(&(self.fill)(late)),
                }
            }
            self.out.push_str("</");
            self.out.push_str(&name);
            self.out.push('>');
        }
        self.scope.truncate(before);
    }

    fn attribute(&mut self, name: &str, value: &str) {
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push_str("=\"");
        self.out.push_str(&escape_attribute(value));
        self.out.push('"');
    }

    fn named(&self, space: &str, local: &str) -> String {
        match self.prefix_of(space) {
            Some(prefix) if !space.is_empty() => format!("{prefix}:{local}"),
            _ => local.to_owned(),
        }
    }

    fn meaning(&self, prefix: &str) -> Option<&str> {
        self.scope
            .iter()
            .rev()
            .find(|(known, _)| known == prefix)
            .map(|(_, space)| space.as_str())
    }

    /// The prefix that means `space` here and has not been given another
    /// meaning further in.
    fn prefix_of(&self, space: &str) -> Option<&str> {
        self.scope
            .iter()
            .rev()
            .find(|(prefix, known)| known == space && self.meaning(prefix) == Some(space))
            .map(|(prefix, _)| prefix.as_str())
    }

    fn new_prefix(&mut self, space: &str) -> String {
        if let Some(prefix) = ns::prefix(space)
            && self.meaning(prefix).is_none()
        {
            return prefix.to_owned();
        }
        loop {
            self.made_up += 1;
            let prefix = format!("n{}", self.made_up);
            if self.meaning(&prefix).is_none() {
                return prefix;
            }
        }
    }
}

pub(crate) fn escape_text(text: &str) -> String {
    escape(text, false)
}

pub(crate) fn escape_attribute(text: &str) -> String {
    escape(text, true)
}

fn escape(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            // Not needed but in "]]>", and some devices' readers trip over it.
            '>' => out.push_str("&gt;"),
            // A reader makes a line feed of a plain one.
            '\r' => out.push_str("&#13;"),
            '"' if attribute => out.push_str("&quot;"),
            // A reader makes a space of a plain one in an attribute.
            '\t' if attribute => out.push_str("&#9;"),
            '\n' if attribute => out.push_str("&#10;"),
            sign if is_xml(sign) => out.push(sign),
            _ => out.push('\u{fffd}'),
        }
    }
    out
}
