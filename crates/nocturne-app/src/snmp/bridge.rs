//! Which interface a bridge port is, and the MAC address table.
//!
//! The bridge MIBs number a switch's ports their own way, and one table
//! (`dot1dBasePortTable`) says which interface each number is. Agents get
//! that table wrong in every way there is: it is missing, it lists other
//! numbers than the address table uses, it counts from nought, it points
//! nowhere. An address on the wrong port is worse than one on no port —
//! somebody goes there and unplugs it — so a port is tied to an interface on
//! what the agent itself says, and otherwise it is said that it is not.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use nocturne_drivers::model::MacEntry;
use nocturne_drivers::profile::{SnmpMacDatabase, SnmpMacPerVlan, SnmpMacPort};
use nocturne_snmp::{Oid, Scope, oids};

use super::ask::{Asked, Row, Trouble};
use super::interfaces::{Interface, Interfaces};
use super::{Answer, Reader, session, text};

/// The most addresses one device may have learned: twice what the largest
/// campus core holds.
const MOST_ADDRESSES: usize = 65_536;
/// Every VLAN there can be, and room for agents that list some twice.
pub const MOST_VLANS: usize = 8_192;
pub const MOST_PORTS: usize = 16_384;
/// How long an agent is given to fill its address table, and how often: two
/// and a half times what it has been seen to take.
const TIME_TO_FILL: Duration = Duration::from_millis(500);
const TIMES_TO_FILL: usize = 3;
/// The highest VLAN number there is.
pub const LAST_VLAN: u32 = 4_094;

// ------------------------------------------------------------------ ports

/// What an agent says about which interface a bridge port is.
#[derive(Clone, Debug, Default)]
pub struct Ports {
    /// `dot1dBasePortIfIndex`: port → ifIndex.
    pub base: BTreeMap<u32, u32>,
    /// `lldpLocPortTable`: port → the interface whose name the agent
    /// announces for it. On a bridge an `LldpPortNumber` is a `dot1dBasePort`
    /// (LLDP-MIB), so an agent that leaves the first table unusable may still
    /// say it here.
    pub announced: BTreeMap<u32, u32>,
}

impl Ports {
    /// The interface of each of the ports in `used` that can be told.
    ///
    /// `used` matters: a table may be sound in itself and number other things
    /// than the ports asked about.
    pub fn tie(&self, used: &BTreeSet<u32>, interfaces: &Interfaces) -> BTreeMap<u32, u32> {
        let base = self.sound_base(interfaces);
        let lacking: Vec<u32> = used
            .iter()
            .filter(|port| !base.contains_key(port))
            .copied()
            .collect();
        if !lacking.is_empty() {
            if numbers_are_indexes(used, &base, interfaces) {
                return used
                    .iter()
                    .filter(|port| interfaces.get(**port).is_some())
                    .map(|port| (*port, *port))
                    .collect();
            }
            // Numbers the base table does not have and which are interfaces
            // all the same: as likely as not the ones it does have are
            // interfaces too, and then it sends them somewhere else.
            let differs = used
                .iter()
                .any(|port| base.get(port).is_some_and(|index| index != port));
            let interfaces_too = lacking.iter().all(|port| {
                interfaces.is_bridge(*port)
                    || interfaces.get(*port).is_some_and(Interface::may_be_a_port)
            });
            if differs && interfaces_too {
                return BTreeMap::new();
            }
        }
        // Announced names fill the gaps of the base table, unless the two
        // number their ports differently.
        let one_numbering = self
            .announced
            .iter()
            .all(|(port, index)| base.get(port).is_none_or(|known| known == index));
        let counted = counted_ports(&base, interfaces);
        used.iter()
            .filter_map(|port| {
                base.get(port)
                    .or_else(|| self.announced.get(port).filter(|_| one_numbering))
                    .or_else(|| counted.get(port))
                    .map(|index| (*port, *index))
            })
            .collect()
    }

