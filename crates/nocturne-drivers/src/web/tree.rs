//! An answer as a tree, whichever of the three languages it came in, and the
//! paths by which a device type's file names a place in it.
//!
//! An answer is foreign data: every reader here has its limits, and what is
//! over one of them is an answer that cannot be used, never a slow program.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use indexmap::IndexMap;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::de::{DeserializeSeed, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Number, Value};

/// One answer. The largest thing a device says is its whole settings copy,
/// about 740 kB on the makes that were described.
pub const MAX_ANSWER: usize = 4 * 1024 * 1024;
/// How deep anything in an answer may lie. The deepest documented one has nine
/// levels; a parser that goes down without an end runs out of stack.
pub const MAX_LEVELS: usize = 32;
/// Lines, fields or elements of one answer: what bounds the memory, because a
/// field takes a hundred times the room of the two bytes that name it.
pub const MAX_FIELDS: usize = 200_000;
/// One text inside an XML answer.
pub const MAX_XML_TEXT: usize = 64 * 1024;

/// Why an answer cannot be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    #[error("the answer is larger than {} MiB", MAX_ANSWER / 1024 / 1024)]
    TooLarge,
    #[error("the answer lies deeper than {MAX_LEVELS} levels")]
    TooDeep,
    #[error("the answer has more than {MAX_FIELDS} fields")]
    TooMany,
    #[error("a text in the answer is longer than {} KiB", MAX_XML_TEXT / 1024)]
    TextTooLong,
    #[error("the answer defines entities of its own, which is refused")]
    OwnEntities,
    #[error("the answer is not {0}")]
    Not(&'static str),
    #[error("it answered with a page for people")]
    Page,
}

/// A place in an answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub what: What,
    /// What an XML element says beside its name.
    pub beside: Vec<(String, String)>,
    /// Where its text stands in the answer, for an answer that goes back whole
    /// with one field changed: everything else goes back byte for byte.
    span: Option<Span>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    One(Value),
    Fields(IndexMap<String, Node>),
    /// By number, because `name[4000000000]=x` is one entry and no reason to
    /// make four thousand million of them.
    List(BTreeMap<u32, Node>),
}

impl Default for What {
    fn default() -> What {
        What::Fields(IndexMap::new())
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Span {
    Text(Range<usize>),
    /// `<name/>`, which has no inside yet.
    Closed(Range<usize>, String),
}

impl Node {
    pub fn one(value: Value) -> Node {
        Node {
            what: What::One(value),
            ..Node::default()
        }
    }

    /// The text or number that stands here; nothing for a list or for fields.
    pub fn value(&self) -> Option<&Value> {
        match &self.what {
            What::One(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_json(&self) -> Value {
        match &self.what {
            What::One(value) => value.clone(),
            What::Fields(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(name, node)| (name.clone(), node.as_json()))
                    .collect(),
            ),
            What::List(list) => Value::Array(list.values().map(Node::as_json).collect()),
        }
    }
}

/// How a number or a text of an answer is written, for comparing it with what
/// a file says of it: `1`, `true`, `Connected`.
pub fn said(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_string()),
        Value::Number(number) => Some(plain(number)),
        Value::Bool(yes) => Some(yes.to_string()),
        _ => None,
    }
}

/// `1.0` and `1` are one number.
fn plain(number: &Number) -> String {
    match number.as_f64() {
        Some(float) if !number.is_i64() && !number.is_u64() && float.fract() == 0.0 => {
            format!("{float:.0}")
        }
        _ => number.to_string(),
    }
}

/// A step of a path: a name and the numbers behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Step {
    name: String,
    at: Vec<At>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    One(u32),
    Each,
}

/// A place in an answer: `Network.eth0.IPAddress`, `list[0].Name`, `list[*]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    steps: Vec<Step>,
}

impl fmt::Display for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (n, step) in self.steps.iter().enumerate() {
            if n > 0 {
                f.write_str(".")?;
            }
            f.write_str(&step.name)?;
            for at in &step.at {
                match at {
                    At::One(number) => write!(f, "[{number}]")?,
                    At::Each => f.write_str("[*]")?,
                }
            }
        }
        Ok(())
    }
}

