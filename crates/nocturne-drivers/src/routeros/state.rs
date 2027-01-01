//! A configuration as items, and what a command makes of it.
//!
//! Commands are played on it the way the router carries them out, so the same
//! code answers three questions: what will it look like after this change,
//! which item will a later line of the same change meet, and did the change do
//! what it was worked out to do.

use super::menus::{Menu, Untold, known};
use super::read::{self, Condition, Find, Handle, Line, Said};
use super::value::{self, Reader, Value, same_form};

/// One item, or the one set of properties of a menu that has no items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// How a configuration speaks of an item that is always there; `None` for
    /// one that was added.
    pub handle: Option<Handle>,
    /// In the order they were written.
    pub properties: Vec<(String, Value)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Item(Item),
    /// A line that takes away or moves. An export has none; what a person
    /// wrote may.
    Ask(Line),
    /// What could not be read, and why.
    Unread {
        line: Line,
        why: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Follows the entry wherever it goes; 0 until somebody needs it.
    pub id: usize,
    pub menu: String,
    pub what: What,
}

/// A whole configuration, or a part of one that somebody wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub entries: Vec<Entry>,
}

/// What an item is, whoever looks: its own word, or what the data says it is
/// when nobody said anything.
impl Item {
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.properties
            .iter()
            .find(|(other, _)| other == name)
            .map(|(_, value)| value)
    }

    fn put(&mut self, name: &str, value: Value) {
        match self.properties.iter_mut().find(|(other, _)| other == name) {
            Some((_, old)) => *old = value,
            None => self.properties.push((name.to_string(), value)),
        }
    }

    /// The fixed item of the data this is, if it is one.
    pub fn fixed<'a>(&self, menu: &'a Menu) -> Option<&'a str> {
        match self.handle.as_ref()? {
            Handle::Only => None,
            Handle::Word(word) => menu.fixed(word),
            Handle::Find(find) => match find.conditions.as_slice() {
                [Condition::Is(name, value)] => {
                    menu.fixed(&format!("[ find {name}={} ]", value.text()))
                }
                _ => None,
            },
        }
    }

    /// What a property is, said or not.
    pub fn is(&self, menu: &Menu, name: &str) -> Untold {
        if let Some(value) = self.get(name) {
            return Untold::Is(value.clone());
        }
        // What it is found by, it has.
        match &self.handle {
            Some(Handle::Find(find)) => {
                for condition in &find.conditions {
                    if let Condition::Is(other, value) = condition
                        && (other == name || other == "default-name" && name == "name")
                    {
                        return Untold::Is(value.clone());
                    }
                }
            }
            Some(Handle::Word(word))
                if menu.fixed(word).is_none()
                    && !word.starts_with('*')
                    && (name == "name" || menu.key.first().is_some_and(|key| key == name)) =>
            {
                return Untold::Is(Value::Is(word.clone()));
            }
            _ => {}
        }
        menu.untold(self.fixed(menu), name)
    }

    /// The same, in the form every way of writing it has in common. `None`:
    /// not known.
    pub fn form(&self, menu: &Menu, name: &str) -> Option<Value> {
        match self.is(menu, name) {
            Untold::Is(value) => Some(settle(same_form(menu, name, &value))),
            Untold::NotKnown => None,
        }
    }

    /// What makes this item itself, in a menu whose items have such a thing.
    pub fn key(&self, menu: &Menu) -> Option<String> {
        if menu.only {
            return Some(String::new());
        }
        if menu.key.is_empty() {
            return self.handle.as_ref().map(|handle| {
                format!(
                    "{:?}",
                    self.fixed(menu)
                        .map_or_else(|| format!("{handle:?}"), str::to_string)
                )
            });
        }
        let mut key = Vec::new();
        for name in &menu.key {
            let form = match self.form(menu, name) {
                Some(Value::Is(text)) => text,
                // A radio that is there has a name it was born with; one that
                // was made has the name it was given.
                _ if name == "default-name" => match self.form(menu, "name") {
                    Some(Value::Is(text)) => format!("name {text}"),
                    _ => String::new(),
                },
                _ => String::new(),
            };
            key.push(format!("{name}={form}"));
            if name == "default-name" && !form_is_name(&key) {
                break;
            }
        }
        Some(key.join(" "))
    }
}

fn form_is_name(key: &[String]) -> bool {
    key.last()
        .is_some_and(|last| last.starts_with("default-name=name "))
}

/// A property and what it has to be, ready to be held against many items.
pub struct Sought<'a> {
    menu: &'a Menu,
    name: &'a str,
    text: String,
    form: Value,
    reader: Reader<'a>,
}

