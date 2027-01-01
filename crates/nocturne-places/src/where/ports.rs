//! Of all ports that hold an address, which is the one it is on.
//!
//! An address is learnt on every switch its traffic goes through. The ports
//! that are known to lead to another switch are the way there; if one is left
//! it is the answer, and if several are, nobody can say which.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use nocturne_cabling::ident::{self, By, Names, Ref, RefKind, Side, fold, in_order, port_key};
use nocturne_cabling::model::{GearKind, GearState};
use nocturne_cabling::rules::{Heard, leads_on};
use nocturne_drivers::ifname;

use super::answer::Near;
use super::look::Sighting;
use super::tables::Said;
use super::wires::{self, Wired};
use crate::picture::{Seen, View};

/// What leads on behind a port, by that port.
pub type Behind = RefCell<HashMap<Ref, Rc<Leading>>>;

#[derive(Debug, Default)]
pub struct Leading {
    /// Those with an address on it.
    known: Vec<Ref>,
    maybe: Vec<Maybe>,
}

/// A switch that may be at the other end of several ports used as one, where
/// nobody says which ports these are.
#[derive(Clone, Debug)]
pub struct Maybe {
    pub name: String,
    pub of: Option<Ref>,
}

/// Everything a question is answered from, at one moment.
pub struct Basis<'a> {
    pub view: &'a View<'a>,
    pub said: &'a BTreeMap<String, Arc<Said>>,
    pub now: i64,
    /// Whose addresses lead on behind a port: the port to the core has
    /// thousands, and is asked about with every camera of a list.
    pub behind: &'a Behind,
}

/// A port that has the address, and where it leads.
#[derive(Clone, Debug)]
pub struct Held {
    pub device: Arc<Seen>,
    pub switch: Ref,
    pub port: Ref,
    pub key: String,
    pub vlan: Option<u64>,
    pub at: i64,
    /// Switches and routers that are behind it: named there by themselves, by
    /// an address of theirs, or by a written cable.
    pub to: Vec<Ref>,
    /// The same, and the inventory does not have them.
    pub strangers: Vec<String>,
    /// One of these, and nobody can say which.
    pub maybe: Vec<Maybe>,
    pub wired: Wired,
}

/// What is left of them.
#[derive(Debug)]
pub enum On {
    One(Held),
    /// Nobody knows which of them leads to the other.
    Several(Vec<Held>),
    /// Two switches that name each other both have it on the cable between.
    Between(Vec<Held>),
    /// Behind this switch, and its table does not have it, or nobody has read
    /// it.
    Beyond(Held, Ref),
    /// Behind something that names itself and is not in the inventory.
    Stranger(Held, String),
    /// Behind several ports used as one, which lead to a switch nobody can
    /// name for sure.
    Bundle(Held),
    None,
}

