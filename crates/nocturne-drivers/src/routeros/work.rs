//! From one configuration to another, item by item: which commands, in which
//! order, and what could not be worked out.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::menus::{Menu, Untold, known};
use super::read::{Condition, Find, Handle, Line, Said};
use super::state::{Config, Entry, Item, Sought, What, names_a};
use super::value::{self, Value, same_form};

/// The longest line RouterOS 6 takes; version 7 takes more.
const LONGEST: usize = 4000;

/// What the wanted configuration is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// All there is: what it does not have goes.
    Exact,
    /// What has to be there. Nothing goes because it is not mentioned.
    Present,
}

/// The way from one configuration to another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    /// Each is one line for the router, in order.
    pub commands: Vec<String>,
    /// What is left as it is, and why: after these commands the configuration
    /// is not the wanted one in exactly these points.
    pub left: Vec<String>,
    /// What a person should know and what is no difference.
    pub notes: Vec<String>,
    /// The items that go, by name.
    pub gone: Vec<String>,
}

/// What is in one configuration and not in the other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Differences {
    pub missing: Vec<String>,
    pub unexpected: Vec<String>,
}

impl Differences {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.unexpected.is_empty()
    }
}

/// An item by what tells it from the others, for a person. Never a secret.
pub fn label(menu: &Menu, item: &Item) -> String {
    let say = |name: &str| match item.is(menu, name) {
        Untold::Is(Value::Is(text)) if !text.is_empty() => {
            let text = value::shown(&text);
            let short: String = text.chars().take(60).collect();
            let more = if short.len() < text.len() { "…" } else { "" };
            Some(format!("{name}={short}{more}"))
        }
        _ => None,
    };
    let mut parts: Vec<String> = menu.key.iter().filter_map(|name| say(name)).collect();
    if menu.key.is_empty() {
        parts.extend(say("comment"));
        for (name, _) in &item.properties {
            if name != "comment" && !secret(menu, name) && parts.len() < 7 {
                parts.extend(say(name));
            }
        }
    }
    if parts.is_empty() {
        parts.extend(item.handle.iter().filter_map(|handle| match handle {
            Handle::Word(word) => Some(word.clone()),
            _ => None,
        }));
    }
    format!("{} {}", menu.menu, parts.join(" "))
        .trim_end()
        .to_string()
}

fn secret(menu: &Menu, name: &str) -> bool {
    menu.secrets.contains_key(name)
        || [
            "password",
            "secret",
            "passphrase",
            "key",
            "source",
            "psk",
            "-script",
            "on-",
        ]
        .iter()
        .any(|word| name.contains(word) && name != "key-chain")
}

/// Whether a configuration shows the values an export of version 7 leaves out.
/// Where it does, one that is not there is not there.
fn shows_secrets(config: &Config) -> bool {
    config.entries.iter().any(|entry| {
        entry.item().is_some_and(|item| {
            let menu = known().menu(&entry.menu);
            menu.secrets
                .keys()
                .any(|name| item.get(name).is_some_and(|value| !value.text().is_empty()))
        })
    })
}

/// How two versions of one property compare.
enum Compared {
    Same,
    /// The router filled it in, or an export does not show it: nothing that
    /// can be told apart.
    Unseen,
    Other,
}

fn compared(menu: &Menu, name: &str, have: &Item, want: &Item) -> Compared {
    let (a, b) = (have.form(menu, name), want.form(menu, name));
    if a.is_some() && a == b {
        return Compared::Same;
    }
    let (said_a, said_b) = (have.get(name).is_some(), want.get(name).is_some());
    if said_a != said_b && (menu.filled.contains(name) || menu.secrets.contains_key(name)) {
        return Compared::Unseen;
    }
    Compared::Other
}

/// The properties either of two items mentions, in the order they are written.
fn either(have: &Item, want: &Item) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in want.properties.iter().chain(&have.properties) {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    names
}

fn alike(menu: &Menu, have: &Item, want: &Item) -> bool {
    either(have, want)
        .iter()
        .all(|name| !matches!(compared(menu, name, have, want), Compared::Other))
}

/// Which item of one list is which of another.
#[derive(Default)]
struct Matched {
    pairs: Vec<(usize, usize)>,
    /// Places in the second list with nothing in the first.
    new: Vec<usize>,
    /// And the other way round.
    gone: Vec<usize>,
}

/// Places of `have` in rising order that stand, in this order, for a longest
/// run of pairs which need not move.
fn longest_rising(places: &[usize]) -> BTreeSet<usize> {
    let mut best: Vec<(usize, Option<usize>)> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        let before = (0..i)
            .filter(|j| places[*j] < *place)
            .max_by_key(|j| best[*j].0);
        best.push((before.map_or(1, |j| best[j].0 + 1), before));
    }
    let mut kept = BTreeSet::new();
    let mut at = (0..places.len()).max_by_key(|i| best[*i].0);
    while let Some(i) = at {
        kept.insert(places[i]);
        at = best[i].1;
    }
    kept
}

/// A property an item mentions, as it is compared.
struct Mentioned<'a> {
    name: &'a str,
    form: Option<Value>,
    /// It says what would be so without a word.
    idle: bool,
    /// That only one of two mentions it tells nothing ([`Compared::Unseen`]).
    unseen: bool,
}

/// An item that was added, made ready to be held against many others. What
/// such items do not mention is the same for all of them, which those that
/// are always there cannot say.
struct Ready<'a> {
    /// By name.
    mentioned: Vec<Mentioned<'a>>,
    within: Vec<Option<Value>>,
    comment: Option<Value>,
}

