//! Its address, the gateway and the name servers: the settings after which a
//! mistake is a ladder.
//!
//! The standard has a request of its own for each of the three, and the order
//! decides whether the camera can still be reached in between. Name servers
//! first; they cut nothing off. The gateway before the address when it lies in
//! the network the camera is in now, and proven by reading before the address
//! is sent, because afterwards it is too late. Otherwise the address first and
//! the gateway from there.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::{
    Done, Fields, Found, Key, Proof, Property, Sheet, Step, Target, Thing, Want, change,
    same_address, span,
};
use crate::ask::{Args, Request, Unasked};
use crate::clock::truth;
use crate::device::{interface, interfaces, main_interface, mask, same_network};
use crate::failure::Failure;
use crate::ns;
use crate::op::Op;
use crate::xml::Element;

pub(super) struct Ipv4;

/// What the three answers say, as the sheet has it.
struct Told {
    token: String,
    interface: Element,
    /// Said where the device has several and none has the address it was
    /// reached at.
    guess: Option<String>,
    gateway: Result<Element, Failure>,
    names: Result<Element, Failure>,
}

async fn load(sheet: &mut Sheet<'_>) -> Result<Told, Failure> {
    let answer = sheet.ask(Op::GetNetworkInterfaces, Args::none()).await?;
    let reached = sheet.device.call().reached();
    let all = interfaces(&answer.1);
    // Reached by a name or through a forwarded port, one of its other addresses
    // may still be known.
    let known = std::iter::once(&reached.host)
        .chain(&reached.also)
        .find(|known| all.iter().any(|one| one.address.as_ref() == Some(*known)));
    let Some(main) = main_interface(&all, known.map(String::as_str)) else {
        return Err(Unasked::refused("network.ipv4", "the device lists no interface").into());
    };
    let token = main.token.clone();
    let several = all.iter().filter(|one| one.enabled).count() > 1;
    let guess = (several && known.is_none()).then(|| {
        format!(
            "It has several interfaces, and none has the address {} it was reached at. This is \
             \"{}\".",
            reached.host,
            main.name.as_deref().unwrap_or(&token)
        )
    });
    let entry = answer
        .1
        .each("NetworkInterfaces")
        .find(|entry| entry.attribute("token").unwrap_or("") == token)
        .cloned();
    let interface = kept(
        sheet,
        Key::Interface(token.clone()),
        Op::GetNetworkInterfaces,
        entry,
    );
    // One after the other: a device that cannot tell its gateway can still be
    // given an address.
    let gateway = part(
        sheet,
        Key::Gateway,
        Op::GetNetworkDefaultGateway,
        "NetworkGateway",
    )
    .await;
    let names = part(sheet, Key::NameServers, Op::GetDNS, "DNSInformation").await;
    Ok(Told {
        token,
        interface,
        guess,
        gateway,
        names,
    })
}

async fn part(
    sheet: &mut Sheet<'_>,
    key: Key,
    op: Op,
    name: &'static str,
) -> Result<Element, Failure> {
    let answer = sheet.ask(op, Args::none()).await?;
    let told = answer.1.child(name).cloned();
    let told = told.unwrap_or_else(|| Element::new(ns::TT, name));
    Ok(kept(sheet, key, op, Some(told)))
}

fn kept(sheet: &mut Sheet<'_>, key: Key, op: Op, was: Option<Element>) -> Element {
    let thing = sheet.keep(key, op, was);
    thing.is.clone().unwrap_or_else(|| Element::new("", ""))
}

