//! What every radio last said, and how often in a row it has said it.
//!
//! The feature reads no device. Whatever does (a refresh, the monitor on its
//! cadence) stores the two radio kinds in the core and announces it, and
//! this module keeps the latest of them side by side so that both ends of a
//! link can be looked at together. Everything here can be built again from
//! the core's documents: it is a view, and nothing in it is a record.
//!
//! **Three reads running.** A pair is made from a master that has had the
//! same one peer on several reads in a row, and which reads those are is kept
//! here, as it is for a slave that goes on naming the same master. The core
//! keeps two generations of a kind, so a read is counted when it is seen, and
//! a read that was missed (this feature was behind, or Nocturne was closed)
//! starts the count again. It can only make a pair later, never sooner.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use nocturne_app::collect::Stored;
use nocturne_app::model::{DeviceRow, DeviceState, Transport};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Interface, Radio, RadioPeer, RadioRole};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::mac::Mac;
use crate::settings::MOST_READS;

// ------------------------------------------------------------------- tables

/// One kind of one device's data, as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Table<T> {
    /// When it was read.
    pub at: i64,
    /// No rows is an answer: the device was asked and has none.
    pub rows: Vec<T>,
    /// Rows that are stored and do not fit the model. What they say is not
    /// known, so nothing may be concluded from how many rows there are.
    pub unreadable: usize,
    /// A read behind these rows has not been checked against a real device
    /// of its type.
    pub unverified: bool,
}

impl<T: DeserializeOwned> Table<T> {
    pub fn of(stored: Stored) -> Table<T> {
        let rows: Vec<T> = stored.typed();
        Table {
            at: stored.collected_at,
            unreadable: stored.rows.len() - rows.len(),
            rows,
            unverified: stored.unverified,
        }
    }
}

impl<T> Table<T> {
    /// Keep the first of the rows that are `about` the same thing. What is
    /// printed twice is there once, and counted twice it would make a sector
    /// of a link. Rows that do not say what they are about all stay.
    fn once_each<K: Ord>(&mut self, about: impl Fn(&T) -> Option<K>) {
        let mut seen = BTreeSet::new();
        self.rows
            .retain(|row| about(row).is_none_or(|it| seen.insert(it)));
    }
}

fn read_at<T>(table: &Option<Table<T>>) -> Option<i64> {
    table.as_ref().map(|table| table.at)
}

/// Whether a read went by between the one last looked at and the latest.
fn went_by<T>(
    seen: &Option<Table<T>>,
    before: &Option<Table<T>>,
    latest: &Option<Table<T>>,
) -> bool {
    read_at(latest) != read_at(seen) && read_at(before) != read_at(seen)
}

// ------------------------------------------------------------------ devices

/// The devices a radio can belong with. A lab's radios are never compared
/// with the real network's, nor with another lab's: a digital twin carries
/// the very addresses of the devices it was made from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum World {
    Real,
    Lab(String),
}

impl World {
    pub fn from_lab_id(lab_id: Option<&str>) -> World {
        match lab_id {
            Some(id) => World::Lab(id.to_string()),
            None => World::Real,
        }
    }

    pub fn lab_id(&self) -> Option<&str> {
        match self {
            World::Real => None,
            World::Lab(id) => Some(id),
        }
    }

    /// What a sentence about one of its radios calls it.
    pub fn called(&self) -> &'static str {
        match self {
            World::Real => "the network",
            World::Lab(_) => "its lab",
        }
    }
}

/// What this feature needs to know of a device of the inventory.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub address: String,
    /// `None` when it is empty, which is not a place two devices share.
    pub site: Option<String>,
    pub world: World,
    /// The device type in effect: its own, or the one detection found.
    /// `None` until something has said what the device is.
    pub profile: Option<String>,
    /// The type was left to detection, so what that finds counts.
    detects: bool,
    /// There is a command line to ask it on.
    pub has_cli: bool,
    pub reachable: Option<bool>,
    /// The software version of its `facts`.
    pub software: Option<String>,
}

fn filled(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

impl Device {
    pub fn of(row: DeviceRow) -> Device {
        let DeviceRow { device, state } = row;
        let profile = filled(&device.profile);
        let world = match &device.lab {
            Some(lab) => World::Lab(lab.lab_id.clone()),
            // Nothing in Nocturne makes a simulated device of no lab, but a
            // record can say so. It is no hardware, and whose twin it is is
            // not known: it is in a world of its own.
            None if device.transport == Transport::Sim => World::Lab(format!("sim:{}", device.id)),
            None => World::Real,
        };
        let mut known = Device {
            world,
            site: filled(&device.site),
            detects: profile.is_none(),
            profile,
            has_cli: device.transport != Transport::None,
            id: device.id,
            name: device.name,
            address: device.address,
            reachable: None,
            software: None,
        };
        known.take(&state);
        known
    }

    /// Take over what a state record says. Answers whether anything a link
    /// shows has changed.
    pub fn take(&mut self, state: &DeviceState) -> bool {
        let before = (self.reachable, self.software.take(), self.profile.clone());
        self.reachable = state.reachable;
        self.software = state
            .facts
            .as_ref()
            .and_then(|facts| filled(&facts.os_version));
        // The type detection found counts only for a device that has none of
        // its own, as when a session to it is opened.
        if self.detects {
            self.profile = state.detected_profile.as_deref().and_then(filled);
        }
        before != (self.reachable, self.software.clone(), self.profile.clone())
    }
}

// ------------------------------------------------------------------- radios

/// Which radio interface other interfaces of the device ride on: itself,
/// unless its row names a physical radio.
pub fn physical(radio: &Radio) -> &str {
    match radio.virtual_of.as_deref() {
        None | Some("none") => &radio.interface,
        Some(physical) => physical,
    }
}

/// The peers registered with a master and with every master that shares its
/// physical radio: a channel change moves them all.
#[derive(Clone, Debug, PartialEq)]
pub struct Stations<'a> {
    /// How many there are, by the rows or by the radio's own count; at least
    /// so many where somebody was not understood. `None`: not known.
    pub count: Option<u32>,
    /// When they were counted, which is not when the rows were read where
    /// the radio's own count is the later one.
    pub counted_at: Option<i64>,
    pub rows: Vec<&'a RadioPeer>,
    /// When the peers were read.
    pub at: Option<i64>,
}

