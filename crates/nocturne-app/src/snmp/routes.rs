//! The routing table (IP-FORWARD-MIB, and RFC1213-MIB's before it).
//!
//! Three tables for the same thing, each meant to replace the one before it.
//! The newest knows IPv6, and some agents keep nothing but IPv6 in it; many
//! have only the oldest. What they have in common is that they are as long as
//! the routing table is: how long that will be is asked first, and a router
//! that carries the Internet is not asked for it a page at a time.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};

use nocturne_drivers::model::Route;
use nocturne_snmp::oids;

use super::addresses::{length_of, mask};
use super::ask::{Row, Trouble};
use super::{Answer, Reader, text};

/// The most routes one read takes. A campus has hundreds, and somebody who
/// looks at the table of a border router does so on the router.
const MOST_ROUTES: usize = 10_000;

/// One row, whichever table it is from.
struct Listed {
    to: IpAddr,
    length: u8,
    /// `None` where the agent names none, or has a row of noughts for it.
    next_hop: Option<IpAddr>,
    /// ifIndex, `inetCidrRouteType`, `inetCidrRouteProto` and the first
    /// metric: the numbers mean the same in all three tables.
    index: Option<u32>,
    kind: Option<u32>,
    learned: Option<u32>,
    metric: Option<u32>,
}

/// The rows by what tells two routes apart, which is an order as well: some
/// agents give theirs in none.
#[derive(Default)]
struct Table {
    routes: BTreeMap<(IpAddr, u8, String, String), Route>,
    listed: usize,
    unreadable: usize,
    elsewhere: usize,
    any_v4: bool,
}

impl Reader {
    /// The routes of the device's own table. What a VRF has beside it is not
    /// in these MIBs.
    pub async fn routes(&mut self) -> Answer<Vec<Route>> {
        let counted = self
            .agent
            .get([oids::INET_CIDR_ROUTE_NUMBER, oids::IP_CIDR_ROUTE_NUMBER])
            .await?
            .iter()
            .flatten()
            .filter_map(nocturne_snmp::Value::as_u64)
            .max();
        if let Some(count) = counted.filter(|count| *count > MOST_ROUTES as u64) {
            return Err(Trouble::Bad(format!(
                "the device has {count} routes, more than the {MOST_ROUTES} one read takes, so it was not asked for them"
            )));
        }

        let mut table = Table::default();
        for row in self
            .agent
            .table(
                [
                    oids::INET_CIDR_ROUTE_IF_INDEX,
                    oids::INET_CIDR_ROUTE_TYPE,
                    oids::INET_CIDR_ROUTE_PROTO,
                    oids::INET_CIDR_ROUTE_METRIC1,
                ],
                MOST_ROUTES,
            )
            .await?
        {
            self.route(&mut table, newest(&row));
        }
        if !table.any_v4 {
            for row in self
                .agent
                .table(
                    [
                        oids::IP_CIDR_ROUTE_IF_INDEX,
                        oids::IP_CIDR_ROUTE_TYPE,
                        oids::IP_CIDR_ROUTE_PROTO,
                        oids::IP_CIDR_ROUTE_METRIC1,
                    ],
                    MOST_ROUTES,
                )
                .await?
            {
                self.route(&mut table, newer(&row));
            }
        }
        if !table.any_v4 {
            for row in self
                .agent
                .table(
                    [
                        oids::IP_ROUTE_IF_INDEX,
                        oids::IP_ROUTE_TYPE,
                        oids::IP_ROUTE_PROTO,
                        oids::IP_ROUTE_METRIC1,
                        oids::IP_ROUTE_NEXT_HOP,
                        oids::IP_ROUTE_MASK,
                    ],
                    MOST_ROUTES,
                )
                .await?
            {
                // invalid(2): a route that is no longer there.
                if row.number(1) == Some(2) {
                    table.listed += 1;
                    table.any_v4 = true;
                    continue;
                }
                self.route(&mut table, oldest(&row));
            }
        }

        if table.listed == 0 {
            return Ok(match counted {
                Some(0) => Some(Vec::new()),
                Some(count) => {
                    self.missing(format!(
                        "the agent says the device has {count} routes and lists none of them"
                    ));
                    None
                }
                None => None,
            });
        }
        if table.unreadable == table.listed {
            return Err(Trouble::Bad(format!(
                "the agent lists {} routes and says of none where it leads in a way that can be read",
                table.listed
            )));
        }
        if table.unreadable > 0 {
            self.missing(format!(
                "{} left out of {}, because where it leads cannot be read",
                text::there_are(table.unreadable, "route"),
                table.listed
            ));
        }
        if table.elsewhere > 0 {
            self.missing(format!(
                "{} over an interface the agent does not list, which is left empty",
                text::there_are(table.elsewhere, "route")
            ));
        }
        Ok(Some(table.routes.into_values().collect()))
    }

