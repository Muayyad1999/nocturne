//! What `places.where` answers with. The contract stands in
//! `docs/dev/spec-physical.md`, *Where is it*.

use nocturne_cabling::ident::Ref;
use nocturne_cabling::model::{Basis, GearKind};
use nocturne_cabling::op::Op;
use nocturne_cabling::rules::Candidate;
use serde::Serialize;

use crate::picture::State;
use crate::tree::PathPart;

/// How good an answer is, in one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    /// Several things are called that.
    Which,
    /// Nothing is called that, and it is no address.
    NoSuch,
    /// It is a switch, a router or a radio of the inventory.
    Itself,
    /// Nobody knows an address of it.
    Placed,
    /// No switch has ever been read.
    NotRead,
    /// No router knows the IP address.
    NoMac,
    /// Behind a switch that is read without it, or not read at all.
    BehindSwitch,
    /// Beyond a radio link.
    Air,
    /// On the wireless of an access point.
    Wifi,
    /// On a box, and its port there is written.
    BoxPort,
    /// On one of several.
    OneOf,
    /// On a box whose ports nobody can read.
    Box,
    /// Alone on a port.
    Port,
    /// On a port with others who are accounted for.
    Shared,
    /// On a port with others, and nobody has named what is between.
    Behind,
    /// In no table now, and in one before.
    Last,
    Never,
    /// There was no time for it in this answer.
    NotLooked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NameFrom {
    Written,
    Inventory,
    /// It says so itself, to its switch.
    Device,
    Ipam,
    Lease,
    Dns,
    Maker,
}

#[derive(Clone, Debug, Serialize)]
pub struct ItsName {
    pub text: String,
    pub from: NameFrom,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Thing {
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<GearKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// What else it is called.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<ItsName>,
}

/// A port something is on.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Near {
    pub device_id: String,
    pub device: String,
    /// As the device writes it.
    pub port: String,
    #[serde(rename = "ref")]
    pub of: Ref,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u64>,
    /// How many other addresses are on it.
    pub others: usize,
    /// When the switch was read.
    pub at: i64,
    /// Young enough to walk there.
    pub current: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct OnBox {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
}

/// One of several it may be on.
#[derive(Clone, Debug, Default, Serialize)]
pub struct OneOf {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near: Option<Near>,
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub on_box: Option<OnBox>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceAt>,
}

/// What it hangs on, by what somebody wrote.
#[derive(Clone, Debug, Serialize)]
pub struct On {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    pub basis: Basis,
    /// Why that may no longer be so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doubt: Option<String>,
}

/// By what the place is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    Written,
    Box,
    Switch,
    Radio,
    AccessPoint,
    /// The Site the inventory has for the switch.
    SiteText,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaceAt {
    pub id: String,
    #[serde(rename = "ref")]
    pub of: Ref,
    /// From the top, with itself at the end.
    pub path: Vec<PathPart>,
    pub sure: bool,
    /// Where the switch or the box stands that it hangs on, when that is
    /// closer than the building: "served from Closet 2".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub served_by: Option<ServedBy>,
    pub basis: Basis,
    pub from: From,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ServedBy {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Last {
    pub near: Near,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceAt>,
    pub until: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct WhenSeen {
    pub last_at: i64,
}

/// What would make a poor answer a better one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    /// Say where `to` stands.
    SetPlace,
    /// Read the device `to`.
    Read,
    /// Say what hangs on the port `to`.
    NameBox,
    /// The cable in the port `to` stays in the building: `ops` writes it.
    SameBuilding,
    /// Say what kind of thing `to` is.
    SayKind,
    /// Write down a thing of that name.
    MakeThing,
}

#[derive(Clone, Debug, Serialize)]
pub struct Offer {
    #[serde(rename = "do")]
    pub does: Do,
    pub label: String,
    /// For `places.apply`, where nothing has to be asked first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ops: Vec<Op>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Ref>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Where {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    pub word: Word,
    /// The answer in one line.
    pub text: String,
    /// How it comes to that, step by step.
    pub how: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thing: Option<Thing>,
    /// Only when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near: Option<Near>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub one_of: Vec<OneOf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<On>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceAt>,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<WhenSeen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Last>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Offer>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
}

/// What the answers rest on: how many switches were read, and which not.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Reading {
    pub read: usize,
    pub of: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oldest_at: Option<i64>,
    pub not_read: Vec<NotRead>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NotRead {
    pub device_id: String,
    pub name: String,
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Answer {
    pub at: i64,
    pub reading: Reading,
    pub rows: Vec<Where>,
}
