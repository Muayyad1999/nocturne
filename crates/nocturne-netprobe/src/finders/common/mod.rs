//! The searches every maker's devices answer, because a standard or a habit says so: how each is
//! asked, and what an answer says.
//!
//! ```no_run
//! # async fn search() {
//! use futures::StreamExt;
//! use nocturne_netprobe::finders::{self, Targets, common::Common};
//!
//! for question in Common::Onvif.questions() {
//!     let cards = finders::cards();
//!     let mut search = finders::ask(question.packet.clone(), Targets::Everybody { cards });
//!     while let Some(heard) = search.next().await {
//!         if let Ok(read) = question.read(&heard) {
//!             println!("{}: {:?}", heard.from, read.seen);
//!         }
//!     }
//! }
//! # }
//! ```

pub(crate) mod engine;
mod mdns;
pub(crate) mod netbios;
pub(crate) mod ssdp;
pub(crate) mod wsd;

use nocturne_identify::Observation;
use nocturne_identify::finder::{Packet, Unread};
use serde::Serialize;

use super::Heard;
use crate::traces::Trace;
use crate::util;

/// One search of a standard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Common {
    /// WS-Discovery: cameras and recorders by the open standard ONVIF, and with it the printers
    /// and Windows computers that answer the same question.
    Onvif,
    /// The services devices announce in their own segment (mDNS).
    Mdns,
    /// UPnP.
    Ssdp,
    /// The names of Windows computers and of what pretends to be one.
    NetBios,
    /// The first step of SNMP version 3, which everybody gets an answer to.
    SnmpEngine,
}

/// One question as it goes out. Keep it: an answer is only understood beside it.
#[derive(Clone, Debug)]
pub struct Question {
    pub common: Common,
    pub packet: Packet,
    /// What tells an answer to us from one to somebody else.
    number: String,
    /// Whether one more question follows from the answers.
    more: bool,
}

/// What one answer says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub seen: Vec<Observation>,
    /// What may be asked of the same address now, and of no other.
    pub then: Vec<Trace>,
}

impl Common {
    pub const ALL: [Common; 5] = [
        Common::Onvif,
        Common::Mdns,
        Common::Ssdp,
        Common::NetBios,
        Common::SnmpEngine,
    ];

    /// The word in settings and in reports.
    pub fn id(self) -> &'static str {
        match self {
            Common::Onvif => "onvif",
            Common::Mdns => "mdns",
            Common::Ssdp => "ssdp",
            Common::NetBios => "netbios",
            Common::SnmpEngine => "snmp_engine",
        }
    }

    pub fn from_id(id: &str) -> Option<Common> {
        Common::ALL.into_iter().find(|common| common.id() == id)
    }

    /// The field that tells sixty devices at one address apart.
    pub fn one_is(self) -> &'static str {
        match self {
            Common::Onvif => "onvif.endpoint",
            Common::Mdns => "mdns.host",
            Common::Ssdp => "ssdp.server",
            Common::NetBios => "netbios.mac",
            Common::SnmpEngine => "snmp.engine_id",
        }
    }

    /// What is asked, for the page that shows it to a person.
    pub fn says(self) -> &'static str {
        match self {
            Common::Onvif => {
                "WS-Discovery to 239.255.255.250, UDP port 3702, or to one address: three questions \
                 (Device, NetworkVideoTransmitter, everything), each sent three times"
            }
            Common::Mdns => {
                "mDNS to 224.0.0.251, UDP port 5353: which services are there, and then their details"
            }
            Common::Ssdp => {
                "UPnP M-SEARCH for everything to 239.255.255.250, UDP port 1900, sent twice"
            }
            Common::NetBios => "the NetBIOS node status, UDP port 137, to one address",
            Common::SnmpEngine => {
                "one SNMP version 3 question without a user, UDP port 161, to one address"
            }
        }
    }

    /// The questions, each with a number of its own.
    pub fn questions(self) -> Vec<Question> {
        match self {
            Common::Onvif => wsd::questions(),
            Common::Mdns => vec![mdns::question()],
            Common::Ssdp => vec![ssdp::question()],
            Common::NetBios => vec![netbios::question()],
            Common::SnmpEngine => vec![engine::question()],
        }
    }
}

impl Question {
    /// What this datagram says about whoever sent it.
    pub fn read(&self, heard: &Heard) -> Result<Read, Unread> {
        let via = heard.from.to_string();
        let read = match self.common {
            Common::Onvif => wsd::read(&self.number, heard, &via),
            Common::Mdns => mdns::read(heard, &via),
            Common::Ssdp => ssdp::read(heard, &via),
            Common::NetBios => netbios::read(&heard.bytes, heard.at, &via).map(Read::only),
            Common::SnmpEngine => engine::read(&heard.bytes, heard.at, &via).map(Read::only),
        }?;
        Ok(Read {
            seen: read.seen.into_iter().map(Observation::cut).collect(),
            ..read
        })
    }

    /// The second and last question, where the answers to the first one name things whose details
    /// they leave out.
    pub fn next(&self, heard: &[Heard]) -> Option<Question> {
        (self.common == Common::Mdns && self.more)
            .then(|| mdns::details(heard))
            .flatten()
    }
}

impl Read {
    pub(crate) fn only(seen: Vec<Observation>) -> Read {
        Read {
            seen,
            then: Vec::new(),
        }
    }
}

/// A random UUID (version 4) as text.
pub(crate) fn new_number() -> String {
    let (a, b) = (util::random_u64(), util::random_u64());
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        (b >> 48) & 0x3fff | 0x8000,
        b & 0xffff_ffff_ffff
    )
}

/// What a list of values becomes: nothing, the one, or the list.
pub(crate) fn one_or_all(mut values: Vec<String>) -> Option<serde_json::Value> {
    values.retain(|value| !value.trim().is_empty());
    let mut known = std::collections::HashSet::new();
    values.retain(|value| known.insert(value.clone()));
    values.truncate(nocturne_identify::LIST_MAX);
    match values.len() {
        0 => None,
        1 => values.pop().map(Into::into),
        _ => Some(values.into()),
    }
}

#[cfg(test)]
mod tests;
