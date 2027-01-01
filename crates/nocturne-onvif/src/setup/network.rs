//! Its ports, who may talk to it, and whether it answers a search.

use std::collections::BTreeSet;
use std::net::IpAddr;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::Value;

use super::{
    Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, change, choices, span,
};
use crate::ask::{Args, Request, Unasked};
use crate::clock::truth;
use crate::device::same_network;
use crate::failure::Failure;
use crate::ns;
use crate::op::Op;
use crate::xml::Element;

// ---------------------------------------------------------------------- ports

pub(super) struct Ports;

const PROTOCOLS: [(&str, &str); 3] = [("http", "HTTP"), ("https", "HTTPS"), ("rtsp", "RTSP")];

async fn load_ports(sheet: &mut Sheet<'_>) -> Result<Element, Failure> {
    let answer = sheet.ask(Op::GetNetworkProtocols, Args::none()).await?;
    let all = Element::new("", "All").with_all(answer.1.each("NetworkProtocols").cloned());
    let thing = sheet.keep(Key::Ports, Op::GetNetworkProtocols, Some(all));
    Ok(thing.is.clone().unwrap_or_else(|| Element::new("", "All")))
}

pub(crate) fn ports(all: &Element) -> Found {
    let mut found = Found::default();
    for (ours, theirs) in PROTOCOLS {
        let Some(entry) = named(all, theirs) else {
            continue;
        };
        let port = entry.said("Port").and_then(|port| port.parse::<u16>().ok());
        found.tell(ours, port.map_or(Value::Null, Value::from));
        if entry.said("Enabled").and_then(truth) == Some(false) {
            found.note(format!("{theirs} is switched off."));
        }
        if entry.each("Port").count() > 1 {
            found.note(format!("{theirs} has more ports than this one."));
        }
    }
    found
}

fn named<'e>(all: &'e Element, name: &str) -> Option<&'e Element> {
    all.elements().find(|entry| {
        entry
            .said("Name")
            .is_some_and(|known| known.eq_ignore_ascii_case(name))
    })
}

