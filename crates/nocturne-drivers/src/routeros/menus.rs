//! What is known of each menu: `menus.yaml`, and what stands at its top.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

use serde::Deserialize;

use super::value::{self, Value};

/// A default as the data has it: a value, nothing (`~`, what an export prints
/// as `!property`) or a flag.
type Default_ = Option<String>;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    sets: BTreeSet<String>,
    lists: BTreeSet<String>,
    printed_lists: BTreeSet<String>,
    refs: BTreeMap<String, BTreeSet<String>>,
    by_word: BTreeSet<String>,
    times: BTreeSet<String>,
    rates: BTreeSet<String>,
    networks: BTreeSet<String>,
    free: BTreeSet<String>,
    menus: Vec<Menu>,
}

/// One menu, as `menus.yaml` has it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Menu {
    pub menu: String,
    /// What kind of thing an item of this menu is to those that name it.
    pub kind: Option<String>,
    pub seen_on: Option<String>,
    pub only: bool,
    pub key: Vec<String>,
    pub within: Vec<String>,
    pub ordered: bool,
    /// The names of its built-in items in the order of their numbers, where
    /// the numbers are places among all items: what was added may stand in
    /// front of the last of them (`/queue type`).
    pub numbered: Vec<String>,
    pub clears: bool,
    /// Those that `!property` does not take off.
    pub stays: BTreeSet<String>,
    /// Properties with a default that only one of the versions has: looked for
    /// only where the router is known to have them.
    pub one_version: BTreeSet<String>,
    /// Properties that belong to some values of `action` only.
    pub with_action: BTreeMap<String, BTreeSet<String>>,
    pub unique: Vec<Vec<String>>,
    pub filled: BTreeSet<String>,
    pub unfindable: BTreeSet<String>,
    pub find_as: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, String>,
    pub sets: BTreeSet<String>,
    defaults: BTreeMap<String, Default_>,
    differs: BTreeMap<String, BTreeMap<String, Default_>>,
    fixed: Vec<Fixed>,
    /// Nobody wrote this menu down. Then nothing above says anything.
    #[serde(skip)]
    pub unknown: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Fixed {
    item: String,
    is: BTreeMap<String, Default_>,
    differs: BTreeMap<String, BTreeMap<String, Default_>>,
}

/// What a property is when a configuration does not mention it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Untold {
    Is(Value),
    /// Not the same on every version, or nobody looked.
    NotKnown,
}

/// The general part of the data, and the menus by name and by place.
pub struct Known {
    pub sets: BTreeSet<String>,
    pub lists: BTreeSet<String>,
    pub printed_lists: BTreeSet<String>,
    /// Kinds of thing that are named by a word and not by the thing itself.
    pub by_word: BTreeSet<String>,
    pub times: BTreeSet<String>,
    pub rates: BTreeSet<String>,
    pub networks: BTreeSet<String>,
    pub free: BTreeSet<String>,
    /// property → the kinds of thing it may name.
    pub names: HashMap<String, Vec<String>>,
    menus: Vec<Menu>,
    places: HashMap<String, usize>,
}

static KNOWN: LazyLock<Known> = LazyLock::new(|| {
    let file: File = serde_yaml_ng::from_str(include_str!("menus.yaml"))
        .expect("menus.yaml is part of the program and is read by its tests");
    let mut names: HashMap<String, Vec<String>> = HashMap::new();
    for (kind, properties) in file.refs {
        for property in properties {
            names.entry(property).or_default().push(kind.clone());
        }
    }
    let places = file
        .menus
        .iter()
        .enumerate()
        .map(|(place, menu)| (menu.menu.clone(), place))
        .collect();
    Known {
        sets: file.sets,
        lists: file.lists,
        printed_lists: file.printed_lists,
        by_word: file.by_word,
        times: file.times,
        rates: file.rates,
        networks: file.networks,
        free: file.free,
        names,
        menus: file.menus,
        places,
    }
});

pub fn known() -> &'static Known {
    &KNOWN
}

