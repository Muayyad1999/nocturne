//! The path between two points, walked over collected routing tables.
//!
//! Longest-prefix match on each device in turn, then ARP and the MAC tables
//! for the last hop. Where the data runs out the walk stops and says which
//! device it stopped at and what is missing — it never guesses the next hop.
//!
//! The walk stays in one network. A lab has the next hop's address too, and
//! following it there would end in a building that does not exist.

use std::collections::BTreeSet;
use std::net::IpAddr;

use nocturne_app::App;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::settings;
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Route, RouteAction};
use serde::{Deserialize, Serialize};

use crate::ask::{self, Asked, Named, called};
use crate::data::{Collected, Networks, Owner, host_of};
use crate::endpoints::{self, PortKind};
use crate::model::{Network, SETTINGS_SECTION, Settings};
use crate::physical;

/// How far the walk may go before it is obviously a loop.
const MAX_HOPS: usize = 32;

#[derive(Debug, Default, Deserialize)]
pub struct Params {
    /// A device id, name or IP address to start from.
    pub from: String,
    /// A device id, name or IP address to reach.
    pub to: String,
    /// Follow the path in this lab. Left out, the question goes to the network
    /// that has both devices, and to the real one when several do.
    #[serde(default)]
    pub lab_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hop {
    /// The name of the device, or of the host at the end.
    pub node: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_interface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub out_interface: Option<String>,
    /// `connected`, `route`, `arp` or `mac`.
    pub via: String,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct Trace {
    /// Which network the path is in: `null` is the real one.
    pub network: Network,
    /// The other networks that have both ends too.
    pub also_in: Vec<Network>,
    pub from: String,
    pub to: String,
    /// The address the walk was aiming at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    pub hops: Vec<Hop>,
    /// Whether the walk reached the destination.
    pub complete: bool,
    /// Why it stopped, when it did not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_because: Option<String>,
    /// Equal-cost choices, VRFs and anything else worth saying.
    pub notes: Vec<String>,
}

/// One end of the question, resolved as far as the data allows.
struct Endpoint<'a> {
    device: Owner<'a>,
    ip: Option<String>,
    label: String,
}

fn is_address(text: &str) -> bool {
    text.parse::<IpAddr>().is_ok()
}

/// One end in a network, or `None` when it is a name no device there has.
fn resolve<'a>(collected: &'a Collected, text: &str) -> Option<Endpoint<'a>> {
    let device = collected.find(text);
    if let Owner::Device(id) = device
        && let Some(row) = collected.device(id)
    {
        let ip = pick_address(collected, id)
            .or_else(|| Some(row.device.address.clone()).filter(|address| is_address(address)));
        return Some(Endpoint {
            label: row.device.name.clone(),
            device,
            ip,
        });
    }
    if is_address(text) {
        let lowered = text.to_ascii_lowercase();
        return Some(Endpoint {
            device: collected.device_with_address(&lowered),
            ip: Some(lowered),
            label: text.to_string(),
        });
    }
    (device != Owner::Nobody).then(|| Endpoint {
        device,
        ip: None,
        label: text.to_string(),
    })
}

/// Whether a network knows an address: a device has it, or an ARP table does.
fn knows_address(collected: &Collected, address: &str) -> bool {
    collected.device_with_address(address) != Owner::Nobody || collected.has_arp_for(address)
}

/// The address of a device a route would be matched against: its management
/// address if it has one, else a loopback, else the lowest interface address.
fn pick_address(collected: &Collected, device_id: &str) -> Option<String> {
    let aged = collected.interfaces.get(device_id)?;
    let managed = collected
        .device(device_id)
        .map(|row| row.device.address.to_ascii_lowercase())
        .filter(|address| address.parse::<std::net::IpAddr>().is_ok());
    let mut loopbacks: Vec<String> = Vec::new();
    let mut others: Vec<String> = Vec::new();
    for interface in &aged.rows {
        for cidr in &interface.ipv4 {
            let Some(host) = host_of(cidr) else { continue };
            if ifname::long(&interface.name).starts_with("Loopback") {
                loopbacks.push(host);
            } else {
                others.push(host);
            }
        }
    }
    loopbacks.sort();
    others.sort();
    if let Some(managed) = managed
        && (loopbacks.contains(&managed) || others.contains(&managed))
    {
        return Some(managed);
    }
    loopbacks
        .into_iter()
        .next()
        .or_else(|| others.into_iter().next())
}