    /// The base table as far as it can be true.
    pub fn sound_base(&self, interfaces: &Interfaces) -> BTreeMap<u32, u32> {
        // There is no port nought. Where the table has one and goes on from
        // there, it counts from nought what every other table counts from
        // one, and all of it is off by one (SONiC).
        let in_a_row = self
            .base
            .keys()
            .enumerate()
            .filter(|(at, port)| usize::try_from(**port) == Ok(*at))
            .count();
        if in_a_row * 2 > self.base.len() {
            return BTreeMap::new();
        }
        self.base
            .iter()
            .filter(|(port, index)| **port != 0 && interfaces.get(**index).is_some())
            .map(|(port, index)| (*port, *index))
            .collect()
    }
}

/// Whether the numbers in `used`, not all of which the base table has as
/// ports, are ifIndexes: some agents put the one where the MIB wants the
/// other.
///
/// It takes more than that interfaces of these numbers exist, because port 7
/// and ifIndex 7 may be two different sockets.
fn numbers_are_indexes(
    used: &BTreeSet<u32>,
    base: &BTreeMap<u32, u32>,
    interfaces: &Interfaces,
) -> bool {
    if !base.is_empty() {
        // Every one is an interface the base table names a port for, or the
        // bridge itself.
        let members: BTreeSet<u32> = base.values().copied().collect();
        return used
            .iter()
            .all(|number| members.contains(number) || interfaces.is_bridge(*number))
            && used.iter().any(|number| members.contains(number));
    }
    let ports: BTreeSet<u32> = interfaces
        .iter()
        .filter(|(_, interface)| interface.is_ethernet())
        .map(|(index, _)| index)
        .collect();
    // Higher than there are ports to count, or the number in the name.
    used.is_subset(&ports)
        && (used
            .last()
            .is_some_and(|highest| usize::try_from(*highest).is_ok_and(|n| n > ports.len()))
            || used.iter().all(|port| {
                interfaces
                    .name(*port)
                    .and_then(last_number)
                    .is_some_and(|number| number == *port)
            }))
}

/// Port → interface for an agent whose base table lists its ports by their
/// ifIndexes, while its address table counts them (TP-Link JetStream).
///
/// The base table then still says which interfaces are ports, and in which
/// order; if their names count from one in just that order, the first port is
/// the one that is called 1.
pub fn counted_ports(base: &BTreeMap<u32, u32>, interfaces: &Interfaces) -> BTreeMap<u32, u32> {
    let mut counted = BTreeMap::new();
    let mut family: Option<&str> = None;
    for (at, (port, index)) in base.iter().enumerate() {
        let Some(name) = interfaces.name(*index).filter(|_| port == index) else {
            return BTreeMap::new();
        };
        let Some((before, number)) = numbered(name) else {
            return BTreeMap::new();
        };
        if usize::try_from(number) != Ok(at + 1) || family.is_some_and(|family| family != before) {
            return BTreeMap::new();
        }
        family = Some(before);
        counted.insert(number, *index);
    }
    counted
}

/// The interface a row of `lldpLocPortTable` means: subtype, id, description.
fn announced_for(row: &Row<3>, interfaces: &Interfaces) -> Option<u32> {
    let id = row.cells[1].as_ref();
    let by_id = match row.number(0) {
        // macAddress, networkAddress
        Some(3) => id
            .and_then(text::mac_of)
            .and_then(|mac| interfaces.addressed(&mac)),
        Some(4) => None,
        _ => id
            .and_then(text::name)
            .and_then(|name| interfaces.labelled(&name)),
    };
    let by_description = row.cells[2]
        .as_ref()
        .and_then(text::name)
        .and_then(|name| interfaces.labelled(&name));
    match (by_id, by_description) {
        (Some(one), Some(other)) if one != other => None,
        (one, other) => one.or(other),
    }
}

/// A name up to its last number, and that number: `gigabitEthernet 1/0/` and
/// 24 of `gigabitEthernet 1/0/24 : copper`.
pub fn numbered(name: &str) -> Option<(&str, u32)> {
    let end = name.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = name[..end]
        .rfind(|c: char| !c.is_ascii_digit())
        .map_or(0, |at| {
            at + name[at..].chars().next().map_or(1, char::len_utf8)
        });
    Some((&name[..start], name[start..end].parse().ok()?))
}