impl<'a> Stations<'a> {
    /// The one peer and its address, when there is exactly one and it is
    /// known who it is.
    pub fn sole(&self) -> Option<(&'a RadioPeer, Mac)> {
        match (self.count, self.rows.as_slice()) {
            (Some(1), [peer]) => Some((peer, Mac::parse(&peer.peer_mac)?)),
            _ => None,
        }
    }
}

/// What a slave last said of the master it is connected to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
    /// Its radio has not been read.
    Unread,
    /// It was read, and the read has nothing on the matter, or nothing that
    /// was understood.
    Nothing,
    /// It is connected to nobody.
    Nobody { at: i64 },
    /// It is connected to one of these.
    To { masters: Vec<Mac>, at: i64 },
}

/// When each of the reads running was in which a radio was with the same
/// other one, oldest first. A radio that was with none, with several or with
/// another one in the latest read is not in it: that is what "running" means.
type Running = HashMap<(String, Mac), Vec<i64>>;

/// One more read in which `who` were together.
fn go_on(before: &mut Running, running: &mut Running, who: (String, Mac), at: i64) {
    let mut reads = before.remove(&who).unwrap_or_default();
    if reads.last() != Some(&at) {
        reads.push(at);
    }
    // Nobody asks for more of them.
    if reads.len() > MOST_READS as usize {
        reads.remove(0);
    }
    running.insert(who, reads);
}

/// What one device's radios last said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reads {
    pub radios: Option<Table<Radio>>,
    pub peers: Option<Table<RadioPeer>>,
    /// The masters, by physical radio, with their one station.
    serving: Running,
    /// The slaves, by interface, with the master they name.
    naming: Running,
}

/// The two generations of both kinds that the core holds for a device.
#[derive(Clone, Debug, Default)]
pub struct Generations {
    pub radios: Option<Table<Radio>>,
    pub radios_before: Option<Table<Radio>>,
    pub peers: Option<Table<RadioPeer>>,
    pub peers_before: Option<Table<RadioPeer>>,
}

/// A radio that owns its frequency, with what is registered on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Master<'a> {
    /// The physical radio, or the first master on it when the physical one
    /// is no master itself (a station with an access point on top).
    pub radio: &'a Radio,
    /// Every master that shares the physical radio, itself among them.
    pub interfaces: Vec<&'a str>,
    pub stations: Stations<'a>,
}

/// A read of the peers as it stood: the radio rows that were the latest at
/// that moment, and the peers.
struct Moment<'a> {
    radios: &'a Table<Radio>,
    peers: Option<&'a Table<RadioPeer>>,
}

impl<'a> Moment<'a> {
    /// The masters, each physical radio once.
    fn masters(&self) -> BTreeMap<&'a str, Master<'a>> {
        let mut found: BTreeMap<&str, Master<'a>> = BTreeMap::new();
        // The radios with an interface nobody has counted.
        let mut open: BTreeSet<&str> = BTreeSet::new();
        for radio in &self.radios.rows {
            if radio.role != RadioRole::Master {
                continue;
            }
            let here = self.registered(radio);
            if here.count.is_none() {
                open.insert(physical(radio));
            }
            match found.get_mut(physical(radio)) {
                Some(master) => {
                    let stations = &mut master.stations;
                    let [before, more] =
                        [stations.count, here.count].map(|count| count.unwrap_or_default());
                    stations.count = Some(before.saturating_add(more));
                    // Where two reads counted them, the sum is new with the
                    // later one.
                    stations.counted_at = stations.counted_at.max(here.counted_at);
                    stations.rows.extend(here.rows);
                    master.interfaces.push(&radio.interface);
                    if physical(radio) == radio.interface {
                        master.radio = radio;
                    }
                }
                None => {
                    let master = Master {
                        radio,
                        interfaces: vec![&radio.interface],
                        stations: here,
                    };
                    found.insert(physical(radio), master);
                }
            }
        }
        // Somebody more may be on any of them.
        let anywhere =
            self.peers.is_some_and(|peers| peers.unreadable > 0) || self.astray().is_some();
        for (on, master) in &mut found {
            let stations = &mut master.stations;
            if anywhere || open.contains(on) {
                // Several are several all the same. One may be one of two,
                // and nobody may be somebody.
                stations.count = stations.count.filter(|count| *count > 1);
                stations.counted_at = stations.counted_at.filter(|_| stations.count.is_some());
            }
        }
        found
    }

    /// An interface that somebody is registered on and that is not among the
    /// radios: its own row was left out for want of something, or it was not
    /// there yet when the radios were read. It can be an access point on top
    /// of any of them, which then share its stations.
    fn astray(&self) -> Option<&'a str> {
        let radios = self.radios.rows.iter().map(|radio| &radio.interface);
        let radios: BTreeSet<&String> = radios.collect();
        let peers = self.peers.iter().flat_map(|peers| &peers.rows);
        peers
            .map(|peer| &peer.interface)
            .find(|interface| !radios.contains(interface))
            .map(String::as_str)
    }

    /// What is registered on one interface.
    ///
    /// Two things count peers, the rows of the peers themselves and the
    /// radio's own figure. Read together, the larger is believed: a peer
    /// whose row could not be read is still a peer. Read apart, the newer.
    fn registered(&self, radio: &Radio) -> Stations<'a> {
        let rows: Vec<&'a RadioPeer> = self
            .peers
            .iter()
            .flat_map(|peers| &peers.rows)
            .filter(|peer| peer.interface == radio.interface)
            .collect();
        let by_rows = self.peers.map(|peers| (rows.len() as u32, peers.at));
        let by_radio = radio.peers.map(|figure| (figure, self.radios.at));
        let counted = match (by_rows, by_radio) {
            (Some((rows, at)), Some((figure, then))) => Some(match at.cmp(&then) {
                Ordering::Equal => (figure.max(rows), at),
                Ordering::Greater => (rows, at),
                Ordering::Less => (figure, then),
            }),
            (only, None) | (None, only) => only,
        };
        Stations {
            count: counted.map(|(count, _)| count),
            counted_at: counted.map(|(_, at)| at),
            rows,
            at: self.peers.map(|peers| peers.at),
        }
    }
}

