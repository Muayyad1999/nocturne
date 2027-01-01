//! When two sightings are one thing.
//!
//! A thing is not an address: an address goes from one box to the next, and a
//! box has several. Two sightings are one thing when they share a key that
//! nothing else shows, the strongest key first. Name, model and address alone
//! are none.
//!
//! What a key is worth is found out by comparing: whole product lines leave
//! the works with one SSH key, one certificate or one ONVIF number. A key that
//! stands on more than one MAC address, or beside two serial numbers, joins
//! nothing; it is given back as a trace of who built them.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::certainty::FRESH_MS;
use crate::claims::is_one_answer;
use crate::finder::mac;
use crate::identity::{Identity, Word};
use crate::observation::{Observation, State};
use crate::packs::Packs;
use crate::spelling::plain;

/// Everything seen of something over one way, before anybody knows what else
/// was seen of the same thing.
#[derive(Clone, Copy, Debug)]
pub struct Sighting<'a> {
    /// Its MAC address by a switch, a router or a lease; not by its own word.
    pub mac: Option<&'a str>,
    /// The network it stands in. A private MAC address and a name are worth
    /// something only within one.
    pub network: &'a str,
    /// The lab it belongs to, as the core says it: `Device::network()` of the
    /// device that saw it, and nothing for the real network. What is simulated
    /// is never joined with what is real.
    pub lab: Option<&'a str>,
    pub seen: &'a [Observation],
}

/// What a thing is known again by, the strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyKind {
    /// Maker and serial number.
    Serial,
    /// Its ONVIF number, with the serial number or the MAC address beside it:
    /// alone it is the same in whole product lines.
    Onvif,
    /// The chassis it names to its neighbours.
    Chassis,
    Mac,
    SnmpEngine,
    Smb,
    SshKey,
    TlsKey,
    HostName,
}

impl KeyKind {
    /// What a person calls it.
    pub fn name(self) -> &'static str {
        match self {
            KeyKind::Serial => "serial number",
            KeyKind::Onvif => "ONVIF number",
            KeyKind::Chassis => "chassis",
            KeyKind::Mac => "MAC address",
            KeyKind::SnmpEngine => "SNMP engine",
            KeyKind::Smb => "file sharing number",
            KeyKind::SshKey => "SSH key",
            KeyKind::TlsKey => "certificate",
            KeyKind::HostName => "name",
        }
    }
}

/// One key of one sighting. `text` is what has to be the same, with the
/// network or the lab in it where the key holds only there; it is made to be
/// compared and stored, `shown` to be read.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Key {
    pub kind: KeyKind,
    pub text: String,
    pub shown: String,
}

/// One thing, and by what its sightings were joined. Kept, so that a person
/// can see it and take it back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Thing {
    /// Places in the list that was given.
    pub sightings: Vec<usize>,
    pub by: Vec<Key>,
}

/// What came out of comparing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub things: Vec<Thing>,
    /// Keys that several things show, and how many of them: no key of a thing
    /// but a trace of who built them.
    pub common: Vec<(Key, usize)>,
}

/// The addresses routers share among each other: they move from box to box
/// within a second and are no box's own.
const SHARED_MACS: &[&str] = &[
    // VRRP for IPv4 and for IPv6 (RFC 5798); CARP uses the first as well.
    "00:00:5e:00:01:",
    "00:00:5e:00:02:",
    // HSRP (RFC 2281), its second version, and that for IPv6.
    "00:00:0c:07:ac:",
    "00:00:0c:9f:f",
    "00:05:73:a0:0",
    // GLBP.
    "00:07:b4:00:",
];

/// Names that come with a system and that nobody gave.
const COMMON_NAMES: &[&str] = &[
    "localhost",
    "localdomain",
    "android",
    "iphone",
    "ipad",
    "camera",
    "ipcamera",
    "ipc",
    "nvr",
    "dvr",
    "xvr",
    "cctv",
    "printer",
    "router",
    "switch",
    "gateway",
    "unknown",
    "none",
    "host",
    "device",
    "openwrt",
    "ubnt",
    "lwip",
    "esp32",
    "routeros",
    "fritz",
    "system name",
    "ubuntu",
    "debian",
    "raspberrypi",
];

/// Fields in which a thing states its own MAC address.
const OWN_MACS: &[&str] = &[
    "maker.mac",
    "mndp.mac",
    "onvif.scope.mac",
    "mdns.txt.mac",
    "netbios.mac",
    "snmp.engine_mac",
    "told.mac",
    "lldp.chassis",
];

