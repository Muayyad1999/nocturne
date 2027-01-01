//! Turning what devices reported into evidence.
//!
//! Two collected tables matter here: the interfaces (what is *configured*)
//! and the ARP tables (what *answered*). Each row becomes an [`Observation`]
//! that names the device, the interface and the moment the table was read.
//! Nothing in this file writes a record, and a device that was never
//! collected produces no rows and one honest line of coverage instead.

use nocturne_app::collect::{self, Stored};
use nocturne_app::inventory::{self, DeviceFilter};
use nocturne_app::model::{Device, DeviceRow};
use nocturne_app::{App, AppResult};
use nocturne_drivers::model::{ArpEntry, Interface, Kind, Vlan as CollectedVlan};

use crate::holders::{DAY_MS, HOUR_MS, MINUTE_MS};
use crate::model::{Observation, ObservationKind};
use crate::net::Addr;
use crate::{labs, net};

/// The device an observation came from, with the namespace its addresses live
/// in. A lab device's addresses are kept apart from production.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub site: String,
    pub scope: String,
    pub lab: bool,
}

impl DeviceInfo {
    fn of(row: &DeviceRow) -> DeviceInfo {
        let network = row.device.network();
        DeviceInfo {
            id: row.device.id.clone(),
            name: row.device.name.clone(),
            site: row.device.site.clone(),
            scope: scope_of(&row.device),
            lab: network.is_some(),
        }
    }
}

/// The namespace a device's addresses live in.
pub fn scope_of(device: &Device) -> String {
    device
        .network()
        .map(|network| labs::scope_of(&network))
        .unwrap_or_default()
}

/// What is known about one device's contribution — including when it is
/// nothing, and why.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct DeviceCoverage {
    pub device_id: String,
    pub device: String,
    pub site: String,
    pub lab: bool,
    /// The namespace its addresses live in.
    #[serde(skip)]
    pub scope: String,
    /// When the interface table was read; `None` means it never was.
    pub interfaces_at: Option<i64>,
    pub arp_at: Option<i64>,
    pub addresses_configured: u32,
    pub arp_entries: u32,
    /// Why this device says nothing about addresses.
    pub reason: Option<String>,
}

impl DeviceCoverage {
    /// The two tables with addresses in them, and when each was read.
    pub fn tables(&self) -> [(ObservationKind, Option<i64>); 2] {
        [
            (ObservationKind::Interface, self.interfaces_at),
            (ObservationKind::Arp, self.arp_at),
        ]
    }
}

/// Everything read out of collected data in one pass.
#[derive(Debug, Default)]
pub struct Harvest {
    pub interfaces: Vec<Observation>,
    pub arp: Vec<Observation>,
    pub coverage: Vec<DeviceCoverage>,
    /// Addresses deliberately left out: link-local, loopback, unspecified,
    /// and those of groups.
    pub skipped_addresses: u32,
}

/// The type somebody chose for a device, or the one it was found to be. Empty
/// while neither has happened.
pub fn device_type(row: &DeviceRow) -> &str {
    if row.device.profile.is_empty() {
        row.state.detected_profile.as_deref().unwrap_or_default()
    } else {
        &row.device.profile
    }
}

pub fn devices(app: &App) -> AppResult<Vec<DeviceInfo>> {
    Ok(inventory::list(app, &DeviceFilter::default())?
        .iter()
        .map(DeviceInfo::of)
        .collect())
}

/// Addresses that exist on every device and mean nothing to a plan.
fn is_uninteresting(family: u8, value: u128) -> bool {
    if family == 4 {
        let octets = (value >> 24) as u8;
        // 127/8 (loopback), 0.0.0.0 (unspecified), 169.254/16 (link-local),
        // 224/4 (groups) and 255.255.255.255 (everybody).
        octets == 127
            || value == 0
            || (value >> 16) == 0xa9fe
            || octets >> 4 == 0xe
            || value == u128::from(u32::MAX)
    } else {
        // fe80::/10 (link-local), ff00::/8 (groups), ::1 and :: .
        let top = value >> 118;
        top == 0x3fa || value >> 120 == 0xff || value == 0 || value == 1
    }
}