fn found(told: &Told) -> Found {
    let mut found = Found::default();
    let main = interface(&told.interface);
    found.notes.extend(told.guess.clone());
    found.tell_if("dhcp", main.dhcp);
    found.tell("address", main.address.map_or(Value::Null, Value::from));
    found.tell("prefix", main.prefix.map_or(Value::Null, Value::from));
    let leased = main.dhcp == Some(true);
    match &told.gateway {
        Ok(gateway) => match gateways(gateway).first() {
            Some(first) => found.tell("gateway", first.clone()),
            // The question tells what somebody typed in, and with DHCP nobody
            // did. "None" would be a lie about a camera that has one.
            None if leased => {
                found.note("It got its gateway from the DHCP server and does not say which.");
            }
            None => found.tell("gateway", Value::Null),
        },
        Err(why) => found.note(format!("Its gateway: {why}.")),
    }
    match &told.names {
        Ok(names) => {
            let (servers, by_dhcp) = name_servers(names);
            // Nobody typed them in, and they cannot be put back by typing: none
            // of its own is what makes it ask the DHCP server.
            let typed: &[String] = if by_dhcp { &[] } else { &servers };
            if by_dhcp {
                found.note(if servers.is_empty() {
                    "It takes the name servers a DHCP server names.".to_owned()
                } else {
                    format!("Its name servers come by DHCP: {}.", servers.join(", "))
                });
            }
            found.tell("dns1", typed.first().cloned());
            found.tell("dns2", typed.get(1).cloned());
            if typed.len() > 2 {
                found.note(format!("It knows more: {}.", typed[2..].join(", ")));
            }
        }
        Err(why) => found.note(format!("Its name servers: {why}.")),
    }
    found
}

pub(crate) fn gateways(told: &Element) -> Vec<String> {
    told.each("IPv4Address")
        .map(|address| address.text().to_owned())
        // Some devices write this for "none".
        .filter(|address| !address.is_empty() && address != "0.0.0.0")
        .collect()
}

/// The address in an entry for a name server, when there is one.
fn name_server(entry: &Element) -> Option<&str> {
    let address = entry.said("IPv4Address").or(entry.said("IPv6Address"))?;
    (address != "0.0.0.0").then_some(address)
}

/// The name servers in use, and whether they came from a DHCP server.
pub(crate) fn name_servers(told: &Element) -> (Vec<String>, bool) {
    let list = |name: &str| -> Vec<String> {
        told.each(name)
            .filter_map(name_server)
            .map(str::to_owned)
            .collect()
    };
    let by_dhcp = told.said("FromDHCP").and_then(truth) == Some(true);
    let manual = list("DNSManual");
    if by_dhcp {
        let leased = list("DNSFromDHCP");
        // What was typed in is used when the server gives none.
        if leased.is_empty() && !manual.is_empty() {
            return (manual, false);
        }
        return (leased, true);
    }
    (manual, false)
}

fn address(want: &Want<'_>, field: &str) -> Result<Option<Ipv4Addr>, Unasked> {
    let Some(text) = want.text(field)? else {
        return Ok(None);
    };
    match text.parse::<Ipv4Addr>() {
        Ok(address)
            if !address.is_unspecified()
                && !address.is_loopback()
                && !address.is_multicast()
                && !address.is_broadcast() =>
        {
            Ok(Some(address))
        }
        _ => Err(want.refuse(
            field,
            format!("\"{text}\" is no address a device could have"),
        )),
    }
}

/// Refuses an address that names the network itself or everybody in it.
fn a_host(want: &Want<'_>, field: &str, address: Ipv4Addr, prefix: u8) -> Result<(), Unasked> {
    let rest = u32::from(address) & !mask(prefix);
    if rest == 0 || rest == !mask(prefix) {
        return Err(want.refuse(
            field,
            format!("{address}/{prefix} is the network itself or its broadcast address"),
        ));
    }
    Ok(())
}

