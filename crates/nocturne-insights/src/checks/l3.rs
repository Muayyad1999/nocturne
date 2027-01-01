//! Addresses, prefixes and routing tables.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::net::Ipv4Addr;

use nocturne_drivers::hier::Syntax;
use nocturne_drivers::model::Interface;

use crate::checks::segments::Segments;
use crate::checks::{
    judge_link, link_ends, no_link_for_the_rest, nothing_on_link, owner, skip_link, skip_rest,
};
use crate::model::{Finding, Severity, Suggestion};
use crate::net::{self, Cidr};
use crate::norm;
use crate::report::CheckReport;
use crate::settings::Settings;
use crate::words;
use crate::world::{DeviceData, World};

/// Interface addresses that are a real statement about where the device is.
fn addresses(data: &DeviceData) -> Vec<(&Interface, Cidr)> {
    data.interface_rows()
        .iter()
        .flat_map(|port| {
            port.ipv4
                .iter()
                .filter_map(|text| net::parse_cidr(text))
                .filter(|cidr| net::is_real_host(cidr.address))
                .map(move |cidr| (port, cidr))
        })
        .collect()
}

// --------------------------------------------------------------- duplicate IP

/// One address on two devices.
///
/// Look-alikes this stays quiet about, and they are the reason a naive
/// version of this check is unusable:
///
/// * **HSRP, VRRP and GLBP virtual addresses.** A redundant pair *shares* an
///   address on purpose. Which address that is, is read from what there is:
///   the configuration (`standby`/`vrrp`/`glbp … ip`), the interface it is on
///   (RouterOS and others give the group an interface of its own, of the type
///   `vrrp`), or the virtual MAC that interface reports — and in ARP tables
///   the virtual MACs (`0000.0c07.acXX`, `0000.5e00.01XX`, …) are excluded
///   too.
/// * **Anycast.** A /32 on a loopback is meant to exist in several places,
///   and so is the gateway address every leaf of a fabric has (`fabric
///   forwarding mode anycast-gateway`, `ip address virtual`, or two devices
///   with different serial numbers that report one MAC for it: a MAC is only
///   alike when somebody made it so).
/// * **The near end of tunnel sessions**, which is one address for all.
/// * **The same address in two different subnets, or two VRFs.** Two isolated
///   networks reusing 10.0.0.1 are not in conflict.
/// * **One device entered twice.** Two entries that report one serial number
///   (or, a virtual router having none, one host name and hardware address)
///   and share an address are one holder. That is its own, low finding.
/// * **A lab.** A twin has the addresses of the real devices because it is
///   their twin, and two labs may be built from one plan; only devices of one
///   network are compared, in their configurations and in their ARP tables.
/// * **ARP tables collected hours apart.** A host that was replaced legitimately
///   has a new MAC; two tables only disagree if they were read close together.
/// * **The same host address behind two routers that have the same address
///   themselves.** Those are two networks with one plan.
/// * **A router answering for a host** (proxy ARP, or the gateway itself): a
///   MAC that belongs to a managed device's own interface is not a second host.
///
/// What is left are holders. Two routers that two customers bought have one
/// address and never meet, so the address alone is no clash: something has to
/// say that two of them are on one network — they are at one site, or a device
/// has heard both on one segment ([`Segments`]). With nothing that says so the
/// finding says that it could not tell, for two holders as for three hundred.
/// With it, where each of them could be asked whether it shares the address —
/// its configuration is stored in a grammar this reads, or its interfaces
/// would show it — they clash. Where one
/// could not, the finding says whom, and is less severe: a printer with the
/// gateway's address is exactly as unreadable as a redundancy group, and
/// silence about both would be the worse mistake.
pub fn duplicate_ip(world: &World, settings: &Settings, report: &mut CheckReport) {
    let stale_hours = settings.thresholds.stale_data_hours;
    let networks = world.networks();

    for data in world.targets() {
        if data.interfaces.is_none() && data.arp.is_none() {
            report.skip(
                data.id(),
                "no interface addresses and no ARP table collected",
            );
        } else if data.stale(world.now, stale_hours) {
            report.skip(
                data.id(),
                "the device's collected data is older than the staleness threshold",
            );
        } else {
            report.ok(data.id());
        }
    }

    for devices in &networks {
        let same = entered_twice(world, devices, stale_hours, report);
        configured_twice(world, devices, stale_hours, &same, report);
        duplicate_in_arp(world, devices, settings, report);
    }
}

