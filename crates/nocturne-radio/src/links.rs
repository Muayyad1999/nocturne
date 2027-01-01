//! A link as it is kept, and as it is answered.
//!
//! What is kept is what cannot be read again: which two radios, who said so,
//! what a person set, what has been seen and when. Everything else in a
//! [`RadioLink`] (its control, its state, its reasons, the site and the
//! software of its ends) is worked out from the latest reads each time, so
//! that a link can never go on saying something that has stopped being true.

use nocturne_app::App;
use nocturne_app::AppResult;
use nocturne_app::util::new_id;
use nocturne_drivers::model::RadioRole;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::air::{Air, Device, Spot, World};
use crate::documents::Collection;
use crate::history::Sighting;
use crate::mac::Mac;
use crate::model::{
    Confidence, Control, LinkEnd, LinkPolicy, LinkState, Manageable, Move, Pairing, RadioLink,
    Source,
};
use crate::pairing::{Judgement, Pair};

/// The master's place in [`LinkRecord::ends`].
pub const MASTER: usize = 0;
pub const SLAVE: usize = 1;

/// One end as it is kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EndRecord {
    /// Kept when the device leaves the inventory: the link then says which
    /// device it was.
    pub device_id: Option<String>,
    /// The device's name when it was last in the inventory.
    pub device_name: Option<String>,
    pub interface: Option<String>,
    pub mac: Option<Mac>,
    /// The name the other end reports for it, or the one a person gave with
    /// a bare address.
    pub seen_as: Option<String>,
    /// `seen_as` is a person's word and not the other end's.
    pub named: bool,
}

impl EndRecord {
    pub fn spot(&self) -> Option<Spot> {
        Some(Spot::new(
            self.device_id.as_deref()?,
            self.interface.as_deref()?,
        ))
    }

    /// The same radio as a person now names it: where it is and what it is
    /// called are theirs to say, and what they left out stays known.
    pub fn named_as(self, given: EndRecord) -> EndRecord {
        let same_device = given.device_id == self.device_id;
        let reported = self.seen_as.filter(|_| !self.named);
        EndRecord {
            interface: given.interface.or(self.interface.filter(|_| same_device)),
            mac: given.mac.or(self.mac),
            seen_as: given.seen_as.or(reported),
            ..given
        }
    }

    /// The device, as long as it is in the inventory.
    pub fn device<'a>(&self, air: &'a Air) -> Option<&'a Device> {
        air.device(self.device_id.as_deref()?)
    }

    /// What a person calls the place this radio is at.
    pub fn place(&self, air: &Air) -> String {
        let device = self.device(air).map(|device| device.name.clone());
        device
            .or_else(|| self.device_name.clone())
            .or_else(|| self.seen_as.clone())
            .or_else(|| self.mac.map(|mac| mac.to_string()))
            .unwrap_or_else(|| "a radio without a name".to_string())
    }

    /// Why nothing can be read of an end that is on no device. It is not
    /// said that the inventory does not have the device of an address: it
    /// may have it, and not have read it.
    pub fn nowhere(&self, air: &Air) -> String {
        let place = self.place(air);
        match self.device_id {
            Some(_) => format!("{place} is no longer in the inventory"),
            None => format!("{place} is known by its address alone"),
        }
    }

    /// The radio itself, for a sentence about it: `TOWER-A wlan1`, or the
    /// name and address of one that is not in the inventory.
    pub fn title(&self, air: &Air) -> String {
        let place = self.place(air);
        match (&self.device_id, &self.interface, self.mac) {
            (Some(_), Some(interface), _) => format!("{place} {interface}"),
            (None, _, Some(mac)) if self.seen_as.is_some() => format!("{place} ({mac})"),
            _ => place,
        }
    }
}

