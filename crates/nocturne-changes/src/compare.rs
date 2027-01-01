//! Comparing a configuration with another one.
//!
//! Rendered text is the wrong thing to compare: a device puts a new `vlan 30`
//! among the other VLANs while the prediction appends it at the end, and
//! nobody would call that a difference. What matters is the set of lines and
//! the section each one is in, so that is what is compared — and what is
//! reported when they differ. A line that names a port is the same line
//! however the port is spelled: a switch keeps `interface fa0/1` in one place
//! as `FastEthernet0/1` and in another as `Fa0/1`. And it is the same line in
//! whatever words a device writes it ([`wording`]): `eq 80` and `eq www`.
//!
//! [`explain`] compares a device with what a change was to make of it, and
//! gives every difference one of six names. Three of them say that the change
//! did not do what it should have ([`Said::fails`]); the other three are a
//! device writing its configuration, which is its own business.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use nocturne_drivers::hier::{self, ConfigTree, Node, Place, Syntax};
use nocturne_drivers::ifname;
use nocturne_drivers::{lists, wording};
use nocturne_tools::secrets::cisco7_decode;

use crate::model::{Note, Said};
use crate::redact::Hider;
use crate::sections;

const TRUNK_ALLOWED: &str = "switchport trunk allowed vlan ";

/// A line of a configuration, by what every way to write it has in common.
#[derive(Clone, Debug)]
struct Line {
    /// The sections it sits in, the outermost first.
    within: Vec<String>,
    /// As it is written.
    text: String,
    /// The same, as the comparison knows them: what its section is known by.
    section: String,
    /// The header of a port, with nothing under it. That is no configuration:
    /// one device prints every port it has, another only those with a setting.
    empty_port: bool,
}

impl Line {
    /// With the sections it sits in.
    fn path(&self) -> String {
        path(&self.within, &self.text)
    }

    /// The header of the section it is a line of.
    fn open(&self) -> &str {
        self.within.last().map_or("", String::as_str)
    }

    /// The header of the outermost section it is about, its own if it opens
    /// one.
    fn top(&self) -> &str {
        self.within.first().unwrap_or(&self.text)
    }
}

fn path(within: &[String], text: &str) -> String {
    within
        .iter()
        .map(String::as_str)
        .chain([text])
        .collect::<Vec<_>>()
        .join(" / ")
}

/// What every spelling of a line of `section` has in common.
fn key(section: &str, text: &str) -> String {
    // The number of an entry says where it stands, which is compared on its
    // own: many releases print none, and the next free one is the device's.
    let text = if wording::list_of(section).is_some() {
        wording::numbered(text).1
    } else {
        text
    };
    let plain = wording::plain(section, text);
    match ifname::line_key(&plain).or_else(|| sections::family(&plain)) {
        Some(key) => key,
        None => plain.into_owned(),
    }
}

/// What a line is known by, with its sections.
fn known(section: &str, key: &str) -> String {
    if section.is_empty() {
        key.to_string()
    } else {
        format!("{section} / {key}")
    }
}

type Lines = BTreeMap<String, Line>;

/// Every line of a configuration, each with the section it sits in.
fn lines_of(tree: &ConfigTree) -> Lines {
    fn walk(nodes: &[Node], within: &mut Vec<String>, section: &str, out: &mut Lines) {
        let open = within.last().cloned().unwrap_or_default();
        let trunk = allowed_vlans(nodes);
        let mut lists = match section {
            "" => lists::together(nodes),
            _ => BTreeMap::new(),
        };
        for (at, node) in nodes.iter().enumerate() {
            let mut text = Cow::Borrowed(node.text.trim());
            match lists.remove(&at) {
                Some(Some(all)) => text = Cow::Owned(all),
                // With the first of its kind.
                Some(None) => continue,
                None => {}
            }
            if let Some(whole) = &trunk
                && text.starts_with(TRUNK_ALLOWED)
            {
                // A long list stands on several lines, the others with `add`.
                match whole {
                    Some(whole) => text = Cow::Owned(whole.clone()),
                    // Every VLAN there is, which is what a device prints nothing for.
                    None => continue,
                }
            }
            if section.is_empty()
                && let Some(each) = lists::each_server(&text).filter(|each| each.len() > 1)
            {
                let trees = each.into_iter().map(|text| Node {
                    text,
                    children: Vec::new(),
                });
                walk(&trees.collect::<Vec<_>>(), within, section, out);
                continue;
            }
            let known = known(section, &key(&open, &text));
            within.push(text.to_string());
            walk(&node.children, within, &known, out);
            within.pop();
            let empty_port = node.children.is_empty()
                && ifname::header(&text)
                    .is_some_and(|header| header.verb.is_empty() && !ifname::is_made(&header.name));
            out.entry(known).or_insert_with(|| Line {
                within: within.clone(),
                text: text.into_owned(),
                section: section.to_string(),
                empty_port,
            });
        }
    }
    let mut lines = BTreeMap::new();
    walk(&tree.roots, &mut Vec::new(), "", &mut lines);
    lines
}