impl Path {
    pub fn read(text: &str) -> Result<Path, String> {
        let mut steps = Vec::new();
        for part in text.split('.') {
            let (name, mut rest) = part.split_at(part.find('[').unwrap_or(part.len()));
            if name.is_empty() || name.contains([']', '{', '}']) {
                return Err(format!("`{text}` is no path in an answer"));
            }
            let mut at = Vec::new();
            while !rest.is_empty() {
                let inside = rest
                    .strip_prefix('[')
                    .and_then(|rest| rest.split_once(']'))
                    .ok_or_else(|| format!("`{text}` is no path in an answer"))?;
                at.push(match inside.0 {
                    "*" => At::Each,
                    number => At::One(
                        number
                            .parse()
                            .map_err(|_| format!("`{number}` in `{text}` is no number"))?,
                    ),
                });
                rest = inside.1;
            }
            steps.push(Step {
                name: name.to_string(),
                at,
            });
        }
        if steps.len() > MAX_LEVELS {
            return Err(format!("`{text}` is deeper than any answer"));
        }
        Ok(Path { steps })
    }

    /// Whether it names several places, one for each entry of a list.
    pub fn is_many(&self) -> bool {
        self.stars() > 0
    }

    pub fn stars(&self) -> usize {
        self.steps
            .iter()
            .flat_map(|step| &step.at)
            .filter(|at| **at == At::Each)
            .count()
    }

