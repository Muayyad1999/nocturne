//! What every radio last said, and how often in a row it has said it.
//!
//! The feature reads no device. Whatever does (a refresh, the monitor on its
//! cadence) stores the two radio kinds in the core and announces it, and
//! this module keeps the latest of them side by side so that both ends of a
//! link can be looked at together. Everything here can be built again from
//! the core's documents: it is a view, and nothing in it is a record.
//!
//! **Three reads running.** A pair is made from a master that has had the
//! same one peer on several reads in a row, and "in a row" is counted here.
//! The core keeps two generations of a kind, so a read is counted when it is
//! seen, and a read that was missed (this feature was behind, or Nocturne
//! was closed) starts the count again. It can only make a pair later, never
//! sooner.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use nocturne_app::collect::Stored;
use nocturne_app::model::{DeviceRow, DeviceState, Transport};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Interface, Radio, RadioPeer, RadioRole};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::mac::Mac;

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
        let mut known = Device {
            world: World::from_lab_id(device.lab.as_ref().map(|lab| lab.lab_id.as_str())),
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
    /// How many there are, by the rows or by the radio's own count,
    /// whichever says more. `None`: not known.
    pub count: Option<u32>,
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

/// A master that has had one peer, and how many reads running it was the
/// same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    peer: Mac,
    reads: u32,
}

/// What one device's radios last said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reads {
    pub radios: Option<Table<Radio>>,
    pub peers: Option<Table<RadioPeer>>,
    /// By physical radio.
    runs: HashMap<String, Run>,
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
        for radio in &self.radios.rows {
            if radio.role != RadioRole::Master {
                continue;
            }
            let here = self.registered(radio);
            match found.get_mut(physical(radio)) {
                Some(master) => {
                    let both = master.stations.count.zip(here.count);
                    master.stations.count = both.map(|(a, b)| a + b);
                    master.stations.rows.extend(here.rows);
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
        found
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
        let count = match (self.peers, radio.peers) {
            (None, figure) => figure,
            (Some(peers), _) if peers.unreadable > 0 => None,
            (Some(_), None) => Some(rows.len() as u32),
            (Some(peers), Some(figure)) => Some(match peers.at.cmp(&self.radios.at) {
                Ordering::Equal => figure.max(rows.len() as u32),
                Ordering::Greater => rows.len() as u32,
                Ordering::Less => figure,
            }),
        };
        Stations {
            count,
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

    /// The peers' own rows on one interface.
    pub fn peers_on(&self, interface: &str) -> impl Iterator<Item = &RadioPeer> {
        self.peers
            .iter()
            .flat_map(|peers| &peers.rows)
            .filter(move |peer| peer.interface == interface)
    }

    /// How many reads running the master on this physical radio has had
    /// `peer` and no other.
    pub fn reads_running(&self, radio: &str, peer: Mac) -> u32 {
        self.runs
            .get(radio)
            .filter(|run| run.peer == peer)
            .map_or(0, |run| run.reads)
    }

    /// Whether a read kept here has not been checked against a real device.
    pub fn unverified(&self) -> bool {
        self.radios.as_ref().is_some_and(|table| table.unverified)
            || self.peers.as_ref().is_some_and(|table| table.unverified)
    }

    /// When the newest thing kept here was read.
    pub fn latest_at(&self) -> Option<i64> {
        let radios = self.radios.as_ref().map(|table| table.at);
        let peers = self.peers.as_ref().map(|table| table.at);
        radios.max(peers)
    }

    /// Count one read of the peers.
    fn count(&mut self, moment: &Moment<'_>) {
        let mut runs = HashMap::new();
        for (radio, master) in moment.masters() {
            if let Some((_, peer)) = master.stations.sole() {
                let before = self
                    .runs
                    .get(radio)
                    .filter(|run| run.peer == peer)
                    .map_or(0, |run| run.reads);
                let reads = before.saturating_add(1);
                runs.insert(radio.to_string(), Run { peer, reads });
            }
        }
        // A master that had none, several or another one is not carried over:
        // that is what "running" means.
        self.runs = runs;
    }

    /// Take over what the core holds now. The same read looked at twice is
    /// one read.
    pub fn absorb(&mut self, held: Generations) {
        let seen = self.peers.as_ref().map(|table| table.at);
        let latest = held.peers.as_ref().map(|table| table.at);
        if let (Some(peers), true) = (&held.peers, latest != seen) {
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
            let before = held.peers_before.as_ref();
            if before.map(|table| table.at) != seen {
                // At least one read went by unseen, and what it said of the
                // peers cannot be known any more.
                self.runs.clear();
                if let Some(before) = before
                    && let Some(radios) = as_of(before.at)
                {
                    let peers = Some(before);
                    self.count(&Moment { radios, peers });
                }
            }
            match as_of(peers.at) {
                Some(radios) => {
                    let peers = Some(peers);
                    self.count(&Moment { radios, peers });
                }
                None => self.runs.clear(),
            }
        }
        self.radios = held.radios;
        self.peers = held.peers;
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
    pub at: i64,
    pub message: String,
}

/// Where an address was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// On no device of that world.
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
    /// radio names an address that is no radio's (`None` until then), because
    /// on a large network it is by far the largest thing here.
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
        // A failure is about the latest attempt: a read that came in since
        // has answered it.
        let answered = reads.latest_at();
        if let Some(failure) = self.failures.get(device_id)
            && answered.is_some_and(|at| at >= failure.at)
        {
            self.failures.remove(device_id);
        }
    }

    /// An attempt to read the device's radios did not work.
    pub fn failed(&mut self, device_id: &str, at: i64, message: String) {
        let answered = self.reads(device_id).and_then(Reads::latest_at);
        if self.devices.contains_key(device_id) && answered.is_none_or(|answered| answered < at) {
            self.failures
                .insert(device_id.to_string(), Failure { at, message });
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

    /// Whether they are needed: a radio does not say its own address, or a
    /// master's one peer has an address that is no radio's.
    pub fn needs_interfaces(&self) -> bool {
        if self
            .radios()
            .any(|(_, radio)| radio.mac.as_deref().and_then(Mac::parse).is_none())
        {
            return true;
        }
        let index = self.index();
        self.devices.values().any(|device| {
            self.reads(&device.id).is_some_and(|reads| {
                reads.masters().values().any(|master| {
                    master
                        .stations
                        .sole()
                        .is_some_and(|(_, mac)| !index.radios.contains_key(&(&device.world, mac)))
                })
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
            if !radios.contains(&spot) {
                radios.push(spot);
            }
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
    /// read that is not older than `at`. A station is on one master at a
    /// time, so the later read is the one to believe, and between two of the
    /// same moment there is no telling.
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