impl<'a> Ready<'a> {
    fn of(menu: &Menu, item: &'a Item) -> Option<Ready<'a>> {
        if item.handle.is_some() {
            return None;
        }
        let blank = Item::default();
        let mut mentioned: Vec<Mentioned<'a>> = item
            .properties
            .iter()
            .map(|(name, _)| {
                let form = item.form(menu, name);
                Mentioned {
                    idle: form == blank.form(menu, name),
                    unseen: menu.filled.contains(name) || menu.secrets.contains_key(name),
                    name,
                    form,
                }
            })
            .collect();
        mentioned.sort_by_key(|mentioned| mentioned.name);
        Some(Ready {
            mentioned,
            within: menu
                .within
                .iter()
                .map(|name| item.form(menu, name))
                .collect(),
            comment: item
                .form(menu, "comment")
                .filter(|comment| *comment != Value::Unset),
        })
    }

    /// How many properties the two mention, and how many of those do not
    /// differ.
    fn held_against(&self, other: &Ready) -> (usize, usize) {
        let (mut a, mut b) = (
            self.mentioned.iter().peekable(),
            other.mentioned.iter().peekable(),
        );
        let (mut all, mut same) = (0, 0);
        loop {
            let alone = match (a.peek(), b.peek()) {
                (None, None) => return (all, same),
                (Some(_), None) => a.next(),
                (None, Some(_)) => b.next(),
                (Some(x), Some(y)) => match x.name.cmp(y.name) {
                    std::cmp::Ordering::Less => a.next(),
                    std::cmp::Ordering::Greater => b.next(),
                    std::cmp::Ordering::Equal => {
                        same += usize::from(x.form == y.form);
                        (a.next(), b.next());
                        None
                    }
                },
            };
            all += 1;
            same += usize::from(alone.is_some_and(|alone| alone.idle || alone.unseen));
        }
    }

    fn alike(&self, other: &Ready) -> bool {
        let (all, same) = self.held_against(other);
        all == same
    }

    /// Two that are alike have the same one.
    fn summary(&self) -> Vec<(&'a str, Option<Value>)> {
        self.mentioned
            .iter()
            .filter(|mentioned| !mentioned.idle && !mentioned.unseen)
            .map(|mentioned| (mentioned.name, mentioned.form.clone()))
            .collect()
    }
}

/// The largest table for the longest common run; beyond it rules that are
/// written twice may be taken for each other, which moves more than it must.
const TABLE: usize = 25_000_000;

/// Match the items of a menu. Both lists are in the order of their
/// configuration.
fn matched(menu: &Menu, have: &[&Item], want: &[&Item], mode: Mode) -> Matched {
    let mut out = Matched::default();
    let mut free: BTreeSet<usize> = (0..have.len()).collect();
    let mut open: BTreeSet<usize> = (0..want.len()).collect();

    // What makes an item itself. Two that share even that are told apart by
    // the rest, and in the end by their order.
    let mut keyed: HashMap<String, Vec<usize>> = HashMap::new();
    for (h, item) in have.iter().enumerate() {
        if let Some(key) = item.key(menu) {
            keyed.entry(key).or_default().push(h);
        }
    }
    for exactly in [true, false] {
        open.retain(|w| {
            let Some(places) = want[*w].key(menu).and_then(|key| keyed.get_mut(&key)) else {
                return true;
            };
            let found = places
                .iter()
                .position(|h| !exactly || alike(menu, have[*h], want[*w]));
            match found {
                Some(at) => {
                    let h = places.remove(at);
                    free.remove(&h);
                    out.pairs.push((h, *w));
                    false
                }
                None => true,
            }
        });
    }

    if menu.key.is_empty() && !menu.only {
        let a: Vec<Option<Ready>> = have.iter().map(|item| Ready::of(menu, item)).collect();
        let b: Vec<Option<Ready>> = want.iter().map(|item| Ready::of(menu, item)).collect();
        // A number for each summary, so that most pairs are told apart by it.
        let mut numbers = HashMap::new();
        let number_a = summed_up(&a, &mut numbers);
        let number_b = summed_up(&b, &mut numbers);
        let same = |h: usize, w: usize| match (&a[h], &b[w]) {
            (Some(one), Some(other)) => number_a[h] == number_b[w] && one.alike(other),
            _ => false,
        };

        // The same rule in the same order first, so that what was moved is
        // what has to move and not everything around it.
        let mut left: Vec<usize> = free.iter().copied().filter(|h| a[*h].is_some()).collect();
        let mut right: Vec<usize> = open.iter().copied().filter(|w| b[*w].is_some()).collect();
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        let begin = left
            .iter()
            .zip(&right)
            .take_while(|(h, w)| same(**h, **w))
            .count();
        pairs.extend(left.drain(..begin).zip(right.drain(..begin)));
        while let (Some(h), Some(w)) = (left.last(), right.last())
            && same(*h, *w)
        {
            pairs.extend(left.pop().zip(right.pop()));
        }
        if left.len() * right.len() <= TABLE {
            let wide = left.len() + 1;
            let mut longest = vec![0u32; wide * (right.len() + 1)];
            for w in (0..right.len()).rev() {
                for h in (0..left.len()).rev() {
                    longest[w * wide + h] = if same(left[h], right[w]) {
                        longest[(w + 1) * wide + h + 1] + 1
                    } else {
                        longest[(w + 1) * wide + h].max(longest[w * wide + h + 1])
                    };
                }
            }
            let (mut w, mut h) = (0, 0);
            while w < right.len() && h < left.len() {
                if same(left[h], right[w]) {
                    pairs.push((left[h], right[w]));
                    w += 1;
                    h += 1;
                } else if longest[(w + 1) * wide + h] >= longest[w * wide + h + 1] {
                    w += 1;
                } else {
                    h += 1;
                }
            }
        }
        // Then the same rule anywhere.
        let mut places: HashMap<usize, Vec<usize>> = HashMap::new();
        let taken: BTreeSet<usize> = pairs.iter().map(|(h, _)| *h).collect();
        for h in free.iter().filter(|h| !taken.contains(h)) {
            if let Some(number) = number_a[*h] {
                places.entry(number).or_default().push(*h);
            }
        }
        for (_, w) in &pairs {
            open.remove(w);
        }
        for w in &open {
            let Some(places) = number_b[*w].and_then(|number| places.get_mut(&number)) else {
                continue;
            };
            if let Some(at) = places.iter().position(|h| same(*h, *w)) {
                pairs.push((places.remove(at), *w));
            }
        }
        for (h, w) in &pairs {
            free.remove(h);
            open.remove(w);
        }
        out.pairs.append(&mut pairs);

        // And what is left may be a rule that was changed.
        if !menu.unknown {
            let often = |items: &[Option<Ready>]| -> HashMap<Value, usize> {
                let mut often = HashMap::new();
                for comment in items
                    .iter()
                    .flatten()
                    .filter_map(|item| item.comment.clone())
                {
                    *often.entry(comment).or_default() += 1;
                }
                often
            };
            let often = [often(&a), often(&b)];
            let mut candidates: Vec<(usize, usize, usize)> = Vec::new();
            for w in &open {
                for h in &free {
                    let (Some(one), Some(other)) = (&a[*h], &b[*w]) else {
                        continue;
                    };
                    let named = one.comment.as_ref().is_some_and(|comment| {
                        Some(comment) == other.comment.as_ref()
                            && often.iter().all(|often| often.get(comment) == Some(&1))
                    });
                    let score = match mode {
                        // What a person asks for is a rule of its own, unless
                        // they call it by the name of one that is there and
                        // take nothing from it.
                        Mode::Present => {
                            let keeps = have[*h]
                                .properties
                                .iter()
                                .all(|(name, _)| want[*w].get(name).is_some());
                            (one.within == other.within && named && keeps).then_some(1000)
                        }
                        Mode::Exact => likeness(one, other, named),
                    };
                    if let Some(score) = score {
                        candidates.push((score, *w, *h));
                    }
                }
            }
            candidates.sort_by_key(|(score, w, h)| (std::cmp::Reverse(*score), *w, *h));
            for (_, w, h) in candidates {
                if open.contains(&w) && free.contains(&h) {
                    open.remove(&w);
                    free.remove(&h);
                    out.pairs.push((h, w));
                }
            }
        }
    }
    out.new = open.into_iter().collect();
    out.gone = free.into_iter().collect();
    out.pairs.sort_by_key(|(_, w)| *w);
    out
}

/// The number of each summary; the same one has the same number.
fn summed_up<'a>(
    items: &[Option<Ready<'a>>],
    numbers: &mut HashMap<Vec<(&'a str, Option<Value>)>, usize>,
) -> Vec<Option<usize>> {
    items
        .iter()
        .map(|item| {
            let next = numbers.len();
            Some(*numbers.entry(item.as_ref()?.summary()).or_insert(next))
        })
        .collect()
}

/// How much two rules look like two versions of one. `None`: they are not.
/// `named`: both carry a comment that no other has.
fn likeness(one: &Ready, other: &Ready, named: bool) -> Option<usize> {
    if one.within != other.within {
        return None;
    }
    let (all, same) = one.held_against(other);
    let score = same * 100 / all.max(1);
    if named {
        Some(1000 + score)
    } else {
        (score >= 50).then_some(score)
    }
}

/// Where the same items are in another order, and how one says so.
fn disordered(menu: &Menu, pairs: &[(usize, usize)]) -> BTreeSet<usize> {
    if !menu.ordered {
        return BTreeSet::new();
    }
    let places: Vec<usize> = pairs.iter().map(|(h, _)| *h).collect();
    if places.is_sorted() {
        return BTreeSet::new();
    }
    let kept = longest_rising(&places);
    places.into_iter().filter(|h| !kept.contains(h)).collect()
}

fn items<'a>(config: &'a Config, menu: &str) -> (Vec<usize>, Vec<&'a Item>) {
    config
        .of(menu)
        .into_iter()
        .filter_map(|at| Some((at, config.item(at)?)))
        .unzip()
}

fn unread<'a>(config: &'a Config, menu: &str) -> Vec<(&'a Line, &'a str)> {
    config
        .entries
        .iter()
        .filter(|entry| entry.menu == menu)
        .filter_map(|entry| match &entry.what {
            What::Unread { line, why } => Some((line, why.as_str())),
            _ => None,
        })
        .collect()
}