    /// The names on the way, each with its number: what the secret patterns of
    /// a file are held against.
    pub fn names(&self) -> impl Iterator<Item = String> + '_ {
        self.steps.iter().flat_map(|step| {
            let mut names = vec![step.name.clone()];
            if let Some(At::One(number)) = step.at.last() {
                names.push(format!("{}[{number}]", step.name));
            } else if step.at.last() == Some(&At::Each) {
                names.push(format!("{}[0]", step.name));
            }
            names
        })
    }

    /// The same place seen from further up.
    pub fn under(&self, base: &Path) -> Path {
        let mut steps = base.steps.clone();
        steps.extend(self.steps.iter().cloned());
        Path { steps }
    }

    /// This path with one more number behind it.
    pub fn at_number(&self, number: u32) -> Path {
        let mut path = self.clone();
        if let Some(last) = path.steps.last_mut() {
            last.at.push(At::One(number));
        }
        path
    }

    /// The rest of a path whose first step is this name.
    pub fn after(&self, name: &str) -> Option<Path> {
        let (first, rest) = self.steps.split_first()?;
        (first.name == name && first.at.is_empty() && !rest.is_empty()).then(|| Path {
            steps: rest.to_vec(),
        })
    }

    /// The list itself, for a path that ends in `[*]`.
    pub fn whole_list(&self) -> Option<Path> {
        let mut path = self.clone();
        let last = path.steps.last_mut()?;
        (last.at.pop() == Some(At::Each)).then_some(path)
    }

    /// What holds the last name.
    pub fn parent(&self) -> Option<Path> {
        let mut path = self.clone();
        path.steps.pop();
        (!path.steps.is_empty()).then_some(path)
    }

    /// This path with the number at its first `[*]`.
    pub fn with_number(&self, number: u32) -> Path {
        let mut path = self.clone();
        for step in &mut path.steps {
            for at in &mut step.at {
                if *at == At::Each {
                    *at = At::One(number);
                    return path;
                }
            }
        }
        path
    }
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        match &self.what {
            What::Fields(fields) => fields.get(name),
            _ => None,
        }
    }

    /// The one place a path names, or nothing. An XML list with a single entry
    /// looks like no list at all, so there `[0]` is the thing itself.
    pub fn find(&self, path: &Path) -> Option<&Node> {
        let mut here = self;
        for step in &path.steps {
            here = here.child(&step.name)?;
            for at in &step.at {
                let At::One(number) = at else {
                    return None;
                };
                here = match &here.what {
                    What::List(list) => list.get(number)?,
                    _ if *number == 0 && here.span_or_beside() => here,
                    _ => return None,
                };
            }
            // `a.b` where several `b` came: the first. Only XML can say that.
            if step.at.is_empty()
                && here.beside_marks_repeat()
                && let What::List(list) = &here.what
            {
                here = list.values().next()?;
            }
        }
        Some(here)
    }

    /// Made from XML, where a list of one cannot be told from no list.
    fn span_or_beside(&self) -> bool {
        self.beside.iter().any(|(name, _)| name == XML)
    }

    fn beside_marks_repeat(&self) -> bool {
        self.span_or_beside()
    }

    /// What an element says beside its name (`opt` of
    /// `<videoCodecType opt="H.264,H.265">`), or the text of a place.
    pub fn text_at(&self, path: &Path) -> Option<Value> {
        if let Some(node) = self.find(path) {
            return node.value().cloned();
        }
        let (last, above) = path.steps.split_last()?;
        if !last.at.is_empty() {
            return None;
        }
        let holder = if above.is_empty() {
            self
        } else {
            self.find(&Path {
                steps: above.to_vec(),
            })?
        };
        holder
            .beside
            .iter()
            .find(|(name, _)| *name == last.name && name != XML)
            .map(|(_, text)| Value::String(text.clone()))
    }

    /// Every place a path names, with the number of its row. `[*]` is each
    /// entry of the list of that name; where there is no such list, each field
    /// whose name is that name with a number behind it, which is how one make
    /// writes the cameras of a recorder (`…INFO_0`, `…INFO_1`).
    pub fn each(&self, path: &Path) -> Vec<(u32, &Node)> {
        let mut here: Vec<(u32, &Node)> = vec![(0, self)];
        for step in &path.steps {
            let mut next = Vec::new();
            for (row, node) in here {
                let found = node.child(&step.name);
                let Some((first, rest)) = step.at.split_first() else {
                    if let Some(found) = found {
                        next.push((row, found));
                    }
                    continue;
                };
                match (first, found) {
                    (At::Each, None) => next.extend(node.numbered(&step.name)),
                    (at, Some(found)) => next.extend(found.entries(row, *at)),
                    (At::One(_), None) => {}
                }
                for at in rest {
                    next = next
                        .into_iter()
                        .flat_map(|(row, node)| node.entries(row, *at))
                        .collect();
                }
            }
            here = next;
        }
        here
    }

    fn entries(&self, row: u32, at: At) -> Vec<(u32, &Node)> {
        match (&self.what, at) {
            (What::List(list), At::Each) => {
                list.iter().map(|(number, node)| (*number, node)).collect()
            }
            (What::List(list), At::One(number)) => list
                .get(&number)
                .map(|node| (row, node))
                .into_iter()
                .collect(),
            (_, At::Each | At::One(0)) if self.span_or_beside() => vec![(0, self)],
            _ => Vec::new(),
        }
    }

    fn numbered(&self, name: &str) -> Vec<(u32, &Node)> {
        let What::Fields(fields) = &self.what else {
            return Vec::new();
        };
        let mut found: Vec<(u32, &Node)> = fields
            .iter()
            .filter_map(|(field, node)| {
                let digits = field.strip_prefix(name)?;
                let plain = !digits.is_empty() && digits.bytes().all(|sign| sign.is_ascii_digit());
                plain
                    .then(|| digits.parse().ok())
                    .flatten()
                    .map(|n| (n, node))
            })
            .collect();
        found.sort_by_key(|(number, _)| *number);
        found
    }

    /// Puts a value where there is one already. `false`: the answer has no
    /// such place, and none is made.
    pub fn put(&mut self, path: &Path, value: Value) -> bool {
        let mut here = self;
        for step in &path.steps {
            let What::Fields(fields) = &mut here.what else {
                return false;
            };
            let Some(mut next) = fields.get_mut(&step.name) else {
                return false;
            };
            for at in &step.at {
                let At::One(number) = at else {
                    return false;
                };
                let xml = next.span_or_beside();
                let is_list = matches!(next.what, What::List(_));
                if !is_list {
                    if xml && *number == 0 {
                        continue;
                    }
                    return false;
                }
                let What::List(list) = &mut next.what else {
                    return false;
                };
                let Some(entry) = list.get_mut(number) else {
                    return false;
                };
                next = entry;
            }
            here = next;
        }
        match &mut here.what {
            What::One(old) => {
                *old = value;
                true
            }
            _ => false,
        }
    }

    /// Adds a field the file itself wants sent beside the others, where its
    /// holder is there.
    pub fn add(&mut self, path: &Path, value: Value) -> bool {
        if self.put(path, value.clone()) {
            return true;
        }
        let Some((last, above)) = path.steps.split_last() else {
            return false;
        };
        if !last.at.is_empty() {
            return false;
        }
        let holder = self.holder(above);
        match holder.map(|node| &mut node.what) {
            Some(What::Fields(fields)) => {
                fields.insert(last.name.clone(), Node::from_json(&value));
                true
            }
            _ => false,
        }
    }

    /// Adds an entry to a list, `name[3]`, where its holder is there. A make
    /// that answers in lines says nothing at all about an empty list.
    pub fn append(&mut self, path: &Path, value: Value) -> bool {
        let Some((last, above)) = path.steps.split_last() else {
            return false;
        };
        let [At::One(number)] = last.at[..] else {
            return false;
        };
        let holder = if above.is_empty() {
            Some(self)
        } else {
            self.holder(above)
        };
        let Some(What::Fields(fields)) = holder.map(|node| &mut node.what) else {
            return false;
        };
        let list = fields.entry(last.name.clone()).or_insert_with(|| Node {
            what: What::List(BTreeMap::new()),
            ..Node::default()
        });
        match &mut list.what {
            What::List(list) => {
                list.insert(number, Node::one(value));
                true
            }
            _ => false,
        }
    }

    fn holder(&mut self, steps: &[Step]) -> Option<&mut Node> {
        steps.iter().try_fold(self, |here, step| {
            let What::Fields(fields) = &mut here.what else {
                return None;
            };
            let mut next = fields.get_mut(&step.name)?;
            for at in &step.at {
                let (At::One(number), What::List(list)) = (at, &mut next.what) else {
                    return None;
                };
                next = list.get_mut(number)?;
            }
            Some(next)
        })
    }

    /// A value of ours as a part of an answer.
    pub fn from_json(value: &Value) -> Node {
        let what = match value {
            Value::Object(map) => What::Fields(
                map.iter()
                    .map(|(name, value)| (name.clone(), Node::from_json(value)))
                    .collect(),
            ),
            Value::Array(list) => What::List((0..).zip(list.iter().map(Node::from_json)).collect()),
            one => What::One(one.clone()),
        };
        Node {
            what,
            ..Node::default()
        }
    }

    /// The list at a path, to be written anew.
    pub fn list_mut(&mut self, path: &Path) -> Option<&mut BTreeMap<u32, Node>> {
        let here = self.holder(&path.steps)?;
        match &mut here.what {
            What::List(list) => Some(list),
            _ => None,
        }
    }

    /// Walks over every text and number, with the path to it.
    pub fn leaves(&self) -> Vec<(String, &Value)> {
        fn walk<'n>(node: &'n Node, at: String, into: &mut Vec<(String, &'n Value)>) {
            match &node.what {
                What::One(value) => into.push((at, value)),
                What::Fields(fields) => {
                    for (name, child) in fields {
                        let at = if at.is_empty() {
                            name.clone()
                        } else {
                            format!("{at}.{name}")
                        };
                        walk(child, at, into);
                    }
                }
                What::List(list) => {
                    for (number, child) in list {
                        walk(child, format!("{at}[{number}]"), into);
                    }
                }
            }
        }
        let mut into = Vec::new();
        walk(self, String::new(), &mut into);
        into
    }

    /// Takes out every field whose name `secret` knows, with all below it.
    pub fn without(&self, secret: &dyn Fn(&str) -> bool) -> Node {
        let what = match &self.what {
            What::One(value) => What::One(value.clone()),
            What::Fields(fields) => What::Fields(
                fields
                    .iter()
                    .filter(|(name, _)| !secret(name))
                    .map(|(name, node)| (name.clone(), (name, node)))
                    .filter_map(|(key, (name, node))| match &node.what {
                        What::List(list) => {
                            let kept: BTreeMap<u32, Node> = list
                                .iter()
                                .filter(|(number, _)| !secret(&format!("{name}[{number}]")))
                                .map(|(number, node)| (*number, node.without(secret)))
                                .collect();
                            (list.is_empty() || !kept.is_empty()).then(|| {
                                let node = Node {
                                    what: What::List(kept),
                                    beside: node.beside.clone(),
                                    span: None,
                                };
                                (key, node)
                            })
                        }
                        _ => Some((key, node.without(secret))),
                    })
                    .collect(),
            ),
            What::List(list) => What::List(
                list.iter()
                    .map(|(number, node)| (*number, node.without(secret)))
                    .collect(),
            ),
        };
        Node {
            what,
            beside: self
                .beside
                .iter()
                .filter(|(name, _)| !secret(name))
                .cloned()
                .collect(),
            span: None,
        }
    }
}

