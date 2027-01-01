//! Every camera in one list, with the line that says what is not known.

pub mod habits;

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::DeviceRow;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppBuilder};
use nocturne_drivers::ifname;
use serde::{Deserialize, Serialize};

use crate::db::World;
use crate::model::{Camera, Kind, Shows, State, Through, mac};
use crate::place::{self, Place, Places, Reading, Where};
use crate::say::all::{Coverage, Group, coverage, group_of};
use crate::say::one::{self, Word};
use crate::search::{Known, last_opened};

pub const LIMIT: usize = 200;
pub const MOST: usize = 1_000;

/// What can be asked for. A filter this build does not know is refused and
/// not passed over: a list that ignores it shows cameras nobody asked for.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    /// Words typed into a search field.
    pub q: Option<String>,
    /// A building; empty for those without one.
    pub place: Option<String>,
    /// A switch, a box or a recorder, by its device id.
    pub on: Option<String>,
    pub kind: Option<Kind>,
    pub state: Option<State>,
    /// The first word of the sentence.
    pub word: Option<String>,
    /// A group of the counting line.
    pub group: Option<Group>,
    pub maker: Option<String>,
    pub tag: Option<String>,
    pub ids: Option<Vec<String>>,
    /// Names, numbers, addresses, MAC addresses or serial numbers as somebody
    /// pastes them. What fits nothing comes back in `fits_nothing`.
    pub any: Option<Vec<String>>,
    /// `place`, `number`, `name`, `address`, `switch`, `maker`, `state`; with
    /// a `-` before it the other way round.
    pub sort: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

/// One camera in the list (`docs/dev/spec-cameras.md`, "Methods").
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub device_id: String,
    /// What to send back with an edit.
    pub rev: i64,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    pub kind: Kind,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    /// Which of maker, model, serial and MAC only stand on a list or a label,
    /// and were never read from anything.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub written: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looks_at: Option<String>,
    /// How many pictures it has, where anybody knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<usize>,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shows: Vec<Shows>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hands_off: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<Through>,
    pub word: Word,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// When it was last asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// `Silent, last answer 17:42`.
    pub says: String,
    /// The whole sentence, for a ticket.
    pub sentence: String,
    pub tone: &'static str,
    #[serde(rename = "where")]
    pub place: Where,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Count {
    /// Empty for those that have none.
    pub value: String,
    pub count: usize,
}

/// A switch, a box or a recorder that cameras hang on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Carrier {
    pub device_id: String,
    pub name: String,
    /// The building of its cameras; empty where it is not known.
    pub building: String,
    /// `switch`, `box` or `recorder`.
    pub what: &'static str,
    pub count: usize,
}

/// What there is to filter by, with how many: the tree on the left.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Facets {
    pub places: Vec<Count>,
    pub on: Vec<Carrier>,
    pub kinds: Vec<Count>,
    pub words: Vec<Count>,
    pub states: Vec<Count>,
    pub makers: Vec<Count>,
    pub tags: Vec<Count>,
}

#[derive(Debug, Serialize)]
pub struct Listed {
    pub rows: Vec<Row>,
    /// How many there are behind the filter, not on this page.
    pub total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    pub reading: Reading,
    /// Of every camera, whatever is filtered; with the first page only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub facets: Option<Facets>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fits_nothing: Vec<String>,
}

/// One camera with everything a row is made of.
pub struct Seen<'a> {
    pub row: &'a DeviceRow,
    pub camera: &'a Camera,
    pub kind: Kind,
    pub place: Place,
    pub group: Group,
    pub state: one::State,
}

