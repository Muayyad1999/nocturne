//! A pack as a sheet of paper: what stands on it, and on which line.
//!
//! People write packs by hand, so a mistake is told with its line, and all of
//! them are told at once. The YAML reader knows places only while it reads and
//! gives one away only with an error of its own. So nothing about places is
//! kept while a pack is read; when a mistake was found, the text is read once
//! more by [`Find`], which walks to the entry and fails there on purpose. The
//! place then comes from the real reader, and not from counting lines beside
//! it.

use std::cell::{Cell, RefCell};
use std::fmt;

use serde::Deserialize;
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value as Json;
use serde_yaml_ng::Value;

/// How many mistakes are told at once. Each costs one more reading of the
/// text, and nobody corrects more than this before trying again.
const TOLD_AT_ONCE: usize = 50;

/// One mistake in a pack.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Mistake {
    /// The file it stands in, by the name it was given.
    pub file: String,
    /// The line, counted from 1. Missing only for what is wrong with the file
    /// as a whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    pub says: String,
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "{}, line {line}: {}", self.file, self.says),
            None => write!(f, "{}: {}", self.file, self.says),
        }
    }
}

/// One step of the way from the top of a sheet to an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// The value under this key.
    Key(String),
    /// The entry of a list, counted from 0.
    Entry(usize),
}

/// Where a mistake stands: the way to the entry, and whether the key itself
/// is wrong or what stands under it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct Place {
    way: Vec<Way>,
    key: bool,
}

/// One file of a pack, and the mistakes found on it so far.
pub(crate) struct Sheet {
    pub file: String,
    /// With one kind of line ending, so that a file checked out on Windows is
    /// the same pack as anywhere else.
    pub text: String,
    /// It is part of the program and the tests of this crate have read it, so
    /// what takes long to check is taken on trust: compiling 1,900 patterns to
    /// see that they compile would be most of the time of the start.
    proven: bool,
    found: RefCell<Vec<(Place, String)>>,
    /// What its patterns take together, in bytes.
    patterns: Cell<usize>,
}

impl Sheet {
    pub fn new(file: &str, text: &str) -> Sheet {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        Sheet {
            file: file.to_owned(),
            text: text.replace("\r\n", "\n"),
            proven: false,
            found: RefCell::new(Vec::new()),
            patterns: Cell::new(0),
        }
    }

    /// A sheet of the program itself.
    pub fn proven(file: &str, text: &str) -> Sheet {
        Sheet {
            proven: true,
            ..Sheet::new(file, text)
        }
    }

    /// The whole sheet as a tree, or the one mistake that makes it unreadable.
    pub fn tree(&self) -> Result<Value, Mistake> {
        let mut documents = serde_yaml_ng::Deserializer::from_str(&self.text);
        let Some(first) = documents.next() else {
            return Ok(Value::Null);
        };
        let tree = Value::deserialize(first).map_err(|error| self.unreadable(&error))?;
        if documents.next().is_some() {
            return Err(Mistake {
                file: self.file.clone(),
                line: None,
                says: "it holds more than one document: a pack is one, without a line of three dashes in it"
                    .to_owned(),
            });
        }
        Ok(tree)
    }

    fn unreadable(&self, error: &serde_yaml_ng::Error) -> Mistake {
        let line = error.location().map(|place| place.line());
        let mut says = error.to_string();
        // The reader names the place in its own words; ours stands in front.
        if let Some(end) = says.find(" at line ") {
            says.truncate(end);
        }
        Mistake {
            file: self.file.clone(),
            line,
            says: format!("this is not YAML that can be read: {says}"),
        }
    }

    pub fn wrong(&self, place: Place, says: impl Into<String>) {
        self.found.borrow_mut().push((place, says.into()));
    }

    pub fn is_clean(&self) -> bool {
        self.found.borrow().is_empty()
    }

    /// Every mistake with its line, in the order of the lines, and how many
    /// more there are than are told.
    pub fn mistakes(&self) -> (Vec<Mistake>, usize) {
        let found = self.found.borrow();
        let mut told: Vec<Mistake> = found
            .iter()
            .take(TOLD_AT_ONCE)
            .map(|(place, says)| Mistake {
                file: self.file.clone(),
                line: line_of(&self.text, place),
                says: says.clone(),
            })
            .collect();
        told.sort_by_key(|mistake| mistake.line);
        told.dedup();
        (told, found.len().saturating_sub(TOLD_AT_ONCE))
    }
}