#[async_trait]
impl Property for Ipv4 {
    async fn read(&self, sheet: &mut Sheet<'_>, _to: &Target) -> Result<Found, Failure> {
        Ok(found(&load(sheet).await?))
    }

    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        let mut limits = Fields::new();
        limits.insert("prefix".to_owned(), span(1.0, 30.0));
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        _to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet).await?;
        let before = found(&told);
        let main = interface(&told.interface);
        let mut notes = Vec::new();
        if ["dhcp", "address", "prefix", "gateway"]
            .iter()
            .any(|field| want.has(field))
        {
            notes.extend(told.guess.clone());
        }

        let dhcp = want.flag("dhcp")?.unwrap_or(main.dhcp == Some(true));
        let new_address = address(want, "address")?;
        let new_prefix = match want.whole("prefix", 1, 30)? {
            Some(prefix) => u8::try_from(prefix).ok(),
            None => None,
        };
        if dhcp {
            for field in ["address", "prefix", "gateway"] {
                if want.get(field).is_some() {
                    return Err(want
                        .refuse(field, "comes from the DHCP server when dhcp is on")
                        .into());
                }
            }
        }
        if dhcp && main.dhcp != Some(true) {
            notes.push(
                "Its next address is the DHCP server's choice. Reserve one for its MAC first, \
                 or it has to be searched for."
                    .to_owned(),
            );
        }

        let touches_address = want
            .names()
            .any(|name| matches!(name, "dhcp" | "address" | "prefix"));
        let now: Option<Ipv4Addr> = main.address.as_deref().and_then(|a| a.parse().ok());
        let (address, prefix) = (new_address.or(now), new_prefix.or(main.prefix));
        if touches_address && !dhcp {
            let Some(address) = address else {
                return Err(want.refuse("address", "is needed").into());
            };
            let Some(prefix) = prefix else {
                return Err(want
                    .refuse("prefix", "is needed: how long the network is")
                    .into());
            };
            a_host(want, "address", address, prefix)?;
            if sheet.device.call().reached().from == Some(IpAddr::V4(address)) {
                return Err(want
                    .refuse("address", "is the address of this computer")
                    .into());
            }
            set_static(
                sheet.is(&Key::Interface(told.token.clone()))?,
                address,
                prefix,
            );
        } else if touches_address {
            set_dhcp(sheet.is(&Key::Interface(told.token.clone()))?);
        }

        // ------------------------------------------------------- the gateway
        if let Err(why) = &told.gateway
            && want.get("gateway").is_some()
        {
            return Err(want.refuse("gateway", format!("{why}")).into());
        }
        // What was wrong before is no reason to refuse another name server.
        if !dhcp && (touches_address || want.get("gateway").is_some()) {
            let gateway = if want.is_null("gateway") {
                None
            } else if let Some(gateway) = self::address(want, "gateway")? {
                Some(gateway)
            } else if before.values.contains_key("gateway") {
                before.values["gateway"]
                    .as_str()
                    .and_then(|g| g.parse().ok())
            } else if touches_address && told.gateway.is_ok() {
                return Err(want
                    .refuse(
                        "gateway",
                        "is needed: the device does not tell the one it got by DHCP",
                    )
                    .into());
            } else {
                None
            };
            if let (Some(gateway), Some(address), Some(prefix)) = (gateway, address, prefix) {
                if !same_network(gateway, address, prefix) {
                    return Err(want
                        .refuse(
                            "gateway",
                            format!("{gateway} does not lie in the network of {address}/{prefix}"),
                        )
                        .into());
                }
                if gateway == address {
                    return Err(want
                        .refuse("gateway", "is the address of the device itself")
                        .into());
                }
                a_host(want, "gateway", gateway, prefix)?;
            }
            if want.get("gateway").is_some() {
                let is = sheet.is(&Key::Gateway)?;
                is.remove("IPv4Address");
                if let Some(gateway) = gateway {
                    is.insert_before(
                        &["IPv6Address"],
                        Element::new(ns::TT, "IPv4Address").with_text(gateway.to_string()),
                    );
                }
            } else if main.dhcp == Some(true) && gateway.is_some() {
                // It may have been the DHCP server's until now, and gone with it.
                sheet.thing(&Key::Gateway)?.again = true;
            }
            if gateway.is_none() && want.get("gateway").is_some() {
                // Where it is now, and where it will be.
                let from = sheet.device.call().reached().from;
                let places = [now.zip(main.prefix), address.zip(prefix)];
                match from {
                    Some(IpAddr::V4(from)) => {
                        let out = places
                            .iter()
                            .flatten()
                            .find(|(at, prefix)| !same_network(from, *at, *prefix));
                        if let Some((at, prefix)) = out {
                            return Err(want
                                .refuse(
                                    "gateway",
                                    format!(
                                        "is the way to this computer, which is not in the network \
                                         of {at}/{prefix}: without it the device answers nobody \
                                         here any more"
                                    ),
                                )
                                .into());
                        }
                    }
                    _ => notes.push(
                        "Without a gateway it is reached only from its own network.".to_owned(),
                    ),
                }
            } else if touches_address
                && gateway.is_none()
                && let (Some(address), Some(prefix)) = (address, prefix)
                && !matches!(
                    sheet.device.call().reached().from,
                    Some(IpAddr::V4(from)) if same_network(from, address, prefix)
                )
            {
                notes.push(format!(
                    "It has no gateway: from then on it is reached only from the network of \
                     {address}/{prefix}."
                ));
            }
            // A wrong one that lies in its network looks as good as the right
            // one from here, and there is no way back to mend it.
            let other = gateway.map(|g| json!(g.to_string()));
            if let (Some(other), Some(at), Some(IpAddr::V4(from))) = (
                other,
                now.zip(main.prefix),
                sheet.device.call().reached().from,
            ) && before.values.get("gateway") != Some(&other)
                && !same_network(from, at.0, at.1)
            {
                notes.push(
                    "This computer reaches it through its gateway: if the new one does not lead \
                     back here, it is lost from here."
                        .to_owned(),
                );
            }
        }
        if touches_address
            && !dhcp
            && main.dhcp == Some(true)
            && want.get("dns1").is_none()
            && told.names.as_ref().is_ok_and(|names| name_servers(names).1)
        {
            notes.push(
                "Its name servers came from the DHCP server. Name them too, or it may have none."
                    .to_owned(),
            );
        }

        // -------------------------------------------------- the name servers
        if want.get("dns1").is_some() || want.get("dns2").is_some() {
            if let Err(why) = &told.names {
                return Err(want.refuse("dns1", format!("{why}")).into());
            }
            let names = sheet.is(&Key::NameServers)?;
            // What nobody asked about goes back as the device wrote it: one of
            // IPv6, and the third and fourth.
            let typed: Vec<Element> = match name_servers(names) {
                (_, true) => Vec::new(),
                _ => names
                    .each("DNSManual")
                    .filter(|entry| name_server(entry).is_some())
                    .cloned()
                    .collect(),
            };
            let mut typed = typed.into_iter();
            let mut first_two = Vec::new();
            for field in ["dns1", "dns2"] {
                let was = typed.next();
                first_two.push(match want.get(field) {
                    None => was,
                    Some(_) if want.is_null(field) => None,
                    Some(_) => Some(name_server_entry(want, field)?),
                });
            }
            if first_two[0].is_none() && first_two[1].is_some() {
                return Err(want
                    .refuse("dns1", "is needed: a second one does not stand alone")
                    .into());
            }
            let servers: Vec<Element> = first_two.into_iter().flatten().chain(typed).collect();
            let by_dhcp = servers.is_empty() && dhcp;
            set_name_servers(names, by_dhcp, servers);
        }

        // Asked for while the person is still there: the plan would be the
        // place where nothing can be mended any more.
        let steps = steps(&sheet.things)?;
        let late = steps.iter().find(|step| step.at.is_some());
        if let (Some(_), Some(address), Some(prefix)) = (late, address, prefix) {
            match sheet.device.call().reached().from {
                Some(IpAddr::V4(from)) if !same_network(from, address, prefix) => {
                    return Err(want
                        .refuse(
                            "address",
                            format!(
                                "can be set only from a computer in the network of \
                                 {address}/{prefix}: the new gateway has to be sent there \
                                 afterwards, and until then the device answers nobody else"
                            ),
                        )
                        .into());
                }
                _ => notes.push(format!(
                    "The new gateway is sent to {address} after the address. Only a computer in \
                     the network of {address}/{prefix} can do that."
                )),
            }
        }
        Ok(Done { notes, entry: None })
    }

    fn is_so(&self, found: &Value, wanted: &Value, _now: DateTime<Utc>) -> bool {
        same_address(found, wanted)
    }
}

