//! "Which switch port is this plugged into?"
//!
//! An IP becomes a MAC through the collected ARP tables, the MAC is looked up
//! in every collected MAC table, and the sighting that is an edge port wins —
//! the trunks and uplinks where the same MAC was seen are the path to it, not
//! where it is. Every step is reported in `how`, because an answer nobody can
//! check is worth very little.
//!
//! All of it in one network. A twin learns the same MAC addresses as the
//! original, on ports nobody can walk to; see [`crate::ask`].

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

use nocturne_app::App;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::settings;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::ask::{self, Asked, Named};
use crate::data::{Collected, Networks, Owner, bare_mac, pretty, short};
use crate::endpoints::{self, PortKind, Sighting};
use crate::export::timestamp;
use crate::model::{Network, SETTINGS_SECTION, Settings};
use crate::physical;

#[derive(Debug, Default, Deserialize)]
pub struct Params {
    /// An IP address, a MAC address in any notation, or a device name.
    pub query: String,
    /// Look in this lab. Left out, the question goes to the network it can
    /// only mean, and to the real one when several could answer.
    #[serde(default)]
    pub lab_id: Option<String>,
}

/// One place the address was seen.
#[derive(Clone, Debug, Serialize)]
pub struct Location {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u64>,
    /// `access`, `trunk` or `uplink`.
    pub kind: String,
    /// When the MAC table it came from was collected.
    pub seen_at: i64,
    /// How many MACs that port has learnt.
    pub macs_on_port: usize,
    /// How many others are on the port with it, where the port is not known to
    /// lead to another network device: then something that is not read stands
    /// in between.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub together_with: Option<usize>,
    /// `dynamic`, `static`, … as the device labelled the entry.
    pub entry_kind: String,
    pub why: String,
}

#[derive(Debug, Serialize)]
pub struct Located {
    /// Which network this is the answer of: `null` is the real one.
    pub network: Network,
    /// The other networks that know what was asked for.
    pub also_in: Vec<Network>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    /// Every sighting, by the name of the device and then by interface.
    pub locations: Vec<Location>,
    /// The index in `locations` of the port the host is most likely on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub best: Option<usize>,
    /// The reasoning, step by step. With more than one network the first
    /// step says which was looked in.
    pub how: Vec<String>,
}

/// Why a network has no answer, and at which step it ran out.
struct Unanswered {
    step: &'static str,
    message: String,
}

/// Every device of the network, as the scope for a search that is not limited
/// to a view.
fn everything(collected: &Collected) -> BTreeSet<String> {
    collected
        .devices
        .iter()
        .map(|row| row.device.id.clone())
        .collect()
}

/// What was asked for, resolved to a MAC address, with the sentences that
/// explain how.
struct Resolved {
    mac: String,
    ip: Option<String>,
    how: Vec<String>,
}

fn is_address(query: &str) -> bool {
    query.parse::<IpAddr>().is_ok() || bare_mac(query).is_some()
}

/// Whether a network has seen an address: in an ARP table, or for a MAC
/// address in a MAC table. That a device has it is not enough: those tables
/// are all there is to find a port with, and a network is not to be offered
/// that would answer "not found".
fn has_seen(collected: &Collected, address: &str) -> bool {
    if address.parse::<IpAddr>().is_ok() {
        return collected.has_arp_for(address);
    }
    let mut arp = collected.arp.values().flat_map(|aged| &aged.rows);
    let wanted = bare_mac(address);
    let mut learnt = collected.mac_table.values().flat_map(|aged| &aged.rows);
    wanted.is_some()
        && (learnt.any(|entry| bare_mac(&entry.mac) == wanted)
            || arp.any(|entry| bare_mac(&entry.mac) == wanted))
}

/// Find where a host is.
pub async fn locate(app: &App, params: &Params) -> AppResult<Located> {
    let query = params.query.trim();
    if query.is_empty() {
        return Err(AppError::invalid(
            "give an IP address, a MAC address or a device name to look for",
        ));
    }
    let config: Settings = settings::get(app, SETTINGS_SECTION)?;
    let networks = Networks::load(app).await?;
    let named = if is_address(query) {
        Named::Address(query)
    } else {
        Named::Device(query)
    };
    let Asked {
        collected,
        also_in,
        several,
    } = ask::which(&networks, params.lab_id.as_deref(), &[named], has_seen)?;
    let resolved = match named {
        Named::Address(address) => resolve_address(collected, address),
        Named::Device(name) => {
            // Without `lab_id` every network was asked for a device of that name.
            let place = match &params.lab_id {
                Some(lab_id) if !lab_id.trim().is_empty() => ask::called(&collected.network),
                _ => "the inventory".to_string(),
            };
            resolve_name(collected, name, &place)
        }
    };
    let mut resolved = resolved.map_err(|Unanswered { step, message }| {
        AppError::new("not_found", message).with_details(json!({
            "query": query,
            "step": step,
            "network": collected.network,
            "also_in": also_in,
        }))
    })?;
    if several {
        let place = ask::called(&collected.network);
        resolved.how.insert(0, format!("looked in {place}"));
    }
    Ok(search(collected, &config, resolved, also_in))
}