/// An entry on a sheet: what it holds, and the way to it. A child borrows its
/// parent, so a pack without a mistake is read without writing down one way.
#[derive(Clone, Copy)]
pub(crate) struct Node<'p> {
    pub value: &'p Value,
    sheet: &'p Sheet,
    above: Option<&'p Node<'p>>,
    step: Under<'p>,
}

#[derive(Clone, Copy)]
enum Under<'p> {
    Top,
    Key(&'p str),
    /// A key that is no text: a number in a table.
    Odd(&'p Value),
    Entry(usize),
}

impl<'p> Node<'p> {
    pub fn top(sheet: &'p Sheet, value: &'p Value) -> Node<'p> {
        Node {
            value,
            sheet,
            above: None,
            step: Under::Top,
        }
    }

    /// Whether what takes long to check has been checked before.
    pub fn is_proven(&self) -> bool {
        self.sheet.proven
    }

    /// What the patterns of its sheet take so far.
    pub fn patterns(&self) -> usize {
        self.sheet.patterns.get()
    }

    /// One pattern more, and what all of them take now.
    pub fn add_pattern(&self, size: usize) -> usize {
        self.sheet.patterns.set(self.patterns() + size);
        self.patterns()
    }

    pub fn place(&self) -> Place {
        let mut way = Vec::new();
        let mut node = Some(self);
        while let Some(here) = node {
            match here.step {
                Under::Top => {}
                Under::Key(key) => way.push(Way::Key(key.to_owned())),
                Under::Odd(key) => way.push(Way::Key(plain(key).unwrap_or_default())),
                Under::Entry(index) => way.push(Way::Entry(index)),
            }
            node = here.above;
        }
        way.reverse();
        Place { way, key: false }
    }

    /// Something is wrong with this entry.
    pub fn wrong(&self, says: impl Into<String>) {
        self.sheet.wrong(self.place(), says);
    }

    /// How many mistakes its sheet has so far.
    pub fn told(&self) -> usize {
        self.sheet.found.borrow().len()
    }

    /// Something is wrong with the key of this entry and not with what
    /// stands under it.
    fn wrong_key(&self, says: String) {
        self.sheet.wrong(
            Place {
                key: true,
                ..self.place()
            },
            says,
        );
    }

    /// What stands under a key, if the entry has it.
    pub fn get(&'p self, key: &'p str) -> Option<Node<'p>> {
        let value = self.value.as_mapping()?.get(key)?;
        Some(Node {
            value,
            sheet: self.sheet,
            above: Some(self),
            step: Under::Key(key),
        })
    }

    /// Whether this is a list of `key: value`, with every key among those
    /// known. A key nobody knows is a mistake and never passed over: a rule
    /// with `strenght: B` would otherwise load and be taken for something
    /// else.
    pub fn has_only(&'p self, what: &str, known: &[&str]) -> bool {
        let Some(map) = self.value.as_mapping() else {
            self.wrong(format!(
                "{what} is a list of `key: value`, and this is {}",
                shape(self.value)
            ));
            return false;
        };
        let mut clean = true;
        for (key, value) in map {
            let name = plain(key).unwrap_or_default();
            if known.contains(&name.as_str()) {
                continue;
            }
            clean = false;
            let entry = Node {
                value,
                sheet: self.sheet,
                above: Some(self),
                step: Under::Odd(key),
            };
            let near = nearest(&name, known.iter().copied());
            entry.wrong_key(match near {
                Some(near) => {
                    format!("{what} has no key `{name}`; did you mean `{near}`?")
                }
                None => format!("{what} has no key `{name}`; it has {}", known.join(", ")),
            });
        }
        clean
    }

    /// The entries of `key: value`, in the order they were written.
    pub fn pairs(&'p self, what: &str) -> Vec<(String, Node<'p>)> {
        let Some(map) = self.value.as_mapping() else {
            self.wrong(format!(
                "{what} is a list of `key: value`, and this is {}",
                shape(self.value)
            ));
            return Vec::new();
        };
        map.iter()
            .filter_map(|(key, value)| {
                let node = Node {
                    value,
                    sheet: self.sheet,
                    above: Some(self),
                    step: Under::Odd(key),
                };
                match plain(key) {
                    Some(name) => Some((name, node)),
                    None => {
                        node.wrong_key("a key is one word or one number".to_owned());
                        None
                    }
                }
            })
            .collect()
    }

    /// The entries of a list.
    pub fn entries(&'p self, what: &str) -> Vec<Node<'p>> {
        let Some(list) = self.value.as_sequence() else {
            self.wrong(format!(
                "{what} is a list, and this is {}",
                shape(self.value)
            ));
            return Vec::new();
        };
        list.iter()
            .enumerate()
            .map(|(index, value)| Node {
                value,
                sheet: self.sheet,
                above: Some(self),
                step: Under::Entry(index),
            })
            .collect()
    }

    /// The entries of a list, or the one thing that stands in its place.
    pub fn one_or_more(&'p self, what: &str) -> Vec<Node<'p>> {
        if self.value.is_sequence() {
            self.entries(what)
        } else {
            vec![*self]
        }
    }

    /// Plain text; a number or `true` counts as its letters.
    pub fn text(&self, what: &str) -> Option<String> {
        let text = plain(self.value);
        if text.is_none() {
            self.wrong(format!("{what} is text, and this is {}", shape(self.value)));
        }
        text
    }

    /// `true` or `false`.
    pub fn flag(&self, what: &str) -> Option<bool> {
        let flag = self.value.as_bool();
        if flag.is_none() {
            self.wrong(format!(
                "{what} is true or false, and this is {}",
                shape(self.value)
            ));
        }
        flag
    }

    pub fn whole_number(&self, what: &str) -> Option<u64> {
        let number = self.value.as_u64();
        if number.is_none() {
            self.wrong(format!(
                "{what} is a whole number, and this is {}",
                shape(self.value)
            ));
        }
        number
    }

    /// A list of texts, or one text standing for a list of one.
    pub fn texts(&'p self, what: &str) -> Vec<String> {
        self.one_or_more(what)
            .iter()
            .filter_map(|entry| entry.text(what))
            .collect()
    }

    /// The value as it would come out of an observation: a scalar or a list.
    pub fn seen(&self, what: &str) -> Option<Json> {
        let seen = json(self.value);
        if seen.is_none() {
            self.wrong(format!(
                "{what} is a plain value or a list of them, and this is {}",
                shape(self.value)
            ));
        }
        seen
    }
}

/// A scalar as text; `None` for nothing, lists and mappings.
pub(crate) fn plain(value: &Value) -> Option<String> {
    let json = json(value)?;
    crate::observation::text_of(&json, usize::MAX).map(|text| text.into_owned())
}

/// A scalar or a flat list as the value of an observation.
fn json(value: &Value) -> Option<Json> {
    Some(match value {
        Value::Bool(flag) => Json::from(*flag),
        Value::String(text) => Json::from(text.as_str()),
        Value::Number(number) => {
            if let Some(whole) = number.as_i64() {
                Json::from(whole)
            } else if let Some(whole) = number.as_u64() {
                Json::from(whole)
            } else {
                // Not a number YAML knows and JSON does not (`.inf`, `.nan`).
                serde_json::Number::from_f64(number.as_f64()?).map(Json::Number)?
            }
        }
        Value::Sequence(list) => Json::Array(
            list.iter()
                .map(|entry| json(entry).filter(|entry| !entry.is_array()))
                .collect::<Option<_>>()?,
        ),
        Value::Null | Value::Mapping(_) | Value::Tagged(_) => return None,
    })
}

fn shape(value: &Value) -> &'static str {
    match value {
        Value::Null => "nothing",
        Value::Bool(_) => "true or false",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Sequence(_) => "a list",
        Value::Mapping(_) => "a list of `key: value`",
        Value::Tagged(_) => "a value with a tag",
    }
}

