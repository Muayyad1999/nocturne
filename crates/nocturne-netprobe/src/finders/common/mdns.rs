//! What devices announce in their own segment (RFC 6762, RFC 6763).
//!
//! Asked from an ordinary port, a device answers us alone and keeps to what was asked (6762, 6.7);
//! so the kinds of service worth knowing are asked for by name in the first packet, together with
//! the question which others there are, and [`details`] asks for what was left out.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};

use hickory_resolver::proto::op::{Message, MessageType, Query};
use hickory_resolver::proto::rr::{Name, RData, RecordType};
use nocturne_identify::Observation;
use nocturne_identify::finder::{Hear, Packet, QUESTION_MAX, To, Unread, mac};

use super::{Common, Question, Read, one_or_all};
use crate::finders::Heard;

const PORT: u16 = 5353;
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// Which kinds of service are there at all.
const SERVICES: &str = "_services._dns-sd._udp.local.";
/// The kind whose text names the board a device is built on.
const DEVICE_INFO: &str = "_device-info._tcp";
/// Services asked for at once: what tells a camera, a printer, a television, a speaker, a store or
/// a computer from the others. What is not here comes with the second question.
const KNOWN: [&str; 20] = [
    "_axis-video._tcp",
    "_axis-nvr._tcp",
    "_ipp._tcp",
    "_printer._tcp",
    "_pdl-datastream._tcp",
    "_uscan._tcp",
    "_http._tcp",
    "_rtsp._tcp",
    "_hap._tcp",
    "_googlecast._tcp",
    "_airplay._tcp",
    "_raop._tcp",
    "_sonos._tcp",
    "_hue._tcp",
    "_shelly._tcp",
    "_esphomelib._tcp",
    "_smb._tcp",
    "_nut._tcp",
    "_workstation._tcp",
    DEVICE_INFO,
];
/// Services of one answer that are looked at.
const INSTANCES: usize = 256;

/// The names makers use in the text of a service, and the field each belongs to. Lower case, as the
/// standard compares them without case.
const TEXTS: [(&str, &[&str]); 11] = [
    ("mdns.txt.ty", &["ty"]),
    ("mdns.txt.note", &["note"]),
    ("mdns.txt.usb_mfg", &["usb_mfg"]),
    ("mdns.txt.usb_mdl", &["usb_mdl"]),
    ("mdns.txt.manufacturer", &["manufacturer", "vendor"]),
    ("mdns.txt.model", &["model", "md", "am", "modelid"]),
    ("mdns.txt.serial", &["serial", "serialnumber", "sn"]),
    ("mdns.txt.firmware", &["firmware", "fw", "fv"]),
    ("mdns.txt.name", &["name", "fn"]),
    ("mdns.txt.mac", &["mac", "macaddress", "deviceid"]),
    ("mdns.device_info", &[]),
];

pub(super) fn question() -> Question {
    let services = KNOWN.iter().map(|kind| format!("{kind}.local."));
    let asked: Vec<(Name, RecordType)> = std::iter::once(SERVICES.to_owned())
        .chain(services)
        .filter_map(|name| Some((Name::from_ascii(name).ok()?, RecordType::PTR)))
        .collect();
    packet(&asked, true)
}

fn packet(asked: &[(Name, RecordType)], more: bool) -> Question {
    let mut message = Message::query();
    let mut bytes = Vec::new();
    for (name, kind) in asked {
        message.add_query(Query::query(name.clone(), *kind));
        // One datagram that no network card has to cut in two.
        match message.to_vec() {
            Ok(longer) if longer.len() <= QUESTION_MAX => bytes = longer,
            _ => break,
        }
    }
    Question {
        common: Common::Mdns,
        packet: Packet {
            to: vec![To::Group, To::OneAddress],
            port: PORT,
            group: Some(GROUP.into()),
            bytes,
            again_ms: vec![1_000],
            hear_ms: 3_000,
            hear: more.then_some(Hear {
                udp: PORT,
                join: Some(GROUP.into()),
                always: true,
            }),
        },
        number: String::new(),
        more,
    }
}

/// `_ipp._tcp` of `Floor 2._ipp._tcp.local.` and the name before it; `None` for everything that is
/// no service.
fn service(name: &Name) -> Option<(String, Option<String>)> {
    let labels: Vec<String> = name
        .iter()
        .map(|label| String::from_utf8_lossy(label).into_owned())
        .collect();
    let (local, rest) = labels.split_last()?;
    let (way, rest) = rest.split_last()?;
    let (kind, rest) = rest.split_last()?;
    let ways = ["_tcp", "_udp"];
    let is_service = local.eq_ignore_ascii_case("local")
        && ways.iter().any(|known| way.eq_ignore_ascii_case(known))
        && kind.starts_with('_')
        // `_color._sub._ipp._tcp.local.` is a question, not a service.
        && !rest.last().is_some_and(|label| label == "_sub");
    is_service.then(|| {
        let name = (!rest.is_empty()).then(|| rest.join("."));
        (format!("{kind}.{way}").to_ascii_lowercase(), name)
    })
}

fn host(name: &Name) -> String {
    let text = name.to_utf8();
    let text = text.trim_end_matches('.');
    match text.len().checked_sub(".local".len()) {
        Some(at) if text.is_char_boundary(at) && text[at..].eq_ignore_ascii_case(".local") => {
            text[..at].to_owned()
        }
        _ => text.to_owned(),
    }
}

fn message(bytes: &[u8]) -> Result<Message, Unread> {
    let message = Message::from_vec(bytes)
        .map_err(|_| Unread::Broken("it is no answer in the form of DNS".to_owned()))?;
    if message.metadata.message_type != MessageType::Response {
        // The questions of others come by all the time.
        return Err(Unread::NotAnAnswer);
    }
    Ok(message)
}