// ------------------------------------------------------------ `name=value`

/// Reads lines of `name=value`. A line without `=` says nothing; an answer
/// with no other kind is none of this language.
pub fn keys(text: &str, strip: &str) -> Result<Node, Unreadable> {
    if text.len() > MAX_ANSWER {
        return Err(Unreadable::TooLarge);
    }
    let mut root = Node::default();
    let mut fields = 0;
    let mut anything = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let Some((name, value)) = line.split_once('=') else {
            anything |= !line.trim().is_empty();
            continue;
        };
        let name = name.trim();
        let name = name.strip_prefix(strip).unwrap_or(name);
        insert(&mut root, name, value, &mut fields)?;
    }
    if fields == 0 && anything {
        return Err(Unreadable::Not("lines of `name=value`"));
    }
    Ok(root)
}

fn insert(root: &mut Node, name: &str, value: &str, fields: &mut usize) -> Result<(), Unreadable> {
    let mut here = root;
    let mut level = 0;
    for part in name.split('.') {
        let (word, numbers) = numbers(part);
        here = match &mut here.what {
            What::Fields(map) => {
                if !map.contains_key(word) {
                    *fields += 1;
                }
                map.entry(word.to_string()).or_insert_with(empty)
            }
            // `a=1` and then `a.b=2`: the first stands.
            _ => return Ok(()),
        };
        level += 1 + numbers.len();
        if level > MAX_LEVELS {
            return Err(Unreadable::TooDeep);
        }
        for number in numbers {
            if here.is_new() {
                here.what = What::List(BTreeMap::new());
            }
            let What::List(list) = &mut here.what else {
                return Ok(());
            };
            if !list.contains_key(&number) {
                *fields += 1;
            }
            here = list.entry(number).or_insert_with(empty);
        }
        if *fields > MAX_FIELDS {
            return Err(Unreadable::TooMany);
        }
    }
    if here.is_new() {
        here.what = What::One(Value::String(value.to_string()));
    }
    Ok(())
}