/// A serial number that says which device it is. Virtual machines and boards
/// nobody programmed report what the factory left in the field, and every one
/// of them the same.
fn serial(data: &DeviceData) -> Option<&str> {
    const SAYS_NOTHING: [&str; 9] = [
        "unknown",
        "none",
        "not specified",
        "not applicable",
        "not available",
        "default string",
        "system serial number",
        "to be filled by o.e.m.",
        "to be filled by o.e.m",
    ];
    let serial = data.facts.as_ref()?.one()?.serial.trim();
    let first = serial.chars().next()?;
    let telling = serial.len() >= 4
        && !serial.chars().all(|c| c == first)
        && !SAYS_NOTHING
            .iter()
            .any(|text| serial.eq_ignore_ascii_case(text));
    telling.then_some(serial)
}

/// What tells a device from every other, in the words a finding calls it by.
///
/// A virtual router has no serial number (RouterOS' CHR reports none). What
/// its entries have in common then is the host name together with the lowest
/// hardware address. Either alone says too little: a host name is often the
/// factory's, and the leaves of a fabric are given one MAC address between
/// them, but names of their own.
fn identity(data: &DeviceData) -> Option<(String, String)> {
    if let Some(serial) = serial(data) {
        return Some((format!("serial {serial}"), String::new()));
    }
    let hostname = data.facts.as_ref()?.one()?.hostname.trim().to_lowercase();
    // Written one way: one entry may be read over SNMP and the other not.
    let mac = data
        .interface_rows()
        .iter()
        .filter(|port| net::virtual_mac(&port.mac).is_none())
        .filter_map(|port| net::normalise_mac(&port.mac))
        .filter(|mac| mac.chars().any(|digit| digit != '0'))
        .min()?;
    let mac: Vec<String> = mac
        .as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8_lossy(pair).into_owned())
        .collect();
    let mac = mac.join(":");
    (!hostname.is_empty()).then(|| (format!("MAC address {mac}"), hostname))
}

/// Entries of one network that are one device: they report one serial number
/// — or, without one, one host name and hardware address — and share an
/// address. Each group is a finding, and the answer says which group a device
/// belongs to, by the id of its first entry.
///
/// The shared address is needed as well. A cloned virtual machine has the
/// serial number of its original and an address of its own; a clash is two
/// devices with one address.
fn entered_twice(
    world: &World,
    devices: &[&DeviceData],
    stale_hours: u32,
    report: &mut CheckReport,
) -> BTreeMap<String, String> {
    let mut alike: BTreeMap<(String, String), Vec<(&DeviceData, BTreeSet<Ipv4Addr>)>> =
        BTreeMap::new();
    for data in devices.iter().copied() {
        let Some(identity) = identity(data) else {
            continue;
        };
        let held: BTreeSet<Ipv4Addr> = addresses(data)
            .into_iter()
            .map(|(_, cidr)| cidr.address)
            .collect();
        alike.entry(identity).or_default().push((data, held));
    }

    let mut same = BTreeMap::new();
    for ((known_by, hostname), mut entries) in alike {
        if entries.len() < 2 {
            continue;
        }
        entries.sort_by(|(a, _), (b, _)| a.id().cmp(b.id()));
        let subject = known_by.clone();
        // An entry nobody has read for days may have been the same device
        // then, and says nothing of now. It does not stand in the way of what
        // the others say: left out of the comparison, they would be a clash.
        let (unread, read): (Vec<_>, Vec<_>) = entries
            .iter()
            .partition(|(data, _)| data.interfaces.is_none() || data.stale(world.now, stale_hours));
        let shared: Vec<_> = read
            .iter()
            .filter(|(data, held)| {
                read.iter()
                    .any(|(other, theirs)| other.id() != data.id() && !held.is_disjoint(theirs))
            })
            .collect();
        if shared.len() < 2 {
            if !unread.is_empty() {
                for (data, _) in &entries {
                    report.undecided(data.id(), &subject);
                }
            }
            continue;
        }
        let (first, held) = shared[0];
        for (data, _) in &shared {
            same.insert(data.id().to_string(), first.id().to_string());
        }
        if !shared.iter().any(|(data, _)| world.is_target(data.id())) {
            continue;
        }
        let names: Vec<&str> = shared.iter().map(|(data, _)| data.name()).collect();
        let in_common: Vec<String> = held
            .iter()
            .filter(|address| {
                shared
                    .iter()
                    .any(|(data, theirs)| data.id() != first.id() && theirs.contains(address))
            })
            .take(5)
            .map(ToString::to_string)
            .collect();
        let mut finding = Finding::new(
            "duplicate_ip",
            first.id(),
            subject,
            format!(
                "{} entries are one device: {}, {known_by}",
                match names.len() {
                    2 => "Two".to_string(),
                    3 => "Three".to_string(),
                    more => more.to_string(),
                },
                listed(&names)
            ),
        )
        .severity(Severity::Low)
        .detail(format!(
            "The entries report the same {} and the same addresses, so there is one device behind \
             them. It is polled, backed up and reported on once for each, every count of devices \
             is too high, and what one entry knows the other does not.",
            if hostname.is_empty() {
                "serial number"
            } else {
                "host name, the same hardware address"
            }
        ));
        for (data, _) in &shared {
            finding = finding.evidence(
                data.name(),
                format!(
                    "{known_by}, reached at {}",
                    if data.device.address.is_empty() {
                        "no address of its own"
                    } else {
                        data.device.address.as_str()
                    }
                ),
            );
        }
        finding = finding.evidence("Addresses both report", in_common.join(", "));
        for (data, _) in shared.iter().skip(1) {
            finding = finding.related(data.id(), data.name(), known_by.as_str());
        }
        report.found(finding.suggest(Suggestion::text(
            "Open both, keep the one with the credentials, the group and the history you want, \
             and delete the other. Deleting an entry changes nothing on the device.",
        )));
    }
    same
}