/// The last number of a name: 24 of `GigabitEthernet1/0/24`.
pub fn last_number(name: &str) -> Option<u32> {
    numbered(name).map(|(_, number)| number)
}

// -------------------------------------------------------------- MAC table

/// One address as the agent lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Learned {
    vlan: Option<u32>,
    mac: String,
    port: u32,
    /// As `MacEntry::kind` words it.
    kind: &'static str,
}

/// The rows of an address table as they came, in this module's terms.
#[derive(Default)]
struct Addresses {
    learned: Vec<Learned>,
    /// How many rows there were, of whatever kind.
    listed: usize,
    /// Rows of stations with no port, and rows with no address in them.
    portless: usize,
    unreadable: usize,
}

impl Addresses {
    fn take(
        &mut self,
        mac: Option<String>,
        port: Option<u32>,
        status: Option<u32>,
        vlan: Option<u32>,
    ) {
        self.listed += 1;
        let Some(mac) = mac else {
            self.unreadable += 1;
            return;
        };
        let kind = match status {
            // learned
            Some(3) => "dynamic",
            // mgmt: somebody configured it
            Some(5) => "static",
            // An entry that is no longer one, and the switch's own addresses,
            // which are not behind any of its ports.
            Some(2 | 4) => return,
            Some(_) => "other",
            None => "",
        };
        // Nobody is plugged in under a group address.
        if !text::is_station(&mac) {
            return;
        }
        match port {
            // 0 is the MIB's "not learned".
            None | Some(0) => self.portless += 1,
            Some(port) => self.learned.push(Learned {
                vlan,
                mac,
                port,
                kind,
            }),
        }
    }
}

/// The address in an index, behind the number of a filtering database or not.
/// Some agents say that it is six octets long.
fn indexed_mac(arcs: &[u32]) -> Option<String> {
    let octets = match arcs {
        [6, octets @ ..] if octets.len() == 6 => octets,
        octets => octets,
    };
    text::octets(octets).and_then(|octets| text::mac(&octets))
}

/// Addresses on interfaces, and the ones nothing ties to one.
#[derive(Default)]
struct Placed {
    entries: Vec<MacEntry>,
    lost: Vec<Learned>,
}

impl Reader {
    pub async fn mac_table(&mut self) -> Answer<Vec<MacEntry>> {
        // Q-BRIDGE-MIB: one table with every VLAN's addresses.
        let tagged = self.tagged_addresses().await?;
        if tagged.learned.is_empty()
            && let Some(entries) = self.addresses_by_vlan().await?
        {
            return Ok(Some(entries));
        }
        // BRIDGE-MIB, which knows no VLANs: where the first table has nothing
        // to say, and where a look shows that it has more to say than that.
        let plain =
            if tagged.learned.is_empty() || self.has_more_plain_addresses(&tagged.learned).await? {
                self.plain_addresses().await?
            } else {
                Addresses::default()
            };
        let (listed, portless, unreadable) = (
            tagged.listed + plain.listed,
            tagged.portless + plain.portless,
            tagged.unreadable + plain.unreadable,
        );
        if listed == 0 {
            // Nothing learned, or nothing that learns?
            let bridge = self
                .agent
                .has_any([
                    oids::DOT1D_BASE_BRIDGE_ADDRESS,
                    oids::DOT1D_BASE_NUM_PORTS,
                    oids::DOT1Q_NUM_VLANS,
                ])
                .await?;
            return Ok(bridge.then(Vec::new));
        }
        let ports = self.ports(None).await?;
        let numbered_by = match self.spec.mac_port {
            SnmpMacPort::IfIndex if are_bridge_ports(&plain.learned, &tagged.learned, &ports) => {
                SnmpMacPort::BridgePort
            }
            as_it_says => as_it_says,
        };
        let mut placed = self.place(tagged.learned, &ports).await?;
        placed.join(match numbered_by {
            SnmpMacPort::BridgePort => self.place(plain.learned, &ports).await?,
            SnmpMacPort::IfIndex => self.put(plain.learned, Some),
        });
        if placed.entries.is_empty() {
            if !placed.lost.is_empty() {
                return Err(self.nowhere(&placed.lost));
            }
            if portless > 0 {
                return Err(Trouble::Bad(format!(
                    "the agent lists {portless} addresses and names a port for none of them"
                )));
            }
            if unreadable > 0 {
                return Err(Trouble::Bad(format!(
                    "the agent's address table has {unreadable} rows and no address in any of them"
                )));
            }
        }
        Ok(Some(self.settled(placed)))
    }