/// Every key of one sighting, the strongest first. `identity` is the one
/// worked out from the same observations.
pub fn keys(packs: &Packs, sighting: &Sighting<'_>, identity: &Identity, now: i64) -> Vec<Key> {
    let mut keys = BTreeSet::new();
    // Both worlds are named, so that no name of a network can look like a lab.
    let world = sighting
        .lab
        .map_or("real/".to_owned(), |lab| format!("lab {lab}/"));
    let mut add = |kind, text: String, shown: &str| {
        keys.insert(Key {
            kind,
            text: format!("{world}{text}"),
            shown: shown.to_owned(),
        });
    };
    let last = sighting.seen.iter().map(|seen| seen.at).max();
    let is_fresh = last.is_none_or(|last| now.saturating_sub(last) <= FRESH_MS);

    let macs = macs_of(sighting);
    for mac in &macs {
        if !is_private(mac) {
            add(KeyKind::Mac, mac.clone(), mac);
        } else if is_fresh {
            // A telephone makes itself a new one for every network and, in
            // time, for the same network.
            add(KeyKind::Mac, format!("{}/{mac}", sighting.network), mac);
        }
    }

    // A serial number is unique with its maker beside it, and only as far as
    // it is certain: a recorder's old list names the camera before this one.
    let serials: &[String] = if identity.serial.word >= Word::Sure {
        identity.serial.values()
    } else {
        &[]
    };
    for said in [&identity.builder, &identity.brand] {
        if let [maker] = said.values()
            && said.word >= Word::Likely
        {
            for serial in serials {
                let text = format!("{}/{}", plain(maker), letters(serial));
                add(KeyKind::Serial, text, serial);
            }
        }
    }

    // A router nobody named calls itself as its maker is called, a radio as its
    // model is, and so does the next one.
    let is_everybodys = |low: &str| {
        let host = low.split('.').next().unwrap_or_default();
        COMMON_NAMES.contains(&host)
            || packs.maker_of(host).is_some()
            || (identity.model.values().iter()).any(|model| letters(model) == letters(low))
    };

    // What a switch or a router read of it counts as if the thing had said it
    // (`Asked::Told`): its chassis and its name reach nobody else.
    let said = |seen: &&Observation| seen.state == State::Value;
    for seen in sighting.seen.iter().filter(said) {
        let Some(text) = seen.value.as_str().map(str::trim) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let low = text.to_lowercase();
        match seen.field.as_str() {
            "onvif.endpoint" => {
                for with in serials.iter().map(|serial| letters(serial)).chain(
                    macs.iter()
                        .filter(|mac| !is_private(mac))
                        .map(|mac| mac.replace(':', "")),
                ) {
                    add(KeyKind::Onvif, format!("{low}/{with}"), text);
                }
            }
            // A telephone gives the address it has here, and before it has one
            // 0.0.0.0. That is no more its own than any other address.
            "lldp.chassis"
                if mac(text).is_none()
                    && low.parse::<IpAddr>().is_err()
                    && !is_everybodys(&low) =>
            {
                add(KeyKind::Chassis, low, text);
            }
            "snmp.engine_id" if is_own_engine(text) => add(KeyKind::SnmpEngine, low, text),
            "smb.guid" if !is_one_letter(text) => add(KeyKind::Smb, low, text),
            "ssh.key" => add(KeyKind::SshKey, text.to_owned(), text),
            "tls.sha256" => add(KeyKind::TlsKey, letters(text), text),
            "dhcp.host_name" | "mdns.host" | "netbios.name" | "lldp.system_name"
            | "cdp.system_name" | "snmp.sys_name" => {
                // The name without its domain: one source says it with, the
                // next without. What the name server says (`dns.reverse`) is no
                // name of the thing but of its address, and the next box at
                // that address inherits it.
                let host = low.split('.').next().unwrap_or_default();
                let is_address = host.bytes().all(|byte| byte.is_ascii_digit());
                if host.len() >= 3 && !is_address && !is_everybodys(&low) {
                    let text = format!("{}/{host}", sighting.network);
                    add(KeyKind::HostName, text, host);
                }
            }
            _ => {}
        }
    }
    keys.into_iter().collect()
}

