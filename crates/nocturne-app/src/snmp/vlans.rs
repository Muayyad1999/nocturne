//! The VLANs of a device and which of its ports are in them (Q-BRIDGE-MIB).
//!
//! An agent says it VLAN by VLAN: a string of bits for the bridge ports that
//! send the VLAN, and one for those of them that send it without a tag.
//! Turned round it says what a port is for, which is what is asked about a
//! port: whether one host is behind it, or a switch with many.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use nocturne_drivers::model::Vlan;
use nocturne_snmp::{Value, oids};

use super::ask::{Asked, Trouble};
use super::bridge::{LAST_VLAN, MOST_PORTS, MOST_VLANS, some_of};
use super::{Answer, Reader};

/// The longest list of ports that is read, in octets: one bit for each.
const LONGEST_LIST: usize = MOST_PORTS / 8;
/// The most often a port may be in a VLAN, over all of them: every VLAN there
/// can be on every port of a large chassis.
const MOST_MEMBERSHIPS: usize = 2_000_000;
/// How many of those a document names: every VLAN on thirty-two trunks.
const MOST_NAMED: usize = 131_072;

/// What one interface carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    /// How many VLANs it sends with a tag, and how many without.
    tagged: usize,
    untagged: usize,
    /// One of those it sends without.
    plain: Option<u32>,
    /// `dot1qPvid`: the VLAN of what comes in without a tag, and whether
    /// that one goes out without a tag too.
    pvid: Option<u32>,
    both_ways: bool,
}

impl Carried {
    fn add(&mut self, vlan: u32, with_a_tag: bool) {
        if with_a_tag {
            self.tagged += 1;
        } else {
            self.untagged += 1;
            self.plain = Some(vlan);
            self.both_ways |= self.pvid == Some(vlan);
        }
    }

    /// One VLAN goes out without a tag, and what comes in without one is put
    /// into another.
    fn is_at_odds(&self) -> bool {
        self.untagged > 0 && self.pvid.is_some() && !self.both_ways
    }

    /// "access", "trunk", or nothing where the agent does not say it: one
    /// VLAN without a tag and one with is a telephone and the computer behind
    /// it as often as another switch.
    pub fn mode(&self) -> &'static str {
        match (self.untagged, self.tagged) {
            (1, 0) if !self.is_at_odds() => "access",
            (0, 1) | (_, 2..) => "trunk",
            _ => "",
        }
    }

    /// The VLAN of an access port, or the native one of a trunk.
    pub fn vlan(&self) -> Option<u32> {
        match (self.untagged, self.tagged) {
            _ if self.is_at_odds() => None,
            // In no VLAN's list, where some agents have only the ports that
            // are up.
            (0, 0) => self.pvid,
            (0, _) => None,
            (1, _) => self.plain,
            _ => self.pvid,
        }
    }
}

/// What a device says of its VLANs.
#[derive(Clone, Debug, Default)]
pub struct Vlans {
    /// `None` where the agent lists no VLANs, although it says which one a
    /// port's untagged frames go into (RouterOS). A list without the others
    /// would be taken for all there are.
    rows: Option<Vec<Vlan>>,
    /// By ifIndex.
    carried: BTreeMap<u32, Carried>,
    /// What is known to be missing: of the ports, and of the rows as well.
    of_ports: Vec<String>,
    of_rows: Vec<String>,
}

impl Vlans {
    pub fn carried(&self, index: u32) -> Option<&Carried> {
        self.carried.get(&index)
    }
}

/// How an agent writes a list of ports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Written {
    /// As the MIB has it: a bit for each port, the highest one first.
    Bits,
    /// As numbers with commas between them (Junos): `3,4434,4443`.
    Numbers,
    /// As the octets of the MIB, printed (SONiC): `ff ff ff f8`.
    Printed,
}

impl Written {
    /// How the agent that wrote these lists did it.
    ///
    /// That they look like text is not enough, because a string of bits may
    /// look like anything. Read as text, more of the ports have to be ones
    /// the bridge has.
    fn of(lists: &[&[u8]], known: &BTreeSet<u32>) -> Written {
        let fits = |written: Written| {
            let used = written.used(lists);
            (used.intersection(known).count(), used.len())
        };
        let (found, of) = fits(Written::Bits);
        [Written::Numbers, Written::Printed]
            .into_iter()
            .filter(|written| lists.iter().all(|list| written.may_be(list)))
            .find(|written| {
                let (as_text, of_text) = fits(*written);
                as_text * of > found * of_text
            })
            .unwrap_or(Written::Bits)
    }

