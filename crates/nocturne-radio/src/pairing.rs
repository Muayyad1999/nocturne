//! Which radios belong together, decided from what both ends last said.
//!
//! Nothing here asks anything of anybody or keeps anything: both functions
//! look at the [`Air`] as it stands. [`standings`] says of every radio that
//! is no end of a link what it is instead, a pair to be made among the
//! answers; [`judge`] checks a link that exists against the reads. They
//! share one rule: a read that contradicts is told, and a read that is
//! missing is not a contradiction.

use std::collections::HashMap;

use nocturne_drivers::model::{Radio, RadioRole};

use crate::air::{Air, Found, Index, Reads, Spot, World, physical};
use crate::links::{EndRecord, LinkRecord, MASTER, Removed, SLAVE};
use crate::mac::Mac;

/// What a slave last said of the master it is connected to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Says {
    /// Its radio has not been read.
    Unread,
    /// It was read, and the read has nothing on the matter.
    Nothing,
    /// It is connected to nobody.
    Nobody { at: i64 },
    /// It is connected to one of these.
    To { masters: Vec<Mac>, at: i64 },
}

/// A slave names its master twice: by the `bssid` of its radio row and by
/// the one row of its peers. The two are read apart, so the later one is
/// its answer.
fn says(reads: Option<&Reads>, interface: Option<&str>) -> Says {
    let Some((reads, table, radio)) = reads.zip(interface).and_then(|(reads, interface)| {
        let radio = reads.radio(interface)?;
        Some((reads, reads.radios.as_ref()?, radio))
    }) else {
        return Says::Unread;
    };
    let mut heard: Vec<(i64, Vec<Mac>)> = Vec::new();
    if let Some(bssid) = radio.bssid.as_deref() {
        // All zeros is what a radio prints when it is connected to nobody.
        heard.push((table.at, Mac::parse(bssid).into_iter().collect()));
    }
    if let Some(peers) = &reads.peers
        && peers.unreadable == 0
    {
        let named = reads
            .peers_on(&radio.interface)
            .filter_map(|peer| Mac::parse(&peer.peer_mac));
        heard.push((peers.at, named.collect()));
    }
    let Some(at) = heard.iter().map(|(at, _)| *at).max() else {
        return Says::Nothing;
    };
    let masters: Vec<Mac> = heard
        .into_iter()
        .filter(|(heard_at, _)| *heard_at == at)
        .flat_map(|(_, masters)| masters)
        .collect();
    if masters.is_empty() {
        Says::Nobody { at }
    } else {
        Says::To { masters, at }
    }
}

/// How a sentence names whoever has this address.
fn who(air: &Air, index: &Index, world: &World, mac: Mac, reported: Option<&str>) -> String {
    match index.find(world, mac) {
        Found::At {
            device_id,
            interface,
        } => EndRecord {
            device_id: Some(device_id),
            interface,
            mac: Some(mac),
            ..EndRecord::default()
        }
        .title(air),
        _ => EndRecord {
            mac: Some(mac),
            seen_as: reported.map(str::to_string),
            ..EndRecord::default()
        }
        .title(air),
    }
}

fn device_name(air: &Air, id: &str) -> String {
    air.device(id)
        .map_or_else(|| id.to_string(), |device| device.name.clone())
}

fn names(air: &Air, ids: &[String]) -> String {
    let names: Vec<String> = ids.iter().map(|id| device_name(air, id)).collect();
    names.join(" and ")
}

/// Why a device's radios have nothing to say on the matter.
fn unread(air: &Air, device_id: &str) -> &'static str {
    let supported = air
        .device(device_id)
        .and_then(|device| air.reads_radios(device));
    let read = air
        .reads(device_id)
        .is_some_and(|reads| reads.radios.is_some());
    if supported == Some(false) {
        "its radios cannot be read"
    } else if air.failure(device_id).is_some() {
        "the last read of its radios did not work"
    } else if read {
        "which of its radios it is was not found"
    } else {
        "its radios have not been read"
    }
}

fn in_mode(radio: &Radio) -> String {
    match (radio.role, radio.mode.as_deref()) {
        (RadioRole::Other, Some(mode)) => {
            format!("is in a mode ({mode}) that is neither a master's nor a slave's")
        }
        (RadioRole::Other, None) => "is neither a master nor a slave".to_string(),
        (role, _) => format!("reads as {}", role.as_str()),
    }
}

