//! The half with what is written, and how the records hang together.
//!
//! Everything here follows from the rows alone: the lists are kept beside
//! them so a question need not look at all of them, and [`Records::put`] is
//! the one place that changes either.

use std::collections::BTreeMap;
use std::sync::Arc;

use nocturne_cabling::ident::{By, Folded, Form, Ref, door_name, fold};
use nocturne_cabling::model::{At, Body, End, Row};

use super::shards::{Lists, Shards};

/// One of the names a record goes by, ready to be compared.
#[derive(Clone, Debug, PartialEq)]
pub struct NameOf {
    pub by: By,
    pub text: String,
    /// For an old name: until when.
    pub until: Option<i64>,
    keys: Folded,
    /// How it is compared with a slip of the finger. Only where somebody would
    /// want it offered: a name, not a serial number.
    pub(super) form: Option<Form>,
}

impl NameOf {
    pub fn new(by: By, text: &str, until: Option<i64>) -> NameOf {
        let spoken = matches!(by, By::Name | By::Alias | By::Short | By::Old);
        NameOf {
            by,
            text: text.to_owned(),
            until,
            keys: fold(text),
            form: spoken.then(|| Form::of(text)),
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.keys.keys().filter(|key| !key.is_empty())
    }

    pub fn is_called(&self, key: &str) -> bool {
        self.keys().any(|own| own == key)
    }
}

/// Which of the two registers of things that are given once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Register {
    Code,
    /// The number of a cable.
    Number,
}

/// One line of such a register: the lab it is in (empty for the real network)
/// and the text, folded.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    pub register: Register,
    pub side: String,
    pub text: String,
}

/// Whose it is, or was until then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub of: Ref,
    pub until: Option<i64>,
}

#[derive(Clone, Default)]
pub struct Records {
    /// The last step that is in here.
    pub step: i64,
    rows: Shards<Ref, Arc<Row>>,
    named: Shards<Ref, Arc<[NameOf]>>,
    /// Which records a folded text may mean.
    names: Lists<Box<str>, Ref>,
    children: Lists<Option<Ref>, Ref>,
    /// Things with a record, by their place.
    things: Lists<Option<Ref>, Ref>,
    /// The thing somebody made by hand before its device was in the inventory.
    devices: Shards<Box<str>, Ref>,
    /// The ports of a thing somebody wrote something about.
    ports: Lists<Ref, Ref>,
    /// The cables that end at a thing.
    cables: Lists<Ref, Ref>,
    /// The cables in a socket. One, once a list has been checked.
    sockets: Lists<Ref, Ref>,
    /// Who names a record other than by being in it: the doors a contact
    /// stands at, what lies on a thing, a camera that looks at a place.
    named_by: Lists<Ref, Ref>,
    contacts: Shards<Ref, ()>,
    /// What only one record may have, see [`slot_of`].
    slots: Lists<Box<str>, Ref>,
    given: Shards<Entry, Given>,
    /// `place:<id>` and why it cannot be read.
    unreadable: Arc<BTreeMap<String, String>>,
    /// What those rows have that only one may have, a slot ([`slot_of`]) or a
    /// socket by its `Ref`, and which of them has it.
    held: Arc<BTreeMap<String, String>>,
}

/// What a row hangs on. Two versions of a row with the same threads are in the
/// same lists.
#[derive(Default, PartialEq)]
struct Threads {
    parent: Option<Option<Ref>>,
    place: Option<Option<Ref>>,
    device: Option<String>,
    port_of: Option<Ref>,
    things: Vec<Ref>,
    sockets: Vec<Ref>,
    whom: Vec<Ref>,
    contact: bool,
    slot: Option<String>,
}

impl Threads {
    fn of(row: &Row) -> Threads {
        let mut threads = Threads {
            slot: slot_of(row),
            ..Threads::default()
        };
        match &row.body {
            Body::Place(place) => threads.parent = Some(place.parent.clone()),
            Body::Gear(gear) => {
                threads.place = Some(gear.place.clone());
                threads.device = gear.device_id.clone();
            }
            Body::Port(_) => threads.port_of = row.of.gear_of_port(),
            Body::Cable(cable) => {
                threads.things = cable.things();
                threads.sockets = cable
                    .ends()
                    .filter_map(|(_, _, end)| end.port().cloned())
                    .collect();
                threads.sockets.sort();
                threads.sockets.dedup();
            }
            Body::Contact(_) => threads.contact = true,
            Body::Decision(_) | Body::Remark(_) => {}
        }
        threads.whom = whom_it_names(&row.body);
        threads
    }
}

