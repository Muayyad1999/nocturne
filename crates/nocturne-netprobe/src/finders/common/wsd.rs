//! WS-Discovery (OASIS/Microsoft, April 2005) as ONVIF Core chapter 9 uses it, and the one further
//! question that printers and Windows computers answer about themselves.

use std::net::IpAddr;

use nocturne_identify::Observation;
use nocturne_identify::finder::{Hear, Packet, To, Unread, mac};
use nocturne_onvif::xml::{self, Element};

use super::{Common, Question, Read, new_number, one_or_all};
use crate::finders::Heard;
use crate::traces::Trace;

const PORT: u16 = 3702;
const GROUP: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(239, 255, 255, 250));
const DISCOVERY: &str = "http://schemas.xmlsoap.org/ws/2005/04/discovery";
const ADDRESSING: &str = "http://schemas.xmlsoap.org/ws/2004/08/addressing";
const DEVICE: &str = "http://www.onvif.org/ver10/device/wsdl";
const NETWORK: &str = "http://www.onvif.org/ver10/network/wsdl";

/// The same datagram again after this, because UDP loses some and devices ignore a number they have
/// answered already.
const AGAIN_MS: [u64; 2] = [250, 1_000];
/// Devices of the Windows kind take up to 5 s to answer, as their profile allows.
const HEAR_MS: u64 = 5_000;
/// How many services one answer may point to.
const SERVICES: usize = 32;

/// Three questions and not one with three types: a device answers only when *all* types in a
/// question are its own.
pub(super) fn questions() -> Vec<Question> {
    let types = [
        (Some("tds:Device"), "tds", DEVICE),
        (Some("dn:NetworkVideoTransmitter"), "dn", NETWORK),
        (None, "", ""),
    ];
    types
        .into_iter()
        .enumerate()
        .map(|(nth, (types, prefix, space))| {
            let number = new_number();
            Question {
                common: Common::Onvif,
                packet: Packet {
                    to: vec![To::Group, To::OneAddress],
                    port: PORT,
                    group: Some(GROUP),
                    bytes: probe(&number, types, prefix, space).into_bytes(),
                    again_ms: AGAIN_MS.to_vec(),
                    hear_ms: HEAR_MS,
                    // What a camera says when it is plugged in goes to everybody; hearing it once
                    // is enough for the three.
                    hear: (nth == 0).then_some(Hear {
                        udp: PORT,
                        join: Some(GROUP),
                        always: true,
                    }),
                },
                number,
                more: false,
            }
        })
        .collect()
}

fn probe(number: &str, types: Option<&str>, prefix: &str, space: &str) -> String {
    let (declared, types) = match types {
        Some(types) => (
            format!(" xmlns:{prefix}=\"{space}\""),
            format!("<d:Types>{types}</d:Types>"),
        ),
        None => Default::default(),
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\" xmlns:a=\"{ADDRESSING}\" \
         xmlns:d=\"{DISCOVERY}\"{declared}><s:Header><a:MessageID>urn:uuid:{number}</a:MessageID>\
         <a:To>urn:schemas-xmlsoap-org:ws:2005:04:discovery</a:To>\
         <a:Action>{DISCOVERY}/Probe</a:Action></s:Header>\
         <s:Body><d:Probe>{types}</d:Probe></s:Body></s:Envelope>"
    )
}

pub(super) fn read(number: &str, heard: &Heard, via: &str) -> Result<Read, Unread> {
    let envelope = xml::read(&heard.bytes).map_err(|error| Unread::Broken(error.to_string()))?;
    let body = envelope.child("Body").ok_or(Unread::NotAnAnswer)?;
    let (matches, announced): (Vec<&Element>, bool) = if let Some(all) = body.child("ProbeMatches")
    {
        (all.each("ProbeMatch").collect(), false)
    } else if let Some(hello) = body.child("Hello") {
        (vec![hello], true)
    } else {
        // The questions of others, a `Bye`, a fault.
        return Err(Unread::NotAnAnswer);
    };
    let answers = envelope.said("Header/RelatesTo");
    if !announced
        && let Some(answers) = answers
        && !same_number(answers, number)
    {
        return Err(Unread::ToSomebodyElse);
    }
    let from = heard.from.ip();
    let about = match matches.as_slice() {
        [] => return Err(Unread::NotAnAnswer),
        [one] => *one,
        // Somebody who answers for others. What he says of them is theirs to say; only what names
        // the sender's own address is about the sender.
        many => many
            .iter()
            .copied()
            .find(|one| services(one).iter().any(|service| service.host == from))
            .ok_or(Unread::ToSomebodyElse)?,
    };
    let mut read = read_match(about, from, heard.at, via);
    if announced {
        read.seen = read.seen.into_iter().map(Observation::announced).collect();
    } else if answers.is_none() {
        read.seen = read
            .seen
            .into_iter()
            .map(|seen| seen.because("the answer does not say which question it answers"))
            .collect();
    }
    Ok(read)
}