/// Whether a route is in the table a packet with no VRF would be looked up in.
fn is_default_vrf(route: &Route) -> bool {
    route.vrf.is_empty() || route.vrf.eq_ignore_ascii_case("default")
}

/// The routes of a device that match an address, longest prefix first. One that
/// is switched off, or stands by while another is used, carries nothing and is
/// not among them.
///
/// The default VRF is looked at first; another one is only used when nothing
/// in the default table matches, and the caller says so in a note.
fn best_routes(routes: &[Route], destination: &str) -> (Vec<Route>, Option<u8>) {
    let in_default: Vec<Route> = routes
        .iter()
        .filter(|route| is_default_vrf(route))
        .cloned()
        .collect();
    if !in_default.is_empty() {
        let found = matching(&in_default, destination);
        if found.1.is_some() {
            return found;
        }
    }
    matching(routes, destination)
}

fn matching(routes: &[Route], destination: &str) -> (Vec<Route>, Option<u8>) {
    let mut matches: Vec<(u8, Route)> = Vec::new();
    for route in routes.iter().filter(|route| route.in_use()) {
        let Ok(info) = nocturne_tools::subnet::info(&route.prefix) else {
            continue;
        };
        if nocturne_tools::subnet::contains(&info.cidr, destination).unwrap_or(false) {
            matches.push((info.prefix, route.clone()));
        }
    }
    let Some(longest) = matches.iter().map(|(prefix, _)| *prefix).max() else {
        return (Vec::new(), None);
    };
    let mut best: Vec<Route> = matches
        .into_iter()
        .filter(|(prefix, _)| *prefix == longest)
        .map(|(_, route)| route)
        .collect();
    // Among equals: lowest administrative distance, then lowest metric, then
    // a stable order so the same data always gives the same path.
    best.sort_by(|a, b| {
        a.distance
            .unwrap_or(0)
            .cmp(&b.distance.unwrap_or(0))
            .then(a.metric.unwrap_or(0).cmp(&b.metric.unwrap_or(0)))
            .then(a.next_hop.cmp(&b.next_hop))
            .then(a.interface.cmp(&b.interface))
    });
    let lowest = (best[0].distance.unwrap_or(0), best[0].metric.unwrap_or(0));
    best.retain(|route| (route.distance.unwrap_or(0), route.metric.unwrap_or(0)) == lowest);
    (best, Some(longest))
}

/// The routes to an address the device has and does not use, each as it would
/// be said: what to look at when there is no other.
fn unused_routes(routes: &[Route], destination: &str) -> Vec<String> {
    routes
        .iter()
        .filter(|route| !route.in_use())
        .filter_map(|route| {
            let info = nocturne_tools::subnet::info(&route.prefix).ok()?;
            nocturne_tools::subnet::contains(&info.cidr, destination)
                .unwrap_or(false)
                .then(|| {
                    let state = if route.disabled {
                        "switched off"
                    } else {
                        "not in use"
                    };
                    match route.next_hop.trim() {
                        "" => format!("{} is {state}", route.prefix),
                        hop => format!("{} by {hop} is {state}", route.prefix),
                    }
                })
        })
        .collect()
}

/// What a route that leads nowhere does with a packet, `None` for any other.
fn discarding(action: RouteAction) -> Option<&'static str> {
    match action {
        RouteAction::Forward => None,
        RouteAction::Blackhole => Some("throws it away without a word (blackhole)"),
        RouteAction::Unreachable => {
            Some("throws it away and answers that there is no way there (unreachable)")
        }
        RouteAction::Prohibit => {
            Some("throws it away and answers that it is not allowed (prohibit)")
        }
    }
}

fn is_connected(route: &Route) -> bool {
    let protocol = route.protocol.to_ascii_lowercase();
    route.next_hop.trim().is_empty()
        || protocol.starts_with("connected")
        || protocol.starts_with("local")
        || protocol.starts_with("direct")
}

fn describe(route: &Route, prefix: Option<u8>) -> String {
    let mut detail = match prefix {
        Some(0) => format!("default route {}", route.prefix),
        _ => format!("{} matches", route.prefix),
    };
    if !route.protocol.is_empty() {
        detail.push_str(&format!(" ({})", route.protocol));
    }
    if route.action.discards() {
        detail.push_str(&format!(", {}", route.action.as_str()));
    }
    if !route.next_hop.trim().is_empty() {
        detail.push_str(&format!(", next hop {}", route.next_hop.trim()));
    }
    if !route.interface.trim().is_empty() {
        detail.push_str(&format!(
            ", out of {}",
            ifname::long(route.interface.trim())
        ));
    }
    if !route.vrf.is_empty() && route.vrf != "default" {
        detail.push_str(&format!(", in VRF {}", route.vrf));
    }
    detail
}