/// Every menu either configuration has something in, in the order of an export.
fn menus_of(one: &Config, other: &Config) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in one.entries.iter().chain(&other.entries) {
        if seen.insert(&entry.menu) {
            names.push(entry.menu.clone());
        }
    }
    // One that is not known stays behind what it stood behind.
    let mut place = 0;
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    for name in &names {
        place = known().place(name).unwrap_or(place);
        places.insert(name.clone(), place);
    }
    names.sort_by_key(|name| places[name]);
    names
}

/// What differs between two configurations. Both are whole: what one has and
/// the other has not is a difference, and so is another order where the router
/// goes by it, and the same rule twice.
pub fn differences(expected: &Config, actual: &Config) -> Differences {
    let mut out = Differences::default();
    for name in menus_of(expected, actual) {
        let menu = known().menu(&name);
        let texts = |config: &Config| -> Vec<String> {
            config
                .entries
                .iter()
                .filter(|entry| entry.menu == name && entry.item().is_none())
                .map(Entry::render)
                .collect()
        };
        let (wanted, found) = (texts(expected), texts(actual));
        out.missing
            .extend(wanted.iter().filter(|text| !found.contains(text)).cloned());
        out.unexpected
            .extend(found.iter().filter(|text| !wanted.contains(text)).cloned());

        let (_, want) = items(expected, &name);
        let (_, have) = items(actual, &name);
        let matching = matched(&menu, &have, &want, Mode::Exact);
        let line = |item: &Item, only: Option<&BTreeSet<String>>| {
            let mut item = item.clone();
            if let Some(only) = only {
                item.properties.retain(|(name, _)| only.contains(name));
                let what = label(&menu, &item);
                let said: Vec<String> = item
                    .properties
                    .iter()
                    .map(|(name, value)| match value {
                        Value::Is(text) => {
                            format!("{name}={}", value::shown(&value::quote(text)))
                        }
                        Value::Unset => format!("!{name}"),
                        Value::Flag => name.clone(),
                    })
                    .collect();
                return (what, said.join(" "));
            }
            let entry = Entry {
                id: 0,
                menu: name.clone(),
                what: What::Item(item),
            };
            (value::shown(&entry.render()), String::new())
        };
        let differ = |have: &Item, want: &Item, out: &mut Differences| {
            // An export is silent about what the router's own version takes by
            // itself. Which version printed it is not known here.
            let unsure = |name: &String| {
                let (one, other) = match (have.get(name), want.get(name)) {
                    (Some(value), None) => (value, want),
                    (None, Some(value)) => (value, have),
                    _ => return false,
                };
                menu.on_one_version(other.fixed(&menu), name, one)
            };
            let other: BTreeSet<String> = either(have, want)
                .into_iter()
                .filter(|name| matches!(compared(&menu, name, have, want), Compared::Other))
                .filter(|name| !unsure(name))
                .collect();
            if other.is_empty() {
                return;
            }
            let what = label(&menu, want);
            for (item, list) in [(want, &mut out.missing), (have, &mut out.unexpected)] {
                let (_, said) = line(item, Some(&other));
                if said.is_empty() {
                    // It is the other side that says something here.
                    let names: Vec<&str> = other.iter().map(String::as_str).collect();
                    list.push(format!("{what}: no {}", names.join(", no ")));
                } else {
                    list.push(format!("{what}: {said}"));
                }
            }
        };
        for (h, w) in &matching.pairs {
            differ(have[*h], want[*w], &mut out);
        }
        for w in &matching.new {
            match &want[*w].handle {
                None => out.missing.push(line(want[*w], None).0),
                Some(handle) => differ(&untouched(handle), want[*w], &mut out),
            }
        }
        for h in &matching.gone {
            match &have[*h].handle {
                None => out.unexpected.push(line(have[*h], None).0),
                Some(handle) => differ(have[*h], &untouched(handle), &mut out),
            }
        }
        // The order is told once, by the items that stand elsewhere.
        for h in disordered(&menu, &matching.pairs) {
            if let Some((_, w)) = matching.pairs.iter().find(|(other, _)| *other == h) {
                let after = matching
                    .pairs
                    .iter()
                    .filter(|(_, other)| other < w)
                    .map(|(_, other)| label(&menu, want[*other]))
                    .next_back();
                let place = match after {
                    Some(after) => format!(
                        "behind `{}`",
                        after.strip_prefix(&name).unwrap_or(&after).trim()
                    ),
                    None => "first".to_string(),
                };
                out.missing
                    .push(format!("{} in its place, {place}", label(&menu, want[*w])));
            }
        }
    }
    out
}

/// An item that is always there, with nothing said about it.
fn untouched(handle: &Handle) -> Item {
    Item {
        handle: Some(handle.clone()),
        properties: Vec::new(),
    }
}

/// One thing to do.
#[derive(Clone, Debug)]
enum Step {
    Add {
        item: Item,
        /// The items of the wanted configuration that follow it, nearest first.
        place: Place,
    },
    Set {
        id: usize,
        properties: Vec<(String, Value)>,
    },
    /// Set something on an item that is always there and not mentioned.
    Touch {
        handle: Handle,
        properties: Vec<(String, Value)>,
    },
    Move {
        id: usize,
        place: Place,
    },
    Remove {
        id: usize,
    },
}

/// Where an item goes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// Its menu has no order, or it goes last.
    End,
    /// In front of the first of these that is there by then.
    Before(Vec<usize>),
}

struct Doing {
    menu: Cow<'static, Menu>,
    step: Step,
    /// What the item made or moved is called from then on.
    becomes: Option<usize>,
}

/// One thing to do, and what it has to wait for.
struct Waiting {
    doing: Doing,
    /// The thing it makes, by kind and name.
    makes: Option<(String, String)>,
    /// The things it names.
    needs: BTreeSet<(String, String)>,
    /// What was in its way when it was looked at last, if that is still so.
    behind: Option<usize>,
}

impl Waiting {
    fn new(doing: Doing) -> Waiting {
        let makes = match (&doing.step, &doing.menu.kind) {
            (Step::Add { item, .. }, Some(kind)) => match item.is(&doing.menu, "name") {
                Untold::Is(Value::Is(name)) => Some((kind.clone(), name)),
                _ => None,
            },
            _ => None,
        };
        let mut needs = BTreeSet::new();
        for (property, value) in properties_of(&doing.step) {
            for kind in known().names.get(property).into_iter().flatten() {
                for thing in things_in(value) {
                    needs.insert((kind.clone(), thing.to_string()));
                }
            }
        }
        // It may name itself, and does not wait for that.
        needs.retain(|thing| Some(thing) != makes.as_ref());
        Waiting {
            doing,
            makes,
            needs,
            behind: None,
        }
    }
}

struct Work<'a> {
    mode: Mode,
    state: Config,
    wanted: &'a Config,
    way: Way,
    next: usize,
    /// Items whose place is right, or will be when their turn comes.
    settled: BTreeSet<usize>,
    /// Items that are to be removed.
    going: BTreeSet<usize>,
    have_secrets: bool,
}

