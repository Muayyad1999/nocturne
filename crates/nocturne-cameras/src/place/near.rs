//! On which port each camera is, by the tables alone: whose address it
//! answers with, which of the ports that list it is its own, and when that
//! cannot be told.
//!
//! A switch lists an address on every port its frames came in by, so one
//! camera stands in the tables of half the network, once on its own port and
//! otherwise on the way there. Nothing in a table says which is which. What
//! tells them apart is used here, and where nothing does, no port is named as
//! the one.

use std::collections::{BTreeSet, HashMap, HashSet};

use nocturne_app::model::Device;
use nocturne_drivers::ifname;
use nocturne_drivers::model::Neighbor;

use super::ask::{self, Found, Network, Sighting, Tables};
use super::ends;
use crate::db::World;
use crate::model::{Kind, mac};

/// Two tables read within this time were read together. An address seen
/// elsewhere later than that has gone there, or comes and goes.
pub const TOGETHER_MS: i64 = 5 * 60 * 1_000;

/// A camera on a port of a switch that can be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub switch_id: String,
    pub port: String,
    pub others: usize,
    pub at: i64,
    /// Another switch is known to be at the end of that port: the way there,
    /// not the place.
    pub leads_on: bool,
    /// Somebody made the port one that carries many networks, or a bundle of
    /// several. A camera alone on it is alone by chance.
    pub carries: bool,
    /// The cameras that answer with the same MAC address, by name. Something
    /// on that port speaks for all of them.
    pub shared: Vec<String>,
    /// Another switch, which does not reach this one through that port, has
    /// listed it there since.
    pub later: Option<Box<Seen>>,
}

/// The switch a port leads to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Next {
    pub name: String,
    pub device_id: Option<String>,
    pub read_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Nearest {
    /// Nothing to look for: no address and no MAC address.
    Nothing,
    /// No switch has been read.
    NotRead,
    /// Its IP address is in no router's table, so its MAC is not known.
    NoMac,
    /// Its IP address is answered by the MAC address of this other device.
    Answered(String),
    /// Its IP address is answered by another MAC address than its own, and its
    /// own is in no table.
    Stranger,
    Never,
    On(Seen),
    /// Two ports it may be plugged into, and it is at one of them or has two
    /// sockets.
    Two(Seen, Seen),
    /// Several ports with others on them, and nothing says which of them leads
    /// to which.
    Among(Vec<Seen>),
    /// The last port that holds it leads to a switch that does not list it.
    Behind {
        via: Seen,
        next: Next,
    },
}

/// By which address one camera was looked for, and what came of it.
#[derive(Default)]
struct Looking<'a> {
    found: Option<&'a Found>,
    mac: Option<&'a str>,
    /// How well that address is known to be its own.
    claim: Claim,
    stranger: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Claim {
    /// A router says that its IP address is there. Whoever stands for others
    /// answers so for each of them.
    #[default]
    Address,
    Label,
    /// A router says it of a recorder. That goes before a label: a recorder is
    /// what most often stands for cameras, and a list made by a search gives
    /// its address to all of them.
    Recorder,
    /// Read from the device itself.
    Own,
}

/// What is at the end of a port and may lead on: its name, and the device of
/// the inventory it is.
type Beyond<'a> = (String, Option<&'a Device>);

/// The tables as seen for every camera.
pub struct Looked<'a> {
    world: &'a World,
    tables: &'a Tables,
    /// What a neighbour protocol says is at the end of a port, by switch and
    /// short name of the port. There are several where a small switch passes
    /// their words on, and none where only things are at which the network
    /// ends.
    neighbours: HashMap<(&'a str, String), Vec<Beyond<'a>>>,
    /// The switches each switch knows of, with the port towards them.
    links: HashMap<&'a str, BTreeSet<(String, &'a str)>>,
    nearest: HashMap<&'a str, Nearest>,
    by: HashMap<&'a str, By<'a>>,
}

/// What a camera was looked for by, and what came of it.
struct By<'a> {
    found: &'a Found,
    mac: Option<&'a str>,
    /// By the word of a router alone, and not by an address of its own.
    router: bool,
}

/// By which addresses a neighbour is known to be one of the cameras, each in
/// its network: one that gives itself no name is listed by its address.
struct Ends(HashSet<(Network, String)>);