pub async fn trace(app: &App, params: &Params) -> AppResult<Trace> {
    let texts = [params.from.trim(), params.to.trim()];
    if texts.iter().any(|text| text.is_empty()) {
        return Err(AppError::invalid("give a device or an address"));
    }
    let config: Settings = settings::get(app, SETTINGS_SECTION)?;
    let networks = Networks::load(app).await?;
    let named = texts.map(|text| {
        if is_address(text) {
            Named::Address(text)
        } else {
            Named::Device(text)
        }
    });
    let Asked {
        collected, also_in, ..
    } = ask::which(&networks, params.lab_id.as_deref(), &named, knows_address)?;
    let trace = |from: &str, to: &str| Trace {
        network: collected.network.clone(),
        also_in: also_in.clone(),
        from: from.to_string(),
        to: to.to_string(),
        destination: None,
        hops: Vec::new(),
        complete: false,
        stopped_because: None,
        notes: Vec::new(),
    };
    match texts.map(|text| resolve(collected, text)) {
        [Some(from), Some(to)] => Ok(walk(
            collected,
            &config,
            Trace {
                destination: to.ip.clone(),
                ..trace(&from.label, &to.label)
            },
            from,
            to,
        )),
        _ => {
            let [from, to] = whereabouts(&networks, collected, &texts)?;
            Ok(Trace {
                stopped_because: Some(apart(&from, &to, &collected.network)),
                ..trace(&from.name, &to.name)
            })
        }
    }
}

/// Where one end of a question is, when not both are in the network asked.
struct Whereabouts {
    name: String,
    /// The network the device is in; `None` for an address, which can be in
    /// any of them.
    device_of: Option<Network>,
}

fn whereabouts(
    networks: &Networks,
    asked: &Collected,
    texts: &[&str; 2],
) -> AppResult<[Whereabouts; 2]> {
    let find = |text: &str| {
        let device = |network: &Collected| {
            let name = match network.find(text) {
                Owner::Nobody => return None,
                Owner::Device(id) => network.name_of(id),
                Owner::Several(_) => text.to_string(),
            };
            Some(Whereabouts {
                name,
                device_of: Some(network.network.clone()),
            })
        };
        let address = || {
            is_address(text).then(|| Whereabouts {
                name: text.to_string(),
                device_of: None,
            })
        };
        device(asked)
            .or_else(address)
            .or_else(|| networks.inhabited().into_iter().find_map(device))
            .ok_or_else(|| {
                AppError::new(
                    "not_found",
                    format!("`{text}` is neither a device in the inventory nor an IP address"),
                )
            })
    };
    Ok([find(texts[0])?, find(texts[1])?])
}

/// Why there is no path when the ends are not in one network.
fn apart(from: &Whereabouts, to: &Whereabouts, asked: &Network) -> String {
    const WHY: &str = "a lab is a network of its own, and no path leads from one into another";
    if let (Some(one), Some(other)) = (&from.device_of, &to.device_of)
        && one != other
    {
        return format!(
            "{} is in {} and {} is in {}: {WHY}",
            from.name,
            called(one),
            to.name,
            called(other)
        );
    }
    let (name, network) = [from, to]
        .into_iter()
        .find_map(|end| {
            let network = end.device_of.as_ref().filter(|network| *network != asked)?;
            Some((&end.name, network))
        })
        .unwrap_or((&from.name, asked));
    format!(
        "{name} is in {}, and the path was asked for in {}: {WHY}",
        called(network),
        called(asked)
    )
}