#[async_trait]
impl Property for Ports {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(ports(&load_ports(sheet).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let found = self.read(sheet, to).await?;
        Ok(found
            .values
            .keys()
            .map(|name| (name.clone(), span(1.0, 65_535.0)))
            .collect())
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let before = ports(&load_ports(sheet).await?);
        want.only_told(&before)?;
        for (ours, theirs) in PROTOCOLS {
            // One without a number may stay without one.
            if want.is_null(ours) && before.values.get(ours) == Some(&Value::Null) {
                continue;
            }
            let Some(port) = want.whole(ours, 1, 65_535)? else {
                continue;
            };
            let is = sheet.is(&Key::Ports)?;
            let entry = is.elements_mut().find(|entry| {
                entry
                    .said("Name")
                    .is_some_and(|known| known.eq_ignore_ascii_case(theirs))
            });
            if let Some(entry) = entry {
                match entry.child_mut("Port") {
                    Some(first) => first.set_text(port.to_string()),
                    None => entry.insert_before(
                        &["Extension"],
                        Element::new(ns::TT, "Port").with_text(port.to_string()),
                    ),
                }
            }
        }
        // Two services on one port: some devices take it and lose both.
        let is = sheet.is(&Key::Ports)?;
        for (ours, theirs) in PROTOCOLS {
            let port = |name: &str| named(is, name).and_then(|entry| entry.said("Port"));
            let twice = PROTOCOLS
                .iter()
                .find(|(_, other)| *other != theirs && port(other) == port(theirs));
            if let Some((_, other)) = twice
                && port(theirs).is_some()
                && want.names().any(|name| name == ours)
            {
                return Err(want
                    .refuse(ours, format!("is the port of {other} already"))
                    .into());
            }
        }
        Ok(match sheet.things.get(&Key::Ports) {
            Some(thing) if door_moves(thing) => Done::note(
                "From then on it is reached at the new port only, by this program, by the \
                 recorder and by everybody else.",
            ),
            _ => Done::default(),
        })
    }
}

/// An address, or a whole network, as an entry of the list stands for it.
fn entry_of(text: &str) -> Option<(IpAddr, u8)> {
    let (address, prefix) = text.split_once('/').unwrap_or((text, "32"));
    match (address.parse(), prefix.parse::<u8>()) {
        (Ok(IpAddr::V4(address)), Ok(prefix)) if prefix <= 32 => {
            Some((IpAddr::V4(address), prefix))
        }
        _ => None,
    }
}

/// Whether the port at which questions like ours arrive becomes another one.
pub(super) fn door_moves(thing: &Thing) -> bool {
    let door = |all: &Option<Element>| {
        let found = all.as_ref().map(ports).unwrap_or_default();
        ["http", "https"].map(|name| found.values.get(name).cloned())
    };
    door(&thing.was) != door(&thing.is)
}

pub(super) fn ports_request(thing: &Thing) -> Result<Request, Unasked> {
    let all: Vec<&Element> = thing.is.iter().flat_map(Element::elements).collect();
    change(
        Op::SetNetworkProtocols,
        Args::none().wholes("protocols", all),
    )
}

// ------------------------------------------------------------ who may talk to it

pub(super) struct Allow;

async fn load_filter(sheet: &mut Sheet<'_>) -> Result<Element, Failure> {
    let answer = sheet.ask(Op::GetIPAddressFilter, Args::none()).await?;
    let told = answer.1.child("IPAddressFilter").cloned();
    let told = told.unwrap_or_else(|| Element::new(ns::TT, "IPAddressFilter"));
    let thing = sheet.keep(Key::Filter, Op::GetIPAddressFilter, Some(told));
    Ok(thing.is.clone().unwrap_or_else(|| Element::new("", "")))
}

/// `only` or `never`, and the addresses the word is about.
pub(crate) fn filter(told: &Element) -> Found {
    let mut found = Found::default();
    let addresses: Vec<String> = told
        .each("IPv4Address")
        .filter_map(|entry| {
            let address = entry.said("Address")?;
            Some(match entry.said("PrefixLength") {
                Some(prefix) if prefix != "32" => format!("{address}/{prefix}"),
                _ => address.to_owned(),
            })
        })
        .collect();
    let kind = match told.said("Type") {
        Some(kind) if kind.eq_ignore_ascii_case("Allow") => "only",
        Some(kind) if kind.eq_ignore_ascii_case("Deny") => "never",
        _ => {
            found.note("The device does not say who may talk to it.");
            return found;
        }
    };
    // The standard has no switch for it. A list without an entry holds nobody
    // back, and that is what "off" is written as.
    // Which word stands over an empty list says nothing, and a device may well
    // have the other one there.
    let of_ipv6 = told.child("IPv6Address").is_some();
    let enabled = !addresses.is_empty() || of_ipv6;
    found.tell("enabled", enabled);
    found.tell("kind", enabled.then_some(kind));
    found.tell("only", Vec::<String>::new());
    found.tell("never", Vec::<String>::new());
    found.tell(kind, addresses);
    if of_ipv6 {
        found.note("It has addresses of IPv6 on this list too, which stay as they are.");
    }
    found
}

fn list(want: &Want<'_>, field: &str) -> Result<Option<Vec<(IpAddr, u8)>>, Unasked> {
    let Some(value) = want.get(field) else {
        return Ok(None);
    };
    let Some(entries) = value.as_array() else {
        return Err(want.refuse(field, "must be a list of addresses"));
    };
    entries
        .iter()
        .map(|entry| {
            let text = entry.as_str().unwrap_or("");
            entry_of(text).ok_or_else(|| {
                want.refuse(
                    field,
                    format!("\"{text}\" is no address of IPv4 and no network of it"),
                )
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn holds(list: &[(IpAddr, u8)], address: IpAddr) -> bool {
    list.iter()
        .any(|(network, prefix)| match (network, address) {
            (IpAddr::V4(network), IpAddr::V4(address)) => same_network(*network, address, *prefix),
            _ => false,
        })
}

#[async_trait]
impl Property for Allow {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(filter(&load_filter(sheet).await?))
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        limits.insert("kind".to_owned(), choices(["only", "never"]));
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let before = filter(&load_filter(sheet).await?);
        want.only_told(&before)?;
        let enabled = want.flag("enabled")?;
        let wanted = match want.is_null("kind") {
            true => None,
            false => want.word("kind", &["only", "never"])?,
        };
        if enabled == Some(false) {
            let given = |field: &str| {
                let list = want.get(field).and_then(Value::as_array);
                list.is_some_and(|list| !list.is_empty())
            };
            let kept = [
                ("kind", wanted.is_some()),
                ("only", given("only")),
                ("never", given("never")),
            ];
            if let Some((field, _)) = kept.iter().find(|(_, given)| *given) {
                return Err(want
                    .refuse(
                        field,
                        "means nothing while it is off: the device keeps no list then",
                    )
                    .into());
            }
        }
        // Nothing was wanted, which a device that does not say how it stands can
        // be asked for too.
        if want.names().next().is_none() {
            return Ok(Done::default());
        }
        let was = before.values.get("kind").and_then(Value::as_str);
        let kind = match wanted.or(was) {
            Some(kind) => kind,
            None if enabled == Some(false) => "never",
            None => {
                return Err(want
                    .refuse("kind", "is needed: \"only\" these, or \"never\" these")
                    .into());
            }
        };
        // The list of the other word says nothing any more.
        let given = list(want, "only")?.filter(|_| kind == "only");
        let given = match list(want, "never")?.filter(|_| kind == "never") {
            Some(never) => Some(never),
            None => given,
        };
        let same_kind = was == Some(kind);
        let entries = match (enabled, given) {
            (Some(false), _) => Vec::new(),
            (_, Some(entries)) => entries,
            (_, None) if same_kind => {
                let addresses = before.values[kind].clone();
                let mut fields = Fields::new();
                fields.insert(kind.to_owned(), addresses);
                list(&Want::new(want.way, &fields)?, kind)?.unwrap_or_default()
            }
            (_, None) => {
                return Err(want
                    .refuse(kind, "is needed: the addresses it is about")
                    .into());
            }
        };
        if entries.is_empty() && enabled != Some(false) {
            return Err(want
                .refuse(kind, "cannot be empty: switch it off instead")
                .into());
        }
        let mut done = Done::default();
        if !entries.is_empty() {
            let from = sheet.device.call().reached().from;
            let shut_out = |from: IpAddr| holds(&entries, from) != (kind == "only");
            match from {
                Some(from) if shut_out(from) => {
                    return Err(want
                        .refuse(
                            kind,
                            format!("would shut out this computer, which it sees as {from}"),
                        )
                        .into());
                }
                Some(_) => {}
                None => done.notes.push(
                    "Make sure that this computer and the recorder may still talk to it."
                        .to_owned(),
                ),
            }
        }
        let theirs = if entries.is_empty() || kind == "never" {
            "Deny"
        } else {
            "Allow"
        };
        let is = sheet.is(&Key::Filter)?;
        // The word is about both lists, and ours speaks of one of them.
        let turned = is.said("Type").is_some_and(|was| was != theirs);
        if is.child("IPv6Address").is_some() && (turned || entries.is_empty()) {
            return Err(want
                .refuse(
                    "kind",
                    "cannot be turned around here: the device has addresses of IPv6 on this \
                     list too, and they would mean the opposite",
                )
                .into());
        }
        is.remove("Type");
        is.remove("IPv4Address");
        let after = ["IPv4Address", "IPv6Address", "Extension"];
        is.insert_before(&after, Element::new(ns::TT, "Type").with_text(theirs));
        for (address, prefix) in entries {
            is.insert_before(
                &["IPv6Address", "Extension"],
                Element::new(ns::TT, "IPv4Address")
                    .with(Element::new(ns::TT, "Address").with_text(address.to_string()))
                    .with(Element::new(ns::TT, "PrefixLength").with_text(prefix.to_string())),
            );
        }
        Ok(done)
    }

    /// A list is the same in another order, and `10.0.0.5/32` is `10.0.0.5`.
    fn is_so(&self, found: &Value, wanted: &Value, _now: DateTime<Utc>) -> bool {
        let list = |value: &Value| -> Option<BTreeSet<(IpAddr, u8)>> {
            let entries = value.as_array()?.iter();
            entries.map(|entry| entry_of(entry.as_str()?)).collect()
        };
        found == wanted || (list(found).is_some() && list(found) == list(wanted))
    }
}

pub(super) fn allow_request(thing: &Thing) -> Result<Request, Unasked> {
    change(
        Op::SetIPAddressFilter,
        Args::none().wholes("filter", &thing.is),
    )
}

// --------------------------------------------------- whether it answers a search

pub(super) struct Search;

async fn load_search(sheet: &mut Sheet<'_>) -> Result<Element, Failure> {
    let answer = sheet.ask(Op::GetDiscoveryMode, Args::none()).await?;
    let told = answer.1.child("DiscoveryMode").cloned();
    let told = told.unwrap_or_else(|| Element::new(ns::TT, "DiscoveryMode"));
    let thing = sheet.keep(Key::Search, Op::GetDiscoveryMode, Some(told));
    Ok(thing.is.clone().unwrap_or_else(|| Element::new("", "")))
}

pub(crate) fn search(told: &Element) -> Found {
    let mut found = Found::default();
    match told.text() {
        "Discoverable" => found.tell("enabled", true),
        "NonDiscoverable" => found.tell("enabled", false),
        _ => found.note("The device does not say whether it answers a search."),
    }
    found
}

#[async_trait]
impl Property for Search {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(search(&load_search(sheet).await?))
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        want.only_told(&search(&load_search(sheet).await?))?;
        let Some(enabled) = want.flag("enabled")? else {
            return Ok(Done::default());
        };
        let word = if enabled {
            "Discoverable"
        } else {
            "NonDiscoverable"
        };
        sheet.is(&Key::Search)?.set_text(word);
        Ok(if enabled {
            Done::default()
        } else {
            Done::note(
                "It is then found by its address only: after a wrong address or a factory reset \
                 no search will show it.",
            )
        })
    }
}

pub(super) fn search_request(thing: &Thing) -> Result<Request, Unasked> {
    let on = thing
        .is
        .as_ref()
        .is_some_and(|is| is.text() == "Discoverable");
    change(Op::SetDiscoveryMode, Args::none().with("enabled", on))
}