/// Puts the sightings together that are one thing. `apart` are pairs a person
/// said are two; that stands before every key. The order of the sightings
/// changes nothing but the numbers they are called by.
pub fn things(
    packs: &Packs,
    sightings: &[Sighting<'_>],
    apart: &[(usize, usize)],
    now: i64,
) -> Joined {
    let mut who: BTreeMap<Key, BTreeSet<usize>> = BTreeMap::new();
    for (at, sighting) in sightings.iter().enumerate() {
        let identity = packs.identify(sighting.seen, now);
        for key in keys(packs, sighting, &identity, now) {
            // The same key may be written in two ways. One is shown, and which
            // one must not hang on who came first.
            let same = who
                .range(bare(&key)..)
                .next()
                .map(|(known, _)| known.clone())
                .filter(|known| known.kind == key.kind && known.text == key.text);
            let mut places = same
                .as_ref()
                .and_then(|known| who.remove(known))
                .unwrap_or_default();
            places.insert(at);
            who.insert(same.map_or(key.clone(), |known| known.min(key)), places);
        }
    }

    let mut groups = Groups::new(sightings.len());
    let mut common = Vec::new();
    // MAC addresses go first although they are not the strongest: whether
    // another key is worth anything is told by the addresses it stands on.
    let macs = who.iter().filter(|(key, _)| key.kind == KeyKind::Mac);
    for (key, places) in macs {
        if places.len() > 1 && !groups.parts_any(places, apart) {
            groups.join(places, key);
        }
    }
    // What a group shows of a kind that only one thing can have.
    let mut macs: HashMap<usize, BTreeSet<&str>> = HashMap::new();
    let mut serials: HashMap<usize, BTreeSet<&str>> = HashMap::new();
    for (key, places) in &who {
        let list = match key.kind {
            KeyKind::Mac => &mut macs,
            KeyKind::Serial => &mut serials,
            _ => continue,
        };
        for at in places {
            list.entry(*at).or_default().insert(&key.text);
        }
    }
    for (key, places) in who.iter().filter(|(key, _)| key.kind != KeyKind::Mac) {
        let members = groups.all_with(places);
        let distinct: BTreeSet<usize> = places.iter().map(|at| groups.of(*at)).collect();
        if distinct.len() < 2 {
            continue;
        }
        let with_mac: BTreeSet<usize> = members
            .iter()
            .filter(|at| macs.contains_key(at))
            .map(|at| groups.of(*at))
            .collect();
        if with_mac.len() > 1 {
            common.push((key.clone(), with_mac.len()));
            continue;
        }
        let numbers = serial_groups(&members, &serials);
        if key.kind != KeyKind::Serial && numbers > 1 {
            common.push((key.clone(), numbers));
            continue;
        }
        if !groups.parts_any(places, apart) {
            groups.join(places, key);
        }
    }
    Joined {
        things: groups.things(),
        common,
    }
}

/// The same key with the smallest text to show, to find it in the map.
fn bare(key: &Key) -> Key {
    Key {
        shown: String::new(),
        ..key.clone()
    }
}

/// How many things the serial numbers of these sightings speak of. One serial
/// number stands under the brand and under the builder; sightings that share
/// either are one.
fn serial_groups(members: &BTreeSet<usize>, serials: &HashMap<usize, BTreeSet<&str>>) -> usize {
    // The group each number is in, by the place of another in this list; who
    // points at himself is the head of a group. Comparing every sighting with
    // every group took ten seconds for 20,000 behind one certificate.
    let mut heads: Vec<usize> = Vec::new();
    let mut known: HashMap<&str, usize> = HashMap::new();
    let head_of = |heads: &mut Vec<usize>, mut at: usize| {
        while heads[at] != at {
            heads[at] = heads[heads[at]];
            at = heads[at];
        }
        at
    };
    for own in members.iter().filter_map(|at| serials.get(at)) {
        let mut first = None;
        for number in own {
            let at = *known.entry(number).or_insert_with(|| {
                heads.push(heads.len());
                heads.len() - 1
            });
            let head = head_of(&mut heads, at);
            let first = *first.get_or_insert(head);
            heads[head] = head_of(&mut heads, first);
        }
    }
    (0..heads.len()).filter(|at| heads[*at] == *at).count()
}

fn macs_of(sighting: &Sighting<'_>) -> BTreeSet<String> {
    let own = sighting
        .seen
        .iter()
        .filter(|seen| seen.state == State::Value && OWN_MACS.contains(&seen.field.as_str()))
        .filter(|seen| seen.source() != "told" || is_connected(sighting.seen, seen))
        // A device with several lists them all in one answer.
        .flat_map(Observation::texts);
    sighting
        .mac
        .map(Cow::Borrowed)
        .into_iter()
        .chain(own)
        .filter_map(|text| mac(&text))
        .filter(|mac| !SHARED_MACS.iter().any(|shared| mac.starts_with(shared)))
        .collect()
}

/// Whether an SNMP engine number tells one box from the next. RFC 3411 puts the
/// maker in front and, in the fifth byte, what follows: an address, which moves
/// on to the next box, or something of its own. RouterOS sends the front alone
/// unless somebody fills in the rest, so all of them have the same number.
fn is_own_engine(text: &str) -> bool {
    /// The digits of the maker and of the byte that says what follows.
    const FRONT: usize = 10;
    let digits = letters(text.trim_start_matches("0x"));
    let Some((front, own)) = digits.split_at_checked(FRONT) else {
        return false;
    };
    let in_this_form = front.starts_with(['8', '9', 'a', 'b', 'c', 'd', 'e', 'f']);
    let is_address = in_this_form && matches!(&front[8..], "01" | "02");
    !is_address && own.chars().any(|digit| digit != '0')
}

/// Whether it is one letter over and over: a number nobody filled in.
fn is_one_letter(text: &str) -> bool {
    let text = letters(text);
    text.chars().all(|letter| text.starts_with(letter))
}

/// What a list says of another device holds while the same list says in the
/// same answer that the device is connected, and until it says something
/// newer: a channel gets another camera.
fn is_connected(all: &[Observation], told: &Observation) -> bool {
    let newest = |field: &str| {
        all.iter()
            .filter(|seen| seen.field == field && seen.via == told.via)
            .filter(|seen| seen.state == State::Value)
            .map(|seen| seen.at)
            .max()
    };
    let last = newest("told.connected");
    newest(&told.field) == Some(told.at)
        && all.iter().any(|seen| {
            seen.field == "told.connected"
                && seen.via == told.via
                && Some(seen.at) == last
                && seen.is_true()
                && is_one_answer(seen, told)
        })
}

/// Whether an address was made up by the thing itself: the second bit of its
/// first byte, in letters a second digit of 2, 6, a or e.
fn is_private(mac: &str) -> bool {
    matches!(mac.as_bytes().get(1), Some(b'2' | b'6' | b'a' | b'e'))
}

fn letters(text: &str) -> String {
    text.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Which sightings are together so far.
struct Groups {
    /// The group each sighting is in, by the first sighting of the group.
    of: Vec<usize>,
    members: BTreeMap<usize, BTreeSet<usize>>,
    by: BTreeMap<usize, BTreeSet<Key>>,
}

impl Groups {
    fn new(count: usize) -> Groups {
        Groups {
            of: (0..count).collect(),
            members: (0..count).map(|at| (at, BTreeSet::from([at]))).collect(),
            by: BTreeMap::new(),
        }
    }

    fn of(&self, at: usize) -> usize {
        self.of[at]
    }

    /// Everybody in the groups these are in.
    fn all_with(&self, places: &BTreeSet<usize>) -> BTreeSet<usize> {
        places
            .iter()
            .map(|at| self.of(*at))
            .collect::<BTreeSet<_>>()
            .iter()
            .flat_map(|group| self.members[group].iter().copied())
            .collect()
    }

    /// Whether joining these would put two together that a person keeps apart.
    fn parts_any(&self, places: &BTreeSet<usize>, apart: &[(usize, usize)]) -> bool {
        if apart.is_empty() {
            return false;
        }
        let members = self.all_with(places);
        apart
            .iter()
            .any(|(a, b)| members.contains(a) && members.contains(b))
    }

    fn join(&mut self, places: &BTreeSet<usize>, key: &Key) {
        let members = self.all_with(places);
        let Some(first) = members.first().copied() else {
            return;
        };
        let mut by = BTreeSet::from([key.clone()]);
        for at in &members {
            let old = std::mem::replace(&mut self.of[*at], first);
            self.members.remove(&old);
            by.extend(self.by.remove(&old).unwrap_or_default());
        }
        self.members.insert(first, members);
        self.by.insert(first, by);
    }

    fn things(mut self) -> Vec<Thing> {
        std::mem::take(&mut self.members)
            .into_iter()
            .map(|(first, members)| Thing {
                sightings: members.into_iter().collect(),
                by: self
                    .by
                    .remove(&first)
                    .unwrap_or_default()
                    .into_iter()
                    .collect(),
            })
            .collect()
    }
}