impl<'a> Sought<'a> {
    pub fn new(menu: &'a Menu, name: &'a str, value: &Value) -> Sought<'a> {
        let reader = Reader::of(menu, name);
        Sought {
            menu,
            name,
            text: value.text().to_string(),
            form: settle(reader.form(value)),
            reader,
        }
    }

    pub fn is_in(&self, item: &Item) -> bool {
        match item.get(self.name) {
            // Most items are told from the one that is looked for by their
            // text, and a configuration may have thousands.
            Some(Value::Is(text)) if !text.is_empty() && !self.text.is_empty() => {
                *text == self.text
                    || !(self.reader.one_way(text) && self.reader.one_way(&self.text))
                        && settle(self.reader.form(&Value::Is(text.clone()))) == self.form
            }
            _ => item.form(self.menu, self.name).as_ref() == Some(&self.form),
        }
    }
}

/// Nothing and an empty value are the same to anybody who reads an export.
fn settle(value: Value) -> Value {
    match value {
        Value::Is(text) if text.is_empty() => Value::Unset,
        other => other,
    }
}

impl Entry {
    /// The entry as one line, for a tree of lines and for a person.
    pub fn render(&self) -> String {
        self.line().render()
    }

    pub fn line(&self) -> Line {
        let said = match &self.what {
            What::Unread { line, .. } | What::Ask(line) => return line.clone(),
            What::Item(Item {
                handle: None,
                properties,
            }) => Said::Add {
                properties: properties.clone(),
                before: None,
            },
            What::Item(Item {
                handle: Some(handle),
                properties,
            }) => Said::Set {
                item: handle.clone(),
                properties: properties.clone(),
            },
        };
        Line {
            menu: self.menu.clone(),
            said,
            text: String::new(),
        }
    }

    pub fn item(&self) -> Option<&Item> {
        match &self.what {
            What::Item(item) => Some(item),
            _ => None,
        }
    }
}

impl Config {
    /// Read an export, or what somebody wrote as a configuration.
    pub fn read(text: &str) -> Config {
        let mut config = Config::default();
        for line in read::read(text) {
            let menu = line.menu.clone();
            let what = match &line.said {
                Said::Unread(why) => What::Unread {
                    why: why.clone(),
                    line: line.clone(),
                },
                Said::Remove { .. } | Said::Move { .. } => What::Ask(line.clone()),
                Said::Add { properties, before } => {
                    if before.is_some() {
                        // Where it goes is part of what was asked for.
                        What::Ask(line.clone())
                    } else {
                        What::Item(Item {
                            handle: None,
                            properties: properties.clone(),
                        })
                    }
                }
                Said::Set { item, properties } => {
                    let data = known().menu(&menu);
                    let item = &config.by_name(&data, item);
                    // `set` of something this text made itself belongs to it.
                    if let [only] = config.found(&data, item).as_slice()
                        && let What::Item(known) = &mut config.entries[*only].what
                    {
                        for (name, value) in properties {
                            known.put(name, value.clone());
                        }
                        continue;
                    }
                    What::Item(Item {
                        handle: Some(item.clone()),
                        properties: properties.clone(),
                    })
                }
            };
            config.entries.push(Entry { id: 0, menu, what });
        }
        config
    }

    /// The number an export gives a built-in item is its place among all of
    /// them at that moment, and another one as soon as something is added. Its
    /// name stays.
    fn by_name(&self, menu: &Menu, handle: &Handle) -> Handle {
        let Handle::Word(word) = handle else {
            return handle.clone();
        };
        let added = self
            .of(&menu.menu)
            .into_iter()
            .filter(|at| self.item(*at).is_some_and(|item| item.handle.is_none()))
            .count();
        word.parse::<usize>()
            .ok()
            .and_then(|place| menu.numbered.get(place.checked_sub(added)?))
            .map_or_else(|| handle.clone(), |name| Handle::Word(name.clone()))
    }