/// A link as it is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkRecord {
    pub id: String,
    /// What a person called it. `None`: it goes by the names of its ends.
    #[serde(default)]
    pub name: Option<String>,
    /// The lab both ends are in; `None` for the real network. Kept because
    /// an end may be a bare address and the other may leave the inventory.
    #[serde(default)]
    pub lab_id: Option<String>,
    pub ends: [EndRecord; 2],
    #[serde(default)]
    pub source: Source,
    /// After how many reads running it was paired; `None` for one a person
    /// made.
    #[serde(default)]
    pub paired_after: Option<u32>,
    /// What the reads had to say for the pairing the last time they had
    /// anything to say for it.
    #[serde(default)]
    pub evidence: Vec<String>,
    /// When both ends were first read naming each other.
    #[serde(default)]
    pub confirmed_at: Option<i64>,
    #[serde(default)]
    pub seen_many_at: Option<i64>,
    /// When the two ends were paired, or last changed.
    pub paired_at: i64,
    /// When the link was made or a person last saved it. What was seen
    /// before that has been answered.
    pub accepted_at: i64,
    #[serde(default)]
    pub sync_group: Option<String>,
    #[serde(default)]
    pub policy: LinkPolicy,
    /// The channel it was last seen on.
    #[serde(default)]
    pub on: Option<Sighting>,
    /// The latest row of its history, for the list.
    #[serde(default)]
    pub last_move: Option<Move>,
    /// How many rows were ever written to its history: the number of the
    /// next one.
    #[serde(default)]
    pub moves: u64,
    /// The state and the reasons as last announced.
    #[serde(default)]
    pub state: LinkState,
    #[serde(default)]
    pub held_by: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// How far the stored time of the latest sighting may be behind.
const SIGHTING_LAG_MS: i64 = 3_600_000;

impl LinkRecord {
    /// A link between two radios that found each other.
    pub fn paired(pair: &Pair, now: i64) -> LinkRecord {
        LinkRecord {
            source: Source::Auto,
            paired_after: Some(pair.reads),
            ..LinkRecord::new(&pair.world, pair.ends.clone(), now)
        }
    }