impl Known {
    /// What is known of a menu. Of one nobody wrote down: that.
    pub fn menu(&'static self, name: &str) -> Cow<'static, Menu> {
        match self.places.get(name) {
            Some(place) => Cow::Borrowed(&self.menus[*place]),
            None => Cow::Owned(Menu {
                menu: name.to_string(),
                ordered: true,
                unknown: true,
                ..Menu::default()
            }),
        }
    }

    /// Where an export prints this menu, among the others.
    pub fn place(&self, name: &str) -> Option<usize> {
        self.places.get(name).copied()
    }

    /// Whether a menu of this name is known, or one below it.
    pub fn has(&self, name: &str) -> bool {
        self.places.contains_key(name)
            || self.menus.iter().any(|menu| {
                menu.menu
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with(' ') || name == "/")
            })
    }

    pub fn menus(&self) -> &[Menu] {
        &self.menus
    }
}

fn of(default: &Default_) -> Value {
    match default {
        Some(text) => Value::Is(value::bytes(text)),
        None => Value::Unset,
    }
}

impl Menu {
    pub fn is_set(&self, property: &str) -> bool {
        self.sets.contains(property) || known().sets.contains(property)
    }

    /// The fixed item a handle means (`*0`, `3`, `ftp`, `[ find default=yes ]`),
    /// by any of the ways to write it, or by the name it has when untouched.
    pub fn fixed(&self, handle: &str) -> Option<&str> {
        let tight = |text: &str| text.split_whitespace().collect::<String>();
        self.fixed
            .iter()
            .find(|fixed| tight(&fixed.item) == tight(handle))
            .or_else(|| {
                self.fixed
                    .iter()
                    .find(|fixed| fixed.is.get("name").and_then(Option::as_deref) == Some(handle))
            })
            .map(|fixed| fixed.item.as_str())
    }

    /// The items that are in this menu although no export mentions them, where
    /// that matters for counting: those that have no name to be found by.
    pub fn silent(&self) -> impl Iterator<Item = &str> {
        let counts = self.key.is_empty() && !self.only;
        self.fixed
            .iter()
            .filter(move |_| counts)
            .map(|fixed| fixed.item.as_str())
    }

    /// What `property` is on an item that does not mention it. `fixed` is the
    /// item, when it is one the router always has.
    pub fn untold(&self, fixed: Option<&str>, property: &str) -> Untold {
        if let Some(fixed) = fixed.and_then(|item| self.fixed.iter().find(|f| f.item == item)) {
            if let Some(default) = fixed.is.get(property) {
                return Untold::Is(of(default));
            }
            if fixed.differs.contains_key(property) {
                return Untold::NotKnown;
            }
        }
        if let Some(default) = self.defaults.get(property) {
            return Untold::Is(of(default));
        }
        if self.differs.contains_key(property) {
            return Untold::NotKnown;
        }
        match property {
            // True of every menu that has them.
            "comment" => Untold::Is(Value::Is(String::new())),
            "disabled" if !self.unknown => Untold::Is(Value::Is("no".into())),
            _ if self.clears && !self.stays.contains(property) => Untold::Is(Value::Unset),
            _ => Untold::NotKnown,
        }
    }

    /// Whether a property says nothing beside this action.
    pub fn beside(&self, property: &str, action: &str) -> bool {
        self.with_action
            .get(property)
            .is_some_and(|actions| !actions.contains(action))
    }

    /// Whether this is what one version or another makes of `property` where
    /// nobody mentions it, and the versions do not agree.
    pub fn on_one_version(&self, fixed: Option<&str>, property: &str, value: &Value) -> bool {
        fixed
            .and_then(|item| self.fixed.iter().find(|f| f.item == item))
            .and_then(|fixed| fixed.differs.get(property))
            .or_else(|| self.differs.get(property))
            .is_some_and(|versions| {
                versions.values().any(|default| {
                    value::same_form(self, property, &of(default))
                        == value::same_form(self, property, value)
                })
            })
    }

    /// Whether one version shows `value` by itself where another has nothing:
    /// what it says there is what the other means without a word.
    pub fn says_it_by_itself(&self, property: &str, value: &Value) -> bool {
        self.differs
            .get(property)
            .is_some_and(|versions| versions.values().any(|default| of(default) == Value::Unset))
            && self.on_one_version(None, property, value)
    }

    /// The properties a fixed item or this menu has when nobody touched it.
    pub fn untouched(&self, fixed: &str) -> Vec<(String, Value)> {
        self.fixed
            .iter()
            .find(|entry| entry.item == fixed)
            .map(|entry| {
                entry
                    .is
                    .iter()
                    .map(|(name, default)| (name.clone(), of(default)))
                    .collect()
            })
            .unwrap_or_default()
    }
}