    /// Play a command and give the items it is about, each on a line that
    /// spells them out: as they were, and as they are afterwards. A `set` or a
    /// `remove` names its item by whatever finds it, which says little to
    /// somebody who has to judge the line. Empty where that is not known.
    pub fn play_out(&mut self, command: &str) -> Vec<String> {
        let mut about = Vec::new();
        for line in read::read(command) {
            let menu = known().menu(&line.menu);
            let spell = |config: &Config, at: usize| -> Option<String> {
                let mut item = config.item(at)?.clone();
                for name in &menu.key {
                    if item.get(name).is_none()
                        && let Untold::Is(value) = item.is(&menu, name)
                    {
                        item.put(name, value);
                    }
                }
                let spelled = Line {
                    menu: line.menu.clone(),
                    said: Said::Add {
                        properties: item.properties,
                        before: None,
                    },
                    text: String::new(),
                };
                Some(spelled.render())
            };
            let items: Vec<usize> = match &line.said {
                Said::Set { item, .. } | Said::Remove { item } | Said::Move { item, .. } => {
                    self.found(&menu, item)
                }
                Said::Add { .. } | Said::Unread(_) => Vec::new(),
            };
            about.extend(items.iter().filter_map(|at| spell(self, *at)));
            if let Ok(at) = self.apply(&line)
                && !matches!(line.said, Said::Remove { .. })
            {
                about.extend(at.and_then(|at| spell(self, at)));
            }
        }
        about.dedup();
        about
    }

    /// Every entry on a line of its own.
    pub fn lines(&self) -> Vec<String> {
        self.entries.iter().map(Entry::render).collect()
    }