/// One interface address, as configured, into an observation.
fn from_interface(
    device: &DeviceInfo,
    interface: &Interface,
    text: &str,
    collected_at: i64,
    collector: &str,
) -> Option<Observation> {
    let parsed = net::net(text).ok()?;
    let address = net::addr(text).ok()?;
    if is_uninteresting(address.family, address.value) {
        return None;
    }
    // A configured address with no mask tells us the address but not the
    // subnet, and saying `/32` for it would be an invention.
    let has_mask = text.contains('/') || text.split_whitespace().count() > 1;
    Some(Observation {
        ip: address.text.clone(),
        kind: ObservationKind::Interface,
        device_id: device.id.clone(),
        device: device.name.clone(),
        interface: interface.name.clone(),
        prefix_len: has_mask.then_some(parsed.net.len),
        cidr: has_mask.then(|| format!("{}/{}", address.text, parsed.net.len)),
        mac: (!interface.mac.is_empty()).then(|| interface.mac.clone()),
        vendor: None,
        scope: device.scope.clone(),
        first_seen: collected_at,
        last_seen: collected_at,
        answered_at: None,
        fixed: false,
        left_over: false,
        admin_up: interface.admin_up,
        oper_up: interface.oper_up,
        collected_at,
        collector: collector.to_string(),
        current: true,
    })
}

/// What an ARP table says about when an entry was last answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Age {
    /// It does not age: the router's own address, or one typed in by hand.
    Fixed,
    /// So long ago, in milliseconds.
    Ago(i64),
    /// The platform prints none.
    Unsaid,
}

/// The ages of the platforms that print one: whole minutes (`12`), a clock
/// (`0:12:34`, `00:12:34`) or, past a day, units (`1d02h`). `-` is an entry
/// that has none.
fn age_of(text: &str) -> Age {
    let text = text.trim();
    if text == "-" {
        return Age::Fixed;
    }
    let number = |text: &str| -> Option<i64> {
        (!text.is_empty() && text.len() <= 6 && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    };
    if let Some(minutes) = number(text) {
        return Age::Ago(minutes * MINUTE_MS);
    }
    let clock: Option<Vec<i64>> = text.split(':').map(number).collect();
    if let Some([hours, minutes, seconds]) = clock.as_deref() {
        return Age::Ago(hours * HOUR_MS + minutes * MINUTE_MS + seconds * 1000);
    }
    let mut ago = 0;
    let mut digits = String::new();
    for c in text.chars() {
        let unit = match c {
            c if c.is_ascii_digit() => {
                digits.push(c);
                continue;
            }
            'y' => 365 * DAY_MS,
            'w' => 7 * DAY_MS,
            'd' => DAY_MS,
            'h' => HOUR_MS,
            'm' => MINUTE_MS,
            's' => 1000,
            _ => return Age::Unsaid,
        };
        let Some(count) = number(&digits) else {
            return Age::Unsaid;
        };
        ago += count * unit;
        digits.clear();
    }
    if text.is_empty() || !digits.is_empty() {
        return Age::Unsaid;
    }
    Age::Ago(ago)
}

/// The MAC of an ARP entry, when somebody answered.
///
/// An entry nobody answered on is not a sighting, however a table says so: with
/// nothing, with a word (`Incomplete`), with zeros, or with the MAC that means
/// everybody. Nor is one of a group (`224.0.0.5`), which no machine has. Each
/// of them would be the second holder of an address that has one.
///
/// A host's address with the MAC of a group is something else: a cluster whose
/// machines all listen to it. That address is in use, and free to nobody.
pub fn mac_that_answered(address: &Addr, text: &str) -> Option<String> {
    nocturne_tools::mac::info(text)
        .ok()
        .filter(|mac| !mac.is_broadcast && mac.bare != "000000000000")
        .filter(|_| !is_uninteresting(address.family, address.value))
        .map(|mac| mac.colon)
}

fn from_arp(
    device: &DeviceInfo,
    entry: &ArpEntry,
    collected_at: i64,
    collector: &str,
) -> Option<Observation> {
    let address = net::addr(&entry.ip).ok()?;
    let mac = mac_that_answered(&address, &entry.mac)?;
    let age = age_of(&entry.age);
    Some(Observation {
        ip: address.text,
        kind: ObservationKind::Arp,
        device_id: device.id.clone(),
        device: device.name.clone(),
        interface: entry.interface.clone(),
        prefix_len: None,
        cidr: None,
        vendor: nocturne_tools::mac::vendor(&mac),
        mac: Some(mac),
        scope: device.scope.clone(),
        first_seen: collected_at,
        last_seen: collected_at,
        answered_at: match age {
            Age::Ago(ago) => Some(collected_at - ago),
            Age::Fixed | Age::Unsaid => None,
        },
        fixed: age == Age::Fixed,
        left_over: false,
        admin_up: None,
        oper_up: None,
        collected_at,
        collector: collector.to_string(),
        current: true,
    })
}

fn stored_of<'a>(stored: &'a [Stored], device_id: &str) -> Option<&'a Stored> {
    stored.iter().find(|row| row.device_id == device_id)
}