    /// A link between two radios a person named.
    pub fn new(world: &World, ends: [EndRecord; 2], now: i64) -> LinkRecord {
        LinkRecord {
            id: new_id(),
            name: None,
            lab_id: world.lab_id().map(str::to_string),
            ends,
            source: Source::Manual,
            paired_after: None,
            evidence: Vec::new(),
            confirmed_at: None,
            seen_many_at: None,
            paired_at: now,
            accepted_at: now,
            sync_group: None,
            policy: LinkPolicy::default(),
            on: None,
            last_move: None,
            moves: 0,
            state: LinkState::Observing,
            held_by: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    /// What was seen of a link, as opposed to what it is.
    fn without_what_was_seen(&self) -> LinkRecord {
        LinkRecord {
            seen_many_at: None,
            accepted_at: 0,
            on: None,
            last_move: None,
            moves: 0,
            state: LinkState::Observing,
            held_by: Vec::new(),
            updated_at: 0,
            ..self.clone()
        }
    }

    /// Whether this is still the link `other` is: its ends, its name, what
    /// it rests on and what a person set.
    pub fn is_still(&self, other: &LinkRecord) -> bool {
        self.without_what_was_seen() == other.without_what_was_seen()
    }

    /// Whether the stored copy says all that has to outlive a restart. It
    /// may be behind on when the channel was last seen, or every read of
    /// every link would be a write.
    pub fn is_stored_as(&self, stored: &LinkRecord) -> bool {
        let last = |link: &LinkRecord| link.on.as_ref().map(|on| on.last);
        let behind = match (last(self), last(stored)) {
            (Some(is), Some(was)) => is - was,
            _ => 0,
        };
        let mut same = self.clone();
        if let (Some(on), Some(was)) = (&mut same.on, last(stored)) {
            on.last = was;
        }
        behind < SIGHTING_LAG_MS && same == *stored
    }

    /// What the pairing rests on, first of all.
    fn origin(&self) -> String {
        match self.paired_after {
            Some(1) => "paired after one read with one station on the master".to_string(),
            Some(reads) => {
                format!(
                    "paired after {reads} reads running with the same one station on the master"
                )
            }
            None => "a person named the two ends".to_string(),
        }
    }

    pub fn world(&self) -> World {
        World::from_lab_id(self.lab_id.as_deref())
    }

    /// Its own name, or the names of its two ends. A device with several
    /// radios needs the interface to tell its links apart; one with a single
    /// radio does not.
    pub fn title(&self, air: &Air) -> String {
        if let Some(name) = &self.name {
            return name.clone();
        }
        let [master, slave] = self.ends.each_ref().map(|end| {
            let several = end
                .device_id
                .as_deref()
                .is_some_and(|id| air.physical_radios(id) > 1);
            if several {
                end.title(air)
            } else {
                end.place(air)
            }
        });
        format!("{master} – {slave}")
    }

    /// Why nothing is happening on this link: what contradicts it now, and
    /// what was seen since a person last looked.
    pub fn held(&self, air: &Air, judged: &Judgement) -> Vec<String> {
        let mut reasons = judged.against.clone();
        let seen_since = self.seen_many_at.is_some_and(|at| at > self.accepted_at);
        if seen_since && judged.many.is_none() {
            reasons.push(format!(
                "{} has been seen with more than one station since this link was last accepted: \
                 a small sector with one station awake looks like a link, so save the link if it is one",
                self.ends[MASTER].title(air)
            ));
        }
        reasons
    }

    /// The link as it is answered.
    pub fn view(&self, air: &Air, judged: &Judgement) -> RadioLink {
        let roles = [RadioRole::Master, RadioRole::Slave];
        let ends = [MASTER, SLAVE].map(|end| end_view(air, &self.ends[end], roles[end]));
        let held_by = self.held(air, judged);
        RadioLink {
            id: self.id.clone(),
            name: self.title(air),
            control: control(&ends),
            ends,
            pairing: Pairing {
                source: self.source,
                confidence: match (self.source, self.confirmed_at) {
                    (Source::Manual, _) => Confidence::Manual,
                    (Source::Auto, Some(_)) => Confidence::Confirmed,
                    (Source::Auto, None) => Confidence::OneSided,
                },
                evidence: std::iter::once(self.origin())
                    .chain(self.evidence.iter().cloned())
                    .collect(),
                seen_many_at: self.seen_many_at,
                at: self.paired_at,
            },
            sync_group: self.sync_group.clone(),
            policy: self.policy.clone(),
            state: if held_by.is_empty() {
                LinkState::Observing
            } else {
                LinkState::Held
            },
            held_by,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

fn control(ends: &[LinkEnd; 2]) -> Control {
    match ends.each_ref().map(|end| end.manageable == Manageable::Yes) {
        [true, true] => Control::Both,
        [true, false] => Control::MasterOnly,
        [false, true] => Control::SlaveOnly,
        [false, false] => Control::Neither,
    }
}

fn end_view(air: &Air, end: &EndRecord, role: RadioRole) -> LinkEnd {
    let device = end.device(air);
    let radio = end.spot().and_then(|spot| air.radio(&spot));
    LinkEnd {
        role,
        // An id nothing in the inventory has is of no use to whoever asks.
        device_id: device.map(|device| device.id.clone()),
        interface: end.interface.clone(),
        mac: end.mac.map(|mac| mac.to_string()),
        seen_as: end.seen_as.clone(),
        manageable: manageable(air, device),
        site: device.and_then(|device| device.site.clone()),
        stack: radio.map(|radio| radio.stack.clone()),
        software: device.and_then(|device| device.software.clone()),
    }
}

/// What can be done with an end, from what is known of its device.
///
/// A device whose type reads no radios has no way to change one either, and
/// no more has one that was asked and has none: it was found by its address,
/// and all of it that this feature can see is what the other end says.
pub fn manageable(air: &Air, device: Option<&Device>) -> Manageable {
    match device {
        None => Manageable::NotInInventory,
        Some(device) if air.reads_radios(device) != Some(true) || air.has_no_radio(&device.id) => {
            Manageable::ReadOnly
        }
        Some(device) if device.reachable == Some(false) => Manageable::Unreachable,
        Some(_) => Manageable::Yes,
    }
}

// ----------------------------------------------------------------- the store

/// The documents of a collection, and how many of them this build cannot
/// read. One of a newer Nocturne must not take all the others with it.
fn readable<T: DeserializeOwned>(app: &App, of: Collection) -> AppResult<(Vec<T>, usize)> {
    let stored = of.list(app)?;
    let count = stored.len();
    let read: Vec<T> = stored
        .into_iter()
        .filter_map(|document| {
            let id = document["id"].as_str().unwrap_or("?").to_string();
            serde_json::from_value(document)
                .inspect_err(|err| tracing::error!(%err, id, ?of, "a stored record cannot be read"))
                .ok()
        })
        .collect();
    let unreadable = count - read.len();
    Ok((read, unreadable))
}

pub fn load(app: &App) -> AppResult<(Vec<LinkRecord>, usize)> {
    readable(app, Collection::Links)
}

pub fn put(app: &App, link: &LinkRecord) -> AppResult<()> {
    Collection::Links.put(app, &link.id, link)
}

pub fn delete(app: &App, id: &str) -> AppResult<bool> {
    Collection::Links.delete(app, id)
}

/// A pair a person took apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Removed {
    /// The id the link had.
    pub id: String,
    pub master: Spot,
    /// The address of the master, where it was known.
    #[serde(default)]
    pub master_mac: Option<Mac>,
    pub slave: Mac,
    pub at: i64,
}

impl Removed {
    /// `None` when the link could not come back by itself anyway: that takes
    /// a master in the inventory and the address of its station.
    pub fn of(link: &LinkRecord, at: i64) -> Option<Removed> {
        Some(Removed {
            id: link.id.clone(),
            master: link.ends[MASTER].spot()?,
            master_mac: link.ends[MASTER].mac,
            slave: link.ends[SLAVE].mac?,
            at,
        })
    }

    /// Whether these are the same two radios. The master is by its place or,
    /// where its interface goes by another name now, by its address; on the
    /// same device, because a digital twin has the addresses of the real one.
    pub fn is(&self, master: &Spot, master_mac: Option<Mac>, slave: Mac) -> bool {
        let same_address = self.master_mac.is_some() && self.master_mac == master_mac;
        self.slave == slave
            && self.master.device_id == master.device_id
            && (self.master.interface == master.interface || same_address)
    }
}

pub fn load_removed(app: &App) -> AppResult<(Vec<Removed>, usize)> {
    readable(app, Collection::Removed)
}

pub fn put_removed(app: &App, removed: &Removed) -> AppResult<()> {
    Collection::Removed.put(app, &removed.id, removed)
}

pub fn delete_removed(app: &App, id: &str) -> AppResult<bool> {
    Collection::Removed.delete(app, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_that_stays_where_it_is_is_written_once_an_hour_and_anything_new_at_once() {
        let stored = LinkRecord {
            on: Some(Sighting {
                since: 0,
                last: 0,
                frequency_mhz: 5180,
                channel: None,
                configured_frequency: None,
                configured_width: None,
                from_master: true,
            }),
            ..LinkRecord::new(&World::Real, Default::default(), 0)
        };
        let seen = |last: i64, frequency_mhz: u32| {
            let mut link = stored.clone();
            let on = link.on.as_mut().expect("a sighting");
            (on.last, on.frequency_mhz) = (last, frequency_mhz);
            link
        };
        assert!(seen(60_000, 5180).is_stored_as(&stored));
        assert!(seen(3_599_999, 5180).is_stored_as(&stored));
        assert!(!seen(3_600_000, 5180).is_stored_as(&stored));

        assert!(!seen(60_000, 5745).is_stored_as(&stored));
        let held = LinkRecord {
            held_by: vec!["a reason".to_string()],
            ..seen(60_000, 5180)
        };
        assert!(!held.is_stored_as(&stored));
        let unseen = LinkRecord {
            on: None,
            ..stored.clone()
        };
        assert!(!stored.is_stored_as(&unseen) && !unseen.is_stored_as(&stored));
    }

    #[test]
    fn a_pair_a_person_took_apart_is_known_by_the_place_or_the_address_of_its_master() {
        let [a, b, c] = ["0a", "0b", "0c"]
            .map(|last| Mac::parse(&format!("4c:5e:0c:00:00:{last}")).expect("an address"));
        let on = |device: &str, interface: &str| Spot::new(device, interface);
        let removed = Removed {
            id: "1".to_string(),
            master: on("R1", "wlan1"),
            master_mac: Some(a),
            slave: b,
            at: 1,
        };
        assert!(removed.is(&on("R1", "wlan1"), Some(a), b));
        assert!(
            removed.is(&on("R1", "wlan1"), None, b),
            "its address was not read this time"
        );
        assert!(removed.is(&on("R1", "north"), Some(a), b), "renamed since");
        assert!(!removed.is(&on("R1", "wlan1"), Some(a), c), "its next one");
        assert!(!removed.is(&on("R1", "wlan2"), Some(c), b), "another radio");
        assert!(!removed.is(&on("R2", "wlan1"), Some(a), b), "its twin");
        let nameless = Removed {
            master_mac: None,
            ..removed
        };
        assert!(
            !nameless.is(&on("R1", "wlan2"), None, b),
            "two radios whose addresses nobody has read are not one"
        );
    }
}