/// Sets the address of the entry as the device told it. A second one that
/// somebody typed in stays.
fn set_static(entry: &mut Element, address: Ipv4Addr, prefix: u8) {
    let config = config(entry);
    let new = Element::new(ns::TT, "Manual")
        .with(Element::new(ns::TT, "Address").with_text(address.to_string()))
        .with(Element::new(ns::TT, "PrefixLength").with_text(prefix.to_string()));
    let more: Vec<Element> = config.each("Manual").skip(1).cloned().collect();
    config.remove("Manual");
    let after = ["LinkLocal", "FromDHCP", "DHCP"];
    config.insert_before(&after, new);
    for other in more {
        config.insert_before(&after, other);
    }
    config.remove("DHCP");
    config.push(Element::new(ns::TT, "DHCP").with_text("false"));
}

fn set_dhcp(entry: &mut Element) {
    let config = config(entry);
    config.remove("DHCP");
    config.push(Element::new(ns::TT, "DHCP").with_text("true"));
}

/// The part of an interface that has its addresses, made where a device left
/// it out.
fn config(entry: &mut Element) -> &mut Element {
    if entry.child("IPv4").is_none() {
        entry.insert_before(
            &["IPv6", "Extension"],
            Element::new(ns::TT, "IPv4")
                .with(Element::new(ns::TT, "Enabled").with_text("true"))
                .with(Element::new(ns::TT, "Config")),
        );
    }
    if entry.at("IPv4/Config").is_none()
        && let Some(ipv4) = entry.child_mut("IPv4")
    {
        ipv4.push(Element::new(ns::TT, "Config"));
    }
    entry
        .at_mut("IPv4/Config")
        .expect("it was put there two lines above")
}