/// Look for a MAC address in the MAC tables of one network.
fn search(
    collected: &Collected,
    config: &Settings,
    resolved: Resolved,
    also_in: Vec<Network>,
) -> Located {
    let Resolved { mac, ip, mut how } = resolved;
    let scope = everything(collected);
    let reported = physical::build(collected, &scope);
    let seen = endpoints::sightings(
        collected,
        &scope,
        &reported.network_ports,
        config.endpoint_max_macs as usize,
    );
    let sightings: Vec<Sighting> = seen.get(&mac).cloned().unwrap_or_default();
    let best = endpoints::best_sighting(&sightings);
    if sightings.is_empty() {
        how.push(format!(
            "{} is in no collected MAC table of this network. Collect `mac_table` from the access \
             switches of that VLAN and ask again",
            pretty(&mac)
        ));
    } else {
        how.push(format!(
            "{} is in the MAC table of {} port{}",
            pretty(&mac),
            sightings.len(),
            if sightings.len() == 1 { "" } else { "s" }
        ));
    }
    if let Some(index) = best {
        let chosen = &sightings[index];
        let fits_as_well = |sighting: &Sighting| {
            (sighting.kind, sighting.macs_on_port) == (chosen.kind, chosen.macs_on_port)
        };
        let port = |sighting: &Sighting| {
            format!(
                "{} {} ({})",
                collected.name_of(&sighting.device_id),
                short(&sighting.interface),
                sighting.kind.as_str()
            )
        };
        let others = || {
            let others = sightings.iter().enumerate();
            others.filter_map(|(other, sighting)| (other != index).then_some(sighting))
        };
        let alike: Vec<String> = others()
            .filter(|sighting| fits_as_well(sighting))
            .map(|sighting| format!("{}, read {}", port(sighting), timestamp(sighting.seen_at)))
            .collect();
        how.push(format!(
            "{} {} is {}: {}",
            collected.name_of(&chosen.device_id),
            chosen.interface,
            if alike.is_empty() {
                "the answer"
            } else {
                "the one named here, and not the only one it can be"
            },
            chosen.why
        ));
        if !alike.is_empty() {
            how.push(format!(
                "it is learnt just as well on {}, and no table says which of them is nearer to it \
                 (this one was read {}): collect `neighbors` and `interfaces` from these switches \
                 to tell the port that leads from one to the other",
                alike.join(", "),
                timestamp(chosen.seen_at)
            ));
        }
        if let Some(others) = chosen.together_with() {
            how.push(together(collected, chosen, others));
        }
        let behind: Vec<String> = others()
            .filter(|sighting| !fits_as_well(sighting) && sighting.kind <= PortKind::Crowded)
            .map(|sighting| {
                format!(
                    "{} with {} MAC addresses, read {}",
                    port(sighting),
                    sighting.macs_on_port,
                    timestamp(sighting.seen_at)
                )
            })
            .collect();
        if !behind.is_empty() {
            how.push(format!(
                "it is also learnt on {}: with more addresses behind it, that is most likely the \
                 way to the port above, which was read {}. No neighbour was read there that would \
                 prove it",
                behind.join(", "),
                timestamp(chosen.seen_at)
            ));
        }
        let elsewhere: Vec<String> = others()
            .filter(|sighting| !fits_as_well(sighting) && sighting.kind > PortKind::Crowded)
            .map(port)
            .collect();
        if !elsewhere.is_empty() {
            how.push(format!(
                "it is also learnt on {} — that is the path frames take to reach it, not where it \
                 is plugged in",
                elsewhere.join(", ")
            ));
        }
        if chosen.kind > PortKind::Crowded {
            how.push(
                "no port looks like an edge port, so this is the best guess, not an answer: \
                 collect `neighbors` and `interfaces` from these switches to tell uplinks from \
                 access ports"
                    .to_string(),
            );
        }
    }

    let locations = sightings
        .iter()
        .map(|sighting| Location {
            device: collected.name_of(&sighting.device_id),
            device_id: sighting.device_id.clone(),
            interface: sighting.interface.clone(),
            vlan: sighting.vlan,
            kind: sighting.kind.as_str().to_string(),
            seen_at: sighting.seen_at,
            macs_on_port: sighting.macs_on_port,
            together_with: sighting.together_with(),
            entry_kind: sighting.entry_kind.clone(),
            why: sighting.why.clone(),
        })
        .collect();

    Located {
        network: collected.network.clone(),
        also_in,
        vendor: nocturne_tools::mac::vendor(&pretty(&mac)),
        mac: Some(pretty(&mac)),
        ip,
        locations,
        best,
        how,
    }
}