/// The addresses of an interface table, and how many were left out.
fn configured_in(device: &DeviceInfo, stored: &Stored) -> (Vec<Observation>, u32) {
    let mut found = Vec::new();
    let mut skipped = 0;
    for interface in stored.typed::<Interface>() {
        // An address the last read could not say is as old as the read that
        // did, and is not seen anew with every poll.
        let v4 = stored.read_of("ipv4", &interface.name);
        let v6 = stored.read_of("ipv6", &interface.name);
        let addresses = interface.ipv4.iter().map(|text| (text, v4));
        let addresses = addresses.chain(interface.ipv6.iter().map(|text| (text, v6)));
        for (text, (source, at)) in addresses {
            match from_interface(device, &interface, text, at, source) {
                Some(observation) => found.push(observation),
                None => skipped += 1,
            }
        }
    }
    (found, skipped)
}

/// The entries of an ARP table, and how many were left out.
fn answered_in(device: &DeviceInfo, stored: &Stored) -> (Vec<Observation>, u32) {
    let mut found = Vec::new();
    let mut skipped = 0;
    for entry in stored.typed::<ArpEntry>() {
        match from_arp(device, &entry, stored.collected_at, &stored.source) {
            Some(observation) => found.push(observation),
            None => skipped += 1,
        }
    }
    (found, skipped)
}

/// The table read before the newest one: `(when, its rows)`.
///
/// Two collections close together are one sync, and what changed between them
/// would be lost to the history of who had an address.
pub fn table_before(
    app: &App,
    device: &DeviceCoverage,
    kind: ObservationKind,
) -> AppResult<Option<(i64, Vec<Observation>)>> {
    let table = match kind {
        ObservationKind::Interface => Kind::Interfaces,
        ObservationKind::Arp => Kind::Arp,
    };
    let info = DeviceInfo {
        id: device.device_id.clone(),
        name: device.device.clone(),
        site: device.site.clone(),
        scope: device.scope.clone(),
        lab: device.lab,
    };
    Ok(
        collect::previous(app, &device.device_id, table)?.map(|stored| {
            let (rows, _) = match kind {
                ObservationKind::Interface => configured_in(&info, &stored),
                ObservationKind::Arp => answered_in(&info, &stored),
            };
            (stored.collected_at, rows)
        }),
    )
}

/// Read the latest collected interfaces and ARP tables of the given devices
/// (all of them when the list is empty).
pub fn harvest(app: &App, device_ids: &[String]) -> AppResult<Harvest> {
    let all = devices(app)?;
    let wanted: Vec<DeviceInfo> = if device_ids.is_empty() {
        all
    } else {
        all.into_iter()
            .filter(|device| device_ids.contains(&device.id))
            .collect()
    };
    let interfaces = collect::latest_all(app, Kind::Interfaces)?;
    let arp_tables = collect::latest_all(app, Kind::Arp)?;
    let mut harvest = Harvest::default();
    for device in &wanted {
        let mut coverage = DeviceCoverage {
            device_id: device.id.clone(),
            device: device.name.clone(),
            site: device.site.clone(),
            lab: device.lab,
            scope: device.scope.clone(),
            interfaces_at: None,
            arp_at: None,
            addresses_configured: 0,
            arp_entries: 0,
            reason: None,
        };
        match stored_of(&interfaces, &device.id) {
            Some(stored) => {
                coverage.interfaces_at = Some(stored.collected_at);
                let (rows, skipped) = configured_in(device, stored);
                coverage.addresses_configured = u32::try_from(rows.len()).unwrap_or(u32::MAX);
                harvest.skipped_addresses += skipped;
                harvest.interfaces.extend(rows);
                if coverage.addresses_configured == 0 {
                    coverage.reason = Some(
                        "its interface table was read and no interface carries an address"
                            .to_string(),
                    );
                }
            }
            None => {
                coverage.reason = Some("its interfaces have never been collected".to_string());
            }
        }
        if let Some(stored) = stored_of(&arp_tables, &device.id) {
            coverage.arp_at = Some(stored.collected_at);
            let (rows, skipped) = answered_in(device, stored);
            coverage.arp_entries = u32::try_from(rows.len()).unwrap_or(u32::MAX);
            harvest.skipped_addresses += skipped;
            harvest.arp.extend(rows);
        }
        harvest.coverage.push(coverage);
    }
    Ok(harvest)
}