/// Follow the routes of one network from one end to the other.
fn walk(
    collected: &Collected,
    config: &Settings,
    mut trace: Trace,
    from: Endpoint,
    to: Endpoint,
) -> Trace {
    let mut current = match &from.device {
        Owner::Device(id) => (*id).to_string(),
        Owner::Several(ids) => {
            trace.stopped_because = Some(format!(
                "{} can mean {}, so where to start from cannot be told. Give one of them as `from`",
                from.label,
                ask::names(collected, ids)
            ));
            return trace;
        }
        Owner::Nobody => {
            trace.stopped_because = Some(format!(
                "{} is not a device Nocturne manages in this network, so there is no routing table \
                 to start from. Give a device as `from`",
                from.label
            ));
            return trace;
        }
    };
    let Some(destination) = to.ip.clone() else {
        trace.stopped_because = Some(match &to.device {
            Owner::Several(ids) => format!(
                "{} can mean {}, so where to go cannot be told. Give one of them as `to`",
                to.label,
                ask::names(collected, ids)
            ),
            Owner::Nobody | Owner::Device(_) => format!(
                "no IP address is known for {}. Collect `interfaces` from it, or give an address",
                to.label
            ),
        });
        return trace;
    };

    let mut in_interface: Option<String> = None;
    let mut visited: BTreeSet<String> = BTreeSet::new();
    for _ in 0..MAX_HOPS {
        if !visited.insert(current.clone()) {
            trace.stopped_because = Some(format!(
                "the path returns to {}, which is a routing loop in the collected data",
                collected.name_of(&current)
            ));
            return trace;
        }
        let name = collected.name_of(&current);

        // Arrived: the destination device itself, or an address it owns.
        let owns = collected
            .addresses_of(&current)
            .iter()
            .any(|address| address.eq_ignore_ascii_case(&destination));
        if to.device == Owner::Device(&current) || owns {
            trace.hops.push(Hop {
                node: name,
                device_id: Some(current.clone()),
                in_interface: in_interface.clone(),
                out_interface: None,
                via: "connected".to_string(),
                detail: format!("{destination} is an address of this device"),
            });
            trace.complete = true;
            return trace;
        }

        let Some(routes) = collected.routes.get(&current) else {
            trace.hops.push(Hop {
                node: name.clone(),
                device_id: Some(current.clone()),
                in_interface: in_interface.clone(),
                out_interface: None,
                via: "route".to_string(),
                detail: "no routing table has been collected from this device".to_string(),
            });
            trace.stopped_because = Some(format!(
                "no route data collected for {name}. Run a collection of `routes` on it and ask \
                 again"
            ));
            return trace;
        };

        let (best, prefix) = best_routes(&routes.rows, &destination);
        let Some(route) = best.first().cloned() else {
            trace.hops.push(Hop {
                node: name.clone(),
                device_id: Some(current.clone()),
                in_interface: in_interface.clone(),
                out_interface: None,
                via: "route".to_string(),
                detail: format!(
                    "no route to {destination} among the {} routes collected",
                    routes.rows.len()
                ),
            });
            let unused = unused_routes(&routes.rows, &destination);
            trace.stopped_because = Some(if unused.is_empty() {
                format!("{name} has no route to {destination}")
            } else {
                format!(
                    "{name} has no route to {destination} in use: {}{}",
                    unused[..unused.len().min(3)].join("; "),
                    match unused.len().saturating_sub(3) {
                        0 => String::new(),
                        more => format!("; and {more} more"),
                    }
                )
            });
            return trace;
        };
        if best.len() > 1 {
            let choices: Vec<String> = best
                .iter()
                .map(|route| {
                    let hop = route.next_hop.trim();
                    if hop.is_empty() {
                        ifname::long(route.interface.trim())
                    } else {
                        hop.to_string()
                    }
                })
                .collect();
            trace.notes.push(format!(
                "{name} has {} equal-cost paths to {destination} (via {}); the first is followed",
                best.len(),
                choices.join(", ")
            ));
        }
        if !is_default_vrf(&route) {
            trace.notes.push(format!(
                "nothing in the default routing table of {name} matches {destination}; the route \
                 used is in VRF {}",
                route.vrf
            ));
        }

        // Among routes of equal cost the first is followed; one that leads
        // nowhere is the only one of its prefix.
        if let Some(what) = discarding(route.action) {
            trace.hops.push(Hop {
                node: name.clone(),
                device_id: Some(current.clone()),
                in_interface: in_interface.clone(),
                out_interface: None,
                via: "route".to_string(),
                detail: describe(&route, prefix),
            });
            trace.stopped_because = Some(format!(
                "{name} has a route for {} that leads nowhere: whatever matches it, {destination} \
                 too, it {what}",
                route.prefix
            ));
            return trace;
        }

        if !is_connected(&route) {
            let next_hop = route.next_hop.trim().to_ascii_lowercase();
            let out = Some(route.interface.trim())
                .filter(|name| !name.is_empty())
                .map(ifname::long)
                .or_else(|| interface_towards(collected, &current, &next_hop));
            trace.hops.push(Hop {
                node: name.clone(),
                device_id: Some(current.clone()),
                in_interface: in_interface.clone(),
                out_interface: out,
                via: "route".to_string(),
                detail: describe(&route, prefix),
            });
            let next = match collected.device_with_address(&next_hop) {
                Owner::Device(next) => next.to_string(),
                Owner::Nobody => {
                    trace.stopped_because = Some(format!(
                        "the next hop {next_hop} is not an address of any device Nocturne manages \
                         in this network (or `interfaces` has not been collected from it), so the \
                         path cannot be followed past {name}"
                    ));
                    return trace;
                }
                Owner::Several(ids) => {
                    trace.stopped_because = Some(format!(
                        "the next hop {next_hop} is an address of {}, so which of them answers \
                         cannot be told and the path cannot be followed past {name}",
                        ask::names(collected, &ids)
                    ));
                    return trace;
                }
            };
            in_interface = interface_with_address(collected, &next, &next_hop);
            current = next;
            continue;
        }

        // Connected: the destination is on one of this device's own subnets.
        let out = Some(route.interface.trim())
            .filter(|name| !name.is_empty())
            .map(ifname::long)
            .or_else(|| interface_towards(collected, &current, &destination));
        trace.hops.push(Hop {
            node: name.clone(),
            device_id: Some(current.clone()),
            in_interface: in_interface.clone(),
            out_interface: out.clone(),
            via: "connected".to_string(),
            detail: describe(&route, prefix),
        });
        return last_hop(collected, config, trace, &current, &destination, out);
    }
    trace.stopped_because = Some(format!(
        "the path is longer than {MAX_HOPS} hops, which is not a path any more"
    ));
    trace
}