    /// The places of the items of a menu, in order.
    pub fn of(&self, menu: &str) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|at| self.entries[*at].menu == menu && self.entries[*at].item().is_some())
            .collect()
    }

    pub fn item(&self, at: usize) -> Option<&Item> {
        self.entries.get(at).and_then(Entry::item)
    }

    /// Whether an item is among those a `find` with these conditions answers.
    fn meets<'a>(menu: &'a Menu, conditions: &'a [Condition]) -> impl Fn(&Item) -> bool + 'a {
        let sought: Vec<Result<Sought<'a>, &'a str>> = conditions
            .iter()
            .filter_map(|condition| match condition {
                Condition::Is(name, value) => Some(Ok(Sought::new(menu, name, value))),
                // Every item of a configuration is the router's own, not one
                // it made for a while.
                Condition::Without(name) if name == "dynamic" => None,
                Condition::Without(name) => Some(Err(name.as_str())),
            })
            .collect();
        move |item| {
            sought.iter().all(|sought| match sought {
                Ok(sought) => sought.is_in(item),
                Err(name) => matches!(item.form(menu, name), None | Some(Value::Unset)),
            })
        }
    }

    /// The items that are always there and that this configuration, rightly,
    /// does not mention: a `find` sees them all the same.
    fn silent(&self, menu: &Menu) -> Vec<Item> {
        let said: Vec<&str> = self
            .of(&menu.menu)
            .into_iter()
            .filter_map(|at| self.item(at)?.fixed(menu))
            .collect();
        menu.silent()
            .filter(|item| !said.contains(item))
            .map(|item| Item {
                handle: Some(Handle::Word(item.to_string())),
                properties: Vec::new(),
            })
            .collect()
    }

    /// Everything a `find` answers, in the order it does: the places, and
    /// `None` for an item that is there but not mentioned.
    pub fn answer(&self, menu: &Menu, conditions: &[Condition]) -> Vec<Option<usize>> {
        let meets = Self::meets(menu, conditions);
        let silent = self.silent(menu);
        let silent = silent.iter().filter(|item| meets(item)).map(|_| None);
        let said = self
            .of(&menu.menu)
            .into_iter()
            .filter(|at| self.item(*at).is_some_and(&meets));
        silent.chain(said.map(Some)).collect()
    }

    /// The places of the items a handle means. Only what this configuration
    /// mentions.
    pub fn found(&self, menu: &Menu, handle: &Handle) -> Vec<usize> {
        let all = || self.of(&menu.menu).into_iter();
        match handle {
            Handle::Only => all()
                .filter(|at| {
                    self.item(*at)
                        .is_some_and(|item| item.handle == Some(Handle::Only))
                })
                .collect(),
            Handle::Word(word) => {
                let fixed = menu.fixed(word);
                all()
                    .filter(|at| {
                        let Some(item) = self.item(*at) else {
                            return false;
                        };
                        if let Some(fixed) = fixed {
                            return item.fixed(menu) == Some(fixed);
                        }
                        // A number means a place in the list, which a
                        // configuration does not tell.
                        if word.chars().all(|c| c.is_ascii_digit()) || word.starts_with('*') {
                            return item.handle.as_ref() == Some(handle);
                        }
                        let by = if item.get("name").is_some() || menu.key.is_empty() {
                            "name"
                        } else {
                            menu.key.first().map_or("name", |key| {
                                if key == "default-name" { "name" } else { key }
                            })
                        };
                        item.is(menu, by) == Untold::Is(Value::Is(word.clone()))
                    })
                    .collect()
            }
            Handle::Find(find) => {
                let fixed: Vec<usize> = all()
                    .filter(|at| {
                        self.item(*at)
                            .and_then(|item| item.handle.as_ref())
                            .is_some_and(|other| other == handle)
                    })
                    .collect();
                if !fixed.is_empty() {
                    return fixed;
                }
                let meets = Self::meets(menu, &find.conditions);
                let found: Vec<usize> = all()
                    .filter(|at| self.item(*at).is_some_and(&meets))
                    .collect();
                match find.index {
                    Some(index) => found.get(index).copied().into_iter().collect(),
                    None => found,
                }
            }
        }
    }

    /// Where a new item of a menu goes: behind the last one of its menu, or
    /// where an export would print the menu.
    fn end_of(&self, menu: &str) -> usize {
        if let Some(last) = self.entries.iter().rposition(|entry| entry.menu == menu) {
            return last + 1;
        }
        let Some(place) = known().place(menu) else {
            return self.entries.len();
        };
        self.entries
            .iter()
            .rposition(|entry| {
                known()
                    .place(&entry.menu)
                    .is_some_and(|other| other < place)
            })
            .map_or(0, |at| at + 1)
    }

    /// The one item a handle means, where the router would do what the line
    /// says. `Ok(None)`: an item that is there but that this does not mention.
    fn one(&self, menu: &Menu, handle: &Handle) -> Result<Option<usize>, String> {
        if let Handle::Find(find) = handle {
            let counted = self.counted(menu, find)?;
            if let Some(answer) = counted {
                return Ok(answer);
            }
        }
        match self.found(menu, handle).as_slice() {
            [at] => Ok(Some(*at)),
            [] => match handle {
                Handle::Word(word) if menu.fixed(word).is_some() => Ok(None),
                Handle::Only => Ok(None),
                _ => Err("this configuration has no such item".into()),
            },
            several => Err(format!("{} items answer to that", several.len())),
        }
    }

    /// The answer to a `find` that says how many it must find.
    fn counted(&self, menu: &Menu, find: &Find) -> Result<Option<Option<usize>>, String> {
        let Some(count) = find.count else {
            return Ok(None);
        };
        let answer = self.answer(menu, &find.conditions);
        if answer.is_empty() && count == 1 {
            // An item that is always there and has nothing set on it is in no
            // export: a port, a service, a profile.
            return Ok(Some(None));
        }
        if answer.len() != count {
            return Err(format!(
                "{} items answer to that and not {count}",
                answer.len()
            ));
        }
        Ok(answer.get(find.index.unwrap_or(0)).copied())
    }

    /// Carry out one line, and say where the item it made or changed stands.
    /// `Err` says why what it does cannot be told.
    pub fn apply(&mut self, line: &Line) -> Result<Option<usize>, String> {
        let menu = known().menu(&line.menu);
        match &line.said {
            Said::Unread(why) => Err(why.clone()),
            Said::Add { properties, before } => {
                let at = match before {
                    Some(before) => match self.one(&menu, before)? {
                        Some(at) => at,
                        None => {
                            return Err(
                                "what it goes in front of is not in this configuration".into()
                            );
                        }
                    },
                    None => self.end_of(&line.menu),
                };
                let mut item = Item {
                    handle: None,
                    properties: Vec::new(),
                };
                for (name, value) in properties {
                    item.put(name, value.clone());
                }
                self.entries.insert(
                    at,
                    Entry {
                        id: 0,
                        menu: line.menu.clone(),
                        what: What::Item(item),
                    },
                );
                Ok(Some(at))
            }
            Said::Set { item, properties } => {
                let at = match self.one(&menu, item)? {
                    Some(at) => at,
                    None => {
                        let at = self.end_of(&line.menu);
                        self.entries.insert(
                            at,
                            Entry {
                                id: 0,
                                menu: line.menu.clone(),
                                what: What::Item(Item {
                                    handle: Some(standing(&menu, item)),
                                    properties: Vec::new(),
                                }),
                            },
                        );
                        at
                    }
                };
                self.set(&menu, at, properties);
                Ok(Some(at))
            }
            Said::Remove { item } => {
                let Some(at) = self.one(&menu, item)? else {
                    return Err("this configuration has no such item".into());
                };
                if self.item(at).is_some_and(|item| item.handle.is_some()) {
                    return Err("this item is always there".into());
                }
                let gone = self.entries.remove(at);
                if let Some(Untold::Is(Value::Is(name))) =
                    gone.item().map(|item| item.is(&menu, "name"))
                {
                    self.named(&menu, &name, GONE);
                }
                Ok(None)
            }
            Said::Move { item, before } => {
                let Some(from) = self.one(&menu, item)? else {
                    return Err("this configuration has no such item".into());
                };
                let to = match before {
                    Some(before) => self
                        .one(&menu, before)?
                        .ok_or("what it goes in front of is not in this configuration")?,
                    None => self.end_of(&line.menu),
                };
                if from == to {
                    return Ok(None);
                }
                let entry = self.entries.remove(from);
                self.entries
                    .insert(if from < to { to - 1 } else { to }, entry);
                Ok(None)
            }
        }
    }

    fn set(&mut self, menu: &Menu, at: usize, properties: &[(String, Value)]) {
        let Some(item) = self.item(at) else { return };
        let old = item.is(menu, "name");
        let What::Item(item) = &mut self.entries[at].what else {
            return;
        };
        for (name, value) in properties {
            let untold = menu.untold(item.fixed(menu), name);
            // What is back to what it is without saying it, an export does not
            // say.
            let silent = match &untold {
                Untold::Is(default) => {
                    settle(same_form(menu, name, default)) == settle(same_form(menu, name, value))
                }
                Untold::NotKnown => *value == Value::Unset,
            };
            if silent && !(name == "name" && item.handle.is_none()) {
                item.properties.retain(|(other, _)| other != name);
            } else {
                item.put(name, value.clone());
            }
        }
        if properties.iter().any(|(name, _)| name == "action")
            && let Untold::Is(Value::Is(action)) = item.is(menu, "action")
        {
            item.properties
                .retain(|(name, _)| !menu.beside(name, &action));
        }
        let new = item.is(menu, "name");
        if let (Untold::Is(Value::Is(old)), Untold::Is(Value::Is(new))) = (old, new)
            && old != new
        {
            self.named(menu, &old, &new);
        }
        // An item that is always there and has nothing set on it is not in an
        // export.
        if self
            .item(at)
            .is_some_and(|item| item.handle.is_some() && item.properties.is_empty())
        {
            self.entries.remove(at);
        }
    }

    /// An item got another name (or none: `*`), and everything that names it
    /// follows, as on the router.
    fn named(&mut self, menu: &Menu, old: &str, new: &str) {
        let Some(kind) = menu.kind.as_deref() else {
            return;
        };
        if known().by_word.contains(kind) {
            return;
        }
        for entry in &mut self.entries {
            let What::Item(item) = &mut entry.what else {
                continue;
            };
            for (name, value) in &mut item.properties {
                let Value::Is(text) = value else { continue };
                if !names_a(name, kind) {
                    continue;
                }
                let parts: Vec<String> = text
                    .split(',')
                    .map(|part| {
                        let (not, bare) = match part.strip_prefix('!') {
                            Some(bare) => ("!", bare),
                            None => ("", part),
                        };
                        if bare == old {
                            format!("{not}{new}")
                        } else {
                            part.to_string()
                        }
                    })
                    .collect();
                *text = parts.join(",");
            }
        }
    }
}