/// Work out the way from `running` to `wanted`.
pub fn work_out(running: &str, wanted: &str, mode: Mode) -> Way {
    let mut state = Config::read(running);
    for (at, entry) in state.entries.iter_mut().enumerate() {
        entry.id = at + 1;
    }
    let wanted = Config::read(wanted);
    let mut work = Work {
        mode,
        next: state.entries.len() + 1,
        have_secrets: shows_secrets(&state),
        state,
        wanted: &wanted,
        way: Way::default(),
        settled: BTreeSet::new(),
        going: BTreeSet::new(),
    };
    work.say_what_neither_shows();
    work.rename();
    let (doing, removing) = work.steps();
    work.going = removing
        .iter()
        .filter_map(|doing| match doing.step {
            Step::Remove { id } => Some(id),
            _ => None,
        })
        .collect();
    work.schedule(doing, removing);
    work.way
}

impl Work<'_> {
    /// Version 7 leaves passwords and keys out of what it exports. Where that
    /// is so on both sides, two accounts look the same that are not, and
    /// whoever reads that nothing differs has to know it.
    fn say_what_neither_shows(&mut self) {
        if self.have_secrets || shows_secrets(self.wanted) {
            return;
        }
        let silent = |config: &Config| -> Vec<(String, String)> {
            config
                .entries
                .iter()
                .filter_map(|entry| {
                    let (menu, item) = (&known().menu(&entry.menu), entry.item()?);
                    let missing = menu.secrets.iter().any(|(name, when)| {
                        item.get(name).is_none()
                            && match when.as_str() {
                                "always" => true,
                                "optional" | "harmless" | "generated" => false,
                                condition => holds(menu, item, condition),
                            }
                    });
                    let key = missing.then(|| item.key(menu)).flatten()?;
                    Some((format!("{} {key}", entry.menu), label(menu, item)))
                })
                .collect()
        };
        let wanted: BTreeSet<String> = silent(self.wanted)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let both: Vec<String> = silent(&self.state)
            .into_iter()
            .filter(|(key, _)| wanted.contains(key))
            .map(|(_, what)| what)
            .collect();
        let Some(first) = both.first() else {
            return;
        };
        let rest = match both.len() - 1 {
            0 => String::new(),
            1 => " and of 1 other entry".to_string(),
            more => format!(" and of {more} other entries"),
        };
        self.note(format!(
            "RouterOS 7 leaves passwords and keys out of what it exports: whether those of `{first}`{rest} are the same is not known."
        ));
    }

    fn leave(&mut self, text: String) {
        if !self.way.left.contains(&text) {
            self.way.left.push(text);
        }
    }

    fn note(&mut self, text: String) {
        if !self.way.notes.contains(&text) {
            self.way.notes.push(text);
        }
    }

    fn place_of(&self, id: usize) -> Option<usize> {
        self.state.entries.iter().position(|entry| entry.id == id)
    }

    fn by_id(&self, id: usize) -> Option<&Item> {
        self.place_of(id).and_then(|at| self.state.item(at))
    }

    /// Items that are always there can get another name, and everything that
    /// names them follows by itself. So that comes first, and the rest is
    /// compared with the new names.
    fn rename(&mut self) {
        for name in menus_of(&self.state.clone(), self.wanted) {
            let menu = known().menu(&name);
            if menu.unknown || menu.only {
                continue;
            }
            let (places, have) = items(&self.state, &name);
            let (_, want) = items(self.wanted, &name);
            let matching = matched(&menu, &have, &want, self.mode);
            let mut steps = Vec::new();
            for (h, w) in &matching.pairs {
                let (Some(Value::Is(_)), Some(handle)) = (want[*w].get("name"), &have[*h].handle)
                else {
                    continue;
                };
                if matches!(handle, Handle::Word(word) if menu.fixed(word).is_none()) {
                    continue;
                }
                if matches!(compared(&menu, "name", have[*h], want[*w]), Compared::Other)
                    && let Untold::Is(new) = want[*w].is(&menu, "name")
                {
                    steps.push((self.state.entries[places[*h]].id, new, true));
                }
            }
            // One that goes and one that comes may hold what only one can have:
            // the same VLAN on the same port. That is the same thing with
            // another name, and what names it follows.
            if self.mode == Mode::Exact && menu.key == ["name"] {
                let mut free = matching.gone.clone();
                for w in &matching.new {
                    let Some(at) = free.iter().position(|h| {
                        have[*h].handle.is_none() && rivals(&menu, want[*w])(have[*h])
                    }) else {
                        continue;
                    };
                    if let Untold::Is(new) = want[*w].is(&menu, "name") {
                        steps.push((self.state.entries[places[free.remove(at)]].id, new, false));
                    }
                }
            }
            for (id, new, must) in steps {
                let taken = self.state.entries.iter().any(|entry| {
                    entry.id != id
                        && entry.item().is_some_and(|item| {
                            let other = known().menu(&entry.menu);
                            other.kind.is_some()
                                && other.kind == menu.kind
                                && item.is(&other, "name") == Untold::Is(new.clone())
                        })
                });
                if taken && !must {
                    continue;
                }
                if taken {
                    let what = self
                        .by_id(id)
                        .map(|item| label(&menu, item))
                        .unwrap_or_default();
                    self.leave(format!(
                        "`{what}` is to be called `{}`, and something else has that name now: give that one another name first.",
                        value::shown(new.text())
                    ));
                    continue;
                }
                let step = Step::Set {
                    id,
                    properties: vec![("name".into(), new)],
                };
                self.send(&menu, step, None);
            }
        }
    }

    /// What has to be done in every menu, in the order of an export: what is
    /// made and changed, and apart from that what goes.
    fn steps(&mut self) -> (Vec<Doing>, Vec<Doing>) {
        let (mut doing, mut removing) = (Vec::new(), Vec::new());
        let before = self.state.clone();
        for name in menus_of(&before, self.wanted) {
            let menu = known().menu(&name);
            if !self.readable(&name) {
                continue;
            }
            let (places, have) = items(&before, &name);
            // What is asked for with a place of its own is an item like any other.
            let mut asked: BTreeMap<usize, &Handle> = BTreeMap::new();
            let mut want: Vec<Item> = Vec::new();
            for entry in self.wanted.entries.iter().filter(|e| e.menu == name) {
                match &entry.what {
                    What::Item(item) => want.push(item.clone()),
                    What::Ask(line) => match &line.said {
                        Said::Add {
                            properties,
                            before: Some(handle),
                        } if self.mode == Mode::Present => {
                            asked.insert(want.len(), handle);
                            want.push(Item {
                                handle: None,
                                properties: properties.clone(),
                            });
                        }
                        _ => self.asked(&menu, line, &mut doing, &mut removing),
                    },
                    What::Unread { .. } => {}
                }
            }
            let want: Vec<&Item> = want.iter().collect();
            let mut matching = matched(&menu, &have, &want, self.mode);
            if self.mode == Mode::Present {
                matching.gone.clear();
            }
            let id_of = |h: usize| before.entries[places[h]].id;

            if menu.unknown {
                let same = matching.new.is_empty()
                    && matching.gone.is_empty()
                    && disordered(&menu, &matching.pairs).is_empty()
                    && matching
                        .pairs
                        .iter()
                        .all(|(h, w)| alike(&menu, have[*h], want[*w]));
                if same {
                    continue;
                }
                self.note(format!(
                    "Nocturne does not know the menu `{name}`: its items are compared by everything they hold, and in their order."
                ));
            }

            let moved = disordered(&menu, &matching.pairs);
            let mut ids: Vec<Option<usize>> = vec![None; want.len()];
            for (h, w) in &matching.pairs {
                ids[*w] = Some(id_of(*h));
                if !moved.contains(h) || self.mode == Mode::Present {
                    self.settled.insert(id_of(*h));
                }
            }
            if self.mode == Mode::Present && !moved.is_empty() {
                let first = moved
                    .iter()
                    .next()
                    .map(|h| label(&menu, have[*h]))
                    .unwrap_or_default();
                self.note(format!(
                    "What is asked for stands in another order on the router (`{first}`, for one). It stays as it is: to change an order, give a configuration that has to be there exactly, or the `move` itself."
                ));
            }
            // New ones get their number now, so that others can be put in front
            // of them.
            for w in &matching.new {
                if want[*w].handle.is_none() {
                    ids[*w] = Some(self.next);
                    self.next += 1;
                }
            }

            let pairs: BTreeMap<usize, usize> =
                matching.pairs.iter().map(|(h, w)| (*w, *h)).collect();
            for w in 0..want.len() {
                let item = want[w];
                let following = || -> Vec<usize> {
                    if menu.ordered {
                        ids[w + 1..].iter().flatten().copied().collect()
                    } else {
                        Vec::new()
                    }
                };
                if let Some(h) = pairs.get(&w) {
                    let id = id_of(*h);
                    let properties = self.changes(&menu, have[*h], item);
                    if !properties.is_empty() {
                        doing.push(Doing {
                            menu: menu.clone(),
                            step: Step::Set { id, properties },
                            becomes: None,
                        });
                    }
                    if moved.contains(h) && self.mode == Mode::Exact {
                        doing.push(Doing {
                            menu: menu.clone(),
                            step: Step::Move {
                                id,
                                place: Place::Before(following()),
                            },
                            becomes: Some(id),
                        });
                    }
                    continue;
                }
                if let Some(handle) = &item.handle {
                    self.touch(&menu, handle, item, &mut doing);
                    continue;
                }
                if !self.can_be_made(&menu, item) {
                    continue;
                }
                let Some(place) = self.place(
                    &menu,
                    &before,
                    asked.get(&w).copied(),
                    following(),
                    || {
                        // In front of what follows the last one that is there.
                        let last = matching.pairs.iter().rfind(|(_, other)| *other < w)?;
                        places.get(last.0 + 1).map(|at| before.entries[*at].id)
                    },
                    item,
                ) else {
                    continue;
                };
                doing.push(Doing {
                    menu: menu.clone(),
                    step: Step::Add {
                        item: item.clone(),
                        place,
                    },
                    becomes: ids[w],
                });
            }
            for h in &matching.gone {
                let item = have[*h];
                if let Some(handle) = &item.handle {
                    // It is always there: what goes is what was set on it.
                    let properties = self.changes(&menu, item, &untouched(handle));
                    if !properties.is_empty() {
                        doing.push(Doing {
                            menu: menu.clone(),
                            step: Step::Set {
                                id: id_of(*h),
                                properties,
                            },
                            becomes: None,
                        });
                    }
                    continue;
                }
                removing.push(Doing {
                    menu: menu.clone(),
                    step: Step::Remove { id: id_of(*h) },
                    becomes: None,
                });
            }
        }
        removing.reverse();
        (doing, removing)
    }

    /// Whether a menu could be read on both sides. What stands in one that
    /// could not is not worked out, and that is said.
    fn readable(&mut self, name: &str) -> bool {
        let text = |lines: &[(&Line, &str)]| -> Vec<String> {
            lines.iter().map(|(line, _)| line.render()).collect()
        };
        let (have, want) = (unread(&self.state, name), unread(self.wanted, name));
        if have.is_empty() && want.is_empty() {
            return true;
        }
        if self.mode == Mode::Present && want.is_empty() {
            // Only what is asked for counts.
            if items(self.wanted, name).1.is_empty() {
                return true;
            }
        }
        if text(&have) == text(&want) {
            // The same on both sides, whatever it means, and so may the rest be.
            let menu = known().menu(name);
            let (_, a) = items(&self.state, name);
            let (_, b) = items(self.wanted, name);
            let matching = matched(&menu, &a, &b, Mode::Exact);
            if matching.new.is_empty()
                && matching.gone.is_empty()
                && matching
                    .pairs
                    .iter()
                    .all(|(h, w)| alike(&menu, a[*h], b[*w]))
            {
                return false;
            }
        }
        let (line, why) = want
            .first()
            .or(have.first())
            .copied()
            .unwrap_or_else(|| unreachable!("one of them is not empty"));
        let shown: String = line.render().chars().take(160).collect();
        let text = if name == "/" {
            format!("`{shown}` is left out: {why}.")
        } else {
            format!("`{shown}` cannot be read ({why}), so nothing in `{name}` is worked out.")
        };
        self.leave(text);
        false
    }

    /// Where a new item goes. `None`: nowhere that could be told, which is said.
    fn place(
        &mut self,
        menu: &Menu,
        before: &Config,
        asked: Option<&Handle>,
        following: Vec<usize>,
        behind: impl Fn() -> Option<usize>,
        item: &Item,
    ) -> Option<Place> {
        if let Some(handle) = asked {
            return match before.found(menu, handle).as_slice() {
                [at] => Some(Place::Before(vec![before.entries[*at].id])),
                found => {
                    self.leave(format!(
                        "`{}` is to go in front of something, and {} on the router: nothing is added.",
                        label(menu, item),
                        match found.len() {
                            0 => "that is not".to_string(),
                            many => format!("{many} items answer to that"),
                        }
                    ));
                    None
                }
            };
        }
        if !menu.ordered {
            return Some(Place::End);
        }
        if menu.unknown {
            if following.iter().any(|id| self.settled.contains(id)) {
                self.leave(format!(
                    "`{}` belongs in front of others, and whether `{}` takes an item in the middle is not known: it is not added.",
                    label(menu, item),
                    menu.menu
                ));
                return None;
            }
            return Some(Place::End);
        }
        if self.mode == Mode::Exact {
            return Some(Place::Before(following));
        }
        let there: Vec<usize> = following
            .into_iter()
            .filter(|id| self.settled.contains(id))
            .collect();
        if !there.is_empty() {
            return Some(Place::Before(there));
        }
        match behind() {
            Some(next) => Some(Place::Before(vec![next])),
            None => {
                if !before.of(&menu.menu).is_empty() {
                    self.note(format!(
                        "`{}` goes behind everything that is in `{}` already, and the router goes by the first that matches. To put it elsewhere, write `place-before=[find comment=\"…\"]` behind it, or give its neighbours with it.",
                        label(menu, item),
                        menu.menu
                    ));
                }
                Some(Place::End)
            }
        }
    }

    /// A line that is no item: something a person wants taken away or moved.
    fn asked(
        &mut self,
        menu: &Cow<'static, Menu>,
        line: &Line,
        doing: &mut Vec<Doing>,
        removing: &mut Vec<Doing>,
    ) {
        let text = super::state::readable(line);
        if self.mode == Mode::Exact {
            self.leave(format!(
                "`{text}` is something to do, and a configuration that is to be there exactly says what there is."
            ));
            return;
        }
        let one = |handle: &Handle| match self.state.found(menu, handle).as_slice() {
            [at] => Ok(self.state.entries[*at].id),
            [] => Err("nothing on the router answers to that".to_string()),
            many => Err(format!(
                "{} items answer to that, and it has to be one",
                many.len()
            )),
        };
        let found = match &line.said {
            Said::Remove { item } => one(item).map(|id| (id, None)),
            Said::Move { item, before } => one(item).and_then(|id| {
                let to = before.as_ref().map(&one).transpose()?;
                Ok((id, Some(to)))
            }),
            _ => return,
        };
        match found {
            Ok((id, None)) => {
                if self.by_id(id).is_some_and(|item| item.handle.is_some()) {
                    self.leave(format!("`{text}` is left out: this item is always there."));
                    return;
                }
                removing.push(Doing {
                    menu: menu.clone(),
                    step: Step::Remove { id },
                    becomes: None,
                });
            }
            Ok((id, Some(to))) => doing.push(Doing {
                menu: menu.clone(),
                step: Step::Move {
                    id,
                    place: to.map_or(Place::End, |to| Place::Before(vec![to])),
                },
                becomes: Some(id),
            }),
            Err(why) => self.leave(format!("`{text}` is left out: {why}.")),
        }
    }

    /// The properties to set on an item so that it is as it should be.
    fn changes(&mut self, menu: &Menu, have: &Item, want: &Item) -> Vec<(String, Value)> {
        let mut out = Vec::new();
        let action = |item: &Item| match item.is(menu, "action") {
            Untold::Is(action) => action.text().to_string(),
            Untold::NotKnown => String::new(),
        };
        let (before, after) = (action(have), action(want));
        for name in either(have, want) {
            let said = want.get(&name).is_some();
            if !said && self.mode == Mode::Present {
                continue;
            }
            if !said && menu.beside(&name, &after) {
                // It goes with the action it belongs to.
                continue;
            }
            let what = || {
                label(
                    menu,
                    if want.properties.is_empty() {
                        have
                    } else {
                        want
                    },
                )
            };
            match compared(menu, &name, have, want) {
                Compared::Same => continue,
                Compared::Unseen if menu.secrets.contains_key(&name) => {
                    if said {
                        // Whether it is another one cannot be seen, and it may
                        // be the very thing that is to change.
                        if let Some(value) = want.get(&name) {
                            out.push((name.clone(), value.clone()));
                        }
                        if !self.have_secrets {
                            self.note(format!(
                                "The router does not show the `{name}` of `{}`: it is set, and whether it was another one before is not known.",
                                what()
                            ));
                        }
                    } else {
                        // Nobody knows why it is missing there, and an empty
                        // one would let anybody in.
                        self.note(format!(
                            "`{}` keeps the `{name}` it has: the wanted configuration does not say one.",
                            what()
                        ));
                    }
                    continue;
                }
                Compared::Unseen if !said => continue,
                _ => {}
            }
            if let Some(value) = want.get(&name) {
                if value::dangling(value.text()) {
                    self.leave(format!(
                        "`{}` names something in `{name}` that was gone when that configuration was read: it stays as it is.",
                        what()
                    ));
                    continue;
                }
                out.push((name.clone(), value.clone()));
                continue;
            }
            // Nobody says it any more: back to what it is without a word.
            if have
                .get(&name)
                .is_some_and(|value| menu.says_it_by_itself(&name, value))
            {
                continue;
            }
            match want.is(menu, &name) {
                Untold::Is(value) if value != Value::Unset || !menu.stays.contains(&name) => {
                    out.push((name, value));
                }
                _ => self.leave(format!(
                    "`{}` has `{name}`, which the wanted configuration does not mention, and what RouterOS makes of it then is not the same on every version or not known: it stays as it is. Write it into the wanted configuration.",
                    what()
                )),
            }
        }
        if before != after && (self.mode == Mode::Exact || want.get("action").is_some()) {
            // What the router kept of an earlier time with this action would
            // be back.
            for name in menu.with_action.keys() {
                if want.get(name).is_none()
                    && menu.beside(name, &before)
                    && !menu.beside(name, &after)
                    && let Untold::Is(value @ Value::Is(_)) = want.is(menu, name)
                {
                    out.push((name.clone(), value));
                }
            }
        }
        out
    }

    /// Set something on an item no configuration mentions, because nothing was
    /// set on it so far.
    fn touch(
        &mut self,
        menu: &Cow<'static, Menu>,
        handle: &Handle,
        item: &Item,
        doing: &mut Vec<Doing>,
    ) {
        let blank = untouched(handle);
        let always = match handle {
            Handle::Only => true,
            Handle::Word(word) => {
                menu.fixed(word).is_some()
                    || menu.key.iter().any(|key| key == "default-name")
                    || menu.menu == "/queue interface"
                    || word.starts_with('*')
            }
            Handle::Find(find) => {
                blank.fixed(menu).is_some()
                    || matches!(find.conditions.as_slice(),
                        [Condition::Is(name, _)] if name == "default-name" || name == "default")
            }
        };
        if !always {
            let found = self.state.found(menu, handle).len();
            self.leave(format!(
                "`{} set` is left out: {} on the router.",
                label(menu, item),
                if found == 0 {
                    "there is no such item".to_string()
                } else {
                    format!("{found} items answer to that")
                }
            ));
            return;
        }
        let properties = self.changes(menu, &blank, item);
        if !properties.is_empty() {
            doing.push(Doing {
                menu: menu.clone(),
                step: Step::Touch {
                    handle: handle.clone(),
                    properties,
                },
                becomes: None,
            });
        }
    }

    /// Whether a new item says all it has to say.
    fn can_be_made(&mut self, menu: &Menu, item: &Item) -> bool {
        let what = label(menu, item);
        if let Some((name, _)) = item
            .properties
            .iter()
            .find(|(_, value)| value::dangling(value.text()))
        {
            self.leave(format!(
                "`{what}` is not made: in `{name}` it names something that was gone when that configuration was read."
            ));
            return false;
        }
        for (name, when) in &menu.secrets {
            if item.get(name).is_some() {
                continue;
            }
            let needed = match when.as_str() {
                "always" | "optional" => true,
                "harmless" => {
                    if !self.have_secrets {
                        self.note(format!(
                            "`{what}` is made without a `{name}`: the wanted configuration does not say one. If it had one, set it, or nothing will connect."
                        ));
                    }
                    continue;
                }
                "generated" => {
                    self.note(format!(
                        "`{what}` gets a `{name}` of the router's own making: the wanted configuration does not say one. Whoever knew the old one has to be given the new."
                    ));
                    continue;
                }
                condition => holds(menu, item, condition),
            };
            if needed {
                self.leave(format!(
                    "`{what}` is not made: its `{name}` is not known. RouterOS 7 leaves such values out of what it exports, and without it the item would be made with an empty one. Write `{name}=…` behind it, or `{name}=\"\"` if it has none."
                ));
                return false;
            }
        }
        true
    }

    /// Do everything, each thing when what it needs is there and nothing is in
    /// its way.
    fn schedule(&mut self, doing: Vec<Doing>, mut removing: Vec<Doing>) {
        let mut doing: Vec<Waiting> = doing.into_iter().map(Waiting::new).collect();
        // How many are still to come that make a thing of this kind and name.
        let mut coming: BTreeMap<(String, String), usize> = BTreeMap::new();
        for thing in doing.iter().filter_map(|waiting| waiting.makes.clone()) {
            *coming.entry(thing).or_default() += 1;
        }
        while !doing.is_empty() {
            let waits =
                |waiting: &Waiting| waiting.needs.iter().any(|thing| coming.contains_key(thing));
            let mut free = None;
            for (at, waiting) in doing.iter_mut().enumerate() {
                if waiting.behind.is_none() {
                    waiting.behind = self.in_the_way(&waiting.doing);
                }
                if waiting.behind.is_none() && !waits(waiting) {
                    free = Some(at);
                    break;
                }
            }
            if let Some(at) = free {
                self.go_on(&mut doing, &mut coming, at);
                continue;
            }
            // Something that goes anyway is in the way: it goes now.
            let blocking: BTreeSet<usize> =
                doing.iter().filter_map(|waiting| waiting.behind).collect();
            if let Some(at) = removing.iter().position(
                |going| matches!(going.step, Step::Remove { id } if blocking.contains(&id)),
            ) {
                let next = removing.remove(self.first_to_go(&removing, at));
                self.send(&next.menu, next.step, None);
                look_again(&mut doing);
                continue;
            }
            // Two that wait for each other, or for something that will not
            // move.
            if let Some(at) = doing.iter().position(|waiting| waiting.behind.is_none()) {
                self.go_on(&mut doing, &mut coming, at);
                continue;
            }
            let next = taken(&mut doing, &mut coming, 0);
            {
                let id = match &next.step {
                    Step::Set { id, .. } | Step::Move { id, .. } | Step::Remove { id } => Some(*id),
                    _ => None,
                };
                let item = match &next.step {
                    Step::Add { item, .. } => Some(item.clone()),
                    _ => id.and_then(|id| self.by_id(id)).cloned(),
                };
                let what = item
                    .map(|item| label(&next.menu, &item))
                    .unwrap_or_default();
                let other = self
                    .in_the_way(&next)
                    .and_then(|id| self.place_of(id))
                    .and_then(|at| {
                        let entry = &self.state.entries[at];
                        entry
                            .item()
                            .map(|item| label(&known().menu(&entry.menu), item))
                    })
                    .unwrap_or_default();
                self.leave(format!(
                    "`{what}` cannot become what is wanted while `{other}` is what it is: the router takes only one of the two, and they would have to change places. Do it in two changes."
                ));
            }
        }
        while !removing.is_empty() {
            let at = self.first_to_go(&removing, 0);
            let next = removing.remove(at);
            self.send(&next.menu, next.step, None);
        }
    }

    /// Do one of the things that wait, and see what it was in the way of.
    fn go_on(
        &mut self,
        doing: &mut Vec<Waiting>,
        coming: &mut BTreeMap<(String, String), usize>,
        at: usize,
    ) {
        let next = taken(doing, coming, at);
        // What is made or moved takes nothing out of the way.
        let clears = matches!(next.step, Step::Set { .. } | Step::Touch { .. });
        self.send(&next.menu, next.step, next.becomes);
        if clears {
            look_again(doing);
        }
    }

    /// What names something goes before the thing it names: where to begin, to
    /// get rid of one of these.
    fn first_to_go(&self, removing: &[Doing], mut at: usize) -> usize {
        let item = |at: usize| match removing[at].step {
            Step::Remove { id } => self.by_id(id),
            _ => None,
        };
        let mut seen = BTreeSet::from([at]);
        loop {
            let (Some(thing), Some(kind)) = (item(at), &removing[at].menu.kind) else {
                return at;
            };
            let Untold::Is(Value::Is(name)) = thing.is(&removing[at].menu, "name") else {
                return at;
            };
            let other = (0..removing.len()).find(|other| {
                !seen.contains(other)
                    && item(*other).is_some_and(|item| {
                        item.properties.iter().any(|(property, value)| {
                            names_a(property, kind) && mentions(value, &name)
                        })
                    })
            });
            match other {
                Some(other) => {
                    seen.insert(other);
                    at = other;
                }
                None => return at,
            }
        }
    }

    /// An item the router would not take next to this one.
    fn in_the_way(&self, doing: &Doing) -> Option<usize> {
        let (own, item) = match &doing.step {
            Step::Add { item, .. } => (None, item.clone()),
            Step::Set { id, properties } => {
                let mut item = self.by_id(*id)?.clone();
                for (name, value) in properties {
                    item.properties.retain(|(other, _)| other != name);
                    item.properties.push((name.clone(), value.clone()));
                }
                (Some(*id), item)
            }
            _ => return None,
        };
        let menu = &doing.menu;
        let rivals = rivals(menu, &item);
        let one_name = own.is_none() && menu.kind.as_deref() == Some("interface");
        for entry in &self.state.entries {
            let (Some(other), true) = (entry.item(), Some(entry.id) != own) else {
                continue;
            };
            if entry.menu == menu.menu && rivals(other) {
                return Some(entry.id);
            }
            // One name for all interfaces, whatever they are.
            if one_name {
                let theirs = known().menu(&entry.menu);
                if theirs.kind == menu.kind
                    && let (Untold::Is(Value::Is(a)), Untold::Is(Value::Is(b))) =
                        (item.is(menu, "name"), other.is(&theirs, "name"))
                    && a == b
                {
                    return Some(entry.id);
                }
            }
        }
        None
    }

    /// Conditions that find exactly this item, how many they find, and which
    /// of those it is.
    fn selector(&self, menu: &Menu, id: usize) -> Result<Handle, String> {
        let at = self.place_of(id).ok_or("it is gone already")?;
        let item = self.state.item(at).ok_or("it could not be read")?;
        match &item.handle {
            Some(Handle::Only) => return Ok(Handle::Only),
            // The router's own word or number for a thing that is always
            // there, as its export writes it.
            Some(Handle::Word(word)) if menu.fixed(word) == Some(word.as_str()) => {
                return Ok(Handle::Word(word.clone()));
            }
            _ => {}
        }
        let dynamic = Condition::Without("dynamic".into());
        let is = |name: &str| -> Option<Condition> {
            let Untold::Is(value) = item.is(menu, name) else {
                return None;
            };
            if menu.unknown && secret(menu, name)
                || menu.one_version.contains(name) && item.get(name).is_none()
            {
                return None;
            }
            value::condition(menu, name, &value)?;
            Some(Condition::Is(name.to_string(), value))
        };
        let count = |conditions: &[Condition]| self.state.answer(menu, conditions);
        // By what makes it itself, where that is enough.
        let keyed: Vec<Condition> = if item.handle.is_some() {
            match &item.handle {
                Some(Handle::Find(find)) => find.conditions.clone(),
                _ => menu
                    .key
                    .iter()
                    .filter_map(|name| is(name))
                    .take(1)
                    .collect(),
            }
        } else {
            menu.key.iter().filter_map(|name| is(name)).collect()
        };
        let mut conditions = keyed;
        conditions.push(dynamic.clone());
        if conditions.len() < 2 || count(&conditions).len() != 1 {
            conditions.pop();
            for (name, _) in &item.properties {
                if let Some(condition) = is(name)
                    && !conditions.contains(&condition)
                {
                    conditions.push(condition);
                }
            }
            conditions.push(dynamic);
        }
        let mut answer = count(&conditions);
        // Rules that hold all this one does and more: say that it has not.
        if answer.len() > 1 {
            let mut others: BTreeMap<String, Condition> = BTreeMap::new();
            for other in answer
                .iter()
                .flatten()
                .filter_map(|at| self.state.item(*at))
            {
                for (name, _) in &other.properties {
                    if item.form(menu, name) == Some(Value::Unset) && !secret(menu, name) {
                        others.insert(name.clone(), Condition::Without(name.clone()));
                    } else if menu.one_version.contains(name)
                        && item.get(name).is_none()
                        && let Untold::Is(value) = item.is(menu, name)
                    {
                        // This router has it, or the other one would not.
                        others.insert(name.clone(), Condition::Is(name.clone(), value));
                    }
                }
            }
            for condition in others.into_values() {
                let at = conditions.len() - 1;
                conditions.insert(at, condition);
            }
            answer = count(&conditions);
        }
        let index = answer
            .iter()
            .position(|found| *found == Some(at))
            .ok_or("it cannot be told from others")?;
        if answer.len() > 1 && !menu.ordered {
            // Where the router keeps no order, a number means nothing, unless
            // it does not matter which of them it is: they are all the same, or
            // they all go.
            let all_go = answer.iter().all(|found| {
                found.is_some_and(|at| self.going.contains(&self.state.entries[at].id))
            });
            let same = all_go
                || answer.iter().all(|found| {
                    found
                        .and_then(|at| self.state.item(at))
                        .is_some_and(|other| alike(menu, other, item) && alike(menu, item, other))
                });
            if !same {
                return Err(format!(
                    "{} items hold the same as far as RouterOS can look for it",
                    answer.len()
                ));
            }
        }
        Ok(Handle::Find(Find {
            count: Some(answer.len()),
            index: (answer.len() > 1).then_some(index),
            conditions,
        }))
    }

    /// Write one line, and do on the copy what it will do on the router.
    fn send(&mut self, menu: &Menu, step: Step, becomes: Option<usize>) {
        let (about, made) = match &step {
            Step::Add { item, .. } => (label(menu, item), true),
            Step::Touch { handle, .. } => (label(menu, &untouched(handle)), false),
            Step::Set { id, .. } | Step::Move { id, .. } | Step::Remove { id } => (
                self.by_id(*id)
                    .map(|item| label(menu, item))
                    .unwrap_or_default(),
                false,
            ),
        };
        let removes = matches!(step, Step::Remove { .. });
        let place = |work: &Self, place: &Place| -> Result<Option<Handle>, String> {
            let Place::Before(ids) = place else {
                return Ok(None);
            };
            ids.iter()
                .find(|id| work.settled.contains(id) && work.place_of(**id).is_some())
                .map(|id| work.selector(menu, *id))
                .transpose()
        };
        let said = match step {
            Step::Add {
                item,
                place: where_to,
            } => place(self, &where_to).map(|before| {
                // `!property` has to be said where a new item has one by itself.
                let blank = Item::default();
                let idle = |name: &str, value: &Value| {
                    *value == Value::Unset
                        && !matches!(blank.is(menu, name), Untold::Is(own) if own != Value::Unset)
                };
                Said::Add {
                    properties: item
                        .properties
                        .into_iter()
                        .filter(|(name, value)| !idle(name, value))
                        .collect(),
                    before,
                }
            }),
            Step::Set { id, properties } => self
                .selector(menu, id)
                .map(|item| Said::Set { item, properties }),
            Step::Touch { handle, properties } => Ok(Said::Set {
                item: counted(menu, &handle),
                properties,
            }),
            Step::Move {
                id,
                place: where_to,
            } => self.selector(menu, id).and_then(|item| {
                let before = place(self, &where_to)?;
                Ok(Said::Move { item, before })
            }),
            Step::Remove { id } => self.selector(menu, id).map(|item| Said::Remove { item }),
        };
        let said = match said {
            Ok(said) => said,
            Err(why) => {
                self.leave(format!("`{about}` stays as it is: {why}."));
                return;
            }
        };
        let line = Line {
            menu: menu.menu.clone(),
            said,
            text: String::new(),
        };
        let text = line.render();
        if text.len() > LONGEST {
            self.leave(format!(
                "`{about}` stays as it is: the line for it would have {} letters, and RouterOS 6 takes no more than 4096.",
                text.len()
            ));
            return;
        }
        match self.state.apply(&line) {
            Ok(at) => {
                if made && let (Some(at), Some(id)) = (at, becomes) {
                    self.state.entries[at].id = id;
                }
                if let Some(id) = becomes {
                    self.settled.insert(id);
                }
                // An item that was touched for the first time has an entry now.
                let free = self.next;
                for (offset, entry) in self
                    .state
                    .entries
                    .iter_mut()
                    .filter(|entry| entry.id == 0)
                    .enumerate()
                {
                    entry.id = free + offset;
                    self.next = free + offset + 1;
                }
                if removes {
                    self.way.gone.push(about);
                }
                self.way.commands.push(text);
            }
            Err(why) => self.leave(format!("`{about}` stays as it is: {why}.")),
        }
    }
}

