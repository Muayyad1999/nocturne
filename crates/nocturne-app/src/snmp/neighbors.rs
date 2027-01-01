//! Who announces itself on which port: LLDP-MIB, with what LLDP-EXT-MED-MIB
//! adds about an endpoint, and CISCO-CDP-MIB.
//!
//! Everything in these tables was written by the device at the other end of
//! the cable, which may be a visitor's laptop. It is text to show and to
//! compare, and nothing else.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

use nocturne_drivers::model::Neighbor;
use nocturne_snmp::{Value, oids};

use super::ask::{Asked, Row, Trouble};
use super::bridge::counted_ports;
use super::{Answer, Reader, session, text};

/// Several per port of the largest chassis.
const MOST_NEIGHBOURS: usize = 16_384;
const MOST_PORTS: usize = 16_384;

/// What one protocol has to say.
enum Heard {
    /// The agent does not serve its tables.
    Absent,
    /// It does, and the device is not listening: an empty table then says
    /// nothing about what is plugged in.
    Off,
    From(Vec<Neighbor>),
}

/// Which neighbour a row of an LLDP table is about: the local port, unless
/// the agent does not say, and the agent's number for the neighbour. The time
/// that comes first in the index is left out, because agents do not give one
/// neighbour the same time in every table (FortiSwitch).
type Remote = (Option<u32>, u32);

/// `lldpRemTimeMark`, `lldpRemLocalPortNum` and `lldpRemIndex`, with what
/// follows them. `arcs` is how many of the three this agent gives: TP-Link's
/// leave out the time, RouterOS may leave out the port too.
fn remote(index: &[u32], arcs: usize) -> Option<(Remote, &[u32])> {
    if index.len() < arcs {
        return None;
    }
    let (own, rest) = index.split_at(arcs);
    let remote = match own {
        [_, port, number] | [port, number] => (Some(*port).filter(|port| *port != 0), *number),
        [number] => (None, *number),
        _ => return None,
    };
    Some((remote, rest))
}

impl Reader {
    pub async fn neighbors(&mut self) -> Answer<Vec<Neighbor>> {
        let lldp = self.lldp().await?;
        let cdp = self.cdp().await?;
        let (mut found, off) = match (lldp, cdp) {
            (Heard::From(lldp), Heard::From(cdp)) => ([lldp, cdp].concat(), false),
            (Heard::From(found), _) | (_, Heard::From(found)) => (found, false),
            (Heard::Absent, Heard::Absent) => return Ok(None),
            _ => (Vec::new(), true),
        };
        if off {
            self.missing(
                "the device is not listening for neighbours: LLDP is off on all of its ports, and so is CDP if it has it".into(),
            );
            return Ok(None);
        }
        found.sort_by(|a, b| {
            let key = |row: &Neighbor| {
                (
                    nocturne_drivers::ifname::sort_key(&row.local_interface),
                    row.device.clone(),
                    row.protocol.clone(),
                    row.remote_interface.clone(),
                )
            };
            key(a).cmp(&key(b))
        });
        // An agent may list a neighbour once for each time it changed.
        found.dedup();
        Ok(Some(found))
    }