    fn may_be(self, list: &[u8]) -> bool {
        list.iter().all(|octet| match self {
            Written::Bits => true,
            Written::Numbers => octet.is_ascii_digit() || *octet == b',',
            Written::Printed => octet.is_ascii_hexdigit() || *octet == b' ',
        })
    }

    /// Whether a list goes on after the ports that are read of it.
    fn goes_on(self, list: &[u8]) -> bool {
        let text = || std::str::from_utf8(list).unwrap_or_default();
        match self {
            Written::Bits => list.iter().skip(LONGEST_LIST).any(|octet| *octet != 0),
            Written::Numbers => {
                text()
                    .split(',')
                    .filter(|number| !number.is_empty())
                    .any(|number| {
                        number
                            .parse::<usize>()
                            .map_or(true, |port| port > MOST_PORTS)
                    })
            }
            Written::Printed => text()
                .split_whitespace()
                .skip(LONGEST_LIST)
                .any(|octet| octet.bytes().any(|digit| digit != b'0')),
        }
    }

    /// A list as the MIB would have it, as far as it is read.
    fn ports(self, list: &[u8]) -> Ports<'_> {
        let text = || std::str::from_utf8(list).unwrap_or_default();
        let octets: Cow<'_, [u8]> = match self {
            Written::Bits => list[..list.len().min(LONGEST_LIST)].into(),
            Written::Numbers => {
                let mut octets = Vec::new();
                for port in text().split(',').filter_map(|number| number.parse().ok()) {
                    if let Some((at, bit)) = bit_of(port).filter(|(at, _)| *at < LONGEST_LIST) {
                        octets.resize(octets.len().max(at + 1), 0);
                        octets[at] |= bit;
                    }
                }
                octets.into()
            }
            Written::Printed => text()
                .split_whitespace()
                .filter_map(|octet| u8::from_str_radix(octet, 16).ok())
                .take(LONGEST_LIST)
                .collect::<Vec<u8>>()
                .into(),
        };
        Ports(octets)
    }

    /// The ports in any of the lists.
    ///
    /// An agent may send a list for each of four thousand VLANs with sixteen
    /// thousand ports in each, so they are laid over each other as they are.
    /// Taken port by port, that is a hundred million ports.
    fn used(self, lists: &[&[u8]]) -> BTreeSet<u32> {
        let mut any: Vec<u8> = Vec::new();
        for list in lists {
            let Ports(octets) = self.ports(list);
            any.resize(any.len().max(octets.len()), 0);
            for (any, octet) in any.iter_mut().zip(octets.iter()) {
                *any |= octet;
            }
        }
        Ports(any.into()).iter().collect()
    }
}

/// `PortList`: the first bit of the first octet is port 1.
struct Ports<'a>(Cow<'a, [u8]>);

/// Which octet and which bit of it a port is. There is no port nought.
fn bit_of(port: u32) -> Option<(usize, u8)> {
    let before = port.checked_sub(1)?;
    Some((usize::try_from(before / 8).ok()?, 0x80 >> (before % 8)))
}

impl Ports<'_> {
    fn has(&self, port: u32) -> bool {
        bit_of(port).is_some_and(|(at, bit)| self.0.get(at).is_some_and(|octet| octet & bit != 0))
    }

    fn iter(&self) -> impl Iterator<Item = u32> {
        (0u32..)
            .step_by(8)
            .zip(self.0.iter())
            .flat_map(|(before, octet)| {
                (0..8)
                    .filter(move |bit| octet & (0x80 >> bit) != 0)
                    .map(move |bit| before + bit + 1)
            })
    }
}

/// One VLAN as the agent lists it.
#[derive(Default)]
struct Listed {
    name: String,
    status: &'static str,
    /// The ports that send it, and those that send it without a tag.
    egress: Vec<u8>,
    untagged: Vec<u8>,
}

fn octets(cell: Option<&Value>) -> Vec<u8> {
    cell.and_then(Value::as_bytes)
        .map(<[u8]>::to_vec)
        .unwrap_or_default()
}

impl Reader {
    /// The device's VLANs. `None` when its agent has nothing to say of any.
    pub async fn vlans(&mut self) -> Answer<Vec<Vlan>> {
        let Some(vlans) = self.vlan_tables().await? else {
            return Ok(None);
        };
        let Some(rows) = &vlans.rows else {
            return Ok(None);
        };
        self.missing
            .extend(vlans.of_ports.iter().chain(&vlans.of_rows).cloned());
        Ok(Some(rows.clone()))
    }

    /// What each interface carries.
    pub async fn vlans_on_interfaces(&mut self) -> Answer<Arc<Vlans>> {
        let vlans = self.vlan_tables().await?;
        if let Some(vlans) = &vlans {
            self.missing.extend(vlans.of_ports.iter().cloned());
        }
        Ok(vlans)
    }