impl Ends {
    fn of(world: &World, tables: &Tables) -> Ends {
        let mut all = HashSet::new();
        for row in world.cameras() {
            let network = row.device.network();
            for address in ask::questions(&row.device, world, &tables.own_macs) {
                all.insert((network.clone(), address));
            }
        }
        Ends(all)
    }

    fn is_one(&self, network: &Network, neighbour: &Neighbor) -> bool {
        let is = |address: String| self.0.contains(&(network.clone(), address));
        [&neighbour.device, &neighbour.remote_interface]
            .into_iter()
            .filter_map(|text| mac(text))
            .any(is)
            || neighbour
                .address
                .trim()
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| is(ip.to_string()))
    }
}

impl<'a> Looked<'a> {
    pub fn at(world: &'a World, tables: &'a Tables) -> Looked<'a> {
        let mut looked = Looked {
            world,
            tables,
            neighbours: HashMap::new(),
            links: HashMap::new(),
            nearest: HashMap::new(),
            by: HashMap::new(),
        };
        looked.read_links();
        let cameras: Vec<(&Device, Network, Looking)> = world
            .cameras()
            .map(|row| {
                let network = row.device.network();
                let looking = looked.look(&row.device, &network);
                (&row.device, network, looking)
            })
            .collect();
        let claims = looked.claims(&cameras);
        for (device, network, looking) in &cameras {
            let all = looking
                .mac
                .and_then(|mac| claims.get(&(network.clone(), mac)))
                .map_or(&[][..], Vec::as_slice);
            let nearest = looked.nearest(device, network, looking, all);
            looked.nearest.insert(&device.id, nearest);
            if let Some(found) = looking.found {
                let by = By {
                    found,
                    mac: looking.mac,
                    router: matches!(looking.claim, Claim::Address | Claim::Recorder),
                };
                looked.by.insert(&device.id, by);
            }
        }
        looked
    }

    fn read_links(&mut self) {
        let (world, tables) = (self.world, self.tables);
        let cameras = Ends::of(world, tables);
        for (id, neighbours) in &tables.neighbours {
            let Some(switch) = world.device(id) else {
                continue;
            };
            let network = switch.network();
            for neighbour in neighbours {
                let port = ifname::short(&neighbour.local_interface);
                let known = world.neighbour(&network, &neighbour.device);
                let beyond = self
                    .neighbours
                    .entry((&switch.id, port.clone()))
                    .or_default();
                let camera = known.is_some_and(|device| Kind::of(device).is_some())
                    || cameras.is_one(&network, neighbour);
                // What is kept here as a switch is one, whatever it says.
                let kept = known.is_some_and(|device| {
                    let mut switches = tables.switches.iter();
                    switches.any(|one| one.device_id == device.id)
                });
                if camera || (!kept && ends::says(neighbour).is_some()) {
                    continue;
                }
                if let Some(other) = known {
                    let links = self.links.entry(&switch.id).or_default();
                    links.insert((port, &other.id));
                }
                // One may speak two protocols and say its name in two lengths.
                let name = known.map_or(&neighbour.device, |device| &device.name);
                let short = |name: &str| name.split('.').next().unwrap_or_default().to_lowercase();
                if !beyond.iter().any(|(other, _)| short(other) == short(name)) {
                    beyond.push((name.clone(), known));
                }
            }
        }
        for (id, ports) in &tables.leads {
            for (port, others) in ports {
                let all = others.iter().map(|other| (port.clone(), other.as_str()));
                self.links.entry(id).or_default().extend(all);
            }
        }
    }

    /// Everybody who has a claim to an address one of the cameras was looked
    /// for by, the best claim first.
    fn claims(
        &self,
        cameras: &[(&'a Device, Network, Looking<'a>)],
    ) -> HashMap<(Network, &'a str), Vec<(Claim, &'a Device)>> {
        let (world, tables) = (self.world, self.tables);
        let mut claims: HashMap<(Network, &str), Vec<(Claim, &Device)>> = HashMap::new();
        for (device, network, looking) in cameras {
            if let Some(mac) = looking.mac {
                let all = claims.entry((network.clone(), mac)).or_default();
                all.push((looking.claim, *device));
            }
        }
        // Whether or not it was looked for by it: a recorder has two sockets,
        // and a router was not looked for at all.
        for row in &world.rows {
            let network = row.device.network();
            let label = world.camera(&row.device.id).label.as_ref();
            let own = tables.own_macs.get(&row.device.id).into_iter().flatten();
            for (claim, mac) in own.map(|mac| (Claim::Own, mac)).chain(
                label
                    .and_then(|label| label.mac.as_ref())
                    .map(|mac| (Claim::Label, mac)),
            ) {
                if let Some(all) = claims.get_mut(&(network.clone(), mac.as_str()))
                    && !all.iter().any(|(_, device)| device.id == row.device.id)
                {
                    all.push((claim, &row.device));
                }
            }
        }
        for all in claims.values_mut() {
            all.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
        }
        claims
    }

    pub fn of(&self, device_id: &str) -> &Nearest {
        self.nearest.get(device_id).unwrap_or(&Nearest::Never)
    }

    /// Step by step, how its address was looked for.
    pub fn how(&self, device_id: &str) -> Vec<String> {
        self.by
            .get(device_id)
            .map(|by| by.found.how.clone())
            .unwrap_or_default()
    }

    /// The MAC address it was looked for by.
    pub fn mac(&self, device_id: &str) -> Option<&str> {
        self.by.get(device_id)?.mac
    }

    /// The answer of the routers, where nothing but that says which device it
    /// is. What has an IP address today is not what had it last week.
    pub fn by_router(&self, device_id: &str) -> Option<&Found> {
        self.by
            .get(device_id)
            .filter(|by| by.router)
            .map(|by| by.found)
    }

    /// The port to remember a camera by: one it was on, and not one on the way
    /// to it or one somebody else may have been seen on.
    pub fn seen_on(&self, device_id: &str) -> Option<&Seen> {
        match self.of(device_id) {
            Nearest::On(seen)
                if !seen.leads_on && seen.shared.is_empty() && seen.later.is_none() =>
            {
                Some(seen)
            }
            _ => None,
        }
    }

    fn here(&self, sighting: &Sighting, network: &Network) -> bool {
        self.world
            .device(&sighting.device_id)
            .is_some_and(|switch| switch.network() == *network)
    }

    /// By what names the thing first. Its IP address counts only where nothing
    /// says that another thing has it now.
    fn look(&self, device: &Device, network: &Network) -> Looking<'a> {
        let tables: &'a Tables = self.tables;
        let own = tables.own_macs.get(&device.id);
        let macs = ask::macs_of(device, self.world, &tables.own_macs);
        let mut unseen = None;
        for mac in &macs {
            let Some((mac, found)) = tables
                .found
                .get(network)
                .and_then(|answers| answers.get_key_value(mac))
            else {
                continue;
            };
            let looking = Looking {
                found: Some(found),
                mac: Some(mac),
                claim: if own.is_some_and(|own| own.contains(mac)) {
                    Claim::Own
                } else {
                    Claim::Label
                },
                stranger: false,
            };
            if found.sightings.iter().any(|one| self.here(one, network)) {
                return looking;
            }
            unseen.get_or_insert(looking);
        }
        let by_address = ask::ip_of(device).and_then(|ip| {
            let found = tables.answer(network, &ip)?;
            Some((found, found.mac.as_deref()?))
        });
        match (by_address, unseen) {
            (Some((_, mac)), Some(unseen)) => Looking {
                stranger: !macs.iter().any(|own| own.eq_ignore_ascii_case(mac)),
                ..unseen
            },
            (Some((found, mac)), None) => Looking {
                found: Some(found),
                mac: Some(mac),
                claim: match Kind::of(device) {
                    Some(Kind::Recorder | Kind::Encoder) => Claim::Recorder,
                    _ => Claim::Address,
                },
                stranger: false,
            },
            (None, Some(unseen)) => unseen,
            (None, None) => Looking::default(),
        }
    }

    fn nearest(
        &self,
        device: &Device,
        network: &Network,
        looking: &Looking,
        claims: &[(Claim, &Device)],
    ) -> Nearest {
        let tables = self.tables;
        let (Some(found), Some(_)) = (looking.found, looking.mac) else {
            return if ask::questions(device, self.world, &tables.own_macs).is_empty() {
                Nearest::Nothing
            } else if self.nobody_read(network) {
                Nearest::NotRead
            } else {
                Nearest::NoMac
            };
        };
        // One address is one device's. Whoever else answers with it is not
        // where it is seen: something there speaks for him.
        let best = claims.first().map_or(Claim::Address, |(claim, _)| *claim);
        let mut first = claims.iter().take_while(|(claim, _)| *claim == best);
        let owner = match (best, first.next(), first.next()) {
            (Claim::Address, ..) => None,
            (_, Some((_, owner)), None) => Some(*owner),
            _ => None,
        };
        let shared: Vec<String> = match owner {
            Some(owner) if owner.id == device.id => Vec::new(),
            Some(owner) => return Nearest::Answered(owner.id.clone()),
            None => claims
                .iter()
                .filter(|(_, other)| other.id != device.id)
                .map(|(_, other)| other.name.clone())
                .collect(),
        };
        let sightings: Vec<Seen> = found
            .sightings
            .iter()
            .filter(|sighting| self.here(sighting, network))
            .map(|sighting| self.as_seen(sighting, &shared))
            .collect();
        if sightings.is_empty() {
            return if self.nobody_read(network) {
                Nearest::NotRead
            } else if looking.stranger {
                Nearest::Stranger
            } else {
                Nearest::Never
            };
        }
        self.among(sightings)
    }

    fn nobody_read(&self, network: &Network) -> bool {
        !self
            .tables
            .switches
            .iter()
            .any(|switch| switch.read_at.is_some() && switch.network == *network)
    }

    fn as_seen(&self, sighting: &Sighting, shared: &[String]) -> Seen {
        let by_address = self
            .tables
            .led_to(&sighting.device_id, &sighting.interface)
            .next()
            .is_some();
        let port = ifname::short(&sighting.interface);
        // Topology takes every neighbour for a device of the network. A
        // camera or a telephone that says what it is, is the end of it.
        let ends = matches!(
            self.neighbours
                .get(&(sighting.device_id.as_str(), port.clone())),
            Some(beyond) if beyond.is_empty()
        );
        let trunk = || {
            self.tables
                .trunks
                .contains(&(sighting.device_id.clone(), port.clone()))
        };
        Seen {
            switch_id: sighting.device_id.clone(),
            port: sighting.interface.clone(),
            others: sighting.macs_on_port.saturating_sub(1),
            at: sighting.seen_at,
            leads_on: sighting.kind == "uplink" && !ends || by_address,
            carries: sighting.kind == "trunk" || ends && trunk(),
            shared: shared.to_vec(),
            later: None,
        }
    }

    /// Which of the ports that list one address is the one it is on.
    fn among(&self, sightings: Vec<Seen>) -> Nearest {
        let mut ends: Vec<&Seen> = sightings.iter().filter(|seen| !seen.leads_on).collect();
        ends.sort_by_key(|seen| (seen.carries, seen.others, std::cmp::Reverse(seen.at)));
        let Some(first) = ends.first().copied() else {
            return self.beyond(&sightings);
        };
        // With a third one that may be it as well, naming two of them would leave
        // out the right one.
        let third = ends
            .get(2)
            .is_some_and(|third| !third.carries && (first.others > 0 || third.others == 0));
        if let Some(second) = ends.get(1)
            && !first.carries
            && !second.carries
            && !third
        {
            return Nearest::Two(first.clone(), (*second).clone());
        }
        if first.others > 0 || third {
            // The port with the fewest others is not the nearest because of
            // that: seen from a small switch, the whole network is at the end
            // of one port with a few of its addresses. What does not reach
            // this switch may be nearer itself.
            let more = sightings.iter().filter(|other| {
                other.switch_id != first.switch_id
                    && !self.leads_to(&other.switch_id, &other.port, &first.switch_id)
            });
            let all: Vec<Seen> = std::iter::once(first).chain(more).cloned().collect();
            if all.len() > 1 {
                return Nearest::Among(all);
            }
        }
        let mut seen = first.clone();
        seen.later = sightings
            .iter()
            .filter(|other| {
                other.switch_id != first.switch_id
                    && other.at > first.at + TOGETHER_MS
                    && !self.leads_to(&other.switch_id, &other.port, &first.switch_id)
            })
            .max_by_key(|other| other.at)
            .map(|other| Box::new(other.clone()));
        Nearest::On(seen)
    }

    /// Every port that lists it leads on. The one whose far side does not list
    /// it is the end of what was read; the others are looked at from the wrong
    /// side.
    fn beyond(&self, sightings: &[Seen]) -> Nearest {
        let mut behind: Vec<(&Seen, Next)> = sightings
            .iter()
            .filter_map(|seen| {
                let next = self.next(seen)?;
                let lists_it = next
                    .device_id
                    .as_ref()
                    .is_some_and(|id| sightings.iter().any(|other| &other.switch_id == id));
                (!lists_it).then_some((seen, next))
            })
            .collect();
        behind.sort_by_key(|(seen, _)| (seen.others, std::cmp::Reverse(seen.at)));
        match (behind.into_iter().next(), sightings) {
            (Some((via, next)), _) => Nearest::Behind {
                via: via.clone(),
                next,
            },
            (None, [one]) => Nearest::On(one.clone()),
            (None, _) => {
                let mut all = sightings.to_vec();
                all.sort_by_key(|seen| seen.others);
                Nearest::Among(all)
            }
        }
    }

    /// The switch at the other end of a port: by the word of a neighbour
    /// protocol, or by the one address of a switch that port has learnt. Where
    /// there are several, any of them may be the next.
    fn next(&self, seen: &Seen) -> Option<Next> {
        let (name, known) = match self
            .neighbours
            .get(&(seen.switch_id.as_str(), ifname::short(&seen.port)))
        {
            Some(beyond) if beyond.len() > 1 => return None,
            Some(beyond) if beyond.len() == 1 => beyond[0].clone(),
            _ => {
                let mut all = self.tables.led_to(&seen.switch_id, &seen.port);
                let only = self.world.device(all.next()?)?;
                if all.next().is_some() {
                    return None;
                }
                (only.name.clone(), Some(only))
            }
        };
        let read_at = known.and_then(|device| {
            self.tables
                .switches
                .iter()
                .find(|switch| switch.device_id == device.id)?
                .read_at
        });
        Some(Next {
            name,
            device_id: known.map(|device| device.id.clone()),
            read_at,
        })
    }

    /// Every switch known to be somewhere beyond a port, the next ones and
    /// those behind them. None for one that is not in the inventory.
    pub(super) fn known_beyond(&self, switch_id: &str, port: &str) -> Vec<Option<&str>> {
        let port = ifname::short(port);
        let strangers = self
            .neighbours
            .get(&(switch_id, port.clone()))
            .into_iter()
            .flatten()
            .filter(|(_, known)| known.is_none())
            .map(|_| None);
        let links = self.links.get(switch_id).into_iter().flatten();
        links
            .filter(|(own, _)| *own == port)
            .map(|(_, other)| Some(*other))
            .chain(strangers)
            .collect()
    }

    /// Whether a switch is known to reach another one by a port that is not
    /// this one: what it lists here is then not on the way there.
    pub(super) fn leads_there_elsewhere(&self, from: &str, port: &str, to: &str) -> bool {
        let port = ifname::short(port);
        self.links
            .get(from)
            .into_iter()
            .flatten()
            .any(|(own, _)| *own != port && self.leads_to(from, own, to))
    }

    /// Whether a port of one switch is known to be the way to another one.
    pub(super) fn leads_to(&self, from: &str, port: &str, to: &str) -> bool {
        let links = |id: &str| self.links.get(id).into_iter().flatten();
        let port = ifname::short(port);
        let mut next: Vec<(&str, &str)> = links(from)
            .filter(|(own, _)| *own == port)
            .map(|(_, other)| (from, *other))
            .collect();
        let mut met: HashSet<&str> = HashSet::from([from]);
        while let Some((before, at)) = next.pop() {
            if at == to {
                return true;
            }
            if !met.insert(at) {
                continue;
            }
            // On from there by its other ports. By the one it was reached
            // through, it knows every switch on the side left behind.
            let back: BTreeSet<&str> = links(at)
                .filter(|(_, other)| *other == before)
                .map(|(own, _)| own.as_str())
                .collect();
            if !back.is_empty() {
                let onward = links(at).filter(|(own, _)| !back.contains(own.as_str()));
                next.extend(onward.map(|(_, other)| (at, *other)));
            }
        }
        false
    }
}
