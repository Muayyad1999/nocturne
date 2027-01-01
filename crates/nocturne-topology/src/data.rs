//! Everything collected, read once, one network at a time, plus the index that
//! turns what a neighbour calls itself into a device in the inventory.
//!
//! Nothing here reaches a device: it is all `collect::latest_all` and
//! `inventory::list`.

use std::collections::BTreeMap;

use nocturne_app::collect::{self, Stored};
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::{Device, DeviceRow};
use nocturne_app::{App, inventory};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{ArpEntry, Facts, Interface, Kind, MacEntry, Neighbor, Route, Vlan};
use serde_json::json;

use crate::model::{Lab, Network};

/// Rows of one kind from one device, with the time they were read.
#[derive(Clone, Debug, Default)]
pub struct Aged<T> {
    pub at: i64,
    pub rows: Vec<T>,
}

impl<T> Aged<T> {
    fn from(stored: &Stored, rows: Vec<T>) -> Aged<T> {
        Aged {
            at: stored.collected_at,
            rows,
        }
    }
}

type ByDevice<T> = BTreeMap<String, Aged<T>>;

fn load<T: serde::de::DeserializeOwned>(app: &App, kind: Kind) -> AppResult<ByDevice<T>> {
    let mut by_device = BTreeMap::new();
    for stored in collect::latest_all(app, kind)? {
        let rows = stored.typed::<T>();
        by_device.insert(stored.device_id.clone(), Aged::from(&stored, rows));
    }
    Ok(by_device)
}

/// What these devices reported, taken out of what all of them did.
fn taken<T>(all: &mut ByDevice<T>, devices: &[DeviceRow]) -> ByDevice<T> {
    devices
        .iter()
        .filter_map(|row| all.remove_entry(&row.device.id))
        .collect()
}

/// Every network there is, loaded once per request: the real one, and each
/// lab by itself.
///
/// A lab, and above all a twin of the real network, has the names, the
/// addresses, the MAC addresses and the VLANs of the real devices on purpose.
/// Looked up in one heap, a real neighbour's name has two owners and its cable
/// disappears, or has one, in the lab, and a cable is drawn between real and
/// simulated hardware. So there is no heap: a [`Collected`] holds the devices
/// of one network and what they reported, whatever is asked is asked of one
/// `Collected`, and what a device reports cannot be matched with a device of
/// another network because it is not in there.
pub struct Networks {
    /// The real network. Always there; with no device in it when only labs exist.
    pub real: Collected,
    /// The labs, by name.
    pub labs: Vec<Collected>,
}

impl Networks {
    /// Everything, for the questions that need the forwarding tables.
    pub async fn load(app: &App) -> AppResult<Networks> {
        Networks::load_with(app, true).await
    }

    /// `tables` false leaves the MAC and ARP tables unread. They are the
    /// largest thing a campus collects — hundreds of thousands of rows — and
    /// drawing the graph does not need them unless hosts are being drawn.
    pub async fn load_with(app: &App, tables: bool) -> AppResult<Networks> {
        let mut interfaces = load::<Interface>(app, Kind::Interfaces)?;
        let mut neighbors = load::<Neighbor>(app, Kind::Neighbors)?;
        let mut vlans = load::<Vlan>(app, Kind::Vlans)?;
        let mut routes = load::<Route>(app, Kind::Routes)?;
        let mut facts = load::<Facts>(app, Kind::Facts)?;
        let (mut mac_table, mut arp) = if tables {
            (load(app, Kind::MacTable)?, load(app, Kind::Arp)?)
        } else {
            (ByDevice::new(), ByDevice::new())
        };
        let mut all = by_network(app)
            .await?
            .into_iter()
            .map(|(network, devices)| {
                let interfaces = taken(&mut interfaces, &devices);
                let facts = taken(&mut facts, &devices);
                Collected {
                    index: Index::build(&devices, &interfaces, &facts),
                    neighbors: taken(&mut neighbors, &devices),
                    vlans: taken(&mut vlans, &devices),
                    mac_table: taken(&mut mac_table, &devices),
                    arp: taken(&mut arp, &devices),
                    routes: taken(&mut routes, &devices),
                    network,
                    devices,
                    interfaces,
                    facts,
                }
            })
            .collect::<Vec<_>>()
            .into_iter();
        let real = all.next().unwrap_or_default();
        Ok(Networks {
            real,
            labs: all.collect(),
        })
    }

