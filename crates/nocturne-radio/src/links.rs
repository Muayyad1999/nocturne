//! A link as it is kept, and as it is answered.
//!
//! What is kept is what cannot be read again: which two radios, who said so,
//! what a person set, what has been seen and when. Everything else in a
//! [`RadioLink`] (its control, its state, its reasons, the site and the
//! software of its ends) is worked out from the latest reads each time, so
//! that a link can never go on saying something that has stopped being true.

use nocturne_app::App;
use nocturne_app::AppResult;
use nocturne_drivers::model::RadioRole;
use serde::{Deserialize, Serialize};

use crate::air::{Air, Device, Spot, World};
use crate::history::Sighting;
use crate::mac::Mac;
use crate::model::{
    Confidence, Control, LinkEnd, LinkPolicy, LinkState, Manageable, Pairing, RadioLink, Source,
};
use crate::pairing::Judgement;

const LINKS: &str = "radio.links";
/// Pairs a person took apart. They are not made again by themselves.
const REMOVED: &str = "radio.links.removed";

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
}

impl EndRecord {
    pub fn spot(&self) -> Option<Spot> {
        Some(Spot::new(
            self.device_id.as_deref()?,
            self.interface.as_deref()?,
        ))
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
    /// What spoke for the pairing the last time anything did.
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
    /// The state and the reasons as last announced.
    #[serde(default)]
    pub state: LinkState,
    #[serde(default)]
    pub held_by: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl LinkRecord {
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
                evidence: self.evidence.clone(),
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
/// A device whose type reads no radios has no way to change one either: it
/// was found by its address, and all of it that this feature can see is what
/// the other end says.
pub fn manageable(air: &Air, device: Option<&Device>) -> Manageable {
    match device {
        None => Manageable::NotInInventory,
        Some(device) if air.reads_radios(device) != Some(true) => Manageable::ReadOnly,
        Some(device) if device.reachable == Some(false) => Manageable::Unreachable,
        Some(_) => Manageable::Yes,
    }
}

// ----------------------------------------------------------------- the store

pub fn load(app: &App) -> AppResult<Vec<LinkRecord>> {
    app.store().list(LINKS)
}

pub fn put(app: &App, link: &LinkRecord) -> AppResult<()> {
    app.store().put(LINKS, &link.id, link)
}

pub fn delete(app: &App, id: &str) -> AppResult<bool> {
    app.store().delete(LINKS, id)
}

/// A pair a person took apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Removed {
    /// The id the link had.
    pub id: String,
    pub master: Spot,
    pub slave: Mac,
    pub at: i64,
}

pub fn load_removed(app: &App) -> AppResult<Vec<Removed>> {
    app.store().list(REMOVED)
}

pub fn put_removed(app: &App, removed: &Removed) -> AppResult<()> {
    app.store().put(REMOVED, &removed.id, removed)
}

pub fn delete_removed(app: &App, id: &str) -> AppResult<bool> {
    app.store().delete(REMOVED, id)
}