/// An IP or a MAC address.
fn resolve_address(collected: &Collected, address: &str) -> Result<Resolved, Unanswered> {
    let mut how = Vec::new();
    if address.parse::<IpAddr>().is_err()
        && let Some(mac) = bare_mac(address)
    {
        how.push(format!(
            "`{address}` read as the MAC address {}",
            pretty(&mac)
        ));
        let ip = endpoints::arp_index(collected)
            .get(&mac)
            .and_then(|ips| ips.iter().next().cloned());
        if let Some(ip) = &ip {
            how.push(format!(
                "a collected ARP table gives {} the address {ip}",
                pretty(&mac)
            ));
        }
        return Ok(Resolved { mac, ip, how });
    }

    let wanted = address.to_ascii_lowercase();
    let mut found: Vec<(String, String, i64)> = Vec::new();
    for (device_id, aged) in &collected.arp {
        for entry in &aged.rows {
            if entry.ip.trim().eq_ignore_ascii_case(&wanted)
                && let Some(mac) = bare_mac(&entry.mac)
            {
                found.push((mac, device_id.clone(), aged.at));
            }
        }
    }
    found.sort_by(|a, b| b.2.cmp(&a.2).then(a.1.cmp(&b.1)));
    let Some((mac, device_id, at)) = found.first().cloned() else {
        return Err(Unanswered {
            step: "arp",
            message: format!(
                "no collected ARP table of this network has an entry for {address}. Collect `arp` \
                 from the router or switch that owns that subnet, then ask again"
            ),
        });
    };
    how.push(format!(
        "{address} is at {} in the ARP table of {} (collected {})",
        pretty(&mac),
        collected.name_of(&device_id),
        timestamp(at)
    ));
    let distinct: BTreeSet<&String> = found.iter().map(|(mac, ..)| mac).collect();
    if distinct.len() > 1 {
        how.push(format!(
            "{} different MAC addresses are recorded for {address}; the most recently collected \
             one is used",
            distinct.len()
        ));
    }
    Ok(Resolved {
        mac,
        ip: Some(wanted),
        how,
    })
}

/// The port is known and what is on it is more than one thing: what Nocturne
/// can say of where in there it is, which is nothing.
pub(crate) fn together(collected: &Collected, chosen: &Sighting, others: usize) -> String {
    let device = collected.name_of(&chosen.device_id);
    let mut said = format!(
        "it is on this port together with {others} other MAC address{}: something that Nocturne \
         does not read stands between — a switch without management, an access point, a telephone \
         with a computer behind it — and no table says which of its sockets it is in",
        if others == 1 { "" } else { "es" }
    );
    if !collected.neighbors.contains_key(&chosen.device_id) {
        said.push_str(&format!(
            ". Whether the port leads to another switch that could be asked is not known either: \
             the neighbours of {device} have not been collected"
        ));
    }
    said
}

/// A device name: look for the MAC addresses of its own interfaces. `place`
/// is where a device of that name was looked for.
fn resolve_name(collected: &Collected, query: &str, place: &str) -> Result<Resolved, Unanswered> {
    let row = match collected.find(query) {
        Owner::Device(id) => collected.device(id),
        Owner::Nobody => None,
        Owner::Several(ids) => {
            return Err(Unanswered {
                step: "name",
                message: format!(
                    "`{query}` can mean {}. Give the name one of them has in the inventory",
                    ask::names(collected, &ids)
                ),
            });
        }
    };
    let Some(row) = row else {
        return Err(Unanswered {
            step: "name",
            message: format!(
                "`{query}` is not an IP address or a MAC address, and no device of that name is in \
                 {place}. Nocturne does not resolve names, so give an address"
            ),
        });
    };
    let device = &row.device;
    let mut how = vec![format!(
        "`{query}` is the device {} in the inventory",
        device.name
    )];
    let macs: Vec<String> = collected
        .interfaces
        .get(&device.id)
        .map(|aged| {
            aged.rows
                .iter()
                .filter_map(|interface| bare_mac(&interface.mac))
                .collect()
        })
        .unwrap_or_default();
    // The MAC that another switch has learnt is the one we want.
    let elsewhere: BTreeMap<String, usize> = macs
        .iter()
        .map(|mac| {
            let count = collected
                .mac_table
                .iter()
                .filter(|(device_id, _)| *device_id != &device.id)
                .flat_map(|(_, aged)| aged.rows.iter())
                .filter(|entry| bare_mac(&entry.mac).as_deref() == Some(mac.as_str()))
                .count();
            (mac.clone(), count)
        })
        .collect();
    let chosen = elsewhere
        .iter()
        .filter(|(_, count)| **count > 0)
        .max_by_key(|(mac, count)| (**count, std::cmp::Reverse((*mac).clone())))
        .map(|(mac, _)| mac.clone())
        .or_else(|| macs.first().cloned());
    let Some(mac) = chosen else {
        return Err(Unanswered {
            step: "interfaces",
            message: format!(
                "no interface MAC address has been collected from {}, so there is nothing to look \
                 for. Collect `interfaces` from it first",
                device.name
            ),
        });
    };
    how.push(format!(
        "its interfaces have the MAC address {}, which is what the MAC tables are searched for",
        pretty(&mac)
    ));
    Ok(Resolved {
        mac,
        ip: Some(device.address.clone()).filter(|address| !address.is_empty()),
        how,
    })
}