    fn route(&self, table: &mut Table, listed: Option<Listed>) {
        table.listed += 1;
        let Some(listed) = listed else {
            table.unreadable += 1;
            return;
        };
        table.any_v4 |= listed.to.is_ipv4();
        if !leads_somewhere(listed.to, listed.length) {
            return;
        }
        let interface = match listed.index {
            // A route that is looked up by its next hop has none of its own.
            None | Some(0) => String::new(),
            Some(index) => match self.interfaces.name(index) {
                Some(name) => name.to_string(),
                None => {
                    table.elsewhere += 1;
                    String::new()
                }
            },
        };
        // local(3) by local(2) is a network the device is on. Some agents
        // (Huawei's) put its own address there as the next hop. One that
        // leads out of an interface because somebody configured it so, or a
        // routing protocol did, keeps the word for that.
        let learned = listed.learned.map(protocol).unwrap_or_default();
        let connected = listed.kind == Some(3)
            && (listed.learned == Some(2) || (learned.is_empty() && listed.next_hop.is_none()));
        let next_hop = listed
            .next_hop
            .filter(|_| !connected)
            .map(|next_hop| next_hop.to_string())
            .unwrap_or_default();
        let protocol = if connected { "connected" } else { learned };
        table.routes.insert(
            (
                listed.to,
                listed.length,
                next_hop.clone(),
                interface.clone(),
            ),
            Route {
                prefix: format!("{}/{}", listed.to, listed.length),
                protocol: protocol.to_string(),
                next_hop,
                interface,
                // The MIBs have no word for the administrative distance.
                distance: None,
                metric: listed.metric.map(u64::from),
                vrf: String::new(),
                active: None,
            },
        );
    }
}

/// `inetCidrRouteTable`: the destination, the length of its prefix, a policy
/// as an object identifier, which has its own length in front, and the next
/// hop.
fn newest(row: &Row<4>) -> Option<Listed> {
    let (to, rest) = text::indexed_ip(&row.index)?;
    let (length, rest) = rest.split_first()?;
    let (policy, rest) = rest.split_first()?;
    let rest = rest.get(usize::try_from(*policy).ok()?..)?;
    let next_hop = match rest {
        // unknown(0), of no octets.
        [0, 0] => None,
        rest => Some(text::last_ip(rest)?),
    };
    listed(to, u8::try_from(*length).ok()?, next_hop, row)
}

/// `ipCidrRouteTable`: the destination, its mask, the type of service and the
/// next hop.
fn newer(row: &Row<4>) -> Option<Listed> {
    let octets: [u32; 13] = row.index.as_slice().try_into().ok()?;
    let address = |at: usize| text::ip(&text::octets(octets.get(at..at + 4)?)?);
    let IpAddr::V4(mask) = address(4)? else {
        return None;
    };
    listed(address(0)?, prefix_length(mask)?, address(9), row)
}

/// `ipRouteTable`: the destination is the index, and there can be no second
/// route to it.
fn oldest(row: &Row<6>) -> Option<Listed> {
    let to = text::ip(&text::octets(&row.index)?).filter(IpAddr::is_ipv4)?;
    let length = prefix_length(row.cells[5].as_ref().and_then(mask)?)?;
    let next_hop = row.cells[4].as_ref().and_then(mask).map(IpAddr::V4);
    listed(to, length, next_hop, row)
}

