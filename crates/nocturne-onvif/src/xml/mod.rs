//! A small tree of XML: what a device answered, and what we are about to ask.
//!
//! Reading is strict about danger and lenient about dirt. A document type is
//! refused, nothing is ever expanded or fetched, and the four limits below
//! hold whatever the bytes say. Everything a real device was seen doing wrong
//! that leaves the meaning clear is read all the same: bytes that are not
//! UTF-8, a bare `&`, a prefix nobody declared, an attribute given twice,
//! rubbish before the first `<` and after the last `>`.
//!
//! An [`Element`] keeps everything it was read with, including what this crate
//! does not know, so that an object can go back whole with one field changed.

mod read;
mod write;

use std::fmt;
use std::sync::Arc;

pub(crate) use read::cut;
pub use read::{Unreadable, read};
pub(crate) use write::{Late, at_moment, escape_text, write_with};
pub use write::{fits, write};

use crate::ns;

/// The longest answer that is read: 4 MiB. A recorder of 256 channels lists
/// its profiles in a little over 3 MB; nothing honest is longer.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
/// The deepest an answer may be nested. The deepest honest one we know (the
/// layout of a motion grid inside a list of profiles) has 12 levels; a parser
/// that calls itself for each level must not be led further than this.
pub const MAX_DEPTH: usize = 32;
/// How many elements an answer may have: an element costs far more memory than
/// the four bytes `<a/>` that make one, so the length alone is no limit. 256
/// channels with three profiles each make about 85,000.
pub const MAX_ELEMENTS: usize = 200_000;
/// The longest single text or attribute value. The longest honest ones are
/// lists of scopes and a grid of motion cells, a few kilobytes.
pub const MAX_TEXT: usize = 64 * 1024;
/// How many attributes one element may have. Devices declare every namespace
/// they know on the outermost element: about sixty.
pub const MAX_ATTRIBUTES: usize = 512;

/// One element with everything it was read with.
#[derive(Clone, PartialEq)]
pub struct Element {
    space: Arc<str>,
    local: Arc<str>,
    attributes: Vec<Attribute>,
    children: Vec<Node>,
    /// Prefixes a *value* in here leans on (`Type="tt:CellMotionEngine"`).
    /// Names carry their namespace themselves; values cannot, so the writer
    /// has to declare these prefixes with the same meaning again.
    leans_on: Vec<(Arc<str>, Arc<str>)>,
}

#[derive(Clone, PartialEq)]
struct Attribute {
    space: Arc<str>,
    local: Arc<str>,
    value: String,
}

#[derive(Clone, PartialEq)]
enum Node {
    Element(Element),
    Text(String),
    /// Something that is put in when the bytes are made and not before.
    Late(Late),
}

impl Element {
    pub fn new(space: &str, local: &str) -> Element {
        Element {
            space: space.into(),
            local: local.into(),
            attributes: Vec::new(),
            children: Vec::new(),
            leans_on: Vec::new(),
        }
    }

    /// The namespace this element's name belongs to; empty when it has none.
    pub fn space(&self) -> &str {
        &self.space
    }

    /// The name without its prefix.
    pub fn name(&self) -> &str {
        &self.local
    }

    /// The same content under another name: an entry of a list goes back as
    /// the one object a request takes.
    pub(crate) fn renamed(mut self, space: &str, local: &str) -> Element {
        self.space = space.into();
        self.local = local.into();
        self
    }

    // ------------------------------------------------------------ building

    pub(crate) fn with(mut self, child: Element) -> Element {
        self.children.push(Node::Element(child));
        self
    }

    pub(crate) fn with_all(mut self, children: impl IntoIterator<Item = Element>) -> Element {
        self.children
            .extend(children.into_iter().map(Node::Element));
        self
    }

    pub(crate) fn with_text(mut self, text: impl Into<String>) -> Element {
        self.set_text(text);
        self
    }

    pub(crate) fn with_late(mut self, late: Late) -> Element {
        self.children = vec![Node::Late(late)];
        self
    }

    pub(crate) fn with_attribute(self, local: &str, value: impl Into<String>) -> Element {
        self.with_attribute_in("", local, value)
    }

    pub(crate) fn with_attribute_in(
        mut self,
        space: &str,
        local: &str,
        value: impl Into<String>,
    ) -> Element {
        self.attributes.push(Attribute {
            space: space.into(),
            local: local.into(),
            value: value.into(),
        });
        self
    }

    /// Keeps `prefix` meaning `space` inside this element, for a value that
    /// uses it.
    pub(crate) fn leaning_on(mut self, prefix: &str, space: &str) -> Element {
        self.leans_on.push((prefix.into(), space.into()));
        self
    }

