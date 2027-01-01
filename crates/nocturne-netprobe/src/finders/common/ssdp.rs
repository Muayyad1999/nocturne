//! UPnP: the search (SSDP) and the description a device gives of itself.

use std::net::{IpAddr, Ipv4Addr};

use nocturne_identify::Observation;
use nocturne_identify::finder::{Hear, Packet, To, Unread};
use nocturne_onvif::xml;

use super::{Common, Question, Read, one_or_all};
use crate::finders::Heard;
use crate::manners;
use crate::traces::{Trace, web};

const PORT: u16 = 1900;
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// Devices spread their answers over this many seconds.
const WITHIN_S: u32 = 2;

pub(super) fn question() -> Question {
    let text = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {GROUP}:{PORT}\r\nMAN: \"ssdp:discover\"\r\nMX: {WITHIN_S}\r\n\
         ST: ssdp:all\r\nUSER-AGENT: {}\r\n\r\n",
        manners::NAME
    );
    Question {
        common: Common::Ssdp,
        packet: Packet {
            to: vec![To::Group],
            port: PORT,
            group: Some(GROUP.into()),
            bytes: text.into_bytes(),
            again_ms: vec![1_000],
            hear_ms: 5_000,
            hear: Some(Hear {
                udp: PORT,
                join: Some(GROUP.into()),
                always: true,
            }),
        },
        number: String::new(),
        more: false,
    }
}

pub(super) fn read(heard: &Heard, via: &str) -> Result<Read, Unread> {
    let text = String::from_utf8_lossy(&heard.bytes);
    let mut lines = text.split('\n').map(str::trim);
    let first = lines.next().unwrap_or_default();
    let announced = first.starts_with("NOTIFY ");
    if !announced && !first.starts_with("HTTP/1.") {
        return Err(Unread::NotAnAnswer);
    }
    if !announced && first.split(' ').nth(1) != Some("200") {
        return Err(Unread::Broken(
            "it answers a search with an error".to_owned(),
        ));
    }
    let header = |name: &str| {
        text.split('\n')
            .filter_map(|line| line.split_once(':'))
            .find(|(said, _)| said.trim().eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
    };
    if announced && header("NTS").is_some_and(|kind| !kind.eq_ignore_ascii_case("ssdp:alive")) {
        // It says goodbye: no word about what it is.
        return Err(Unread::NotAnAnswer);
    }
    let kind = header(if announced { "NT" } else { "ST" })
        .filter(|kind| kind.starts_with("urn:") && kind.contains(":device:"));
    let mut seen: Vec<Observation> = [
        ("ssdp.server", header("SERVER")),
        ("ssdp.device_type", kind),
    ]
    .into_iter()
    .filter_map(|(field, value)| Some(Observation::value(field, value?, heard.at, via)))
    .collect();
    if announced {
        seen = seen.into_iter().map(Observation::announced).collect();
    }
    let then = header("LOCATION")
        .and_then(|location| description(location, heard.from.ip()))
        .into_iter()
        .collect::<Vec<_>>();
    if seen.is_empty() && then.is_empty() {
        return Err(Unread::Broken("nothing it should say is in it".to_owned()));
    }
    Ok(Read { seen, then })
}

/// The question for the description, only when it is at the address that answered: else any device
/// could make this computer call any other.
pub(crate) fn description(location: &str, from: IpAddr) -> Option<Trace> {
    let (tls, host, port, path) = web::address_of(location)?;
    (host == from && !tls).then_some(Trace::Description { port, path })
}

/// The description of a UPnP device. What stands in the outermost device is about the box; the
/// devices inside it are its parts.
pub(crate) fn read_description(
    bytes: &[u8],
    at: i64,
    via: &str,
) -> Result<Vec<Observation>, String> {
    let root = xml::read(bytes).map_err(|error| error.to_string())?;
    let device = root.child("device").ok_or("it describes no device")?;
    let said = |name: &str| device.said(name).map(str::to_owned);
    // `modelName` is sometimes a word like "Network Camera" and the number stands beside it.
    let model = match (said("modelName"), said("modelNumber")) {
        (Some(name), Some(number)) if is_plain(&name) => Some(number),
        (Some(name), _) => Some(name),
        (None, number) => number,
    };
    let seen: Vec<Observation> = [
        ("ssdp.device_type", said("deviceType")),
        ("ssdp.manufacturer", said("manufacturer")),
        ("ssdp.model", model),
        ("ssdp.serial", said("serialNumber")),
        ("ssdp.friendly_name", said("friendlyName")),
    ]
    .into_iter()
    .filter_map(|(field, value)| {
        Some(Observation::value(
            field,
            one_or_all(vec![value?])?,
            at,
            via,
        ))
    })
    .collect();
    if seen.is_empty() {
        return Err("it describes a device and says nothing about it".to_owned());
    }
    Ok(seen)
}

/// A name without a single digit in it names a sort of thing, not a model.
fn is_plain(name: &str) -> bool {
    !name.chars().any(|letter| letter.is_ascii_digit())
}