fn name_server_entry(want: &Want<'_>, field: &str) -> Result<Element, Unasked> {
    let text = want.text(field)?.unwrap_or("");
    let (kind, place, address) = match text.parse::<IpAddr>() {
        Ok(IpAddr::V6(address)) if !address.is_unspecified() && !address.is_multicast() => {
            ("IPv6", "IPv6Address", address.to_string())
        }
        // One of IPv4, or nothing at all, which is refused there.
        _ => match address(want, field)? {
            Some(address) => ("IPv4", "IPv4Address", address.to_string()),
            None => return Err(want.refuse(field, "is needed")),
        },
    };
    Ok(Element::new(ns::TT, "DNSManual")
        .with(Element::new(ns::TT, "Type").with_text(kind))
        .with(Element::new(ns::TT, place).with_text(address)))
}

fn set_name_servers(told: &mut Element, by_dhcp: bool, servers: Vec<Element>) {
    if by_dhcp && name_servers(told).1 {
        // It is so already, and its list says what the DHCP server gave.
        return;
    }
    told.remove("FromDHCP");
    told.remove("DNSFromDHCP");
    told.remove("DNSManual");
    let after = ["SearchDomain", "DNSManual", "Extension"];
    told.insert_before(
        &after,
        Element::new(ns::TT, "FromDHCP").with_text(by_dhcp.to_string()),
    );
    for server in servers {
        told.insert_before(&["Extension"], server);
    }
}

pub(super) fn name_servers_request(thing: &Thing) -> Result<Request, Unasked> {
    let Some(is) = &thing.is else {
        return Err(Unasked::refused("network.ipv4 dns1", "was not read"));
    };
    let by_dhcp = is.said("FromDHCP").and_then(truth).unwrap_or(false);
    let domains: Vec<&str> = is.each("SearchDomain").map(Element::text).collect();
    let mut args = Args::none().with("dhcp", by_dhcp);
    if !domains.is_empty() {
        args = args.with("domains", json!(domains));
    }
    change(Op::SetDNS, args.wholes("servers", is.each("DNSManual")))
}