// ---------------------------------------------------------- a link that is

/// What the latest reads say about one link.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Judgement {
    /// What contradicts it. Any of these holds the link.
    pub against: Vec<String>,
    /// What speaks for it.
    pub evidence: Vec<String>,
    /// Both ends name each other.
    pub mutual: bool,
    /// The slave says it is connected to this link's master.
    pub connected: bool,
    /// The master has more than one station now: how many, and by which read.
    pub many: Option<(u32, i64)>,
    /// What is wrong with the link without contradicting the pairing.
    pub problems: Vec<String>,
}

/// Check a link against the reads.
pub fn judge(air: &Air, index: &Index, link: &LinkRecord) -> Judgement {
    Judge {
        air,
        index,
        link,
        world: link.world(),
        out: Judgement::default(),
    }
    .run()
}

/// What one end last said of the other, and when that was read.
struct Word {
    at: i64,
    says: Verdict,
}

#[derive(PartialEq)]
enum Verdict {
    /// The two belong together.
    Yes,
    /// The link is down, which does not make it another link.
    Down(String),
    /// It belongs with somebody else.
    No(String),
}

impl Word {
    /// Whether the other end has said the opposite since. The two ends are
    /// read at different moments, and a radio can come or go in between: the
    /// later read is the one to believe, and of two at the same moment the
    /// one that does not say yes.
    fn overruled(&self, other: Option<&Word>) -> bool {
        let yes = self.says == Verdict::Yes;
        other.is_some_and(|other| match other.says == Verdict::Yes {
            true => !yes && other.at > self.at,
            false => yes && other.at >= self.at,
        })
    }
}

struct Judge<'a> {
    air: &'a Air,
    index: &'a Index<'a>,
    link: &'a LinkRecord,
    world: World,
    out: Judgement,
}