    /// The rows of `dot1qTpFdbTable`, all of them.
    ///
    /// Some agents (RouterOS) fill this table when they are asked about it,
    /// and forget it when nobody has asked for a quarter of a minute. Until
    /// it is full they answer all the same, with the addresses of one VLAN
    /// and then the end of the table. So they are given time first, and the
    /// table is read once it has begun with the same row twice.
    async fn filtering_rows(&mut self) -> Asked<Vec<Row<2>>> {
        let columns = [oids::DOT1Q_TP_FDB_PORT, oids::DOT1Q_TP_FDB_STATUS];
        let mut before = self.first_address().await?;
        if before == Some(None) {
            return Ok(Vec::new());
        }
        for _ in 0..TIMES_TO_FILL {
            tokio::time::sleep(TIME_TO_FILL).await;
            let now = self.first_address().await?;
            if now.is_some() && now == before {
                break;
            }
            before = now;
        }
        let mut rows = self.agent.table(columns, MOST_ADDRESSES).await?;
        for _ in 0..TIMES_TO_FILL {
            // An address in front of all that were read: it was learned just
            // now, or the table was not full yet.
            let first = self.first_address().await?.flatten();
            if first.is_none_or(|first| rows.first().is_some_and(|row| row.index <= first)) {
                break;
            }
            rows = self.agent.table(columns, MOST_ADDRESSES).await?;
        }
        Ok(rows)
    }

    /// Which row `dot1qTpFdbTable` begins with, if any. `None` when that
    /// cannot be told, as of a table that is in no order yet.
    async fn first_address(&mut self) -> Asked<Option<Option<Vec<u32>>>> {
        match self.agent.glance([oids::DOT1Q_TP_FDB_PORT]).await {
            Ok(rows) => Ok(Some(rows.into_iter().next().map(|row| row.index))),
            Err(silent @ Trouble::Silent(_)) => Err(silent),
            Err(Trouble::Bad(_)) => Ok(None),
        }
    }

    /// `dot1qTpFdbTable`: the addresses of every VLAN.
    async fn tagged_addresses(&mut self) -> Asked<Addresses> {
        let rows = self.filtering_rows().await?;
        let mut addresses = Addresses::default();
        if rows.is_empty() {
            return Ok(addresses);
        }
        let databases: BTreeSet<u32> = rows
            .iter()
            .filter_map(|row| row.index.first().copied())
            .collect();
        let vlans = self.vlans_of(&databases).await?;
        for row in &rows {
            let (vlan, mac) = match row.index.split_first() {
                Some((database, mac)) => (vlans.get(database).copied(), indexed_mac(mac)),
                None => (None, None),
            };
            addresses.take(mac, row.number(0), row.number(1), vlan);
        }
        Ok(addresses)
    }

    /// `dot1dTpFdbTable`: the addresses of a bridge that knows no VLANs.
    async fn plain_addresses(&mut self) -> Asked<Addresses> {
        let rows = self
            .agent
            .table(
                [oids::DOT1D_TP_FDB_PORT, oids::DOT1D_TP_FDB_STATUS],
                MOST_ADDRESSES,
            )
            .await?;
        // The index is the address, but some agents number their rows and
        // have it only in the column that repeats it.
        let mut repeated: BTreeMap<Vec<u32>, String> = BTreeMap::new();
        if rows.iter().any(|row| indexed_mac(&row.index).is_none()) {
            repeated = self
                .agent
                .table([oids::DOT1D_TP_FDB_ADDRESS], MOST_ADDRESSES)
                .await?
                .into_iter()
                .filter_map(|row| {
                    let mac = row.cells[0].as_ref().and_then(text::mac_of)?;
                    Some((row.index, mac))
                })
                .collect();
        }
        let mut addresses = Addresses::default();
        for row in &rows {
            let mac = indexed_mac(&row.index).or_else(|| repeated.get(&row.index).cloned());
            addresses.take(mac, row.number(0), row.number(1), None);
        }
        Ok(addresses)
    }