/// A device and the port it has an address on.
struct Holder<'a> {
    data: &'a DeviceData,
    port: &'a Interface,
}

impl Holder<'_> {
    /// Why nobody can tell whether the device shares the address on purpose,
    /// if nobody can.
    fn unread(&self) -> Option<&'static str> {
        match self.data.syntax {
            Syntax::Ios if self.data.config.is_some() => None,
            Syntax::Ios => Some("no configuration of it is stored"),
            // A redundancy group is an interface here, with a type that says
            // so, and this one has another.
            Syntax::Routeros if !self.port.kind.is_empty() => None,
            _ => Some("a redundancy group does not show in what Nocturne reads from it"),
        }
    }

    /// The VRF the port is in, where the configuration says so.
    fn vrf(&self) -> &str {
        norm::ios_section(self.data, &self.port.name)
            .and_then(|section| {
                section.children.iter().find_map(|child| {
                    [
                        "vrf forwarding ",
                        "ip vrf forwarding ",
                        "vrf member ",
                        "vrf ",
                    ]
                    .iter()
                    .find_map(|prefix| child.text.strip_prefix(prefix))
                })
            })
            .map_or("", str::trim)
    }

    fn mac(&self) -> Option<String> {
        net::normalise_mac(&self.port.mac).filter(|mac| mac.chars().any(|digit| digit != '0'))
    }
}

/// The address is on the device because several are meant to have it.
fn shared_on_purpose(port: &Interface, cidr: Cidr, virtuals: &HashSet<Ipv4Addr>) -> bool {
    virtuals.contains(&cidr.address)
        || net::is_redundancy_interface(&port.name, &port.kind)
        || net::virtual_mac(&port.mac).is_some()
        || net::is_session(&port.kind)
        || (cidr.prefix == 32 && net::is_loopback(&port.name, &port.kind))
}