/// How an item that is always there is spoken of when it is not mentioned:
/// found by its name and counted, or by the router's own number for it.
fn counted(menu: &Menu, handle: &Handle) -> Handle {
    let named = |name: &str, value: &Value| {
        Handle::Find(Find {
            conditions: vec![
                Condition::Is(name.to_string(), value.clone()),
                Condition::Without("dynamic".into()),
            ],
            count: Some(1),
            index: None,
        })
    };
    match handle {
        Handle::Word(word)
            if !word.starts_with('*') && !word.chars().all(|c| c.is_ascii_digit()) =>
        {
            let by = match menu.key.first().map(String::as_str) {
                None | Some("default-name") => "name",
                Some(key) => key,
            };
            named(by, &Value::Is(word.clone()))
        }
        Handle::Find(find) => match find.conditions.as_slice() {
            [Condition::Is(name, value)] => named(name, value),
            _ => handle.clone(),
        },
        other => other.clone(),
    }
}

/// Take one of the things that wait from the list.
fn taken(
    doing: &mut Vec<Waiting>,
    coming: &mut BTreeMap<(String, String), usize>,
    at: usize,
) -> Doing {
    let next = doing.remove(at);
    if let Some(thing) = next.makes
        && let Some(many) = coming.get_mut(&thing)
    {
        *many -= 1;
        if *many == 0 {
            coming.remove(&thing);
        }
    }
    next.doing
}

