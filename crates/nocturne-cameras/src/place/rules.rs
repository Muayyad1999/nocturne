//! What may be said about the place of a camera, from what was read and what
//! somebody wrote. Plain functions: nothing here asks anybody.
//!
//! Three rules carry the rest. **A port is exact only with a proof**: a small
//! switch with one living camera on it looks exactly like that camera plugged
//! in directly. **The building is not carried past a port with several devices
//! and no name**: the far end of that cable may be anywhere. And **nothing is
//! called gone** because a table does not list it. Which port it is at all is
//! found in [`super::near`].

use std::collections::{BTreeMap, HashMap};

use nocturne_app::model::{Device, Transport};
use nocturne_app::util::now_ms;
use nocturne_drivers::ifname;
use serde_json::json;

use super::ask::{self, Network, Switch, Tables, ip_of};
use super::ends::{self, End};
use super::line::{self, Said};
pub use super::near::Looked;
use super::near::{Nearest, Next, Seen, TOGETHER_MS};
use super::{Building, NotRead, Offer, Place, Places, Port, Reading, Word};
use crate::db::{LastSeen, World};
use crate::model::{Direct, How, Kind, OnBox};
use crate::say::time::{day, when};

/// A table older than this answers for then, not for now.
pub const OLD_MS: i64 = 24 * 60 * 60 * 1_000;
/// Boxes on boxes on boxes: nobody builds more, and a ring ends here.
const DEEPEST: usize = 6;

/// Whether nobody can ask it anything: a box somebody wrote down.
pub fn is_box(device: &Device) -> bool {
    device.transport == Transport::None && device.address.is_empty() && Kind::of(device).is_none()
}

/// How one box hangs on the network.
#[derive(Clone, Debug, PartialEq)]
struct Hangs {
    switch_id: String,
    port: Option<String>,
    /// Written by a person; else this many of its cameras, out of so many
    /// that are seen at all, are seen on that port.
    written: bool,
    seen: (usize, usize),
    /// The box in between, if it hangs on another box.
    over: Option<String>,
}

/// Every box with the port it hangs on.
struct Boxes {
    hangs: HashMap<String, Hangs>,
    /// Boxes whose cameras are seen on several ports, most of them on none:
    /// how many ports those are.
    split: HashMap<String, usize>,
}