/// A VLAN as one device reports it, with the ports it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct VlanSighting {
    pub device: DeviceInfo,
    pub vid: u16,
    pub name: String,
    pub status: String,
    pub ports: u32,
    pub collected_at: i64,
}

/// The collected VLAN tables of every device. A VLAN and a subnet are one
/// decision, so these sit beside the prefixes rather than in a corner.
pub fn vlan_sightings(app: &App) -> AppResult<Vec<VlanSighting>> {
    let devices = devices(app)?;
    let mut sightings = Vec::new();
    for stored in collect::latest_all(app, Kind::Vlans)? {
        let Some(device) = devices.iter().find(|device| device.id == stored.device_id) else {
            continue;
        };
        for vlan in stored.typed::<CollectedVlan>() {
            let Some(vid) = vlan.id.and_then(|id| u16::try_from(id).ok()) else {
                continue;
            };
            sightings.push(VlanSighting {
                device: device.clone(),
                vid,
                name: vlan.name.clone(),
                status: vlan.status.clone(),
                ports: u32::try_from(vlan.interfaces.len()).unwrap_or(u32::MAX),
                collected_at: stored.collected_at,
            });
        }
    }
    sightings.sort_by(|a, b| (a.vid, &a.device.name).cmp(&(b.vid, &b.device.name)));
    Ok(sightings)
}

#[cfg(test)]
mod tests {
    use nocturne_app::model::{LabRef, Transport};

    use super::*;

    fn device() -> DeviceInfo {
        DeviceInfo {
            id: "d1".into(),
            name: "SW1".into(),
            site: "HQ".into(),
            scope: String::new(),
            lab: false,
        }
    }

    #[test]
    fn a_simulated_device_is_never_in_the_real_network() {
        let device = |id: &str, transport, lab: Option<&str>| Device {
            id: id.into(),
            transport,
            lab: lab.map(|lab_id| LabRef {
                lab_id: lab_id.into(),
                ..LabRef::default()
            }),
            ..Device::default()
        };
        assert_eq!(scope_of(&device("d1", Transport::Ssh, None)), "");
        let in_lab = device("d2", Transport::Sim, Some("campus"));
        assert_eq!(scope_of(&in_lab), "lab:campus");
        // Nobody knows its lab, so it shares its addresses with nobody: not
        // with the real network, and not with the next one like it.
        let stray = scope_of(&device("d3", Transport::Sim, None));
        assert_eq!(stray, "lab:sim:d3");
        assert_ne!(stray, scope_of(&device("d4", Transport::Sim, None)));
    }

    #[test]
    fn a_configured_address_keeps_its_mask_and_its_interface() {
        let interface = Interface {
            name: "Vlan10".into(),
            mac: "aa:bb:cc:dd:ee:ff".into(),
            ..Interface::default()
        };
        let observation =
            from_interface(&device(), &interface, "10.1.10.1/24", 5_000, "cli").unwrap();
        assert_eq!(observation.ip, "10.1.10.1");
        assert_eq!(observation.prefix_len, Some(24));
        assert_eq!(observation.cidr.as_deref(), Some("10.1.10.1/24"));
        assert_eq!(observation.interface, "Vlan10");
        assert_eq!(observation.collected_at, 5_000);
        assert_eq!(observation.kind, ObservationKind::Interface);
        // An address with no mask says nothing about the subnet, and does not
        // get a made-up /32.
        let bare = from_interface(&device(), &interface, "10.1.10.1", 5_000, "cli").unwrap();
        assert_eq!((bare.prefix_len, bare.cidr), (None, None));
        // IPv6 alongside IPv4.
        let v6 = from_interface(&device(), &interface, "2001:db8:a::1/64", 1, "cli").unwrap();
        assert_eq!((v6.ip.as_str(), v6.prefix_len), ("2001:db8:a::1", Some(64)));
    }