    /// Whether the older table has addresses the newer one does not: some
    /// agents (RouterOS) keep only part of what they know in the newer. The
    /// first page of it is enough to tell.
    async fn has_more_plain_addresses(&mut self, known: &[Learned]) -> Asked<bool> {
        let rows = self
            .agent
            .glance([oids::DOT1D_TP_FDB_PORT, oids::DOT1D_TP_FDB_STATUS])
            .await?;
        let mut plain = Addresses::default();
        for row in &rows {
            plain.take(indexed_mac(&row.index), row.number(0), row.number(1), None);
        }
        let known: BTreeSet<&str> = known.iter().map(|learned| learned.mac.as_str()).collect();
        Ok(plain.unreadable > 0
            || plain
                .learned
                .iter()
                .any(|learned| !known.contains(learned.mac.as_str())))
    }

    /// The address tables of an agent that keeps one per VLAN, and shows each
    /// to who asks in that VLAN's name. `None` when this agent has no list of
    /// VLANs to go by, so that it is not one of those.
    async fn addresses_by_vlan(&mut self) -> Answer<Vec<MacEntry>> {
        let Some(per_vlan) = self.spec.mac_per_vlan.clone() else {
            return Ok(None);
        };
        let vlans = self.vlans_kept_apart(&per_vlan).await?;
        if vlans.is_empty() {
            return Ok(None);
        }
        let mut placed = Placed::default();
        for vlan in vlans {
            let scope = Scope {
                community_suffix: per_vlan.community_suffix(vlan),
                context_name: per_vlan.context_name(vlan),
            };
            // The agent answers for the device as a whole, so one that says
            // nothing here does not know this community or context, rather
            // than not being there.
            let of_vlan = |trouble: Trouble| {
                Trouble::Bad(format!(
                    "this agent keeps one address table per VLAN, and the one of VLAN {vlan} could not be read: {trouble}"
                ))
            };
            let rows = self
                .agent
                .table_in(
                    Some(&scope),
                    [oids::DOT1D_TP_FDB_PORT, oids::DOT1D_TP_FDB_STATUS],
                    MOST_ADDRESSES,
                )
                .await
                .map_err(of_vlan)?;
            let mut addresses = Addresses::default();
            for row in &rows {
                addresses.take(
                    indexed_mac(&row.index),
                    row.number(0),
                    row.number(1),
                    Some(vlan),
                );
            }
            if addresses.learned.is_empty() {
                continue;
            }
            // Each of these tables numbers its ports with a base table of its
            // own, which lists the ports of this VLAN.
            let ports = self.ports(Some(&scope)).await.map_err(of_vlan)?;
            let found = self.place(addresses.learned, &ports).await?;
            placed.entries.extend(found.entries);
            placed.lost.extend(found.lost);
            if placed.entries.len() > MOST_ADDRESSES {
                return Err(Trouble::Bad(format!(
                    "there are more than the {MOST_ADDRESSES} addresses one read takes, so the table was not kept"
                )));
            }
        }
        if placed.entries.is_empty() && !placed.lost.is_empty() {
            return Err(self.nowhere(&placed.lost));
        }
        Ok(Some(self.settled(placed)))
    }

