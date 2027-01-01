//! What may be said about the place of a camera, from what was read and what
//! somebody wrote. Plain functions: nothing here asks anybody.
//!
//! Three rules carry the rest. **A port is exact only with a proof**: a small
//! switch with one living camera on it looks exactly like that camera plugged
//! in directly. **The building is not carried past a port with several devices
//! and no name**: the far end of that cable may be anywhere. And **nothing is
//! called gone** because a table does not list it.

use std::collections::{BTreeMap, HashMap};

use nocturne_app::model::{Device, Transport};
use nocturne_app::util::now_ms;
use nocturne_drivers::ifname;
use serde_json::json;

use super::ask::{Found, Sighting, Switch, Tables};
use super::line::{self, Said};
use super::{Building, NotRead, Offer, Place, Places, Port, Reading, Word};
use crate::db::World;
use crate::model::{How, Kind, OnBox};
use crate::say::time::{day, when};

/// A table older than this answers for then, not for now.
pub const OLD_MS: i64 = 24 * 60 * 60 * 1_000;
/// Boxes on boxes on boxes: nobody builds more, and a ring ends here.
const DEEPEST: usize = 6;

/// A camera on a port of a switch that can be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub switch_id: String,
    pub port: String,
    pub others: usize,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq)]
enum Nearest {
    /// Nothing to look for: no address and no MAC address.
    Nothing,
    /// No switch has been read.
    NotRead,
    /// Its IP address is in no router's table, so its MAC is not known.
    NoMac,
    Never,
    On(Seen),
    Two(Seen, Seen),
    /// The last port that holds it leads to a switch that does not list it.
    Behind {
        via: Seen,
        next: Next,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Next {
    name: String,
    device_id: Option<String>,
    read_at: Option<i64>,
}

fn lab(device: &Device) -> Option<&str> {
    device.lab.as_ref().map(|lab| lab.lab_id.as_str())
}

/// Whether nobody can ask it anything: a box somebody wrote down.
pub fn is_box(device: &Device) -> bool {
    device.transport == Transport::None && device.address.is_empty() && Kind::of(device).is_none()
}

/// The answer to the strongest question that had one, and whether any MAC
/// address was known.
fn answer<'a>(device: &Device, world: &World, tables: &'a Tables) -> (Option<&'a Found>, bool) {
    let mut named = false;
    for question in super::ask::questions(device, world, &tables.own_macs) {
        let Some(found) = tables.found.get(&question) else {
            continue;
        };
        named |= found.mac.is_some();
        if found
            .sightings
            .iter()
            .any(|sighting| here(sighting, device, world))
        {
            return (Some(found), true);
        }
    }
    (None, named)
}

/// A lab and the real network may use the same addresses.
fn here(sighting: &Sighting, device: &Device, world: &World) -> bool {
    world
        .device(&sighting.device_id)
        .is_some_and(|switch| lab(switch) == lab(device))
}

fn as_seen(sighting: &Sighting) -> Seen {
    Seen {
        switch_id: sighting.device_id.clone(),
        port: sighting.interface.clone(),
        others: sighting.macs_on_port.saturating_sub(1),
        at: sighting.seen_at,
    }
}

fn nearest(device: &Device, world: &World, tables: &Tables) -> Nearest {
    let (found, named) = answer(device, world, tables);
    let Some(found) = found else {
        return if super::ask::questions(device, world, &tables.own_macs).is_empty() {
            Nearest::Nothing
        } else if !tables
            .switches
            .iter()
            .any(|switch| switch.read_at.is_some() && switch.lab.as_deref() == lab(device))
        {
            Nearest::NotRead
        } else if named {
            Nearest::Never
        } else {
            Nearest::NoMac
        };
    };
    let sightings: Vec<&Sighting> = found
        .sightings
        .iter()
        .filter(|sighting| here(sighting, device, world))
        .collect();
    // A port that leads to another switch is the way there, not the place.
    let mut ends: Vec<&&Sighting> = sightings
        .iter()
        .filter(|sighting| sighting.kind != "uplink")
        .collect();
    ends.sort_by_key(|sighting| {
        (
            sighting.kind != "access",
            sighting.macs_on_port,
            std::cmp::Reverse(sighting.seen_at),
        )
    });
    match ends.as_slice() {
        [] => {}
        [first, second, ..]
            if first.kind == "access"
                && second.kind == "access"
                && first.device_id != second.device_id =>
        {
            return Nearest::Two(as_seen(first), as_seen(second));
        }
        [first, ..] => return Nearest::On(as_seen(first)),
    }
    // Only ports that lead on. The one whose far side does not list it is the
    // end of what was read; the others are looked at from the wrong side.
    let mut behind: Vec<(Seen, Next)> = sightings
        .iter()
        .filter_map(|sighting| {
            let next = neighbour(&sighting.device_id, &sighting.interface, world, tables)?;
            let lists_it = next
                .device_id
                .as_ref()
                .is_some_and(|id| sightings.iter().any(|other| &other.device_id == id));
            (!lists_it).then(|| (as_seen(sighting), next))
        })
        .collect();
    behind.sort_by_key(|(seen, _)| (seen.others, std::cmp::Reverse(seen.at)));
    match behind.into_iter().next() {
        Some((via, next)) => Nearest::Behind { via, next },
        None => match sightings
            .iter()
            .min_by_key(|sighting| sighting.macs_on_port)
        {
            Some(sighting) => Nearest::On(as_seen(sighting)),
            None => Nearest::Never,
        },
    }
}

/// The switch a port leads to, by the word of a neighbour protocol.
fn neighbour(device_id: &str, port: &str, world: &World, tables: &Tables) -> Option<Next> {
    let neighbour = tables
        .neighbours
        .get(device_id)?
        .iter()
        .find(|neighbour| ifname::same(&neighbour.local_interface, port))?;
    let known = world.named(&neighbour.device);
    Some(Next {
        name: known.map_or_else(|| neighbour.device.clone(), |device| device.name.clone()),
        device_id: known.map(|device| device.id.clone()),
        read_at: known.and_then(|device| {
            tables
                .switches
                .iter()
                .find(|switch| switch.device_id == device.id)
                .and_then(|switch| switch.read_at)
        }),
    })
}

/// The port to remember a camera by, where there is exactly one.
pub fn seen_on(device: &Device, world: &World, tables: &Tables) -> Option<Seen> {
    match nearest(device, world, tables) {
        Nearest::On(seen) => Some(seen),
        _ => None,
    }
}

/// How one box hangs on the network.
#[derive(Clone, Debug, PartialEq)]
struct Hangs {
    switch_id: String,
    port: Option<String>,
    /// Written by a person; else all its cameras are seen on that port.
    written: bool,
    /// The box in between, if it hangs on another box.
    over: Option<String>,
}

/// Every box with the port it hangs on.
struct Boxes {
    hangs: HashMap<String, Hangs>,
}

impl Boxes {
    fn build(world: &World, tables: &Tables, nearest: &HashMap<String, Nearest>) -> Boxes {
        let mut drawn: HashMap<&str, (&str, Option<&str>)> = HashMap::new();
        for link in &tables.links {
            for (near, far) in [(&link.a, &link.b), (&link.b, &link.a)] {
                let (Some(near_id), Some(far_id)) = (&near.device, &far.device) else {
                    continue;
                };
                let (Some(one), Some(other)) = (world.device(near_id), world.device(far_id)) else {
                    continue;
                };
                // A link between two boxes says nothing about which of them is
                // nearer to the network; the one that also hangs on a switch
                // is, and that link stands first.
                if is_box(one) && (!is_box(other) || !drawn.contains_key(near_id.as_str())) {
                    drawn.insert(near_id, (far_id, far.interface.as_deref()));
                }
            }
        }
        // What the cameras written on a box agree on. One of them seen
        // elsewhere has moved, or the box has, and then nothing follows.
        let mut seen: BTreeMap<&str, Vec<&Seen>> = BTreeMap::new();
        for row in world.cameras() {
            if let Some(on) = &world.camera(&row.device.id).on_box
                && let Some(Nearest::On(at)) = nearest.get(&row.device.id)
            {
                seen.entry(on.device.as_str()).or_default().push(at);
            }
        }
        let mut hangs = HashMap::new();
        for row in &world.rows {
            let id = row.device.id.as_str();
            if !is_box(&row.device) {
                continue;
            }
            let (mut at, mut port, mut over, mut deep) = (id, None, None, 0);
            while let Some((next, on)) = drawn.get(at) {
                if over.is_none() && at != id {
                    over = Some(at.to_string());
                }
                (at, port) = (next, *on);
                deep += 1;
                if deep > DEEPEST || world.device(at).is_none_or(|device| !is_box(device)) {
                    break;
                }
            }
            if at != id && world.device(at).is_some_and(|device| !is_box(device)) {
                hangs.insert(
                    id.to_string(),
                    Hangs {
                        switch_id: at.to_string(),
                        port: port.map(str::to_string),
                        written: true,
                        over,
                    },
                );
            } else if let Some(all) = seen.get(id)
                && let Some(first) = all.first()
                && all.iter().all(|one| {
                    one.switch_id == first.switch_id && ifname::same(&one.port, &first.port)
                })
            {
                hangs.insert(
                    id.to_string(),
                    Hangs {
                        switch_id: first.switch_id.clone(),
                        port: Some(first.port.clone()),
                        written: false,
                        over: None,
                    },
                );
            }
        }
        Boxes { hangs }
    }