impl Boxes {
    fn build(world: &World, tables: &Tables, looked: &Looked) -> Boxes {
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
        // What the cameras written on a box agree on. One of twenty seen
        // elsewhere has moved; where no port has more than half of them,
        // nobody can say where the box is, and nothing follows.
        let mut seen: BTreeMap<&str, Vec<&Seen>> = BTreeMap::new();
        for row in world.cameras() {
            if let Some(on) = &world.camera(&row.device.id).on_box
                && let Some(at) = looked.seen_on(&row.device.id)
            {
                seen.entry(on.device.as_str()).or_default().push(at);
            }
        }
        let mut hangs = HashMap::new();
        let mut split = HashMap::new();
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
                        seen: (0, 0),
                        over,
                    },
                );
            } else if let Some(all) = seen.get(id) {
                let mut ports: BTreeMap<(&str, String), (usize, &Seen)> = BTreeMap::new();
                for one in all {
                    let port = (one.switch_id.as_str(), ifname::short(&one.port));
                    ports.entry(port).or_insert((0, one)).0 += 1;
                }
                match ports.values().find(|(here, _)| here * 2 > all.len()) {
                    Some((here, at)) => {
                        hangs.insert(
                            id.to_string(),
                            Hangs {
                                switch_id: at.switch_id.clone(),
                                port: Some(at.port.clone()),
                                written: false,
                                seen: (*here, all.len()),
                                over: None,
                            },
                        );
                    }
                    None => {
                        split.insert(id.to_string(), ports.len());
                    }
                }
            }
        }
        Boxes { hangs, split }
    }

    /// The boxes somebody wrote on this port, and those that hang on them: in
    /// the table of the switch all of them are the same port.
    fn on<'a>(&'a self, world: &'a World, switch_id: &str, port: &str) -> Vec<&'a Device> {
        let mut found: Vec<&Device> = self
            .hangs
            .iter()
            .filter(|(_, hangs)| {
                hangs.written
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

/// Everything known about the place of every camera. `asking`: the tables are
/// being read at this moment, and these are those from before.
pub fn places(world: &World, tables: &Tables, asking: bool) -> Places {
    let looked = Looked::at(world, tables);
    let boxes = Boxes::build(world, tables, &looked);
    let mut readings: HashMap<Network, Reading> = HashMap::new();
    for row in world.cameras() {
        readings
            .entry(row.device.network())
            .or_insert_with_key(|network| reading(world, tables, asking, Some(network)));
    }
    let rules = Rules {
        world,
        tables,
        asking,
        readings,
        boxes: &boxes,
        looked: &looked,
        now: now_ms(),
    };
    Places {
        of: world
            .cameras()
            .map(|row| (row.device.id.clone(), rules.place(&row.device, 0)))
            .collect(),
        reading: reading(world, tables, asking, None),
    }
}

struct Rules<'a> {
    world: &'a World,
    tables: &'a Tables,
    asking: bool,
    /// What was looked at, for each lab and for the real network.
    readings: HashMap<Network, Reading>,
    boxes: &'a Boxes,
    looked: &'a Looked<'a>,
    now: i64,
}

/// How much was looked at: everywhere, or on one side only. A lab's switches
/// say nothing about the real network.
fn reading(world: &World, tables: &Tables, asking: bool, side: Option<&Network>) -> Reading {
    let switches: Vec<&Switch> = tables
        .switches
        .iter()
        .filter(|switch| side.is_none_or(|side| switch.network == *side))
        .collect();
    let mut reading = Reading {
        of: switches.len(),
        asking,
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
        in_a_query(&line::port_name(port))
    )
}

/// Every sign but the plainest ones as `%2F`: a port may be called `1/0/7`,
/// `ether1#wan` or `lan & dmz`.
fn in_a_query(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

impl Rules<'_> {
    fn place(&self, device: &Device, deep: usize) -> Place {
        let camera = self.world.camera(&device.id);
        let mut said = if let Some(through) = &camera.through {
            self.through(&through.recorder, through.channel, deep)
        } else {
            let nearest = self.looked.of(&device.id);
            match &camera.on_box {
                Some(on) if self.world.device(&on.device).is_some_and(is_box) => {
                    self.on_box(device, on, nearest)
                }
                on => self.on_network(device, nearest, on.as_ref(), camera.direct.as_ref(), deep),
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
        let mut how = self.looked.how(&device.id);
        how.append(&mut said.how);
        self.by_router(device, &mut said, &mut how);
        said.how = how;
        line::finish(said, self.now)
    }

    /// A camera known by its IP address alone is whatever a router says has
    /// that address. Where its table is older than the switch's, or another
    /// router says something else, the place may be that of another device.
    fn by_router(&self, device: &Device, said: &mut Said, how: &mut Vec<String>) {
        let Some(found) = self.looked.by_router(&device.id) else {
            return;
        };
        let (Some(asked), Some(seen)) = (found.mac_at, said.shown.at) else {
            return;
        };
        if said.shown.switch.is_none() && said.among.is_empty() && said.one_of.is_empty() {
            return;
        }
        let ip = &device.address;
        let why = if seen - asked > OLD_MS {
            format!(
                "the table that says which device has {ip} is of {}",
                when(asked, self.now)
            )
        } else if found
            .other_macs
            .iter()
            .any(|other| asked - other.at <= TOGETHER_MS)
        {
            format!("two routers say that different devices have {ip}")
        } else {
            return;
        };
        said.shown.exact = false;
        if let Some(building) = &mut said.shown.building {
            building.sure = false;
        }
        match &said.shown.doubt {
            None => said.shown.doubt = Some(why),
            Some(_) => how.push(why),
        }
        if said.written.is_none() {
            said.shown
                .offers
                .push(edit("Write its MAC address", device));
        }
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
        if let Some(hangs) = hangs
            && let Some(seen) = self.elsewhere(nearest, hangs)
            && let Some(switch) = self.world.device(&seen.switch_id)
        {
            said.shown.doubt = Some(format!(
                "written {}, but it is seen on {} since {}",
                day(on.at, self.now),
                line::on(&switch.name, &seen.port),
                when(seen.at, self.now)
            ));
        } else if let Some(hangs) = hangs
            && let Some(doubt) =
                self.was_elsewhere(camera, on, nearest, &hangs.switch_id, hangs.port.as_deref())
        {
            said.shown.doubt = Some(doubt);
        } else if let Some(ports) = self.boxes.split.get(&on.device) {
            said.shown.doubt = Some(format!(
                "the cameras written on {} are seen on {ports} different ports",
                device.name
            ));
        }
        if said.shown.doubt.is_some() {
            said.shown.exact = false;
            if let Some(building) = &mut said.shown.building {
                building.sure = false;
            }
        }
        if matches!(nearest, Nearest::Never) {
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

    /// Seen nowhere now, and after somebody wrote where it is it was seen
    /// somewhere else. A camera that has moved does not move back by falling
    /// silent, and that is the moment somebody is sent to it.
    fn was_elsewhere(
        &self,
        camera: &Device,
        on: &OnBox,
        nearest: &Nearest,
        switch_id: &str,
        port: Option<&str>,
    ) -> Option<String> {
        if !matches!(
            nearest,
            Nearest::Never | Nearest::NoMac | Nearest::Stranger | Nearest::NotRead
        ) {
            return None;
        }
        let last: &LastSeen = self.tables.last.get(&camera.id)?;
        let there = last.switch_id == switch_id
            && port.is_none_or(|port| ifname::same(port, &last.port))
            || self.looked.leads_to(&last.switch_id, &last.port, switch_id);
        if there
            || last.at <= on.at
            || !self.past_it(&last.switch_id, &last.port, last.at, switch_id)
            || !ask::still_its_own(last, camera, self.world, &self.tables.own_macs)
        {
            return None;
        }
        let switch = self.world.device(&last.switch_id)?;
        Some(format!(
            "written {}, but it was last seen on {}, {}",
            day(on.at, self.now),
            line::on(&switch.name, &last.port),
            when(last.at, self.now)
        ))
    }

    /// Whether a switch was seen not to be beyond a port: one that leads on may
    /// lead there as long as nobody has read that switch since.
    fn past_it(&self, from: &str, port: &str, at: i64, switch_id: &str) -> bool {
        self.looked.known_beyond(from, port).is_empty() || self.read_since(switch_id, at)
    }

    fn read_since(&self, switch_id: &str, at: i64) -> bool {
        self.tables
            .switches
            .iter()
            .find(|switch| switch.device_id == switch_id)
            .and_then(|switch| switch.read_at)
            .is_some_and(|read| read + TOGETHER_MS >= at)
    }

    /// A port the camera is seen on that is neither the one of its box nor the
    /// way there.
    fn elsewhere<'n>(&self, nearest: &'n Nearest, hangs: &Hangs) -> Option<&'n Seen> {
        let all: Vec<&Seen> = match nearest {
            Nearest::On(seen) => std::iter::once(seen).chain(seen.later.as_deref()).collect(),
            Nearest::Two(one, other) => vec![one, other],
            Nearest::Among(all) => all.iter().collect(),
            Nearest::Behind { via, .. } => vec![via],
            _ => return None,
        };
        let on_it = |seen: &Seen| {
            seen.switch_id == hangs.switch_id
                && hangs
                    .port
                    .as_deref()
                    .is_none_or(|port| ifname::same(&seen.port, port))
        };
        let own = all.iter().copied().find(|seen| on_it(seen));
        all.into_iter().find(|seen| {
            let on_the_way = seen.switch_id != hangs.switch_id
                && self
                    .looked
                    .leads_to(&seen.switch_id, &seen.port, &hangs.switch_id);
            !on_it(seen)
                && !on_the_way
                && match own {
                    // Its box's port lists it: what is written is so, unless a
                    // port with no more devices on it has listed it since, or
                    // one of a switch that reaches the box by another port.
                    Some(own) => {
                        seen.at > own.at + TOGETHER_MS
                            && (seen.others <= own.others
                                || self.looked.leads_there_elsewhere(
                                    &seen.switch_id,
                                    &seen.port,
                                    &hangs.switch_id,
                                ))
                    }
                    // A port that leads on may lead to the box, as long as
                    // nobody has read the switch the box hangs on.
                    None => !seen.leads_on || self.read_since(&hangs.switch_id, seen.at),
                }
        })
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
            let (here, all) = hangs.seen;
            format!(
                "{} written on {} that {} seen, {} on {}",
                if here == all {
                    "every camera".to_string()
                } else {
                    format!("{here} of the {all} cameras")
                },
                on.name,
                if here == all { "was" } else { "were" },
                if here == all { "was seen" } else { "were seen" },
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
        direct: Option<&Direct>,
        deep: usize,
    ) -> Said {
        // A port of a switch that can be read, by somebody's word or a list's.
        let written =
            written.and_then(|on| self.world.device(&on.device).map(|switch| (on, switch)));
        match nearest {
            Nearest::On(seen) => match &seen.later {
                Some(later) => self.two(seen, later),
                None => self.on_port(device, seen, written, direct),
            },
            Nearest::Two(one, other) => self.two(one, other),
            Nearest::Among(all) => {
                // Whoever named the box on a port has said that the port does
                // not lead to the rest of the network, and so does a telephone.
                let mut told = all.iter().filter(|seen| {
                    !self
                        .boxes
                        .on(self.world, &seen.switch_id, &seen.port)
                        .is_empty()
                        || seen.others == 1 && self.phone_on(&seen.switch_id, &seen.port).is_some()
                });
                match (told.next(), told.next()) {
                    (Some(seen), None) => {
                        let mut said = self.on_port(device, seen, written, direct);
                        self.unless(&mut said, seen, all);
                        said
                    }
                    _ => self.among(all),
                }
            }
            Nearest::Behind { via, next } => {
                let boxes = self.boxes.on(self.world, &via.switch_id, &via.port);
                match (boxes.is_empty(), next.read_at) {
                    (true, _) => self.behind_switch(via, next),
                    // That switch was read and does not list it, so it is on
                    // what somebody wrote down beside it.
                    (false, Some(at)) if at + TOGETHER_MS >= via.at => {
                        self.on_port(device, via, written, direct)
                    }
                    (false, _) => self.box_or_switch(via, next, &boxes),
                }
            }
            Nearest::Answered(owner) => self.answered(device, owner, deep),
            _ => {
                if let Some((on, switch)) = written {
                    return self.written_only(device, on, switch, nearest);
                }
                self.nowhere(device, nearest)
            }
        }
    }

    /// It is listed on a port somebody has named, and on others. They are on
    /// the way there only if more devices are behind each of them, and if none
    /// of them has listed it since.
    fn unless(&self, said: &mut Said, seen: &Seen, all: &[Seen]) {
        let others = || all.iter().filter(|other| *other != seen);
        let later = others().find(|other| other.at > seen.at + TOGETHER_MS);
        let Some(other) = later.or_else(|| others().find(|other| other.others <= seen.others))
        else {
            return;
        };
        let Some(switch) = self.world.device(&other.switch_id) else {
            return;
        };
        let port = line::on(&switch.name, &other.port);
        let why = if later.is_some() {
            format!("but seen on {port} since {}", when(other.at, self.now))
        } else {
            format!("unless it is behind {port}: which of them leads to the other is not known")
        };
        said.shown.exact = false;
        if let Some(building) = &mut said.shown.building {
            building.sure = false;
        }
        match &said.shown.doubt {
            None => said.shown.doubt = Some(why),
            Some(_) => said.how.push(why),
        }
        said.shown
            .offers
            .insert(0, self.read_again(&self.named([seen, other])));
    }

    /// The switches known to be beyond a port, where one of them was not read
    /// since: what the port lists may hang on that one, whatever box stands in
    /// between. One that is not in the inventory nobody can read.
    fn unread_beyond(&self, seen: &Seen) -> Option<Vec<String>> {
        let all = self.looked.known_beyond(&seen.switch_id, &seen.port);
        let unread: Vec<Option<&str>> = all
            .into_iter()
            .filter(|id| id.is_none_or(|id| !self.read_since(id, seen.at)))
            .collect();
        let ids = || unread.iter().flatten().map(ToString::to_string).collect();
        (!unread.is_empty()).then(ids)
    }

    fn on_port(
        &self,
        camera: &Device,
        seen: &Seen,
        written: Option<(&OnBox, &Device)>,
        said_so: Option<&Direct>,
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
        // "Plugged in directly" was said of one port. On the next one the
        // camera is moved to it says nothing.
        let direct = said_so
            .is_some_and(|said| said.switch == switch.id && ifname::same(&said.port, &seen.port));
        if let Some((on, by)) = written
            && !agrees
            && on.port.is_some()
            // The later word of a person counts.
            && !said_so.is_some_and(|said| direct && said.at > on.at)
        {
            said.shown.doubt = Some(format!(
                "{} is written since {}",
                line::at(&by.name, on.port.as_deref()),
                day(on.at, self.now)
            ));
        } else if let Some(before) = said_so
            && !direct
            && let Some(by) = self.world.device(&before.switch)
        {
            said.shown.doubt = Some(format!(
                "said to be plugged in directly on {} since {}",
                line::on(&by.name, &before.port),
                day(before.at, self.now)
            ));
        }

        said.old = Some(seen.at).filter(|at| self.now - at > OLD_MS);
        if said.old.is_some() {
            said.shown.offers.push(read(
                format!("Read {}", switch.name),
                vec![switch.id.clone()],
            ));
        }
        if !seen.shared.is_empty() {
            // Something on that port answers for all of them, and where its
            // cables lead is not in the table of a switch.
            said.shown.word = Word::Behind;
            said.shared_by = seen.shared.clone();
            said.shown
                .offers
                .push(Offer::go("Name what is there", name_it(switch, &seen.port)));
            return said;
        }

        if let Some(unread) = self.unread_beyond(seen) {
            said.shown.word = Word::Behind;
            said.leads_on = true;
            if !unread.is_empty() {
                said.shown.offers.push(read("Read what is there", unread));
            }
            return said;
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
        if seen.leads_on {
            said.shown.word = Word::Behind;
            said.leads_on = true;
            said.shown
                .offers
                .push(Offer::go("Name what is there", name_it(switch, &seen.port)));
            return said;
        }
        match seen.others {
            0 => {
                said.shown.building = building_of(switch, "switch", self.stays_near(seen));
                said.shown.exact = said.shown.doubt.is_none() && (direct || agrees);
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
                            "set": {"direct": {"switch": switch.id, "port": port}},
                        }]}),
                    ));
                    // Most small switches that feed cameras cannot be asked,
                    // so this is one press in the list as well.
                    said.shown.offers.push(
                        Offer::go(
                            "A small switch stands between: name it",
                            name_it(switch, &seen.port),
                        )
                        .beside("Small switch"),
                    );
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
                    said.shown.exact = said.shown.doubt.is_none();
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
        self.tables
            .neighbours
            .get(switch_id)?
            .iter()
            .find(|neighbour| {
                ends::says(neighbour) == Some(End::Telephone)
                    && ifname::same(&neighbour.local_interface, port)
            })
            .map(|neighbour| neighbour.device.clone())
    }

    /// Two ports, and it is on one of them, or has two sockets.
    fn two(&self, one: &Seen, other: &Seen) -> Said {
        let mut said = Said::new(Word::Conflict);
        let names = self.named([one, other]);
        said.one_of = names
            .iter()
            .map(|(switch, seen)| line::on(&switch.name, &seen.port))
            .collect();
        for (switch, seen) in &names {
            said.how
                .push(format!("{} read {}", switch.name, when(seen.at, self.now)));
        }
        said.conflict = Some(if one.later.is_some() {
            let since = when(other.at, self.now);
            format!("the second was read later, at {since}, and does not lead to the first")
        } else if (one.at - other.at).abs() > TOGETHER_MS {
            "one of them is old".into()
        } else {
            "it has two sockets, or one of these ports leads to the other".into()
        });
        // Where both are ends of a cable and stand in one building, so does it.
        // The port it is most likely on must be its own for that: behind one
        // with several the cable may lead anywhere.
        if one.later.is_none()
            && one.others == 0
            && let [Some((first, sure)), Some((second, as_sure))] =
                [one, other].map(|seen| self.ends_in(seen))
            && first.site.eq_ignore_ascii_case(&second.site)
        {
            let sure = sure && as_sure && other.others == 0;
            said.shown.building = building_of(first, "switch", sure);
        }
        said.shown.at = Some(one.at.min(other.at));
        said.shown.offers.push(self.read_again(&names));
        said
    }

    /// Whose building the cable of a port ends in, and whether that is sure:
    /// the one of the box somebody named there, else the one of the switch.
    fn ends_in(&self, seen: &Seen) -> Option<(&Device, bool)> {
        let switch = self.world.device(&seen.switch_id)?;
        match self
            .boxes
            .on(self.world, &seen.switch_id, &seen.port)
            .as_slice()
        {
            [] => Some((switch, self.stays_near(seen))),
            [one] if !one.site.is_empty() => Some((one, true)),
            _ => None,
        }
    }

    /// A hundred metres of copper seldom leave the building. Glass does, and a
    /// port for many networks was made for a switch.
    fn stays_near(&self, seen: &Seen) -> bool {
        let port = (seen.switch_id.clone(), ifname::short(&seen.port));
        !seen.carries && !self.tables.fibre.contains(&port)
    }

    /// Several ports with others on them, and it is behind one of them.
    fn among(&self, all: &[Seen]) -> Said {
        let mut said = Said::new(Word::Conflict);
        let names = self.named(all);
        said.among = names
            .iter()
            .map(|(switch, seen)| line::on(&switch.name, &seen.port))
            .collect();
        said.shown.at = all.iter().map(|seen| seen.at).min();
        said.how.push(format!(
            "{}nothing read so far says which of these ports leads to which: neither a neighbour \
             protocol nor the switches' own addresses",
            if all.iter().all(|seen| seen.others > 0) {
                "every one of them has learnt other devices as well, and "
            } else {
                ""
            }
        ));
        said.shown.offers.push(self.read_again(&names));
        if let Some((switch, seen)) = names.first() {
            said.shown
                .offers
                .push(Offer::go("Name what is there", name_it(switch, &seen.port)));
        }
        said
    }

    fn named<'s>(&self, all: impl IntoIterator<Item = &'s Seen>) -> Vec<(&Device, &'s Seen)> {
        all.into_iter()
            .filter_map(|seen| Some((self.world.device(&seen.switch_id)?, seen)))
            .collect()
    }

    fn read_again(&self, names: &[(&Device, &Seen)]) -> Offer {
        let mut ids: Vec<String> = Vec::new();
        for (switch, _) in names {
            if !ids.contains(&switch.id) {
                ids.push(switch.id.clone());
            }
        }
        match names {
            [(one, _), (two, _)] if one.id != two.id => read("Read both again", ids),
            [(one, _), ..] if ids.len() == 1 => read(format!("Read {}", one.name), ids),
            _ => read("Read them again", ids),
        }
    }

    /// On a box somebody wrote on that port, or on the switch that was never
    /// read and is there as well.
    fn box_or_switch(&self, via: &Seen, next: &Next, boxes: &[&Device]) -> Said {
        let mut said = self.behind_switch(via, next);
        let Some(switch) = self.world.device(&via.switch_id) else {
            return said;
        };
        said.shown.word = Word::OneOf;
        said.shown.on_box = None;
        said.shown.building = None;
        said.shown.switch = Some(port_of(switch, Some(&via.port)));
        said.one_of = boxes.iter().map(|one| one.name.clone()).collect();
        said.one_of.push(next.name.clone());
        said
    }

    /// Its IP address is answered by another device of the inventory.
    fn answered(&self, device: &Device, owner: &str, deep: usize) -> Said {
        let Some(owner) = self.world.device(owner) else {
            return Said::new(Word::Never);
        };
        let recorder = matches!(Kind::of(owner), Some(Kind::Recorder | Kind::Encoder));
        let mut said = Said::new(if recorder {
            Word::Recorder
        } else {
            Word::NoMac
        });
        said.address = Some(device.address.clone());
        said.answered_by = Some(owner.name.clone());
        said.how.push(format!(
            "that MAC address is the one of {}, which answers for it",
            owner.name
        ));
        if recorder && deep < 2 {
            // Somewhere on a cable of the recorder, which may leave the
            // building, or reached through it from anywhere.
            let place = self.place(owner, deep + 1).shown;
            said.shown.building = place.building.map(|building| Building {
                sure: false,
                from: "recorder".into(),
                ..building
            });
            said.shown.at = place.at;
        } else if !recorder {
            said.shown
                .offers
                .push(edit("Write its MAC address", device));
        }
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
    fn written_only(
        &self,
        device: &Device,
        on: &OnBox,
        switch: &Device,
        nearest: &Nearest,
    ) -> Said {
        let elsewhere = self.was_elsewhere(device, on, nearest, &switch.id, on.port.as_deref());
        let mut said = Said::new(if on.port.is_some() {
            Word::BoxPort
        } else {
            Word::Box
        });
        said.written = Some((on.how, on.by.clone(), on.at));
        // It can be read, so it is the switch, and not a box below one.
        said.shown.switch = Some(port_of(switch, on.port.as_deref()));
        said.shown.building = building_of(switch, "switch", elsewhere.is_none());
        said.how
            .push(format!("written by {} on {}", on.by, day(on.at, self.now)));
        said.shown.doubt = elsewhere
            .or_else(|| matches!(nearest, Nearest::Never).then(|| "no table lists it now".into()));
        said
    }

    fn nowhere(&self, device: &Device, nearest: &Nearest) -> Said {
        // Seen once is more than never, whatever the reason now.
        if !matches!(nearest, Nearest::Nothing)
            && let Some(last) = self.tables.last.get(&device.id)
            && ask::still_its_own(last, device, self.world, &self.tables.own_macs)
            && let Some(switch) = self.world.device(&last.switch_id)
        {
            let mut said = Said::new(Word::Last);
            said.shown.switch = Some(port_of(switch, Some(&last.port)));
            // A port with several others said nothing about the building while
            // it was seen there, and says no more now.
            let boxes = self.boxes.on(self.world, &switch.id, &last.port);
            said.shown.building = match boxes.as_slice() {
                [one] => building_of(one, "box", false),
                [] if last.others == 0 => building_of(switch, "switch", false),
                _ => None,
            };
            said.shown.doubt = (*nearest == Nearest::Stranger)
                .then(|| ip_of(device))
                .flatten()
                .map(|ip| format!("and {ip} is answered by another MAC address than its own"));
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
        if self.asking {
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
            Nearest::Nothing | Nearest::NoMac | Nearest::Stranger => Word::NoMac,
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
            Nearest::Stranger => {
                said.stranger = true;
                said.address = Some(device.address.clone());
                said.shown
                    .offers
                    .push(edit("Write its MAC address", device));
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
            .get(&device.network())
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