/// From the connected device to the host: ARP for the MAC, then the MAC tables
/// for the port.
fn last_hop(
    collected: &Collected,
    config: &Settings,
    mut trace: Trace,
    device_id: &str,
    destination: &str,
    out: Option<String>,
) -> Trace {
    let name = collected.name_of(device_id);
    let entry = collected
        .arp
        .get(device_id)
        .and_then(|aged| {
            aged.rows
                .iter()
                .find(|entry| entry.ip.trim().eq_ignore_ascii_case(destination))
                .cloned()
        })
        .and_then(|entry| {
            crate::data::bare_mac(&entry.mac).map(|mac| (mac, entry.interface.clone()))
        });
    let Some((mac, arp_interface)) = entry else {
        trace.stopped_because = Some(format!(
            "{destination} is on a network connected to {name}{}, but no ARP entry for it has been \
             collected there, so the port it is on is unknown",
            out.as_ref()
                .map(|out| format!(" through {out}"))
                .unwrap_or_default()
        ));
        return trace;
    };
    trace.hops.push(Hop {
        node: destination.to_string(),
        device_id: None,
        in_interface: Some(ifname::long(arp_interface.trim())).filter(|name| !name.is_empty()),
        out_interface: None,
        via: "arp".to_string(),
        detail: format!(
            "{name} has {destination} at {} in its ARP table",
            crate::data::pretty(&mac)
        ),
    });

    let scope: BTreeSet<String> = collected
        .devices
        .iter()
        .map(|row| row.device.id.clone())
        .collect();
    let reported = physical::build(collected, &scope);
    let seen = endpoints::sightings(
        collected,
        &scope,
        &reported.network_ports,
        config.endpoint_max_macs as usize,
    );
    let sightings = seen.get(&mac).cloned().unwrap_or_default();
    match endpoints::best_sighting(&sightings) {
        Some(index) => {
            let sighting = &sightings[index];
            trace.hops.push(Hop {
                node: destination.to_string(),
                device_id: Some(sighting.device_id.clone()),
                in_interface: Some(sighting.interface.clone()),
                out_interface: None,
                via: "mac".to_string(),
                detail: format!(
                    "learnt on {} {} ({}): {}",
                    collected.name_of(&sighting.device_id),
                    sighting.interface,
                    sighting.kind.as_str(),
                    sighting.why
                ),
            });
            trace.complete = true;
            if sighting.kind != PortKind::Access {
                trace.notes.push(
                    "the last hop is a trunk or an uplink, not an edge port: collect `mac_table` \
                     from the access switches to find the port itself"
                        .to_string(),
                );
            }
        }
        None => {
            trace.complete = true;
            trace.notes.push(format!(
                "{} is in no collected MAC table of this network, so the final switch port is \
                 unknown",
                crate::data::pretty(&mac)
            ));
        }
    }
    trace
}