impl Judge<'_> {
    fn title(&self, end: usize) -> String {
        self.link.ends[end].title(self.air)
    }

    /// The address of an end's radio: as last read, or as the link has it.
    fn mac(&self, end: usize) -> Option<Mac> {
        let end = &self.link.ends[end];
        end.spot()
            .and_then(|spot| self.air.mac_of(&spot))
            .or(end.mac)
    }

    fn run(mut self) -> Judgement {
        self.whereabouts();
        self.radio(MASTER, RadioRole::Master);
        self.radio(SLAVE, RadioRole::Slave);
        let words = [self.registered(), self.named()];
        let mut agree = [false, false];
        for (end, word) in words.iter().enumerate() {
            let Some(word) = word else { continue };
            if word.overruled(words[1 - end].as_ref()) {
                continue;
            }
            match &word.says {
                Verdict::Yes => agree[end] = true,
                Verdict::Down(why) => self.out.problems.push(why.clone()),
                Verdict::No(why) => self.out.against.push(why.clone()),
            }
        }
        if agree[MASTER]
            && let Some(why) = self.moved_on()
        {
            agree[MASTER] = false;
            self.out.against.push(why);
        }
        self.out.mutual = agree == [true, true];
        self.out.connected = agree[SLAVE];
        self.words_for(agree, words.map(|word| word.is_some()));
        self.silence();
        self.out
    }

    /// Both devices are still there, and in one world.
    fn whereabouts(&mut self) {
        for end in &self.link.ends {
            let place = end.place(self.air);
            match end.device(self.air) {
                None if end.device_id.is_some() => self
                    .out
                    .against
                    .push(format!("{place} is no longer in the inventory")),
                Some(device) if device.world != self.world => {
                    let moved = match (&self.world, &device.world) {
                        (World::Real, _) => "is in a lab now, and this link is not",
                        (_, World::Real) => "is not in this link's lab any more",
                        _ => "is in another lab than this link",
                    };
                    self.out.against.push(format!("{place} {moved}"));
                }
                _ => {}
            }
        }
    }

    /// The radio is still the one the link was made with, in the same role.
    fn radio(&mut self, end: usize, role: RadioRole) {
        let (air, record) = (self.air, &self.link.ends[end]);
        let Some(spot) = record.spot() else {
            return;
        };
        let Some(table) = air
            .reads(&spot.device_id)
            .and_then(|reads| reads.radios.as_ref())
        else {
            return;
        };
        let Some(radio) = air.radio(&spot) else {
            // A row that does not fit the model may be the very one.
            if table.unreadable == 0 {
                self.out.against.push(format!(
                    "{} is not among the radios {} reports",
                    spot.interface,
                    record.place(air)
                ));
            }
            return;
        };
        let title = record.title(air);
        if let (Some(was), Some(is)) = (record.mac, air.mac_of(&spot))
            && was != is
        {
            self.out.against.push(format!(
                "{title} has another address than this link was made with ({is}, not {was}): \
                 the radio was replaced, or its address was changed"
            ));
        }
        if radio.role != role {
            self.out.against.push(format!(
                "{title} {}, and it is the {} of this link",
                in_mode(radio),
                role.as_str()
            ));
        }
        if radio.enabled == Some(false) {
            self.out.problems.push(format!("{title} is switched off"));
        }
    }

    /// What the master has registered.
    fn registered(&mut self) -> Option<Word> {
        let (air, master) = (self.air, self.title(MASTER));
        let spot = self.link.ends[MASTER].spot()?;
        let on = air.master(&spot)?;
        let at = on.stations.at?;
        match on.stations.count? {
            0 => Some(Word {
                at,
                says: Verdict::Down(format!("no station is registered on {master}")),
            }),
            1 => {
                let (peer, mac) = on.stations.sole()?;
                if mac == self.mac(SLAVE)? {
                    return Some(Word {
                        at,
                        says: Verdict::Yes,
                    });
                }
                let reported = peer.peer_name.as_deref();
                let other = who(air, self.index, &self.world, mac, reported);
                Some(Word {
                    at,
                    says: Verdict::No(format!(
                        "{other} is registered on {master} in place of {}",
                        self.title(SLAVE)
                    )),
                })
            }
            many => {
                // Told whatever the slave says: it is about the others.
                self.out.many = Some((many, at));
                self.out.against.push(format!(
                    "{master} serves {many} stations, and a channel change would move them all"
                ));
                None
            }
        }
    }

    /// The slave has turned up on another master since this one had it.
    /// Asked when the slave has not said so itself, as when it cannot be
    /// read.
    fn moved_on(&self) -> Option<String> {
        let master = self.link.ends[MASTER].spot()?;
        let on = self.air.master(&master)?;
        let (peer, slave) = on.stations.sole()?;
        let here = Spot::new(&master.device_id, &peer.interface);
        let other = self
            .index
            .registered_elsewhere(&self.world, slave, &here, on.stations.at?)?;
        Some(format!(
            "{} is registered on {} {}, by a read no older than that of {}",
            self.title(SLAVE),
            device_name(self.air, &other.device_id),
            other.interface,
            self.title(MASTER)
        ))
    }

    /// Which master the slave names.
    fn named(&self) -> Option<Word> {
        let slave = &self.link.ends[SLAVE];
        let reads = slave.device_id.as_deref().and_then(|id| self.air.reads(id));
        match says(reads, slave.interface.as_deref()) {
            Says::Unread | Says::Nothing => None,
            Says::Nobody { at } => Some(Word {
                at,
                says: Verdict::Down(format!("{} is connected to no master", self.title(SLAVE))),
            }),
            Says::To { masters, at } if masters.contains(&self.mac(MASTER)?) => Some(Word {
                at,
                says: Verdict::Yes,
            }),
            Says::To { masters, at } => {
                let other = who(self.air, self.index, &self.world, masters[0], None);
                Some(Word {
                    at,
                    says: Verdict::No(format!(
                        "{} is connected to {other}, not to {}",
                        self.title(SLAVE),
                        self.title(MASTER)
                    )),
                })
            }
        }
    }

    /// Put into words what speaks for the link, and why the other end does
    /// not when only one does. `spoke`: which ends have said anything of the
    /// matter.
    fn words_for(&mut self, [registered, named]: [bool; 2], spoke: [bool; 2]) {
        let (master, slave) = (self.title(MASTER), self.title(SLAVE));
        let evidence = &mut self.out.evidence;
        if registered {
            evidence.push(format!("{slave} is the one station registered on {master}"));
        }
        if named {
            evidence.push(format!("{slave} says it is connected to {master}"));
        }
        let end = match [registered, named] {
            [true, false] => SLAVE,
            [false, true] => MASTER,
            _ => return,
        };
        let silent = &self.link.ends[end];
        let place = silent.place(self.air);
        let read = silent.spot().and_then(|spot| self.air.radio(&spot));
        let why = match silent.device(self.air) {
            None => format!("{place} is not in the inventory"),
            Some(device) if read.is_none() => {
                format!("{place}: {}", unread(self.air, &device.id))
            }
            Some(_) if spoke[end] => format!("{place} was read earlier, and said otherwise then"),
            Some(_) if end == MASTER => {
                format!("{place}: what is registered on it is not known")
            }
            Some(_) => format!("{place} does not say who it is connected to"),
        };
        evidence.push(format!("seen from one end only: {why}"));
    }

    /// A device that does not answer, or whose last read did not work.
    fn silence(&mut self) {
        for end in &self.link.ends {
            let Some(device) = end.device(self.air) else {
                continue;
            };
            if device.reachable == Some(false) {
                self.out
                    .problems
                    .push(format!("{} does not answer", device.name));
            }
            if let Some(failure) = self.air.failure(&device.id) {
                self.out.problems.push(format!(
                    "the last read of {} did not work: {}",
                    device.name, failure.message
                ));
            }
        }
    }
}