/// The VLANs a trunk carries, as one line, where these lines say so: `None`
/// within for all of them. Nothing where they are not understood.
fn allowed_vlans(nodes: &[Node]) -> Option<Option<String>> {
    let mut vlans = BTreeSet::new();
    let mut any = false;
    for node in nodes {
        let Some(list) = node.text.trim().strip_prefix(TRUNK_ALLOWED) else {
            continue;
        };
        any = true;
        let list = list.strip_prefix("add ").unwrap_or(list).trim();
        match list {
            "all" => return Some(None),
            "none" => {}
            list => vlans.extend(hier::parse_vlan_ranges(list)?),
        }
    }
    if !any {
        return None;
    }
    let vlans: Vec<u16> = vlans.into_iter().collect();
    Some((vlans != (1..=4094).collect::<Vec<u16>>()).then(|| {
        let list = match vlans.as_slice() {
            [] => "none".to_string(),
            vlans => hier::format_vlan_ranges(vlans),
        };
        format!("{TRUNK_ALLOWED}{list}")
    }))
}

/// The lines of `one` that `other` has not.
fn only_in<'a>(one: &'a Lines, other: &Lines) -> impl Iterator<Item = (&'a String, &'a Line)> {
    one.iter()
        .filter(|(key, line)| !line.empty_port && !other.contains_key(*key))
}

// ------------------------------------------------------------------ the order

/// Lines of which the order means something, by what they are in.
enum Ordered {
    /// The classes of a policy map: a packet takes the first that matches it,
    /// so the same classes in another order are another policy, and a check
    /// that called them "exactly what was predicted" would pass a change that
    /// sends voice to the wrong queue.
    Classes(Vec<String>),
    /// The entries of an access list: the first that matches decides.
    Entries(wording::List, Vec<String>),
}

/// Most things a device prints in an order of its own (a class map typed again
/// is printed after the others, and means the same). These it does not.
fn orders(tree: &ConfigTree) -> BTreeMap<String, Ordered> {
    let mut out = BTreeMap::new();
    for node in &tree.roots {
        let header = node.text.trim();
        if header.starts_with("policy-map ") {
            let classes = node
                .children
                .iter()
                .filter_map(|child| child.text.trim().strip_prefix("class "))
                .map(|class| class.trim().to_string())
                .collect();
            out.insert(header.to_string(), Ordered::Classes(classes));
        } else if node.children.is_empty()
            && let Some((number, entry)) = header
                .strip_prefix("access-list ")
                .and_then(|entry| entry.split_once(' '))
        {
            let name = format!("access-list {number}");
            if let Some(kind) = wording::list_of(&name)
                && let Ordered::Entries(_, entries) = out
                    .entry(name)
                    .or_insert_with(|| Ordered::Entries(kind, Vec::new()))
            {
                entries.push(entry.trim().to_string());
            }
        } else if let Some(kind) = wording::list_of(header) {
            let entries = node
                .children
                .iter()
                .map(|entry| wording::numbered(&entry.text).1.to_string())
                .collect();
            out.insert(header.to_string(), Ordered::Entries(kind, entries));
        }
    }
    out
}

