//! Questions over both halves: what something is called, where it is, whose
//! it is, how it does.
//!
//! What a person wrote comes first, and what others say is used where nobody
//! wrote anything.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use nocturne_cabling::ident::{
    By, Form, Known, Names, Nearest, PortName, Ports, Ref, RefKind, Side, in_order, port_number,
};
use nocturne_cabling::model::{
    Cable, End, Gear, GearKind, GearState, MAX_LEVELS, OtherOwner, Place, Row,
};

use super::readings::{Readings, Seen, written_ports};
use super::records::{NameOf, Records};

/// How many wrong names of one list are looked up for a near one. Nobody
/// reads the suggestions of the ten thousandth row, and each costs a look at
/// every name there is.
const LOOKED_UP: usize = 300;

/// What is left of that for whoever is asking.
pub struct Patience(AtomicUsize);

impl Default for Patience {
    fn default() -> Patience {
        Patience(AtomicUsize::new(LOOKED_UP))
    }
}

impl Patience {
    fn is_left(&self) -> bool {
        self.0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                left.checked_sub(1)
            })
            .is_ok()
    }
}

/// Both halves, to be asked.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub records: &'a Records,
    pub readings: &'a Readings,
    pub(super) patience: &'a Patience,
}

impl<'a> View<'a> {
    pub fn place(&self, of: &Ref) -> Option<&'a Place> {
        self.records.row(of).and_then(|row| row.place())
    }

    /// What somebody wrote about a thing.
    pub fn gear(&self, of: &Ref) -> Option<&'a Gear> {
        self.records.row(of).and_then(|row| row.gear())
    }

    pub fn cable(&self, of: &Ref) -> Option<&'a Cable> {
        self.records.row(of).and_then(|row| row.cable())
    }

    /// The inventory device a thing is.
    pub fn device_id(&self, of: &Ref) -> Option<&'a str> {
        let device_id = of
            .device_id()
            .or_else(|| self.gear(of).and_then(|gear| gear.device_id.as_deref()))?;
        self.readings.device(device_id).map(|seen| seen.id.as_str())
    }

    pub fn device(&self, of: &Ref) -> Option<&'a Arc<Seen>> {
        self.readings.device(self.device_id(of)?)
    }

    /// The thing an inventory device is.
    pub fn thing_of(&self, device_id: &str) -> Ref {
        self.records
            .by_device(device_id)
            .cloned()
            .unwrap_or_else(|| Ref::device(device_id))
    }

    /// The written kind, else the one the map works out, else *unknown*.
    pub fn kind(&self, of: &Ref) -> GearKind {
        self.gear(of)
            .map(|gear| gear.kind)
            .filter(|kind| *kind != GearKind::Unknown)
            .or_else(|| self.device_id(of).and_then(|id| self.readings.kind(id)))
            .unwrap_or(GearKind::Unknown)
    }

    /// Whether it is counted: a thing of ours with electronics in it, that is
    /// in use.
    pub fn counts(&self, of: &Ref) -> bool {
        let written = self.gear(of);
        let ours = written
            .is_none_or(|gear| gear.state == GearState::InPlace && gear.belongs == OtherOwner::Us);
        let device = self.device(of);
        ours && match device {
            Some(device) => device.gone.is_none(),
            None => self.kind(of).does().electronics,
        }
    }

    /// Every thing: those with a record, and every device of the inventory.
    pub fn things(&self) -> impl Iterator<Item = Ref> {
        let written = self
            .records
            .things_by_place()
            .flat_map(|(_, things)| things.iter().cloned());
        let only_there = self
            .readings
            .devices()
            .filter(|seen| seen.gone.is_none())
            .filter(|seen| self.records.by_device(&seen.id).is_none())
            .map(|seen| Ref::device(&seen.id))
            .filter(|of| self.records.row(of).is_none());
        written.chain(only_there)
    }

    /// It is closed, or in something that is.
    pub fn is_closed(&self, of: &Ref) -> bool {
        let closed = |of: &Ref| self.place(of).is_some_and(|place| place.closed.is_some());
        closed(of) || self.above(of).iter().any(closed)
    }

    /// The way down to it, from the top, without itself.
    pub fn path(&self, of: &Ref) -> Vec<Ref> {
        let mut path = self.above(of);
        path.reverse();
        path
    }

    /// `HQ / Building B / Closet 2A`, with itself at the end.
    pub fn spelled_path(&self, of: &Ref) -> String {
        let mut names: Vec<String> = self.path(of).iter().map(|at| self.name(at)).collect();
        names.push(self.name(of));
        names.join(" / ")
    }

    /// What a port is called on its thing.
    pub fn port_shown(&self, port: &Ref) -> Option<String> {
        let parts = port.port_parts()?;
        let gear = Ref::gear(parts.gear);
        let shown = match self.ports(&gear) {
            Ports::Listed(all) => all
                .iter()
                .find(|port| port.key == parts.key)
                .map(|port| port.printed.clone().unwrap_or_else(|| port.shown.clone())),
            Ports::NotKnown { .. } => None,
        };
        Some(shown.unwrap_or_else(|| parts.key.to_owned()))
    }

    /// One end of a cable, in words.
    pub fn end(&self, end: &End) -> String {
        match end {
            End::Port { port } => self.name(port),
            End::Gear { gear } => self.name(gear),
            End::Text { place, text } => match place {
                Some(place) => format!("{text} ({})", self.name(place)),
                None => text.clone(),
            },
        }
    }

    /// What a cable connects: "SW-B2 7 to Panel A 12", "SW-B2 1 to Panel A 1
    /// and 23 more".
    pub fn between(&self, cable: &Cable) -> String {
        let line = |a: Option<&End>, b: Option<&End>| {
            let side =
                |end: Option<&End>| end.map_or_else(|| "nothing".into(), |end| self.end(end));
            format!("{} to {}", side(a), side(b))
        };
        match cable.lines.as_slice() {
            [] => "nothing".into(),
            [one] => line(one.a.as_ref(), one.b.as_ref()),
            [first, rest @ ..] => format!(
                "{} and {} more",
                line(first.a.as_ref(), first.b.as_ref()),
                rest.len()
            ),
        }
    }

    /// On which side it is by itself, whatever it is in: a device of the
    /// inventory is one of a lab or it is not. `None`: wherever it is put.
    pub fn own_side(&self, of: &Ref) -> Option<Option<String>> {
        match of.kind() {
            RefKind::Gear => self.device(of).map(|device| device.lab.clone()),
            RefKind::Place => self.place(of)?.rec.lab_id.clone().map(Some),
            _ => None,
        }
    }

    /// The places in a place, or those at the top, in the order they are
    /// shown in: as somebody put them, and then by name.
    pub fn children(&self, of: Option<&Ref>) -> Vec<Ref> {
        let mut children = self.records.children(of).to_vec();
        children.sort_by_cached_key(|child| {
            let place = self.place(child);
            let rank = place.map_or(0, |place| place.rank);
            let name = place.map_or("", |place| place.rec.name.as_str());
            (rank == 0, rank, in_order(name), child.clone())
        });
        children
    }

    /// Every place under a place, each after the one it is in.
    pub fn below(&self, of: &Ref) -> Vec<Ref> {
        let mut below: Vec<Ref> = Vec::new();
        let mut seen = HashSet::new();
        let mut open = self.children(Some(of));
        open.reverse();
        while let Some(place) = open.pop() {
            // A ring, which the records cannot have and a draft can.
            if place == *of || !seen.insert(place.clone()) {
                continue;
            }
            let mut children = self.children(Some(&place));
            children.reverse();
            below.push(place);
            open.append(&mut children);
        }
        below
    }

    /// Where it goes on inside a panel: the rear of a front, the front of a
    /// rear.
    pub fn through(&self, port: &Ref) -> Option<Ref> {
        let parts = port.port_parts()?;
        let gear = Ref::gear(parts.gear);
        let leads = self.gear(&gear).map(|gear| &gear.through);
        let key = match (parts.side, leads) {
            (_, None) => parts.key,
            (Side::Front, Some(leads)) => leads.get(parts.key).map_or(parts.key, String::as_str),
            (Side::Rear, Some(leads)) => {
                match leads.iter().find(|(_, rear)| rear.as_str() == parts.key) {
                    Some((front, _)) => front.as_str(),
                    // The front of that number leads somewhere else.
                    None if leads.contains_key(parts.key) => return None,
                    None => parts.key,
                }
            }
        };
        let side = match parts.side {
            Side::Front => Side::Rear,
            Side::Rear => Side::Front,
        };
        Some(Ref::port(&gear, side, key))
    }

    fn known(&self, of: Ref, name: &NameOf) -> Known {
        let written = self.gear(&of);
        let gone = self.device(&of).is_some_and(|device| device.gone.is_some());
        Known {
            by: name.by,
            text: name.text.clone(),
            until: name.until,
            // A device that is no longer in the inventory gives way to one
            // that is, like a thing that was taken out.
            state: match written.map(|gear| gear.state).unwrap_or_default() {
                GearState::InPlace if gone => GearState::Retired,
                state => state,
            },
            closed: self.is_closed(&of),
            of,
        }
    }

    /// Something in one line that tells it from others of its name: where it
    /// is, or since when it is called otherwise.
    pub fn line(&self, known: &Known) -> Option<String> {
        let mut parts = Vec::new();
        let path = self.path(&known.of);
        if !path.is_empty() {
            let names: Vec<String> = path.iter().map(|at| self.name(at)).collect();
            parts.push(names.join(" / "));
        } else if known.of.is(RefKind::Gear) {
            parts.push("without a place".into());
        }
        let name = self.name(&known.of);
        match known.by {
            By::Old => parts.push(format!("now {name}")),
            By::Name => {}
            _ if name != known.text => parts.push(format!("{} of {name}", known.by.word())),
            _ => {}
        }
        if known.state == GearState::Retired {
            parts.push("taken out".into());
        }
        if known.closed {
            parts.push("closed".into());
        }
        if self.lab(&known.of).is_some() {
            parts.push("in a lab".into());
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

impl Names for View<'_> {
    fn called(&self, key: &str) -> Vec<Known> {
        let mut all = Vec::new();
        for of in self.records.called(key) {
            all.extend(
                self.records
                    .names(of)
                    .iter()
                    .filter(|name| name.is_called(key))
                    .map(|name| self.known(of.clone(), name)),
            );
        }
        for id in self.readings.called(key) {
            let Some(seen) = self.readings.device(id) else {
                continue;
            };
            let of = self.thing_of(id);
            // Of a device that is gone, only what somebody wrote is left.
            if seen.gone.is_some() && !self.records.knows(&of) {
                continue;
            }
            all.extend(
                seen.names()
                    .iter()
                    .filter(|name| name.is_called(key))
                    .map(|name| self.known(of.clone(), name)),
            );
        }
        all
    }

    fn canonical(&self, of: &Ref) -> Option<Ref> {
        match of.kind() {
            RefKind::Gear => {
                if self.records.row(of).is_some() {
                    return Some(of.clone());
                }
                let id = of.device_id()?;
                if let Some(made) = self.records.by_device(id) {
                    return Some(made.clone());
                }
                let there = self
                    .readings
                    .device(id)
                    .is_some_and(|seen| seen.gone.is_none());
                // A member of a stack is one only once somebody wrote it: which
                // members there are is not read yet.
                (of == &Ref::device(id) && (there || self.records.knows(of))).then(|| of.clone())
            }
            RefKind::Port => {
                let parts = of.port_parts()?;
                let gear = self.canonical(&Ref::gear(parts.gear))?;
                Some(Ref::port(&gear, parts.side, parts.key))
            }
            _ => self.records.row(of).map(|row| row.of.clone()),
        }
    }

    fn row(&self, of: &Ref) -> Option<Arc<Row>> {
        self.records.row(of).cloned()
    }

    fn name(&self, of: &Ref) -> String {
        match of.kind() {
            RefKind::Port => {
                let Some(parts) = of.port_parts() else {
                    return "a port".into();
                };
                let gear = self.name(&Ref::gear(parts.gear));
                let shown = self.port_shown(of).unwrap_or_else(|| parts.key.to_owned());
                match parts.side {
                    Side::Front => format!("{gear} {shown}"),
                    Side::Rear => format!("{gear} {shown} rear"),
                }
            }
            RefKind::Cable => match self.cable(of) {
                Some(cable) => match (&cable.number, cable.rec.name.as_str()) {
                    (Some(number), _) => format!("cable {number}"),
                    (None, "") => self.between(cable),
                    (None, name) => name.to_owned(),
                },
                None => "a cable that is gone".into(),
            },
            RefKind::Decision => "a decision".into(),
            RefKind::Remark => match self.records.row(of).map(|row| &row.body) {
                Some(nocturne_cabling::model::Body::Remark(remark)) => {
                    format!("a remark about {}", self.name(&remark.of))
                }
                _ => "a remark".into(),
            },
            _ => {
                let written = self
                    .records
                    .row(of)
                    .and_then(|row| row.body.rec())
                    .map(|rec| rec.name.as_str())
                    .filter(|name| !name.is_empty());
                written
                    .or_else(|| self.device(of).map(|device| device.name.as_str()))
                    .map_or_else(
                        || format!("a {} without a name", of.kind().spoken()),
                        str::to_owned,
                    )
            }
        }
    }

    fn inside(&self, of: &Ref) -> Option<Ref> {
        match of.kind() {
            RefKind::Place => self.place(of)?.parent.clone(),
            RefKind::Gear => self.gear(of)?.place.clone(),
            RefKind::Port => self.inside(&of.gear_of_port()?),
            _ => None,
        }
    }

    fn lab(&self, of: &Ref) -> Option<String> {
        let own = self
            .records
            .row(of)
            .and_then(|row| row.body.rec())
            .and_then(|rec| rec.lab_id.clone());
        if own.is_some() {
            return own;
        }
        match of.kind() {
            RefKind::Port => return self.lab(&of.gear_of_port()?),
            RefKind::Cable => {
                return self.cable(of)?.ends().find_map(|(_, _, end)| match end {
                    End::Text { place, .. } => place.as_ref().and_then(|place| self.lab(place)),
                    _ => end.gear().and_then(|gear| self.lab(&gear)),
                });
            }
            RefKind::Gear => {
                if let Some(device) = self.device(of) {
                    return device.lab.clone();
                }
            }
            RefKind::Remark => {
                if let Some(nocturne_cabling::model::Body::Remark(remark)) =
                    self.records.row(of).map(|row| &row.body)
                {
                    return self.lab(&remark.of);
                }
            }
            _ => {}
        }
        self.above(of)
            .iter()
            .find_map(|at| self.place(at)?.rec.lab_id.clone())
    }

    fn ports(&self, gear: &Ref) -> Ports {
        let written = self.gear(gear).and_then(|gear| gear.ports.as_deref());
        let read = self.device(gear).map(|device| &device.ports);
        let ports = match (read, written) {
            // What was read is what there is; what was written is for things
            // nobody reads.
            (Some(listed @ Ports::Listed(_)), _) => listed.clone(),
            (read, Some(written)) => written_ports(written)
                .or_else(|| read.cloned())
                .unwrap_or(Ports::NotKnown { long: false }),
            (Some(not_known), None) => not_known.clone(),
            (None, None) => Ports::NotKnown { long: false },
        };
        let Ports::Listed(all) = &ports else {
            return ports;
        };
        // What stands on the front, where somebody wrote that it is another
        // number than the maker's.
        let printed: Vec<(String, String)> = self
            .records
            .ports(gear)
            .iter()
            .filter_map(|port| {
                let written = self.records.row(port)?.port()?;
                let parts = port.port_parts()?;
                Some((parts.key.to_owned(), written.printed.clone()?))
            })
            .collect();
        if printed.is_empty() {
            return ports;
        }
        let mut all: Vec<PortName> = all.to_vec();
        for (key, printed) in printed {
            match all.iter_mut().find(|port| port.key == key) {
                Some(port) => port.printed = Some(printed),
                None => all.push(PortName {
                    number: port_number(&key),
                    shown: key.clone(),
                    printed: Some(printed),
                    is_virtual: false,
                    key,
                }),
            }
        }
        Ports::Listed(all.into())
    }

    fn port_written(&self, gear: &Ref, key: &str) -> Option<String> {
        let plugged = self
            .records
            .cables(gear)
            .iter()
            .filter_map(|cable| self.cable(cable))
            .flat_map(|cable| cable.ends().filter_map(|(_, _, end)| end.port()));
        let mut alike = None;
        for port in self.records.ports(gear).iter().chain(plugged) {
            let Some(parts) = port.port_parts().filter(|parts| parts.gear == gear.id()) else {
                continue;
            };
            if parts.key == key {
                return Some(key.to_owned());
            }
            if parts.key.eq_ignore_ascii_case(key) {
                alike = Some(parts.key.to_owned());
            }
        }
        alike
    }

    fn nearest(&self, text: &str, kinds: &[RefKind]) -> Vec<Known> {
        if !self.patience.is_left() {
            return Vec::new();
        }
        let mut nearest = Nearest::to(Form::of(text));
        for (of, names) in self.records.all_names() {
            if !kinds.contains(&of.kind()) {
                continue;
            }
            for name in names {
                if let Some(form) = &name.form {
                    nearest.offer(form, || self.known(of.clone(), name));
                }
            }
        }
        if kinds.contains(&RefKind::Gear) {
            for seen in self.readings.devices().filter(|seen| seen.gone.is_none()) {
                for name in seen.names() {
                    if let Some(form) = &name.form {
                        nearest.offer(form, || self.known(self.thing_of(&seen.id), name));
                    }
                }
            }
        }
        nearest.found()
    }

    fn above(&self, of: &Ref) -> Vec<Ref> {
        // As the trait has it, without copying a row for every step up.
        let mut above: Vec<Ref> = Vec::new();
        let mut at = self.inside(of);
        while let Some(place) = at {
            if above.contains(&place) || above.len() > MAX_LEVELS * 2 {
                break;
            }
            at = self.place(&place).and_then(|place| place.parent.clone());
            above.push(place);
        }
        above
    }
}