// ------------------------------------------------------- the other radios

/// The link a radio is an end of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub id: String,
    pub title: String,
}

/// Which radios are ends of links already, by place and by address.
#[derive(Clone, Debug, Default)]
pub struct Taken {
    spots: HashMap<Spot, Owner>,
    addresses: HashMap<(World, Mac), Owner>,
}

impl Taken {
    pub fn by<'a>(air: &Air, links: impl Iterator<Item = &'a LinkRecord>) -> Taken {
        let mut taken = Taken::default();
        for link in links {
            taken.add(air, link);
        }
        taken
    }

    pub fn add(&mut self, air: &Air, link: &LinkRecord) {
        let owner = Owner {
            id: link.id.clone(),
            title: link.title(air),
        };
        for end in &link.ends {
            if let Some(spot) = end.spot() {
                self.spots.insert(spot, owner.clone());
            }
            if let Some(mac) = end.mac {
                self.addresses.insert((link.world(), mac), owner.clone());
            }
        }
    }

    pub fn spot(&self, spot: &Spot) -> Option<&Owner> {
        self.spots.get(spot)
    }

    pub fn address(&self, world: &World, mac: Mac) -> Option<&Owner> {
        self.addresses.get(&(world.clone(), mac))
    }

    /// The link that has the radio of this end.
    pub fn end(&self, world: &World, end: &EndRecord) -> Option<&Owner> {
        let by_place = end.spot().and_then(|spot| self.spot(&spot));
        by_place.or_else(|| self.address(world, end.mac?))
    }
}

/// Where the radio with this address is. A device can have the address on an
/// interface that is no radio (a bridge takes the address of one of its
/// ports); it is then on that device, and which of its radios it is has not
/// been read.
pub fn place(air: &Air, index: &Index, world: &World, mac: Mac) -> Found {
    let found = index.find(world, mac);
    let Found::At {
        device_id,
        interface: Some(interface),
    } = &found
    else {
        return found;
    };
    let radios = air.reads(device_id).and_then(|reads| reads.radios.as_ref());
    match radios {
        Some(table) if table.rows.iter().all(|radio| radio.interface != *interface) => Found::At {
            device_id: device_id.clone(),
            interface: None,
        },
        _ => found,
    }
}

/// The name an end's radio goes by at the other end.
pub fn reported(air: &Air, link: &LinkRecord, end: usize) -> Option<String> {
    let mac = link.ends[end].mac?;
    let at = link.ends[1 - end].spot()?;
    air.reads(&at.device_id)?
        .peers_on(&at.interface)
        .find(|peer| Mac::parse(&peer.peer_mac) == Some(mac))
        .and_then(|peer| peer.peer_name.clone())
}

/// Two radios that belong together and are no link yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub world: World,
    pub ends: [EndRecord; 2],
    pub reads: u32,
}

/// What a radio that is no end of a link is.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// Its one peer is known and all that pairing asks is met.
    Pair(Box<Pair>),
    /// A master with several peers, which this feature does not manage.
    Sector { stations: u32 },
    /// Neither, for this reason.
    Alone { why: String },
}

/// One radio and what it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Stand {
    pub spot: Spot,
    pub role: RadioRole,
    pub standing: Standing,
}

/// What pairing has to know beside the reads.
pub struct Rules<'a> {
    pub taken: &'a Taken,
    pub removed: &'a [Removed],
    /// How many reads running make a pair.
    pub reads: u32,
}