/// What stands in another order: where, how it was to be, how it is.
fn other_order(expected: &ConfigTree, actual: &ConfigTree) -> Vec<(String, String, String)> {
    let common = |list: &[String], other: &[String]| -> Vec<String> {
        // What is on one side only is a difference of its own.
        list.iter()
            .filter(|class| other.contains(class))
            .cloned()
            .collect()
    };
    let found = orders(actual);
    let mut out = Vec::new();
    for (section, wanted) in orders(expected) {
        match (&wanted, found.get(&section)) {
            (Ordered::Classes(wanted), Some(Ordered::Classes(found))) => {
                let (wanted, found) = (common(wanted, found), common(found, wanted));
                if wanted != found {
                    let say =
                        |order: &[String]| format!("classes in the order {}", order.join(", "));
                    out.push((section, say(&wanted), say(&found)));
                }
            }
            (Ordered::Entries(kind, wanted), Some(Ordered::Entries(_, found))) => {
                let plain = |entries: &[String]| -> Vec<String> {
                    entries
                        .iter()
                        .map(|entry| wording::plain(&section, entry).into_owned())
                        .collect()
                };
                if let Some((first, second)) = turned(*kind, &plain(wanted), &plain(found)) {
                    out.push((
                        section,
                        format!("`{first}` in front of `{second}`"),
                        format!("`{second}` in front of `{first}`"),
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

/// Two entries of an access list that stand the other way round than they
/// should, and where that makes a difference.
fn turned(kind: wording::List, wanted: &[String], found: &[String]) -> Option<(String, String)> {
    let mut places: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (at, entry) in found.iter().enumerate().rev() {
        places.entry(entry).or_default().push(at);
    }
    // Where each entry is now; the same one twice is taken in turn.
    let now: Vec<(usize, &String)> = wanted
        .iter()
        .filter_map(|entry| Some((places.get_mut(entry.as_str())?.pop()?, entry)))
        .collect();
    if now.is_sorted_by_key(|(at, _)| *at) {
        return None;
    }
    // Most lists are in order, and the others short: a list of thousands of
    // entries is held against the nearest that is out of place.
    now.iter().enumerate().find_map(|(index, (at, entry))| {
        now[index + 1..]
            .iter()
            .find(|(later, other)| later < at && !wording::may_swap(kind, entry, other))
            .map(|(_, other)| ((*entry).clone(), (*other).clone()))
    })
}

// ------------------------------------------------------------ two of a kind

/// What is in `expected` but not on the device, and what is on the device but
/// was not expected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Differences {
    pub missing: Vec<String>,
    pub unexpected: Vec<String>,
}

impl Differences {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.unexpected.is_empty()
    }

    /// A sentence for a check's detail, listing at most `limit` lines of each.
    ///
    /// The lines that differ are as likely to be secrets as anything else in
    /// a configuration (a key somebody else changed is exactly what makes a
    /// device differ from its prediction), and this sentence ends up in a
    /// stored record, an event and a job log. So it names each line with its
    /// value hidden: which line differs is what a person needs, and the value
    /// is on the device and in the backup.
    pub fn describe(&self, limit: usize, hide: &Hider) -> String {
        let show = |label: &str, lines: &[String]| {
            if lines.is_empty() {
                return String::new();
            }
            format!("{label}: {}", quoted(lines, limit, hide))
        };
        [
            show("missing from the device", &self.missing),
            show("on the device but not predicted", &self.unexpected),
        ]
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("; ")
    }
}

/// The first `limit` of these lines, each with its value hidden, and how many
/// more there are.
pub(crate) fn quoted(lines: &[String], limit: usize, hide: &Hider) -> String {
    let shown: Vec<String> = lines
        .iter()
        .take(limit)
        .map(|line| format!("`{}`", hide.path(line)))
        .collect();
    match lines.len() - shown.len() {
        0 => shown.join(", "),
        more => format!("{} (and {more} more)", shown.join(", ")),
    }
}

/// Two configurations of one device, or the one it should have and the one it
/// has.
pub fn differences(expected: &ConfigTree, actual: &ConfigTree) -> Differences {
    let (wanted, found) = (lines_of(expected), lines_of(actual));
    let paths =
        |one: &Lines, other: &Lines| only_in(one, other).map(|(_, line)| line.path()).collect();
    let mut differences = Differences {
        missing: paths(&wanted, &found),
        unexpected: paths(&found, &wanted),
    };
    for (section, wanted, found) in other_order(expected, actual) {
        differences.missing.push(format!("{section} / {wanted}"));
        differences.unexpected.push(format!("{section} / {found}"));
    }
    differences
}

/// The same, from text.
pub fn differences_of(expected: &str, actual: &str, syntax: Syntax) -> Differences {
    differences(
        &ConfigTree::parse(expected, syntax),
        &ConfigTree::parse(actual, syntax),
    )
}

// ------------------------------------------------------- after a change

/// A difference between what a change was to make of a device and what the
/// device shows, with what it is called.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Difference {
    pub(crate) said: Said,
    /// The line as it was sent or predicted, or as the device has it where
    /// nobody asked for it.
    pub(crate) line: String,
    /// What the device has for it.
    pub(crate) now: Option<String>,
    pub(crate) why: Option<String>,
    /// In a part of the configuration the change was not about.
    pub(crate) elsewhere: bool,
    /// What the device can be asked about it.
    pub(crate) ask: Option<Ask>,
}

/// A line that is nowhere in the configuration a device prints, and that it may
/// have all the same.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ask {
    /// The header of the outermost section it sits in, nothing at the top
    /// level.
    pub(crate) section: String,
    /// The line itself.
    pub(crate) line: String,
    /// Every section it sits in, the outermost first.
    within: Vec<String>,
    /// What it is known by.
    key: String,
}

impl Ask {
    fn of(key: &str, line: &Line) -> Ask {
        Ask {
            section: line.within.first().cloned().unwrap_or_default(),
            line: line.text.clone(),
            within: line.within.clone(),
            key: key.to_string(),
        }
    }

    /// Whether the configuration with its defaults has this line, `None` where
    /// it says nothing about it: nothing at all is printed for its section.
    pub(crate) fn is_in(&self, shown: &Shown) -> Option<bool> {
        if shown.0.contains_key(&self.key) {
            return Some(true);
        }
        // What was switched off is on.
        let positive = self.line.strip_prefix("no ")?;
        let on = self.key.replace(&format!("no {positive}"), positive);
        shown.0.contains_key(&on).then_some(false)
    }
}

/// A part of a configuration with the defaults in it.
pub(crate) struct Shown(Lines);

impl Shown {
    pub(crate) fn of(text: &str, syntax: Syntax) -> Shown {
        Shown(lines_of(&ConfigTree::parse(text, syntax)))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What a line that may be a default is asked by, for a plan.
pub(crate) fn may_be_default(tree: &ConfigTree, commands: &[String], syntax: Syntax) -> Vec<Ask> {
    let there = lines_of(tree);
    sent(commands, syntax)
        .into_iter()
        .filter(|(key, line)| {
            !there.contains_key(key) && wording::may_be_default(line.open(), &line.text)
        })
        .map(|(key, line)| Ask::of(&key, &line))
        .collect()
}

/// The configuration of a device that has these lines although it prints none of
/// them: with them in it.
pub(crate) fn with_defaults(tree: &ConfigTree, has: &[Ask], syntax: Syntax) -> ConfigTree {
    let mut tree = tree.clone();
    for ask in has {
        let mut commands = ask.within.clone();
        commands.push(ask.line.clone());
        tree.apply(&commands, syntax);
    }
    tree
}

/// A prediction in the words of a device that has all of `has` and prints none
/// of it, and that holds some of the passwords sent to it already, encoded.
pub(crate) fn as_it_prints(predicted: &mut ConfigTree, base: &ConfigTree, has: &[Ask]) {
    fn walk(
        nodes: &mut Vec<Node>,
        open: &str,
        section: &str,
        change: &mut dyn FnMut(&str, &mut Node) -> bool,
    ) {
        nodes.retain_mut(|node| {
            let known = known(section, &key(open, node.text.trim()));
            let header = node.text.trim().to_string();
            let stays = change(&known, node);
            walk(&mut node.children, &header, &known, change);
            stays
        });
    }
    let (there, wanted) = (lines_of(base), lines_of(predicted));
    let mut encoded: BTreeMap<&str, &str> = BTreeMap::new();
    for (key, line) in only_in(&wanted, &there) {
        let held = there.iter().find(|(key, held)| {
            held.section == line.section
                && !wanted.contains_key(*key)
                && is_encoded(&line.text, &held.text, true)
        });
        if let Some((_, held)) = held {
            encoded.insert(key, &held.text);
        }
    }
    walk(&mut predicted.roots, "", "", &mut |known, node| {
        if let Some(held) = encoded.get(known) {
            node.text = held.to_string();
        }
        !has.iter().any(|ask| ask.key == known)
    });
}

/// Whether a device that has the configuration `base`, and `has` without
/// printing it, already is what every single one of these commands makes of it.
/// That the configuration is the same after all of them is not enough: a port
/// that is switched off and on again is what somebody wanted.
pub(crate) fn nothing_new(
    base: &ConfigTree,
    has: &[Ask],
    commands: &[String],
    syntax: Syntax,
) -> bool {
    let there = lines_of(base);
    let mut place = Place::default();
    commands.iter().all(|command| {
        let text = command.trim();
        place.end_by_itself(text, syntax);
        let mut within = place.open().to_vec();
        place.follow(text, syntax);
        if matches!(text, "exit" | "end" | "!") {
            return true;
        }
        if within.is_empty()
            && let Some(holds) = lists::holds(base, text)
        {
            return holds;
        }
        if hier::opens_section(text, syntax) {
            within = place.open().to_vec();
            within.pop();
        }
        let (mut section, mut open) = (String::new(), "");
        for header in &within {
            section = known(&section, &key(open, header));
            open = header;
        }
        let own = known(&section, &key(open, text));
        if there.contains_key(&own) || has.iter().any(|ask| ask.key == own) {
            return true;
        }
        // `no ip routing` on a device that does not print `ip routing` is one
        // that routes, and not one that has nothing to do.
        if let Some(positive) = text.strip_prefix("no ").filter(|positive| {
            hier::opens_section(positive, syntax) || wording::is_gone_when_absent(positive)
        }) {
            let takes = known(&section, &key(open, positive));
            return !there
                .range(takes.clone()..)
                .take_while(|(key, _)| key.starts_with(&takes))
                .any(|(_, line)| line.section == section);
        }
        // A port that prints nothing is there.
        ifname::header(text).is_some_and(|header| {
            header.verb.is_empty() && !ifname::is_made(&header.name) && within.is_empty()
        }) || there
            .values()
            .any(|held| held.section == section && is_encoded(text, &held.text, true))
    })
}

/// What a device has for one line that stands for many, where it has any: a
/// clause. What it has of them is no surprise any more.
fn written_for_each(
    line: &Line,
    extra: &mut Vec<(&String, &Line)>,
    found: &Lines,
) -> Option<String> {
    let start = wording::one_for_each(&line.text)?;
    let is_one = |other: &Line| other.section == line.section && other.text.starts_with(start);
    extra.retain(|(_, other)| !is_one(other));
    let lines = found.values().filter(|other| is_one(other)).count();
    (lines > 0).then(|| match lines {
        1 => "the device has one line for it".to_string(),
        lines => format!("the device has {lines} lines for it, one for each"),
    })
}

/// Which line that was sent, and that the device has, set the same as one that
/// is gone to another number: there is one of most settings, and no list of
/// those holds them all.
fn takes_its_place(gone: &Line, sent: &Lines, found: &Lines) -> Option<String> {
    sent.iter()
        .filter(|(key, line)| line.section == gone.section && found.contains_key(*key))
        .find(|(_, line)| wording::other_number(&gone.text, &line.text))
        .map(|(_, line)| line.text.clone())
}

/// The lines a change sends, each with the section it is typed in. Those that
/// take something away are not lines of a configuration but for the ones a
/// device prints.
fn sent(commands: &[String], syntax: Syntax) -> Lines {
    let mut place = Place::default();
    let mut out = Lines::new();
    for command in commands {
        let text = command.trim();
        place.end_by_itself(text, syntax);
        let mut within = place.open().to_vec();
        place.follow(text, syntax);
        if hier::opens_section(text, syntax) {
            within = place.open().to_vec();
            within.pop();
        }
        let mut section = String::new();
        let mut open = "";
        for header in &within {
            section = known(&section, &key(open, header));
            open = header;
        }
        if let Some(positive) = text.strip_prefix("no ") {
            out.remove(&known(&section, &key(open, positive)));
        }
        let line = Line {
            text: text.to_string(),
            section: section.clone(),
            empty_port: false,
            within: within.clone(),
        };
        out.insert(known(&section, &key(open, text)), line);
    }
    out
}

/// What is different on a device after a change (`after`) from what the change
/// was to make of it (`predicted`), and what each of it is.
///
/// `before`: what the device had; `commands`: what it was sent. Nothing is left
/// out: what is not understood has the name that fails the change.
pub(crate) fn explain(
    before: &ConfigTree,
    predicted: &ConfigTree,
    after: &ConfigTree,
    commands: &[String],
    syntax: Syntax,
) -> Vec<Difference> {
    let (predicted, roots) = lists::with_roots(predicted, after);
    let predicted = &predicted;
    let (old, wanted, found) = (lines_of(before), lines_of(predicted), lines_of(after));
    let sent = sent(commands, syntax);
    let mut extra: Vec<(&String, &Line)> = only_in(&found, &wanted)
        // It was sent and is there, whatever was expected to come of it.
        .filter(|(key, _)| old.contains_key(*key) || !sent.contains_key(*key))
        .collect();
    let mut out: Vec<Difference> = roots
        .into_iter()
        .map(|(typed, now)| Difference {
            said: Said::Worded,
            line: typed,
            now: Some(now),
            why: Some("the device worked the value out".into()),
            elsewhere: false,
            ask: None,
        })
        .collect();

    for (key, line) in only_in(&wanted, &found) {
        let was_there = old.contains_key(key);
        let open = line.open();
        let typed_here = |typed: &str| {
            sent.contains_key(&known(&line.section, typed)) || sent.contains_key(typed)
        };
        let mut difference = Difference {
            said: if was_there { Said::Lost } else { Said::Missing },
            line: line.path(),
            now: None,
            why: None,
            elsewhere: false,
            ask: None,
        };
        // Something else in its place that says the same.
        let other = extra.iter().position(|(key, other)| {
            other.section == line.section
                // A hash that was there before the change is not the one of what
                // was sent: the device has not taken it.
                && (is_encoded(&line.text, &other.text, was_there || old.contains_key(*key))
                    || !was_there && wording::worked_out(&line.text, &other.text))
        });
        if let Some(at) = other {
            let (_, other) = extra.remove(at);
            difference.said = Said::Worded;
            difference.now = Some(other.text.clone());
            if wording::worked_out(&line.text, &other.text) {
                difference.why = Some("the device worked the value out".into());
            }
        } else if let Some(typed) = wording::goes_with(open, &line.text, typed_here) {
            difference.said = Said::Worded;
            difference.why = Some(format!("it goes with `{typed}`"));
        } else if let Some(typed) = was_there
            .then(|| takes_its_place(line, &sent, &found))
            .flatten()
        {
            difference.said = Said::Worded;
            difference.why = Some(format!("`{typed}` takes its place"));
        } else if let Some(each) = (!was_there)
            .then(|| written_for_each(line, &mut extra, &found))
            .flatten()
        {
            difference.said = Said::Worded;
            difference.why = Some(each);
        } else if !was_there {
            difference.ask = Some(Ask::of(key, line));
            // Switched off, and nothing says that it is on: not every release
            // prints the `no`.
            if let Some(positive) = line.text.strip_prefix("no ")
                && wording::prints_negative(open, positive)
                && !found
                    .range(known(&line.section, positive)..)
                    .take_while(|(key, _)| key.starts_with(&known(&line.section, positive)))
                    .any(|(_, other)| other.section == line.section)
            {
                difference.said = Said::Default;
            }
        }
        out.push(difference);
    }

    // What was sent and is there, in words of the device's own. How a port is
    // spelled was settled before anything was sent.
    for (key, line) in &sent {
        let Some(now) = found.get(key) else { continue };
        let (typed, printed) = (
            wording::numbered(&line.text).1,
            wording::numbered(&now.text).1,
        );
        let spelling = ifname::line_key(typed);
        if typed == printed
            || spelling.is_some() && spelling == ifname::line_key(printed)
            || hier::opens_section(typed, syntax)
            || typed.starts_with(TRUNK_ALLOWED)
        {
            continue;
        }
        out.push(Difference {
            said: Said::Worded,
            line: line.path(),
            now: Some(now.text.clone()),
            why: None,
            elsewhere: false,
            ask: None,
        });
    }

    // What the change is about: each section it types in, and each it makes.
    let touched: HashSet<&str> = sent.values().map(Line::top).collect();
    let touched: HashSet<String> = touched.into_iter().map(|top| key("", top)).collect();
    let at_the_top = sent
        .values()
        .any(|line| line.within.is_empty() && !hier::opens_section(&line.text, syntax));
    for (known, line) in extra {
        let mut difference = Difference {
            said: Said::Added,
            line: line.path(),
            now: None,
            why: None,
            elsewhere: false,
            ask: None,
        };
        if old.contains_key(known) {
            difference.said = Said::Kept;
        } else if let Some(typed) =
            wording::came_with(sent.values().map(|line| line.text.as_str()), &line.path())
        {
            difference.why = Some(format!("it comes with `{typed}`"));
        } else {
            let is_section = !line.within.is_empty() || hier::opens_section(&line.text, syntax);
            difference.elsewhere = if is_section {
                !touched.contains(&key("", line.top()))
            } else {
                !at_the_top
            };
        }
        out.push(difference);
    }

    for (section, wanted, found) in other_order(predicted, after) {
        out.push(Difference {
            said: Said::Missing,
            line: format!("{section} / {wanted}"),
            now: Some(found),
            why: None,
            elsewhere: false,
            ask: None,
        });
    }
    with_their_sections(out)
}

/// Whether nothing is left on a device of what it was sent: no line it has now
/// and did not have `before` is one of these commands, in whatever words.
pub(crate) fn nothing_left_of(
    commands: &[String],
    before: &str,
    now: &str,
    syntax: Syntax,
) -> bool {
    let [before, now] = [before, now].map(|text| lines_of(&ConfigTree::parse(text, syntax)));
    let sent = sent(commands, syntax);
    only_in(&now, &before).all(|(key, line)| {
        !sent.contains_key(key)
            && !sent.values().any(|typed| {
                typed.section == line.section
                    && (is_encoded(&typed.text, &line.text, false)
                        || wording::worked_out(&typed.text, &line.text))
            })
    })
}

/// A section that is there or not there as a whole is one difference, and not
/// one for each of its lines: a certificate has fifty.
fn with_their_sections(differences: Vec<Difference>) -> Vec<Difference> {
    let mut out: Vec<(Difference, usize)> = Vec::new();
    for difference in differences {
        let of = out.iter_mut().rev().find(|(section, _)| {
            section.said == difference.said
                && section.now.is_none()
                && section.why == difference.why
                && difference
                    .line
                    .strip_prefix(section.line.as_str())
                    .is_some_and(|rest| rest.starts_with(" / "))
        });
        match of {
            // Each line of it may be one the device has by default.
            Some((_, lines)) if difference.said != Said::Missing && difference.now.is_none() => {
                *lines += 1;
            }
            _ => out.push((difference, 0)),
        }
    }
    out.into_iter()
        .map(|(mut difference, lines)| {
            if lines > 0 {
                let of_it = match lines {
                    1 => "the line in it".to_string(),
                    lines => format!("the {lines} lines in it"),
                };
                difference.why = Some(match difference.why {
                    Some(why) => format!("with {of_it}; {why}"),
                    None => format!("with {of_it}"),
                });
            }
            difference
        })
        .collect()
}

/// The ways a line with a secret can be read: the words in front of the value,
/// how the value is written (`7`, `9`, nothing where it is the value itself),
/// the value, and what follows.
fn secrets_in<'a>(
    words: &'a [&'a str],
) -> Vec<(&'a [&'a str], Option<&'a str>, &'a str, &'a [&'a str])> {
    const BEFORE: &[&str] = &[
        "secret",
        "password",
        "key",
        "key-string",
        "md5",
        "pre-shared-key",
        "ascii",
    ];
    let is_type =
        |word: &str| matches!(word, "sha512") || word.len() <= 2 && word.parse::<u8>().is_ok();
    let mut out = Vec::new();
    for (at, word) in words.iter().enumerate() {
        if !BEFORE.contains(word) {
            continue;
        }
        let (before, rest) = words.split_at(at + 1);
        match rest {
            [kind, value, after @ ..] if is_type(kind) => {
                out.push((before, (*kind != "0").then_some(*kind), *value, after));
            }
            // `ntp authentication-key 1 md5 104D000A0618 7`
            [value, kind] if *word == "md5" && is_type(kind) => {
                out.push((before, (*kind != "0").then_some(*kind), *value, &[]));
            }
            [value, after @ ..] => out.push((before, None, *value, after)),
            [] => {}
        }
    }
    out
}

/// Whether `printed` is `typed` with its secret hashed or encoded by the
/// device: everything else in the two lines is the same. What can be decoded
/// is, and has to be the value that was sent. `before`: the line with the value
/// was there before the change, and only what can be proven changes its words.
fn is_encoded(typed: &str, printed: &str, before: bool) -> bool {
    // Lines with a secret are few, and this is asked for every pair of lines.
    if typed.split(' ').next() != printed.split(' ').next() {
        return false;
    }
    let plain = [wording::plain("", typed), wording::plain("", printed)];
    let [typed, printed] = [0, 1].map(|side| plain[side].split_whitespace().collect::<Vec<_>>());
    let printed = secrets_in(&printed);
    secrets_in(&typed).iter().any(|(start, kind, value, end)| {
        printed
            .iter()
            .filter(|(before, _, _, after)| before == start && after == end)
            .any(|(_, other, now, _)| {
                let clear = |kind: &Option<&str>, value: &str| match kind {
                    None => Some(value.to_string()),
                    Some("7") => cisco7_decode(value).ok(),
                    _ => None,
                };
                let hashed = match other {
                    Some("5") => now.starts_with("$1$") || now.starts_with("$5$"),
                    Some("sha512") => now.starts_with("$6$"),
                    Some("8") => now.starts_with("$8$") || now.starts_with("$nvp"),
                    Some("9") => now.starts_with("$9$") || now.starts_with("$14$"),
                    Some("4" | "6") => now.len() >= 16,
                    _ => false,
                };
                match (clear(kind, value), clear(other, now)) {
                    (Some(typed), Some(printed)) => typed == printed,
                    // Of a hash nobody can tell what it is of.
                    (Some(typed), None) => !before && hashed && typed != *now,
                    _ => false,
                }
            })
    })
}

/// The differences as a check keeps them, with the values in them hidden.
pub(crate) fn notes(differences: &[Difference], hide: &Hider) -> Vec<Note> {
    differences
        .iter()
        .map(|difference| Note {
            said: difference.said,
            line: hide.path(&difference.line),
            now: difference.now.as_ref().map(|now| hide.line(now)),
            why: difference.why.as_ref().map(|why| hide.text(why)),
            elsewhere: difference.elsewhere,
        })
        .collect()
}

/// What these notes come to in words: a clause for each name that is given,
/// with at most `limit` lines of each.
pub(crate) fn said(notes: &[Note], limit: usize) -> Vec<String> {
    let of = |said: Said, elsewhere: bool| -> Vec<&Note> {
        notes
            .iter()
            .filter(|note| note.said == said && note.elsewhere == elsewhere)
            .collect()
    };
    let list = |notes: &[&Note]| {
        let shown: Vec<String> = notes
            .iter()
            .take(limit)
            .map(|note| {
                let mut text = format!("`{}`", note.line);
                if let Some(now) = &note.now {
                    text.push_str(&format!(" is `{now}`"));
                }
                if let Some(why) = &note.why {
                    text.push_str(&format!(" ({why})"));
                }
                text
            })
            .collect();
        let more = match notes.len() - shown.len() {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        format!("{}{more}", shown.join(", "))
    };
    let lines = |notes: &[&Note]| match notes.len() {
        1 => "one line".to_string(),
        several => format!("{several} lines"),
    };
    let mut out = Vec::new();
    for (said, label) in [
        (Said::Missing, "missing from the device"),
        (
            Said::Lost,
            "gone from the device, and not because of a line of this change",
        ),
        (Said::Kept, "still on the device"),
    ] {
        let found = of(said, false);
        if !found.is_empty() {
            out.push(format!("{label}: {}", list(&found)));
        }
    }
    let worded = of(Said::Worded, false);
    if !worded.is_empty() {
        out.push(format!(
            "the device has {} in its own words: {}",
            lines(&worded),
            list(&worded)
        ));
    }
    let default = of(Said::Default, false);
    if !default.is_empty() {
        out.push(format!(
            "it does not print {}: {}",
            lines(&default),
            list(&default)
        ));
    }
    let added = of(Said::Added, false);
    if !added.is_empty() {
        out.push(format!(
            "on the device but not predicted, by its own doing: {}",
            list(&added)
        ));
    }
    let elsewhere = of(Said::Added, true);
    if !elsewhere.is_empty() {
        out.push(format!(
            "new elsewhere, in what this change is not about: {}",
            list(&elsewhere)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_is_not_a_difference_but_content_is() {
        let a = "vlan 10\n name Staff\nvlan 20\n name Guests\ninterface Gi0/1\n description x\n";
        let reordered =
            "interface Gi0/1\n description x\nvlan 20\n name Guests\nvlan 10\n name Staff\n";
        assert!(differences_of(a, reordered, Syntax::Ios).is_empty());

        let changed = "vlan 10\n name Staff\ninterface Gi0/1\n description y\n";
        let differences = differences_of(a, changed, Syntax::Ios);
        assert_eq!(
            differences.missing,
            vec![
                "interface Gi0/1 / description x",
                "vlan 20",
                "vlan 20 / name Guests"
            ]
        );
        assert_eq!(
            differences.unexpected,
            vec!["interface Gi0/1 / description y"]
        );
        let hide = Hider::for_patterns(&[]);
        assert!(
            differences
                .describe(2, &hide)
                .contains("missing from the device: `interface Gi0/1 / description x`"),
            "{}",
            differences.describe(2, &hide)
        );
        assert!(differences.describe(2, &hide).contains("and 1 more"));
    }

    #[test]
    fn a_line_is_the_same_however_the_port_in_it_is_spelled() {
        let typed = "interface fa0/1\n description to gi0/1\nmonitor session 1 source interface FastEthernet0/2\nrouter ospf 1\n passive-interface vlan 10\nrouter bgp 65001\n address-family ipv4 unicast\n  neighbor 10.0.0.2 activate\n";
        let printed = "interface FastEthernet0/1\n description to gi0/1\nrouter bgp 65001\n address-family ipv4\n  neighbor 10.0.0.2 activate\n exit-address-family\nrouter ospf 1\n passive-interface Vlan10\nmonitor session 1 source interface Fa0/2\n";
        assert_eq!(
            differences_of(typed, printed, Syntax::Ios),
            Differences::default()
        );
        // Another port is another line, and what somebody wrote about one is
        // text.
        let other = printed
            .replace("Vlan10", "Vlan11")
            .replace("to gi0/1", "to Gi0/1");
        let differences = differences_of(typed, &other, Syntax::Ios);
        assert_eq!(
            differences.missing,
            [
                "interface fa0/1 / description to gi0/1",
                "router ospf 1 / passive-interface vlan 10"
            ]
        );
        assert_eq!(
            differences.unexpected,
            [
                "interface FastEthernet0/1 / description to Gi0/1",
                "router ospf 1 / passive-interface Vlan11"
            ]
        );
    }

    #[test]
    fn a_port_with_nothing_on_it_is_no_difference_and_an_empty_section_that_was_made_is() {
        let all = "hostname SW1\ninterface GigabitEthernet0/1\ninterface GigabitEthernet0/2\n shutdown\ninterface Vlan30\nvlan 30\n";
        let differences = differences_of(all, "hostname SW1\n", Syntax::Ios);
        assert_eq!(
            differences.missing,
            [
                "interface GigabitEthernet0/2",
                "interface GigabitEthernet0/2 / shutdown",
                "interface Vlan30",
                "vlan 30"
            ]
        );
        assert!(
            differences_of("interface Gi0/1\n", "", Syntax::Ios).is_empty()
                && differences_of("", "interface Gi0/1\n", Syntax::Ios).is_empty()
        );
    }

    #[test]
    fn the_classes_of_a_policy_map_in_another_order_are_another_policy() {
        let policy = "class-map match-any VOICE\n match dscp ef\nclass-map match-any VIDEO\n match dscp af41\npolicy-map WAN\n class VOICE\n  priority percent 10\n class VIDEO\n  bandwidth percent 20\n class class-default\n  fair-queue\n";
        // Class maps printed in another order are the same configuration.
        let maps_moved = "class-map match-any VIDEO\n match dscp af41\nclass-map match-any VOICE\n match dscp ef\npolicy-map WAN\n class VOICE\n  priority percent 10\n class VIDEO\n  bandwidth percent 20\n class class-default\n  fair-queue\n";
        assert!(differences_of(policy, maps_moved, Syntax::Ios).is_empty());
        // The same classes in another order are not: video would be served
        // before voice is even looked at.
        let swapped = "class-map match-any VOICE\n match dscp ef\nclass-map match-any VIDEO\n match dscp af41\npolicy-map WAN\n class VIDEO\n  bandwidth percent 20\n class VOICE\n  priority percent 10\n class class-default\n  fair-queue\n";
        let differences = differences_of(policy, swapped, Syntax::Ios);
        assert_eq!(
            differences.missing,
            vec!["policy-map WAN / classes in the order VOICE, VIDEO, class-default"]
        );
        assert_eq!(
            differences.unexpected,
            vec!["policy-map WAN / classes in the order VIDEO, VOICE, class-default"]
        );
        // A class that is on one side only is reported as itself, and does
        // not make the others out of order.
        let added = policy.replace(
            " class class-default\n",
            " class CRITICAL\n  bandwidth percent 5\n class class-default\n",
        );
        let differences = differences_of(policy, &added, Syntax::Ios);
        assert!(differences.missing.is_empty(), "{differences:?}");
        assert_eq!(
            differences.unexpected,
            vec![
                "policy-map WAN / class CRITICAL",
                "policy-map WAN / class CRITICAL / bandwidth percent 5"
            ]
        );
    }

    #[test]
    fn a_line_that_differs_is_named_without_the_secret_in_it() {
        let planned = "enable secret 5 $1$old0$OldEnab1eHashOldEnab1e\nline vty 0 4\n password Pl4inLinePw\n transport input ssh\n";
        let found = "enable secret 5 $1$new0$NewEnab1eHashNewEnab1e\nline vty 0 4\n transport input ssh\nsnmp-server community Intrud3rRW RW\n";
        let sentence =
            differences_of(planned, found, Syntax::Ios).describe(8, &Hider::for_patterns(&[]));
        assert_eq!(
            sentence,
            "missing from the device: `enable secret 5 <hidden>`, `line vty 0 4 / password <hidden>`; \
             on the device but not predicted: `enable secret 5 <hidden>`, `snmp-server community <hidden> RW`"
        );
    }
}
