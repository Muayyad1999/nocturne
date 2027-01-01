//! The ARP and IPv6 neighbour table.

use nocturne_drivers::model::ArpEntry;
use nocturne_snmp::oids;

use super::ask::Trouble;
use super::{Answer, Reader, text};

const MOST_NEIGHBOURS: usize = 65_536;

impl Reader {
    pub async fn arp(&mut self) -> Answer<Vec<ArpEntry>> {
        let mut entries = Vec::new();
        let mut unknown = 0;
        let (mut listed, mut unreadable) = (0, 0);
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
            let Some((index, ip)) =
                entry.and_then(|(index, address)| Some((index, text::last_ip(address)?)))
            else {
                unreadable += 1;
                continue;
            };
            any_v4 |= ip.is_ipv4();
            // Type 2 is an entry that has been invalidated, state 5 one that is
            // not valid and 7 a question nobody has answered yet.
            if row.number(1) == Some(2) || matches!(row.number(2), Some(5 | 7)) {
                continue;
            }
            unknown += self.neighbour(&mut entries, *index, ip, row.cells[0].as_ref());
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
                let ip = |address: &[u32]| text::ip(&text::octets(address)?);
                let entry = row.index.split_first();
                let Some((index, ip)) = entry
                    .filter(|(_, address)| address.len() == 4)
                    .and_then(|(index, address)| Some((index, ip(address)?)))
                else {
                    unreadable += 1;
                    continue;
                };
                if row.number(1) == Some(2) {
                    continue;
                }
                unknown += self.neighbour(&mut entries, *index, ip, row.cells[0].as_ref());
            }
        }
        if listed == 0 && !self.agent.has_any([oids::IP_FORWARDING]).await? {
            return Ok(None);
        }
        if unreadable > 0 && unreadable == listed {
            return Err(Trouble::Bad(format!(
                "the agent's table has {listed} entries, and no address can be read from any of them"
            )));
        }
        if unreadable > 0 {
            self.missing(format!(
                "{unreadable} of {listed} entries are left out, because no address can be read from them"
            ));
        }
        if unknown > 0 {
            self.missing(format!(
                "{unknown} entries name an interface the agent does not list, so theirs is left empty"
            ));
        }
        Ok(Some(entries))
    }

    /// Add one entry; 1 when its interface is not one the agent lists.
    fn neighbour(
        &self,
        entries: &mut Vec<ArpEntry>,
        index: u32,
        ip: std::net::IpAddr,
        mac: Option<&nocturne_snmp::Value>,
    ) -> usize {
        let Some(mac) = mac
            .and_then(text::mac_of)
            .filter(|mac| text::is_station(mac))
        else {
            return 0;
        };
        let interface = self.interfaces.name(index);
        entries.push(ArpEntry {
            ip: ip.to_string(),
            mac,
            interface: interface.unwrap_or_default().to_string(),
            // The MIBs do not say how old an entry is.
            age: String::new(),
        });
        usize::from(interface.is_none())
    }
}