fn read_match(about: &Element, from: IpAddr, at: i64, via: &str) -> Read {
    let text = |path: &str| about.said(path).unwrap_or_default();
    let endpoint = text("EndpointReference/Address");
    let types: Vec<String> = text("Types")
        .split_ascii_whitespace()
        // The prefix is the device's own choice and says nothing.
        .map(|name| {
            name.rsplit_once(':')
                .map_or(name, |(_, name)| name)
                .to_owned()
        })
        .collect();
    let scopes: Vec<(String, String)> = text("Scopes")
        .split_ascii_whitespace()
        .filter_map(scope)
        .collect();
    let is_onvif = !scopes.is_empty()
        || types.iter().any(|name| name.starts_with("NetworkVideo"));

    let mut seen = Vec::new();
    let mut say = |field: &str, value: Option<serde_json::Value>| {
        seen.extend(value.map(|value| Observation::value(field, value, at, via)));
    };
    let mut then = Vec::new();
    if is_onvif {
        say("onvif.answers", Some(true.into()));
        say("onvif.types", one_or_all(types));
        say("onvif.endpoint", one_or_all(vec![endpoint.to_owned()]));
        for (field, categories) in [
            ("onvif.scope.hardware", &["hardware"][..]),
            ("onvif.scope.name", &["name"]),
            ("onvif.scope.location", &["location"]),
            ("onvif.scope.serial", &["serialnumber", "serial"]),
            ("onvif.scope.mac", &["macaddress", "mac"]),
        ] {
            let values = scopes
                .iter()
                .filter(|(category, _)| categories.contains(&category.as_str()))
                .filter_map(|(_, value)| match field {
                    "onvif.scope.mac" => mac(value),
                    _ => Some(value.clone()),
                })
                .collect();
            say(field, one_or_all(values));
        }
    } else {
        say("wsd.types", one_or_all(types));
        // Only from whoever answered, whatever else the answer names.
        then = services(about)
            .into_iter()
            .filter(|service| service.host == from && !service.tls)
            .map(|service| Trace::WsDescription {
                port: service.port,
                path: service.path,
                endpoint: endpoint.to_owned(),
            })
            .take(1)
            .collect();
    }
    Read { seen, then }
}

/// `onvif://www.onvif.org/name/Gate%20North` → `name`, `Gate North`.
fn scope(text: &str) -> Option<(String, String)> {
    const FRONT: &str = "onvif://www.onvif.org/";
    let front = text.get(..FRONT.len())?;
    if !front.eq_ignore_ascii_case(FRONT) {
        return None;
    }
    let (category, value) = text[FRONT.len()..].split_once('/').unwrap_or_else(|| {
        // `onvif://www.onvif.org/ptz`: says that it is an ONVIF device, and no more.
        (&text[FRONT.len()..], "")
    });
    Some((category.to_ascii_lowercase(), decoded(value)))
}

/// Percent signs undone. What does not come out as letters is shown with marks, never dropped.
pub(crate) fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let digits = bytes
            .get(at + 1..at + 3)
            .filter(|_| bytes[at] == b'%')
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .filter(|pair| pair.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match digits {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn same_number(answers: &str, number: &str) -> bool {
    // Some write `uuid:` for `urn:uuid:`, some in capitals.
    answers
        .rsplit(':')
        .next()
        .is_some_and(|said| said.eq_ignore_ascii_case(number))
}

struct ServiceAt {
    tls: bool,
    host: IpAddr,
    port: u16,
    path: String,
}

/// The addresses the answer gives for itself, as far as they are numbers.
fn services(about: &Element) -> Vec<ServiceAt> {
    about
        .said("XAddrs")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .take(SERVICES)
        .filter_map(|address| {
            let (tls, host, port, path) = crate::traces::web::address_of(address)?;
            Some(ServiceAt {
                tls,
                host,
                port,
                path,
            })
        })
        .collect()
}

/// The question to a printer or a Windows computer for its maker, model and name: `Get` of
/// WS-Transfer, which the Devices Profile for Web Services answers without a login.
pub(crate) fn describe(endpoint: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\" xmlns:a=\"{ADDRESSING}\">\
         <s:Header><a:To>{}</a:To>\
         <a:Action>http://schemas.xmlsoap.org/ws/2004/09/transfer/Get</a:Action>\
         <a:MessageID>urn:uuid:{}</a:MessageID>\
         <a:ReplyTo><a:Address>{ADDRESSING}/role/anonymous</a:Address></a:ReplyTo>\
         </s:Header><s:Body/></s:Envelope>",
        escaped(endpoint),
        new_number(),
    )
}

/// What came out of a device goes back to it as text and as nothing else.
fn escaped(text: &str) -> String {
    text.chars()
        .filter(|letter| !letter.is_control())
        .fold(String::new(), |mut out, letter| {
            match letter {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                other => out.push(other),
            }
            out
        })
}

/// The answer to [`describe`].
pub(crate) fn read_description(
    bytes: &[u8],
    at: i64,
    via: &str,
) -> Result<Vec<Observation>, String> {
    let answer = xml::read(bytes).map_err(|error| error.to_string())?;
    let model = answer.find("ThisModel");
    let device = answer.find("ThisDevice");
    let seen: Vec<Observation> = [
        ("wsd.manufacturer", model, "Manufacturer"),
        ("wsd.model", model, "ModelName"),
        ("wsd.serial", device, "SerialNumber"),
        ("wsd.firmware", device, "FirmwareVersion"),
        ("wsd.friendly_name", device, "FriendlyName"),
    ]
    .into_iter()
    .filter_map(|(field, part, name)| {
        Some(Observation::value(field, part?.said(name)?, at, via))
    })
    .collect();
    if seen.is_empty() {
        return Err("it describes neither its model nor itself".to_owned());
    }
    Ok(seen)
}