impl Reads {
    fn now(&self) -> Option<Moment<'_>> {
        Some(Moment {
            radios: self.radios.as_ref()?,
            peers: self.peers.as_ref(),
        })
    }

    pub fn radio(&self, interface: &str) -> Option<&Radio> {
        self.radios
            .as_ref()?
            .rows
            .iter()
            .find(|radio| radio.interface == interface)
    }

    /// Every master, by the physical radio it is on.
    pub fn masters(&self) -> BTreeMap<&str, Master<'_>> {
        self.now().map(|now| now.masters()).unwrap_or_default()
    }

    /// An interface with a station on it that is not among the radios, which
    /// leaves open how many any of them has.
    pub fn astray(&self) -> Option<&str> {
        self.now()?.astray()
    }

    /// The peers' own rows on one interface.
    pub fn peers_on(&self, interface: &str) -> impl Iterator<Item = &RadioPeer> {
        self.peers
            .iter()
            .flat_map(|peers| &peers.rows)
            .filter(move |peer| peer.interface == interface)
    }

    /// What the slave on this interface last said.
    ///
    /// A slave names its master twice: by the `bssid` of its radio row and
    /// by the one row of its peers. The two are read apart, so the later one
    /// is its answer.
    pub fn says(&self, interface: &str) -> Says {
        let Some((table, radio)) = self.radios.as_ref().zip(self.radio(interface)) else {
            return Says::Unread;
        };
        // Whom a text means: nobody is left out, and `None` is somebody whose
        // address was not understood.
        let meant = |text: &str| (!Mac::is_nobody(text)).then(|| Mac::parse(text));
        let mut heard: Vec<(i64, Vec<Option<Mac>>)> = Vec::new();
        if let Some(bssid) = radio.bssid.as_deref() {
            heard.push((table.at, meant(bssid).into_iter().collect()));
        }
        if let Some(peers) = &self.peers
            && peers.unreadable == 0
        {
            let named = self.peers_on(interface);
            let named = named.filter_map(|peer| meant(&peer.peer_mac));
            heard.push((peers.at, named.collect()));
        }
        let Some(at) = heard.iter().map(|(at, _)| *at).max() else {
            return Says::Nothing;
        };
        let latest = heard.into_iter().filter(|(heard_at, _)| *heard_at == at);
        let named: Vec<Option<Mac>> = latest.flat_map(|(_, named)| named).collect();
        if named.is_empty() {
            return Says::Nobody { at };
        }
        let mut masters: Vec<Mac> = Vec::new();
        for master in named.into_iter().flatten() {
            if !masters.contains(&master) {
                masters.push(master);
            }
        }
        if masters.is_empty() {
            Says::Nothing
        } else {
            Says::To { masters, at }
        }
    }

    /// The reads running in which the master on this physical radio had
    /// `station` and no other: when each was, oldest first.
    pub fn serving(&self, radio: &str, station: Mac) -> &[i64] {
        let running = self.serving.get(&(radio.to_string(), station));
        running.map_or(&[], Vec::as_slice)
    }

    /// The reads running in which the slave on this interface named
    /// `master`.
    pub fn naming(&self, interface: &str, master: Mac) -> &[i64] {
        let running = self.naming.get(&(interface.to_string(), master));
        running.map_or(&[], Vec::as_slice)
    }

    /// Whether a read kept here has not been checked against a real device.
    pub fn unverified(&self) -> bool {
        self.radios.as_ref().is_some_and(|table| table.unverified)
            || self.peers.as_ref().is_some_and(|table| table.unverified)
    }

    /// Count one read of the peers.
    fn count_stations(&mut self, radios: &Table<Radio>, peers: &Table<RadioPeer>) {
        let moment = Moment {
            radios,
            peers: Some(peers),
        };
        let mut running = Running::new();
        for (radio, master) in moment.masters() {
            if let Some((_, station)) = master.stations.sole() {
                let who = (radio.to_string(), station);
                go_on(&mut self.serving, &mut running, who, peers.at);
            }
        }
        self.serving = running;
    }

    /// Count what the slaves say now.
    fn count_masters(&mut self) {
        let mut running = Running::new();
        let mut before = std::mem::take(&mut self.naming);
        let radios = self.radios.iter().flat_map(|table| &table.rows);
        for slave in radios.filter(|radio| radio.role == RadioRole::Slave) {
            if let Says::To { masters, at } = self.says(&slave.interface) {
                for master in masters {
                    let who = (slave.interface.clone(), master);
                    go_on(&mut before, &mut running, who, at);
                }
            }
        }
        self.naming = running;
    }

    /// Take over what the core holds now. The same read looked at twice is
    /// one read.
    pub fn absorb(&mut self, mut held: Generations) {
        let radios = [&mut held.radios, &mut held.radios_before];
        for radios in radios.into_iter().flatten() {
            radios.once_each(|radio| Some(radio.interface.clone()));
        }
        let peers = [&mut held.peers, &mut held.peers_before];
        for peers in peers.into_iter().flatten() {
            peers.once_each(|peer| Some((peer.interface.clone(), Mac::parse(&peer.peer_mac)?)));
        }
        let news = read_at(&held.peers) != read_at(&self.peers);
        if let (Some(peers), true) = (&held.peers, news) {
            let as_of = |at: i64| {
                let radios = [&held.radios, &held.radios_before]
                    .into_iter()
                    .flatten()
                    .find(|table| table.at <= at);
                // The roles were read later than the peers, or not kept as
                // far back: the oldest there is.
                radios
                    .or(held.radios_before.as_ref())
                    .or(held.radios.as_ref())
            };
            if went_by(&self.peers, &held.peers_before, &held.peers) {
                // What it said of the peers cannot be known any more.
                self.serving.clear();
                if let Some(before) = &held.peers_before
                    && let Some(radios) = as_of(before.at)
                {
                    self.count_stations(radios, before);
                }
            }
            match as_of(peers.at) {
                Some(radios) => self.count_stations(radios, peers),
                None => self.serving.clear(),
            }
        }
        if went_by(&self.radios, &held.radios_before, &held.radios)
            || went_by(&self.peers, &held.peers_before, &held.peers)
        {
            self.naming.clear();
        }
        self.radios = held.radios;
        self.peers = held.peers;
        self.count_masters();
    }
}

