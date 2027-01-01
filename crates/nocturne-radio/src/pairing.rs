//! Which radios belong together, decided from what both ends last said.
//!
//! Nothing here asks anything of anybody or keeps anything: both functions
//! look at the [`Air`] as it stands. [`standings`] says of every radio that
//! is no end of a link what it is instead, a pair to be made among the
//! answers; [`judge`] checks a link that exists against the reads. They
//! share two rules. A read that contradicts is told, and a read that is
//! missing is not a contradiction. And what speaks against a pair counts
//! until as many reads as make a pair have borne it out anew: two ends that
//! go on contradicting each other would otherwise be believed in turn, each
//! at its own read.

use std::collections::HashMap;

use nocturne_drivers::model::{Radio, RadioPeer, RadioRole};

use crate::air::{Air, Found, Index, Master, Reads, Says, Spot, World, physical};
use crate::links::{EndRecord, LinkRecord, MASTER, Removed, SLAVE};
use crate::mac::Mac;
use crate::text::one_line;

/// What the slave at an end last said of its master.
fn says(air: &Air, slave: &EndRecord) -> Says {
    let reads = slave.device_id.as_deref().and_then(|id| air.reads(id));
    reads
        .zip(slave.interface.as_deref())
        .map_or(Says::Unread, |(reads, interface)| reads.says(interface))
}

/// The first of the latest reads running that bear a master and its one
/// station out, going back no further than as many as make a pair. What
/// contradicts the two counts unless it is older than that.
fn borne_out_since(reads: &Reads, radio: &str, station: Mac, enough: u32) -> Option<i64> {
    let running = reads.serving(radio, station);
    let first = running.len().saturating_sub(enough as usize);
    running.get(first).copied()
}

/// What the radio that printed this row calls the one it is about.
fn called(peer: &RadioPeer) -> Option<String> {
    one_line(peer.peer_name.as_deref()?)
}

/// How a sentence names whoever has this address, `seen_as` being what the
/// radio it was read from calls them.
fn who(air: &Air, index: &Index, world: &World, mac: Mac, seen_as: Option<String>) -> String {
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
            seen_as,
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

/// Whether the radio itself says that it takes one station and no more, by
/// its mode or by a limit that is set on it. Where that cannot be told it is
/// taken to serve many.
fn serves_one(air: &Air, master: &Spot) -> bool {
    air.radio(master)
        .is_some_and(|radio| radio.single_peer == Some(true))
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
    } else if air.has_no_radio(device_id) {
        "it had no radio when it was last read"
    } else if read {
        "which of its radios it is was not found"
    } else {
        "its radios have not been read"
    }
}

fn in_mode(radio: &Radio) -> String {
    match (radio.role, radio.mode.as_deref().and_then(one_line)) {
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

/// Check a link against the reads. `enough`: how many reads running make a
/// pair.
pub fn judge(air: &Air, index: &Index, link: &LinkRecord, enough: u32) -> Judgement {
    Judge {
        air,
        index,
        link,
        enough,
        world: link.world(),
        out: Judgement::default(),
    }
    .run()
}

/// What one end last said of the other, and when that was read.
struct Word<'a> {
    at: i64,
    says: Verdict,
    /// The reads running that said yes; none for any other word.
    running: &'a [i64],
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

impl Word<'_> {
    /// Whether this is a yes that settles what the other end said before.
    ///
    /// The two ends are read at different moments, and a radio can come or go
    /// in between. That the link was down is over as soon as one end has seen
    /// it up since. That a radio belongs with somebody else is over when the
    /// end that said it says otherwise, or, where that end is not read any
    /// more, when the pair would be made again by now.
    fn settles(&self, objection: &Word, enough: u32) -> bool {
        let since = self.running.iter().filter(|at| **at > objection.at);
        let needed = match objection.says {
            Verdict::No(_) => enough as usize,
            _ => 1,
        };
        since.count() >= needed
    }

    /// Whether what the other end says stands against this.
    fn overruled(&self, other: Option<&Word>, enough: u32) -> bool {
        other.is_some_and(|other| match (&self.says, &other.says) {
            (Verdict::Yes, Verdict::Yes) => false,
            (Verdict::Yes, _) => !self.settles(other, enough),
            (_, Verdict::Yes) => other.settles(self, enough),
            _ => false,
        })
    }
}

struct Judge<'a> {
    air: &'a Air,
    index: &'a Index<'a>,
    link: &'a LinkRecord,
    enough: u32,
    world: World,
    out: Judgement,
}