    async fn lldp(&mut self) -> Asked<Heard> {
        let rows = self
            .agent
            .table(
                [
                    oids::LLDP_REM_CHASSIS_ID_SUBTYPE,
                    oids::LLDP_REM_CHASSIS_ID,
                    oids::LLDP_REM_PORT_ID_SUBTYPE,
                    oids::LLDP_REM_PORT_ID,
                    oids::LLDP_REM_PORT_DESC,
                    oids::LLDP_REM_SYS_NAME,
                    oids::LLDP_REM_SYS_DESC,
                    oids::LLDP_REM_SYS_CAP_ENABLED,
                ],
                MOST_NEIGHBOURS,
            )
            .await?;
        if rows.is_empty() {
            return self.lldp_hears_nobody().await;
        }
        let remotes: Vec<(Remote, &Row<8>)> = rows
            .iter()
            .filter_map(|row| Some((remote(&row.index, row.index.len())?.0, row)))
            .collect();
        let unreadable = rows.len() - remotes.len();
        let arcs = remotes.iter().map(|(_, row)| row.index.len()).max();
        let arcs = arcs.unwrap_or(3);
        let addresses = self.management_addresses(arcs).await?;
        let endpoints = self.endpoints(arcs).await?;
        let heard_on = self
            .heard_on(remotes.iter().map(|(remote, _)| *remote).collect())
            .await?;

        let mut found = Vec::with_capacity(rows.len());
        let (mut nowhere, mut nameless) = (0, 0);
        for (remote, row) in remotes {
            let mut neighbour = announced(row);
            if let Some(address) = addresses.get(&remote) {
                neighbour.address = address.to_string();
            }
            if neighbour.device.is_empty() && neighbour.address.is_empty() {
                nameless += 1;
                continue;
            }
            if let Some(endpoint) = endpoints.get(&remote) {
                endpoint.describe(&mut neighbour);
            }
            match heard_on
                .get(&remote)
                .and_then(|index| self.interfaces.name(*index))
            {
                Some(local) => neighbour.local_interface = local.to_string(),
                None => nowhere += 1,
            }
            found.push(neighbour);
        }
        if unreadable > 0 && found.is_empty() && nameless == 0 {
            return Err(Trouble::Bad(format!(
                "the agent lists {unreadable} LLDP neighbours, and under numbers that LLDP-MIB does not have"
            )));
        }
        if unreadable > 0 {
            self.missing(format!(
                "{} left out, because the agent's numbers for it are not those of LLDP-MIB",
                text::there_are(unreadable, "LLDP neighbour")
            ));
        }
        if nameless > 0 {
            self.missing(format!(
                "{} listed with neither a name nor an address, so there is nothing to go by",
                text::there_are(nameless, "LLDP neighbour")
            ));
        }
        if nowhere > 0 {
            self.missing(format!(
                "{} listed without a word about the interface",
                text::there_are(nowhere, "LLDP neighbour")
            ));
        }
        Ok(Heard::From(found))
    }

    /// An empty table: nobody there, nobody listening, or no such table?
    async fn lldp_hears_nobody(&mut self) -> Asked<Heard> {
        let ports = self
            .agent
            .table([oids::LLDP_PORT_CONFIG_ADMIN_STATUS], MOST_PORTS)
            .await?;
        // txAndRx and rxOnly listen; txOnly and disabled do not.
        if ports.iter().any(|row| matches!(row.number(0), Some(2 | 3))) {
            return Ok(Heard::From(Vec::new()));
        }
        if !ports.is_empty() {
            return Ok(Heard::Off);
        }
        let served = self
            .agent
            .has_any([
                oids::LLDP_LOC_CHASSIS_ID,
                oids::LLDP_STATS_REM_TABLES_INSERTS,
            ])
            .await?;
        Ok(if served {
            Heard::From(Vec::new())
        } else {
            Heard::Absent
        })
    }

    /// The interface each neighbour was heard on, where it can be told.
    async fn heard_on(&mut self, remotes: BTreeSet<Remote>) -> Asked<BTreeMap<Remote, u32>> {
        let used: BTreeSet<u32> = remotes.iter().filter_map(|(port, _)| *port).collect();
        let tied = self.lldp_interfaces(&used).await?;
        let mut heard: BTreeMap<Remote, u32> = remotes
            .iter()
            .filter_map(|remote| Some((*remote, *tied.get(&remote.0?)?)))
            .collect();
        // An agent that leaves the port out of its table may have it in one
        // of its maker's.
        if heard.len() < remotes.len()
            && let Some(column) = &self.spec.neighbor_port
        {
            let column = session::oid(column);
            let ports: BTreeMap<u32, u32> = self
                .agent
                .columns(&[column], MOST_NEIGHBOURS)
                .await?
                .iter()
                .filter_map(|row| {
                    let index = row.cells.first()?.as_ref()?.as_u64()?;
                    Some((*row.index.last()?, u32::try_from(index).ok()?))
                })
                .collect();
            for remote in &remotes {
                if let Some(index) = ports.get(&remote.1) {
                    heard.entry(*remote).or_insert(*index);
                }
            }
        }
        Ok(heard)
    }

