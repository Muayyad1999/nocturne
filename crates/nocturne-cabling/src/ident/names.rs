//! The small view of the records that it takes to know what a typed name
//! means.
//!
//! The feature crate's picture is one; a test is a handful of rows
//! ([`crate::testing`]).

use std::sync::Arc;

use crate::model::{GearState, Row};

use super::{Ref, RefKind};

/// By what a text leads to a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum By {
    /// What it is called now, here or in the inventory.
    Name,
    /// Another name it has.
    Alias,
    Short,
    /// The official number of a room, the number of a cable.
    Number,
    Code,
    Address,
    Mac,
    Serial,
    Asset,
    /// What it was called until then.
    Old,
}

impl By {
    /// In a sentence: "the old name of SW-B2".
    pub const fn word(self) -> &'static str {
        match self {
            By::Name => "name",
            By::Alias => "another name",
            By::Short => "short name",
            By::Number => "number",
            By::Code => "code",
            By::Address => "address",
            By::Mac => "MAC address",
            By::Serial => "serial number",
            By::Asset => "asset number",
            By::Old => "old name",
        }
    }
}

/// Something a text could mean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub of: Ref,
    pub by: By,
    /// The text it was found by, as it is written there.
    pub text: String,
    /// For an old name: until when.
    pub until: Option<i64>,
    pub state: GearState,
    /// It is closed, or in a closed place.
    pub closed: bool,
}

/// What is known about the ports of a thing.
#[derive(Clone, Debug, PartialEq)]
pub enum Ports {
    /// All of them: read from the device, or counted in what somebody wrote.
    Listed(Arc<[PortName]>),
    /// Nobody knows which it has, so a name is taken as it is typed. `long`:
    /// its device's names are of the family that is abbreviated (`Gi1/0/5`).
    NotKnown { long: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PortName {
    /// What it is stored under. Never shown.
    pub key: String,
    /// As its device spells it.
    pub shown: String,
    /// What is printed on the front, where somebody wrote it.
    pub printed: Option<String>,
    /// The maker's number for it: the `5` of `Gi1/0/5`.
    pub number: Option<u32>,
    /// It is no socket: a VLAN, a link group, a loopback.
    pub is_virtual: bool,
}

/// A view of the records.
pub trait Names {
    /// Everything a folded text ([`super::fold`]) could mean, in any order and
    /// without judging: places, things, cables, contacts.
    fn called(&self, key: &str) -> Vec<Known>;

    /// The `Ref` a record really has, or `None` where there is none:
    /// `gear:dev:<id>` leads to a thing made by hand that became that device,
    /// a port to itself if its thing is there.
    fn canonical(&self, of: &Ref) -> Option<Ref>;

    /// What is written about it, where something is.
    fn row(&self, of: &Ref) -> Option<Arc<Row>>;

    /// What it is called, for a sentence.
    fn name(&self, of: &Ref) -> String;

    /// What it is in: a place's parent, a thing's place.
    fn inside(&self, of: &Ref) -> Option<Ref>;

    /// The lab it belongs to, by its own word or by what it is in.
    fn lab(&self, of: &Ref) -> Option<String>;

    fn ports(&self, gear: &Ref) -> Ports;

    /// How a port is spelled where something is written about it or plugged
    /// into it already. Asked only where nobody knows which ports there are:
    /// `Ether7` and `ether7` are one socket, and get one cable.
    fn port_written(&self, _gear: &Ref, _key: &str) -> Option<String> {
        None
    }

    /// The names nearest to a text that leads to nothing, of these kinds, the
    /// nearest first ([`super::Nearest`]).
    fn nearest(&self, text: &str, kinds: &[RefKind]) -> Vec<Known>;

    /// What it is in, and what that is in, up to the top.
    fn above(&self, of: &Ref) -> Vec<Ref> {
        let mut above = Vec::new();
        let mut at = self.inside(of);
        while let Some(place) = at {
            // A loop cannot be written; a picture that has one all the same
            // must not hang whoever asks.
            if above.contains(&place) || above.len() > crate::model::MAX_LEVELS * 2 {
                break;
            }
            at = self.inside(&place);
            above.push(place);
        }
        above
    }
}