/// Every radio that is no end of a link, and every master with several
/// stations whether it is one or not.
pub fn standings(air: &Air, index: &Index, rules: &Rules) -> Vec<Stand> {
    let mut found = Vec::new();
    for device in air.devices.values() {
        let Some(reads) = air.reads(&device.id) else {
            continue;
        };
        for (on, master) in reads.masters() {
            let spot = Spot::new(&device.id, &master.radio.interface);
            let linked = master.interfaces.iter().any(|interface| {
                rules
                    .taken
                    .spot(&Spot::new(&device.id, interface))
                    .is_some()
            });
            let several = master.stations.count.filter(|count| *count > 1);
            let standing = match several {
                Some(stations) => Standing::Sector { stations },
                None if linked => continue,
                // An access point drawn on top of another radio, with nobody
                // on it, is not a radio anybody is looking for.
                None if physical(master.radio) != master.radio.interface
                    && master.stations.count == Some(0) =>
                {
                    continue;
                }
                None => {
                    let seeking = Seeking {
                        air,
                        index,
                        rules,
                        world: &device.world,
                        device_id: &device.id,
                    };
                    match seeking.pair(on, &master.stations, master.radio) {
                        Ok(pair) => Standing::Pair(Box::new(pair)),
                        Err(why) => Standing::Alone { why },
                    }
                }
            };
            found.push(Stand {
                spot,
                role: RadioRole::Master,
                standing,
            });
        }
        let radios = reads.radios.iter().flat_map(|table| &table.rows);
        for radio in radios.filter(|radio| radio.role != RadioRole::Master) {
            let spot = Spot::new(&device.id, &radio.interface);
            if rules.taken.spot(&spot).is_some() {
                continue;
            }
            let why = if radio.enabled == Some(false) {
                "it is switched off".to_string()
            } else if radio.role == RadioRole::Slave {
                waiting(air, index, &device.world, &spot)
            } else {
                format!("it {}", in_mode(radio))
            };
            found.push(Stand {
                spot,
                role: radio.role,
                standing: Standing::Alone { why },
            });
        }
    }
    found
}

/// Why a slave is in no link. A link is only ever made from what a master
/// has registered, so the reason is with its master.
fn waiting(air: &Air, index: &Index, world: &World, spot: &Spot) -> String {
    let masters = match says(air.reads(&spot.device_id), Some(&spot.interface)) {
        Says::Unread | Says::Nothing => {
            return "it does not say which master it is connected to".to_string();
        }
        Says::Nobody { .. } => return "it is connected to no master".to_string(),
        Says::To { masters, .. } => masters,
    };
    let master = masters[0];
    let title = who(air, index, world, master, None);
    let reason = match index.find(world, master) {
        Found::Nowhere => {
            "which is not in the inventory: name both ends by hand to follow this link"
        }
        Found::Several(_) => "an address several devices of the inventory have",
        Found::At {
            device_id,
            interface,
        } => {
            let on = interface
                .as_deref()
                .and_then(|interface| air.master(&Spot::new(&device_id, interface)));
            match on {
                Some(on) if on.stations.count.is_some_and(|count| count > 1) => {
                    "which serves several stations"
                }
                Some(_) => "which has not been paired with it",
                None => {
                    let why = unread(air, &device_id);
                    return format!("it is connected to {title}: {why}");
                }
            }
        }
    };
    format!("it is connected to {title}, {reason}")
}

/// The search for the other end of one master.
struct Seeking<'a> {
    air: &'a Air,
    index: &'a Index<'a>,
    rules: &'a Rules<'a>,
    world: &'a World,
    device_id: &'a str,
}