    #[test]
    fn addresses_every_device_has_are_not_address_management() {
        let interface = Interface {
            name: "Lo0".into(),
            ..Interface::default()
        };
        for text in [
            "127.0.0.1/8",
            "0.0.0.0/0",
            "169.254.1.1/16",
            "fe80::1/64",
            "::1/128",
        ] {
            assert!(
                from_interface(&device(), &interface, text, 1, "cli").is_none(),
                "{text}"
            );
        }
        // A real loopback address is kept.
        assert!(from_interface(&device(), &interface, "10.255.0.1/32", 1, "cli").is_some());
    }

    #[test]
    fn an_arp_entry_without_an_answer_is_not_a_sighting() {
        let incomplete = ArpEntry {
            ip: "10.1.10.9".into(),
            mac: String::new(),
            interface: "Vlan10".into(),
            age: "-".into(),
        };
        for no_answer in [
            "",
            "Incomplete",
            "(incomplete)",
            "0000.0000.0000",
            "ff:ff:ff:ff:ff:ff",
        ] {
            let entry = ArpEntry {
                mac: no_answer.into(),
                ..incomplete.clone()
            };
            assert!(
                from_arp(&device(), &entry, 1, "cli").is_none(),
                "{no_answer:?}"
            );
        }
        for (group, mac) in [
            ("224.0.0.5", "0100.5e00.0005"),
            ("255.255.255.255", "0000.0c12.3456"),
            ("ff02::1", "33:33:00:00:00:01"),
        ] {
            let entry = ArpEntry {
                ip: group.into(),
                mac: mac.into(),
                ..incomplete.clone()
            };
            assert!(from_arp(&device(), &entry, 1, "cli").is_none(), "{group}");
        }
        let answered = ArpEntry {
            mac: "0000.0c12.3456".into(),
            ..incomplete
        };
        let observation = from_arp(&device(), &answered, 7_000, "cli").unwrap();
        assert_eq!(observation.kind, ObservationKind::Arp);
        assert_eq!(observation.mac.as_deref(), Some("00:00:0c:12:34:56"));
        assert_eq!(observation.vendor.as_deref(), Some("Cisco Systems"));
        assert_eq!(
            observation.prefix_len, None,
            "ARP says nothing about the mask"
        );
        assert_eq!(observation.last_seen, 7_000);
        assert!(
            observation.fixed && observation.answered_at.is_none(),
            "`-` is an entry that does not age, not one that answered now"
        );
    }

    #[test]
    fn an_age_says_when_somebody_last_answered_however_it_is_printed() {
        let at = 100 * DAY_MS;
        let answered = |age: &str| {
            let entry = ArpEntry {
                ip: "10.1.10.9".into(),
                mac: "0000.0c12.3456".into(),
                interface: "Vlan10".into(),
                age: age.into(),
            };
            let observation = from_arp(&device(), &entry, at, "cli").unwrap();
            (
                observation.answered_at.map(|then| (at - then) / 1000),
                observation.fixed,
            )
        };
        // Minutes, a clock, and units past a day.
        assert_eq!(answered("0"), (Some(0), false));
        assert_eq!(answered("239"), (Some(239 * 60), false));
        assert_eq!(answered("0:02:39"), (Some(159), false));
        assert_eq!(answered("00:14:47"), (Some(887), false));
        assert_eq!(answered("1d02h"), (Some(26 * 3600), false));
        assert_eq!(answered("-"), (None, true));
        // Not saying is not zero.
        for unsaid in ["", "N/A", "never", "1d2", "12:34", "h"] {
            assert_eq!(answered(unsaid), (None, false), "{unsaid:?}");
        }
    }
}