    /// The interface of each LLDP port number, where it can be told.
    ///
    /// Best by the name the agent announces for the port. Without one there
    /// are two readings, and agents of both kinds: the bridge port of that
    /// number, as LLDP-MIB wants it of a bridge, and the interface of that
    /// ifIndex. Either is believed only while no port with a name shows that
    /// this agent does it differently, and where both are left and differ,
    /// neither is. A number that is neither may still count the ports.
    async fn lldp_interfaces(&mut self, used: &BTreeSet<u32>) -> Asked<BTreeMap<u32, u32>> {
        let announced = self.announced_ports().await?;
        if used.iter().all(|port| announced.contains_key(port)) {
            return Ok(announced);
        }
        let base = self.ports(None).await?.sound_base(&self.interfaces);
        let by_base = |port: u32| base.get(&port).copied();
        let by_index = |port: u32| {
            let interface = self.interfaces.get(port)?;
            // A router may hear a neighbour through a tunnel. Where a bridge
            // has a port of this number, only another port can be meant.
            let heard =
                interface.may_be_a_port() || (!interface.is_loopback() && by_base(port).is_none());
            heard.then_some(port)
        };
        let holds = |reading: &dyn Fn(u32) -> Option<u32>| {
            announced
                .iter()
                .all(|(port, index)| reading(*port).is_none_or(|read| read == *index))
        };
        let (base_holds, index_holds) = (holds(&by_base), holds(&by_index));
        let counted = counted_ports(&base, &self.interfaces);
        let by_count = |port: u32| counted.get(&port).copied();
        let count_holds = holds(&by_count);
        Ok(used
            .iter()
            .filter_map(|port| {
                let index = announced.get(port).copied().or_else(|| {
                    let base = by_base(*port).filter(|_| base_holds);
                    let index = by_index(*port).filter(|_| index_holds);
                    match (base, index) {
                        (Some(one), Some(other)) => (one == other).then_some(one),
                        (one, other) => one
                            .or(other)
                            .or_else(|| by_count(*port).filter(|_| count_holds)),
                    }
                })?;
                Some((*port, index))
            })
            .collect())
    }

    /// `lldpRemManAddrTable`: the address each neighbour wants to be managed
    /// under. Of several, the one that is most likely to be reachable.
    async fn management_addresses(&mut self, arcs: usize) -> Asked<BTreeMap<Remote, IpAddr>> {
        let rows = self
            .agent
            .table(
                [
                    // The address is in the index of these three,
                    oids::LLDP_REM_MAN_ADDR_IF_SUBTYPE,
                    oids::LLDP_REM_MAN_ADDR_IF_ID,
                    oids::LLDP_REM_MAN_ADDR_OID,
                    // or, on some RouterOS, in a column that cannot be read
                    // according to the MIB.
                    oids::LLDP_REM_MAN_ADDR,
                ],
                MOST_NEIGHBOURS,
            )
            .await?;
        let mut best: BTreeMap<Remote, (u8, IpAddr)> = BTreeMap::new();
        for row in &rows {
            let Some((remote, rest)) = remote(&row.index, arcs) else {
                continue;
            };
            let address = match rest {
                [] => row.cells[3].as_ref().and_then(address_of),
                rest => managed_under(rest),
            };
            let Some(ranked) = address.and_then(|address| Some((rank(address)?, address))) else {
                continue;
            };
            best.entry(remote)
                .and_modify(|best| *best = (*best).min(ranked))
                .or_insert(ranked);
        }
        Ok(best
            .into_iter()
            .map(|(remote, (_, address))| (remote, address))
            .collect())
    }

    /// What LLDP-EXT-MED-MIB says of each neighbour that is an endpoint.
    async fn endpoints(&mut self, arcs: usize) -> Asked<BTreeMap<Remote, Endpoint>> {
        let mut endpoints: BTreeMap<Remote, Endpoint> = BTreeMap::new();
        for row in self
            .agent
            .table([oids::LLDP_XMED_REM_DEVICE_CLASS], MOST_NEIGHBOURS)
            .await?
        {
            if let Some((remote, [])) = remote(&row.index, arcs) {
                endpoints.entry(remote).or_default().class = row.number(0);
            }
        }
        for row in self
            .agent
            .table(
                [oids::LLDP_XMED_REM_MFG_NAME, oids::LLDP_XMED_REM_MODEL_NAME],
                MOST_NEIGHBOURS,
            )
            .await?
        {
            if let Some((remote, [])) = remote(&row.index, arcs) {
                let endpoint = endpoints.entry(remote).or_default();
                endpoint.maker = row.text(0);
                endpoint.model = row.text(1);
            }
        }
        Ok(endpoints)
    }