/// The interface of a device whose subnet contains an address.
fn interface_towards(collected: &Collected, device_id: &str, address: &str) -> Option<String> {
    let aged = collected.interfaces.get(device_id)?;
    for interface in &aged.rows {
        for cidr in &interface.ipv4 {
            let Ok(info) = nocturne_tools::subnet::info(cidr) else {
                continue;
            };
            if nocturne_tools::subnet::contains(&info.cidr, address).unwrap_or(false) {
                return Some(ifname::long(&interface.name));
            }
        }
    }
    None
}

/// The interface of a device that has exactly this address.
fn interface_with_address(collected: &Collected, device_id: &str, address: &str) -> Option<String> {
    let aged = collected.interfaces.get(device_id)?;
    aged.rows
        .iter()
        .find(|interface| {
            interface
                .ipv4
                .iter()
                .any(|cidr| host_of(cidr).as_deref() == Some(address))
        })
        .map(|interface| ifname::long(&interface.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(prefix: &str, protocol: &str, next_hop: &str, metric: u64) -> Route {
        Route {
            prefix: prefix.to_string(),
            protocol: protocol.to_string(),
            next_hop: next_hop.to_string(),
            metric: Some(metric),
            ..Route::default()
        }
    }

    #[test]
    fn the_longest_prefix_wins_over_the_default_route() {
        let routes = vec![
            route("0.0.0.0/0", "static", "10.0.0.1", 1),
            route("10.1.0.0/16", "ospf", "10.0.0.5", 20),
            route("10.1.10.0/24", "ospf", "10.0.0.9", 20),
        ];
        let (best, prefix) = best_routes(&routes, "10.1.10.55");
        assert_eq!(prefix, Some(24));
        assert_eq!(best.len(), 1);
        assert_eq!(best[0].next_hop, "10.0.0.9");

        let (best, prefix) = best_routes(&routes, "192.0.2.1");
        assert_eq!(prefix, Some(0));
        assert_eq!(best[0].next_hop, "10.0.0.1");
        assert!(describe(&best[0], prefix).starts_with("default route"));

        assert_eq!(best_routes(&[], "10.0.0.1").0.len(), 0);
    }

    #[test]
    fn equal_cost_routes_are_all_reported() {
        let routes = vec![
            route("10.1.0.0/16", "ospf", "10.0.0.5", 20),
            route("10.1.0.0/16", "ospf", "10.0.0.9", 20),
            route("10.1.0.0/16", "ospf", "10.0.0.13", 30),
        ];
        let (best, _) = best_routes(&routes, "10.1.2.3");
        assert_eq!(best.len(), 2, "the metric-30 path is not equal cost");
        assert_eq!(best[0].next_hop, "10.0.0.13".replace("13", "5"));
    }

    #[test]
    fn a_route_that_is_switched_off_or_stands_by_is_never_the_best_one() {
        let routes = vec![
            Route {
                disabled: true,
                ..route("10.1.10.0/24", "static", "10.0.0.66", 1)
            },
            Route {
                active: Some(false),
                ..route("10.1.0.0/16", "static", "10.0.0.67", 1)
            },
            Route {
                active: Some(true),
                ..route("0.0.0.0/0", "static", "10.0.0.1", 1)
            },
        ];
        let (best, prefix) = best_routes(&routes, "10.1.10.55");
        assert_eq!((best.len(), prefix), (1, Some(0)));
        assert_eq!(best[0].next_hop, "10.0.0.1");
        assert_eq!(
            unused_routes(&routes, "10.1.10.55"),
            [
                "10.1.10.0/24 by 10.0.0.66 is switched off",
                "10.1.0.0/16 by 10.0.0.67 is not in use"
            ]
        );
    }

    #[test]
    fn connected_routes_are_recognised_however_they_are_spelt() {
        assert!(is_connected(&route("10.1.10.0/24", "connected", "", 0)));
        assert!(is_connected(&route("10.1.10.0/24", "local", "", 0)));
        assert!(is_connected(&route("10.1.10.0/24", "", "", 0)));
        assert!(!is_connected(&route("10.1.10.0/24", "ospf", "10.0.0.1", 0)));
    }
}
