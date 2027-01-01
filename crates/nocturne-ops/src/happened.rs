//! One line for one event.
//!
//! The samples say, device by device, who stopped answering and for how long.
//! Eleven such rows are one cut fibre, and nobody who comes in at four in the
//! morning should have to work that out. This puts them together: what
//! stopped answering **in the same minutes, at the same site or behind the
//! same device**, is one event with a beginning, an end and a name.
//!
//! It is a rule about time and place and claims no more than that. When the
//! monitor knows causes, they replace [`events`] here; everything that shows
//! an event — the handover's sheet, the report of a night — reads [`Event`]
//! and stays as it is.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::IncidentHead;
use crate::refs::{DeviceRef, is_false};

/// Two devices polled every minute can lose the same uplink almost a minute
/// apart, and the poll that notices has its retries. Three minutes hold that
/// and still keep a later trouble apart.
pub const SAME_MINUTES_MS: i64 = 180_000;

/// From this many times on, the same devices going down again and again are
/// one line with a count.
const AGAIN_AND_AGAIN: usize = 3;

/// How long before an incident's own beginning an outage may lie and still be
/// what it was opened for: people open incidents after they have looked.
const INCIDENT_LEAD_MS: i64 = 900_000;

/// A device that stopped answering, once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WentDown {
    #[serde(flatten)]
    pub device: DeviceRef,
    pub at: i64,
    pub down_ms: i64,
    /// Still down when the period ended.
    pub ongoing: bool,
    /// Which samples this was read from.
    #[serde(default)]
    pub from: String,
}

impl WentDown {
    /// When it answered again, or the last moment it is known not to have.
    fn until(&self) -> i64 {
        self.at.saturating_add(self.down_ms.max(0))
    }
}

/// A record by its id and its name, as it was when this was written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// One device's part in an event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    #[serde(flatten)]
    pub device: DeviceRef,
    pub at: i64,
    /// When it answered again; absent while it does not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
    pub down_ms: i64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ongoing: bool,
}

/// What somebody wrote when they took an alert of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Said {
    pub at: i64,
    pub text: String,
    pub alert_id: String,
}

/// What happened, once: from when to when, and what it took down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    /// When the first device stopped answering.
    pub from: i64,
    /// When the last one answered again; absent while one of them is down.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<i64>,
    #[serde(skip_serializing_if = "is_false")]
    pub ongoing: bool,
    /// How often, when the same devices went down again and again.
    pub times: usize,
    /// How long something of it was down; of several times, the longest.
    pub longest_ms: i64,
    pub devices: Vec<Part>,
    /// The one of them that the others are plugged into.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<DeviceRef>,
    /// A device that kept answering and that all of them are plugged into.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<DeviceRef>,
    /// The site they share; empty when they are at several, or at none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub site: String,
    pub lab: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incident: Option<Named>,
    /// The planned work it belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned: Option<PlannedRef>,
    /// Planned work that was going on and covered some of these devices, not
    /// all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partly_planned: Option<PlannedRef>,
    /// Planned work that has the other part of the same outage, which reached
    /// out of its window: `from_before` and `goes_on` say at which end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beside: Option<PlannedRef>,
    /// They were down before `from` already, and that is told apart.
    #[serde(skip_serializing_if = "is_false")]
    pub from_before: bool,
    /// They did not answer again at `to`, and what followed is told apart.
    #[serde(skip_serializing_if = "is_false")]
    pub goes_on: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Said>,
    /// The handover before this one told it already.
    #[serde(skip_serializing_if = "is_false")]
    pub known: bool,
}

/// One slot of a maintenance window: a weekly one has the same id every week.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlannedRef {
    pub id: String,
    pub name: String,
    pub from: i64,
}

impl Event {
    pub fn has(&self, device_id: &str) -> bool {
        self.devices.iter().any(|part| part.device.id == device_id)
    }
}

/// Which device is plugged into which, as the map has it.
#[derive(Debug, Default)]
pub struct Map {
    neighbours: HashMap<String, BTreeSet<String>>,
    devices: HashMap<String, DeviceRef>,
}

/// The links that say "plugged into". A shared subnet says two devices can
/// talk, not that one hangs behind the other.
const PLUGGED: [&str; 6] = ["lldp", "cdp", "mndp", "lab", "manual", "mac"];

