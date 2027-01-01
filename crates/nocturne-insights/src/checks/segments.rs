//! Which ports are known to be on one network, by what the devices have
//! heard on theirs.
//!
//! Two interfaces with one address are a clash where they can answer one
//! request, and nowhere else: every router a provider hands out has the same
//! address on the customer's side. Nobody tells Nocturne which networks touch
//! each other, but the devices do, as soon as one of them has heard both.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nocturne_drivers::model::Interface;

use crate::links;
use crate::net;
use crate::world::{DeviceData, World, canonical};

/// A port by its device's id and its canonical name.
type Port = (String, String);

/// One broadcast domain as far as one device can see it.
struct Segment {
    ports: BTreeSet<Port>,
    /// How that is known, for the evidence.
    known_by: String,
}

pub(super) struct Segments {
    all: Vec<Segment>,
}

/// The VLAN an address is in, for an interface that is one: `Vlan10`, or a
/// RouterOS interface of the type `vlan` with this tag.
fn tag(port: &Interface) -> Option<u64> {
    let number = canonical(&port.name);
    number
        .strip_prefix("vlan")
        .and_then(|number| number.trim().parse().ok())
        .or_else(|| {
            port.kind
                .eq_ignore_ascii_case("vlan")
                .then_some(port.vlan)
                .flatten()
        })
}