fn empty() -> Node {
    Node::default()
}

impl Node {
    fn is_new(&self) -> bool {
        matches!(&self.what, What::Fields(fields) if fields.is_empty())
    }
}

/// `TimeSection[0][3]` → the name and its numbers. What is not written like
/// that is a name with brackets in it.
fn numbers(part: &str) -> (&str, Vec<u32>) {
    let Some(open) = part.find('[') else {
        return (part, Vec::new());
    };
    let (name, mut rest) = part.split_at(open);
    let mut numbers = Vec::new();
    while !rest.is_empty() {
        let number = rest
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .and_then(|(number, rest)| Some((number.parse::<u32>().ok()?, rest)));
        let Some((number, after)) = number else {
            return (part, Vec::new());
        };
        numbers.push(number);
        rest = after;
    }
    if name.is_empty() {
        return (part, Vec::new());
    }
    (name, numbers)
}

// -------------------------------------------------------------------- JSON

/// Reads JSON into the tree, counting as it goes.
pub fn json(text: &[u8]) -> Result<Node, Unreadable> {
    if text.len() > MAX_ANSWER {
        return Err(Unreadable::TooLarge);
    }
    let fields = std::cell::Cell::new(0);
    let over = std::cell::Cell::new(None);
    let mut reader = serde_json::Deserializer::from_slice(text);
    let node = Counting {
        fields: &fields,
        over: &over,
        level: 0,
    }
    .deserialize(&mut reader)
    .and_then(|node| reader.end().map(|()| node));
    node.map_err(|_| over.take().unwrap_or(Unreadable::Not("JSON")))
}

#[derive(Clone, Copy)]
struct Counting<'c> {
    fields: &'c std::cell::Cell<usize>,
    over: &'c std::cell::Cell<Option<Unreadable>>,
    level: usize,
}