    /// `cdpCacheTable`, whose index begins with the ifIndex of the port.
    async fn cdp(&mut self) -> Asked<Heard> {
        let rows = self
            .agent
            .table(
                [
                    oids::CDP_CACHE_DEVICE_ID,
                    oids::CDP_CACHE_DEVICE_PORT,
                    oids::CDP_CACHE_PLATFORM,
                    oids::CDP_CACHE_CAPABILITIES,
                    oids::CDP_CACHE_ADDRESS,
                    oids::CDP_CACHE_PRIMARY_MGMT_ADDR,
                ],
                MOST_NEIGHBOURS,
            )
            .await?;
        if rows.is_empty() {
            // cdpGlobalRun is a TruthValue.
            let [running] = self.agent.get([oids::CDP_GLOBAL_RUN]).await?;
            return Ok(match running.as_ref().and_then(Value::as_u64) {
                Some(1) => Heard::From(Vec::new()),
                Some(_) => Heard::Off,
                None => Heard::Absent,
            });
        }
        let mut found = Vec::with_capacity(rows.len());
        let mut unknown = 0;
        for row in &rows {
            let local = row
                .index
                .first()
                .and_then(|index| self.interfaces.name(*index));
            unknown += usize::from(local.is_none());
            // The address to manage it under, else the one it sends from.
            let address = [5, 4]
                .into_iter()
                .filter_map(|column| row.cells[column].as_ref().and_then(address_of))
                .filter_map(|address| Some((rank(address)?, address)))
                .min_by_key(|(rank, _)| *rank);
            found.push(Neighbor {
                local_interface: local.unwrap_or_default().to_string(),
                device: row.text(0).unwrap_or_default(),
                // CDP has nothing else to tell one box from another by.
                chassis: String::new(),
                remote_interface: row.cells[1]
                    .as_ref()
                    .and_then(text::name)
                    .unwrap_or_default(),
                platform: row.text(2).unwrap_or_default(),
                address: address
                    .map(|(_, address)| address.to_string())
                    .unwrap_or_default(),
                protocol: "cdp".into(),
                capabilities: row.cells[3]
                    .as_ref()
                    .map(cdp_capabilities)
                    .unwrap_or_default(),
            });
        }
        if unknown > 0 {
            self.missing(format!(
                "{} on an interface the agent does not list",
                text::there_are(unknown, "CDP neighbour")
            ));
        }
        Ok(Heard::From(found))
    }
}

/// A neighbour as its row of `lldpRemTable` describes it.
fn announced(row: &Row<8>) -> Neighbor {
    let chassis = row.cells[1].as_ref().and_then(|id| {
        let says = match row.number(0) {
            Some(4) => Says::Mac,
            Some(5) => Says::Network,
            _ => Says::Text,
        };
        identifier(id, says)
    });
    let port = Port {
        kind: row.number(2),
        id: row.cells[3].as_ref(),
        description: row.cells[4].as_ref().and_then(text::name),
    };
    let address = chassis.as_deref().and_then(|id| id.parse().ok());
    Neighbor {
        local_interface: String::new(),
        device: row
            .text(5)
            .or_else(|| chassis.clone())
            // Something that says nothing but the address of its card.
            .or_else(|| port.mac())
            .unwrap_or_default(),
        chassis: chassis.unwrap_or_default(),
        remote_interface: port.name(),
        platform: row.text(6).unwrap_or_default(),
        address: address
            .map(|address: IpAddr| address.to_string())
            .unwrap_or_default(),
        protocol: "lldp".into(),
        capabilities: row.cells[7]
            .as_ref()
            .map(lldp_capabilities)
            .unwrap_or_default(),
    }
}

/// The far end's port, as it announces it.
struct Port<'a> {
    /// `LldpPortIdSubtype`.
    kind: Option<u32>,
    id: Option<&'a Value>,
    description: Option<String>,
}

impl Port<'_> {
    fn says(&self) -> Says {
        match self.kind {
            Some(3) => Says::Mac,
            Some(4) => Says::Network,
            _ => Says::Text,
        }
    }

    /// The address of its card, if that is what it goes by.
    fn mac(&self) -> Option<String> {
        self.id.and_then(|id| mac_in(id, self.says()))
    }

    /// Its name. The id is one, unless it is the address of the port's card
    /// or, with no word that it is a name, a bare number, which is an index
    /// of the far end's own; then the description says it if there is any.
    fn name(&self) -> String {
        // interfaceAlias, interfaceName
        let named = matches!(self.kind, Some(1 | 5));
        let id = self
            .id
            .and_then(|id| identifier(id, self.says()))
            .unwrap_or_default();
        let is_name = self.says() == Says::Text
            && !id.is_empty()
            && (named || !id.bytes().all(|byte| byte.is_ascii_digit()))
            && (named || self.mac().is_none());
        if is_name {
            return id;
        }
        self.description.clone().unwrap_or(id)
    }
}