/// What a property holds that names something that went, the way version 7
/// prints it. Any number does.
const GONE: &str = "*0";

/// Whether a property may name a thing of this kind.
pub fn names_a(property: &str, kind: &str) -> bool {
    known()
        .names
        .get(property)
        .is_some_and(|kinds| kinds.iter().any(|other| other == kind))
}

/// How an export speaks of an item that a counted `find` or a name meant.
fn standing(menu: &Menu, handle: &Handle) -> Handle {
    let Handle::Find(find) = handle else {
        return handle.clone();
    };
    for condition in &find.conditions {
        if let Condition::Is(name, value) = condition {
            if name == "default-name" || name == "default" {
                return Handle::Find(Find {
                    conditions: vec![condition.clone()],
                    ..Find::default()
                });
            }
            if name == "name" || menu.key.first() == Some(name) {
                return Handle::Word(value.text().to_string());
            }
        }
    }
    Handle::Find(Find {
        conditions: find.conditions.clone(),
        ..Find::default()
    })
}

/// A line for a person: letters as letters, without the counting.
pub fn readable(line: &Line) -> String {
    let mut line = line.clone();
    let plain = |handle: &mut Handle| {
        if let Handle::Find(find) = handle {
            find.count = None;
            find.index = None;
            find.conditions.retain(
                |condition| !matches!(condition, Condition::Without(name) if name == "dynamic"),
            );
        }
    };
    match &mut line.said {
        Said::Add { before, .. } => before.iter_mut().for_each(plain),
        Said::Set { item, .. } | Said::Remove { item } => plain(item),
        Said::Move { item, before } => {
            plain(item);
            before.iter_mut().for_each(plain);
        }
        Said::Unread(_) => {}
    }
    value::shown(&line.render())
}