impl<'a> Seen<'a> {
    pub fn all(world: &'a World, places: &Places, now: i64) -> Vec<Seen<'a>> {
        world
            .cameras()
            .map(|row| {
                let camera = world.camera(&row.device.id);
                let place = places.get(&row.device.id);
                Seen {
                    row,
                    camera,
                    kind: Kind::of(&row.device).unwrap_or_default(),
                    group: group_of(camera, &place.shown),
                    state: one::state(row, camera, now),
                    place,
                }
            })
            .collect()
    }

    fn building(&self) -> &str {
        self.place
            .shown
            .building
            .as_ref()
            .map_or("", |building| building.name.as_str())
    }

    /// Who made it: what it said itself before what stands on a list.
    pub fn maker(&self) -> Option<&str> {
        self.fact(|facts| &facts.vendor)
            .or_else(|| self.camera.label.as_ref()?.maker.as_deref())
    }

    fn fact(&self, field: fn(&nocturne_drivers::model::Facts) -> &String) -> Option<&str> {
        self.row
            .state
            .facts
            .as_ref()
            .map(|facts| field(facts).as_str())
            .filter(|text| !text.is_empty())
    }

    /// The switch, box or recorder it is found under.
    fn on(&self, id: &str) -> bool {
        let shown = &self.place.shown;
        [&shown.switch, &shown.on_box]
            .into_iter()
            .flatten()
            .any(|port| port.device_id.as_deref() == Some(id))
            || self
                .camera
                .through
                .as_ref()
                .is_some_and(|through| through.recorder == id)
    }

    pub fn into_row(self, world: &World, now: i64) -> Row {
        let label = self.camera.label.clone().unwrap_or_default();
        let mut written = Vec::new();
        let mut known = |name: &'static str, read: Option<&str>, typed: Option<String>| {
            read.map(str::to_string).or_else(|| {
                if typed.is_some() {
                    written.push(name);
                }
                typed
            })
        };
        let maker = known("maker", self.fact(|facts| &facts.vendor), label.maker);
        let model = known("model", self.fact(|facts| &facts.model), label.model);
        let serial = known("serial", self.fact(|facts| &facts.serial), label.serial);
        let mac = known("mac", None, label.mac);
        let device = &self.row.device;
        let sentence = one::sentence(self.row, self.camera, &self.state, &self.place, now);
        Row {
            device_id: device.id.clone(),
            rev: world.rev(&device.id),
            name: device.name.clone(),
            number: self.camera.number,
            also: self.camera.also.clone(),
            kind: self.kind,
            state: self.camera.state,
            maker,
            model,
            serial,
            mac,
            written,
            address: Some(device.address.clone()).filter(|address| !address.is_empty()),
            looks_at: self.camera.looks_at.clone(),
            channels: match self.kind {
                Kind::Camera | Kind::Intercom => Some(self.camera.lenses.len().max(1)),
                // How many a recorder has, it says itself; nobody asked it yet.
                Kind::Recorder | Kind::Encoder => None,
            },
            tags: device.tags.clone(),
            shows: self.camera.shows.clone(),
            hands_off: self.camera.hands_off.is_some(),
            through: self.camera.through.clone(),
            word: self.state.word,
            since: self.state.since,
            at: self.state.at,
            says: self.state.says,
            sentence,
            tone: self.state.word.tone(),
            place: self.place.shown,
        }
    }
}

/// The order somebody walks past them: building, the order somebody wrote,
/// switch, port, name.
pub fn walking(a: &Seen<'_>, b: &Seen<'_>) -> Ordering {
    // Without a building they come last, as *Not known* does in the tree.
    let building = |seen: &Seen<'_>| {
        let name = seen.building();
        (name.is_empty(), name.to_lowercase())
    };
    building(a)
        .cmp(&building(b))
        .then_with(|| match (a.camera.order, b.camera.order) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then_with(|| by_port(a, b))
        .then_with(|| by_name(a, b))
}

fn by_port(a: &Seen<'_>, b: &Seen<'_>) -> Ordering {
    fn key(seen: &Seen<'_>) -> (bool, String, (String, Vec<u64>), String, (String, Vec<u64>)) {
        let port = |port: &Option<place::Port>| {
            port.as_ref().map_or_else(Default::default, |port| {
                (
                    port.name.to_lowercase(),
                    ifname::sort_key(port.port.as_deref().unwrap_or_default()),
                )
            })
        };
        let (switch, on_switch) = port(&seen.place.shown.switch);
        let (on_box, on_box_port) = port(&seen.place.shown.on_box);
        (
            switch.is_empty() && on_box.is_empty(),
            switch,
            on_switch,
            on_box,
            on_box_port,
        )
    }
    key(a).cmp(&key(b))
}