    pub(crate) fn push(&mut self, child: Element) {
        self.children.push(Node::Element(child));
    }

    /// Puts `child` where the standard's order wants it: before the first
    /// child whose name is among `after`, else at the end. A device reads a
    /// sequence, not a set.
    pub(crate) fn insert_before(&mut self, after: &[&str], child: Element) {
        let place = self
            .children
            .iter()
            .position(|node| match node {
                Node::Element(element) => after.contains(&&*element.local),
                _ => false,
            })
            .unwrap_or(self.children.len());
        self.children.insert(place, Node::Element(child));
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.children.retain(|node| match node {
            Node::Element(element) => &*element.local != name,
            _ => true,
        });
    }

    pub(crate) fn set_text(&mut self, text: impl Into<String>) {
        self.children = vec![Node::Text(text.into())];
    }

    pub(crate) fn set_attribute(&mut self, local: &str, value: impl Into<String>) {
        let value = value.into();
        match self.attributes.iter_mut().find(|a| &*a.local == local) {
            Some(attribute) => attribute.value = value,
            None => self.attributes.push(Attribute {
                space: "".into(),
                local: local.into(),
                value,
            }),
        }
    }

    pub(crate) fn remove_attribute(&mut self, local: &str) {
        self.attributes.retain(|a| &*a.local != local);
    }

    // ------------------------------------------------------------- looking

    /// The child elements, in the device's order.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            _ => None,
        })
    }

    pub(crate) fn elements_mut(&mut self) -> impl Iterator<Item = &mut Element> {
        self.children.iter_mut().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            _ => None,
        })
    }

    /// The child of this name, whatever its prefix and namespace. Where a
    /// maker's own element has the same name as the standard's, the standard's
    /// is meant.
    pub fn child(&self, name: &str) -> Option<&Element> {
        let mut other = None;
        for element in self.elements().filter(|e| &*e.local == name) {
            if ns::is_the_standards(&element.space) {
                return Some(element);
            }
            other = other.or(Some(element));
        }
        other
    }

    pub(crate) fn child_mut(&mut self, name: &str) -> Option<&mut Element> {
        let standard = self
            .elements()
            .any(|e| &*e.local == name && ns::is_the_standards(&e.space));
        self.elements_mut()
            .find(|e| &*e.local == name && (!standard || ns::is_the_standards(&e.space)))
    }

    /// Every child of this name.
    pub fn each<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> {
        self.elements().filter(move |e| &*e.local == name)
    }

    /// A descendant by its names, `Extension/Rotate/Mode`.
    pub fn at(&self, path: &str) -> Option<&Element> {
        path.split('/')
            .try_fold(self, |element, name| element.child(name))
    }

    pub(crate) fn at_mut(&mut self, path: &str) -> Option<&mut Element> {
        path.split('/')
            .try_fold(self, |element, name| element.child_mut(name))
    }

    /// The first descendant of this name, looked for level by level: for the
    /// answers of devices that wrap the standard's element in one of their own.
    pub fn find(&self, name: &str) -> Option<&Element> {
        let mut level: Vec<&Element> = vec![self];
        while !level.is_empty() {
            if let Some(found) = level.iter().find_map(|element| element.child(name)) {
                return Some(found);
            }
            level = level
                .iter()
                .flat_map(|element| element.elements())
                .collect();
        }
        None
    }

    /// Its own text without the space around it.
    pub fn text(&self) -> &str {
        self.children
            .iter()
            .find_map(|node| match node {
                Node::Text(text) => Some(text.trim()),
                _ => None,
            })
            .unwrap_or("")
    }

    /// What a descendant says, if it is there and says anything.
    pub fn said(&self, path: &str) -> Option<&str> {
        self.at(path).map(Element::text).filter(|t| !t.is_empty())
    }

    /// An attribute by its name, without the space around the value.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|a| &*a.local == name)
            .map(|a| a.value.trim())
    }

    /// Every attribute with its name, in the device's order.
    pub fn attributes(&self) -> impl Iterator<Item = (&str, &str)> {
        self.attributes
            .iter()
            .map(|a| (&*a.local, a.value.as_str()))
    }

    /// `true` when there is neither text nor a child in it.
    pub fn is_bare(&self) -> bool {
        self.children.is_empty()
    }
}

/// The bytes it would be written with: what a log or a failed test should
/// show, and no secret, because a secret is never in the tree.
impl fmt::Debug for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&write(self))
    }
}