/// What the subtype of a chassis or port id says the id is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Says {
    Mac,
    Network,
    /// Anything else, which is written out.
    Text,
}

/// A chassis or port id as text: what it is written as, or an address in the
/// usual spelling.
fn identifier(id: &Value, says: Says) -> Option<String> {
    if says == Says::Network
        && let Some(address) = network_address(id)
    {
        return Some(address.to_string());
    }
    mac_in(id, says).or_else(|| text::name(id))
}

/// The MAC address an id is: because its subtype says so, or because it is
/// one whatever that says. Six letters with no such word are a name
/// (`ether2`, `Gi1/25`).
fn mac_in(id: &Value, says: Says) -> Option<String> {
    let mac = text::mac_of(id)?;
    let letters = id.as_bytes().is_some_and(|octets| octets.len() == 6) && text::name(id).is_some();
    (says == Says::Mac || !letters).then_some(mac)
}

/// A `networkAddress` id: the number of the address family (1 and 2 are the
/// two of IP) and the address.
fn network_address(id: &Value) -> Option<IpAddr> {
    match id.as_bytes()? {
        [1, address @ ..] if address.len() == 4 => text::ip(address),
        [2, address @ ..] if address.len() == 16 => text::ip(address),
        _ => address_of(id),
    }
}

/// An address in a cell: its octets, or how it is written.
fn address_of(value: &Value) -> Option<IpAddr> {
    if let Value::IpAddress(octets) = value {
        return text::ip(octets);
    }
    let octets = value.as_bytes()?;
    // Nobody writes out an address in four characters. Sixteen may be either,
    // and are hardly ever by chance the spelling of one.
    let written = || value.as_text()?.trim().parse().ok();
    match octets.len() {
        4 => text::ip(octets),
        _ => written().or_else(|| text::ip(octets)),
    }
}

/// `lldpRemManAddrSubtype` and `lldpRemManAddr` as they stand in an index.
/// Most agents say how long the address is; some do not (FortiSwitch, ZyXEL,
/// SLX-OS), some count an octet too many, and some spell it out as text
/// (Raisecom).
fn managed_under(arcs: &[u32]) -> Option<IpAddr> {
    let (family, rest) = arcs.split_first()?;
    let octets = text::octets(rest)?;
    let wanted = match family {
        1 => 4,
        2 => 16,
        // Something else, or an agent that does not know: text will do.
        _ => usize::MAX,
    };
    if octets.len() == wanted {
        return text::ip(&octets);
    }
    let (length, address) = octets.split_first()?;
    if usize::from(*length) != address.len() {
        return None;
    }
    if let Some((address, padding)) = address.split_at_checked(wanted)
        && padding.iter().all(|octet| *octet == 0)
    {
        return text::ip(address);
    }
    std::str::from_utf8(address).ok()?.trim().parse().ok()
}