/// The known word somebody most probably meant: at most two letters away, and
/// less than half of it.
pub(crate) fn nearest<'a>(word: &str, known: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    known
        .map(|candidate| (distance(word, candidate), candidate))
        .filter(|(away, candidate)| *away <= 2 && away * 2 < candidate.chars().count())
        .min()
        .map(|(_, candidate)| candidate)
}

/// How many letters have to be changed, put in or taken out.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().take(64).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.chars().take(64).enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, to) in b.iter().enumerate() {
            let change = corner + usize::from(from != *to);
            corner = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(corner + 1);
        }
    }
    row[b.len()]
}

// ------------------------------------------------------------- finding a line

fn line_of(text: &str, place: &Place) -> Option<usize> {
    let mut way: &[Way] = &place.way;
    // A long value under a key may begin on a line of its own, and an entry
    // that is missing altogether has no place: the nearest entry above it
    // that exists is told instead.
    loop {
        let find = Find {
            way,
            key: place.key && way.len() == place.way.len(),
        };
        let failed = serde_yaml_ng::Deserializer::from_str(text)
            .next()
            .map(|document| find.deserialize(document));
        if let Some(Err(error)) = failed
            && let Some(at) = error.location()
        {
            return Some(at.line());
        }
        way = way.split_last()?.1;
    }
}