// ---------------------------------------------------------------------- air

/// An interface of a device of the inventory.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Spot {
    pub device_id: String,
    pub interface: String,
}

impl Spot {
    pub fn new(device_id: &str, interface: &str) -> Spot {
        Spot {
            device_id: device_id.to_string(),
            interface: interface.to_string(),
        }
    }
}

/// Why the latest attempt to read a device's radios did not work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// When the attempt began.
    pub at: i64,
    pub message: String,
    /// Which of the two reads did not work.
    pub radios: bool,
    pub peers: bool,
}

impl Failure {
    /// Whether it is still the latest there is to say: what did not work has
    /// not been read since the attempt began.
    fn stands(&self, reads: Option<&Reads>) -> bool {
        let radios = reads.and_then(|reads| Some(reads.radios.as_ref()?.at));
        let peers = reads.and_then(|reads| Some(reads.peers.as_ref()?.at));
        let unanswered = |read: Option<i64>| read.is_none_or(|at| at < self.at);
        (self.radios && unanswered(radios)) || (self.peers && unanswered(peers))
    }
}

/// Where an address was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// On no device of that world, as far as they have been read.
    Nowhere,
    /// On one device. The interface is `None` when that device has it on
    /// several and none of them is a radio.
    At {
        device_id: String,
        interface: Option<String>,
    },
    /// On several, which cannot be told apart by it.
    Several(Vec<String>),
}

/// The devices of the inventory and what their radios last said.
#[derive(Clone, Debug, Default)]
pub struct Air {
    pub devices: BTreeMap<String, Device>,
    reads: HashMap<String, Reads>,
    failures: HashMap<String, Failure>,
    /// The addresses of every interface, by device. Asked for only once a
    /// radio or a person names an address that is no radio's (`None` until
    /// then), because on a large network it is by far the largest thing here.
    interfaces: Option<HashMap<String, Vec<(Mac, String)>>>,
    /// The device types that read radios.
    pub radio_types: BTreeSet<String>,
}

impl Air {
    pub fn device(&self, id: &str) -> Option<&Device> {
        self.devices.get(id)
    }

    /// A device by its id, its name or its address, as the core finds one.
    pub fn find_device(&self, reference: &str) -> Option<&Device> {
        let wanted = reference.trim();
        self.devices
            .get(wanted)
            .or_else(|| {
                self.devices
                    .values()
                    .find(|device| device.name.eq_ignore_ascii_case(wanted))
            })
            .or_else(|| {
                self.devices.values().find(|device| {
                    !device.address.is_empty() && device.address.eq_ignore_ascii_case(wanted)
                })
            })
    }

    /// Replace the inventory. Whatever was known of a device that is gone
    /// goes with it. Answers the devices that were not there before.
    pub fn set_devices(&mut self, devices: Vec<Device>) -> Vec<String> {
        let before = std::mem::take(&mut self.devices);
        self.devices = devices
            .into_iter()
            .map(|device| (device.id.clone(), device))
            .collect();
        self.reads.retain(|id, _| self.devices.contains_key(id));
        self.failures.retain(|id, _| self.devices.contains_key(id));
        if let Some(interfaces) = &mut self.interfaces {
            interfaces.retain(|id, _| self.devices.contains_key(id));
        }
        self.devices
            .keys()
            .filter(|id| !before.contains_key(*id))
            .cloned()
            .collect()
    }

    /// Whether Nocturne knows how to ask this device for its radios.
    /// `None`: nothing has said yet what the device is.
    pub fn reads_radios(&self, device: &Device) -> Option<bool> {
        if !device.has_cli {
            return Some(false);
        }
        Some(self.radio_types.contains(device.profile.as_ref()?))
    }

    // ------------------------------------------------------------- reads

    pub fn reads(&self, device_id: &str) -> Option<&Reads> {
        self.reads.get(device_id)
    }

    pub fn absorb(&mut self, device_id: &str, held: Generations) {
        if !self.devices.contains_key(device_id) {
            return;
        }
        let reads = self.reads.entry(device_id.to_string()).or_default();
        reads.absorb(held);
        if let Some(failure) = self.failures.get(device_id)
            && !failure.stands(Some(reads))
        {
            self.failures.remove(device_id);
        }
    }

    /// An attempt to read the device's radios did not work.
    pub fn failed(&mut self, device_id: &str, failure: Failure) {
        if self.devices.contains_key(device_id) && failure.stands(self.reads(device_id)) {
            self.failures.insert(device_id.to_string(), failure);
        }
    }

    pub fn failure(&self, device_id: &str) -> Option<&Failure> {
        self.failures.get(device_id)
    }

    pub fn radio(&self, spot: &Spot) -> Option<&Radio> {
        self.reads.get(&spot.device_id)?.radio(&spot.interface)
    }

    /// The address of a radio: its own row's, or the one its interface has
    /// in the interface table where the row gives none.
    pub fn mac_of(&self, spot: &Spot) -> Option<Mac> {
        self.radio(spot)
            .and_then(|radio| Mac::parse(radio.mac.as_deref()?))
            .or_else(|| {
                let interfaces = self.interfaces.as_ref()?.get(&spot.device_id)?;
                interfaces
                    .iter()
                    .find(|(_, name)| *name == spot.interface)
                    .map(|(mac, _)| *mac)
            })
    }

    /// Every radio interface of every device, devices in the order of the
    /// inventory's ids and radios in the order they were read.
    pub fn radios(&self) -> impl Iterator<Item = (&Device, &Radio)> {
        self.devices.values().flat_map(|device| {
            self.reads
                .get(&device.id)
                .and_then(|reads| reads.radios.as_ref())
                .into_iter()
                .flat_map(move |table| table.rows.iter().map(move |radio| (device, radio)))
        })
    }

    /// The device was asked for its radios and has none. Not so while a row
    /// of them was not understood, and not of one that was never asked.
    pub fn has_no_radio(&self, device_id: &str) -> bool {
        self.reads(device_id)
            .and_then(|reads| reads.radios.as_ref())
            .is_some_and(|table| table.rows.is_empty() && table.unreadable == 0)
    }