    /// One read for both, however it went.
    async fn vlan_tables(&mut self) -> Answer<Arc<Vlans>> {
        if let Some(read) = &self.vlans {
            return read.clone();
        }
        let read = self.read_vlans().await;
        self.vlans = Some(read.clone());
        read
    }

    async fn read_vlans(&mut self) -> Answer<Arc<Vlans>> {
        let (listed, odd) = self.listed_vlans().await?;
        let pvids: BTreeMap<u32, u32> = self
            .agent
            .table([oids::DOT1Q_PVID], MOST_PORTS)
            .await?
            .iter()
            .filter_map(|row| Some((row.one()?, row.number(0)?)))
            .collect();
        let has_a_list = !(listed.is_empty() && odd.is_empty())
            || self
                .agent
                .has_any([oids::DOT1Q_VLAN_VERSION_NUMBER, oids::DOT1Q_NUM_VLANS])
                .await?;
        if !has_a_list && pvids.is_empty() {
            return Ok(None);
        }

        let ports = self.ports(None).await?;
        let lists: Vec<&[u8]> = listed
            .values()
            .flat_map(|vlan| [vlan.egress.as_slice(), vlan.untagged.as_slice()])
            .collect();
        let written = Written::of(&lists, &ports.base.keys().copied().collect());
        let used = written.used(&lists);
        let too_long = listed
            .values()
            .filter(|vlan| written.goes_on(&vlan.egress) || written.goes_on(&vlan.untagged))
            .count();
        let tied = self.tie(&ports, &used).await?;
        // Tied by themselves: an agent may number the ports of this column
        // another way than those of its lists.
        let numbers: BTreeSet<u32> = pvids.keys().copied().collect();
        let tied_pvids = self.tie(&ports, &numbers).await?;
        let pvids: BTreeMap<u32, u32> = pvids
            .iter()
            .filter(|(_, vlan)| (1..=LAST_VLAN).contains(*vlan))
            .filter_map(|(port, vlan)| Some((*tied_pvids.get(port)?, *vlan)))
            .collect();

        let (carried, members) = turned_round(&listed, written, &tied, &pvids)?;
        let mut vlans = Vlans {
            carried,
            ..Vlans::default()
        };
        let mut rows = Vec::with_capacity(listed.len());
        let named = members.iter().map(Vec::len).sum::<usize>() <= MOST_NAMED;
        if !named {
            vlans.of_rows.push(format!(
                "the ports of the VLANs are left out, because together they are more than the {MOST_NAMED} names that are kept"
            ));
        }
        for ((id, vlan), members) in listed.into_iter().zip(members) {
            rows.push(Vlan {
                id: Some(u64::from(id)),
                name: vlan.name,
                status: vlan.status.to_string(),
                interfaces: members
                    .iter()
                    .filter(|_| named)
                    .filter_map(|index| self.interfaces.name(*index))
                    .map(str::to_string)
                    .collect(),
            });
        }

        vlans.rows = has_a_list.then_some(rows);

        if too_long > 0 {
            vlans.of_ports.push(format!(
                "the agent lists ports with numbers above {MOST_PORTS} in {too_long} of its VLANs, which are more ports than are read, so those are left out"
            ));
        }
        let nowhere: BTreeSet<u32> = used
            .into_iter()
            .filter(|port| !tied.contains_key(port))
            .collect();
        if !nowhere.is_empty() {
            vlans.of_ports.push(format!(
                "bridge ports {} are in VLANs, and the agent ties them to no interface",
                some_of(&nowhere)
            ));
        }
        if !odd.is_empty() {
            vlans.of_rows.push(format!(
                "the agent has VLANs {}, and no VLAN has a number above {LAST_VLAN}, so they are left out",
                some_of(&odd)
            ));
        }
        Ok(Some(Arc::new(vlans)))
    }