    /// The real network, then the labs by name.
    pub fn all(&self) -> impl Iterator<Item = &Collected> {
        std::iter::once(&self.real).chain(&self.labs)
    }

    /// Those with a device in them. The real network has none while somebody
    /// is only trying a lab, and then there is no question to ask it.
    pub fn inhabited(&self) -> Vec<&Collected> {
        self.all()
            .filter(|network| !network.devices.is_empty())
            .collect()
    }

    /// The lab with an id, when it has a device in it.
    pub fn lab(&self, lab_id: &str) -> Option<&Collected> {
        self.labs.iter().find(|collected| {
            collected
                .network
                .as_ref()
                .is_some_and(|lab| lab.lab_id == lab_id)
        })
    }

    /// The network a device is in.
    pub fn of_device(&self, device_id: &str) -> Option<&Collected> {
        self.all()
            .find(|network| network.device(device_id).is_some())
    }
}

/// The devices of each network: the real one first, even when it has none, then
/// the labs by name.
async fn by_network(app: &App) -> AppResult<Vec<(Network, Vec<DeviceRow>)>> {
    let mut apart: BTreeMap<Option<String>, Vec<DeviceRow>> = BTreeMap::new();
    for row in inventory::list(app, &inventory::DeviceFilter::default())? {
        apart.entry(row.device.network()).or_default().push(row);
    }
    let real = (None, apart.remove(&None).unwrap_or_default());
    if apart.is_empty() {
        return Ok(vec![real]);
    }
    let names = lab_names(app).await;
    let mut labs: Vec<(Lab, Vec<DeviceRow>)> = apart
        .into_iter()
        .filter_map(|(lab_id, devices)| Some((lab_id?, devices)))
        .map(|(lab_id, devices)| {
            let name = names
                .get(&lab_id)
                .cloned()
                .unwrap_or_else(|| match devices.as_slice() {
                    // A simulated device of no lab is a network of its own,
                    // and has no other name than the device's.
                    [only] if only.device.lab.is_none() => only.device.name.clone(),
                    _ => lab_id.clone(),
                });
            (Lab { lab_id, name }, devices)
        })
        .collect();
    labs.sort_by_key(|(lab, _)| (lab.name.to_lowercase(), lab.lab_id.clone()));
    Ok(std::iter::once(real)
        .chain(labs.into_iter().map(|(lab, devices)| (Some(lab), devices)))
        .collect())
}

/// The networks with a device in them: the real one first, then the labs by
/// name. For what needs to know which there are, and nothing they reported.
pub async fn inhabited(app: &App) -> AppResult<Vec<Network>> {
    Ok(by_network(app)
        .await?
        .into_iter()
        .filter(|(_, devices)| !devices.is_empty())
        .map(|(network, _)| network)
        .collect())
}

/// Nobody can answer for this lab: it was deleted, or none of its nodes is a
/// device.
pub fn no_such_lab(lab_id: &str) -> AppError {
    AppError::new(
        "not_found",
        format!("no lab with the id `{lab_id}` has a device in the inventory"),
    )
}

/// What the labs are called, by id. Only the lab feature knows: in a build
/// without it, or when it cannot say, a lab goes by its id.
async fn lab_names(app: &App) -> BTreeMap<String, String> {
    let Ok(rows) = app.rpc("labs.list", json!({})).await else {
        return BTreeMap::new();
    };
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let name = row.get("name")?.as_str()?.trim();
            let id = row.get("id")?.as_str()?;
            (!name.is_empty()).then(|| (id.to_string(), name.to_string()))
        })
        .collect()
}

