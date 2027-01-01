//! A tree to bytes: one line, the same bytes every time for the same tree,
//! every value escaped.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Timelike, Utc};

use super::{Element, Node};
use crate::clock::moved_by;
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
        scope: Scope::default(),
        made_up: 0,
        fill,
    };
    let mut spaces = Vec::new();
    collect(element, &mut HashSet::new(), &mut spaces);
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
                let at = moved_by(now, off_ms);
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
fn collect<'e>(
    element: &'e Element,
    seen: &mut HashSet<&'e Arc<str>>,
    spaces: &mut Vec<&'e Arc<str>>,
) {
    let mut note = |space: &'e Arc<str>| {
        if !space.is_empty() && seen.insert(space) {
            spaces.push(space);
        }
    };
    note(&element.space);
    for attribute in &element.attributes {
        note(&attribute.space);
    }
    for child in element.elements() {
        collect(child, seen, spaces);
    }
}

/// The declarations in effect, to be looked up by both of their sides.
///
/// Not one list to be searched: what is written here was read from a device,
/// and one that declares ten thousand namespaces and uses them in every
/// element would keep a plain search busy for an hour.
#[derive(Default)]
struct Scope {
    /// Every declaration, the innermost last.
    all: Vec<(Arc<str>, Arc<str>)>,
    /// What each prefix means, the innermost last, by its place in `all`.
    meanings: HashMap<Arc<str>, Vec<usize>>,
    /// The prefixes that mean a namespace right now, by their places: one that
    /// was given another meaning further in is not among them.
    prefixes: HashMap<Arc<str>, BTreeSet<usize>>,
}

impl Scope {
    fn declare(&mut self, prefix: Arc<str>, space: Arc<str>) {
        let place = self.all.len();
        let meanings = self.meanings.entry(prefix.clone()).or_default();
        if let Some(hidden) = meanings.last()
            && let Some(prefixes) = self.prefixes.get_mut(&self.all[*hidden].1)
        {
            prefixes.remove(hidden);
        }
        meanings.push(place);
        let prefixes = self.prefixes.entry(space.clone()).or_default();
        prefixes.insert(place);
        self.all.push((prefix, space));
    }

    /// Forgets all but the first `len` declarations.
    fn truncate(&mut self, len: usize) {
        while self.all.len() > len
            && let Some((prefix, space)) = self.all.pop()
        {
            if let Some(prefixes) = self.prefixes.get_mut(&space) {
                prefixes.remove(&self.all.len());
            }
            let meanings = self.meanings.entry(prefix).or_default();
            meanings.pop();
            if let Some(seen_again) = meanings.last() {
                let space = self.all[*seen_again].1.clone();
                self.prefixes.entry(space).or_default().insert(*seen_again);
            }
        }
    }

    fn meaning(&self, prefix: &str) -> Option<&str> {
        let place = self.meanings.get(prefix)?.last()?;
        Some(&self.all[*place].1)
    }

    /// The innermost prefix that means `space` here.
    fn prefix_of(&self, space: &str) -> Option<&str> {
        let place = self.prefixes.get(space)?.last()?;
        Some(&self.all[*place].0)
    }
}

struct Writer<'f> {
    out: String,
    scope: Scope,
    made_up: usize,
    fill: &'f dyn Fn(&Late) -> String,
}

impl Writer<'_> {
    fn element(&mut self, element: &Element, declare: &[&Arc<str>]) {
        let before = self.scope.all.len();

        // First the prefixes a value leans on, because those are not ours to
        // choose; then whatever names still lack one.
        for (prefix, space) in &element.leans_on {
            if self.scope.meaning(prefix) != Some(&**space) {
                self.scope.declare(prefix.clone(), space.clone());
            }
        }
        let own =
            std::iter::once(&element.space).chain(element.attributes.iter().map(|a| &a.space));
        for space in declare.iter().copied().chain(own) {
            if !space.is_empty() && self.scope.prefix_of(space).is_none() {
                let prefix = self.new_prefix(space);
                self.scope.declare(prefix.into(), space.clone());
            }
        }

        let name = self.named(&element.space, &element.local);
        self.out.push('<');
        self.out.push_str(&name);
        for (prefix, space) in &self.scope.all[before..] {
            attribute(&mut self.out, &format!("xmlns:{prefix}"), space);
        }
        for one in &element.attributes {
            let name = self.named(&one.space, &one.local);
            attribute(&mut self.out, &name, &one.value);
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

    fn named(&self, space: &str, local: &str) -> String {
        match self.scope.prefix_of(space) {
            Some(prefix) if !space.is_empty() => format!("{prefix}:{local}"),
            _ => local.to_owned(),
        }
    }

    fn new_prefix(&mut self, space: &str) -> String {
        if let Some(prefix) = ns::prefix(space)
            && self.scope.meaning(prefix).is_none()
        {
            return prefix.to_owned();
        }
        loop {
            self.made_up += 1;
            let prefix = format!("n{}", self.made_up);
            if self.scope.meaning(&prefix).is_none() {
                return prefix;
            }
        }
    }
}

fn attribute(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    out.push_str(&escape_attribute(value));
    out.push('"');
}

pub(crate) fn escape_text(text: &str) -> String {
    escape(text, false)
}

fn escape_attribute(text: &str) -> String {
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