    /// How many radios of its own a device has.
    pub fn physical_radios(&self, device_id: &str) -> usize {
        self.reads(device_id)
            .and_then(|reads| reads.radios.as_ref())
            .map(|table| table.rows.iter().map(physical).collect::<BTreeSet<_>>())
            .map_or(0, |radios| radios.len())
    }

    /// The master a radio interface belongs to, with everything that shares
    /// its physical radio.
    pub fn master(&self, spot: &Spot) -> Option<Master<'_>> {
        self.reads(&spot.device_id)?
            .masters()
            .into_values()
            .find(|master| master.interfaces.contains(&spot.interface.as_str()))
    }

    // ---------------------------------------------------------- addresses

    /// Whether the interface tables have been asked for.
    pub fn knows_interfaces(&self) -> bool {
        self.interfaces.is_some()
    }

    /// Whether they are needed: a radio does not say its own address, or the
    /// one station of a master, or the master of a slave, has an address that
    /// is no radio's.
    pub fn needs_interfaces(&self) -> bool {
        let index = self.index();
        self.devices.values().any(|device| {
            let Some(reads) = self.reads(&device.id) else {
                return false;
            };
            let stranger = |mac: Mac| !index.radios.contains_key(&(&device.world, mac));
            let mut radios = reads.radios.iter().flat_map(|table| &table.rows);
            radios.any(|radio| {
                let slave = radio.role == RadioRole::Slave;
                let nameless = radio.mac.as_deref().and_then(Mac::parse).is_none();
                nameless
                    || match reads.says(&radio.interface) {
                        Says::To { masters, .. } if slave => masters.into_iter().any(stranger),
                        _ => false,
                    }
            }) || reads.masters().values().any(|master| {
                let sole = master.stations.sole();
                sole.is_some_and(|(_, mac)| stranger(mac))
            })
        })
    }

    /// The interface tables are about to be asked for: from here on they are
    /// kept up to date.
    pub fn start_interfaces(&mut self) {
        self.interfaces.get_or_insert_default();
    }

    pub fn set_interfaces(&mut self, device_id: &str, rows: &[Interface]) {
        if let Some(interfaces) = &mut self.interfaces
            && self.devices.contains_key(device_id)
        {
            let addresses = rows
                .iter()
                .filter_map(|row| Some((Mac::parse(&row.mac)?, row.name.clone())))
                .collect();
            interfaces.insert(device_id.to_string(), addresses);
        }
    }

    /// Everything that has an address, by world and address.
    pub fn index(&self) -> Index<'_> {
        let mut index = Index::default();
        for (device, radio) in self.radios() {
            let spot = Spot::new(&device.id, &radio.interface);
            let Some(mac) = self.mac_of(&spot) else {
                continue;
            };
            // An access point drawn on top of a radio may carry the radio's
            // own address; the address is then the radio's.
            let on = physical(radio);
            if on != radio.interface && self.mac_of(&Spot::new(&device.id, on)) == Some(mac) {
                continue;
            }
            let radios = index.radios.entry((&device.world, mac)).or_default();
            radios.push(spot);
        }
        for (device, master) in self.devices.values().flat_map(|device| {
            let reads = self.reads.get(&device.id);
            reads
                .into_iter()
                .flat_map(Reads::masters)
                .map(move |(_, master)| (device, master))
        }) {
            for peer in &master.stations.rows {
                if let (Some(mac), Some(at)) = (Mac::parse(&peer.peer_mac), master.stations.at) {
                    let spot = Spot::new(&device.id, &peer.interface);
                    let seen = index.registered.entry((&device.world, mac)).or_default();
                    seen.push((spot, at));
                }
            }
        }
        for (device_id, addresses) in self.interfaces.iter().flatten() {
            let Some(device) = self.devices.get(device_id) else {
                continue;
            };
            for (mac, name) in addresses {
                let others = index.interfaces.entry((&device.world, *mac)).or_default();
                others.push((device_id, name));
            }
        }
        index
    }
}

