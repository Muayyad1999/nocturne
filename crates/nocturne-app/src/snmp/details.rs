//! What an agent says of each interface: how it stands, what has passed
//! through it, which addresses and VLANs are on it.
//!
//! It takes half a dozen tables of as many MIBs, and few agents have all of
//! them. Without the first there is nothing to say; each of the others adds
//! to it, and one that could not be read takes its own part away and nothing
//! else, with a word about it.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_drivers::model::{Counters, Interface};
use nocturne_snmp::oids;

use super::ask::{Asked, Row, Trouble};
use super::interfaces::{MOST_INTERFACES, link_speed};
use super::{Answer, Reader, text};

/// The most rows of `ifStackTable`: one for each two interfaces of which one
/// is on top of the other.
const MOST_PAIRS: usize = 65_536;
/// `ieee8023adLag`: several ports that are one.
const AGGREGATE: u32 = 161;

/// The rows of a table that is indexed by ifIndex.
type ByIndex<const N: usize> = BTreeMap<u32, Row<N>>;

/// What has passed through the interfaces.
#[derive(Default)]
struct Traffic {
    octets: ByIndex<6>,
    packets: ByIndex<6>,
    /// The columns for agents without 64-bit counters.
    narrow: ByIndex<6>,
}

impl Traffic {
    fn of(&self, index: u32) -> Counters {
        let octets = |column| count(&self.octets, index, column);
        let narrow = |column| count(&self.narrow, index, column);
        // Every kind of packet, or it is not how many there were.
        let packets = |first: usize| {
            (first..first + 3)
                .map(|column| count(&self.packets, index, column))
                .try_fold(0u64, |sum, more| Some(sum.saturating_add(more?)))
        };
        let narrow_packets = |first: usize| Some(narrow(first)?.saturating_add(narrow(first + 1)?));
        Counters {
            in_octets: octets(0).or_else(|| narrow(0)),
            out_octets: octets(1).or_else(|| narrow(1)),
            in_errors: octets(2),
            out_errors: octets(3),
            in_discards: octets(4),
            out_discards: octets(5),
            in_packets: packets(0).or_else(|| narrow_packets(2)),
            out_packets: packets(3).or_else(|| narrow_packets(4)),
            ..Counters::default()
        }
    }
}

/// The interfaces below each aggregate.
type Members = BTreeMap<u32, BTreeSet<u32>>;

impl Reader {
    /// The device's interfaces.
    pub async fn details(&mut self) -> Answer<Vec<Interface>> {
        let states = by_index(
            self.agent
                .table(
                    [
                        oids::IF_ADMIN_STATUS,
                        oids::IF_OPER_STATUS,
                        oids::IF_MTU,
                        oids::IF_SPEED,
                        oids::IF_HIGH_SPEED,
                        oids::IF_ALIAS,
                    ],
                    MOST_INTERFACES,
                )
                .await?,
        );
        let traffic = self.traffic().await;
        let traffic = self.beside(traffic, "what has passed through them")?;
        let ethernet = self
            .agent
            .table(
                [oids::DOT3_STATS_DUPLEX_STATUS, oids::DOT3_STATS_FCS_ERRORS],
                MOST_INTERFACES,
            )
            .await
            .map(by_index);
        let ethernet = self.beside(ethernet, "their duplex and their checksum errors")?;
        let addresses = self.addresses().await;
        let addresses = self.beside(addresses, "their IP addresses")?;
        let vlans = self.vlans_on_interfaces().await;
        let unread = vlans.is_err();
        let vlans = self.beside(vlans, "their VLANs")?;
        if vlans.is_none() && !unread && self.is_a_switch().await? {
            self.missing(
                "the agent does not say which VLANs its ports are in: it does not serve Q-BRIDGE-MIB"
                    .into(),
            );
        }
        let members = self.members().await;
        let members = self.beside(members, "the members of aggregates")?;

        let mut rows = Vec::new();
        for (index, interface) in self.interfaces.iter() {
            let state = states.get(&index);
            let number = |column| state.and_then(|row| row.number(column));
            let oper_up = number(1).and_then(is_up);
            let half_or_full = ethernet
                .get(&index)
                .and_then(|row| row.number(0))
                // What a port without a link says is what it would like.
                .filter(|_| oper_up == Some(true));
            let carried = vlans.as_ref().and_then(|vlans| vlans.carried(index));
            let mut counters = traffic.of(index);
            counters.crc = count(&ethernet, index, 1);
            rows.push(Interface {
                name: interface.name.clone(),
                description: state.and_then(|row| row.text(5)).unwrap_or_default(),
                admin_up: number(0).and_then(|status| match status {
                    1 => Some(true),
                    2 => Some(false),
                    // testing
                    _ => None,
                }),
                oper_up,
                speed_bps: link_speed(count(&states, index, 4), count(&states, index, 3)),
                duplex: match half_or_full {
                    Some(2) => "half",
                    Some(3) => "full",
                    _ => "",
                }
                .to_string(),
                mtu: number(2).filter(|mtu| *mtu > 0).map(u64::from),
                mac: interface
                    .mac
                    .clone()
                    .filter(|mac| text::is_station(mac))
                    .unwrap_or_default(),
                ipv4: addresses.v4(index),
                ipv6: addresses.v6(index),
                mode: carried.map(|vlans| vlans.mode()).unwrap_or_default().into(),
                vlan: carried.and_then(|vlans| vlans.vlan()).map(u64::from),
                kind: interface.kind.map(kind_name).unwrap_or_default(),
                counters,
                parent: None,
                members: members.get(&index).map(|members| {
                    members
                        .iter()
                        .filter_map(|member| self.interfaces.name(*member))
                        .map(str::to_string)
                        .collect()
                }),
            });
        }
        Ok(Some(rows))
    }