    /// The VLANs an agent keeps an address table for: the rows of its VLAN
    /// list that pass the profile's tests.
    async fn vlans_kept_apart(&mut self, per_vlan: &SnmpMacPerVlan) -> Asked<Vec<u32>> {
        let columns: Vec<Oid> = per_vlan
            .tests
            .iter()
            .map(|test| session::oid(&test.oid))
            .collect();
        let rows = self.agent.columns(&columns, MOST_VLANS).await?;
        let vlans: BTreeSet<u32> = rows
            .iter()
            .filter(|row| {
                row.cells.iter().zip(&per_vlan.tests).all(|(cell, test)| {
                    cell.as_ref()
                        .and_then(text::plain)
                        .is_some_and(|text| test.holds(&text))
                })
            })
            .filter_map(|row| row.index.last().copied())
            .filter(|vlan| (1..=LAST_VLAN).contains(vlan))
            .collect();
        Ok(vlans.into_iter().collect())
    }

    /// The VLAN of each filtering database, where it can be told.
    ///
    /// A database number is the agent's own affair. Often it is the VLAN's,
    /// and then again VLAN 30 is database 3, or all VLANs share one. The
    /// table that says so is `dot1qVlanCurrentTable`; where an agent leaves it
    /// out, and the profile does not say it either, the numbers are taken for
    /// VLANs only if they turn out to be ones the device has. No VLAN is an
    /// answer; a wrong one is not.
    async fn vlans_of(&mut self, databases: &BTreeSet<u32>) -> Asked<BTreeMap<u32, u32>> {
        let rows = self
            .agent
            .table([oids::DOT1Q_VLAN_FDB_ID], MOST_VLANS)
            .await?;
        if !rows.is_empty() {
            let mut sharing: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
            for row in &rows {
                if let (Some(database), Some(vlan)) = (row.number(0), row.index.last()) {
                    sharing.entry(database).or_default().insert(*vlan);
                }
            }
            // Several VLANs learning into one database: the entry does not
            // say which of them it was.
            return Ok(sharing
                .into_iter()
                .filter_map(|(database, vlans)| match vlans.len() {
                    1 => vlans.into_iter().next().map(|vlan| (database, vlan)),
                    _ => None,
                })
                .filter(|(_, vlan)| (1..=LAST_VLAN).contains(vlan))
                .collect());
        }
        if self.spec.mac_database == Some(SnmpMacDatabase::Vlan) {
            let vlans = databases.range(1..=LAST_VLAN);
            return Ok(vlans.map(|vlan| (*vlan, *vlan)).collect());
        }
        let mut known: BTreeSet<u32> = self
            .agent
            .table([oids::DOT1Q_VLAN_STATIC_ROW_STATUS], MOST_VLANS)
            .await?
            .iter()
            .filter_map(Row::one)
            .collect();
        known.extend(
            self.agent
                .table([oids::DOT1Q_PVID], MOST_PORTS)
                .await?
                .iter()
                .filter_map(|row| row.number(0)),
        );
        known.retain(|vlan| (1..=LAST_VLAN).contains(vlan));
        Ok(numbered_by_vlan(databases, &known)
            .into_iter()
            .map(|vlan| (vlan, vlan))
            .collect())
    }

    /// What the agent says of its bridge ports, in one of its views. Four
    /// kinds go by it, and the plain view is asked for it once.
    pub async fn ports(&mut self, scope: Option<&Scope>) -> Asked<Ports> {
        if scope.is_some() {
            return self.read_ports(scope).await;
        }
        if let Some(read) = &self.ports {
            return read.clone();
        }
        let read = self.read_ports(None).await;
        self.ports = Some(read.clone());
        read
    }

    async fn read_ports(&mut self, scope: Option<&Scope>) -> Asked<Ports> {
        let base = self
            .agent
            .table_in(scope, [oids::DOT1D_BASE_PORT_IF_INDEX], MOST_PORTS)
            .await?
            .iter()
            .filter_map(|row| Some((row.one()?, row.number(0)?)))
            .collect();
        Ok(Ports {
            base,
            announced: BTreeMap::new(),
        })
    }