/// `R1 and R2`, `R1, R2 and R3`, `R1, R2, R3 and 4 more`.
fn listed(names: &[&str]) -> String {
    const SHOWN: usize = 3;
    let mut names = names.to_vec();
    names.sort_unstable();
    if names.len() > SHOWN + 1 {
        return format!(
            "{} and {} more",
            names[..SHOWN].join(", "),
            names.len() - SHOWN
        );
    }
    match names.as_slice() {
        [] => String::new(),
        [only] => (*only).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// One address on two interfaces of one network, by what the devices say of
/// themselves.
fn configured_twice(
    world: &World,
    devices: &[&DeviceData],
    stale_hours: u32,
    same: &BTreeMap<String, String>,
    report: &mut CheckReport,
) {
    let mut holders: BTreeMap<(u32, u8, Ipv4Addr), Vec<Holder<'_>>> = BTreeMap::new();
    for data in devices.iter().copied() {
        if data.interfaces.is_none() {
            continue;
        }
        let virtuals = data
            .config
            .as_ref()
            .map(net::virtual_addresses)
            .unwrap_or_default();
        for (port, cidr) in addresses(data) {
            if shared_on_purpose(port, cidr, &virtuals) {
                continue;
            }
            holders
                .entry((cidr.network(), cidr.prefix, cidr.address))
                .or_default()
                .push(Holder { data, port });
        }
    }

    // Worked out for the first two that need it: on most networks none do.
    let segments: OnceCell<Segments> = OnceCell::new();
    let oldest = world.now - i64::from(stale_hours) * 3_600_000;
    for ((_, prefix, address), mut found) in holders {
        found.sort_by(|a, b| a.data.id().cmp(b.data.id()));
        // One device is one holder, however often it was entered and on
        // however many of its interfaces it has the address.
        let mut seen: HashSet<&str> = HashSet::new();
        found.retain(|holder| {
            let id = holder.data.id();
            seen.insert(same.get(id).map_or(id, String::as_str))
        });
        if found.len() < 2 {
            continue;
        }
        let (stale, mut fresh): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|holder| holder.data.stale(world.now, stale_hours));
        if !stale.is_empty() && fresh.len() < 2 {
            // The other holder had the address when it was last read, days
            // ago. That is no clash, and no end of one either.
            for holder in stale.iter().chain(&fresh) {
                report.undecided(holder.data.id(), &address.to_string());
            }
            continue;
        }
        // Devices that are known to be different and report one MAC were
        // given it, as the leaves of a fabric are.
        fresh.retain({
            let given: Vec<(Option<&str>, Option<String>)> = fresh
                .iter()
                .map(|holder| (serial(holder.data), holder.mac()))
                .collect();
            move |holder| {
                let (serial, mac) = (serial(holder.data), holder.mac());
                serial.is_none()
                    || mac.is_none()
                    || !given.iter().any(|(other, theirs)| {
                        other.is_some() && *other != serial && *theirs == mac
                    })
            }
        });
        // Two VRFs are two networks — if it is known which each is in.
        let mut groups: BTreeMap<String, Vec<Holder<'_>>> = BTreeMap::new();
        let all_read = fresh.iter().all(|holder| holder.unread().is_none());
        for holder in fresh {
            let vrf = if all_read { holder.vrf() } else { "" };
            groups.entry(vrf.to_string()).or_default().push(holder);
        }
        for holders in groups.values().filter(|holders| holders.len() > 1) {
            if holders
                .iter()
                .any(|holder| world.is_target(holder.data.id()))
            {
                let segments = segments.get_or_init(|| Segments::of(world, devices, oldest));
                let together = one_network(holders, segments);
                report.found(clash(address, prefix, holders, together));
            }
        }
    }
}

/// What says that at least two of the holders are on one network, and so that
/// one request for the address can have two answers.
fn one_network(holders: &[Holder<'_>], segments: &Segments) -> Option<String> {
    let mut at_site: BTreeMap<String, Vec<&Holder<'_>>> = BTreeMap::new();
    for holder in holders {
        let site = holder.data.device.site.trim();
        if !site.is_empty() {
            at_site.entry(site.to_lowercase()).or_default().push(holder);
        }
    }
    if let Some(near) = at_site.values().find(|near| near.len() > 1) {
        let names: Vec<&str> = near.iter().map(|holder| holder.data.name()).collect();
        return Some(format!(
            "{} are at one site, {}",
            listed(&names),
            near[0].data.device.site.trim()
        ));
    }
    let ports: Vec<(&DeviceData, &Interface)> = holders
        .iter()
        .map(|holder| (holder.data, holder.port))
        .collect();
    let (near, known_by) = segments.together(&ports)?;
    let names: Vec<&str> = near
        .iter()
        .map(|place| holders[*place].data.name())
        .collect();
    Some(format!("{}: {known_by}", listed(&names)))
}

/// Why holders that nothing puts on one network may well not be.
fn apart(holders: &[Holder<'_>]) -> String {
    const NOT_HEARD: &str = "and no ARP, neighbour or MAC table Nocturne has read shows two of \
         them on one segment";
    let sites: BTreeSet<&str> = holders
        .iter()
        .map(|holder| holder.data.device.site.trim())
        .collect();
    if !sites.contains("") {
        let sites: Vec<&str> = sites.into_iter().collect();
        return format!(
            "they are at different sites ({}), {NOT_HEARD}",
            listed(&sites)
        );
    }
    let nowhere: Vec<&str> = holders
        .iter()
        .filter(|holder| holder.data.device.site.trim().is_empty())
        .map(|holder| holder.data.name())
        .collect();
    format!("no site is given for {}, {NOT_HEARD}", listed(&nowhere))
}

fn clash(
    address: Ipv4Addr,
    prefix: u8,
    holders: &[Holder<'_>],
    together: Option<String>,
) -> Finding {
    let names: Vec<&str> = holders.iter().map(|holder| holder.data.name()).collect();
    let unread: Vec<(&str, &'static str)> = holders
        .iter()
        .filter_map(|holder| Some((holder.data.name(), holder.unread()?)))
        .collect();
    let on = if names.len() == 2 {
        format!("both {}", listed(&names))
    } else {
        listed(&names)
    };
    let first = &holders[0];
    // One MAC on entries of which at least one reports no serial number.
    // Devices known to be different were taken out before.
    let macs: BTreeSet<Option<String>> = holders.iter().map(Holder::mac).collect();
    let one_mac = macs.len() == 1 && macs.iter().all(Option::is_some);
    let apart = together.is_none().then(|| apart(holders));
    let mut finding = if unread.is_empty() && one_mac {
        Finding::new(
            "duplicate_ip",
            first.data.id(),
            address.to_string(),
            format!("{address}/{prefix} is on {on}, with one MAC address"),
        )
        .severity(Severity::Medium)
        .detail(
            "Two devices that clash have an address in common and a MAC address each. With one \
             MAC address as well this is either one device that was entered twice, or a gateway \
             several devices were given on purpose. Nocturne has read no serial number of every \
             one of them that would say which.",
        )
    } else if unread.is_empty() && apart.is_some() {
        Finding::new(
            "duplicate_ip",
            first.data.id(),
            address.to_string(),
            format!(
                "{address}/{prefix} is on {on}, and Nocturne could not tell whether they are on \
                 one network"
            ),
        )
        .severity(Severity::Medium)
        .detail(
            "An address may be used once in every network, and private networks that never meet \
             — one behind each customer's router, one at each branch — often have the same \
             addresses. Where two of these interfaces are on one network after all, whatever \
             reaches the wrong one is silently wrong rather than down.",
        )
    } else if unread.is_empty() {
        Finding::new(
            "duplicate_ip",
            first.data.id(),
            address.to_string(),
            format!("{address}/{prefix} is configured on {on}"),
        )
        .severity(Severity::Critical)
        .detail(
            "Two devices answering for one address give intermittent, direction-dependent \
             failures: ARP caches point at whichever answered last, and anything that reaches the \
             wrong one is silently wrong rather than down. Redundancy protocols and anycast \
             addresses are excluded, so this is a genuine clash.",
        )
    } else {
        let unsure: Vec<&str> = unread.iter().map(|(name, _)| *name).collect();
        Finding::new(
            "duplicate_ip",
            first.data.id(),
            address.to_string(),
            format!(
                "{address}/{prefix} is on {on}, and Nocturne could not read whether {} {} it on \
                 purpose",
                listed(&unsure),
                if unsure.len() == 1 { "shares" } else { "share" }
            ),
        )
        .severity(Severity::Medium)
        .detail(
            "Two devices may have one address on purpose — a redundancy group (HSRP, VRRP, GLBP), \
             an anycast gateway — or by mistake, and then whatever reaches the wrong one is \
             silently wrong rather than down. Nothing Nocturne has read says which of the two \
             this is, so look at it before believing either.",
        )
    };
    for holder in holders {
        let read_at = holder
            .data
            .interfaces
            .as_ref()
            .map_or_else(|| "never".to_string(), |collected| words::utc(collected.at));
        finding = finding.evidence(
            format!("{} {}", holder.data.name(), holder.port.name),
            format!("{address}/{prefix}, read {read_at}"),
        );
    }
    for (name, reason) in &unread {
        finding = finding.evidence(format!("Not known of {name}"), *reason);
    }
    if let Some(together) = together {
        finding = finding.evidence("On one network", together);
    }
    if let Some(apart) = &apart {
        finding = finding.evidence("Perhaps not one network", apart.as_str());
    }
    if one_mac {
        finding = finding.evidence(
            "MAC address",
            format!(
                "{} on every one of them: one device entered twice looks like that",
                first.port.mac
            ),
        );
    }
    for holder in &holders[1..] {
        finding = finding.related(holder.data.id(), holder.data.name(), &holder.port.name);
    }
    finding.suggest(
        Suggestion::text(if one_mac {
            "Open both entries and compare what they say of the device. If it is one, delete the \
             entry you do not want, which changes nothing on the device; if several devices have \
             the address on purpose, dismiss this. Renumber nothing before you know."
        } else if unread.is_empty() && apart.is_some() {
            "Find out whether any two of these interfaces are on one network; giving the \
             devices their site tells Nocturne. If none are, dismiss this; if two are, decide \
             which keeps the address and renumber the other, from a console or a path that does \
             not cross the address being changed."
        } else if unread.is_empty() {
            "Decide which device should keep the address and renumber the other. Do the \
             renumbering from a console or a path that does not cross the address being changed."
        } else {
            "Find out on the devices whether the address belongs to a redundancy group. If it \
             does, dismiss this; if not, decide which device keeps it and renumber the other, \
             from a console or a path that does not cross the address being changed."
        })
        .commands(vec!["show ip interface brief".to_string()]),
    )
}

/// What one router says about an address in its ARP table: the device, the
/// MAC, when it was read, and the MAC as it was printed.
type Sighting<'a> = (&'a DeviceData, String, i64, String);

/// The sightings of an address that can contradict another one.
///
/// Two routers that have one and the same address of their own in the subnet
/// the host is in are not on one network — or they are, and that is the clash,
/// and a finding already. Every customer of a provider has a 192.168.88.10,
/// and none of them is a duplicate of the others'.
fn on_one_network<'s, 'a>(
    address: &str,
    sightings: Vec<&'s Sighting<'a>>,
    own: &BTreeMap<&str, Vec<Cidr>>,
) -> Vec<&'s Sighting<'a>> {
    let Ok(host) = address.parse::<Ipv4Addr>() else {
        return sightings;
    };
    let gateways: Vec<BTreeSet<Ipv4Addr>> = sightings
        .iter()
        .map(|(data, ..)| {
            own.get(data.id())
                .into_iter()
                .flatten()
                .filter(|cidr| cidr.contains(host))
                .map(|cidr| cidr.address)
                .collect()
        })
        .collect();
    sightings
        .iter()
        .enumerate()
        .filter(|(index, (data, ..))| {
            sightings.iter().enumerate().any(|(other, (theirs, ..))| {
                other != *index
                    && (theirs.id() == data.id() || gateways[*index].is_disjoint(&gateways[other]))
            })
        })
        .map(|(_, sighting)| *sighting)
        .collect()
}

/// Two ARP tables of one network, read close together, disagreeing about who
/// holds an address.
fn duplicate_in_arp(
    world: &World,
    devices: &[&DeviceData],
    settings: &Settings,
    report: &mut CheckReport,
) {
    let window = i64::from(settings.thresholds.arp_window_minutes) * 60_000;
    // Every MAC that belongs to a managed device's own interface: a router
    // answering for an address is not a second host.
    let device_macs: HashSet<String> = devices
        .iter()
        .flat_map(|data| data.interface_rows())
        .filter_map(|port| net::normalise_mac(&port.mac))
        .collect();

    let mut seen: BTreeMap<String, Vec<Sighting<'_>>> = BTreeMap::new();
    let mut own: BTreeMap<&str, Vec<Cidr>> = BTreeMap::new();
    for data in devices.iter().copied() {
        let Some(arp) = data.arp.as_ref() else {
            continue;
        };
        let virtuals = data
            .config
            .as_ref()
            .map(net::virtual_addresses)
            .unwrap_or_default();
        own.insert(
            data.id(),
            addresses(data)
                .into_iter()
                .filter(|(port, cidr)| !shared_on_purpose(port, *cidr, &virtuals))
                .map(|(_, cidr)| cidr)
                .collect(),
        );
        for entry in &arp.rows {
            let Ok(address) = entry.ip.parse::<Ipv4Addr>() else {
                continue;
            };
            if !net::is_real_host(address) {
                continue;
            }
            let Some(mac) = net::normalise_mac(&entry.mac) else {
                // `Incomplete`, or a notation we do not read.
                continue;
            };
            if net::virtual_mac(&mac).is_some() || device_macs.contains(&mac) {
                continue;
            }
            seen.entry(entry.ip.clone())
                .or_default()
                .push((data, mac, arp.at, entry.mac.clone()));
        }
    }

    for (address, holders) in seen {
        let distinct: Vec<&Sighting<'_>> = {
            let mut macs: Vec<&Sighting<'_>> = Vec::new();
            for holder in &holders {
                if !macs.iter().any(|(_, mac, _, _)| *mac == holder.1) {
                    macs.push(holder);
                }
            }
            macs
        };
        let distinct = on_one_network(&address, distinct, &own);
        if distinct.len() < 2 {
            continue;
        }
        // Only tables read close together disagree about *now*.
        let newest = distinct.iter().map(|(_, _, at, _)| *at).max().unwrap_or(0);
        let oldest = distinct.iter().map(|(_, _, at, _)| *at).min().unwrap_or(0);
        if newest - oldest > window {
            for (data, ..) in &distinct {
                report.undecided(data.id(), &format!("{address} (ARP)"));
            }
            continue;
        }
        if !distinct.iter().any(|(data, ..)| world.is_target(data.id())) {
            continue;
        }
        let (first, ..) = distinct[0];
        let mut names: Vec<&str> = distinct.iter().map(|(data, ..)| data.name()).collect();
        names.dedup();
        let mut finding = Finding::new(
            "duplicate_ip",
            first.id(),
            format!("{address} (ARP)"),
            format!(
                "{address} is used by {} hosts: {} {} different MAC addresses for it",
                distinct.len(),
                listed(&names),
                if names.len() == 1 { "has" } else { "have" }
            ),
        )
        .severity(Severity::High)
        .detail(
            "Two hosts are using one address: each router learned whichever answered its request \
             last. Virtual MACs belonging to a redundancy group, and MACs belonging to the \
             network devices themselves, are excluded — so these are two real hosts.",
        );
        for (data, _, at, printed) in &distinct {
            finding = finding.evidence(
                format!("Seen by {}", data.name()),
                format!("{address} → {printed} (read {})", words::utc(*at)),
            );
        }
        for (data, ..) in distinct.iter().skip(1) {
            finding = finding.related(data.id(), data.name(), format!("{address} (ARP)"));
        }
        report.found(finding.suggest(
            Suggestion::text(
                "Find both hosts before changing anything: the switch port of each can be found \
                 from the MAC addresses in the evidence. One of them has a static address inside \
                 a DHCP range often enough to be worth checking first.",
            )
            .commands(vec![format!("show ip arp {address}")]),
        ));
    }
}

// ------------------------------------------------------- subnet mask mismatch

/// The two ends of a link do not agree how large their subnet is.
///
/// Look-alike: **secondary addressing**. An interface with several addresses
/// is doing something deliberate, so only ends with exactly one address each
/// are compared. Ends whose addresses do not overlap at all are also left
/// alone — that is a different fault, and p2p links, unnumbered interfaces and
/// /31s make guessing at it unreliable.
pub fn subnet_mask_mismatch(world: &World, _settings: &Settings, report: &mut CheckReport) {
    for link in world.target_links() {
        let (a, a_port, b, b_port) = match link_ends(world, link) {
            Ok(ends) => ends,
            Err(reason) => {
                skip_link(world, report, link, reason);
                continue;
            }
        };
        let one = |port: &Interface| -> Option<Cidr> {
            match port.ipv4.as_slice() {
                [only] => net::parse_cidr(only).filter(|cidr| net::is_real_host(cidr.address)),
                _ => None,
            }
        };
        let (Some(a_cidr), Some(b_cidr)) = (one(a_port), one(b_port)) else {
            nothing_on_link(
                world,
                report,
                link,
                "one end has no address, or more than one (secondary addressing)",
            );
            continue;
        };
        judge_link(world, report, link);
        if a_cidr.prefix == b_cidr.prefix || !a_cidr.overlaps(b_cidr) {
            continue;
        }
        let near_is_a = owner(a.id(), b.id()).0 == a.id();
        let (near, near_port, near_cidr, far, far_port, far_cidr) = if near_is_a {
            (a, a_port, a_cidr, b, b_port, b_cidr)
        } else {
            (b, b_port, b_cidr, a, a_port, a_cidr)
        };
        report.found(
            Finding::new(
                "subnet_mask_mismatch",
                near.id(),
                &near_port.name,
                format!(
                    "{} {} is /{} but {} {} is /{} on the same link",
                    near.name(),
                    near_port.name,
                    near_cidr.prefix,
                    far.name(),
                    far_port.name,
                    far_cidr.prefix
                ),
            )
            .detail(
                "Each end believes a different range of addresses is on the local wire. Traffic \
                 to addresses inside the wider mask but outside the narrower one is sent directly \
                 by one end and via a router by the other, so it works in one direction only.",
            )
            .evidence(
                format!("{} {}", near.name(), near_port.name),
                format!("{near_cidr} (network {})", near_cidr.network_cidr()),
            )
            .evidence(
                format!("{} {}", far.name(), far_port.name),
                format!("{far_cidr} (network {})", far_cidr.network_cidr()),
            )
            .related(far.id(), far.name(), &far_port.name)
            .suggest(
                Suggestion::text(
                    "Decide which prefix length the segment has and correct the other end. \
                     Changing the mask of the interface you are connected through will drop the \
                     session, so do it from the other side or a console.",
                )
                .commands([format!("show ip interface {}", near_port.name)]),
            ),
        );
    }
    no_link_for_the_rest(world, report);
}

// ------------------------------------------------------- overlapping subnets

/// One device with two interfaces in overlapping subnets.
///
/// Look-alikes: **host prefixes** (/32, /31) are loopbacks and point-to-point
/// links and overlap by design, and **two addresses on the same interface**
/// are secondary addressing.
pub fn overlapping_subnets(world: &World, _settings: &Settings, report: &mut CheckReport) {
    for data in world.targets() {
        if data.interfaces.is_none() {
            report.skip(data.id(), "no interface data collected");
            continue;
        }
        let addresses: Vec<(&str, Cidr)> = addresses(data)
            .into_iter()
            .filter(|(_, cidr)| cidr.prefix <= 30)
            .map(|(port, cidr)| (port.name.as_str(), cidr))
            .collect();
        if addresses.len() < 2 {
            report.nothing(data.id(), "fewer than two addressed interfaces");
            continue;
        }
        report.ok(data.id());
        let mut reported: Vec<(String, String)> = Vec::new();
        for (index, (interface, cidr)) in addresses.iter().enumerate() {
            for (other_interface, other) in addresses.iter().skip(index + 1) {
                if interface == other_interface
                    || cidr.network_cidr() == other.network_cidr()
                    || !cidr.overlaps(*other)
                {
                    continue;
                }
                let pair = (interface.to_string(), other_interface.to_string());
                if reported.contains(&pair) {
                    continue;
                }
                reported.push(pair);
                report.found(
                    Finding::new(
                        "overlapping_subnets",
                        data.id(),
                        format!("{interface} / {other_interface}"),
                        format!(
                            "{}: {} and {} are in overlapping subnets ({} and {})",
                            data.name(),
                            interface,
                            other_interface,
                            cidr.network_cidr(),
                            other.network_cidr()
                        ),
                    )
                    .detail(
                        "The device has two local networks that contain some of the same \
                         addresses, so which interface it uses for them depends on the order its \
                         routing table happens to be in. This is usually a typed mask or a \
                         subnet planned twice.",
                    )
                    .evidence(interface.to_string(), format!("{cidr}"))
                    .evidence(other_interface.to_string(), format!("{other}"))
                    .suggest(
                        Suggestion::text(
                            "Work out which of the two subnets was intended and renumber the \
                             other. Check the addressing plan first: the overlap may be the \
                             symptom of two plans.",
                        )
                        .commands(vec!["show ip interface brief".to_string()]),
                    ),
                );
            }
        }
    }
    skip_rest(world, report, "no interface data collected");
}

// --------------------------------------------------------- no default route

/// A routing device with nowhere to send what it has no route for.
///
/// Look-alikes: a **layer-2 switch** has no routing table to miss a default
/// from — it uses `ip default-gateway`, and is excluded; and a **core** device
/// in a default-free core is reported as information only, because that design
/// is deliberate.
pub fn no_default_route(world: &World, _settings: &Settings, report: &mut CheckReport) {
    for data in world.targets() {
        let Some(routes) = data.routes.as_ref() else {
            report.skip(data.id(), "no routing table collected");
            continue;
        };
        if routes.rows.is_empty() {
            report.skip(data.id(), "the collected routing table is empty");
            continue;
        }
        // A switch that uses `ip default-gateway` is not routing at all.
        if let Some(config) = data.config.as_ref()
            && config.has_line_starting("ip default-gateway ")
            && !config.has_line_starting("ip routing")
        {
            report.nothing(
                data.id(),
                "the device is a layer-2 switch (`ip default-gateway`, no `ip routing`)",
            );
            continue;
        }
        report.ok(data.id());
        let has_default = routes.rows.iter().any(|route| {
            let prefix = route.prefix.trim();
            prefix == "0.0.0.0/0" || prefix == "default" || prefix == "0.0.0.0 0.0.0.0"
        });
        if has_default {
            continue;
        }
        let core = data.device.role.eq_ignore_ascii_case("core");
        report.found(
            Finding::new(
                "no_default_route",
                data.id(),
                "0.0.0.0/0",
                format!("{} has no default route", data.name()),
            )
            .severity(if core { Severity::Info } else { Severity::Low })
            .detail(if core {
                "A core device with no default route is often deliberate — a default-free core \
                 relies on specific routes and drops the rest on purpose. Worth confirming, not \
                 worth fixing blindly."
            } else {
                "Anything this device has no specific route for is dropped. On a device that is \
                 not in a default-free core that usually means the static default was lost, or \
                 the protocol that should advertise it is not."
            })
            .evidence("Routes collected", routes.rows.len().to_string())
            .evidence(
                "Protocols seen",
                protocols(routes.rows.iter().map(|route| route.protocol.as_str())),
            )
            .suggest(
                Suggestion::text(
                    "Check whether a default is expected here at all; if it is, find out whether \
                     it was a static route that was removed or an advertisement that stopped \
                     arriving before adding one.",
                )
                .commands(vec!["show ip route 0.0.0.0".to_string()]),
            ),
        );
    }
    skip_rest(world, report, "no routing table collected");
}

fn protocols<'a>(protocols: impl Iterator<Item = &'a str>) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for protocol in protocols {
        let protocol = protocol.trim();
        if !protocol.is_empty() && !seen.contains(&protocol) {
            seen.push(protocol);
        }
    }
    seen.sort_unstable();
    seen.join(", ")
}

#[cfg(test)]
#[path = "l3_tests.rs"]
mod tests;
