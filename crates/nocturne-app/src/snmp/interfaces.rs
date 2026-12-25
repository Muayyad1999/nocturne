//! A device's interfaces by ifIndex, and what they are called.
//!
//! Every table of an agent names an interface by its ifIndex, and every
//! document of Nocturne names it by its name, so this is where the two meet:
//! the monitor's rows and metrics, the interface index map and the collected
//! tables all take their names from [`called`]. An ifIndex is worth nothing
//! after the read it was part of, because an agent may number its interfaces
//! afresh when it restarts; it is never stored beside a row.

use std::collections::{BTreeMap, HashMap, HashSet};

use nocturne_drivers::ifname;
use nocturne_drivers::profile::{InterfaceNames, Platform};
use nocturne_snmp::{Value, oids};

use super::ask::{Agent, Asked, Trouble};
use super::text;
use crate::app::App;
use crate::connect;
use crate::model::Device;

/// The most interfaces one device may have.
pub const MOST_INTERFACES: usize = 16_384;

/// What an agent says of one interface that a name can be made of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    /// The row's index: one number, the ifIndex, from a sound agent.
    pub index: Vec<u32>,
    /// `ifName`.
    pub name: Option<String>,
    /// `ifDescr`.
    pub descr: Option<String>,
}

impl Listed {
    pub fn new(index: &[u32], name: Option<&Value>, descr: Option<&Value>) -> Listed {
        Listed {
            index: index.to_vec(),
            name: name.and_then(text::name),
            descr: descr.and_then(text::name),
        }
    }

    fn number(&self) -> String {
        self.index
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }
}

/// An interface's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Called {
    pub name: String,
    /// Whether the agent gave it. A stand-in built from the index is a label
    /// for a screen, and says nothing after the device's next restart.
    pub given: bool,
}

/// Whether the names of a device's interfaces are written out in the long
/// form (`Gi1/0/1` → `GigabitEthernet1/0/1`), as its type says: the one it
/// was given, or the one it was found to be of.
///
/// A device without a type keeps the names it says itself. The long form is
/// Cisco's, and by its rules the `eth0` of a server is `Ethernet0`: every
/// chart drawn under that name would begin anew on the day somebody says
/// what the device is.
pub fn long_names(app: &App, device: &Device) -> bool {
    let platform = connect::which_platform(app, device).ok().flatten();
    spelled_out(platform.as_deref())
}

/// [`long_names`] of a type.
pub fn spelled_out(platform: Option<&Platform>) -> bool {
    platform.is_some_and(|platform| platform.profile.interface_names == InterfaceNames::Cisco)
}

/// The name of every interface in `rows`, in their order: `ifName`, or
/// `ifDescr` where there is none.
///
/// Two interfaces an agent gives one name (two ports somebody called
/// "uplink", the members of a stack) are told apart by their description
/// where that does it, and by their index where not. Under one name they
/// would be one interface to everything that joins on it, and a host behind
/// the one would be shown behind the other.
pub fn called(rows: &[Listed], long: bool) -> Vec<Called> {
    let spell = |text: &str| {
        if long {
            ifname::long(text)
        } else {
            text.to_string()
        }
    };
    let named: Vec<Option<String>> = rows
        .iter()
        .map(|row| row.name.as_deref().or(row.descr.as_deref()).map(spell))
        .collect();
    let mut bearers: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, name) in named.iter().enumerate() {
        if let Some(name) = name {
            bearers
                .entry(name.to_ascii_lowercase())
                .or_default()
                .push(at);
        }
    }
    named
        .iter()
        .zip(rows)
        .map(|(name, row)| {
            let Some(name) = name else {
                return Called {
                    name: format!("ifIndex {}", row.number()),
                    given: false,
                };
            };
            let sharing = &bearers[&name.to_ascii_lowercase()];
            if sharing.len() == 1 {
                return Called {
                    name: name.clone(),
                    given: true,
                };
            }
            let descriptions: HashSet<Option<&str>> = sharing
                .iter()
                .map(|at| rows[*at].descr.as_deref())
                .collect();
            let apart = descriptions.len() == sharing.len() && !descriptions.contains(&None);
            Called {
                name: match row.descr.as_deref() {
                    Some(descr) if apart && !descr.eq_ignore_ascii_case(name) => {
                        format!("{name} ({descr})")
                    }
                    _ => format!("{name} (ifIndex {})", row.number()),
                },
                given: true,
            }
        })
        .collect()
}