    /// The boxes somebody wrote on this port.
    fn on<'a>(&'a self, world: &'a World, switch_id: &str, port: &str) -> Vec<&'a Device> {
        let mut found: Vec<&Device> = self
            .hangs
            .iter()
            .filter(|(_, hangs)| {
                hangs.written
                    && hangs.over.is_none()
                    && hangs.switch_id == switch_id
                    && hangs
                        .port
                        .as_deref()
                        .is_some_and(|at| ifname::same(at, port))
            })
            .filter_map(|(id, _)| world.device(id))
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }
}

/// Everything known about the place of every camera.
pub fn places(world: &World, tables: &Tables) -> Places {
    let nearest: HashMap<String, Nearest> = world
        .cameras()
        .map(|row| (row.device.id.clone(), nearest(&row.device, world, tables)))
        .collect();
    let boxes = Boxes::build(world, tables, &nearest);
    let mut readings: HashMap<Option<String>, Reading> = HashMap::new();
    for row in world.cameras() {
        readings
            .entry(lab(&row.device).map(str::to_string))
            .or_insert_with_key(|lab| reading(world, tables, Some(lab.as_deref())));
    }
    let rules = Rules {
        world,
        tables,
        readings,
        boxes: &boxes,
        nearest: &nearest,
        now: now_ms(),
    };
    Places {
        of: world
            .cameras()
            .map(|row| (row.device.id.clone(), rules.place(&row.device, 0)))
            .collect(),
        reading: reading(world, tables, None),
    }
}

struct Rules<'a> {
    world: &'a World,
    tables: &'a Tables,
    /// What was looked at, for each lab and for the real network.
    readings: HashMap<Option<String>, Reading>,
    boxes: &'a Boxes,
    nearest: &'a HashMap<String, Nearest>,
    now: i64,
}