fn listed<const N: usize>(
    to: IpAddr,
    length: u8,
    next_hop: Option<IpAddr>,
    row: &Row<N>,
) -> Option<Listed> {
    let longest = if to.is_ipv4() { 32 } else { 128 };
    (length <= longest).then(|| Listed {
        to,
        length,
        next_hop: next_hop.filter(|next_hop| !next_hop.is_unspecified()),
        index: row.number(0),
        kind: row.number(1),
        learned: row.number(2),
        metric: row.number(3),
    })
}

/// A mask as a length. The one of a default route has none of its bits set.
fn prefix_length(mask: Ipv4Addr) -> Option<u8> {
    if mask.is_unspecified() {
        Some(0)
    } else {
        length_of(mask)
    }
}

/// Whether a route is to somewhere else than the device itself and whoever
/// is on the same cable, which every device has a dozen of.
fn leads_somewhere(to: IpAddr, length: u8) -> bool {
    let everybodys = match to {
        IpAddr::V4(to) => to.is_broadcast(),
        IpAddr::V6(to) => to.is_unicast_link_local() || (to.is_unspecified() && length == 128),
    };
    !(everybodys || to.is_loopback() || to.is_multicast())
}

/// `inetCidrRouteProto` (IANAipRouteProtocol) in the words the command lines
/// of devices are read into. `local` beside a next hop is what net-snmp says
/// of every route its kernel has, and is no answer.
fn protocol(learned: u32) -> &'static str {
    match learned {
        3 => "static",
        4 => "icmp",
        8 => "rip",
        9 => "isis",
        10 => "es-is",
        11 => "igrp",
        13 => "ospf",
        14 => "bgp",
        16 => "eigrp",
        17 => "dvmrp",
        18 => "rpl",
        19 => "dhcp",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn row<const N: usize>(index: &[u32], cells: [Option<nocturne_snmp::Value>; N]) -> Row<N> {
        Row {
            index: index.to_vec(),
            cells,
        }
    }

    fn read(listed: Option<Listed>) -> Option<(String, Option<String>)> {
        listed.map(|listed| {
            (
                format!("{}/{}", listed.to, listed.length),
                listed.next_hop.map(|next_hop| next_hop.to_string()),
            )
        })
    }

    fn some(to: &str, next_hop: Option<&str>) -> Option<(String, Option<String>)> {
        Some((to.to_string(), next_hop.map(str::to_string)))
    }

    #[test]
    fn a_policy_between_the_destination_and_the_next_hop_may_be_any_length() {
        let index = |policy: &[u32], next_hop: &[u32]| {
            let index = [&[1, 4, 10, 9, 0, 0, 24][..], policy, next_hop].concat();
            read(newest(&row(&index, [const { None }; 4])))
        };
        let via = [1, 4, 10, 0, 0, 1];
        for policy in [&[2, 0, 0][..], &[1, 0], &[3, 0, 0, 6], &[0]] {
            assert_eq!(index(policy, &via), some("10.9.0.0/24", Some("10.0.0.1")));
        }
        assert_eq!(
            index(&[2, 0, 0], &[1, 4, 0, 0, 0, 0]),
            some("10.9.0.0/24", None)
        );
        assert_eq!(index(&[2, 0, 0], &[0, 0]), some("10.9.0.0/24", None));
        // A policy longer than what is left, and a next hop cut off.
        assert_eq!(index(&[u32::MAX, 0], &via), None);
        assert_eq!(index(&[2, 0, 0], &via[..4]), None);
        let too_long = [&[1, 4, 10, 9, 0, 0, 33, 0][..], &via].concat();
        assert_eq!(read(newest(&row(&too_long, [const { None }; 4]))), None);
    }

    #[test]
    fn a_mask_of_noughts_is_a_default_route_and_one_with_a_hole_is_nothing() {
        let index = |mask: [u32; 4]| {
            let index = [&[0, 0, 0, 0][..], &mask, &[0, 10, 0, 0, 1]].concat();
            read(newer(&row(&index, [const { None }; 4])))
        };
        assert_eq!(index([0; 4]), some("0.0.0.0/0", Some("10.0.0.1")));
        assert_eq!(index([0, 255, 255, 255]), None);
    }
}
