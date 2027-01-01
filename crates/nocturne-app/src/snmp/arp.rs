//! The ARP and IPv6 neighbour table.

use std::net::IpAddr;

use nocturne_drivers::model::ArpEntry;
use nocturne_snmp::{Value, oids};

use super::ask::Trouble;
use super::interfaces::Interfaces;
use super::{Answer, Reader, text};

const MOST_NEIGHBOURS: usize = 65_536;

impl Reader {
    pub async fn arp(&mut self) -> Answer<Vec<ArpEntry>> {
        let mut found = Found::default();
        let mut listed = 0;
        let mut any_v4 = false;
        // ipNetToPhysicalTable: ifIndex, the type of the address, the address.
        for row in self
            .agent
            .table(
                [
                    oids::IP_NET_TO_PHYSICAL_PHYS_ADDRESS,
                    oids::IP_NET_TO_PHYSICAL_TYPE,
                    oids::IP_NET_TO_PHYSICAL_STATE,
                ],
                MOST_NEIGHBOURS,
            )
            .await?
        {
            listed += 1;
            let entry = row.index.split_first();
            let at = entry.and_then(|(index, address)| Some((*index, text::last_ip(address)?)));
            any_v4 |= at.is_some_and(|(_, ip)| ip.is_ipv4());
            // Type 2 is an entry that has been invalidated, state 5 one that is
            // not valid and 7 a question nobody has answered yet.
            if row.number(1) == Some(2) || matches!(row.number(2), Some(5 | 7)) {
                continue;
            }
            found.add(at, row.cells[0].as_ref(), &self.interfaces);
        }
        // Agents that keep only IPv6 in the table above have the rest in the
        // one it was meant to replace.
        if !any_v4 {
            for row in self
                .agent
                .table(
                    [
                        oids::IP_NET_TO_MEDIA_PHYS_ADDRESS,
                        oids::IP_NET_TO_MEDIA_TYPE,
                    ],
                    MOST_NEIGHBOURS,
                )
                .await?
            {
                listed += 1;
                if row.number(1) == Some(2) {
                    continue;
                }
                // The address, or as in the table before this one (atTable)
                // the word that it is one and then the address.
                let ip = |address: &[u32]| match address.len() {
                    4 => text::ip(&text::octets(address)?),
                    _ => text::last_ip(address).filter(IpAddr::is_ipv4),
                };
                let entry = row.index.split_first();
                let at = entry.and_then(|(index, address)| Some((*index, ip(address)?)));
                found.add(at, row.cells[0].as_ref(), &self.interfaces);
            }
        }
        if listed == 0 && !self.agent.has_any([oids::IP_FORWARDING]).await? {
            return Ok(None);
        }
        if found.unreadable > 0 && found.entries.is_empty() {
            return Err(Trouble::Bad(format!(
                "the agent's table has {} neighbours in it, and the address of none of them can be read",
                found.unreadable
            )));
        }
        if found.unreadable > 0 {
            self.missing(format!(
                "{} left out, because no address can be read there",
                text::there_are(found.unreadable, "neighbour")
            ));
        }
        if found.unknown > 0 {
            self.missing(format!(
                "{} on an interface the agent does not list, which is left empty",
                text::there_are(found.unknown, "neighbour")
            ));
        }
        Ok(Some(found.entries))
    }
}

/// What the tables have, and how much of it cannot be used.
#[derive(Default)]
struct Found {
    entries: Vec<ArpEntry>,
    /// Entries on an interface the agent does not list.
    unknown: usize,
    /// Entries whose index is not an interface and an address.
    unreadable: usize,
}

impl Found {
    fn add(&mut self, at: Option<(u32, IpAddr)>, mac: Option<&Value>, interfaces: &Interfaces) {
        // A question nobody has answered, or a group: no neighbour, wherever
        // the row says it is.
        let Some(mac) = mac
            .and_then(text::mac_of)
            .filter(|mac| text::is_station(mac))
        else {
            return;
        };
        let Some((index, ip)) = at else {
            self.unreadable += 1;
            return;
        };
        let interface = interfaces.name(index);
        self.unknown += usize::from(interface.is_none());
        self.entries.push(ArpEntry {
            ip: ip.to_string(),
            mac,
            interface: interface.unwrap_or_default().to_string(),
            // The MIBs do not say how old an entry is.
            age: String::new(),
        });
    }
}
