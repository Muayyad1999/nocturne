//! Reading a device type's file key by key, with the place of every mistake.
//!
//! By hand and not by derive: a derived reader stops at the first mistake and
//! knows no place inside a choice, and whoever writes the twelfth file wants
//! all of them at once, each with its path.

use std::cell::RefCell;

use indexmap::IndexMap;
use serde_yaml_ng::Value as Yaml;

/// What some YAML readers turn into true or false when it stands as a key.
const NO_KEYS: [&str; 8] = ["on", "off", "yes", "no", "y", "n", "true", "false"];

/// The list all mistakes of one file go to.
#[derive(Default)]
pub struct Problems(RefCell<Vec<String>>);

impl Problems {
    pub fn say(&self, place: &str, what: impl std::fmt::Display) {
        let line = if place.is_empty() {
            what.to_string()
        } else {
            format!("{place}: {what}")
        };
        let mut list = self.0.borrow_mut();
        // An inherited mistake would else be told once for every way it is used.
        if !list.contains(&line) {
            list.push(line);
        }
    }

    pub fn into_list(self) -> Vec<String> {
        self.0.into_inner()
    }
}

/// A value of the file and the way to it.
#[derive(Clone)]
pub struct Place<'f> {
    pub at: String,
    pub is: &'f Yaml,
    pub problems: &'f Problems,
}

impl<'f> Place<'f> {
    pub fn say(&self, what: impl std::fmt::Display) {
        self.problems.say(&self.at, what);
    }

    /// The entries of a map, with names of any kind.
    pub fn entries(&self) -> Vec<(String, Place<'f>)> {
        let Yaml::Mapping(map) = self.is else {
            self.say("must be a map");
            return Vec::new();
        };
        let mut entries = Vec::new();
        for (key, value) in map {
            let name = match key {
                Yaml::String(text) => text.clone(),
                Yaml::Number(number) => number.to_string(),
                Yaml::Bool(yes) => {
                    self.say(format_args!(
                        "`{yes}` as a name must stand in quotation marks, or some YAML readers make true or false of it"
                    ));
                    continue;
                }
                _ => {
                    self.say("a name must be a text");
                    continue;
                }
            };
            let at = if self.at.is_empty() {
                name.clone()
            } else {
                format!("{}.{name}", self.at)
            };
            entries.push((
                name,
                Place {
                    at,
                    is: value,
                    problems: self.problems,
                },
            ));
        }
        entries
    }

    /// The map as one whose names are a closed list.
    pub fn keys(&self, allowed: &[&str]) -> Keys<'f> {
        let mut keys = IndexMap::new();
        for (name, place) in self.entries() {
            if !allowed.contains(&name.as_str()) {
                if NO_KEYS.contains(&name.to_lowercase().as_str()) {
                    place.say("some YAML readers make true or false of this name");
                } else {
                    place.say(format_args!(
                        "unknown key; known here: {}",
                        allowed.join(", ")
                    ));
                }
                continue;
            }
            keys.insert(name, place);
        }
        Keys {
            at: self.at.clone(),
            keys,
            problems: self.problems,
        }
    }

    pub fn list(&self) -> Vec<Place<'f>> {
        let Yaml::Sequence(list) = self.is else {
            self.say("must be a list");
            return Vec::new();
        };
        list.iter()
            .enumerate()
            .map(|(number, value)| Place {
                at: format!("{}[{number}]", self.at),
                is: value,
                problems: self.problems,
            })
            .collect()
    }

    /// A list, or the one thing it would hold.
    pub fn list_or_one(&self) -> Vec<Place<'f>> {
        match self.is {
            Yaml::Sequence(_) => self.list(),
            _ => vec![self.clone()],
        }
    }

    pub fn is_map(&self) -> bool {
        matches!(self.is, Yaml::Mapping(_))
    }

    pub fn is_list(&self) -> bool {
        matches!(self.is, Yaml::Sequence(_))
    }

    pub fn is_text(&self) -> bool {
        matches!(self.is, Yaml::String(_))
    }

    /// A text. A number is one too: `like: 192` needs no quotation marks, and
    /// `true` does, because there the reader has lost what was written.
    pub fn text(&self) -> String {
        match self.is {
            Yaml::String(text) => text.clone(),
            Yaml::Number(number) => number.to_string(),
            _ => {
                self.say("must be a text");
                String::new()
            }
        }
    }

    pub fn whole(&self) -> i64 {
        match self.is.as_i64() {
            Some(number) => number,
            None => {
                self.say("must be a whole number");
                0
            }
        }
    }

    pub fn count(&self) -> u32 {
        match self.is.as_u64().and_then(|number| u32::try_from(number).ok()) {
            Some(number) => number,
            None => {
                self.say("must be a whole number, 0 or more");
                0
            }
        }
    }

    pub fn number(&self) -> f64 {
        match self.is.as_f64() {
            Some(number) if number.is_finite() => number,
            _ => {
                self.say("must be a number");
                0.0
            }
        }
    }

    pub fn yes(&self) -> bool {
        match self.is {
            Yaml::Bool(yes) => *yes,
            _ => {
                self.say("must be true or false");
                false
            }
        }
    }

    /// One word of a closed list.
    pub fn word<T: Copy + Default>(&self, words: &[(&str, T)]) -> T {
        let text = self.text();
        match words.iter().find(|(word, _)| *word == text) {
            Some((_, value)) => *value,
            None => {
                if !text.is_empty() {
                    let known: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
                    self.say(format_args!(
                        "`{text}` is not one of: {}",
                        known.join(", ")
                    ));
                }
                T::default()
            }
        }
    }

    /// The value as it goes into a request or is compared with an answer.
    pub fn value(&self) -> serde_json::Value {
        match serde_json::to_value(self.is) {
            Ok(value @ (serde_json::Value::Object(_) | serde_json::Value::Array(_))) => {
                self.say("must be one value");
                let _ = value;
                serde_json::Value::Null
            }
            Ok(value) => value,
            Err(_) => {
                self.say("cannot be read");
                serde_json::Value::Null
            }
        }
    }

    pub fn values(&self) -> Vec<serde_json::Value> {
        self.list_or_one().iter().map(Place::value).collect()
    }

    pub fn texts(&self) -> Vec<String> {
        self.list_or_one().iter().map(Place::text).collect()
    }
}

/// The keys of a map whose names were checked.
pub struct Keys<'f> {
    pub at: String,
    keys: IndexMap<String, Place<'f>>,
    pub problems: &'f Problems,
}

impl<'f> Keys<'f> {
    pub fn get(&self, key: &str) -> Option<&Place<'f>> {
        self.keys.get(key)
    }

    pub fn has(&self, key: &str) -> bool {
        self.keys.contains_key(key)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.keys.keys().map(String::as_str)
    }

    pub fn into_places(self) -> IndexMap<String, Place<'f>> {
        self.keys
    }

    pub fn say(&self, what: impl std::fmt::Display) {
        self.problems.say(&self.at, what);
    }

    pub fn text(&self, key: &str) -> Option<String> {
        self.get(key).map(Place::text)
    }

    pub fn texts(&self, key: &str) -> Vec<String> {
        self.get(key).map(Place::texts).unwrap_or_default()
    }

    pub fn yes(&self, key: &str) -> bool {
        self.get(key).is_some_and(Place::yes)
    }

    pub fn count(&self, key: &str) -> Option<u32> {
        self.get(key).map(Place::count)
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).map(Place::number)
    }

    pub fn values(&self, key: &str) -> Vec<serde_json::Value> {
        self.get(key).map(Place::values).unwrap_or_default()
    }
}