impl Map {
    /// `topology.get`'s answer. A node or a link this cannot read is left
    /// out: the map only ever adds to what time and site already say.
    pub fn read(graph: &Value) -> Map {
        let rows = |key: &str| -> Vec<Value> {
            graph
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let text = |value: &Value, pointer: &str| -> Option<String> {
            value
                .pointer(pointer)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        // A node stands for a device under the device's own id where it has
        // one, so that the samples and the map speak of the same thing.
        let mut key: HashMap<String, String> = HashMap::new();
        let mut map = Map::default();
        for node in rows("nodes") {
            let Some(id) = text(&node, "/id") else {
                continue;
            };
            let device_id = text(&node, "/device_id");
            if let Some(device_id) = &device_id {
                map.devices.insert(
                    device_id.clone(),
                    DeviceRef {
                        id: device_id.clone(),
                        name: text(&node, "/name").unwrap_or_else(|| device_id.clone()),
                        site: text(&node, "/site").unwrap_or_default(),
                        lab: node.get("lab").and_then(Value::as_bool).unwrap_or(false),
                        deleted: false,
                    },
                );
            }
            key.insert(id.clone(), device_id.unwrap_or(id));
        }
        for link in rows("links") {
            let kind = text(&link, "/kind").unwrap_or_default();
            if !PLUGGED.contains(&kind.as_str()) {
                continue;
            }
            let end =
                |pointer: &str| text(&link, pointer).map(|id| key.get(&id).cloned().unwrap_or(id));
            if let (Some(a), Some(b)) = (end("/a/node"), end("/b/node"))
                && a != b
            {
                map.neighbours
                    .entry(a.clone())
                    .or_default()
                    .insert(b.clone());
                map.neighbours.entry(b).or_default().insert(a);
            }
        }
        map
    }

    fn of(&self, id: &str) -> impl Iterator<Item = &String> {
        self.neighbours.get(id).into_iter().flatten()
    }
}

/// An event while it is being put together.
struct Open {
    first_at: i64,
    downs: Vec<WentDown>,
    members: HashSet<String>,
    /// The members and everything plugged into them.
    around: HashSet<String>,
    places: HashSet<(bool, String)>,
}

impl Open {
    fn belongs(&self, down: &WentDown, map: &Map, within_ms: i64) -> bool {
        if down.at - self.first_at > within_ms {
            return false;
        }
        place(&down.device).is_some_and(|place| self.places.contains(&place))
            || self.around.contains(&down.device.id)
            || map.of(&down.device.id).any(|id| self.around.contains(id))
    }

    fn take(&mut self, down: WentDown, map: &Map) {
        self.first_at = self.first_at.min(down.at);
        self.places.extend(place(&down.device));
        self.around.insert(down.device.id.clone());
        self.around.extend(map.of(&down.device.id).cloned());
        self.members.insert(down.device.id.clone());
        self.downs.push(down);
    }

    fn join(&mut self, other: Open) {
        self.first_at = self.first_at.min(other.first_at);
        self.downs.extend(other.downs);
        self.members.extend(other.members);
        self.around.extend(other.around);
        self.places.extend(other.places);
    }
}

/// Where a device stands. A simulated building and a real one of the same
/// name are two places, and a device without a site is at none.
fn place(device: &DeviceRef) -> Option<(bool, String)> {
    let site = device.site.trim().to_lowercase();
    (!site.is_empty()).then_some((device.lab, site))
}

/// The events behind a list of outages, in the order they began. `within_ms`
/// is what "the same minutes" is; callers with devices that are polled less
/// often than every two minutes make it wider than [`SAME_MINUTES_MS`].
pub fn events(downs: &[WentDown], map: &Map, within_ms: i64) -> Vec<Event> {
    let mut downs = downs.to_vec();
    downs.sort_by(|a, b| {
        a.at.cmp(&b.at)
            .then_with(|| a.device.name.cmp(&b.device.name))
    });
    let mut done: Vec<Open> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    for down in downs {
        // Whatever began too long ago takes nothing more in.
        let (over, still): (Vec<Open>, Vec<Open>) = open
            .into_iter()
            .partition(|event| down.at - event.first_at > within_ms);
        done.extend(over);
        let (mut mine, others): (Vec<Open>, Vec<Open>) = still
            .into_iter()
            .partition(|event| event.belongs(&down, map, within_ms));
        open = others;
        let mut event = match mine.is_empty() {
            true => Open {
                first_at: down.at,
                downs: Vec::new(),
                members: HashSet::new(),
                around: HashSet::new(),
                places: HashSet::new(),
            },
            false => mine.remove(0),
        };
        for other in mine {
            event.join(other);
        }
        event.take(down, map);
        open.push(event);
    }
    done.extend(open);
    let mut events: Vec<Event> = done.into_iter().map(|event| close(event, map)).collect();
    events.sort_by_key(|event| event.from);
    events
}

/// How long at least one of them was down. In the same minutes a device can
/// answer again and go down again, and the minute in between was no outage.
fn down_for(downs: &[WentDown]) -> i64 {
    let mut spans: Vec<(i64, i64)> = downs.iter().map(|down| (down.at, down.until())).collect();
    spans.sort_unstable();
    let (mut total, mut reached) = (0, i64::MIN);
    for (from, until) in spans {
        total += (until - from.max(reached)).max(0);
        reached = reached.max(until);
    }
    total
}

fn close(open: Open, map: &Map) -> Event {
    let mut parts: BTreeMap<String, Part> = BTreeMap::new();
    for down in &open.downs {
        let until = down.until();
        let part = parts.entry(down.device.id.clone()).or_insert_with(|| Part {
            device: down.device.clone(),
            at: down.at,
            to: Some(until),
            down_ms: 0,
            ongoing: false,
        });
        part.at = part.at.min(down.at);
        part.to = part.to.map(|to| to.max(until));
        part.down_ms += down.down_ms;
        part.ongoing |= down.ongoing;
    }
    let mut devices: Vec<Part> = parts
        .into_values()
        .map(|mut part| {
            if part.ongoing {
                part.to = None;
            }
            part
        })
        .collect();
    devices.sort_by(|a, b| natural(&a.device.name, &b.device.name));

    let plugged_in = |id: &str| {
        map.of(id)
            .filter(|other| open.members.contains(*other))
            .count()
    };
    let most = devices
        .iter()
        .map(|part| plugged_in(&part.device.id))
        .max()
        .unwrap_or(0);
    let mut heads = devices
        .iter()
        .filter(|part| plugged_in(&part.device.id) == most);
    let head = heads
        .next()
        .filter(|_| most >= 2 && heads.next().is_none())
        .map(|part| part.device.clone());
    // Several devices and none of them carries the others: perhaps they all
    // hang on one that kept answering.
    let behind = if head.is_none() && devices.len() > 1 {
        let mut shared: Option<BTreeSet<&String>> = None;
        for part in &devices {
            let around: BTreeSet<&String> = map
                .of(&part.device.id)
                .filter(|id| !open.members.contains(*id))
                .collect();
            shared = Some(match shared {
                Some(so_far) => so_far.intersection(&around).copied().collect(),
                None => around,
            });
        }
        shared
            .filter(|shared| shared.len() == 1)
            .and_then(|shared| shared.into_iter().next())
            .and_then(|id| map.devices.get(id))
            .cloned()
    } else {
        None
    };

    let ongoing = devices.iter().any(|part| part.ongoing);
    let from = open.first_at;
    let last = open.downs.iter().map(WentDown::until).max().unwrap_or(from);
    let site = match open.places.len() {
        1 if devices
            .iter()
            .all(|part| !part.device.site.trim().is_empty()) =>
        {
            devices[0].device.site.trim().to_string()
        }
        _ => String::new(),
    };
    Event {
        from,
        to: (!ongoing).then_some(last),
        ongoing,
        times: 1,
        longest_ms: down_for(&open.downs),
        lab: devices.iter().all(|part| part.device.lab),
        devices,
        head,
        behind,
        site,
        ..Event::default()
    }
}

impl Event {
    /// What of it lies between two moments, or `None` when nothing does.
    /// `now` is the last moment that is known of what is still down.
    pub fn between(&self, from: i64, to: i64, now: i64) -> Option<Event> {
        let devices: Vec<Part> = self
            .devices
            .iter()
            .filter_map(|part| {
                let end = part.to.unwrap_or(now);
                let (at, until) = (part.at.max(from), end.min(to));
                let ongoing = part.ongoing && end <= to;
                (at < until).then(|| Part {
                    device: part.device.clone(),
                    at,
                    to: (!ongoing).then_some(until),
                    down_ms: part.down_ms.min(until - at),
                    ongoing,
                })
            })
            .collect();
        let at = devices.iter().map(|part| part.at).min()?;
        let until = devices
            .iter()
            .map(|part| part.to.unwrap_or(now))
            .max()
            .unwrap_or(at);
        let ongoing = devices.iter().any(|part| part.ongoing);
        Some(Event {
            from: at,
            to: (!ongoing).then_some(until),
            ongoing,
            longest_ms: self.longest_ms.min(until - at),
            head: self
                .head
                .clone()
                .filter(|head| devices.iter().any(|part| part.device.id == head.id)),
            from_before: self.from_before || self.from < from,
            goes_on: self.goes_on || self.to.unwrap_or(now) > to,
            devices,
            ..self.clone()
        })
    }
}

/// The same devices going down again and again, on one line. Events that
/// belong to different incidents, to planned work, or that the last handover
/// told already, are not the same story and stay apart. Neither is the rest
/// of one that planned work has the other part of.
pub fn fold_repeats(events: Vec<Event>) -> Vec<Event> {
    type Story = (
        Vec<String>,
        Option<String>,
        Option<(String, i64)>,
        bool,
        Option<i64>,
    );
    let story = |event: &Event| -> Story {
        (
            event
                .devices
                .iter()
                .map(|part| part.device.id.clone())
                .collect(),
            event.incident.as_ref().map(|incident| incident.id.clone()),
            event
                .planned
                .as_ref()
                .map(|planned| (planned.id.clone(), planned.from)),
            event.known,
            event.beside.is_some().then_some(event.from),
        )
    };
    let mut counts: HashMap<_, usize> = HashMap::new();
    for event in &events {
        *counts.entry(story(event)).or_default() += 1;
    }
    let mut folded: Vec<Event> = Vec::new();
    let mut at: HashMap<_, usize> = HashMap::new();
    for event in events {
        let story = story(&event);
        if counts[&story] < AGAIN_AND_AGAIN {
            folded.push(event);
            continue;
        }
        match at.get(&story) {
            None => {
                at.insert(story, folded.len());
                folded.push(event);
            }
            Some(&index) => {
                let whole = &mut folded[index];
                whole.times += 1;
                whole.longest_ms = whole.longest_ms.max(event.longest_ms);
                whole.to = event.to;
                whole.ongoing = event.ongoing;
                whole.notes.extend(event.notes);
                for part in event.devices {
                    match whole
                        .devices
                        .iter_mut()
                        .find(|known| known.device.id == part.device.id)
                    {
                        Some(known) => {
                            known.down_ms += part.down_ms;
                            known.to = part.to;
                            known.ongoing = part.ongoing;
                        }
                        None => whole.devices.push(part),
                    }
                }
            }
        }
    }
    folded
}

/// Name the incident an event was opened as: one that has a device of it, and
/// that was going on when the event began. An incident names one event, the
/// nearest to its own beginning.
pub fn name_incidents(events: &mut [Event], incidents: &[IncidentHead]) {
    for incident in incidents {
        let nearest = events
            .iter_mut()
            .filter(|event| event.incident.is_none() && event.planned.is_none())
            .filter(|event| {
                incident
                    .device_ids
                    .iter()
                    .any(|device_id| event.has(device_id))
            })
            .filter(|event| {
                event.from >= incident.started_at - INCIDENT_LEAD_MS
                    && incident.resolved_at.is_none_or(|end| event.from <= end)
            })
            .min_by_key(|event| (event.from - incident.started_at).abs());
        if let Some(event) = nearest {
            event.incident = Some(Named {
                id: incident.id.clone(),
                name: incident.title.clone(),
            });
        }
    }
}

/// `SW2` before `SW10`: numbers in names are compared as numbers.
pub fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let pieces = |text: &str| -> Vec<(String, Option<u128>)> {
        let mut pieces: Vec<(String, Option<u128>)> = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let digits = rest.starts_with(|ch: char| ch.is_ascii_digit());
            let end = rest
                .find(|ch: char| ch.is_ascii_digit() != digits)
                .unwrap_or(rest.len());
            let (piece, after) = rest.split_at(end);
            pieces.push((
                piece.to_lowercase(),
                digits.then(|| piece.parse().unwrap_or(u128::MAX)),
            ));
            rest = after;
        }
        pieces
    };
    for (a, b) in pieces(a).iter().zip(pieces(b).iter()) {
        let order = match (a.1, b.1) {
            (Some(a), Some(b)) => a.cmp(&b),
            _ => a.0.cmp(&b.0),
        };
        if order.is_ne() {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    const MINUTE: i64 = 60_000;

    fn down(name: &str, site: &str, at: i64, minutes: i64) -> WentDown {
        WentDown {
            device: DeviceRef {
                id: name.to_lowercase(),
                name: name.into(),
                site: site.into(),
                lab: false,
                deleted: false,
            },
            at,
            down_ms: minutes * MINUTE,
            ongoing: false,
            from: String::new(),
        }
    }

    fn map(links: &[(&str, &str)]) -> Map {
        let mut nodes: Vec<Value> = Vec::new();
        for name in links.iter().flat_map(|(a, b)| [a, b]) {
            nodes.push(
                json!({"id": name.to_lowercase(), "device_id": name.to_lowercase(), "name": name}),
            );
        }
        Map::read(&json!({
            "nodes": nodes,
            "links": links.iter().map(|(a, b)| json!({
                "a": {"node": a.to_lowercase()}, "b": {"node": b.to_lowercase()}, "kind": "lldp",
            })).collect::<Vec<_>>(),
        }))
    }

    fn names(event: &Event) -> Vec<&str> {
        event
            .devices
            .iter()
            .map(|part| part.device.name.as_str())
            .collect()
    }

    #[test]
    fn what_goes_down_in_the_same_minutes_at_one_site_is_one_event() {
        let events = events(
            &[
                down("AGG", "Building B", 100 * MINUTE, 3),
                down("SW10", "Building B", 100 * MINUTE + 40_000, 2),
                down("SW2", "building b ", 101 * MINUTE, 2),
                // The same minute, another building.
                down("SW9", "Building C", 100 * MINUTE + 10_000, 5),
                // The same building, an hour later.
                down("SW2", "Building B", 160 * MINUTE, 1),
            ],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        assert_eq!(
            events.iter().map(names).collect::<Vec<_>>(),
            [vec!["AGG", "SW2", "SW10"], vec!["SW9"], vec!["SW2"]]
        );
        assert_eq!(events[0].from, 100 * MINUTE);
        assert_eq!(events[0].to, Some(103 * MINUTE));
        assert_eq!(events[0].site, "Building B");
    }

    #[test]
    fn two_devices_without_a_site_are_two_events_until_the_map_joins_them() {
        let downs = [
            down("SW1", "", 0, 3),
            down("SW2", "", MINUTE, 3),
            down("SW3", "", MINUTE, 3),
        ];
        assert_eq!(events(&downs, &Map::default(), SAME_MINUTES_MS).len(), 3);
        // SW1 and SW2 hang on one device that kept answering; SW3 does not.
        let plugged = map(&[("SW1", "CORE"), ("SW2", "CORE"), ("SW3", "EDGE")]);
        let joined = events(&downs, &plugged, SAME_MINUTES_MS);
        assert_eq!(
            joined.iter().map(names).collect::<Vec<_>>(),
            [vec!["SW1", "SW2"], vec!["SW3"]]
        );
        assert_eq!(
            joined[0].behind.as_ref().map(|device| device.name.as_str()),
            Some("CORE")
        );
        assert_eq!(joined[0].head, None);
    }

    #[test]
    fn the_device_the_others_are_plugged_into_names_the_event() {
        let events = events(
            &[
                down("SW1", "B", 0, 3),
                down("SW2", "B", 0, 3),
                down("AGG", "B", 30_000, 3),
            ],
            &map(&[("SW1", "AGG"), ("SW2", "AGG"), ("AGG", "CORE")]),
            SAME_MINUTES_MS,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].head.as_ref().map(|device| device.name.as_str()),
            Some("AGG")
        );
        assert_eq!(events[0].behind, None);
    }

    #[test]
    fn a_shared_subnet_plugs_nothing_into_anything() {
        let subnet = Map::read(&json!({
            "nodes": [{"id": "sw1", "device_id": "sw1"}, {"id": "sw2", "device_id": "sw2"}],
            "links": [{"a": {"node": "sw1"}, "b": {"node": "sw2"}, "kind": "subnet"}],
        }));
        let downs = [down("SW1", "", 0, 3), down("SW2", "", 0, 3)];
        assert_eq!(events(&downs, &subnet, SAME_MINUTES_MS).len(), 2);
    }

    #[test]
    fn a_simulated_building_and_a_real_one_of_the_same_name_are_two_places() {
        let mut lab = down("Lab/SW1", "Building B", 0, 3);
        lab.device.lab = true;
        let events = events(
            &[lab, down("SW1", "Building B", 0, 3)],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn an_event_is_not_over_while_one_of_its_devices_is_down() {
        let mut dead = down("SW2", "B", 0, 60);
        dead.ongoing = true;
        let events = events(
            &[down("SW1", "B", 0, 3), dead],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        assert_eq!((events[0].to, events[0].ongoing), (None, true));
        assert_eq!(events[0].devices[0].to, Some(3 * MINUTE), "SW1 is back");
        assert_eq!(events[0].devices[1].to, None);
    }

    #[test]
    fn an_event_does_not_creep_on_through_the_night() {
        // One device after the other, two minutes apart: the fourth began six
        // minutes after the first and is not "the same minutes" any more.
        let downs: Vec<WentDown> = (0..4)
            .map(|index| down(&format!("SW{index}"), "B", index * 2 * MINUTE, 1))
            .collect();
        let events = events(&downs, &Map::default(), SAME_MINUTES_MS);
        assert_eq!(
            events.iter().map(names).collect::<Vec<_>>(),
            [vec!["SW0", "SW1"], vec!["SW2", "SW3"]]
        );
    }

    #[test]
    fn a_minute_in_which_it_answered_is_not_counted_as_down() {
        // Down, back for a minute and down again, inside the same minutes.
        let flapping = [down("SW4", "B", 0, 1), down("SW4", "B", 2 * MINUTE, 1)];
        let found = events(&flapping, &Map::default(), SAME_MINUTES_MS);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].from, found[0].to), (0, Some(3 * MINUTE)));
        assert_eq!(found[0].longest_ms, 2 * MINUTE);

        // Two that are down by turns leave no minute in which nothing was.
        let by_turns = [down("SW4", "B", 0, 2), down("SW5", "B", MINUTE, 3)];
        let found = events(&by_turns, &Map::default(), SAME_MINUTES_MS);
        assert_eq!(found[0].longest_ms, 4 * MINUTE);
    }

    #[test]
    fn a_device_that_goes_down_all_night_is_one_line_with_a_count() {
        let mut downs: Vec<WentDown> = (0..12)
            .map(|index| down("SW4", "B", index * 20 * MINUTE, 1 + index % 3))
            .collect();
        downs.push(down("SW5", "C", 0, 1));
        let folded = fold_repeats(events(&downs, &Map::default(), SAME_MINUTES_MS));
        assert_eq!(folded.len(), 2);
        let flapping = folded
            .iter()
            .find(|event| event.has("sw4"))
            .expect("the flapping switch");
        assert_eq!((flapping.times, flapping.longest_ms), (12, 3 * MINUTE));
        assert_eq!(flapping.from, 0);
        assert_eq!(flapping.to, Some(11 * 20 * MINUTE + 3 * MINUTE));
        assert_eq!(flapping.devices[0].down_ms, 24 * MINUTE);

        // Twice is told twice.
        let twice = fold_repeats(events(
            &[down("SW4", "B", 0, 1), down("SW4", "B", 60 * MINUTE, 1)],
            &Map::default(),
            SAME_MINUTES_MS,
        ));
        assert_eq!(twice.len(), 2);
    }

    #[test]
    fn an_incident_names_the_event_it_was_opened_for_and_no_other() {
        let mut found = events(
            &[
                down("AGG", "B", 100 * MINUTE, 3),
                down("AGG", "B", 110 * MINUTE, 6),
                down("AS3", "A", 100 * MINUTE, 1),
            ],
            &Map::default(),
            SAME_MINUTES_MS,
        );
        let incident: IncidentHead = serde_json::from_value(json!({
            "id": "i1", "title": "Building B dark", "severity": "sev1", "state": "resolved",
            "started_at": 100 * MINUTE + 6_000, "resolved_at": 118 * MINUTE,
            "device_ids": ["agg"], "entries": 0, "open_follow_ups": 0, "updated_at": 0,
        }))
        .unwrap();
        name_incidents(&mut found, std::slice::from_ref(&incident));
        assert_eq!(
            found
                .iter()
                .map(|event| event
                    .incident
                    .as_ref()
                    .map(|incident| incident.name.as_str()))
                .collect::<Vec<_>>(),
            [Some("Building B dark"), None, None]
        );
    }

    #[test]
    fn numbers_in_names_are_compared_as_numbers() {
        let mut names = ["B-SW10", "B-SW2", "b-sw1", "B-AGG", "B-SW2a"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["B-AGG", "b-sw1", "B-SW2", "B-SW2a", "B-SW10"]);
    }
}