impl Seeking<'_> {
    /// The pair this master makes, or why it makes none.
    fn pair(
        &self,
        physical: &str,
        stations: &crate::air::Stations,
        radio: &Radio,
    ) -> Result<Pair, String> {
        if radio.enabled == Some(false) {
            return Err("it is switched off".to_string());
        }
        match stations.count {
            None => return Err(self.not_counted()),
            Some(0) => return Err("no station is registered on it".to_string()),
            Some(_) => {}
        }
        let (peer, mac) = stations
            .sole()
            .ok_or("one station is registered on it, and which one was not read")?;
        let spot = Spot::new(self.device_id, &peer.interface);
        let station = who(
            self.air,
            self.index,
            self.world,
            mac,
            peer.peer_name.as_deref(),
        );
        if self
            .rules
            .removed
            .iter()
            .any(|removed| removed.is(&spot, mac))
        {
            return Err(format!(
                "a person removed its link with {station}: save it by hand to have it back"
            ));
        }
        if let Some(link) = self.rules.taken.address(self.world, mac) {
            let link = &link.title;
            return Err(format!("its station, {station}, is an end of {link}"));
        }
        let slave = self.other_end(mac, &station)?;
        let slave = EndRecord {
            mac: Some(mac),
            seen_as: peer.peer_name.clone(),
            ..slave
        };
        let at = stations.at.unwrap_or(i64::MIN);
        if let Some(other) = self.index.registered_elsewhere(self.world, mac, &spot, at) {
            return Err(format!(
                "its station, {station}, is registered on {} {} as well",
                device_name(self.air, &other.device_id),
                other.interface
            ));
        }
        let address = self.air.mac_of(&spot);
        self.agreed(&slave, address, at, &station)?;
        let reads = self
            .air
            .reads(self.device_id)
            .map_or(0, |reads| reads.reads_running(physical, mac));
        if reads < self.rules.reads {
            return Err(format!(
                "{station} has been its one station on {reads} of the {} reads running that make a link",
                self.rules.reads
            ));
        }
        let device = self.air.device(self.device_id);
        let master = EndRecord {
            device_id: Some(self.device_id.to_string()),
            device_name: device.map(|device| device.name.clone()),
            interface: Some(peer.interface.clone()),
            mac: address,
            seen_as: self.known_as(&slave, address),
            ..EndRecord::default()
        };
        Ok(Pair {
            world: self.world.clone(),
            ends: [master, slave],
            reads,
        })
    }

    fn not_counted(&self) -> String {
        let peers = self
            .air
            .reads(self.device_id)
            .and_then(|reads| reads.peers.as_ref());
        match peers {
            Some(_) => "what is registered on it could not be read whole".to_string(),
            None => "what is registered on it has not been read".to_string(),
        }
    }

    /// The device and the interface the station's address is on.
    fn other_end(&self, mac: Mac, station: &str) -> Result<EndRecord, String> {
        let (device_id, interface) = match place(self.air, self.index, self.world, mac) {
            // Not in the inventory: a link all the same, with one end that
            // is an address and a name.
            Found::Nowhere => return Ok(EndRecord::default()),
            Found::Several(devices) => {
                return Err(format!(
                    "its station's address, {mac}, is on several devices: {}",
                    names(self.air, &devices)
                ));
            }
            Found::At {
                device_id,
                interface,
            } => (device_id, interface),
        };
        if device_id == self.device_id {
            return Err(format!("its station, {station}, is on the same device"));
        }
        if let Some(interface) = &interface {
            let spot = Spot::new(&device_id, interface);
            if let Some(link) = self.rules.taken.spot(&spot) {
                let link = &link.title;
                return Err(format!("its station, {station}, is an end of {link}"));
            }
            if let Some(radio) = self.air.radio(&spot)
                && radio.role != RadioRole::Slave
            {
                return Err(format!("its station, {station}, {}", in_mode(radio)));
            }
        }
        Ok(EndRecord {
            device_name: Some(device_name(self.air, &device_id)),
            device_id: Some(device_id),
            interface,
            ..EndRecord::default()
        })
    }

    /// The station does not say that it is connected to somebody else.
    fn agreed(
        &self,
        slave: &EndRecord,
        master: Option<Mac>,
        at: i64,
        station: &str,
    ) -> Result<(), String> {
        let reads = slave.device_id.as_deref().and_then(|id| self.air.reads(id));
        let Says::To {
            masters,
            at: said_at,
        } = says(reads, slave.interface.as_deref())
        else {
            return Ok(());
        };
        match master {
            Some(master) if !masters.contains(&master) && said_at >= at => {
                let other = who(self.air, self.index, self.world, masters[0], None);
                Err(format!(
                    "its station, {station}, says it is connected to {other}"
                ))
            }
            _ => Ok(()),
        }
    }

    /// The name the slave has for this master.
    fn known_as(&self, slave: &EndRecord, master: Option<Mac>) -> Option<String> {
        let reads = self.air.reads(slave.device_id.as_deref()?)?;
        let master = master?;
        reads
            .peers_on(slave.interface.as_deref()?)
            .find(|peer| Mac::parse(&peer.peer_mac) == Some(master))
            .and_then(|peer| peer.peer_name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::air::Generations;
    use crate::air::tests::{A, B, C, mac, network, peer, radio, table};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn link(master: (&str, &str), slave: (&str, &str)) -> LinkRecord {
        let end = |(device, address): (&str, &str)| EndRecord {
            device_id: Some(device.to_string()),
            interface: Some("wlan1".to_string()),
            mac: Some(mac(address)),
            ..EndRecord::default()
        };
        LinkRecord::new(&World::Real, [end(master), end(slave)], 1)
    }

    /// `TOWER` read at one moment with these stations, and `HOUSE` at
    /// another, connected to one of these.
    fn read(tower: (i64, &[&str]), house: Option<(i64, &str)>) -> Air {
        let mut air = network(&["TOWER", "HOUSE", "OTHER"]);
        let stations = tower.1.iter().map(|mac| peer("wlan1", mac)).collect();
        air.absorb(
            "TOWER",
            Generations {
                radios: Some(table(tower.0, vec![radio("wlan1", "master", A)])),
                peers: Some(table(tower.0, stations)),
                ..Generations::default()
            },
        );
        if let Some((at, master)) = house {
            let mut slave = radio("wlan1", "slave", B);
            slave["bssid"] = json!(master);
            air.absorb(
                "HOUSE",
                Generations {
                    radios: Some(table(at, vec![slave])),
                    ..Generations::default()
                },
            );
        }
        air
    }

    fn judged(air: &Air) -> Judgement {
        judge(air, &air.index(), &link(("TOWER", A), ("HOUSE", B)))
    }

    #[test]
    fn of_two_ends_that_disagree_the_later_read_is_believed() {
        const NOBODY: &str = "00:00:00:00:00:00";
        // The slave went to another master after the first was read.
        let left = judged(&read((5, &[B]), Some((9, C))));
        assert_eq!(
            left.against,
            [format!(
                "HOUSE wlan1 is connected to {C}, not to TOWER wlan1"
            )]
        );
        assert!(!left.mutual && !left.connected);
        // It came back, and has not been read since.
        let back = judged(&read((9, &[B]), Some((5, C))));
        assert_eq!((&back.against, &back.problems), (&vec![], &vec![]));
        assert!(!back.mutual, "but it has not said so");
        // Read at one moment there is no telling, so nothing is assumed.
        assert_eq!(judged(&read((5, &[B]), Some((5, C)))).against.len(), 1);

        // The same for a link that is down.
        let down = judged(&read((9, &[]), Some((5, A))));
        assert_eq!(down.against, Vec::<String>::new());
        assert_eq!(down.problems, ["no station is registered on TOWER wlan1"]);
        let up = judged(&read((5, &[]), Some((9, A))));
        assert_eq!(up.problems, Vec::<String>::new());
        assert!(up.connected);
        let gone = judged(&read((5, &[B]), Some((9, NOBODY))));
        assert_eq!(gone.problems, ["HOUSE wlan1 is connected to no master"]);

        // Several stations are told whatever the slave says of itself.
        let many = judged(&read((5, &[B, C]), Some((9, A))));
        assert_eq!(many.many, Some((2, 5)));
        assert_eq!(many.against.len(), 1);
    }

    #[test]
    fn an_end_that_was_not_read_neither_confirms_nor_contradicts() {
        let one = judged(&read((5, &[B]), None));
        assert_eq!((&one.against, &one.problems), (&vec![], &vec![]));
        assert!(!one.mutual);
        assert_eq!(
            one.evidence,
            [
                "HOUSE wlan1 is the one station registered on TOWER wlan1",
                "seen from one end only: HOUSE: its radios have not been read",
            ]
        );
        let both = judged(&read((5, &[B]), Some((6, A))));
        assert!(both.mutual);
        assert_eq!(both.evidence.len(), 2);
    }

    #[test]
    fn a_station_is_on_one_master_at_a_time() {
        let registered_too = |at: i64| {
            let mut air = read((5, &[B]), None);
            air.absorb(
                "OTHER",
                Generations {
                    radios: Some(table(at, vec![radio("wlan1", "master", C)])),
                    peers: Some(table(at, vec![peer("wlan1", B)])),
                    ..Generations::default()
                },
            );
            judged(&air).against
        };
        assert_eq!(registered_too(4), Vec::<String>::new(), "before");
        assert_eq!(
            registered_too(6),
            [
                "HOUSE wlan1 is registered on OTHER wlan1, by a read no older than that of TOWER wlan1"
            ]
        );
    }
}