impl<'a> Basis<'a> {
    pub fn said_by(&self, of: &Ref) -> Option<&'a Arc<Said>> {
        self.said.get(self.view.device_id(of)?)
    }

    pub fn kind(&self, of: &Ref) -> GearKind {
        kind(self.view, of)
    }

    /// The one thing in use that goes by this, if there is one: by an address
    /// of its own, or a name.
    pub fn owner(&self, text: &str, lab: Option<&str>) -> Option<Ref> {
        owner(self.view, text, lab)
    }

    fn named(&self, name: &str, address: &str, lab: Option<&str>) -> Option<Ref> {
        // `SW-1.campus.example` is SW-1, whatever the inventory calls it.
        let short = name.split('.').next().unwrap_or(name);
        [name, short, address]
            .into_iter()
            .filter(|text| !text.is_empty())
            .find_map(|text| self.owner(text, lab))
    }

    /// A port, as somebody at the switch would say it: "port 7", "Gi1/0/7".
    pub fn port_in_words(&self, port: &Ref) -> String {
        let shown = self.view.port_shown(port).unwrap_or_default();
        if !shown.is_empty() && shown.bytes().all(|byte| byte.is_ascii_digit()) {
            return format!("port {shown}");
        }
        let long = port
            .gear_of_port()
            .and_then(|gear| self.view.device(&gear))
            .is_some_and(|device| device.long);
        if long { ifname::short(&shown) } else { shown }
    }

    pub fn near(&self, held: &Held, others: usize) -> Near {
        let said = self.said_by(&held.switch);
        let age = self.now - held.at;
        Near {
            device_id: held.device.id.clone(),
            device: self.view.name(&held.switch),
            port: self
                .view
                .port_shown(&held.port)
                .unwrap_or_else(|| held.key.clone()),
            of: held.port.clone(),
            members: said.map(|said| said.members(&held.key)).unwrap_or_default(),
            vlan: held.vlan,
            others,
            at: held.at,
            current: age <= (held.device.every * 3).max(15 * 60_000),
        }
    }

    pub fn held(
        &self,
        device_id: &str,
        interface: &str,
        vlan: Option<u64>,
        at: i64,
        thing: Option<&Ref>,
    ) -> Option<Held> {
        let device = self
            .view
            .readings
            .device(device_id)
            .filter(|device| device.gone.is_none())?
            .clone();
        let switch = self.view.thing_of(device_id);
        // It has itself in its own table.
        if thing == Some(&switch) {
            return None;
        }
        let said = self.said.get(device_id);
        let key = port_key(interface, device.long);
        let key = said.map_or(key.as_str(), |said| said.port(&key)).to_owned();
        let port = Ref::port(&switch, Side::Front, &key);
        let mut wired = wires::on_port(self.view, &port);
        wired.boxes.retain(|of| Some(of) != thing);
        wired.access_points.retain(|of| Some(of) != thing);
        let mut held = Held {
            to: wired.switches.clone(),
            strangers: Vec::new(),
            maybe: Vec::new(),
            device,
            switch,
            port,
            key,
            vlan,
            at,
            wired,
        };
        if let Some(said) = said {
            self.where_it_leads(&mut held, said, thing);
        }
        Some(held)
    }

    /// What names itself on a port. Of what somebody knows, the kind is what
    /// it is known to be: an access point calls itself a bridge.
    pub fn heard(&self, held: &Held) -> Vec<Heard> {
        let Some(said) = self.said_by(&held.switch) else {
            return Vec::new();
        };
        let lab = held.device.lab.as_deref();
        said.heard_on(&held.key)
            .iter()
            .map(|one| {
                let known = self
                    .named(&one.name, &one.address, lab)
                    .map(|of| self.kind(&of))
                    .filter(|kind| *kind != GearKind::Unknown);
                known.map_or(one.heard, |kind| Heard {
                    kind,
                    leads: Some(leads_on(kind)),
                })
            })
            .collect()
    }

    /// Whom the port leads to, those first who say so themselves.
    fn where_it_leads(&self, held: &mut Held, said: &Said, thing: Option<&Ref>) {
        let lab = held.device.lab.as_deref();
        let mut to = Vec::new();
        for neighbour in said.heard_on(&held.key) {
            let owner = self.named(&neighbour.name, &neighbour.address, lab);
            match owner {
                Some(of) if Some(&of) == thing || of == held.switch => {}
                Some(of) => {
                    let kind = self.kind(&of);
                    let leads = match kind {
                        GearKind::Unknown => neighbour.heard.leads == Some(true),
                        kind => leads_on(kind),
                    };
                    if leads && !wires::is_box(self.view, &of) {
                        to.push(of);
                    }
                }
                None if neighbour.heard.leads == Some(true) => {
                    held.strangers.push(one_line(&neighbour.name));
                }
                None => {}
            }
        }
        to.append(&mut held.to);
        let leading = self.leading_on(held, said);
        held.maybe.clone_from(&leading.maybe);
        to.extend(
            leading
                .known
                .iter()
                .filter(|of| Some(*of) != thing)
                .cloned(),
        );
        let mut met = BTreeSet::new();
        to.retain(|of| met.insert(of.clone()));
        held.to = to;
    }

    /// Everything with an address on the port that hands on the traffic of
    /// others.
    fn leading_on(&self, held: &Held, said: &Said) -> Rc<Leading> {
        if let Some(known) = self.behind.borrow().get(&held.port) {
            return known.clone();
        }
        let lab = held.device.lab.as_deref();
        let known = said
            .on(&held.key)
            .filter_map(|mac| self.owner(mac, lab))
            .filter(|of| {
                *of != held.switch && leads_on(self.kind(of)) && !wires::is_box(self.view, of)
            })
            .collect();
        let found = Rc::new(Leading {
            known,
            maybe: self.maybe(held, said),
        });
        self.behind
            .borrow_mut()
            .insert(held.port.clone(), found.clone());
        found
    }

    fn maybe(&self, held: &Held, said: &Said) -> Vec<Maybe> {
        let lab = held.device.lab.as_deref();
        let mut all: Vec<Maybe> = Vec::new();
        for neighbour in said.may_be_behind(&held.key) {
            let of = self.named(&neighbour.name, &neighbour.address, lab);
            let leads = match of.as_ref().map(|of| self.kind(of)) {
                None | Some(GearKind::Unknown) => neighbour.heard.leads == Some(true),
                Some(kind) => leads_on(kind),
            };
            // Whoever has an address on another port is behind that one.
            let elsewhere = of.as_ref().is_some_and(|of| {
                let cards: Vec<String> = self
                    .view
                    .device(of)
                    .into_iter()
                    .flat_map(|device| device.names())
                    .filter(|name| name.by == By::Mac)
                    .filter_map(|name| ident::mac(&name.text))
                    .collect();
                said.ports_of(&cards).any(|port| port != held.key)
            });
            let name = of
                .as_ref()
                .map_or_else(|| one_line(&neighbour.name), |of| self.view.name(of));
            if leads && !elsewhere && all.iter().all(|other| other.name != name) {
                all.push(Maybe { name, of });
            }
        }
        all.sort_by_cached_key(|one| in_order(&one.name));
        all
    }

    /// The ports of an answer of the map, once each.
    pub fn all_held(&self, sightings: &[Sighting], thing: Option<&Ref>) -> Vec<Held> {
        let mut all: Vec<Held> = Vec::new();
        for one in sightings {
            let Some(held) =
                self.held(&one.device_id, &one.interface, one.vlan, one.seen_at, thing)
            else {
                continue;
            };
            match all.iter_mut().find(|other| other.port == held.port) {
                Some(other) => other.vlan = other.vlan.or(held.vlan),
                None => all.push(held),
            }
        }
        // The map has them in no order, and the same question has one answer.
        all.sort_by_cached_key(|held| (in_order(&held.device.name), in_order(&held.key)));
        all
    }

    fn was_read(&self, of: &Ref) -> bool {
        self.said_by(of).is_some_and(|said| said.learnt.is_some())
    }

    /// Whether the address may be on this very port, and not only on the way.
    fn may_be_on(&self, held: &Held, all: &[Held]) -> bool {
        if held.wired.boxes.is_empty() && held.wired.radios.is_empty() {
            return held.to.is_empty() && held.strangers.is_empty() && held.maybe.is_empty();
        }
        // There is a box, and behind it perhaps another switch: then it is on
        // the box unless it is known to be further on.
        held.to.iter().all(|to| {
            if !self.was_read(to) {
                return self.kind(to) != GearKind::Switch;
            }
            all.iter()
                .filter(|other| other.switch == *to)
                .all(|other| other.to.contains(&held.switch))
        })
    }

    pub fn nearest(&self, all: Vec<Held>) -> On {
        if all.is_empty() {
            return On::None;
        }
        let mut left: Vec<Held> = all
            .iter()
            .filter(|held| self.may_be_on(held, &all))
            .cloned()
            .collect();
        // The two ends of one box are one place.
        let boxes = |held: &Held| held.wired.boxes.iter().cloned().collect::<BTreeSet<_>>();
        if let [first, rest @ ..] = left.as_slice()
            && !first.wired.boxes.is_empty()
            && rest.iter().all(|other| boxes(other) == boxes(first))
        {
            left.truncate(1);
        }
        match left.len() {
            1 => return On::One(left.remove(0)),
            0 => {}
            _ => return On::Several(left),
        }
        let holds = |of: &Ref| all.iter().any(|held| held.switch == *of);
        let ends: Vec<&Held> = all
            .iter()
            .filter(|held| !held.to.iter().any(holds))
            .collect();
        if ends.is_empty() {
            return On::Between(all);
        }
        if let [held] = ends.as_slice()
            && held.to.is_empty()
            && !held.maybe.is_empty()
        {
            return On::Bundle((*held).clone());
        }
        // Who names itself there stands first, and whatever else is behind it
        // is behind that one.
        let beyond: Vec<(&Held, &Ref)> = ends
            .iter()
            .filter_map(|held| Some((*held, held.to.first()?)))
            .collect();
        let one = beyond
            .first()
            .filter(|(_, to)| beyond.iter().all(|(_, other)| other == to));
        match (one, ends.as_slice()) {
            (Some((held, to)), _) if beyond.len() == ends.len() => {
                On::Beyond((*held).clone(), (*to).clone())
            }
            (None, [held]) if !held.strangers.is_empty() => {
                On::Stranger((*held).clone(), held.strangers[0].clone())
            }
            _ => On::Several(ends.into_iter().cloned().collect()),
        }
    }
}