/// How fast a link is, in bits a second: `ifHighSpeed`, which counts in
/// megabits, or `ifSpeed`, which ends at 4.29 Gbit/s and says just that of
/// everything faster.
pub fn link_speed(high: Option<u64>, plain: Option<u64>) -> Option<u64> {
    high.filter(|megabits| *megabits > 0)
        .map(|megabits| megabits.saturating_mul(1_000_000))
        .or_else(|| plain.filter(|speed| (1..u64::from(u32::MAX)).contains(speed)))
}

/// One interface, for tying a row of another table to it.
#[derive(Clone, Debug, Default)]
pub struct Interface {
    pub name: String,
    /// `ifName` and `ifDescr` as the agent has them.
    pub reported: Vec<String>,
    /// `ifType`.
    pub kind: Option<u32>,
    pub mac: Option<String>,
}

impl Interface {
    /// Whether it is an Ethernet port, or something an agent calls one.
    pub fn is_ethernet(&self) -> bool {
        // ethernetCsmacd, and the numbers it replaced that agents still use:
        // iso88023Csmacd, fastEther, fastEtherFX, gigabitEthernet.
        matches!(self.kind, Some(6 | 7 | 62 | 69 | 117))
    }

    /// Whether it is the device itself (softwareLoopback).
    pub fn is_loopback(&self) -> bool {
        self.kind == Some(24)
    }

    /// Whether a bridge may have it as a port: an Ethernet port, a group of
    /// them (ieee8023adLag), a radio (ieee80211, radioMAC), or something the
    /// agent has only its own word for (propVirtual).
    pub fn may_be_a_port(&self) -> bool {
        self.is_ethernet() || matches!(self.kind, Some(53 | 71 | 161 | 188))
    }
}

/// The interfaces of one device as they are during one read.
#[derive(Debug, Default)]
pub struct Interfaces {
    by_index: BTreeMap<u32, Interface>,
    /// Everything an interface answers to, in lower case, and which do.
    answering: HashMap<String, Vec<u32>>,
}

impl Interfaces {
    pub async fn read(agent: &mut Agent, long: bool) -> Asked<Interfaces> {
        let rows = agent
            .table(
                [
                    oids::IF_DESCR,
                    oids::IF_NAME,
                    oids::IF_TYPE,
                    oids::IF_PHYS_ADDRESS,
                ],
                MOST_INTERFACES,
            )
            .await?;
        if rows.is_empty() {
            // There is no device without an interface: this one was reached
            // through one.
            return Err(Trouble::Bad(
                "the agent answers but lists no interfaces, so nothing it says of a port can be tied to one. Usually that is a community or an SNMPv3 user that is allowed to see only a part of what the agent has: look at its view on the device"
                    .into(),
            ));
        }
        let listed: Vec<Listed> = rows
            .iter()
            .map(|row| Listed::new(&row.index, row.cells[1].as_ref(), row.cells[0].as_ref()))
            .collect();
        let names = called(&listed, long);
        let interfaces = rows
            .iter()
            .zip(listed)
            .zip(names)
            .filter_map(|((row, listed), called)| {
                Some((
                    row.one()?,
                    Interface {
                        name: called.name,
                        reported: listed.name.into_iter().chain(listed.descr).collect(),
                        kind: row.number(2),
                        mac: row.cells[3].as_ref().and_then(text::mac_of),
                    },
                ))
            })
            .collect();
        Ok(Interfaces::of(interfaces))
    }

    pub fn of(by_index: BTreeMap<u32, Interface>) -> Interfaces {
        let mut answering: HashMap<String, Vec<u32>> = HashMap::new();
        for (index, interface) in &by_index {
            let mut labels: HashSet<String> = HashSet::new();
            for reported in &interface.reported {
                labels.insert(reported.to_ascii_lowercase());
                labels.insert(ifname::long(reported).to_ascii_lowercase());
            }
            for label in labels {
                answering.entry(label).or_default().push(*index);
            }
        }
        Interfaces {
            by_index,
            answering,
        }
    }

    pub fn get(&self, index: u32) -> Option<&Interface> {
        self.by_index.get(&index)
    }

    pub fn name(&self, index: u32) -> Option<&str> {
        self.get(index).map(|interface| interface.name.as_str())
    }

    /// Whether an interface is the bridge itself, which is none of its ports.
    pub fn is_bridge(&self, index: u32) -> bool {
        self.get(index)
            .is_some_and(|interface| interface.kind == Some(209))
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Interface)> {
        self.by_index
            .iter()
            .map(|(index, interface)| (*index, interface))
    }

    /// The one interface that `label` is the name or the description of.
    /// `None` when there is none, and when there are several.
    pub fn labelled(&self, label: &str) -> Option<u32> {
        let label = label.trim();
        [
            label.to_ascii_lowercase(),
            ifname::long(label).to_ascii_lowercase(),
        ]
        .iter()
        .find_map(|label| self.answering.get(label))
        .and_then(|found| match found.as_slice() {
            [only] => Some(*only),
            _ => None,
        })
    }