impl Counting<'_> {
    fn stop<E: serde::de::Error>(&self, why: Unreadable) -> E {
        let error = E::custom(&why);
        self.over.set(Some(why));
        error
    }

    fn below<E: serde::de::Error>(&self) -> Result<Self, E> {
        if self.level + 1 > MAX_LEVELS {
            return Err(self.stop(Unreadable::TooDeep));
        }
        Ok(Counting {
            level: self.level + 1,
            ..*self
        })
    }

    fn count<E: serde::de::Error>(&self) -> Result<(), E> {
        self.fields.set(self.fields.get() + 1);
        if self.fields.get() > MAX_FIELDS {
            return Err(self.stop(Unreadable::TooMany));
        }
        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Counting<'_> {
    type Value = Node;

    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<Node, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Counting<'_> {
    type Value = Node;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_bool<E>(self, yes: bool) -> Result<Node, E> {
        Ok(Node::one(Value::Bool(yes)))
    }

    fn visit_i64<E>(self, number: i64) -> Result<Node, E> {
        Ok(Node::one(number.into()))
    }

    fn visit_u64<E>(self, number: u64) -> Result<Node, E> {
        Ok(Node::one(number.into()))
    }

    fn visit_f64<E>(self, number: f64) -> Result<Node, E> {
        Ok(Node::one(number.into()))
    }

    fn visit_str<E>(self, text: &str) -> Result<Node, E> {
        Ok(Node::one(Value::String(text.to_string())))
    }

    fn visit_unit<E>(self) -> Result<Node, E> {
        Ok(Node::one(Value::Null))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Node, A::Error> {
        let below = self.below()?;
        let mut list = BTreeMap::new();
        while let Some(node) = from.next_element_seed(below)? {
            self.count()?;
            list.insert(list.len() as u32, node);
        }
        Ok(Node {
            what: What::List(list),
            ..Node::default()
        })
    }

    fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Node, A::Error> {
        let below = self.below()?;
        let mut fields = IndexMap::new();
        while let Some(name) = from.next_key::<String>()? {
            self.count()?;
            let node = from.next_value_seed(below)?;
            if fields.insert(name, node).is_some() {
                // Two values for one name: which of them it means is a guess,
                // and sending the object back would settle it for the device.
                return Err(A::Error::custom("one name twice"));
            }
        }
        Ok(Node {
            what: What::Fields(fields),
            ..Node::default()
        })
    }
}

// --------------------------------------------------------------------- XML

/// Marks a place that came from XML.
const XML: &str = "\0xml";

/// Reads XML into the tree by local names, and the name of the root beside it.
/// Its own entities and a document type are refused, not skipped.
pub fn xml(text: &str) -> Result<(String, Node), Unreadable> {
    struct Open {
        name: String,
        beside: Vec<(String, String)>,
        fields: IndexMap<String, Node>,
        text: String,
        from: usize,
    }
    const NOT: Unreadable = Unreadable::Not("XML");

    if text.len() > MAX_ANSWER {
        return Err(Unreadable::TooLarge);
    }
    let mut reader = Reader::from_str(text);
    let mut open: Vec<Open> = Vec::new();
    let mut root: Option<(String, Node)> = None;
    let mut elements = 0;

    fn start(tag: &BytesStart<'_>) -> Result<(String, Vec<(String, String)>), Unreadable> {
        let name = tag.local_name().as_ref().to_string();
        let mut beside = vec![(XML.to_string(), String::new())];
        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|_| NOT)?;
            if beside.len() > 64 {
                return Err(Unreadable::TooMany);
            }
            let text = quick_xml::escape::unescape(&attribute.value)
                .map_err(|_| Unreadable::OwnEntities)?;
            if text.len() > MAX_XML_TEXT {
                return Err(Unreadable::TextTooLong);
            }
            beside.push((
                attribute.key.local_name().as_ref().to_string(),
                text.into_owned(),
            ));
        }
        Ok((name, beside))
    }

    fn close(open: &mut [Open], root: &mut Option<(String, Node)>, name: String, node: Node) {
        let Some(parent) = open.last_mut() else {
            *root = Some((name, node));
            return;
        };
        match parent.fields.get_mut(&name) {
            None => {
                parent.fields.insert(name, node);
            }
            Some(there) => match &mut there.what {
                What::List(list) if there.span.is_none() && !list.is_empty() => {
                    let next = list.len() as u32;
                    list.insert(next, node);
                }
                _ => {
                    let first = std::mem::take(there);
                    there.beside = vec![(XML.to_string(), String::new())];
                    there.what = What::List(BTreeMap::from([(0, first), (1, node)]));
                }
            },
        }
    }

    loop {
        let before = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|_| NOT)?;
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(tag) => {
                elements += 1;
                if elements > MAX_FIELDS {
                    return Err(Unreadable::TooMany);
                }
                if open.len() >= MAX_LEVELS {
                    return Err(Unreadable::TooDeep);
                }
                if open.is_empty() && root.is_some() {
                    return Err(NOT);
                }
                let (name, beside) = start(&tag)?;
                open.push(Open {
                    name,
                    beside,
                    fields: IndexMap::new(),
                    text: String::new(),
                    from: after,
                });
            }
            Event::Empty(tag) => {
                elements += 1;
                if elements > MAX_FIELDS {
                    return Err(Unreadable::TooMany);
                }
                if open.is_empty() && root.is_some() {
                    return Err(NOT);
                }
                let (name, beside) = start(&tag)?;
                let whole = tag.name().as_ref().to_string();
                let node = Node {
                    what: What::One(Value::String(String::new())),
                    beside,
                    span: Some(Span::Closed(before..after, whole)),
                };
                close(&mut open, &mut root, name, node);
            }
            Event::End(_) => {
                let done = open.pop().ok_or(NOT)?;
                let node = if done.fields.is_empty() {
                    Node {
                        what: What::One(Value::String(done.text)),
                        beside: done.beside,
                        span: Some(Span::Text(done.from..before)),
                    }
                } else {
                    Node {
                        what: What::Fields(done.fields),
                        beside: done.beside,
                        span: None,
                    }
                };
                close(&mut open, &mut root, done.name, node);
            }
            Event::Text(words) => {
                take(&mut open, &words, |here| &mut here.text)?;
            }
            Event::CData(words) => {
                take(&mut open, &words, |here| &mut here.text)?;
            }
            Event::GeneralRef(entity) => {
                let sign = match entity.resolve_char_ref() {
                    Ok(Some(sign)) => sign.to_string(),
                    Ok(None) => quick_xml::escape::resolve_predefined_entity(&entity)
                        .ok_or(Unreadable::OwnEntities)?
                        .to_string(),
                    Err(_) => return Err(Unreadable::OwnEntities),
                };
                take(&mut open, &sign, |here| &mut here.text)?;
            }
            Event::DocType(_) => return Err(Unreadable::OwnEntities),
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
            Event::Eof => break,
        }
    }

    fn take<O>(
        open: &mut [O],
        words: &str,
        text: impl Fn(&mut O) -> &mut String,
    ) -> Result<(), Unreadable> {
        let Some(here) = open.last_mut() else {
            // Only space may stand outside the root.
            return if words.trim_start_matches('\u{feff}').trim().is_empty() {
                Ok(())
            } else {
                Err(Unreadable::Not("XML"))
            };
        };
        let text = text(here);
        if text.len() + words.len() > MAX_XML_TEXT {
            return Err(Unreadable::TextTooLong);
        }
        text.push_str(words);
        Ok(())
    }

    if !open.is_empty() {
        return Err(NOT);
    }
    root.ok_or(NOT)
}