/// The records a body names, apart from what it is in and what it connects.
pub fn whom_it_names(body: &Body) -> Vec<Ref> {
    let mut whom: Vec<Ref> = Vec::new();
    whom.extend(body.rec().and_then(|rec| rec.owner.clone()));
    match body {
        Body::Place(place) => {
            whom.extend(
                place
                    .access
                    .iter()
                    .flat_map(|access| access.people().cloned()),
            );
        }
        Body::Gear(gear) => {
            whom.extend(gear.sees.iter().cloned());
            if let Some(At::On { on, .. }) = &gear.at {
                whom.push(on.clone());
            }
        }
        Body::Cable(cable) => {
            whom.extend(cable.route.iter().cloned());
            whom.extend(cable.ends().filter_map(|(_, _, end)| match end {
                End::Text { place, .. } => place.clone(),
                _ => None,
            }));
        }
        Body::Remark(remark) => {
            whom.push(remark.of.clone());
            // A port has a row only when something is written on it, and goes
            // with its thing all the same.
            whom.extend(remark.of.gear_of_port());
            whom.extend(remark.photos.iter().cloned());
        }
        Body::Port(_) | Body::Contact(_) | Body::Decision(_) => {}
    }
    whom.sort();
    whom.dedup();
    whom
}

/// What only one record may have at a time: a name under one parent, an
/// inventory device. The table has a unique column with the same text, so two
/// of them can never be written, whatever the picture said.
///
/// A closed place keeps no name occupied.
pub fn slot_of(row: &Row) -> Option<String> {
    match &row.body {
        Body::Place(place) if place.closed.is_none() => {
            let parent = place.parent.as_ref().map_or("", Ref::id);
            Some(format!("name:{parent}|{}", door_name(&place.rec.name)))
        }
        Body::Gear(gear) => gear.device_id.as_ref().map(|id| format!("device:{id}")),
        _ => None,
    }
}

fn names_of(row: &Row) -> Vec<NameOf> {
    let mut names = Vec::new();
    let mut add = |by: By, text: Option<&str>, until: Option<i64>| {
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            names.push(NameOf::new(by, text, until));
        }
    };
    if let Some(rec) = row.body.rec() {
        add(By::Name, Some(&rec.name), None);
        for alias in &rec.aliases {
            let by = if alias.until.is_some() {
                By::Old
            } else {
                By::Alias
            };
            add(by, Some(&alias.name), alias.until);
        }
        add(By::Code, rec.code.as_deref(), None);
    }
    match &row.body {
        Body::Place(place) => {
            add(By::Short, place.short.as_deref(), None);
            add(By::Number, place.number.as_deref(), None);
        }
        Body::Gear(gear) => {
            for mac in &gear.macs {
                add(By::Mac, Some(mac), None);
            }
            add(By::Serial, gear.serial.as_deref(), None);
            add(By::Asset, gear.asset.as_deref(), None);
        }
        Body::Cable(cable) => add(By::Number, cable.number.as_deref(), None),
        Body::Port(_) | Body::Contact(_) | Body::Decision(_) | Body::Remark(_) => {}
    }
    names
}

impl Records {
    pub fn row(&self, of: &Ref) -> Option<&Arc<Row>> {
        self.rows.get(of)
    }

    pub fn rows(&self) -> impl Iterator<Item = &Arc<Row>> {
        self.rows.iter().map(|(_, row)| row)
    }

    /// Put a row in the place of what is there, or take it away. Answers with
    /// what was there.
    pub fn put(&mut self, of: &Ref, row: Option<Arc<Row>>) -> Option<Arc<Row>> {
        let old = match &row {
            Some(row) => self.rows.insert(of.clone(), row.clone()),
            None => self.rows.remove(of),
        };
        let before = old.as_ref().map(|row| Threads::of(row)).unwrap_or_default();
        let after = row.as_ref().map(|row| Threads::of(row)).unwrap_or_default();
        if before != after {
            self.unhook(of, &before);
            self.hook(of, after);
        }
        let names = row.as_ref().map(|row| names_of(row)).unwrap_or_default();
        let known = self.named.get(of).cloned();
        if known.as_deref().unwrap_or_default() != names.as_slice() {
            for key in known
                .iter()
                .flat_map(|known| known.iter())
                .flat_map(NameOf::keys)
            {
                self.names.take(key, of);
            }
            for key in names.iter().flat_map(NameOf::keys) {
                self.names.add(key.into(), of.clone());
            }
            if names.is_empty() {
                self.named.remove(of);
            } else {
                self.named.insert(of.clone(), names.into());
            }
        }
        old
    }

    fn unhook(&mut self, of: &Ref, threads: &Threads) {
        if let Some(parent) = &threads.parent {
            self.children.take(parent, of);
        }
        if let Some(place) = &threads.place {
            self.things.take(place, of);
        }
        if let Some(device) = &threads.device
            && self.devices.get(device.as_str()) == Some(of)
        {
            self.devices.remove(device.as_str());
        }
        if let Some(gear) = &threads.port_of {
            self.ports.take(gear, of);
        }
        for thing in &threads.things {
            self.cables.take(thing, of);
        }
        for socket in &threads.sockets {
            self.sockets.take(socket, of);
        }
        for whom in &threads.whom {
            self.named_by.take(whom, of);
        }
        if threads.contact {
            self.contacts.remove(of);
        }
        if let Some(slot) = &threads.slot {
            self.slots.take(slot.as_str(), of);
        }
    }