    /// The VLANs by their numbers, and the numbers that are none of a VLAN.
    async fn listed_vlans(&mut self) -> Asked<(BTreeMap<u32, Listed>, BTreeSet<u32>)> {
        let mut listed: BTreeMap<u32, Listed> = BTreeMap::new();
        // What is configured, where a port that is down is still in its VLAN.
        for row in self
            .agent
            .table(
                [
                    oids::DOT1Q_VLAN_STATIC_NAME,
                    oids::DOT1Q_VLAN_STATIC_EGRESS_PORTS,
                    oids::DOT1Q_VLAN_STATIC_UNTAGGED_PORTS,
                    oids::DOT1Q_VLAN_STATIC_ROW_STATUS,
                ],
                MOST_VLANS,
            )
            .await?
        {
            let Some(id) = row.one() else { continue };
            listed.insert(
                id,
                Listed {
                    name: row.text(0).unwrap_or_default(),
                    status: match row.number(3) {
                        Some(1) => "active",
                        Some(2) => "not in service",
                        Some(3) => "not ready",
                        _ => "",
                    },
                    egress: octets(row.cells[1].as_ref()),
                    untagged: octets(row.cells[2].as_ref()),
                },
            );
        }
        // What is in effect. Agents that keep no lists of ports in the first
        // table have them here, and some have nothing but this one.
        let any_ports = listed
            .values()
            .any(|vlan| vlan.egress.iter().any(|octet| *octet != 0));
        if !any_ports {
            for row in self
                .agent
                .table(
                    [
                        oids::DOT1Q_VLAN_CURRENT_EGRESS_PORTS,
                        oids::DOT1Q_VLAN_CURRENT_UNTAGGED_PORTS,
                    ],
                    MOST_VLANS,
                )
                .await?
            {
                // The time of the last change, and the VLAN. An agent may
                // have a VLAN under several times, and says the same in each.
                let Some(id) = row.index.last() else { continue };
                let vlan = listed.entry(*id).or_insert_with(|| Listed {
                    status: "active",
                    ..Listed::default()
                });
                vlan.egress = octets(row.cells[0].as_ref());
                vlan.untagged = octets(row.cells[1].as_ref());
            }
        }
        let odd = listed
            .keys()
            .filter(|id| !(1..=LAST_VLAN).contains(*id))
            .copied()
            .collect();
        listed.retain(|id, _| (1..=LAST_VLAN).contains(id));
        Ok((listed, odd))
    }
}