fn gateway_request(thing: &Thing) -> Result<Request, Unasked> {
    let list = |name: &str| -> Vec<String> {
        let entries = thing.is.iter().flat_map(|is| is.each(name));
        entries.map(|entry| entry.text().to_owned()).collect()
    };
    let mut args = Args::none().with("ipv4", list("IPv4Address"));
    let ipv6 = list("IPv6Address");
    if !ipv6.is_empty() {
        args = args.with("ipv6", ipv6);
    }
    change(Op::SetNetworkDefaultGateway, args)
}

/// Only the part about IPv4, although the device told more: the rest of the
/// object can switch off IPv6 or force the speed of the link, and what is not
/// sent stays as it is.
fn interface_request(token: &str, thing: &Thing) -> Result<Request, Unasked> {
    let Some(is) = &thing.is else {
        return Err(Unasked::refused("network.ipv4", "was not read"));
    };
    let dhcp = interface(is).dhcp == Some(true);
    let mut ipv4 =
        Element::new(ns::TT, "IPv4").with(Element::new(ns::TT, "Enabled").with_text("true"));
    if !dhcp && let Some(config) = is.at("IPv4/Config") {
        ipv4 = ipv4.with_all(config.each("Manual").cloned());
    }
    ipv4.push(Element::new(ns::TT, "DHCP").with_text(dhcp.to_string()));
    change(
        Op::SetNetworkInterfaces,
        Args::none().with("interface", token).whole(
            "settings",
            &Element::new(ns::TT, "NetworkInterface").with(ipv4),
        ),
    )
}

/// The gateway and the address, in the order that never cuts off the second.
pub(super) fn steps(things: &BTreeMap<Key, Thing>) -> Result<Vec<Step>, Unasked> {
    let gateway = things.get(&Key::Gateway).filter(|thing| thing.is_changed());
    let address = things.iter().find_map(|(key, thing)| match key {
        Key::Interface(token) if thing.is_changed() => Some((token, thing)),
        _ => None,
    });
    let mut steps = Vec::new();
    let Some((token, thing)) = address else {
        if let Some(gateway) = gateway {
            steps.push(Step::of(gateway_request(gateway)?));
        }
        return Ok(steps);
    };
    let to_address = Step::of(interface_request(token, thing)?);
    let Some(gateway) = gateway else {
        steps.push(to_address);
        return Ok(steps);
    };

    let was = thing.was.as_ref().map(interface);
    let is = thing.is.as_ref().map(interface);
    let first: Option<Ipv4Addr> = gateway
        .is
        .as_ref()
        .and_then(|is| gateways(is).first().and_then(|g| g.parse().ok()));
    let in_old_network = match (first, &was) {
        // Taking a gateway away works from wherever the camera is.
        (None, _) => true,
        (Some(gateway), Some(was)) => {
            let address = was.address.as_deref().and_then(|a| a.parse().ok());
            address
                .zip(was.prefix)
                .is_some_and(|(address, prefix)| same_network(gateway, address, prefix))
        }
        (Some(_), None) => false,
    };
    if in_old_network {
        let mut fields = Fields::new();
        fields.insert(
            "gateway".to_owned(),
            first.map_or(Value::Null, |first| first.to_string().into()),
        );
        steps.push(Step {
            first: Some(Proof {
                property: "network.ipv4".to_owned(),
                fields,
            }),
            ..Step::of(gateway_request(gateway)?)
        });
        steps.push(to_address);
    } else {
        steps.push(to_address);
        steps.push(Step {
            at: is.and_then(|is| is.address),
            ..Step::of(gateway_request(gateway)?)
        });
    }
    Ok(steps)
}