pub(super) fn read(heard: &Heard, via: &str) -> Result<Read, Unread> {
    let message = message(&heard.bytes)?;
    let from = heard.from.ip();

    // Which host has which addresses. A router that passes the announcements of another segment on
    // sends them from its own address; what belongs to a host that is not at this address is not
    // about it.
    let mut addresses: BTreeMap<String, Vec<IpAddr>> = BTreeMap::new();
    let mut hosts: BTreeMap<(String, String), String> = BTreeMap::new();
    for record in message.all_sections() {
        match &record.data {
            RData::A(address) => addresses
                .entry(host(&record.name))
                .or_default()
                .push(address.0.into()),
            RData::AAAA(address) => addresses
                .entry(host(&record.name))
                .or_default()
                .push(address.0.into()),
            RData::SRV(at) => {
                if let Some((kind, Some(name))) = service(&record.name) {
                    hosts.insert((kind, name), host(&at.target));
                }
            }
            _ => {}
        }
    }
    let is_elsewhere = |host: &String| {
        addresses
            .get(host)
            .is_some_and(|known| !known.contains(&from) && known.iter().any(|ip| ip.is_ipv4() == from.is_ipv4()))
    };
    let of_another =
        |kind: &str, name: &str| {
            hosts
                .get(&(kind.to_owned(), name.to_owned()))
                .is_some_and(is_elsewhere)
        };

    let mut kinds = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut texts: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut others = false;
    for record in message.all_sections().take(INSTANCES) {
        match &record.data {
            RData::PTR(target) => {
                let Some((kind, name)) = service(&target.0) else {
                    continue;
                };
                match name {
                    Some(name) if of_another(&kind, &name) => others = true,
                    Some(name) => {
                        kinds.insert(kind);
                        names.insert(name);
                    }
                    // An entry of the list of kinds.
                    None => {
                        kinds.insert(kind);
                    }
                }
            }
            RData::SRV(_) => {
                if let Some((kind, Some(name))) = service(&record.name) {
                    if of_another(&kind, &name) {
                        others = true;
                    } else {
                        kinds.insert(kind);
                        names.insert(name);
                    }
                }
            }
            RData::TXT(text) => {
                let Some((kind, Some(name))) = service(&record.name) else {
                    continue;
                };
                if of_another(&kind, &name) {
                    others = true;
                    continue;
                }
                for entry in &text.txt_data {
                    let entry = String::from_utf8_lossy(entry);
                    let Some((key, value)) = entry.split_once('=') else {
                        continue;
                    };
                    let key = key.to_ascii_lowercase();
                    if kind == DEVICE_INFO {
                        if key == "model" {
                            texts
                                .entry("mdns.device_info")
                                .or_default()
                                .push(format!("model={value}"));
                        }
                        continue;
                    }
                    let field = TEXTS
                        .iter()
                        .find(|(_, keys)| keys.contains(&key.as_str()))
                        .map(|(field, _)| *field);
                    let value = match field {
                        Some("mdns.txt.mac") => mac(value),
                        _ => Some(value.trim().to_owned()),
                    };
                    if let (Some(field), Some(value)) = (field, value) {
                        texts.entry(field).or_default().push(value);
                    }
                }
            }
            _ => {}
        }
    }
    let own_hosts: Vec<String> = hosts
        .iter()
        .filter(|((kind, name), _)| !of_another(kind, name))
        .map(|(_, host)| host.clone())
        .chain(
            addresses
                .iter()
                .filter(|(_, known)| known.contains(&from))
                .map(|(host, _)| host.clone()),
        )
        .collect();

    let mut seen = Vec::new();
    let mut say = |field: &str, values: Vec<String>| {
        seen.extend(
            one_or_all(values).map(|value| Observation::value(field, value, heard.at, via)),
        );
    };
    say("mdns.type", kinds.into_iter().collect());
    say("mdns.name", names.into_iter().collect());
    say("mdns.host", own_hosts);
    for (field, _) in TEXTS {
        say(field, texts.remove(field).unwrap_or_default());
    }
    if seen.is_empty() {
        return Err(if others {
            Unread::ToSomebodyElse
        } else {
            Unread::NotAnAnswer
        });
    }
    if heard.from.port() == PORT && message.queries.is_empty() {
        seen = seen.into_iter().map(Observation::announced).collect();
    }
    Ok(Read::only(seen))
}

/// The question for the services whose kind we had not asked for, and for the texts of those whose
/// answer named them and no more.
pub(super) fn details(heard: &[Heard]) -> Option<Question> {
    let mut kinds = BTreeSet::new();
    let mut bare = BTreeSet::new();
    let mut told = BTreeSet::new();
    for message in heard.iter().filter_map(|heard| message(&heard.bytes).ok()) {
        for record in message.all_sections().take(INSTANCES) {
            match &record.data {
                RData::PTR(target) => match service(&target.0) {
                    Some((kind, None)) => {
                        kinds.insert(kind);
                    }
                    Some((_, Some(_))) => {
                        bare.insert(target.0.clone());
                    }
                    None => {}
                },
                RData::TXT(_) => {
                    told.insert(record.name.clone());
                }
                _ => {}
            }
        }
    }
    let asked: Vec<(Name, RecordType)> = kinds
        .into_iter()
        .filter(|kind| !KNOWN.contains(&kind.as_str()))
        .filter_map(|kind| {
            let name = Name::from_utf8(format!("{kind}.local.")).ok()?;
            Some((name, RecordType::PTR))
        })
        .chain(
            bare.difference(&told)
                .map(|name| (name.clone(), RecordType::TXT)),
        )
        .collect();
    (!asked.is_empty()).then(|| packet(&asked, false))
}