/// Walks to one entry and fails there, for the sake of the place in the error.
#[derive(Clone, Copy)]
struct Find<'a> {
    way: &'a [Way],
    key: bool,
}

const HERE: &str = "here";

impl<'de> DeserializeSeed<'de> for Find<'_> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, reader: D) -> Result<(), D::Error> {
        reader.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Find<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(HERE)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        let Some((Way::Entry(wanted), rest)) = self.way.split_first() else {
            return Err(de::Error::custom(HERE));
        };
        for _ in 0..*wanted {
            if list.next_element::<IgnoredAny>()?.is_none() {
                return Ok(());
            }
        }
        list.next_element_seed(Find { way: rest, ..self })?;
        while list.next_element::<IgnoredAny>()?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let Some((Way::Key(wanted), rest)) = self.way.split_first() else {
            return Err(de::Error::custom(HERE));
        };
        while let Some(found) = map.next_key_seed(KeyIs {
            wanted,
            fail: self.key && rest.is_empty(),
        })? {
            if found {
                map.next_value_seed(Find { way: rest, ..self })?;
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }

    // Every scalar ends up in the default methods of a visitor, which refuse
    // it with an error: that is "here" as well.
}

/// Reads a key and says whether it is the one looked for.
struct KeyIs<'a> {
    wanted: &'a str,
    fail: bool,
}