/// The one thing in use on this side of the network that goes by a name or an
/// address, if there is one.
pub fn owner(view: &View<'_>, text: &str, lab: Option<&str>) -> Option<Ref> {
    let mut owners: Vec<Ref> = fold(text)
        .keys()
        .flat_map(|key| view.called(key))
        .filter(|known| known.of.is(RefKind::Gear) && known.state != GearState::Retired)
        .map(|known| known.of)
        .filter(|of| view.lab(of).as_deref() == lab)
        .collect();
    owners.sort();
    owners.dedup();
    (owners.len() == 1).then(|| owners.remove(0))
}

/// What it is: as somebody wrote it, as the map has it, else the role it has in
/// the inventory where that is a kind.
pub fn kind(view: &View<'_>, of: &Ref) -> GearKind {
    match view.kind(of) {
        GearKind::Unknown => view
            .device(of)
            .and_then(
                |device| match &*device.role.to_lowercase().replace([' ', '-'], "_") {
                    // A switch that routes, in the words of the lab and the map.
                    "l3_switch" | "layer_3_switch" => Some(GearKind::Switch),
                    role => GearKind::from_word(role),
                },
            )
            .unwrap_or(GearKind::Unknown),
        kind => kind,
    }
}

/// A name that a device says of itself, or a server gave it: whoever set it may
/// have put anything in, so it is one line, of a length that can be read.
pub fn one_line(text: &str) -> String {
    let mut line: String = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        // What turns the direction of the text around it.
        .filter(|ch| !matches!(ch, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(121)
        .collect();
    if line.chars().count() > 120 {
        line = line.chars().take(119).collect();
        line.push('…');
    }
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}