    /// The interface each LLDP port number is announced for: the one whose
    /// name, description or address the agent gives for it.
    pub async fn announced_ports(&mut self) -> Asked<BTreeMap<u32, u32>> {
        if let Some(announced) = &self.announced {
            return Ok(announced.clone());
        }
        let rows = self
            .agent
            .table(
                [
                    oids::LLDP_LOC_PORT_ID_SUBTYPE,
                    oids::LLDP_LOC_PORT_ID,
                    oids::LLDP_LOC_PORT_DESC,
                ],
                MOST_PORTS,
            )
            .await;
        let rows = match rows {
            Ok(rows) => rows,
            Err(silent @ Trouble::Silent(_)) => return Err(silent),
            // Half a table is no evidence, and what wanted it does without.
            Err(Trouble::Bad(_)) => Vec::new(),
        };
        let mut announced = BTreeMap::new();
        for row in &rows {
            if let Some(port) = row.one()
                && let Some(index) = announced_for(row, &self.interfaces)
            {
                announced.insert(port, index);
            }
        }
        // One interface under two numbers: at least one of them is wrong.
        let mut bearers: BTreeMap<u32, usize> = BTreeMap::new();
        for index in announced.values() {
            *bearers.entry(*index).or_default() += 1;
        }
        announced.retain(|_, index| bearers[index] == 1);
        self.announced = Some(announced.clone());
        Ok(announced)
    }

    /// Tie `used` to interfaces, asking the agent for more to go by if its
    /// base table does not do for all of them.
    pub async fn tie(&mut self, ports: &Ports, used: &BTreeSet<u32>) -> Asked<BTreeMap<u32, u32>> {
        let base = ports.sound_base(&self.interfaces);
        if used.iter().all(|port| base.contains_key(port)) {
            return Ok(ports.tie(used, &self.interfaces));
        }
        let ports = Ports {
            base: ports.base.clone(),
            announced: self.announced_ports().await?,
        };
        Ok(ports.tie(used, &self.interfaces))
    }

    /// Put addresses on the interfaces their bridge ports are.
    async fn place(&mut self, addresses: Vec<Learned>, ports: &Ports) -> Asked<Placed> {
        if addresses.is_empty() {
            return Ok(Placed::default());
        }
        let used: BTreeSet<u32> = addresses.iter().map(|learned| learned.port).collect();
        let tied = self.tie(ports, &used).await?;
        Ok(self.put(addresses, |port| tied.get(&port).copied()))
    }

    /// `index` gives the ifIndex of a port, where it can be told.
    fn put(&self, addresses: Vec<Learned>, index: impl Fn(u32) -> Option<u32>) -> Placed {
        let mut placed = Placed::default();
        for learned in addresses {
            let index = index(learned.port);
            if index.is_some_and(|index| self.interfaces.is_bridge(index)) {
                // On the bridge itself: an address of its own.
                continue;
            }
            match index.and_then(|index| self.interfaces.name(index)) {
                Some(interface) => placed.entries.push(MacEntry {
                    vlan: learned.vlan.map(u64::from),
                    mac: learned.mac,
                    interface: interface.to_string(),
                    kind: learned.kind.to_string(),
                    bridge: None,
                }),
                None => placed.lost.push(learned),
            }
        }
        placed
    }

    /// What is said when no address could be put anywhere.
    fn nowhere(&self, lost: &[Learned]) -> Trouble {
        Trouble::Bad(format!(
            "the agent has {} addresses on bridge ports {} and does not say which interfaces those are",
            lost.len(),
            some_of(&ports_of(lost))
        ))
    }

    /// The rows in a steady order, with a word about the ones left out.
    fn settled(&mut self, placed: Placed) -> Vec<MacEntry> {
        if !placed.lost.is_empty() {
            self.missing(format!(
                "{} on a bridge port the agent ties to no interface: {}",
                text::there_are(placed.lost.len(), "address"),
                some_of(&ports_of(&placed.lost))
            ));
        }
        let mut entries = placed.entries;
        entries.sort_by(|a, b| {
            (a.vlan, &a.mac, &a.interface, &a.kind).cmp(&(b.vlan, &b.mac, &b.interface, &b.kind))
        });
        // One address in several VLANs that are not known is several rows that
        // say the same, and a port is judged by how many addresses it has.
        entries.dedup();
        entries
    }
}