/// `Gate 2` before `Gate 10`.
fn by_name(a: &Seen<'_>, b: &Seen<'_>) -> Ordering {
    natural(&a.row.device.name).cmp(&natural(&b.row.device.name))
}

fn natural(text: &str) -> Vec<(String, u64)> {
    let mut parts = Vec::new();
    let mut letters = String::new();
    let mut digits = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                parts.push((
                    std::mem::take(&mut letters),
                    digits.parse().unwrap_or(u64::MAX),
                ));
                digits.clear();
            }
            letters.push(c);
        }
    }
    parts.push((letters, digits.parse().unwrap_or(0)));
    parts
}

const SORTS: [&str; 7] = [
    "place", "number", "name", "address", "switch", "maker", "state",
];

fn compare(key: &str, a: &Seen<'_>, b: &Seen<'_>) -> Ordering {
    let last = |text: Option<&str>| (text.is_none(), text.unwrap_or_default().to_lowercase());
    match key {
        "place" => walking(a, b),
        "number" => {
            let number = |seen: &Seen<'_>| (seen.camera.number.is_none(), seen.camera.number);
            number(a).cmp(&number(b)).then_with(|| by_name(a, b))
        }
        "name" => by_name(a, b),
        "switch" => by_port(a, b).then_with(|| by_name(a, b)),
        "maker" => last(a.maker())
            .cmp(&last(b.maker()))
            .then_with(|| by_name(a, b)),
        "address" => {
            let address = |seen: &Seen<'_>| {
                let text = &seen.row.device.address;
                (
                    text.is_empty(),
                    text.parse::<std::net::IpAddr>().ok(),
                    text.clone(),
                )
            };
            address(a).cmp(&address(b)).then_with(|| by_name(a, b))
        }
        // Trouble on top.
        "state" => {
            let rank = |seen: &Seen<'_>| match seen.state.word {
                Word::Silent => 0,
                Word::NotAsked => 1,
                Word::Answers => 2,
                Word::Off => 3,
            };
            rank(a).cmp(&rank(b)).then_with(|| walking(a, b))
        }
        // `list` refuses every other word.
        _ => Ordering::Equal,
    }
}

/// As [`facets`] counts them: `SÜD` and `Süd` are one building there, and the
/// filter behind that number has to show both.
fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Whether this is what somebody pasted: exactly, in any spelling.
fn is_called(seen: &Seen<'_>, text: &str, as_mac: Option<&String>) -> bool {
    let same = |known: &str| !known.is_empty() && same(known, text);
    let device = &seen.row.device;
    same(&device.name)
        || same(&device.address)
        || seen.camera.also.iter().any(|name| same(name))
        || seen
            .camera
            .number
            .is_some_and(|number| text.parse() == Ok(number))
        || seen
            .row
            .state
            .facts
            .as_ref()
            .is_some_and(|facts| same(&facts.serial))
        || seen.camera.label.as_ref().is_some_and(|label| {
            label.serial.as_deref().is_some_and(same)
                || (as_mac.is_some() && label.mac.as_ref() == as_mac)
        })
}

fn cursor(at: usize, seen: &Seen<'_>) -> String {
    format!("{at}:{}", seen.row.device.id)
}