impl<'de> DeserializeSeed<'de> for KeyIs<'_> {
    type Value = bool;

    fn deserialize<D: de::Deserializer<'de>>(self, reader: D) -> Result<bool, D::Error> {
        struct Check<'a>(KeyIs<'a>);
        impl<'de> Visitor<'de> for Check<'_> {
            type Value = bool;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a key")
            }
            fn visit_str<E: de::Error>(self, key: &str) -> Result<bool, E> {
                let found = key == self.0.wanted;
                if found && self.0.fail {
                    return Err(E::custom(HERE));
                }
                Ok(found)
            }
            fn visit_i64<E: de::Error>(self, key: i64) -> Result<bool, E> {
                self.visit_str(&key.to_string())
            }
            fn visit_u64<E: de::Error>(self, key: u64) -> Result<bool, E> {
                self.visit_str(&key.to_string())
            }
            fn visit_f64<E: de::Error>(self, key: f64) -> Result<bool, E> {
                self.visit_str(&key.to_string())
            }
            fn visit_bool<E: de::Error>(self, key: bool) -> Result<bool, E> {
                self.visit_str(if key { "true" } else { "false" })
            }
            fn visit_unit<E: de::Error>(self) -> Result<bool, E> {
                self.visit_str("")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<bool, A::Error> {
                while list.next_element::<IgnoredAny>()?.is_some() {}
                self.visit_str("")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<bool, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                self.visit_str("")
            }
        }
        reader.deserialize_any(Check(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: &str = "\
# a comment, and an empty line

rules:
  - id: one
    see: http.title
    match: [a,
       b]
  - {id: two, see: http.title,
     match: [c]}
  - id: three
    table:
      -5: dahua
      7:
        - x
        - y
last: 1
";

    fn way(text: &str) -> Vec<Way> {
        text.split('/')
            .map(|step| {
                step.parse()
                    .map(Way::Entry)
                    .unwrap_or_else(|_| Way::Key(step.trim_start_matches('=').to_owned()))
            })
            .collect()
    }

    #[test]
    fn a_mistake_is_told_with_its_line_wherever_it_stands() {
        for (at, line) in [
            ("rules/0", 4),
            ("rules/0/see", 5),
            ("rules/0/match/1", 7),
            ("rules/1", 8),
            ("rules/1/see", 8),
            ("rules/1/match/0", 9),
            ("rules/2/table/=-5", 12),
            ("rules/2/table/=7/1", 15),
            ("last", 16),
        ] {
            let place = Place {
                way: way(at),
                key: false,
            };
            assert_eq!(line_of(PACK, &place), Some(line), "{at}");
        }
        let key = Place {
            way: way("rules/2/table"),
            key: true,
        };
        assert_eq!(
            line_of(PACK, &key),
            Some(11),
            "the key and not what is under it"
        );
    }

    #[test]
    fn what_is_missing_is_told_at_the_entry_that_lacks_it() {
        let place = Place {
            way: way("rules/1/strength"),
            key: false,
        };
        assert_eq!(line_of(PACK, &place), Some(8));
    }

    #[test]
    fn a_word_nobody_knows_is_told_with_the_one_that_was_meant() {
        let sheet = Sheet::new("own.yaml", "id: a\nstrenght: B\nxyzzy: 1\n");
        let tree = sheet.tree().unwrap();
        let node = Node::top(&sheet, &tree);
        assert!(!node.has_only("a rule", &["id", "see", "strength"]));
        let (told, more) = sheet.mistakes();
        let told: Vec<String> = told.iter().map(Mistake::to_string).collect();
        assert_eq!(
            told,
            [
                "own.yaml, line 2: a rule has no key `strenght`; did you mean `strength`?",
                "own.yaml, line 3: a rule has no key `xyzzy`; it has id, see, strength",
            ]
        );
        assert_eq!(more, 0);
    }

    #[test]
    fn a_file_from_windows_is_the_same_sheet() {
        let unix = Sheet::new("a", "x: 1\ny: 'two'\n");
        let windows = Sheet::new("a", "\u{feff}x: 1\r\ny: 'two'\r\n");
        assert_eq!(unix.text, windows.text);
        assert_eq!(unix.tree().unwrap(), windows.tree().unwrap());
    }

    #[test]
    fn text_that_is_no_yaml_is_refused_with_its_line() {
        let sheet = Sheet::new("own.yaml", "rules:\n  - {id: a\n  - b\n");
        let mistake = sheet.tree().unwrap_err();
        assert!(mistake.line.is_some_and(|line| line >= 2), "{mistake}");
        assert!(mistake.says.starts_with("this is not YAML"), "{mistake}");
        assert!(!mistake.says.contains("at line"), "{mistake}");

        let twice = Sheet::new("own.yaml", "a: 1\na: 2\n").tree().unwrap_err();
        assert!(twice.says.contains("duplicate"), "{twice}");
        let two = Sheet::new("own.yaml", "a: 1\n---\nb: 2\n").tree();
        assert!(two.unwrap_err().says.contains("more than one document"));
    }

    /// A few hundred bytes that unfold to billions. The reader counts how
    /// often a value is repeated and stops.
    #[test]
    fn a_text_that_unfolds_without_end_is_refused_and_not_unfolded() {
        let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x]\n".to_owned();
        for level in 1..12 {
            let below = level - 1;
            bomb.push_str(&format!(
                "a{level}: &a{level} [*a{below}, *a{below}, *a{below}, *a{below}, *a{below}, *a{below}, *a{below}]\n"
            ));
        }
        assert!(Sheet::new("own.yaml", &bomb).tree().is_err());
        let deep = format!("a: {}{}", "[".repeat(5_000), "]".repeat(5_000));
        assert!(Sheet::new("own.yaml", &deep).tree().is_err());
    }
}