/// What was in the way of something may be gone, or something else by now.
fn look_again(doing: &mut [Waiting]) {
    for waiting in doing {
        waiting.behind = None;
    }
}

/// Whether the router takes only one of this item and another.
fn rivals<'a>(menu: &'a Menu, item: &Item) -> impl Fn(&Item) -> bool + use<'a> {
    let groups: Vec<Vec<Sought<'a>>> = menu
        .unique
        .iter()
        .filter_map(|together| {
            together
                .iter()
                .map(|name| match item.form(menu, name) {
                    Some(value @ Value::Is(_)) => Some(Sought::new(menu, name, &value)),
                    _ => None,
                })
                .collect()
        })
        .collect();
    move |other| {
        groups
            .iter()
            .any(|together| together.iter().all(|sought| sought.is_in(other)))
    }
}

fn properties_of(step: &Step) -> &[(String, Value)] {
    match step {
        Step::Add { item, .. } => &item.properties,
        Step::Set { properties, .. } | Step::Touch { properties, .. } => properties,
        _ => &[],
    }
}

/// What a value may name: a thing alone, in a list, negated, or as the interface
/// of a gateway (`10.0.0.1%ether1`).
fn things_in(value: &Value) -> impl Iterator<Item = &str> {
    value.text().split(',').flat_map(|part| {
        let part = part.trim_start_matches('!');
        let behind = part.split_once('%').map(|(_, name)| name);
        std::iter::once(part).chain(behind)
    })
}

fn mentions(value: &Value, thing: &str) -> bool {
    things_in(value).any(|other| other == thing)
}

/// A condition of the data: `when auth-method is pre-shared-key`,
/// `when authentication-types has psk`.
fn holds(menu: &Menu, item: &Item, condition: &str) -> bool {
    let words: Vec<&str> = condition.split_whitespace().collect();
    let ["when", name, how, value] = words.as_slice() else {
        return true;
    };
    match item.is(menu, name) {
        Untold::Is(is) => match *how {
            "is" => same_form(menu, name, &is).text() == *value,
            "not" => same_form(menu, name, &is).text() != *value,
            _ => is.text().split(',').any(|part| part.contains(value)),
        },
        Untold::NotKnown => false,
    }
}