    fn hook(&mut self, of: &Ref, threads: Threads) {
        if let Some(parent) = threads.parent {
            self.children.add(parent, of.clone());
        }
        if let Some(place) = threads.place {
            self.things.add(place, of.clone());
        }
        if let Some(device) = threads.device {
            self.devices.insert(device.into(), of.clone());
        }
        if let Some(gear) = threads.port_of {
            self.ports.add(gear, of.clone());
        }
        for thing in threads.things {
            self.cables.add(thing, of.clone());
        }
        for socket in threads.sockets {
            self.sockets.add(socket, of.clone());
        }
        for whom in threads.whom {
            self.named_by.add(whom, of.clone());
        }
        if threads.contact {
            self.contacts.insert(of.clone(), ());
        }
        if let Some(slot) = threads.slot {
            self.slots.add(slot.into(), of.clone());
        }
    }

    // --------------------------------------------------------------- lists

    /// The records a folded text is a name of.
    pub fn called(&self, key: &str) -> &[Ref] {
        self.names.of(key)
    }

    pub fn names(&self, of: &Ref) -> &[NameOf] {
        self.named.get(of).map(AsRef::as_ref).unwrap_or_default()
    }

    /// Every record with a name, and its names.
    pub fn all_names(&self) -> impl Iterator<Item = (&Ref, &[NameOf])> {
        self.named.iter().map(|(of, names)| (of, names.as_ref()))
    }

    /// The places in a place, or those that are in none. In no order.
    pub fn children(&self, of: Option<&Ref>) -> &[Ref] {
        self.children.of(&of.cloned())
    }

    /// The things written at a place, or those with a record and no place.
    pub fn things(&self, at: Option<&Ref>) -> &[Ref] {
        self.things.of(&at.cloned())
    }

    /// Everything that has a record as a thing, by its place.
    pub fn things_by_place(&self) -> impl Iterator<Item = (Option<&Ref>, &[Ref])> {
        self.things.iter().map(|(at, things)| (at.as_ref(), things))
    }

    /// The thing made by hand that became this device.
    pub fn by_device(&self, device_id: &str) -> Option<&Ref> {
        self.devices.get(device_id)
    }

    pub fn ports(&self, gear: &Ref) -> &[Ref] {
        self.ports.of(gear)
    }

    pub fn cables(&self, gear: &Ref) -> &[Ref] {
        self.cables.of(gear)
    }

    pub fn in_socket(&self, port: &Ref) -> &[Ref] {
        self.sockets.of(port)
    }

    pub fn named_by(&self, of: &Ref) -> &[Ref] {
        self.named_by.of(of)
    }

    pub fn contacts(&self) -> impl Iterator<Item = &Ref> {
        self.contacts.iter().map(|(of, ())| of)
    }

    /// Who has what only one may have.
    pub fn slot(&self, slot: &str) -> &[Ref] {
        self.slots.of(slot)
    }

    pub fn given(&self, entry: &Entry) -> Option<&Given> {
        self.given.get(entry)
    }

    pub fn give(&mut self, entry: Entry, given: Option<Given>) -> Option<Given> {
        match given {
            Some(given) => self.given.insert(entry, given),
            None => self.given.remove(&entry),
        }
    }

    pub fn unreadable(&self) -> &BTreeMap<String, String> {
        &self.unreadable
    }

    /// Whether this is written down in a form this version cannot read: it is
    /// there, and nothing can be said about it.
    pub fn is_unreadable(&self, of: &Ref) -> bool {
        !self.unreadable.is_empty()
            && (self.unreadable.contains_key(of.as_str())
                || of
                    .gear_of_port()
                    .is_some_and(|gear| self.unreadable.contains_key(gear.as_str())))
    }

    /// The unreadable row that has this slot or socket.
    pub fn held(&self, what: &str) -> Option<&str> {
        self.held.get(what).map(String::as_str)
    }

    pub fn holds(&mut self, of: &str, what: String) {
        Arc::make_mut(&mut self.held).insert(what, of.to_owned());
    }

    /// A row that stays where it is, unread and untouched.
    pub fn cannot_read(&mut self, of: String, why: String) {
        Arc::make_mut(&mut self.unreadable).insert(of, why);
    }

    /// Whether anything at all is written about a thing.
    pub fn knows(&self, gear: &Ref) -> bool {
        self.rows.contains(gear)
            || !self.ports.of(gear).is_empty()
            || !self.cables.of(gear).is_empty()
            || !self.named_by.of(gear).is_empty()
    }
}