    /// What a table of its own says of the interfaces, or a word about what
    /// the rows are without because it could not be read.
    fn beside<T: Default>(&mut self, read: Asked<T>, what: &str) -> Asked<T> {
        match read {
            Err(Trouble::Bad(reason)) => {
                self.missing(format!(
                    "the interfaces are here without {what}, which could not be read: {reason}"
                ));
                Ok(T::default())
            }
            read => read,
        }
    }

    /// Whether the agent has ports it calls those of a bridge.
    async fn is_a_switch(&mut self) -> Asked<bool> {
        match self.ports(None).await {
            Ok(ports) => Ok(!ports.base.is_empty()),
            Err(Trouble::Bad(_)) => Ok(false),
            Err(silent) => Err(silent),
        }
    }

    async fn traffic(&mut self) -> Asked<Traffic> {
        let octets = by_index(
            self.agent
                .table(
                    [
                        oids::IF_HC_IN_OCTETS,
                        oids::IF_HC_OUT_OCTETS,
                        oids::IF_IN_ERRORS,
                        oids::IF_OUT_ERRORS,
                        oids::IF_IN_DISCARDS,
                        oids::IF_OUT_DISCARDS,
                    ],
                    MOST_INTERFACES,
                )
                .await?,
        );
        let packets = by_index(
            self.agent
                .table(
                    [
                        oids::IF_HC_IN_UCAST_PKTS,
                        oids::IF_HC_IN_MULTICAST_PKTS,
                        oids::IF_HC_IN_BROADCAST_PKTS,
                        oids::IF_HC_OUT_UCAST_PKTS,
                        oids::IF_HC_OUT_MULTICAST_PKTS,
                        oids::IF_HC_OUT_BROADCAST_PKTS,
                    ],
                    MOST_INTERFACES,
                )
                .await?,
        );
        // An interface of 20 Mbit/s or less need not have the counters above
        // (RFC 2863), and an agent of the 1990s has none of them.
        let wide = |index| {
            count(&octets, index, 0).is_some()
                && count(&octets, index, 1).is_some()
                && (0..6).all(|column| count(&packets, index, column).is_some())
        };
        let narrow = if self.interfaces.iter().all(|(index, _)| wide(index)) {
            ByIndex::new()
        } else {
            by_index(
                self.agent
                    .table(
                        [
                            oids::IF_IN_OCTETS,
                            oids::IF_OUT_OCTETS,
                            oids::IF_IN_UCAST_PKTS,
                            oids::IF_IN_N_UCAST_PKTS,
                            oids::IF_OUT_UCAST_PKTS,
                            oids::IF_OUT_N_UCAST_PKTS,
                        ],
                        MOST_INTERFACES,
                    )
                    .await?,
            )
        };
        Ok(Traffic {
            octets,
            packets,
            narrow,
        })
    }