impl Placed {
    /// Add what the older table has: the addresses the newer one lacks, and an
    /// interface for the ones it could not be found for.
    fn join(&mut self, plain: Placed) {
        let known: BTreeSet<String> = self.entries.iter().map(|entry| entry.mac.clone()).collect();
        // The VLAN of each address that was not found an interface for; more
        // than one, and the older table does not say which it speaks of.
        let mut vlans: BTreeMap<String, Option<u32>> = BTreeMap::new();
        for learned in &self.lost {
            vlans
                .entry(learned.mac.clone())
                .and_modify(|vlan| *vlan = None)
                .or_insert(learned.vlan);
        }
        let mut found: BTreeSet<String> = BTreeSet::new();
        for mut entry in plain.entries {
            if known.contains(&entry.mac) {
                continue;
            }
            entry.vlan = vlans.get(&entry.mac).copied().flatten().map(u64::from);
            found.insert(entry.mac.clone());
            self.entries.push(entry);
        }
        self.lost.retain(|learned| !found.contains(&learned.mac));
        self.lost.extend(plain.lost.into_iter().filter(|learned| {
            !known.contains(&learned.mac)
                && !found.contains(&learned.mac)
                && !vlans.contains_key(&learned.mac)
        }));
    }
}

fn ports_of(addresses: &[Learned]) -> BTreeSet<u32> {
    addresses.iter().map(|learned| learned.port).collect()
}

/// Whether the older table has bridge ports in it although the profile says
/// that it has ifIndexes. RouterOS has had both, from one version or model to
/// the next: published recordings have the one, and 6.49.17 and 7.16.2 on a
/// virtual machine the other.
///
/// Going by the numbers that mean something in one of the two ways only, and
/// by the addresses which the newer table has on its bridge ports too.
fn are_bridge_ports(plain: &[Learned], tagged: &[Learned], ports: &Ports) -> bool {
    let members: BTreeSet<u32> = ports.base.values().copied().collect();
    let known: BTreeMap<&str, u32> = tagged
        .iter()
        .filter_map(|learned| Some((learned.mac.as_str(), *ports.base.get(&learned.port)?)))
        .collect();
    let (mut port, mut index) = (0, 0);
    for learned in plain {
        let number = learned.port;
        let of_port = ports.base.get(&number).copied();
        let (as_port, as_index) = match known.get(learned.mac.as_str()) {
            Some(there) => (of_port == Some(*there), number == *there),
            None => (of_port.is_some(), members.contains(&number)),
        };
        port += usize::from(as_port && !as_index);
        index += usize::from(as_index && !as_port);
    }
    port > index
}

/// Which of the database numbers are VLAN numbers, going by the VLANs the
/// device is known to have.
///
/// The other way to number databases is to count them, one for each VLAN, and
/// then none goes higher than there are VLANs. Where the numbers may have
/// come about that way too, only those are believed that are the same VLAN
/// either way: of VLANs 1, 2, 4 and 5, database 2 is VLAN 2's and database 4
/// is VLAN 4's or VLAN 5's.
fn numbered_by_vlan(databases: &BTreeSet<u32>, known: &BTreeSet<u32>) -> BTreeSet<u32> {
    let shared: BTreeSet<u32> = databases.intersection(known).copied().collect();
    // One database that has the number of one VLAN of several is as likely to
    // be the one they all share.
    let only = databases.len() == 1 && databases == known;
    let several = shared.len() >= 2 && shared.len() * 2 > databases.len();
    if !(only || several) {
        return BTreeSet::new();
    }
    let counted = |number: &u32| usize::try_from(*number).is_ok_and(|n| n <= known.len());
    if !databases.iter().all(counted) {
        return shared;
    }
    known
        .iter()
        .zip(1u32..)
        .filter(|(vlan, count)| *vlan == count && shared.contains(vlan))
        .map(|(vlan, _)| *vlan)
        .collect()
}

/// A few numbers of a list, for a message.
pub fn some_of(numbers: &BTreeSet<u32>) -> String {
    let shown: Vec<String> = numbers.iter().take(5).map(u32::to_string).collect();
    match numbers.len().saturating_sub(shown.len()) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}