/// Where to go on: after the camera the last page ended with, wherever it
/// stands now, or at the same count if it is gone.
fn after(cursor: &str, found: &[Seen<'_>]) -> AppResult<usize> {
    let (at, id) = cursor
        .split_once(':')
        .and_then(|(at, id)| Some((at.parse::<usize>().ok()?, id)))
        .ok_or_else(|| AppError::invalid("this is not a place in the list"))?;
    Ok(found
        .iter()
        .position(|seen| seen.row.device.id == id)
        .map_or(at, |position| position + 1))
}

pub async fn list(app: &App, params: Params) -> AppResult<Listed> {
    let world = World::load(app)?;
    let places = place::of_all(app, &world).await?;
    let now = now_ms();
    let all = Seen::all(&world, &places, now);

    let first = params.cursor.is_none();
    let coverage = first.then(|| {
        coverage(
            all.iter()
                .filter(|seen| seen.kind == Kind::Camera)
                .map(|seen| (seen.camera, &seen.place.shown)),
            &places.reading,
        )
    });
    let facets = first.then(|| facets(&all, &world));

    let mut fits_nothing = Vec::new();
    let any = match params.any {
        Some(any) if any.len() > MOST => {
            return Err(AppError::invalid(format!(
                "{} lines at once; {MOST} at most",
                any.len()
            )));
        }
        Some(any) => {
            let mut wanted = HashSet::new();
            for text in any {
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                let mut found = false;
                let as_mac = mac(text);
                for seen in all
                    .iter()
                    .filter(|seen| is_called(seen, text, as_mac.as_ref()))
                {
                    wanted.insert(seen.row.device.id.clone());
                    found = true;
                }
                if !found {
                    fits_nothing.push(text.to_string());
                }
            }
            Some(wanted)
        }
        None => None,
    };
    let ids: Option<HashSet<String>> = params.ids.map(|ids| ids.into_iter().collect());

    let query = params.q.unwrap_or_default();
    let query = query.trim();
    let mut found: Vec<Seen<'_>> = all
        .into_iter()
        .filter(|seen| {
            let device = &seen.row.device;
            ids.as_ref().is_none_or(|ids| ids.contains(&device.id))
                && any.as_ref().is_none_or(|any| any.contains(&device.id))
                && params
                    .place
                    .as_ref()
                    .is_none_or(|place| same(seen.building(), place.trim()))
                && params.on.as_ref().is_none_or(|on| seen.on(on))
                && params.kind.is_none_or(|kind| seen.kind == kind)
                && params.state.is_none_or(|state| seen.camera.state == state)
                && params
                    .word
                    .as_ref()
                    .is_none_or(|word| seen.state.word.as_str() == word)
                // The counting line is about cameras, and so is its filter.
                && params
                    .group
                    .is_none_or(|group| seen.group == group && seen.kind == Kind::Camera)
                && params.maker.as_ref().is_none_or(|maker| {
                    same(seen.maker().unwrap_or_default(), maker)
                })
                && params.tag.as_ref().is_none_or(|tag| {
                    device.tags.iter().any(|known| same(known, tag))
                })
        })
        .collect();

    let (key, backwards) = match params.sort.as_deref() {
        Some(sort) => (
            sort.trim_start_matches('-').to_string(),
            sort.starts_with('-'),
        ),
        None => ("place".into(), false),
    };
    // Before the sorting, so that a wrong one is refused for an empty list too.
    if !SORTS.contains(&key.as_str()) {
        return Err(AppError::invalid(format!(
            "the list is sorted by {}, not by `{key}`",
            SORTS.join(", ")
        )));
    }
    if query.is_empty() || params.sort.is_some() {
        if !query.is_empty() {
            found.retain(|seen| fit(seen, query).is_some());
        }
        found.sort_by(|a, b| {
            let order = compare(&key, a, b);
            if backwards { order.reverse() } else { order }
        });
    } else {
        let opened = last_opened(app);
        let mut fitting: Vec<(u32, Seen<'_>)> = found
            .into_iter()
            .filter_map(|seen| Some((fit(&seen, query)?, seen)))
            .collect();
        fitting.sort_by(|(fit_a, a), (fit_b, b)| {
            let at = |seen: &Seen<'_>| opened.get(&seen.row.device.id).copied();
            fit_a
                .cmp(fit_b)
                .then_with(|| at(b).cmp(&at(a)))
                .then_with(|| walking(a, b))
        });
        found = fitting.into_iter().map(|(_, seen)| seen).collect();
    }

    let total = found.len();
    let limit = params.limit.unwrap_or(LIMIT).clamp(1, MOST);
    let from = match &params.cursor {
        Some(cursor) => after(cursor, &found)?,
        None => 0,
    };
    let to = total.min(from.saturating_add(limit));
    let next = (to < total && to > 0).then(|| cursor(to, &found[to - 1]));
    Ok(Listed {
        rows: found
            .into_iter()
            .skip(from)
            .take(to.saturating_sub(from))
            .map(|seen| seen.into_row(&world, now))
            .collect(),
        total,
        next,
        reading: places.reading,
        coverage,
        facets,
        fits_nothing,
    })
}

fn fit(seen: &Seen<'_>, query: &str) -> Option<u32> {
    Known::of(seen.row, seen.camera, &seen.place.shown).fits(query)
}

fn facets(all: &[Seen<'_>], world: &World) -> Facets {
    /// Counted without regard to capitals, shown as it was met first.
    #[derive(Default)]
    struct Counter(BTreeMap<String, Count>);
    impl Counter {
        fn add(&mut self, value: &str) {
            self.0
                .entry(value.to_lowercase())
                .or_insert_with(|| Count {
                    value: value.to_string(),
                    count: 0,
                })
                .count += 1;
        }
        /// By name, and those without one last.
        fn done(self) -> Vec<Count> {
            let mut counts: Vec<Count> = self.0.into_values().collect();
            counts.sort_by_key(|count| count.value.is_empty());
            counts
        }
    }
    let [
        mut places,
        mut kinds,
        mut words,
        mut states,
        mut makers,
        mut tags,
    ]: [Counter; 6] = Default::default();
    let mut on: HashMap<(String, String), Carrier> = HashMap::new();
    for seen in all {
        places.add(seen.building());
        kinds.add(seen.kind.as_str());
        words.add(seen.state.word.as_str());
        states.add(seen.camera.state.as_str());
        makers.add(seen.maker().unwrap_or_default());
        for tag in &seen.row.device.tags {
            tags.add(tag);
        }
        let shown = &seen.place.shown;
        let recorder = seen
            .camera
            .through
            .as_ref()
            .and_then(|through| world.device(&through.recorder))
            .map(|device| (device.id.as_str(), device.name.as_str(), "recorder"));
        let port = |port: &'_ Option<place::Port>| {
            port.as_ref()
                .and_then(|port| Some((port.device_id.clone()?, port.name.clone())))
        };
        // Under its box where there is one: the switch above holds it too,
        // and a tree that shows it twice adds up to more than there is.
        let under = recorder
            .map(|(id, name, what)| (id.to_string(), name.to_string(), what))
            .or_else(|| port(&shown.on_box).map(|(id, name)| (id, name, "box")))
            .or_else(|| port(&shown.switch).map(|(id, name)| (id, name, "switch")));
        if let Some((device_id, name, what)) = under {
            let building = seen.building().to_string();
            on.entry((device_id.clone(), building.to_lowercase()))
                .or_insert_with(|| Carrier {
                    device_id,
                    name,
                    building,
                    what,
                    count: 0,
                })
                .count += 1;
        }
    }
    let mut on: Vec<Carrier> = on.into_values().collect();
    on.sort_by_key(|carrier| natural(&carrier.name));
    Facets {
        places: places.done(),
        on,
        kinds: kinds.done(),
        words: words.done(),
        states: states.done(),
        makers: makers.done(),
        tags: tags.done(),
    }
}

pub fn init(builder: &mut AppBuilder) {
    habits::init(builder);
    builder
        .router
        .add("cameras.list", |app: App, params: Params| async move {
            list(&app, params).await
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted_as_people_count() {
        let mut names = ["Gate 10", "gate 2", "Gate", "Attic 1"];
        names.sort_by_key(|name| natural(name));
        assert_eq!(names, ["Attic 1", "Gate", "gate 2", "Gate 10"]);
    }
}