/// How good an address is for reaching a neighbour at, best first; `None`
/// for one nothing can be reached at.
fn rank(address: IpAddr) -> Option<u8> {
    let link_local = match address {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    let nobody = address.is_unspecified()
        || address.is_loopback()
        || address.is_multicast()
        || matches!(address, IpAddr::V4(v4) if v4.is_broadcast());
    (!nobody).then_some(match (link_local, address) {
        (false, IpAddr::V4(_)) => 0,
        (false, IpAddr::V6(_)) => 1,
        (true, _) => 2,
    })
}

/// `LldpSystemCapabilitiesMap`, the first bit first, in the words the
/// command lines use.
const LLDP_CAPABILITIES: [&str; 8] = [
    "Other",
    "Repeater",
    "Bridge",
    "WLAN Access Point",
    "Router",
    "Phone",
    "DOCSIS Cable Device",
    "Station Only",
];

fn lldp_capabilities(value: &Value) -> String {
    let bits = match (value, value.as_bytes()) {
        // The eight that have a meaning are in the first octet. Some agents
        // send the two octets the wrong way round.
        (_, Some([0, second, ..])) if second & 0x1f != 0 => *second,
        (_, Some([first, ..])) => *first,
        // RouterOS up to 7.1 sends the number as it is in the frame, where
        // the first bit is the lowest, with or without its octets turned
        // round.
        (Value::Integer(number), _) => {
            let [high, low] = u16::try_from(*number).unwrap_or_default().to_be_bytes();
            if low == 0 { high } else { low }.reverse_bits()
        }
        _ => 0,
    };
    let words = LLDP_CAPABILITIES
        .iter()
        .enumerate()
        .filter(|(bit, _)| bits & (0x80 >> bit) != 0)
        .map(|(_, word)| *word);
    words.collect::<Vec<_>>().join(", ")
}

/// The capability bits of CDP, the lowest first, as IOS words them.
const CDP_CAPABILITIES: [&str; 11] = [
    "Router",
    "Trans-Bridge",
    "Source-Route-Bridge",
    "Switch",
    "Host",
    "IGMP",
    "Repeater",
    "Phone",
    "Remotely-Managed Device",
    "CVTA",
    "Two-port Mac Relay",
];

fn cdp_capabilities(value: &Value) -> String {
    let octets = value.as_bytes().unwrap_or_default();
    // A number of four octets, the highest first. There is no capability in
    // the highest, so an agent that has something there has it last.
    let mut octets: Vec<u8> = octets.iter().copied().take(4).collect();
    if octets.len() == 4 && octets[0] != 0 {
        octets.reverse();
    }
    let bits = octets
        .iter()
        .fold(0u32, |bits, octet| (bits << 8) | u32::from(*octet));
    let words = CDP_CAPABILITIES
        .iter()
        .enumerate()
        .filter(|(bit, _)| bits & (1 << bit) != 0)
        .map(|(_, word)| *word);
    words.collect::<Vec<_>>().join(", ")
}

/// What an endpoint says of itself beyond LLDP proper.
#[derive(Debug, Default)]
struct Endpoint {
    /// `LldpXMedDeviceClass`.
    class: Option<u32>,
    maker: Option<String>,
    model: Option<String>,
}

impl Endpoint {
    fn describe(&self, neighbour: &mut Neighbor) {
        // Worded so that who asks whether this is a host, a phone or a
        // network device finds the word.
        let class = match self.class {
            Some(1) => "Host (LLDP-MED endpoint)",
            Some(2) => "Host (LLDP-MED media endpoint)",
            Some(3) => "Phone (LLDP-MED)",
            Some(4) => "Network device (LLDP-MED)",
            _ => "",
        };
        let capabilities = [neighbour.capabilities.as_str(), class];
        let capabilities: Vec<&str> = capabilities
            .into_iter()
            .filter(|words| !words.is_empty())
            .collect();
        neighbour.capabilities = capabilities.join(", ");
        // A maker and a model are what a system description is searched for.
        let part: Vec<&str> = [&self.maker, &self.model]
            .into_iter()
            .filter_map(|word| word.as_deref())
            .collect();
        if self.model.is_some() {
            neighbour.platform = part.join(" ");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn octets(octets: &[u8]) -> Value {
        Value::OctetString(octets.to_vec())
    }

    #[test]
    fn a_neighbour_is_known_by_its_port_and_number_whatever_stands_before_them() {
        for (index, arcs, expected) in [
            (&[4711, 7, 2][..], 3, Some((Some(7), 2))),
            (&[7, 2], 2, Some((Some(7), 2))),
            (&[2], 1, Some((None, 2))),
            (&[0, 0, 2], 3, Some((None, 2))),
            (&[7, 2], 3, None),
        ] {
            let found = remote(index, arcs).map(|(remote, _)| remote);
            assert_eq!(found, expected, "{index:?}");
        }
        let (_, rest) = remote(&[4711, 7, 2, 1, 4, 10, 0, 0, 9], 3).unwrap();
        assert_eq!(rest, [1, 4, 10, 0, 0, 9]);
    }

    #[test]
    fn a_management_address_is_read_the_ways_agents_write_one() {
        for (arcs, expected) in [
            (&[1, 4, 10, 0, 0, 9][..], Some("10.0.0.9")),
            // Without its length, with an octet too many, and in letters.
            (&[1, 172, 22, 92, 147], Some("172.22.92.147")),
            (&[1, 4, 4, 4, 4], Some("4.4.4.4")),
            (&[1, 5, 172, 16, 251, 3, 0], Some("172.16.251.3")),
            (
                &[1, 10, 49, 55, 50, 46, 49, 55, 46, 48, 46, 56],
                Some("172.17.0.8"),
            ),
            (
                &[
                    2, 16, 0x20, 1, 0xd, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
                ],
                Some("2001:db8::1"),
            ),
            // A MAC address, a family nobody has, a value that is no octet.
            (&[6, 6, 0, 10, 247, 236, 209, 97], None),
            (&[0, 0, 0, 0, 0], None),
            (&[1, 4, 10, 0, 0, 900], None),
            (&[1], None),
            (&[], None),
        ] {
            let found = managed_under(arcs).map(|address| address.to_string());
            assert_eq!(found.as_deref(), expected, "{arcs:?}");
        }
    }

    #[test]
    fn a_far_port_is_named_by_whichever_of_its_two_labels_is_a_name() {
        for (kind, id, description, expected) in [
            (5, octets(b"Gi1/0/3"), Some("uplink to core"), "Gi1/0/3"),
            // Junos: an index, and the name behind it.
            (7, octets(b"513"), Some("ge-0/0/1"), "ge-0/0/1"),
            // A card's address in either spelling, as a Linux host sends it.
            (
                3,
                octets(&[0x3c, 0xef, 0x8c, 1, 2, 3]),
                Some("eth0"),
                "eth0",
            ),
            (7, octets(b"3c:ef:8c:01:02:03"), Some("eth0"), "eth0"),
            // Six letters, which are no address.
            (7, octets(b"Gi1/25"), None, "Gi1/25"),
            (5, octets(b"ether2"), Some("to the shed"), "ether2"),
            (3, octets(b"0.LU09"), None, "30:2e:4c:55:30:39"),
            // A port that is called by a number.
            (5, octets(b"24"), Some("Port 24"), "24"),
            // Nothing better than the id.
            (
                3,
                octets(&[0x3c, 0xef, 0x8c, 1, 2, 3]),
                None,
                "3c:ef:8c:01:02:03",
            ),
            (7, octets(b"513"), None, "513"),
            (4, octets(&[1, 10, 0, 0, 9]), None, "10.0.0.9"),
            (7, octets(b""), None, ""),
        ] {
            let port = Port {
                kind: Some(kind),
                id: Some(&id),
                description: description.map(str::to_string),
            };
            assert_eq!(port.name(), expected, "{kind} {id:?}");
        }
    }

    #[test]
    fn capabilities_are_said_in_words() {
        for (bits, expected) in [
            (&[0x28, 0x00][..], "Bridge, Router"),
            (&[0x20], "Bridge"),
            (&[0x01, 0x00], "Station Only"),
            (&[0x24, 0x00], "Bridge, Phone"),
            (&[0x30, 0x00], "Bridge, WLAN Access Point"),
            (&[0x00, 0x28], "Bridge, Router"),
            (&[0x00, 0x00], ""),
            (&[], ""),
        ] {
            assert_eq!(lldp_capabilities(&octets(bits)), expected, "{bits:?}");
        }
        for (bits, expected) in [
            (&[0, 0, 0, 0x29][..], "Router, Switch, IGMP"),
            (&[0x29, 0, 0, 0], "Router, Switch, IGMP"),
            (&[0, 0, 4, 0x90], "Host, Phone, Two-port Mac Relay"),
            (&[], ""),
        ] {
            assert_eq!(cdp_capabilities(&octets(bits)), expected, "{bits:?}");
        }
        for number in [20, 5120] {
            let said = lldp_capabilities(&Value::Integer(number));
            assert_eq!(said, "Bridge, Router", "{number}");
        }
        for nothing in [0, -1, 65_536] {
            assert_eq!(lldp_capabilities(&Value::Integer(nothing)), "", "{nothing}");
        }
    }

    #[test]
    fn the_address_that_can_be_reached_is_preferred() {
        let rank = |address: &str| rank(address.parse().unwrap());
        assert!(rank("10.0.0.1") < rank("2001:db8::1"));
        assert!(rank("2001:db8::1") < rank("169.254.9.11"));
        assert_eq!(rank("169.254.9.11"), rank("fe80::1"));
        for nobody in ["0.0.0.0", "127.0.0.1", "::", "224.0.0.1", "255.255.255.255"] {
            assert_eq!(rank(nobody), None, "{nobody}");
        }
    }
}