impl<'a> Judge<'a> {
    fn title(&self, end: usize) -> String {
        self.link.ends[end].title(self.air)
    }

    /// The addresses an end's radio goes by: the one it was last read with,
    /// and the one the link was made with. That it has changed is told by
    /// [`radio`](Self::radio), and the other end may have been read before it
    /// did.
    fn addresses(&self, end: usize) -> Vec<Mac> {
        let end = &self.link.ends[end];
        let read = end.spot().and_then(|spot| self.air.mac_of(&spot));
        read.into_iter().chain(end.mac).collect()
    }

    fn run(mut self) -> Judgement {
        self.whereabouts();
        self.radio(MASTER, RadioRole::Master);
        self.radio(SLAVE, RadioRole::Slave);
        let words = [self.registered(), self.named()];
        let mut agree = [false, false];
        for (end, word) in words.iter().enumerate() {
            let Some(word) = word else { continue };
            if word.overruled(words[1 - end].as_ref(), self.enough) {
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
                None if end.device_id.is_some() => self.out.against.push(end.nowhere(self.air)),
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
        let Some((reads, table)) = air
            .reads(&spot.device_id)
            .and_then(|reads| Some((reads, reads.radios.as_ref()?)))
        else {
            return;
        };
        let Some(radio) = air.radio(&spot) else {
            let missing = format!(
                "{} is not among the radios {} reports",
                spot.interface,
                record.place(air)
            );
            let peers = reads.peers.as_ref().filter(|peers| peers.at >= table.at);
            if peers.is_some() && reads.peers_on(&spot.interface).next().is_some() {
                // So it is there, and its own row was left out of the read.
                let problem = format!("{missing}, and somebody is registered on it");
                self.out.problems.push(problem);
            } else if table.unreadable == 0 {
                // A row that does not fit the model may be the very one.
                self.out.against.push(missing);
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
    fn registered(&mut self) -> Option<Word<'a>> {
        let (air, master) = (self.air, self.title(MASTER));
        let spot = self.link.ends[MASTER].spot()?;
        let on = air.master(&spot)?;
        let counted_at = on.stations.counted_at?;
        match on.stations.count? {
            0 => Some(Word {
                at: counted_at,
                says: Verdict::Down(format!("no station is registered on {master}")),
                running: &[],
            }),
            1 => {
                let (peer, mac) = on.stations.sole()?;
                let at = on.stations.at?;
                let slave = self.addresses(SLAVE);
                if slave.is_empty() {
                    return None;
                }
                if slave.contains(&mac) {
                    let reads = air.reads(&spot.device_id)?;
                    return Some(Word {
                        at,
                        says: Verdict::Yes,
                        running: reads.serving(physical(on.radio), mac),
                    });
                }
                let other = who(air, self.index, &self.world, mac, called(peer));
                Some(Word {
                    at,
                    says: Verdict::No(format!(
                        "{other} is registered on {master} in place of {}",
                        self.title(SLAVE)
                    )),
                    running: &[],
                })
            }
            many => {
                // Told whatever the slave says: it is about the others.
                self.out.many = Some((many, counted_at));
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
        let reads = self.air.reads(&master.device_id)?;
        let since =
            borne_out_since(reads, physical(on.radio), slave, self.enough).or(on.stations.at)?;
        let other = self
            .index
            .registered_elsewhere(&self.world, slave, &here, since)?;
        Some(format!(
            "{} is registered on {} {} as well, and a station has one master at a time",
            self.title(SLAVE),
            device_name(self.air, &other.device_id),
            other.interface,
        ))
    }

    /// Which master the slave names.
    fn named(&self) -> Option<Word<'a>> {
        let air = self.air;
        match says(air, &self.link.ends[SLAVE]) {
            Says::Unread | Says::Nothing => None,
            Says::Nobody { at } => Some(Word {
                at,
                says: Verdict::Down(format!("{} is connected to no master", self.title(SLAVE))),
                running: &[],
            }),
            Says::To { masters, at } => {
                let ours = self.addresses(MASTER);
                if ours.is_empty() {
                    return None;
                }
                if let Some(master) = masters.iter().find(|master| ours.contains(master)) {
                    let slave = self.link.ends[SLAVE].spot()?;
                    let reads = air.reads(&slave.device_id)?;
                    return Some(Word {
                        at,
                        says: Verdict::Yes,
                        running: reads.naming(&slave.interface, *master),
                    });
                }
                let other = who(air, self.index, &self.world, masters[0], None);
                Some(Word {
                    at,
                    says: Verdict::No(format!(
                        "{} is connected to {other}, not to {}",
                        self.title(SLAVE),
                        self.title(MASTER)
                    )),
                    running: &[],
                })
            }
        }
    }

    /// Put into words what speaks for the link, and why the other end does
    /// not when only one does. `spoke`: which ends have said anything of the
    /// matter.
    fn words_for(&mut self, [registered, named]: [bool; 2], spoke: [bool; 2]) {
        let (master, slave) = (self.title(MASTER), self.title(SLAVE));
        let [master_end, slave_end] = &self.link.ends;
        let takes_one = master_end
            .spot()
            .is_some_and(|on| serves_one(self.air, &on));
        let evidence = &mut self.out.evidence;
        if registered {
            evidence.push(format!("{slave} is the one station registered on {master}"));
            // What makes a link with somebody nobody knows.
            if slave_end.device_id.is_none() && takes_one {
                evidence.push(format!("{master} takes one station only"));
            }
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
            None => silent.nowhere(self.air),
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
        .and_then(called)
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
                waiting(air, index, rules.taken, &device.world, &spot)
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
fn waiting(air: &Air, index: &Index, taken: &Taken, world: &World, spot: &Spot) -> String {
    let said = air
        .reads(&spot.device_id)
        .map_or(Says::Unread, |reads| reads.says(&spot.interface));
    let masters = match said {
        Says::Unread | Says::Nothing => {
            return "it does not say which master it is connected to".to_string();
        }
        Says::Nobody { .. } => return "it is connected to no master".to_string(),
        Says::To { masters, .. } => masters,
    };
    let master = masters[0];
    let title = who(air, index, world, master, None);
    let reason = match index.find(world, master) {
        // One that was never read may have it all the same.
        Found::Nowhere => format!(
            "which no device of {} is known to have: name both ends by hand to follow this link",
            world.called()
        ),
        Found::Several(_) => format!("an address several devices of {} have", world.called()),
        Found::At {
            device_id,
            interface,
        } => {
            let on = interface.map(|interface| Spot::new(&device_id, &interface));
            let radio = on.and_then(|on| Some((air.radio(&on)?, air.master(&on))));
            match radio {
                None => {
                    let why = unread(air, &device_id);
                    return format!("it is connected to {title}: {why}");
                }
                Some((radio, None)) => format!("which {}", in_mode(radio)),
                Some((_, Some(master))) => apart(&master, &device_id, taken),
            }
        }
    };
    format!("it is connected to {title}, {reason}")
}

/// Why a master is in no link with a slave that is connected to it.
fn apart(master: &Master, device_id: &str, taken: &Taken) -> String {
    if master.stations.count.is_some_and(|count| count > 1) {
        return "which serves several stations".to_string();
    }
    let interfaces = master.interfaces.iter();
    let mut links = interfaces.filter_map(|on| taken.spot(&Spot::new(device_id, on)));
    match links.next() {
        Some(link) => format!("which is an end of {}", link.title),
        None => "which has not been paired with it".to_string(),
    }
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
        let station = who(self.air, self.index, self.world, mac, called(peer));
        let address = self.air.mac_of(&spot);
        let mut removed = self.rules.removed.iter();
        if removed.any(|removed| removed.is(&spot, address, mac)) {
            return Err(format!(
                "a person removed its link with {station}: save it by hand to have it back"
            ));
        }
        if let Some(link) = self.rules.taken.address(self.world, mac) {
            let link = &link.title;
            return Err(format!("its station, {station}, is an end of {link}"));
        }
        // An access point on top of a linked station may carry its address,
        // and a radio can have been moved to this device from another one.
        if let Some(own) = address
            && let Some(link) = self.rules.taken.address(self.world, own)
        {
            let link = &link.title;
            return Err(format!(
                "its own address, {own}, is that of an end of {link}"
            ));
        }
        let slave = self.other_end(mac, &station)?;
        let slave = EndRecord {
            mac: Some(mac),
            seen_as: called(peer),
            ..slave
        };
        let reads = self.air.reads(self.device_id);
        let since = reads
            .and_then(|reads| borne_out_since(reads, physical, mac, self.rules.reads))
            .or(stations.at)
            .unwrap_or(i64::MIN);
        if let Some(other) = self
            .index
            .registered_elsewhere(self.world, mac, &spot, since)
        {
            return Err(format!(
                "its station, {station}, is registered on {} {} as well",
                device_name(self.air, &other.device_id),
                other.interface
            ));
        }
        self.agreed(&slave, address, since, &station)?;
        // One station at night is a link, or a phone on an access point that
        // everybody else has left. It is a link when its other end is a
        // radio Nocturne knows, or when the master takes no second one. A
        // device that was asked and has no radio is not one that is known.
        let radioless = slave.device_id.as_deref();
        let radioless = radioless.filter(|id| self.air.has_no_radio(id));
        if (slave.device_id.is_none() || radioless.is_some()) && !serves_one(self.air, &spot) {
            let asked = match radioless {
                Some(id) => format!(
                    "{} had no radio when it was last read, and ",
                    device_name(self.air, id)
                ),
                None => String::new(),
            };
            return Err(format!(
                "one station, and {asked}nothing says that this access point serves only one: \
                 save the link by hand if {station} is its other end"
            ));
        }
        let reads = reads.map_or(0, |reads| reads.serving(physical, mac).len() as u32);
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
        let reads = self.air.reads(self.device_id);
        if let Some(interface) = reads.and_then(Reads::astray) {
            return format!(
                "a station is registered on {interface}, which is not among the radios that were \
                 read and may share this one"
            );
        }
        match reads.and_then(|reads| reads.peers.as_ref()) {
            Some(_) => "what is registered on it could not be read whole".to_string(),
            None => "what is registered on it has not been read".to_string(),
        }
    }

    /// The device and the interface the station's address is on.
    fn other_end(&self, mac: Mac, station: &str) -> Result<EndRecord, String> {
        let (device_id, interface) = match place(self.air, self.index, self.world, mac) {
            // No device is known to have it: a link all the same, with one
            // end that is an address and a name.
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
        since: i64,
        station: &str,
    ) -> Result<(), String> {
        let Says::To { masters, at } = says(self.air, slave) else {
            return Ok(());
        };
        match master {
            Some(master) if !masters.contains(&master) && at >= since => {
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
            .and_then(called)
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

    /// `TOWER`, `HOUSE` and `OTHER`, and none of them read yet.
    fn unread() -> Air {
        network(&["TOWER", "HOUSE", "OTHER"])
    }

    /// The master of the link read at each of these moments, always with
    /// these stations.
    fn tower(air: &mut Air, reads: &[i64], stations: &[&str]) {
        let mut before = None;
        for at in reads {
            let stations = stations.iter().map(|mac| peer("wlan1", mac)).collect();
            let peers = table(*at, stations);
            let held = Generations {
                radios: Some(table(*at, vec![radio("wlan1", "master", A)])),
                peers_before: before.replace(peers.clone()),
                peers: Some(peers),
                ..Generations::default()
            };
            air.absorb("TOWER", held);
        }
    }

    /// Its slave read at each of these moments, always connected to
    /// `master`.
    fn house(air: &mut Air, reads: &[i64], master: &str) {
        let mut before = None;
        for at in reads {
            let mut slave = radio("wlan1", "slave", B);
            slave["bssid"] = json!(master);
            let radios = table(*at, vec![slave]);
            let held = Generations {
                radios_before: before.replace(radios.clone()),
                radios: Some(radios),
                ..Generations::default()
            };
            air.absorb("HOUSE", held);
        }
    }

    fn judged(air: &Air) -> Judgement {
        judge(air, &air.index(), &link(("TOWER", A), ("HOUSE", B)), 3)
    }

    #[test]
    fn what_a_read_says_against_a_link_stands_until_three_others_bear_it_out() {
        // The slave says that it is somebody else's, at 10.
        let left = |reads: &[i64]| {
            let mut air = unread();
            house(&mut air, &[10], C);
            tower(&mut air, reads, &[B]);
            judged(&air)
        };
        let elsewhere = format!("HOUSE wlan1 is connected to {C}, not to TOWER wlan1");
        for reads in [&[5][..], &[10], &[11], &[5, 11, 12]] {
            let judged = left(reads);
            assert_eq!(judged.against, [elsewhere.as_str()], "{reads:?}");
            assert!(!judged.mutual && !judged.connected);
        }
        let back = left(&[5, 11, 12, 13]);
        assert_eq!((&back.against, &back.problems), (&vec![], &vec![]));
        assert!(!back.mutual, "but it has not said so");

        // The master says that it serves somebody else, at 10.
        let replaced = |reads: &[i64]| {
            let mut air = unread();
            tower(&mut air, &[10], &[C]);
            house(&mut air, reads, A);
            judged(&air)
        };
        let in_its_place = format!("{C} is registered on TOWER wlan1 in place of HOUSE wlan1");
        for reads in [&[5][..], &[10], &[11], &[5, 11, 12]] {
            let judged = replaced(reads);
            assert_eq!(judged.against, [in_its_place.as_str()], "{reads:?}");
            assert!(!judged.connected);
        }
        let back = replaced(&[5, 11, 12, 13]);
        assert_eq!(back.against, Vec::<String>::new());
        assert!(back.connected && !back.mutual);

        // Several stations are told whatever the slave says of itself.
        let mut air = unread();
        tower(&mut air, &[5], &[B, C]);
        house(&mut air, &[11, 12, 13], A);
        let many = judged(&air);
        assert_eq!(many.many, Some((2, 5)));
        assert_eq!(many.against.len(), 1);
    }

    #[test]
    fn a_link_that_was_down_is_up_by_the_first_read_that_says_so() {
        const NOBODY: &str = "00:00:00:00:00:00";
        let problems = |(tower_at, stations): (i64, &[&str]), (house_at, master): (i64, &str)| {
            let mut air = unread();
            tower(&mut air, &[tower_at], stations);
            house(&mut air, &[house_at], master);
            let judged = judged(&air);
            assert_eq!(judged.against, Vec::<String>::new());
            judged.problems
        };
        let nobody_here = ["no station is registered on TOWER wlan1"];
        assert_eq!(problems((9, &[]), (5, A)), nobody_here);
        assert_eq!(problems((9, &[]), (9, A)), nobody_here);
        assert_eq!(problems((5, &[]), (9, A)), Vec::<String>::new());
        let nowhere = ["HOUSE wlan1 is connected to no master"];
        assert_eq!(problems((5, &[B]), (9, NOBODY)), nowhere);
        assert_eq!(problems((9, &[B]), (5, NOBODY)), Vec::<String>::new());
    }

    #[test]
    fn a_count_is_as_late_as_the_read_it_comes_from() {
        // How many there are was read with the radios, at 10; who they are
        // was read at 5, or never.
        let counted = |radios: Vec<serde_json::Value>, stations: Option<serde_json::Value>| {
            let mut air = unread();
            let held = Generations {
                radios: Some(table(10, radios)),
                peers: stations.map(|station| table(5, vec![station])),
                ..Generations::default()
            };
            air.absorb("TOWER", held);
            air
        };
        let master = |figure: u32| {
            let mut master = radio("wlan1", "master", A);
            master["peers"] = json!(figure);
            master
        };
        for stations in [Some(peer("wlan1", B)), None] {
            let mut air = counted(vec![master(0)], stations.clone());
            house(&mut air, &[7], A);
            let nobody = ["no station is registered on TOWER wlan1"];
            assert_eq!(judged(&air).problems, nobody, "read later than the slave");
            house(&mut air, &[11], A);
            assert_eq!(judged(&air).problems, Vec::<String>::new());

            let several = counted(vec![master(2)], stations);
            assert_eq!(judged(&several).many, Some((2, 10)));
        }
        // Who the one station is was read at 5 all the same, and three reads
        // of the slave have settled that.
        let mut air = counted(vec![master(1)], Some(peer("wlan1", C)));
        house(&mut air, &[7, 8, 9], A);
        assert_eq!(judged(&air).against, Vec::<String>::new());

        // One on the radio by its own count, and one by its row on an access
        // point that gives none.
        let mut guests = radio("guests", "master", "4c:5e:0c:00:00:0d");
        guests["virtual_of"] = json!("wlan1");
        let both = counted(vec![master(1), guests], Some(peer("guests", C)));
        assert_eq!(judged(&both).many, Some((2, 10)));
    }

    #[test]
    fn an_end_that_was_not_read_neither_confirms_nor_contradicts() {
        let mut air = unread();
        tower(&mut air, &[5], &[B]);
        let one = judged(&air);
        assert_eq!((&one.against, &one.problems), (&vec![], &vec![]));
        assert!(!one.mutual);
        assert_eq!(
            one.evidence,
            [
                "HOUSE wlan1 is the one station registered on TOWER wlan1",
                "seen from one end only: HOUSE: its radios have not been read",
            ]
        );
        house(&mut air, &[6], A);
        let both = judged(&air);
        assert!(both.mutual);
        assert_eq!(both.evidence.len(), 2);
    }

    #[test]
    fn a_station_is_on_one_master_at_a_time() {
        // Another master has it registered, at 10.
        let registered_too = |reads: &[i64]| {
            let mut air = unread();
            tower(&mut air, reads, &[B]);
            let other = Generations {
                radios: Some(table(10, vec![radio("wlan1", "master", C)])),
                peers: Some(table(10, vec![peer("wlan1", B)])),
                ..Generations::default()
            };
            air.absorb("OTHER", other);
            judged(&air).against
        };
        for reads in [&[5][..], &[10], &[5, 11], &[5, 11, 12]] {
            assert_eq!(
                registered_too(reads),
                [
                    "HOUSE wlan1 is registered on OTHER wlan1 as well, and a station has one \
                     master at a time"
                ],
                "{reads:?}"
            );
        }
        assert_eq!(registered_too(&[5, 11, 12, 13]), Vec::<String>::new());
        // It came here after it was seen there.
        assert_eq!(registered_too(&[11]), Vec::<String>::new());
    }
}