/// Whether it is a page for a browser. One that is written well is good XML,
/// and read as that it would be a device with nothing in it.
pub fn is_page(text: &str) -> bool {
    let begins = |with: &str| {
        text.get(..with.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(with))
    };
    begins("<!doctype html") || begins("<html")
}

/// Makes a text harmless inside an XML element. A control sign has no spelling
/// in XML at all.
pub fn escape_xml(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match sign {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' | '\t' => out.push(sign),
            // Written as a number, or the device's reader turns it into `\n`.
            '\r' => out.push_str("&#13;"),
            sign if sign.is_control() || matches!(sign, '\u{fffe}' | '\u{ffff}') => return None,
            sign => out.push(sign),
        }
    }
    Some(out)
}

/// The XML of an answer with some of its fields changed and every other byte
/// as it came. `None` when one of them is not in the answer.
pub fn xml_with(text: &str, tree: &Node, changes: &[(Path, String)]) -> Option<String> {
    let mut cuts: Vec<(Range<usize>, String)> = Vec::new();
    for (path, value) in changes {
        let value = escape_xml(value)?;
        match tree.find(path)?.span.as_ref()? {
            Span::Text(range) => cuts.push((range.clone(), value)),
            Span::Closed(range, name) => {
                let tag = text.get(range.clone())?;
                let opening = tag.strip_suffix("/>")?.trim_end();
                cuts.push((range.clone(), format!("{opening}>{value}</{name}>")));
            }
        }
    }
    cuts.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len() + 64);
    let mut at = 0;
    for (range, value) in cuts {
        out.push_str(text.get(at..range.start)?);
        out.push_str(&value);
        at = range.end;
    }
    out.push_str(text.get(at..)?);
    Some(out)
}