/// A device by id, name or address. An address the record of a real device and
/// that of a simulated one both have is the real device's.
pub fn find_device(app: &App, reference: &str) -> AppResult<Device> {
    let wanted = reference.trim();
    if wanted.is_empty() {
        // A simulated device has an empty address, and is not what is meant.
        return Err(AppError::invalid("say which device"));
    }
    let found = inventory::find(app, reference)?;
    if found.network().is_none() || !found.address.eq_ignore_ascii_case(wanted) {
        return Ok(found);
    }
    let real = inventory::list(app, &inventory::DeviceFilter::default())?
        .into_iter()
        .map(|row| row.device)
        .find(|device| device.network().is_none() && device.address.eq_ignore_ascii_case(wanted));
    Ok(real.unwrap_or(found))
}

/// The devices of one network and everything read from them.
#[derive(Default)]
pub struct Collected {
    /// Which network this is.
    pub network: Network,
    pub devices: Vec<DeviceRow>,
    pub interfaces: ByDevice<Interface>,
    pub neighbors: ByDevice<Neighbor>,
    pub vlans: ByDevice<Vlan>,
    pub mac_table: ByDevice<MacEntry>,
    pub arp: ByDevice<ArpEntry>,
    pub routes: ByDevice<Route>,
    pub facts: ByDevice<Facts>,
    index: Index,
}