/// How much was looked at: everywhere, or on one side only. A lab's switches
/// say nothing about the real network.
fn reading(world: &World, tables: &Tables, side: Option<Option<&str>>) -> Reading {
    let switches: Vec<&Switch> = tables
        .switches
        .iter()
        .filter(|switch| side.is_none_or(|side| switch.lab.as_deref() == side))
        .collect();
    let mut reading = Reading {
        of: switches.len(),
        asking: tables.asking,
        missing: tables.missing.clone(),
        ..Reading::default()
    };
    for switch in switches {
        let Some(row) = world.row(&switch.device_id) else {
            continue;
        };
        match switch.read_at {
            Some(at) => {
                reading.read += 1;
                reading.oldest_at =
                    Some(reading.oldest_at.map_or(at, |oldest: i64| oldest.min(at)));
            }
            None => reading.not_read.push(NotRead {
                device_id: switch.device_id.clone(),
                name: row.device.name.clone(),
                why: row
                    .state
                    .last_error
                    .clone()
                    .unwrap_or_else(|| "never read".into()),
                since: row.state.last_seen,
            }),
        }
    }
    reading
        .not_read
        .sort_by_key(|switch| switch.name.to_lowercase());
    reading
}

fn building_of(device: &Device, from: &str, sure: bool) -> Option<Building> {
    (!device.site.is_empty()).then(|| Building {
        reference: None,
        name: device.site.clone(),
        sure,
        from: from.to_string(),
    })
}