/// Who has which address, within each world.
#[derive(Clone, Debug, Default)]
pub struct Index<'a> {
    radios: HashMap<(&'a World, Mac), Vec<Spot>>,
    interfaces: HashMap<(&'a World, Mac), Vec<(&'a String, &'a String)>>,
    /// The masters that have an address registered, and when that was read.
    registered: HashMap<(&'a World, Mac), Vec<(Spot, i64)>>,
}

impl Index<'_> {
    /// Another master than `master` that has this address registered, by a
    /// read that is not older than `at`: a station is on one master at a
    /// time, and between two reads of the same moment there is no telling.
    pub fn registered_elsewhere(
        &self,
        world: &World,
        mac: Mac,
        master: &Spot,
        at: i64,
    ) -> Option<Spot> {
        self.registered
            .get(&(world, mac))?
            .iter()
            .find(|(spot, seen)| spot != master && *seen >= at)
            .map(|(spot, _)| spot.clone())
    }

    /// Where a world has this address: a radio's before any other
    /// interface's, because a bridge or a VLAN interface on a radio commonly
    /// carries the radio's own address.
    pub fn find(&self, world: &World, mac: Mac) -> Found {
        if let Some(spots) = self.radios.get(&(world, mac)) {
            return match spots.as_slice() {
                [spot] => Found::At {
                    device_id: spot.device_id.clone(),
                    interface: Some(spot.interface.clone()),
                },
                spots => {
                    let devices: BTreeSet<&String> =
                        spots.iter().map(|spot| &spot.device_id).collect();
                    match devices.into_iter().collect::<Vec<_>>().as_slice() {
                        [device_id] => Found::At {
                            device_id: device_id.to_string(),
                            interface: None,
                        },
                        several => {
                            Found::Several(several.iter().map(|id| id.to_string()).collect())
                        }
                    }
                }
            };
        }
        let Some(others) = self.interfaces.get(&(world, mac)) else {
            return Found::Nowhere;
        };
        let devices: BTreeSet<&String> = others.iter().map(|(device_id, _)| *device_id).collect();
        match devices.into_iter().collect::<Vec<_>>().as_slice() {
            [device_id] => Found::At {
                device_id: device_id.to_string(),
                interface: match others.as_slice() {
                    [(_, only)] => Some(only.to_string()),
                    _ => None,
                },
            },
            several => Found::Several(several.iter().map(|id| id.to_string()).collect()),
        }
    }
}

/// The interface of `names` a person means: as written, or the one other
/// spelling of it (`wlan1` for `Wlan1`, `Gi0/1` for `GigabitEthernet0/1`).
pub fn named<'a>(names: impl Iterator<Item = &'a str> + Clone, given: &str) -> Option<&'a str> {
    let given = given.trim();
    if let Some(exact) = names.clone().find(|name| *name == given) {
        return Some(exact);
    }
    let mut alike = names.filter(|name| ifname::same(name, given));
    match (alike.next(), alike.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    pub(crate) const A: &str = "4c:5e:0c:00:00:0a";
    pub(crate) const B: &str = "4c:5e:0c:00:00:0b";
    pub(crate) const C: &str = "4c:5e:0c:00:00:0c";

    pub(crate) fn mac(text: &str) -> Mac {
        Mac::parse(text).expect("an address")
    }

    pub(crate) fn table<T: DeserializeOwned>(at: i64, rows: Vec<Value>) -> Table<T> {
        Table {
            at,
            rows: rows
                .into_iter()
                .map(|row| serde_json::from_value(row).expect("a row of the model"))
                .collect(),
            unreadable: 0,
            unverified: false,
        }
    }

    pub(crate) fn radio(interface: &str, role: &str, mac: &str) -> Value {
        json!({"interface": interface, "stack": "wireless", "role": role, "mac": mac})
    }

    pub(crate) fn peer(interface: &str, mac: &str) -> Value {
        json!({"interface": interface, "peer_mac": mac})
    }

    /// A network of devices with these names, whose radios can be read. A
    /// device's id is its name.
    pub(crate) fn network(names: &[&str]) -> Air {
        let mut air = Air {
            radio_types: BTreeSet::from(["ap".to_string()]),
            ..Air::default()
        };
        let device = |name: &&str| Device {
            id: name.to_string(),
            name: name.to_string(),
            address: String::new(),
            site: None,
            world: World::Real,
            profile: Some("ap".to_string()),
            detects: false,
            has_cli: true,
            reachable: None,
            software: None,
        };
        air.set_devices(names.iter().map(device).collect());
        air
    }

    /// What the core holds after a read of the peers at `at`: that one, and
    /// the one before it.
    fn held(at: i64, before: Option<i64>, station: &str) -> Generations {
        let peers = |at| table(at, vec![peer("wlan1", station)]);
        Generations {
            radios: Some(table(1, vec![radio("wlan1", "master", A)])),
            radios_before: None,
            peers: Some(peers(at)),
            peers_before: before.map(peers),
        }
    }

    #[test]
    fn every_read_is_counted_once_and_one_that_was_missed_starts_the_count_again() {
        let mut reads = Reads::default();
        let mut after = |at, before| {
            reads.absorb(held(at, before, B));
            reads.serving("wlan1", mac(B)).to_vec()
        };
        assert_eq!(after(10, None), [10]);
        assert_eq!(after(10, None), [10], "the same read again");
        assert_eq!(after(20, Some(10)), [10, 20]);
        assert_eq!(after(20, Some(10)), [10, 20]);
        assert_eq!(after(30, Some(20)), [10, 20, 30]);
        // The read at 40 was never seen, and who was registered then cannot
        // be known any more: only the last two are certain.
        assert_eq!(after(60, Some(50)), [50, 60]);
        assert_eq!(after(70, Some(60)), [50, 60, 70]);
        assert!(
            reads.serving("wlan1", mac(C)).is_empty(),
            "of another station"
        );
        for at in 8..200 {
            reads.absorb(held(at * 10, Some(at * 10 - 10), B));
        }
        let kept = reads.serving("wlan1", mac(B));
        assert_eq!(
            (kept.len(), kept[0]),
            (100, 1_000),
            "as many as are asked for"
        );
    }

    #[test]
    fn what_a_slave_goes_on_saying_is_counted_by_the_master_it_names() {
        let mut reads = Reads::default();
        let mut after = |at: i64, before: Option<i64>, master: &str| {
            let says = |at| {
                let mut slave = radio("wlan1", "slave", B);
                slave["bssid"] = json!(master);
                table(at, vec![slave])
            };
            reads.absorb(Generations {
                radios: Some(says(at)),
                radios_before: before.map(says),
                ..Generations::default()
            });
            [A, C].map(|master| reads.naming("wlan1", mac(master)).to_vec())
        };
        assert_eq!(after(10, None, A), [vec![10], vec![]]);
        assert_eq!(after(20, Some(10), A), [vec![10, 20], vec![]]);
        assert_eq!(after(20, Some(10), A), [vec![10, 20], vec![]]);
        assert_eq!(after(30, Some(20), C), [vec![], vec![30]]);
        // Another read went by, and it may have said anything.
        assert_eq!(after(50, Some(40), C), [vec![], vec![50]]);
        // Said twice in one read, it is said once.
        let twice = Generations {
            peers: Some(table(60, vec![peer("wlan1", C)])),
            radios: Some(table(
                60,
                vec![{
                    let mut slave = radio("wlan1", "slave", B);
                    slave["bssid"] = json!(C);
                    slave
                }],
            )),
            ..Generations::default()
        };
        reads.absorb(twice);
        assert_eq!(reads.naming("wlan1", mac(C)), [60]);
    }

    #[test]
    fn a_slave_whose_peers_were_not_read_whole_is_not_said_to_be_alone() {
        let says = |unreadable: usize| {
            let reads = Reads {
                radios: Some(table(5, vec![radio("wlan1", "slave", B)])),
                peers: Some(Table {
                    unreadable,
                    ..table(5, vec![])
                }),
                ..Reads::default()
            };
            reads.says("wlan1")
        };
        assert_eq!(says(0), Says::Nobody { at: 5 });
        // The row that was not understood may be its master's.
        assert_eq!(says(1), Says::Nothing);
    }

    #[test]
    fn a_slave_whose_masters_address_cannot_be_read_is_not_said_to_be_alone() {
        const NOBODY: &str = "00:00:00:00:00:00";
        const UNREAD: &str = "0:c:42:aa:0:1";
        let says = |bssid: Option<&str>, peers: Option<(i64, &[&str])>| {
            let mut slave = radio("wlan1", "slave", B);
            slave["bssid"] = json!(bssid);
            let rows = |macs: &[&str]| macs.iter().map(|mac| peer("wlan1", mac)).collect();
            let reads = Reads {
                radios: Some(table(5, vec![slave])),
                peers: peers.map(|(at, macs)| table(at, rows(macs))),
                ..Reads::default()
            };
            reads.says("wlan1")
        };
        let to_a = |at| Says::To {
            masters: vec![mac(A)],
            at,
        };
        assert_eq!(says(Some(UNREAD), None), Says::Nothing);
        assert_eq!(says(None, Some((5, &[UNREAD]))), Says::Nothing);
        // That no peer is listed does not make the somebody it named nobody.
        assert_eq!(says(Some(UNREAD), Some((5, &[]))), Says::Nothing);
        assert_eq!(says(Some(NOBODY), Some((5, &[UNREAD]))), Says::Nothing);
        // One of the two can be read, and that one counts.
        assert_eq!(says(Some(UNREAD), Some((5, &[A]))), to_a(5));
        assert_eq!(says(Some(A), Some((5, &[UNREAD]))), to_a(5));
        // What it said before is not what it says now.
        assert_eq!(says(Some(A), Some((9, &[UNREAD]))), Says::Nothing);
        for nobody in [&[][..], &[NOBODY]] {
            let at = 9;
            assert_eq!(says(Some(A), Some((at, nobody))), Says::Nobody { at });
        }
        assert_eq!(says(Some(NOBODY), None), Says::Nobody { at: 5 });
        assert_eq!(says(None, None), Says::Nothing);
    }

    #[test]
    fn a_read_of_the_peers_is_counted_by_the_roles_of_its_own_moment() {
        // The radio became a master after its peers were read: they were
        // those of a slave, and nothing was registered on it.
        let mut reads = Reads::default();
        let became = Generations {
            radios: Some(table(30, vec![radio("wlan1", "master", A)])),
            radios_before: Some(table(10, vec![radio("wlan1", "slave", A)])),
            ..held(20, None, B)
        };
        reads.absorb(became.clone());
        assert!(reads.serving("wlan1", mac(B)).is_empty());
        reads.absorb(Generations {
            radios: Some(table(20, vec![radio("wlan1", "master", A)])),
            ..held(40, Some(20), B)
        });
        assert_eq!(reads.serving("wlan1", mac(B)), [40]);
    }

    #[test]
    fn stations_are_counted_by_the_later_of_two_reads_and_by_the_larger_of_one() {
        let counted = |figure: Option<u32>, radios_at: i64, rows: Option<(i64, usize)>| {
            let mut master = radio("wlan1", "master", A);
            master["peers"] = json!(figure);
            let stations = [peer("wlan1", B), peer("wlan1", C)];
            let reads = Reads {
                radios: Some(table(radios_at, vec![master])),
                peers: rows.map(|(at, many)| table(at, stations[..many].to_vec())),
                ..Reads::default()
            };
            let masters = reads.masters();
            let stations = &masters["wlan1"].stations;
            (stations.count, stations.sole().map(|(_, mac)| mac))
        };
        let only_b = Some(mac(B));
        assert_eq!(counted(None, 5, None), (None, None), "nobody has said");
        assert_eq!(
            counted(Some(1), 5, None),
            (Some(1), None),
            "one, and not which"
        );
        assert_eq!(counted(None, 5, Some((5, 1))), (Some(1), only_b));
        assert_eq!(counted(None, 5, Some((5, 0))), (Some(0), None));
        // Of one read, a row that was not understood is still a station.
        assert_eq!(counted(Some(2), 5, Some((5, 1))), (Some(2), None));
        assert_eq!(counted(Some(1), 5, Some((5, 2))), (Some(2), None));
        // Of two reads, the later.
        assert_eq!(counted(Some(2), 5, Some((9, 1))), (Some(1), only_b));
        assert_eq!(counted(Some(0), 9, Some((5, 1))), (Some(0), None));
    }

    #[test]
    fn every_master_of_one_radio_counts_and_no_figure_is_too_large_to_add() {
        let on_top = |of: &str| {
            let mut guests = radio("guests", "master", B);
            guests["virtual_of"] = json!(of);
            guests
        };
        let masters = |mut rows: Vec<Value>, figures: [u32; 2]| {
            for (row, figure) in rows.iter_mut().zip(figures) {
                row["peers"] = json!(figure);
            }
            let reads = Reads {
                radios: Some(table(5, rows)),
                ..Reads::default()
            };
            let counted = |(on, master): (&str, Master)| (on.to_string(), master.stations.count);
            reads.masters().into_iter().map(counted).collect::<Vec<_>>()
        };
        let wlan1 = radio("wlan1", "master", A);
        assert_eq!(
            masters(vec![on_top("wlan1"), wlan1.clone()], [1, 1]),
            [("wlan1".to_string(), Some(2))]
        );
        assert_eq!(
            masters(vec![on_top("wlan1"), wlan1.clone()], [u32::MAX, 1]),
            [("wlan1".to_string(), Some(u32::MAX))]
        );
        assert_eq!(
            masters(vec![on_top("none"), wlan1], [1, 0]).len(),
            2,
            "two radios of one device"
        );
    }

    #[test]
    fn somebody_who_was_not_understood_leaves_one_and_nobody_open_and_several_several() {
        // `stations` on the radio, and one row that is not understood or is
        // of an interface that is no radio here.
        let counted = |stations: &[&str], astray: bool, figure: Option<u32>| {
            let mut master = radio("wlan1", "master", A);
            master["peers"] = json!(figure);
            let mut peers: Vec<Value> = stations.iter().map(|mac| peer("wlan1", mac)).collect();
            if astray {
                peers.push(peer("guests", "4c:5e:0c:00:00:0d"));
            }
            let reads = Reads {
                radios: Some(table(5, vec![master])),
                peers: Some(Table {
                    unreadable: usize::from(!astray),
                    ..table(5, peers)
                }),
                ..Reads::default()
            };
            assert_eq!(reads.astray(), astray.then_some("guests"));
            let masters = reads.masters();
            let stations = &masters["wlan1"].stations;
            (
                stations.count,
                stations.counted_at,
                stations.sole().is_some(),
            )
        };
        for astray in [true, false] {
            assert_eq!(counted(&[], astray, None), (None, None, false));
            assert_eq!(counted(&[B], astray, None), (None, None, false));
            assert_eq!(counted(&[B], astray, Some(1)), (None, None, false));
            assert_eq!(counted(&[B, C], astray, None), (Some(2), Some(5), false));
            assert_eq!(counted(&[B], astray, Some(3)), (Some(3), Some(5), false));
        }
    }

    #[test]
    fn several_on_a_radio_are_several_although_one_of_its_interfaces_was_not_counted() {
        // The peers were never read; each interface of the radio has a
        // figure of its own, or none.
        let counted = |figures: &[Option<u32>]| {
            let interfaces = figures.iter().enumerate().map(|(nth, figure)| {
                let mut row = radio(&format!("wlan{nth}"), "master", A);
                row["virtual_of"] = json!((nth > 0).then_some("wlan0"));
                row["peers"] = json!(figure);
                row
            });
            let reads = Reads {
                radios: Some(table(5, interfaces.collect())),
                ..Reads::default()
            };
            let masters = reads.masters();
            let stations = &masters["wlan0"].stations;
            (stations.count, stations.counted_at)
        };
        for several in [
            &[Some(2), None][..],
            &[None, Some(2)],
            &[Some(1), None, Some(1)],
            &[Some(1), Some(1)],
        ] {
            assert_eq!(counted(several), (Some(2), Some(5)), "{several:?}");
        }
        for open in [
            &[None][..],
            &[None, None],
            &[Some(1), None],
            &[None, Some(1)],
            &[Some(0), None],
        ] {
            assert_eq!(counted(open), (None, None), "{open:?}");
        }
        assert_eq!(counted(&[Some(1), Some(0)]), (Some(1), Some(5)));
    }

    #[test]
    fn a_failure_is_answered_by_a_later_read_of_what_failed_and_by_no_other() {
        let mut air = network(&["R1"]);
        let failure = |radios, peers| Failure {
            at: 10,
            message: "no answer".into(),
            radios,
            peers,
        };
        let read = |radios_at: i64, peers_at: i64| Generations {
            radios: Some(table(radios_at, vec![radio("wlan1", "master", A)])),
            peers: Some(table(peers_at, vec![])),
            ..Generations::default()
        };
        air.failed("R1", failure(false, true));
        air.absorb("R1", read(12, 5));
        assert!(air.failure("R1").is_some(), "it was the peers that failed");
        air.absorb("R1", read(12, 12));
        assert_eq!(air.failure("R1"), None);
        // One that is told after it was answered is not news.
        air.failed("R1", failure(true, true));
        assert_eq!(air.failure("R1"), None);
        air.failed("nobody", failure(true, true));
        assert_eq!(air.failure("nobody"), None);
    }

    #[test]
    fn an_address_is_a_radios_before_it_is_any_other_interfaces() {
        let mut air = network(&["R1", "R2", "R3"]);
        let read = |rows: Vec<Value>| Generations {
            radios: Some(table(1, rows)),
            ..Generations::default()
        };
        air.absorb("R1", read(vec![radio("wlan1", "master", A)]));
        air.start_interfaces();
        let interfaces = |rows: &[(&str, &str)]| -> Vec<Interface> {
            let row = |(name, mac): &(&str, &str)| json!({"name": name, "mac": mac});
            table(1, rows.iter().map(row).collect()).rows
        };
        // A bridge carries the address of one of its ports.
        air.set_interfaces("R1", &interfaces(&[("bridge", A), ("wlan1", A)]));
        air.set_interfaces(
            "R2",
            &interfaces(&[("bridge", B), ("ether1", B), ("ether2", C)]),
        );
        let at = |device: &str, interface: Option<&str>| Found::At {
            device_id: device.into(),
            interface: interface.map(str::to_string),
        };
        let find = |air: &Air, address: &str| air.index().find(&World::Real, mac(address));
        assert_eq!(find(&air, A), at("R1", Some("wlan1")));
        assert_eq!(
            find(&air, B),
            at("R2", None),
            "which of the two is not said"
        );
        assert_eq!(find(&air, C), at("R2", Some("ether2")));
        air.set_interfaces("R3", &interfaces(&[("ether1", C)]));
        assert_eq!(
            find(&air, C),
            Found::Several(vec!["R2".into(), "R3".into()])
        );
        let elsewhere = air.index().find(&World::Lab("lab".into()), mac(A));
        assert_eq!(elsewhere, Found::Nowhere);
    }

    #[test]
    fn an_access_point_with_the_address_of_its_radio_does_not_hide_the_radio() {
        let find = |of_the_guests: &str| {
            let mut guests = radio("guests", "master", of_the_guests);
            guests["virtual_of"] = json!("wlan1");
            let mut air = network(&["R1"]);
            let read = Generations {
                radios: Some(table(1, vec![guests, radio("wlan1", "master", A)])),
                ..Generations::default()
            };
            air.absorb("R1", read);
            match air.index().find(&World::Real, mac(of_the_guests)) {
                Found::At { interface, .. } => interface,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(find(A).as_deref(), Some("wlan1"));
        assert_eq!(find(B).as_deref(), Some("guests"), "one of its own");
    }

    #[test]
    fn an_interface_is_found_by_the_one_other_way_to_write_it() {
        let names = ["wlan1", "wlan2", "Wlan2"];
        let find = |given| named(names.iter().copied(), given);
        assert_eq!(find("wlan1"), Some("wlan1"));
        assert_eq!(find(" WLAN1 "), Some("wlan1"));
        assert_eq!(find("Wlan2"), Some("Wlan2"), "as written");
        assert_eq!(find("WLAN2"), None, "which of the two?");
        assert_eq!(find("wlan3"), None);
    }
}