/// Which device of a network a name or an address belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner<'a> {
    Nobody,
    Device(&'a str),
    /// More than one. Which of them is meant, or answers, is not known, so
    /// nothing is chosen.
    Several(Vec<&'a str>),
}

impl<'a> Owner<'a> {
    fn of(ids: impl IntoIterator<Item = &'a String>) -> Owner<'a> {
        let ids: Vec<&str> = ids.into_iter().map(String::as_str).collect();
        match ids.as_slice() {
            [] => Owner::Nobody,
            [only] => Owner::Device(only),
            _ => Owner::Several(ids),
        }
    }
}

impl Collected {
    pub fn device(&self, id: &str) -> Option<&DeviceRow> {
        self.devices.iter().find(|row| row.device.id == id)
    }

    pub fn name_of(&self, id: &str) -> String {
        self.device(id)
            .map(|row| row.device.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// The id of something that is not a device — a neighbour nobody manages,
    /// a host, a site, a subnet — as this network's own. The real network and
    /// a lab can both have an `AP-LOBBY`, and those are two access points.
    pub fn own_id(&self, id: &str) -> String {
        match &self.network {
            None => id.to_string(),
            Some(lab) => format!("{id}@{}", lab.lab_id),
        }
    }

    /// The device a person means: by id, by its name in the inventory or in
    /// its lab, by the address in its record, or by what it calls itself.
    pub fn find(&self, reference: &str) -> Owner<'_> {
        let wanted = reference.trim();
        if wanted.is_empty() {
            return Owner::Nobody;
        }
        let those = |is_it: &dyn Fn(&Device) -> bool| {
            Owner::of(
                self.devices
                    .iter()
                    .filter(|row| is_it(&row.device))
                    .map(|row| &row.device.id),
            )
        };
        let by: [&dyn Fn(&Device) -> bool; 4] = [
            &|device| device.id == wanted,
            &|device| device.name.eq_ignore_ascii_case(wanted),
            &|device| {
                let lab = device.lab.as_ref();
                lab.is_some_and(|lab| lab.node.eq_ignore_ascii_case(wanted))
            },
            &|device| device.address.eq_ignore_ascii_case(wanted),
        ];
        by.into_iter()
            .map(those)
            .find(|owner| *owner != Owner::Nobody)
            .unwrap_or_else(|| {
                let name = normalise_name(wanted);
                let claim = self.index.by_name.get(&name);
                let claim = claim.or_else(|| self.index.by_label.get(&name));
                Owner::of(claim.map(Claim::ids).unwrap_or_default())
            })
    }

    /// The interface of a device by any spelling of its name: the one that is
    /// called exactly that, or the only one it can be another spelling of.
    /// SONiC has an `eth0` and an `Ethernet0`, and they are two ports.
    pub fn interface(&self, device_id: &str, name: &str) -> Option<&Interface> {
        let rows = &self.interfaces.get(device_id)?.rows;
        let wanted = name.trim();
        rows.iter()
            .find(|interface| interface.name.trim() == wanted)
            .or_else(|| {
                let mut alike = rows
                    .iter()
                    .filter(|interface| ifname::same(&interface.name, wanted));
                alike.next().filter(|_| alike.next().is_none())
            })
    }

    /// What a port is called, whoever names it: as the device's own list of
    /// interfaces spells it, which is what its command line prints and what is
    /// written beside the socket. Two reports of one port are compared by it
    /// too.
    pub fn port(&self, device_id: &str, name: &str) -> String {
        match self.interface(device_id, name) {
            Some(interface) => interface.name.trim().to_string(),
            None => unlisted(name),
        }
    }

    /// The device that has an IP address, by its collected interfaces or its
    /// inventory address.
    pub fn device_with_address(&self, address: &str) -> Owner<'_> {
        let claim = self.index.by_address.get(&normalise_address(address));
        Owner::of(claim.map(Claim::ids).unwrap_or_default())
    }

    /// Whether an ARP table of this network names the MAC address that answers
    /// at an IP address. An entry nobody has answered yet has none, and is not
    /// knowing the host.
    pub fn has_arp_for(&self, address: &str) -> bool {
        self.arp.values().flat_map(|aged| &aged.rows).any(|entry| {
            entry.ip.trim().eq_ignore_ascii_case(address) && bare_mac(&entry.mac).is_some()
        })
    }

    /// Every address of a device, longest prefix first, for display.
    pub fn addresses_of(&self, device_id: &str) -> Vec<String> {
        let mut addresses: Vec<String> = Vec::new();
        if let Some(aged) = self.interfaces.get(device_id) {
            for interface in &aged.rows {
                for cidr in &interface.ipv4 {
                    if let Some(host) = host_of(cidr) {
                        addresses.push(host);
                    }
                }
            }
        }
        if let Some(row) = self.device(device_id)
            && !row.device.address.is_empty()
            && !addresses.contains(&row.device.address)
        {
            addresses.push(row.device.address.clone());
        }
        addresses
    }
}

/// The name of a port that is in no list Nocturne has: `Gi1/0/1` written out,
/// as the lists of those platforms have it, and a `gi0/1` that somebody typed.
/// A name in small letters without a slot stays as it was said. `ifname` takes
/// the `eth0` of a camera or a Linux box for a Cisco `Ethernet0`, and nobody
/// finds a port of that name there.
pub fn unlisted(name: &str) -> String {
    let name = name.trim();
    if name.starts_with(|first: char| first.is_ascii_lowercase()) && !name.contains('/') {
        name.to_string()
    } else {
        ifname::long(name)
    }
}

/// The name of a port where there is little room: `Gi1/0/1`. Only a name
/// written out the way `ifname` does it has a short form everybody knows; any
/// other is the device's own and is left alone.
pub fn short(name: &str) -> String {
    if ifname::long(name) == name {
        ifname::short(name)
    } else {
        name.to_string()
    }
}

/// `10.0.0.1/30` → `10.0.0.1`; a bare address is returned as it is.
pub fn host_of(cidr: &str) -> Option<String> {
    let text = cidr.trim();
    if text.is_empty() {
        return None;
    }
    let host = text.split('/').next().unwrap_or(text).trim();
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn normalise_address(address: &str) -> String {
    address.trim().to_ascii_lowercase()
}

/// A lookup that refuses to answer when two devices claim the same key.
#[derive(Debug, Default, Clone)]
pub struct Claim {
    ids: Vec<String>,
}

impl Claim {
    fn add(&mut self, id: &str) {
        if !self.ids.iter().any(|known| known == id) {
            self.ids.push(id.to_string());
        }
    }

    /// The one device that claims this key, or `None` when several do.
    pub fn one(&self) -> Option<&str> {
        match self.ids.as_slice() {
            [only] => Some(only.as_str()),
            _ => None,
        }
    }

    /// Every device that claims it.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }
}

/// How a neighbour report was matched to the inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Matched {
    /// A device, and the sentence explaining which field matched.
    Device { device_id: String, how: String },
    /// Not in the inventory: a stable key and a name to show.
    Unmanaged { key: String, name: String },
    /// Two devices answer to this name; refusing is better than guessing.
    Ambiguous { name: String, ids: Vec<String> },
    /// The report named nobody at all.
    Nothing,
}

/// Name → device, address → device, chassis MAC → device, within one network.
#[derive(Debug, Default)]
pub struct Index {
    pub by_name: BTreeMap<String, Claim>,
    pub by_label: BTreeMap<String, Claim>,
    pub by_address: BTreeMap<String, Claim>,
    pub by_mac: BTreeMap<String, Claim>,
}

impl Index {
    fn build(
        devices: &[DeviceRow],
        interfaces: &ByDevice<Interface>,
        facts: &ByDevice<Facts>,
    ) -> Index {
        let mut index = Index::default();
        for row in devices {
            let device = &row.device;
            index.name(&device.name, &device.id);
            // `Campus/SW1` announces itself to the rest of its lab as `SW1`.
            if let Some(lab) = &device.lab {
                index.name(&lab.node, &device.id);
            }
            if !device.address.is_empty() {
                index
                    .by_address
                    .entry(normalise_address(&device.address))
                    .or_default()
                    .add(&device.id);
            }
            if let Some(hostname) = facts
                .get(&device.id)
                .and_then(|aged| aged.rows.first())
                .map(|facts| facts.hostname.as_str())
                .filter(|hostname| !hostname.is_empty())
            {
                index.name(hostname, &device.id);
            }
            // What a switch announces as its chassis is often the address of
            // the box, which is on none of its interfaces.
            if let Some(mac) = facts
                .get(&device.id)
                .and_then(|aged| aged.rows.first())
                .and_then(|facts| facts.extra.get("base_mac"))
                .and_then(|mac| bare_mac(mac))
            {
                index.by_mac.entry(mac).or_default().add(&device.id);
            }
            if let Some(aged) = interfaces.get(&device.id) {
                for interface in &aged.rows {
                    for cidr in interface.ipv4.iter().chain(interface.ipv6.iter()) {
                        if let Some(host) = host_of(cidr) {
                            index.by_address.entry(host).or_default().add(&device.id);
                        }
                    }
                    if let Some(mac) = bare_mac(&interface.mac) {
                        index.by_mac.entry(mac).or_default().add(&device.id);
                    }
                }
            }
        }
        index
    }

    fn name(&mut self, name: &str, device_id: &str) {
        let full = normalise_name(name);
        if full.is_empty() {
            return;
        }
        self.by_name.entry(full.clone()).or_default().add(device_id);
        let label = first_label(&full);
        if label != full {
            self.by_label.entry(label).or_default().add(device_id);
        }
    }

    /// The device whose box a neighbour said it is: the chassis id is one of
    /// its own addresses. It proves more than the name, which is the same on
    /// every switch nobody has given one.
    pub fn with_chassis(&self, chassis: &str) -> Option<&str> {
        self.by_mac.get(&bare_mac(chassis)?)?.one()
    }

    /// Match what a neighbour protocol reported to a device in the inventory,
    /// among the devices of the network the report came from.
    ///
    /// Exact matches only, in order of how much they prove: chassis MAC, full
    /// name, first DNS label, management address. Never by similarity.
    pub fn resolve(&self, reported: &str, address: &str) -> Matched {
        let name = normalise_name(reported);
        if let Some(mac) = bare_mac(&name)
            && let Some(claim) = self.by_mac.get(&mac)
        {
            if let Some(device_id) = claim.one() {
                return Matched::Device {
                    device_id: device_id.to_string(),
                    how: format!("chassis MAC {} is an address of this device", pretty(&mac)),
                };
            }
            return Matched::Ambiguous {
                name: pretty(&mac),
                ids: claim.ids().to_vec(),
            };
        }
        if !name.is_empty() {
            if let Some(claim) = self.by_name.get(&name) {
                if let Some(device_id) = claim.one() {
                    return Matched::Device {
                        device_id: device_id.to_string(),
                        how: format!("reported name `{name}` is the device's name"),
                    };
                }
                return Matched::Ambiguous {
                    ids: claim.ids().to_vec(),
                    name,
                };
            }
            let label = first_label(&name);
            if let Some(claim) = self
                .by_label
                .get(&label)
                .or_else(|| self.by_name.get(&label))
            {
                if let Some(device_id) = claim.one() {
                    return Matched::Device {
                        device_id: device_id.to_string(),
                        how: format!("`{name}` is the fully qualified name of `{label}`"),
                    };
                }
                return Matched::Ambiguous {
                    ids: claim.ids().to_vec(),
                    name,
                };
            }
        }
        let address_key = normalise_address(address);
        if !address_key.is_empty()
            && let Some(claim) = self.by_address.get(&address_key)
        {
            if let Some(device_id) = claim.one() {
                return Matched::Device {
                    device_id: device_id.to_string(),
                    how: format!("management address {address_key} belongs to this device"),
                };
            }
            return Matched::Ambiguous {
                ids: claim.ids().to_vec(),
                name: address_key,
            };
        }
        if name.is_empty() && address_key.is_empty() {
            return Matched::Nothing;
        }
        let (key, display) = unmanaged_identity(&name, &address_key);
        Matched::Unmanaged { key, name: display }
    }
}

/// A stable key and a display name for a neighbour that is not in the inventory.
fn unmanaged_identity(name: &str, address: &str) -> (String, String) {
    if !name.is_empty() {
        if let Some(mac) = bare_mac(name) {
            let pretty_mac = pretty(&mac);
            let display = match nocturne_tools::mac::vendor(&pretty_mac) {
                Some(vendor) => format!("{vendor} {}", &pretty_mac[9..]),
                None => pretty_mac,
            };
            return (format!("u:{mac}"), display);
        }
        let label = first_label(name);
        return (format!("u:{label}"), label);
    }
    (format!("u:{address}"), address.to_string())
}

/// `CORE1.lab.example` → `core1.lab.example`; `SW1(FOC1234X5)` → `sw1`.
pub fn normalise_name(name: &str) -> String {
    let mut text = name.trim();
    if let Some(open) = text.find('(')
        && text.ends_with(')')
        && open > 0
    {
        text = text[..open].trim_end();
    }
    text.trim_end_matches('.').to_ascii_lowercase()
}

/// The first DNS label: `core1.lab.example` → `core1`.
pub fn first_label(name: &str) -> String {
    name.split('.').next().unwrap_or(name).to_string()
}

/// A MAC address in any notation as 12 lowercase hex digits, or `None` when
/// the text is not one. Bare 12-digit input is only read as a MAC when it
/// really is all hexadecimal.
pub fn bare_mac(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.len() < 12 {
        return None;
    }
    // As nearly every table writes it. The long way finds the maker and writes
    // the address in five spellings, for each of half a million rows.
    if let Some(bare) = plain_mac(trimmed.as_bytes()) {
        return Some(bare);
    }
    let info = nocturne_tools::mac::info(trimmed).ok()?;
    Some(info.bare)
}

/// `00:1b:21:aa:00:55`, `00-1B-21-AA-00-55`, `001b.21aa.0055`; `None` for every
/// other spelling.
fn plain_mac(text: &[u8]) -> Option<String> {
    let between: &[usize] = match text.len() {
        17 if matches!(text[2], b':' | b'-') => &[2, 5, 8, 11, 14],
        14 if text[4] == b'.' => &[4, 9],
        _ => return None,
    };
    let sign = text[between[0]];
    let mut bare = String::with_capacity(12);
    for (at, byte) in text.iter().enumerate() {
        if between.contains(&at) {
            if *byte != sign {
                return None;
            }
        } else if byte.is_ascii_hexdigit() {
            bare.push(char::from(byte.to_ascii_lowercase()));
        } else {
            return None;
        }
    }
    Some(bare)
}

/// 12 hex digits as `aa:bb:cc:dd:ee:ff`.
pub fn pretty(bare: &str) -> String {
    bare.as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8_lossy(pair).to_string())
        .collect::<Vec<_>>()
        .join(":")
}

/// Whether a device is reachable, as the graph shows it.
pub fn status_of(row: &DeviceRow) -> crate::model::Status {
    crate::model::Status::from_flag(row.state.reachable)
}

/// The site of a device, or `None` when it has none.
pub fn site_of(device: &Device) -> Option<String> {
    Some(device.site.clone()).filter(|site| !site.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalised_the_way_devices_report_them() {
        assert_eq!(normalise_name("  CORE1.lab.example "), "core1.lab.example");
        assert_eq!(normalise_name("SW1(FOC1234X5)"), "sw1");
        assert_eq!(normalise_name("SW1."), "sw1");
        assert_eq!(first_label("core1.lab.example"), "core1");
        assert_eq!(first_label("core1"), "core1");
    }

    #[test]
    fn a_port_in_no_list_keeps_a_name_that_is_not_an_abbreviation() {
        for (said, name, label) in [
            ("Gi1/0/1", "GigabitEthernet1/0/1", "Gi1/0/1"),
            (" Po1 ", "Port-channel1", "Po1"),
            ("gi 0/24", "GigabitEthernet0/24", "Gi0/24"),
            ("eth0", "eth0", "eth0"),
            ("lo", "lo", "lo"),
            ("port7", "port7", "port7"),
            ("ge-0/0/1", "ge-0/0/1", "ge-0/0/1"),
        ] {
            assert_eq!(unlisted(said), name);
            assert_eq!(short(name), label);
        }
        assert_eq!(short("Port 1"), "Port 1");
    }

    #[test]
    fn macs_are_recognised_in_every_notation() {
        for text in [
            "00:1b:21:aa:bb:cc",
            "001b.21aa.bbcc",
            "00-1B-21-AA-BB-CC",
            "001b21aabbcc",
        ] {
            assert_eq!(bare_mac(text).as_deref(), Some("001b21aabbcc"), "{text}");
        }
        // The short way says what the long one does, or leaves it to that one.
        for text in [
            "00:1b:21:AA:bb:cc",
            "00-1B-21-AA-BB-CC",
            "001b.21aa.BBcc",
            "00:1b:21:aa:bb-cc",
            "00:1b:21:aa:bb:cg",
            "001b.21aabb.cc",
            "001b:21aa:bbcc",
            "00:1b:21:aa:bb:c\u{e9}",
            "000:1b:21:aa:b:cc",
        ] {
            let long = nocturne_tools::mac::info(text).ok().map(|info| info.bare);
            assert_eq!(bare_mac(text), long, "{text}");
        }
        assert_eq!(bare_mac("core1"), None);
        assert_eq!(bare_mac("switch-upstairs"), None);
        assert_eq!(pretty("001b21aabbcc"), "00:1b:21:aa:bb:cc");
    }

    #[test]
    fn host_addresses_come_out_of_cidr() {
        assert_eq!(host_of("10.0.0.1/30").as_deref(), Some("10.0.0.1"));
        assert_eq!(host_of("10.0.0.1").as_deref(), Some("10.0.0.1"));
        assert_eq!(host_of("  "), None);
    }
}