    /// The one interface with this MAC address. Ports of a switch often have
    /// the switch's, and then none is meant.
    pub fn addressed(&self, mac: &str) -> Option<u32> {
        let mut found = self
            .iter()
            .filter(|(_, interface)| interface.mac.as_deref() == Some(mac))
            .map(|(index, _)| index);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn listed(index: u32, name: &str, descr: &str) -> Listed {
        let some = |text: &str| (!text.is_empty()).then(|| text.to_string());
        Listed {
            index: vec![index],
            name: some(name),
            descr: some(descr),
        }
    }

    fn names(rows: &[Listed], long: bool) -> Vec<String> {
        called(rows, long)
            .into_iter()
            .map(|called| called.name)
            .collect()
    }

    #[test]
    fn an_interface_is_called_by_its_name_then_its_description_then_its_index() {
        let rows = [
            listed(1, "Gi1/0/1", "GigabitEthernet1/0/1"),
            listed(2, "", "FastEthernet0/2"),
            listed(3, "", ""),
        ];
        assert_eq!(
            names(&rows, true),
            ["GigabitEthernet1/0/1", "FastEthernet0/2", "ifIndex 3"]
        );
        assert_eq!(
            names(&rows, false),
            ["Gi1/0/1", "FastEthernet0/2", "ifIndex 3"]
        );
        assert_eq!(
            called(&rows, true)
                .iter()
                .map(|called| called.given)
                .collect::<Vec<_>>(),
            [true, true, false]
        );
    }

    #[test]
    fn a_speed_an_agent_cannot_write_down_is_not_one() {
        for (high, plain, expected) in [
            (Some(10_000), Some(4_294_967_295), Some(10_000_000_000)),
            (Some(0), Some(100_000_000), Some(100_000_000)),
            (None, Some(1_000_000_000), Some(1_000_000_000)),
            (None, Some(4_294_967_295), None),
            (Some(0), Some(0), None),
            (None, None, None),
        ] {
            assert_eq!(link_speed(high, plain), expected, "{high:?}, {plain:?}");
        }
    }

    #[test]
    fn two_interfaces_of_one_name_stay_two_interfaces() {
        assert_eq!(
            names(
                &[
                    listed(3, "uplink", "Port 3"),
                    listed(7, "Uplink", "Port 7"),
                    listed(8, "camera", "Port 8"),
                ],
                false
            ),
            ["uplink (Port 3)", "Uplink (Port 7)", "camera"]
        );
        // Descriptions that do not tell them apart either.
        for (first, second) in [("Ethernet", "Ethernet"), ("", "Port 7"), ("port", "port")] {
            assert_eq!(
                names(
                    &[listed(3, "port", first), listed(7, "port", second)],
                    false
                ),
                ["port (ifIndex 3)", "port (ifIndex 7)"]
            );
        }
    }

    #[test]
    fn a_label_finds_the_one_interface_that_answers_to_it() {
        let interface = |name: &str, reported: &[&str], mac: &str| Interface {
            name: name.to_string(),
            reported: reported.iter().map(ToString::to_string).collect(),
            kind: Some(6),
            mac: Some(mac.to_string()),
        };
        let interfaces = Interfaces::of(BTreeMap::from([
            (
                10101,
                interface(
                    "GigabitEthernet1/0/1",
                    &["Gi1/0/1", "GigabitEthernet1/0/1"],
                    "00:00:00:00:00:01",
                ),
            ),
            (
                49153,
                interface(
                    "uplink (Port 3)",
                    &["uplink", "Port 3"],
                    "00:00:00:00:00:02",
                ),
            ),
            (
                49157,
                interface(
                    "uplink (Port 7)",
                    &["uplink", "Port 7"],
                    "00:00:00:00:00:02",
                ),
            ),
        ]));
        for (label, expected) in [
            ("Gi1/0/1", Some(10101)),
            ("gigabitethernet 1/0/1", Some(10101)),
            ("GigabitEthernet1/0/1", Some(10101)),
            ("Port 3", Some(49153)),
            // Two ports have that name, and nothing says which is meant.
            ("uplink", None),
            ("Gi1/0/2", None),
            ("", None),
        ] {
            assert_eq!(interfaces.labelled(label), expected, "{label}");
        }
        assert_eq!(interfaces.addressed("00:00:00:00:00:01"), Some(10101));
        assert_eq!(interfaces.addressed("00:00:00:00:00:02"), None);
        assert_eq!(interfaces.addressed("00:00:00:00:00:03"), None);
    }
}