/// From what is in each VLAN to what each interface carries, and the
/// interfaces in each VLAN, in the order of the VLANs.
fn turned_round(
    listed: &BTreeMap<u32, Listed>,
    written: Written,
    tied: &BTreeMap<u32, u32>,
    pvids: &BTreeMap<u32, u32>,
) -> Asked<(BTreeMap<u32, Carried>, Vec<Vec<u32>>)> {
    let mut carried: BTreeMap<u32, Carried> = pvids
        .iter()
        .map(|(index, vlan)| {
            let pvid = Some(*vlan);
            (
                *index,
                Carried {
                    pvid,
                    ..Carried::default()
                },
            )
        })
        .collect();
    let mut members = Vec::with_capacity(listed.len());
    let mut memberships = 0;
    for (id, vlan) in listed {
        let untagged = written.ports(&vlan.untagged);
        let egress = written.ports(&vlan.egress);
        let mut inside = Vec::new();
        for (port, index) in tied {
            let plain = untagged.has(*port);
            if plain || egress.has(*port) {
                carried.entry(*index).or_default().add(*id, !plain);
                inside.push(*index);
            }
        }
        memberships += inside.len();
        if memberships > MOST_MEMBERSHIPS {
            return Err(Trouble::Bad(format!(
                "the agent has its ports in VLANs more than {MOST_MEMBERSHIPS} times, so what they carry was not kept"
            )));
        }
        members.push(inside);
    }
    // Some agents (Cisco's small switches) have one PVID for every port,
    // whatever VLAN the port is in. A column like that is believed only if
    // the ports of the lists bear it out.
    let says_one_thing = pvids.values().collect::<BTreeSet<_>>().len() == 1;
    let borne_out =
        carried.values().any(|port| port.both_ways) && !carried.values().any(Carried::is_at_odds);
    if says_one_thing && !borne_out {
        for port in carried.values_mut() {
            port.pvid = None;
        }
    }
    Ok((carried, members))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_list_of_ports_is_read_the_way_it_was_written() {
        let eight: BTreeSet<u32> = (1..=8).collect();
        let sixteen: BTreeSet<u32> = (1..=16).collect();
        let junos = BTreeSet::from([3, 4, 490, 4_434, 4_443]);
        for (lists, known, expected) in [
            (
                vec![&[0xffu8, 0x00][..], &[0x00, 0x01]],
                &sixteen,
                Written::Bits,
            ),
            // Bits that look like the numbers 1 and 12, and are ports all the
            // same.
            (vec![b"1"], &eight, Written::Bits),
            (vec![b"12", b"01"], &sixteen, Written::Bits),
            (vec![b"3,4434,4443", b"3", b""], &junos, Written::Numbers),
            (vec![b"ff f8", b"0"], &sixteen, Written::Printed),
            // Nothing to go by, or nothing listed.
            (vec![b"3,4434,4443"], &BTreeSet::new(), Written::Bits),
            (vec![b""], &sixteen, Written::Bits),
        ] {
            assert_eq!(Written::of(&lists, known), expected, "{lists:?}");
        }
        let ports =
            |written: Written, list: &[u8]| -> Vec<u32> { written.ports(list).iter().collect() };
        assert_eq!(ports(Written::Bits, &[0x81, 0x00, 0x40]), [1, 8, 18]);
        assert_eq!(ports(Written::Numbers, b"0,4434,3"), [3, 4_434]);
        assert_eq!(ports(Written::Printed, b"81 0 40"), [1, 8, 18]);
        // An agent may send as many as it likes.
        assert_eq!(ports(Written::Bits, &vec![0xff; 60_000]).len(), MOST_PORTS);
        assert_eq!(ports(Written::Numbers, b"4294967295,0,16384"), [16_384]);
        // But what is not read of it is not passed over in silence.
        let long = |octet: u8| [vec![0xff; LONGEST_LIST], vec![0, octet]].concat();
        let printed = |octet: &str| format!("{}{octet}", "ff ".repeat(LONGEST_LIST));
        for (written, list, goes_on) in [
            (Written::Bits, long(1), true),
            (Written::Bits, long(0), false),
            (Written::Bits, vec![0xff], false),
            (Written::Numbers, b"3,16385".to_vec(), true),
            (Written::Numbers, b"99999999999999999999999".to_vec(), true),
            (Written::Numbers, b"16384,,0".to_vec(), false),
            (Written::Printed, printed("01").into_bytes(), true),
            (Written::Printed, printed("00").into_bytes(), false),
        ] {
            assert_eq!(written.goes_on(&list), goes_on, "{written:?}");
        }
    }

    /// Every VLAN there can be, with every port there can be in it and none
    /// of them one the switch has.
    #[test]
    fn a_hundred_million_ports_are_laid_over_each_other_and_not_counted_out() {
        let all = vec![0xff; LONGEST_LIST];
        let listed: BTreeMap<u32, Listed> = (1..=LAST_VLAN)
            .map(|vlan| {
                let (egress, untagged) = (all.clone(), all.clone());
                let listed = Listed {
                    egress,
                    untagged,
                    ..Listed::default()
                };
                (vlan, listed)
            })
            .collect();
        let lists: Vec<&[u8]> = listed
            .values()
            .flat_map(|vlan| [vlan.egress.as_slice(), vlan.untagged.as_slice()])
            .collect();
        let started = std::time::Instant::now();
        let written = Written::of(&lists, &(1..=24).collect());
        assert_eq!(written.used(&lists).len(), MOST_PORTS);
        let (carried, members) =
            turned_round(&listed, written, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        assert!(carried.is_empty() && members.iter().all(Vec::is_empty));
        // Half a second here without optimisation, and more than thirty when
        // every port was put into a set.
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
    }

    #[test]
    fn what_a_port_carries_says_what_it_is_for() {
        let carried = |pvid: Option<u32>, untagged: &[u32], tagged: &[u32]| {
            let mut carried = Carried {
                pvid,
                ..Carried::default()
            };
            for vlan in untagged {
                carried.add(*vlan, false);
            }
            for vlan in tagged {
                carried.add(*vlan, true);
            }
            (carried.mode(), carried.vlan())
        };
        for (pvid, untagged, tagged, expected) in [
            (Some(30), &[30][..], &[][..], ("access", Some(30))),
            (None, &[30], &[], ("access", Some(30))),
            (Some(1), &[1], &[20, 30], ("trunk", Some(1))),
            (Some(1), &[], &[20, 30], ("trunk", None)),
            (None, &[], &[20], ("trunk", None)),
            // A telephone and a computer, or a switch.
            (Some(30), &[30], &[40], ("", Some(30))),
            // Untagged in two, and one of them is meant for what comes in.
            (Some(30), &[1, 30], &[], ("", Some(30))),
            (None, &[1, 30], &[], ("", None)),
            (Some(30), &[1, 30], &[40, 50], ("trunk", Some(30))),
            // One VLAN out and another one in.
            (Some(1000), &[1], &[], ("", None)),
            (Some(1000), &[1], &[20, 30], ("trunk", None)),
            // Down, and in nobody's list.
            (Some(30), &[], &[], ("", Some(30))),
            (None, &[], &[], ("", None)),
        ] {
            assert_eq!(
                carried(pvid, untagged, tagged),
                expected,
                "PVID {pvid:?}, without a tag {untagged:?}, with one {tagged:?}"
            );
        }
    }
}