impl Segments {
    /// What the devices of one network have heard. Tables read longer ago than
    /// `oldest` say where things were then.
    pub fn of(world: &World, devices: &[&DeviceData], oldest: i64) -> Segments {
        // The interfaces with an address, by hardware address. A switch often
        // has one for all of its VLAN interfaces, and then the MAC alone says
        // that the device was heard and not on which of them.
        let mut by_mac: HashMap<String, Vec<(&DeviceData, &Interface)>> = HashMap::new();
        for data in devices.iter().copied() {
            for port in data.interface_rows().iter().filter(|p| !p.ipv4.is_empty()) {
                if let Some(mac) = net::normalise_mac(&port.mac) {
                    by_mac.entry(mac).or_default().push((data, port));
                }
            }
        }
        let heard = |mac: &str| -> Vec<(&DeviceData, &Interface, bool)> {
            let Some(found) = net::normalise_mac(mac).and_then(|mac| by_mac.get(&mac)) else {
                return Vec::new();
            };
            found
                .iter()
                .map(|(data, port)| {
                    let its = found.iter().filter(|(other, _)| other.id() == data.id());
                    (*data, *port, its.count() == 1)
                })
                .collect()
        };
        let port = |data: &DeviceData, name: &str| (data.id().to_string(), canonical(name));
        let called = links::by_name(devices);

        let mut all: Vec<Segment> = Vec::new();
        for data in devices.iter().copied() {
            let name = data.name();
            let mut arp: BTreeMap<&str, BTreeSet<Port>> = BTreeMap::new();
            for entry in data
                .arp
                .iter()
                .filter(|read| read.at >= oldest)
                .flat_map(|read| &read.rows)
            {
                for (far, there, only) in heard(&entry.mac) {
                    let has_it = there
                        .ipv4
                        .iter()
                        .filter_map(|text| text.split('/').next())
                        .any(|address| address == entry.ip);
                    if only || has_it {
                        let ports = arp.entry(&entry.interface).or_default();
                        ports.insert(port(far, &there.name));
                        ports.insert(port(data, &entry.interface));
                    }
                }
            }
            all.extend(arp.into_iter().map(|(interface, ports)| Segment {
                ports,
                known_by: format!("the ARP table of {name} has both on {interface}"),
            }));

            let mut learned: BTreeMap<(Option<u64>, &str), BTreeSet<Port>> = BTreeMap::new();
            for entry in data
                .mac_table
                .iter()
                .filter(|read| read.at >= oldest)
                .flat_map(|read| &read.rows)
            {
                let bridge = entry.bridge.as_deref().unwrap_or_default();
                if entry.vlan.is_none() && bridge.is_empty() {
                    continue;
                }
                for (far, there, only) in heard(&entry.mac) {
                    let in_it = match (tag(there), entry.vlan) {
                        (Some(tag), Some(vlan)) => tag == vlan,
                        // Learned on a bridge that does not say in which VLAN.
                        (Some(_), None) => false,
                        (None, _) => only,
                    };
                    if in_it {
                        learned
                            .entry((entry.vlan, bridge))
                            .or_default()
                            .insert(port(far, &there.name));
                    }
                }
            }
            for ((vlan, bridge), mut ports) in learned {
                // The device is on it as well, where it has an address there.
                ports.extend(
                    data.interface_rows()
                        .iter()
                        .filter(|own| match vlan {
                            Some(_) => tag(own) == vlan,
                            None => own.name == bridge,
                        })
                        .map(|own| port(data, &own.name)),
                );
                let place = match vlan {
                    Some(vlan) => format!("in VLAN {vlan}"),
                    None => format!("on {bridge}"),
                };
                all.push(Segment {
                    ports,
                    known_by: format!("{name} has learned the MAC addresses of both {place}"),
                });
            }

            let mut beside: BTreeMap<String, BTreeSet<Port>> = BTreeMap::new();
            for entry in data
                .neighbors
                .iter()
                .filter(|read| read.at >= oldest)
                .flat_map(|read| &read.rows)
            {
                let Some(far) = called(entry) else { continue };
                let ports = beside.entry(canonical(&entry.local_interface)).or_default();
                ports.insert(port(data, &entry.local_interface));
                ports.insert(port(far, &entry.remote_interface));
                // RouterOS names the bridge and the port of it: `bridge/ether2`.
                if entry.protocol == "mndp" {
                    ports.extend(
                        entry
                            .remote_interface
                            .split('/')
                            .map(|part| port(far, part)),
                    );
                }
            }
            all.extend(beside.into_iter().map(|(interface, ports)| {
                let shown = data
                    .interface(&interface)
                    .map_or(interface.as_str(), |port| port.name.as_str());
                Segment {
                    known_by: format!("the neighbour table of {name} has both on {shown}"),
                    ports,
                }
            }));
        }

        // Two switches cabled together that both have an interface in VLAN 10:
        // the cable is between two other ports, and carries it — unless it is
        // a routed one, with an address of its own at either end.
        for link in &world.links {
            let (Some(a), Some(b)) = (
                devices.iter().find(|data| data.id() == link.a.device_id),
                devices.iter().find(|data| data.id() == link.b.device_id),
            ) else {
                continue;
            };
            let routed = |data: &DeviceData, name: &str| {
                data.interface(name)
                    .is_none_or(|port| !port.ipv4.is_empty())
            };
            if routed(a, &link.a.interface) || routed(b, &link.b.interface) {
                continue;
            }
            for near in a.interface_rows() {
                let Some(vlan) = tag(near) else { continue };
                for far in b.interface_rows().iter().filter(|p| tag(p) == Some(vlan)) {
                    all.push(Segment {
                        ports: [port(a, &near.name), port(b, &far.name)].into(),
                        known_by: format!(
                            "they are cabled together, and both have it in VLAN {vlan}"
                        ),
                    });
                }
            }
        }
        all.retain(|segment| segment.ports.len() > 1);
        Segments { all }
    }

    /// Which of these are on one segment, by their place in the list, and how
    /// that is known. The first such group: one is enough for a clash.
    pub fn together(&self, ports: &[(&DeviceData, &Interface)]) -> Option<(Vec<usize>, &str)> {
        let wanted: Vec<Port> = ports
            .iter()
            .map(|(data, port)| (data.id().to_string(), canonical(&port.name)))
            .collect();
        self.all.iter().find_map(|segment| {
            let on_it: Vec<usize> = wanted
                .iter()
                .enumerate()
                .filter(|(_, port)| segment.ports.contains(*port))
                .map(|(place, _)| place)
                .collect();
            (on_it.len() > 1).then_some((on_it, segment.known_by.as_str()))
        })
    }
}