    /// The ports of each aggregate that says which they are.
    async fn members(&mut self) -> Asked<Members> {
        let mut members = Members::new();
        let is_aggregate = |reader: &Reader, index: u32| {
            reader
                .interfaces
                .get(index)
                .is_some_and(|interface| interface.kind == Some(AGGREGATE))
        };
        let any = |reader: &Reader| {
            reader
                .interfaces
                .iter()
                .any(|(index, _)| is_aggregate(reader, index))
        };
        if !any(self) {
            return Ok(members);
        }
        // Which aggregate a port has joined, which is 0 for one that has
        // none and the port itself for one that is alone.
        for row in self
            .agent
            .table([oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID], MOST_INTERFACES)
            .await?
        {
            if let (Some(port), Some(aggregate)) = (row.one(), row.number(0))
                && port != aggregate
                && is_aggregate(self, aggregate)
                && self.interfaces.get(port).is_some()
            {
                members.entry(aggregate).or_default().insert(port);
            }
        }
        // Which interface is on top of which: the index says both, and has a
        // 0 for the lower one where there is nothing below.
        for row in self
            .agent
            .table([oids::IF_STACK_STATUS], MOST_PAIRS)
            .await?
        {
            if let [higher, lower] = row.index[..]
                && is_aggregate(self, higher)
            {
                let below = members.entry(higher).or_default();
                if self.interfaces.get(lower).is_some() {
                    below.insert(lower);
                }
            }
        }
        Ok(members)
    }
}

fn by_index<const N: usize>(rows: Vec<Row<N>>) -> ByIndex<N> {
    rows.into_iter()
        .filter_map(|row| Some((row.one()?, row)))
        .collect()
}

fn count<const N: usize>(rows: &ByIndex<N>, index: u32, column: usize) -> Option<u64> {
    rows.get(&index)?.cells[column].as_ref()?.as_u64()
}

/// `ifOperStatus`. Neither "testing" nor "unknown" is an answer; "dormant",
/// "notPresent" and "lowerLayerDown" are.
fn is_up(status: u32) -> Option<bool> {
    match status {
        1 => Some(true),
        2 | 5..=7 => Some(false),
        _ => None,
    }
}

/// What `ifType` is called (IANAifType-MIB), for the numbers that agents of
/// network devices have been seen to use.
fn kind_name(kind: u32) -> String {
    match kind {
        1 => "other",
        6 => "ethernetCsmacd",
        7 => "iso88023Csmacd",
        15 => "fddi",
        18 => "ds1",
        22 => "propPointToPointSerial",
        23 => "ppp",
        24 => "softwareLoopback",
        28 => "slip",
        30 => "ds3",
        32 => "frameRelay",
        33 => "rs232",
        37 => "atm",
        39 => "sonet",
        49 => "aal5",
        53 => "propVirtual",
        54 => "propMultiplexor",
        56 => "fibreChannel",
        62 => "fastEther",
        69 => "fastEtherFX",
        71 => "ieee80211",
        94 => "adsl",
        97 => "vdsl",
        102 => "voiceFXS",
        108 => "pppMultilinkBundle",
        117 => "gigabitEthernet",
        127 => "docsCableMaclayer",
        128 => "docsCableDownstream",
        129 => "docsCableUpstream",
        131 => "tunnel",
        134 => "atmSubInterface",
        135 => "l2vlan",
        136 => "l3ipvlan",
        142 => "ipForward",
        150 => "mplsTunnel",
        160 => "usb",
        AGGREGATE => "ieee8023adLag",
        166 => "mpls",
        169 => "shdsl",
        188 => "radioMAC",
        195 => "opticalChannel",
        196 => "opticalTransport",
        209 => "bridge",
        230 => "adsl2",
        238 => "adsl2plus",
        243 => "wwanPP",
        244 => "wwanPP2",
        246 => "ifPwType",
        250 => "gpon",
        251 => "vdsl2",
        _ => return format!("ifType {kind}"),
    }
    .to_string()
}