fn port_of(device: &Device, port: Option<&str>) -> Port {
    Port {
        device_id: Some(device.id.clone()),
        name: device.name.clone(),
        port: port.map(line::port_name),
    }
}

/// Where to go to say what hangs on a port.
fn name_it(switch: &Device, port: &str) -> String {
    format!(
        "/cameras?box={}&port={}",
        switch.id,
        line::port_name(port).replace('/', "%2F")
    )
}

impl Rules<'_> {
    fn place(&self, device: &Device, deep: usize) -> Place {
        let camera = self.world.camera(&device.id);
        let mut said = if let Some(through) = &camera.through {
            self.through(&through.recorder, through.channel, deep)
        } else {
            let nearest = self.nearest.get(&device.id).unwrap_or(&Nearest::Never);
            match &camera.on_box {
                Some(on) if self.world.device(&on.device).is_some_and(is_box) => {
                    self.on_box(device, on, nearest)
                }
                on => self.on_network(device, nearest, on.as_ref(), camera.direct.is_some()),
            }
        };
        let shown = &mut said.shown;
        // What a person wrote on the camera itself stands where nothing better
        // is known, and beside it where the network says another building.
        if !device.site.is_empty() {
            match &shown.building {
                None => shown.building = building_of(device, "written", true),
                Some(building) if !building.name.eq_ignore_ascii_case(&device.site) => {
                    shown.written = Some(device.site.clone());
                }
                Some(_) => {}
            }
        }
        let (found, _) = answer(device, self.world, self.tables);
        let mut how = found.map(|found| found.how.clone()).unwrap_or_default();
        how.append(&mut said.how);
        said.how = how;
        line::finish(said, self.now)
    }

    fn through(&self, recorder: &str, channel: u16, deep: usize) -> Said {
        let mut said = Said::new(Word::Through);
        said.channel = Some(channel);
        let Some(device) = self.world.device(recorder) else {
            said.recorder = Some("a recorder that is no longer here".into());
            return said;
        };
        said.recorder = Some(device.name.clone());
        said.how.push(format!(
            "channel {channel} of {} is written on it",
            device.name
        ));
        // A recorder behind a recorder is a mistake in writing; it ends here.
        if deep < 2 {
            let place = self.place(device, deep + 1).shown;
            // The camera is somewhere on a cable of the recorder, which may
            // leave the building.
            said.shown.building = place.building.map(|building| Building {
                sure: false,
                from: "recorder".into(),
                ..building
            });
            said.shown.at = place.at;
        }
        said
    }

    fn on_box(&self, camera: &Device, on: &OnBox, nearest: &Nearest) -> Said {
        let mut said = Said::new(if on.port.is_some() {
            Word::BoxPort
        } else {
            Word::Box
        });
        let Some(device) = self.world.device(&on.device) else {
            return said;
        };
        said.written = Some((on.how, on.by.clone(), on.at));
        said.shown.on_box = Some(port_of(device, on.port.as_deref()));
        said.shown.building = building_of(device, "box", true);
        said.shown.exact = on.port.is_some();
        said.how.push(format!(
            "{} {} on {} ({}, {})",
            match on.how {
                How::Typed => "somebody wrote that it is",
                How::Test => "the port test found it",
                How::Photo => "a photograph shows it",
                How::Import => "a list says it is",
            },
            match &on.port {
                Some(port) => format!("on port {port}"),
                None => "plugged in".into(),
            },
            device.name,
            on.by,
            day(on.at, self.now)
        ));
        let hangs = self.boxes.hangs.get(&on.device);
        if let Some(hangs) = hangs
            && let Some(switch) = self.world.device(&hangs.switch_id)
        {
            self.hanging(&mut said, device, switch, hangs);
        }
        // The box is where its cameras are seen. A camera seen on another port
        // than its box has been moved, or the box has.
        let seen = match nearest {
            Nearest::On(seen) => Some(seen),
            _ => None,
        };
        if let (Some(seen), Some(hangs)) = (seen, hangs)
            && hangs.written
            && let Some(port) = &hangs.port
            && !(seen.switch_id == hangs.switch_id && ifname::same(&seen.port, port))
            && let Some(switch) = self.world.device(&seen.switch_id)
        {
            said.shown.exact = false;
            said.shown.doubt = Some(format!(
                "written {}, but it is seen on {} since {}",
                day(on.at, self.now),
                line::on(&switch.name, &seen.port),
                when(seen.at, self.now)
            ));
        }
        if seen.is_none() && matches!(nearest, Nearest::Never) {
            said.how.push(format!(
                "no table lists it now: {}",
                line::coverage(&self.reading(camera))
            ));
        }
        if on.port.is_none() {
            said.shown.offers.push(Offer::go(
                "Write its port",
                format!("/cameras?box={}", device.id),
            ));
        }
        said
    }

    /// Say what the box hangs on, and take the building of that switch where
    /// the box has none of its own.
    fn hanging(&self, said: &mut Said, on: &Device, switch: &Device, hangs: &Hangs) {
        said.shown.switch = Some(port_of(switch, hangs.port.as_deref()));
        said.assumed_link = !hangs.written;
        let over = hangs
            .over
            .as_ref()
            .and_then(|id| self.world.device(id))
            .map(|over| format!(", over {}", over.name))
            .unwrap_or_default();
        said.how.push(if hangs.written {
            format!(
                "{} hangs on {}{over}, as somebody wrote",
                on.name,
                line::at(&switch.name, hangs.port.as_deref())
            )
        } else {
            format!(
                "every camera written on {} that was seen, was seen on {}",
                on.name,
                line::at(&switch.name, hangs.port.as_deref())
            )
        });
        if said.shown.building.is_none() {
            // Nobody wrote the box's own building. The switch above is most
            // often in the same one, and most often is not always.
            said.shown.building = building_of(switch, "switch", false);
        }
    }

    fn on_network(
        &self,
        device: &Device,
        nearest: &Nearest,
        written: Option<&OnBox>,
        direct: bool,
    ) -> Said {
        // A port of a switch that can be read, by somebody's word or a list's.
        let written =
            written.and_then(|on| self.world.device(&on.device).map(|switch| (on, switch)));
        match nearest {
            Nearest::On(seen) => self.on_port(device, seen, written, direct),
            Nearest::Two(one, other) => self.two(one, other),
            Nearest::Behind { via, next } => self.behind_switch(via, next),
            _ => {
                if let Some((on, switch)) = written {
                    return self.written_only(on, switch, nearest);
                }
                self.nowhere(device, nearest)
            }
        }
    }

    fn on_port(
        &self,
        camera: &Device,
        seen: &Seen,
        written: Option<(&OnBox, &Device)>,
        direct: bool,
    ) -> Said {
        let Some(switch) = self.world.device(&seen.switch_id) else {
            return Said::new(Word::Never);
        };
        let port = line::port_name(&seen.port);
        let mut said = Said::new(Word::Port);
        said.shown.switch = Some(port_of(switch, Some(&seen.port)));
        said.shown.at = Some(seen.at);
        said.shown.others = Some(seen.others);
        said.how.push(format!(
            "{} read {}{}",
            switch.name,
            when(seen.at, self.now),
            if self.now - seen.at > OLD_MS {
                ", which is long ago: it says where the camera was then"
            } else {
                ""
            }
        ));
        let agrees = written.is_some_and(|(on, by)| {
            by.id == switch.id
                && on
                    .port
                    .as_deref()
                    .is_some_and(|written| ifname::same(written, &seen.port))
        });
        if let Some((on, by)) = written
            && !agrees
            && on.port.is_some()
        {
            said.shown.doubt = Some(format!(
                "{} is written since {}",
                line::at(&by.name, on.port.as_deref()),
                day(on.at, self.now)
            ));
        }

        let boxes = self.boxes.on(self.world, &switch.id, &seen.port);
        match boxes.as_slice() {
            [one] => {
                said.shown.word = Word::Box;
                said.shown.on_box = Some(port_of(one, None));
                said.shown.building =
                    building_of(one, "box", true).or_else(|| building_of(switch, "switch", false));
                said.how.push(format!(
                    "{} is written on {}, and its ports cannot be read",
                    one.name,
                    line::at(&switch.name, Some(&seen.port))
                ));
                said.shown.offers.push(Offer::go(
                    "Write its port",
                    format!("/cameras?box={}", one.id),
                ));
                return said;
            }
            [] => {}
            several => {
                said.shown.word = Word::OneOf;
                said.one_of = several.iter().map(|one| one.name.clone()).collect();
                let mut sites: Vec<&str> = several.iter().map(|one| one.site.as_str()).collect();
                sites.dedup();
                // Only the building they share.
                if sites.len() == 1 {
                    said.shown.building = building_of(several[0], "box", true);
                }
                said.shown.offers.push(Offer::go(
                    "Which one?",
                    format!("/cameras?box={}", several[0].id),
                ));
                return said;
            }
        }
        match seen.others {
            0 => {
                said.shown.building = building_of(switch, "switch", true);
                said.shown.exact = direct || agrees;
                if direct {
                    said.how
                        .push("a person said that it is plugged in directly".into());
                } else if agrees {
                    said.how
                        .push("the port somebody wrote is the port it is seen on".into());
                } else {
                    said.shown.offers.push(Offer::call(
                        "Plugged in directly",
                        "cameras.save",
                        json!({"rows": [{
                            "device_id": camera.id,
                            "rev": self.world.rev(&camera.id),
                            "set": {"direct": true},
                        }]}),
                    ));
                    said.shown.offers.push(Offer::go(
                        "There is a box: name it",
                        name_it(switch, &seen.port),
                    ));
                }
            }
            others => {
                if direct {
                    said.shown.doubt = Some(format!(
                        "said to be plugged in directly, but {} on {port}",
                        if others == 1 {
                            "another device is".to_string()
                        } else {
                            format!("{others} other devices are")
                        }
                    ));
                }
                if others == 1
                    && let Some(phone) = self.phone_on(&switch.id, &seen.port)
                {
                    said.shown.word = Word::Shared;
                    said.shared_with = Some(phone);
                    said.shown.building = building_of(switch, "switch", true);
                    said.shown.exact = !direct;
                } else {
                    said.shown.word = Word::Behind;
                    said.shown
                        .offers
                        .push(Offer::go("Name what is there", name_it(switch, &seen.port)));
                }
            }
        }
        said
    }

    /// A telephone with a socket for the next device, which says so itself.
    fn phone_on(&self, switch_id: &str, port: &str) -> Option<String> {
        let neighbour = self
            .tables
            .neighbours
            .get(switch_id)?
            .iter()
            .find(|neighbour| ifname::same(&neighbour.local_interface, port))?;
        let says = neighbour.capabilities.to_ascii_lowercase();
        says.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| matches!(word, "t" | "telephone" | "phone"))
            .then(|| neighbour.device.clone())
    }

    fn two(&self, one: &Seen, other: &Seen) -> Said {
        let mut said = Said::new(Word::Conflict);
        let names: Vec<(&Device, &Seen)> = [one, other]
            .into_iter()
            .filter_map(|seen| Some((self.world.device(&seen.switch_id)?, seen)))
            .collect();
        said.one_of = names
            .iter()
            .map(|(switch, seen)| line::on(&switch.name, &seen.port))
            .collect();
        for (switch, seen) in &names {
            said.how
                .push(format!("{} read {}", switch.name, when(seen.at, self.now)));
        }
        if let [(first, _), (second, _)] = names.as_slice()
            && first.site.eq_ignore_ascii_case(&second.site)
        {
            said.shown.building = building_of(first, "switch", true);
        }
        said.shown.at = Some(one.at.min(other.at));
        said.shown.offers.push(read(
            "Read both again",
            names.iter().map(|(switch, _)| switch.id.clone()).collect(),
        ));
        said
    }

    fn behind_switch(&self, via: &Seen, next: &Next) -> Said {
        let mut said = Said::new(Word::BehindSwitch);
        said.shown.at = Some(via.at);
        said.next = Some((next.name.clone(), next.read_at));
        if let Some(switch) = self.world.device(&via.switch_id) {
            said.how.push(format!(
                "{} leads to {}",
                line::on(&switch.name, &via.port),
                next.name
            ));
        }
        let device = next.device_id.as_ref().and_then(|id| self.world.device(id));
        said.shown.switch = Some(Port {
            device_id: next.device_id.clone(),
            name: next.name.clone(),
            port: None,
        });
        if let Some(device) = device {
            said.shown.building = building_of(device, "switch", false);
            if is_box(device) {
                said.shown.word = Word::Box;
                said.shown.on_box = said.shown.switch.take();
            } else {
                said.shown.offers.push(read(
                    format!("Read {}", device.name),
                    vec![device.id.clone()],
                ));
            }
        }
        said
    }

    /// Somebody wrote the port and no table lists the camera now.
    fn written_only(&self, on: &OnBox, switch: &Device, nearest: &Nearest) -> Said {
        let mut said = Said::new(if on.port.is_some() {
            Word::BoxPort
        } else {
            Word::Box
        });
        said.written = Some((on.how, on.by.clone(), on.at));
        // It can be read, so it is the switch, and not a box below one.
        said.shown.switch = Some(port_of(switch, on.port.as_deref()));
        said.shown.building = building_of(switch, "switch", true);
        said.how
            .push(format!("written by {} on {}", on.by, day(on.at, self.now)));
        if matches!(nearest, Nearest::Never) {
            said.shown.doubt = Some("no table lists it now".into());
        }
        said
    }

    fn nowhere(&self, device: &Device, nearest: &Nearest) -> Said {
        // Seen once is more than never, whatever the reason now.
        if !matches!(nearest, Nearest::Nothing)
            && let Some(last) = self.tables.last.get(&device.id)
            && let Some(switch) = self.world.device(&last.switch_id)
        {
            let mut said = Said::new(Word::Last);
            said.shown.switch = Some(port_of(switch, Some(&last.port)));
            said.shown.building = building_of(switch, "switch", false);
            said.shown.at = Some(last.at);
            said.how.push(format!(
                "last seen {} on {}; {}",
                when(last.at, self.now),
                line::on(&switch.name, &last.port),
                line::coverage(&self.reading(device))
            ));
            said.shown.offers.push(read(
                format!("Read {}", switch.name),
                vec![switch.id.clone()],
            ));
            return said;
        }
        if self.tables.asking {
            return Said::new(Word::Asking);
        }
        if !device.site.is_empty() && matches!(nearest, Nearest::Nothing) {
            let mut said = Said::new(Word::Placed);
            said.shown.offers.push(edit("Set its port", device));
            return said;
        }
        let reading = self.reading(device);
        let mut said = Said::new(match nearest {
            Nearest::NotRead => Word::NotRead,
            Nearest::Nothing | Nearest::NoMac => Word::NoMac,
            _ => Word::Never,
        });
        said.reading = Some(reading.clone());
        said.missing = self.tables.missing.clone();
        match nearest {
            Nearest::NotRead => {
                said.shown
                    .offers
                    .push(Offer::go("Read the switches", "/cameras/first"));
            }
            Nearest::Nothing => {
                said.nothing_to_look_for = true;
                said.shown.offers.push(edit("Write its address", device));
            }
            Nearest::NoMac => {
                said.address = Some(device.address.clone());
                said.shown
                    .offers
                    .push(edit("Write its MAC address", device));
                said.shown
                    .offers
                    .push(Offer::go("Read the routers", "/cameras/first"));
            }
            _ => {
                if let Some(first) = reading.not_read.first() {
                    said.shown.offers.push(Offer::go(
                        format!("Why {}?", first.name),
                        format!("/devices/{}", first.device_id),
                    ));
                }
            }
        }
        said
    }

    fn reading(&self, device: &Device) -> Reading {
        self.readings
            .get(&lab(device).map(str::to_string))
            .cloned()
            .unwrap_or_default()
    }
}

fn read(label: impl Into<String>, device_ids: Vec<String>) -> Offer {
    Offer::call(
        label,
        "collect.run",
        json!({"device_ids": device_ids, "kinds": ["mac_table", "arp", "neighbors", "interfaces"]}),
    )
}

fn edit(label: &str, device: &Device) -> Offer {
    Offer::go(label, format!("/cameras/c/{}?edit=1", device.id))
}
