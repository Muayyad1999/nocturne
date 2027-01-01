//! What hands out addresses, as the stored configurations say it.
//!
//! A DHCP server's configuration answers what nobody writes down and everybody
//! asks: from where to where does it hand out, which gateway and which name
//! servers do its clients get, for how long. The same file says which VLAN a
//! router's network is in and to whom its DHCP questions are sent on.
//!
//! Like [`crate::taken`] this reads the **grammar** of a configuration and
//! never the make of a device. Two grammars are read to the end: pools with
//! the addresses that are left out of them, and servers with their pool and
//! their network in lists of their own. For a grammar that is not, the range
//! is *not known* ([`Pool::ranges`] is `None`), which is another thing than a
//! server with nothing to hand out. A line of a pool that is not understood is
//! named in [`Pool::not_understood`], by its first words only: what stands
//! behind them may be a secret.

use std::collections::{HashMap, HashSet};

use nocturne_drivers::hier::{ConfigTree, Node, Syntax};

use crate::model::{DhcpRange, Lease, TakenBy};
use crate::net::{self, Addr, Net};
use crate::prefixes;
use crate::taken::{self, Claim, Command, address, addresses, after, words};

const DAY_S: u64 = 24 * 60 * 60;

/// One network a configuration hands out addresses in.
#[derive(Clone, Debug, PartialEq)]
pub struct Pool {
    pub name: String,
    pub net: Net,
    /// From where to where. Empty: only to clients it knows. `None`: this
    /// grammar is not read that far, or a line of the pool narrows it in a way
    /// that is not understood.
    pub ranges: Option<Vec<DhcpRange>>,
    pub gateways: Vec<String>,
    pub dns: Vec<String>,
    pub lease: Lease,
    /// The interface it listens on, where the configuration ties them.
    pub interface: Option<String>,
    pub vrf: Option<String>,
    /// The first words of the lines nobody taught this file.
    pub not_understood: Vec<String>,
}

/// A network one of the device's interfaces is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Lan {
    pub interface: String,
    pub address: Addr,
    pub net: Net,
    pub vlan: Option<u16>,
    /// The name this configuration gives the VLAN.
    pub vlan_name: Option<String>,
    pub shut: bool,
    pub vrf: Option<String>,
    /// Where the DHCP questions that arrive here are sent on to.
    pub relays: Vec<String>,
}

/// Everything about DHCP one configuration says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Handed {
    pub pools: Vec<Pool>,
    pub lans: Vec<Lan>,
    /// Addresses kept for one client each.
    pub fixed: Vec<Claim>,
}

/// Read one configuration. `os_version` is what the device said it runs, and
/// empty where it did not: one grammar means two things by the same line in
/// two of its versions.
pub fn read(tree: &ConfigTree, syntax: Syntax, os_version: &str) -> Handed {
    match syntax {
        Syntax::Ios | Syntax::Vrp => indented(&tree.roots),
        Syntax::Set => set_lines(&tree.roots),
        Syntax::Routeros => commands(&tree.roots, os_version),
        Syntax::Flat => Handed::default(),
    }
}

/// `network A M`, `A/len` and `A /len` are one thing in three spellings.
fn network(words: &[&str]) -> Option<Net> {
    let text = match words {
        [whole, ..] if whole.contains('/') => (*whole).to_string(),
        [base, "mask", mask, ..] => format!("{base} {mask}"),
        [base, mask, ..] if mask.starts_with('/') => format!("{base}{mask}"),
        // Without a length it is anybody's guess how much is meant.
        [base, mask, ..] if address(mask).is_some() => format!("{base} {mask}"),
        _ => return None,
    };
    net::net(text.trim_matches('\''))
        .ok()
        .map(|found| found.net)
}

fn texts(words: &[&str]) -> Vec<String> {
    addresses(words).map(|address| address.text).collect()
}

/// A list without what it has already.
fn add_all(list: &mut Vec<String>, more: Vec<String>) {
    for one in more {
        if !list.contains(&one) {
            list.push(one);
        }
    }
}

// ------------------------------------------------------------ indented blocks

/// The lines of a pool that say nothing about which addresses it hands out,
/// by their first word.
const SAYS_NOTHING: [&str; 24] = [
    "accounting",
    "bootfile",
    "client-identifier",
    "client-name",
    "domain-list",
    "domain-name",
    "exit",
    "hardware-address",
    "import",
    "nbns-list",
    "netbios-name-server",
    "netbios-node-type",
    "netbios-type",
    "next-server",
    "ntp-server",
    "option",
    "override",
    "relay",
    "remark",
    "remember",
    "tftp-server",
    "tftp-server-name",
    "update",
    "utilization",
];

/// An interval taken out of every pool of its VRF.
struct LeftOut {
    vrf: Option<String>,
    from: u128,
    to: u128,
}

fn indented(roots: &[Node]) -> Handed {
    let mut handed = Handed {
        lans: interfaces(roots),
        ..Handed::default()
    };
    // The service is on unless a line says otherwise, and then no pool of the
    // whole device hands out anything.
    let off = roots
        .iter()
        .any(|root| root.text == "no service dhcp" || root.text == "undo dhcp enable");
    let left_out: Vec<LeftOut> = roots.iter().filter_map(excluded).collect();
    for root in roots {
        match words(&root.text).as_slice() {
            ["ip", "dhcp", "pool", name @ ..] if !name.is_empty() => {
                pool(&name.join(" "), root, &left_out, off, &mut handed);
            }
            ["ip", "pool", name @ ..] if !off => {
                global_pool(name.first().copied().unwrap_or_default(), root, &mut handed);
            }
            ["dhcp", "server", ..] if !root.children.is_empty() && !off => {
                subnets(root, &mut handed);
            }
            _ => {}
        }
    }
    handed
}

fn excluded(root: &Node) -> Option<LeftOut> {
    let words = words(&root.text);
    let ["ip", "dhcp", "excluded-address", rest @ ..] = words.as_slice() else {
        return None;
    };
    let (vrf, rest) = match rest {
        ["vrf", vrf, rest @ ..] => (Some((*vrf).to_string()), rest),
        rest => (None, rest),
    };
    let mut found = addresses(rest);
    let from = found.next()?;
    let to = found.next().unwrap_or_else(|| from.clone());
    (from.family == to.family).then_some(LeftOut {
        vrf,
        from: from.value.min(to.value),
        to: to.value.max(from.value),
    })
}

fn pool(name: &str, section: &Node, left_out: &[LeftOut], off: bool, handed: &mut Handed) {
    /// A pool may have a second network, whose clients can have a gateway of
    /// their own.
    struct Part {
        net: Net,
        gateways: Vec<String>,
    }
    let mut parts: Vec<Part> = Vec::new();
    let (mut gateways, mut dns) = (Vec::new(), Vec::new());
    let mut lease = Lease::usual(DAY_S);
    let mut vrf = None;
    let mut not_understood: Vec<String> = Vec::new();
    let mut narrowed = false;
    let mut only_known = false;
    let mut fixed: Vec<Addr> = Vec::new();
    for child in &section.children {
        let words = words(&child.text);
        match words.as_slice() {
            ["network", rest @ ..] => {
                if let Some(net) = network(rest) {
                    let own = child.children.iter().flat_map(|line| {
                        match self::words(&line.text).as_slice() {
                            ["override", "default-router", rest @ ..] => texts(rest),
                            _ => Vec::new(),
                        }
                    });
                    parts.push(Part {
                        net,
                        gateways: own.collect(),
                    });
                } else {
                    not_understood.push("network".to_string());
                }
            }
            ["default-router" | "gateway-list", rest @ ..] => add_all(&mut gateways, texts(rest)),
            ["dns-server" | "dns-list", rest @ ..] => add_all(&mut dns, texts(rest)),
            ["lease", rest @ ..] => match lease_of(rest) {
                Some(found) => lease = found,
                None => not_understood.push("lease".to_string()),
            },
            ["vrf", name, ..] => vrf = Some((*name).to_string()),
            // One address for one client: a pool of its own, or a line of it.
            ["host" | "address", rest @ ..] if rest.first().and_then(|a| address(a)).is_some() => {
                fixed.extend(addresses(rest).take(1));
            }
            ["reserved-only", ..] => only_known = true,
            [first, ..] if SAYS_NOTHING.contains(first) => {}
            [first, rest @ ..] => {
                // `class X` with `address range A B` under it, and whatever
                // else another maker calls it: the pool is smaller than its
                // network, and by how much is not read here.
                let about_ranges = |words: &[&str]| words.iter().any(|word| word.contains("range"));
                narrowed |= *first == "class"
                    || *first == "subnet"
                    || *first == "origin"
                    || about_ranges(&words)
                    || child
                        .children
                        .iter()
                        .any(|line| about_ranges(&self::words(&line.text)));
                let named = match rest.first() {
                    Some(second) if second.chars().all(|c| c.is_ascii_lowercase() || c == '-') => {
                        format!("{first} {second}")
                    }
                    _ => (*first).to_string(),
                };
                add_all(&mut not_understood, vec![named]);
            }
            [] => {}
        }
    }
    handed.fixed.extend(
        fixed
            .into_iter()
            .map(|address| Claim::one(TakenBy::DhcpReserved, address).pool(name)),
    );
    if off {
        return;
    }
    for part in parts {
        // The server never gives away an address it has itself. One that it
        // only shares with another router it would.
        let own = handed
            .lans
            .iter()
            .filter(|lan| lan.vrf == vrf && part.net.contains_addr(&lan.address))
            .map(|lan| (lan.address.value, lan.address.value));
        let holes: Vec<(u128, u128)> = left_out
            .iter()
            .filter(|hole| hole.vrf == vrf)
            .map(|hole| (hole.from, hole.to))
            .chain(own)
            .collect();
        let ranges = if only_known {
            Some(Vec::new())
        } else if narrowed {
            None
        } else {
            Some(
                prefixes::free_ranges(&part.net, &[], &holes, usize::MAX)
                    .into_iter()
                    .map(|run| DhcpRange {
                        start: run.start,
                        end: run.end,
                    })
                    .collect(),
            )
        };
        handed.pools.push(Pool {
            name: taken::bare(name),
            net: part.net,
            ranges,
            gateways: if part.gateways.is_empty() {
                gateways.clone()
            } else {
                part.gateways
            },
            dns: dns.clone(),
            lease,
            interface: None,
            vrf: vrf.clone(),
            not_understood: not_understood.clone(),
        });
    }
}

/// `lease D [H [M]]`, or `lease infinite`.
fn lease_of(words: &[&str]) -> Option<Lease> {
    if words.first() == Some(&"infinite") {
        return Some(Lease::ENDLESS);
    }
    let mut seconds = 0u64;
    for (word, unit) in words.iter().zip([DAY_S, 60 * 60, 60]) {
        seconds += word.parse::<u64>().ok()?.checked_mul(unit)?;
    }
    (seconds > 0).then_some(Lease::stated(seconds))
}

/// `ip pool X` of the other indented family: whom it serves is read, the
/// addresses it leaves out are not.
fn global_pool(name: &str, section: &Node, handed: &mut Handed) {
    let (mut gateways, mut dns, mut nets) = (Vec::new(), Vec::new(), Vec::new());
    for child in &section.children {
        match words(&child.text).as_slice() {
            ["network", rest @ ..] => nets.extend(network(rest)),
            ["gateway-list", rest @ ..] => add_all(&mut gateways, texts(rest)),
            ["dns-list", rest @ ..] => add_all(&mut dns, texts(rest)),
            _ => {}
        }
    }
    handed.pools.extend(nets.into_iter().map(|net| Pool {
        name: taken::bare(name),
        net,
        ranges: None,
        gateways: gateways.clone(),
        dns: dns.clone(),
        lease: Lease::NOT_READ,
        interface: None,
        vrf: None,
        not_understood: Vec::new(),
    }));
}

/// `dhcp server` / `subnet N` / `default-gateway A`.
fn subnets(section: &Node, handed: &mut Handed) {
    for subnet in &section.children {
        let words = words(&subnet.text);
        let ["subnet", rest @ ..] = words.as_slice() else {
            continue;
        };
        let Some(net) = network(rest) else { continue };
        let (mut gateways, mut dns) = (Vec::new(), Vec::new());
        for child in &subnet.children {
            match self::words(&child.text).as_slice() {
                ["default-gateway", rest @ ..] => add_all(&mut gateways, texts(rest)),
                ["dns", "server", rest @ ..] => add_all(&mut dns, texts(rest)),
                _ => {}
            }
        }
        handed.pools.push(Pool {
            name: net.cidr(),
            net,
            ranges: None,
            gateways,
            dns,
            lease: Lease::NOT_READ,
            interface: None,
            vrf: None,
            not_understood: Vec::new(),
        });
    }
}

/// The networks the interfaces are in, with their VLANs and their relays.
fn interfaces(roots: &[Node]) -> Vec<Lan> {
    let mut names: HashMap<u16, String> = HashMap::new();
    for root in roots {
        if let ["vlan", id] = words(&root.text).as_slice()
            && let Ok(id) = id.parse::<u16>()
        {
            for child in &root.children {
                if let Some(name) = child.text.strip_prefix("name ") {
                    names.insert(id, taken::bare(name));
                }
            }
        }
    }
    let mut lans = Vec::new();
    for root in roots {
        let words = words(&root.text);
        let (name, numbered) = match words.as_slice() {
            ["interface", name @ ..] if !name.is_empty() => {
                let name = name.join("");
                let number = vlan_of(&name);
                (words[1..].join(" "), number)
            }
            // A switch that gives the VLAN itself an address.
            ["vlan", id] => (format!("VLAN{id}"), id.parse().ok()),
            _ => continue,
        };
        let mut lan = Lan {
            interface: name,
            address: Addr::new(4, 0),
            net: Net {
                family: 4,
                base: 0,
                len: 0,
            },
            vlan: numbered,
            vlan_name: None,
            shut: false,
            vrf: None,
            relays: Vec::new(),
        };
        let mut nets: Vec<(Addr, Net)> = Vec::new();
        for child in &root.children {
            match self::words(&child.text).as_slice() {
                ["shutdown"] => lan.shut = true,
                ["encapsulation", kind, tag, ..] if kind.eq_ignore_ascii_case("dot1q") => {
                    lan.vlan = tag.parse().ok();
                }
                ["vrf", "forwarding" | "member", vrf, ..]
                | ["ip", "vrf", "forwarding", vrf, ..]
                | ["vrf", vrf] => lan.vrf = Some((*vrf).to_string()),
                ["ip" | "ipv4", "address", rest @ ..] => {
                    let rest = match rest {
                        ["virtual", ..] => continue,
                        rest => rest,
                    };
                    if let (Some(own), Some(net)) =
                        (rest.first().and_then(|word| address(word)), network(rest))
                    {
                        nets.push((own, net));
                    }
                }
                ["ip", "helper-address", rest @ ..]
                | ["ip", "dhcp", "relay", "address", rest @ ..] => {
                    // `vrf X A` and `global A` name whose routing it takes; the
                    // address is the one that is asked.
                    let asked = rest.iter().filter_map(|word| address(word)).take(1);
                    add_all(&mut lan.relays, asked.map(|found| found.text).collect());
                }
                _ => {}
            }
        }
        lan.vlan = lan.vlan.filter(|vlan| (1..=4094).contains(vlan));
        lan.vlan_name = lan.vlan.and_then(|vlan| names.get(&vlan).cloned());
        lans.extend(nets.into_iter().map(|(address, net)| Lan {
            address,
            net,
            ..lan.clone()
        }));
    }
    lans
}

/// The number in `Vlan30`, `Vlanif30`, `VLAN 30`, `ve30`'s like: an interface
/// that *is* a VLAN is called by it.
fn vlan_of(name: &str) -> Option<u16> {
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix("vlan")?;
    rest.trim_start_matches("if")
        .trim_start_matches("-interface")
        .parse()
        .ok()
}

// ------------------------------------------------------------- `set …` lines

fn set_lines(lines: &[Node]) -> Handed {
    let mut handed = Handed::default();
    for line in lines {
        let words = words(&line.text);
        let ["set", rest @ ..] = words.as_slice() else {
            continue;
        };
        if let Some((name, own)) = taken::set_interface(&words) {
            if let Some(text) = after(own, "address")
                && let (Some(address), Some(net)) = (address(text), network(&[text]))
                && net.family == 4
            {
                handed.lans.push(Lan {
                    vlan: after(rest, "vif").and_then(|vif| vif.parse().ok()),
                    interface: name,
                    address,
                    net,
                    vlan_name: None,
                    shut: false,
                    vrf: None,
                    relays: Vec::new(),
                });
            }
            continue;
        }
        let pool = after(rest, "shared-network-name").or_else(|| after(rest, "pool"));
        let served = if rest.contains(&"dhcp-server") {
            after(rest, "subnet")
        } else if rest.contains(&"address-assignment") {
            after(rest, "network")
        } else if rest.contains(&"dhcp") {
            pool
        } else {
            None
        };
        // One network is told on many lines.
        let name = taken::bare(pool.unwrap_or_default());
        let at = match served.and_then(|text| network(&[text])) {
            Some(net) => {
                let known = handed
                    .pools
                    .iter()
                    .position(|pool| pool.name == name && pool.net == net);
                known.unwrap_or_else(|| {
                    handed.pools.push(Pool {
                        name,
                        net,
                        ranges: None,
                        gateways: Vec::new(),
                        dns: Vec::new(),
                        lease: Lease::NOT_READ,
                        interface: None,
                        vrf: None,
                        not_understood: Vec::new(),
                    });
                    handed.pools.len() - 1
                })
            }
            // `… pool STAFF family inet dhcp-attributes router A`.
            None => match handed.pools.iter().position(|pool| pool.name == name) {
                Some(at) if rest.contains(&"dhcp-attributes") => at,
                _ => continue,
            },
        };
        let value = |keys: [&str; 2]| {
            let found = keys.iter().find_map(|key| after(rest, key));
            found.and_then(address).map(|found| found.text)
        };
        let pool = &mut handed.pools[at];
        add_all(
            &mut pool.gateways,
            value(["router", "default-router"]).into_iter().collect(),
        );
        add_all(
            &mut pool.dns,
            value(["name-server", "dns-server"]).into_iter().collect(),
        );
    }
    handed
}

// --------------------------------------------------- `/path/to add key=value`

/// Without a word about it a lease lasts half an hour in this grammar.
const HALF_AN_HOUR_S: u64 = 30 * 60;

fn commands(lines: &[Node], os_version: &str) -> Handed {
    let commands: Vec<Command<'_>> = lines
        .iter()
        .filter_map(|line| taken::command(&line.text))
        .collect();
    let of = |menu: &'static str| {
        commands
            .iter()
            .filter(move |command| command.menu == menu && command.verb == "add")
    };
    // Version 6 adds a server switched off and prints `disabled=no` for one
    // that runs; version 7 adds it switched on and prints `disabled=yes` for
    // one that does not. The line alone does not tell which of them wrote it.
    let born_off = match os_version
        .split('.')
        .next()
        .and_then(|v| v.parse::<u32>().ok())
    {
        Some(major) => Some(major < 7),
        None if commands
            .iter()
            .filter(|command| command.menu.starts_with("/ip dhcp-"))
            .any(|command| command.get("disabled") == Some("no")) =>
        {
            Some(true)
        }
        None => None,
    };
    let runs = |command: &Command<'_>| match command.get("disabled") {
        Some(said) => said != "yes",
        None => born_off != Some(true),
    };

    let mut handed = Handed {
        lans: routed(&commands, &runs),
        ..Handed::default()
    };
    let pools: HashMap<&str, &Command<'_>> = of("/ip pool")
        .filter_map(|command| Some((command.get("name")?, command)))
        .collect();
    let networks: Vec<(Net, &Command<'_>)> = of("/ip dhcp-server network")
        .filter_map(|command| Some((network(&[command.get("address")?])?, command)))
        .collect();

    for server in of("/ip dhcp-server").filter(|command| runs(command)) {
        let interface = server.get("interface").unwrap_or_default();
        let name = server.get("name").unwrap_or(interface);
        let mut not_understood: Vec<String> = Vec::new();
        if born_off.is_none() && server.get("disabled").is_none() {
            not_understood.push("whether the server is switched on".to_string());
        }
        let lease = match server.get("lease-time") {
            None => Lease::usual(HALF_AN_HOUR_S),
            Some(text) => duration(text).unwrap_or_else(|| {
                not_understood.push("lease-time".to_string());
                Lease::NOT_READ
            }),
        };
        let pool_name = server.get("address-pool").unwrap_or("static-only");
        let ranges = match ranges_of(pool_name, &pools) {
            Ok(ranges) => Some(ranges),
            Err(unknown) => {
                add_all(&mut not_understood, vec![unknown]);
                None
            }
        };

        // Each stretch goes to the network it lies in, by the list of networks
        // and otherwise by the address of the interface.
        let here: Vec<Net> = handed
            .lans
            .iter()
            .filter(|lan| lan.interface == interface)
            .map(|lan| lan.net)
            .collect();
        let home = |value: u128| {
            networks
                .iter()
                .map(|(net, _)| *net)
                .filter(|net| net.contains_value(4, value))
                .max_by_key(|net| net.len)
                .or_else(|| {
                    here.iter()
                        .copied()
                        .find(|net| net.contains_value(4, value))
                })
        };
        let mut served: Vec<(Net, Option<Vec<DhcpRange>>)> = Vec::new();
        match &ranges {
            Some(ranges) => {
                for (mut from, to) in ranges.iter().copied() {
                    // One stretch may reach over the end of a network into
                    // the next one.
                    while from <= to {
                        let Some(net) = home(from) else {
                            add_all(
                                &mut not_understood,
                                vec!["a range outside every network it has".to_string()],
                            );
                            break;
                        };
                        // A pool may be written with the address of the whole
                        // network in it, and no client ever gets that one.
                        let (first, last) = net.host_range();
                        let (start, end) = (from.max(first), to.min(last));
                        if start <= end {
                            let range = DhcpRange {
                                start: net::text_of(4, start),
                                end: net::text_of(4, end),
                            };
                            match served.iter_mut().find(|(known, _)| *known == net) {
                                Some((_, Some(list))) => list.push(range),
                                _ => served.push((net, Some(vec![range]))),
                            }
                        }
                        from = net.last() + 1;
                    }
                }
                // To clients it knows and nobody else.
                if ranges.is_empty() {
                    served.extend(here.iter().map(|net| (*net, Some(Vec::new()))));
                }
            }
            None => served.extend(here.iter().map(|net| (*net, None))),
        }
        for (net, ranges) in served {
            let row = networks.iter().find(|(of, _)| *of == net);
            let list = |key: &str| -> Vec<String> {
                let text = row.and_then(|(_, row)| row.get(key)).unwrap_or_default();
                text.split(',')
                    .filter_map(address)
                    .map(|found| found.text)
                    .collect()
            };
            handed.pools.push(Pool {
                name: name.to_string(),
                net,
                ranges,
                gateways: list("gateway"),
                dns: list("dns-server"),
                lease,
                interface: Some(interface.to_string()).filter(|name| !name.is_empty()),
                vrf: None,
                not_understood: not_understood.clone(),
            });
        }
    }

    for fixed in
        of("/ip dhcp-server lease").filter(|command| command.get("disabled") != Some("yes"))
    {
        // `address=` may name a pool instead.
        if let Some(address) = fixed.get("address").and_then(address) {
            let whose = fixed.get("comment").or_else(|| fixed.get("server"));
            handed
                .fixed
                .push(Claim::one(TakenBy::DhcpReserved, address).pool(whose.unwrap_or_default()));
        }
    }
    handed
}

/// The stretches of a pool and of those it goes on with, or the word that was
/// not understood.
fn ranges_of(name: &str, pools: &HashMap<&str, &Command<'_>>) -> Result<Vec<(u128, u128)>, String> {
    if name == "static-only" {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let mut been: HashSet<&str> = HashSet::new();
    let mut next = Some(name);
    while let Some(name) = next.filter(|name| *name != "none") {
        if !been.insert(name) {
            break;
        }
        let Some(pool) = pools.get(name) else {
            return Err("address-pool".to_string());
        };
        for text in pool.get("ranges").unwrap_or_default().split(',') {
            let stretch = match text.split_once('-') {
                Some((from, to)) => address(from).zip(address(to)),
                None if text.contains('/') => network(&[text]).map(|net| {
                    let (from, to) = net.host_range();
                    (Addr::new(4, from), Addr::new(4, to))
                }),
                None => address(text).map(|only| (only.clone(), only)),
            };
            match stretch {
                Some((from, to)) if from.family == 4 && from.value <= to.value => {
                    found.push((from.value, to.value));
                }
                _ => return Err("ranges".to_string()),
            }
        }
        next = pool.get("next-pool");
    }
    Ok(found)
}

/// `1d`, `1h30m`, `00:10:00`, `3d00:00:00`, `1w2d`.
fn duration(text: &str) -> Option<Lease> {
    let (mut seconds, mut number) = (0u64, String::new());
    let (long, clock) = match text.find(':') {
        // The clock begins behind the last letter in front of it.
        Some(colon) => {
            let begins = text[..colon]
                .rfind(|c: char| c.is_ascii_alphabetic())
                .map_or(0, |at| at + 1);
            text.split_at(begins)
        }
        None => (text, ""),
    };
    for c in long.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            'w' => 7 * DAY_S,
            'd' => DAY_S,
            'h' => 60 * 60,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        seconds = seconds.checked_add(number.parse::<u64>().ok()?.checked_mul(unit)?)?;
        number.clear();
    }
    if !number.is_empty() {
        return None;
    }
    if !clock.is_empty() {
        let parts: Vec<u64> = clock
            .split(':')
            .map(|part| part.parse().ok())
            .collect::<Option<_>>()?;
        let [hours, minutes, rest] = parts.as_slice() else {
            return None;
        };
        seconds = seconds.checked_add(hours * 60 * 60 + minutes * 60 + rest)?;
    }
    (seconds > 0).then_some(Lease::stated(seconds))
}

/// The networks of the interfaces, in the lists this grammar keeps them in.
fn routed(commands: &[Command<'_>], runs: &dyn Fn(&Command<'_>) -> bool) -> Vec<Lan> {
    let mut vlans: HashMap<&str, u16> = HashMap::new();
    let mut down: HashSet<&str> = HashSet::new();
    for command in commands {
        if !command.menu.starts_with("/interface") {
            continue;
        }
        let Some(name) = command.get("name").or_else(|| command.get("default-name")) else {
            continue;
        };
        if command.get("disabled") == Some("yes") {
            down.insert(name);
        }
        if command.menu == "/interface vlan"
            && let Some(id) = command.get("vlan-id").and_then(|id| id.parse().ok())
        {
            vlans.insert(name, id);
        }
    }
    let relays = |interface: &str| -> Vec<String> {
        let mut asked = Vec::new();
        for relay in commands.iter().filter(|command| {
            command.menu == "/ip dhcp-relay"
                && command.verb == "add"
                && command.get("interface") == Some(interface)
                && runs(command)
        }) {
            let servers = relay.get("dhcp-server").unwrap_or_default().split(',');
            add_all(
                &mut asked,
                servers
                    .filter_map(address)
                    .map(|found| found.text)
                    .collect(),
            );
        }
        asked
    };
    commands
        .iter()
        .filter(|command| command.menu == "/ip address" && command.verb == "add")
        .filter_map(|command| {
            let (text, interface) = (command.get("address")?, command.get("interface")?);
            let vlan = vlans.get(interface).copied();
            Some(Lan {
                interface: interface.to_string(),
                address: address(text)?,
                // Without a length it is one address, and a network of none.
                net: network(&[text])?,
                vlan,
                // The interface of a VLAN is named by whoever made it, which is
                // the only name a VLAN has here. `vlan10` says nothing more.
                vlan_name: vlan
                    .filter(|id| interface != format!("vlan{id}") && interface != id.to_string())
                    .map(|_| interface.to_string()),
                shut: command.get("disabled") == Some("yes") || down.contains(interface),
                vrf: None,
                relays: relays(interface),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn handed(text: &str, syntax: Syntax) -> Handed {
        read(&ConfigTree::parse(text, syntax), syntax, "")
    }

    /// `name network start-end[,start-end] gateways dns`, a line a pool.
    fn pools(handed: &Handed) -> Vec<String> {
        handed
            .pools
            .iter()
            .map(|pool| {
                let ranges = match &pool.ranges {
                    None => "not-known".to_string(),
                    Some(ranges) if ranges.is_empty() => "only-known-clients".to_string(),
                    Some(ranges) => ranges
                        .iter()
                        .map(|range| format!("{}-{}", range.start, range.end))
                        .collect::<Vec<_>>()
                        .join(","),
                };
                format!(
                    "{} {} {ranges} gw={} dns={}",
                    pool.name,
                    pool.net.cidr(),
                    pool.gateways.join(","),
                    pool.dns.join(",")
                )
            })
            .collect()
    }

    fn lans(handed: &Handed) -> Vec<String> {
        handed
            .lans
            .iter()
            .map(|lan| {
                let vlan = lan.vlan.map(|vlan| format!(" vlan={vlan}"));
                let name = lan.vlan_name.as_ref().map(|name| format!("/{name}"));
                let relays =
                    (!lan.relays.is_empty()).then(|| format!(" to {}", lan.relays.join(",")));
                format!(
                    "{} {} {}{}{}{}{}",
                    lan.interface,
                    lan.address.text,
                    lan.net.cidr(),
                    vlan.unwrap_or_default(),
                    name.unwrap_or_default(),
                    relays.unwrap_or_default(),
                    if lan.shut { " shut" } else { "" },
                )
            })
            .collect()
    }

    // The line forms are those of the vendors' command references; where a
    // configuration was recorded from a router, the test says so.

    #[test]
    fn a_pool_hands_out_its_network_without_what_is_left_out_and_without_the_router() {
        let found = handed(
            "service dhcp\n\
             ip dhcp excluded-address 10.10.10.1 10.10.10.99\n\
             ip dhcp excluded-address 10.10.10.200\n\
             ip dhcp excluded-address 10.10.99.1 10.10.99.50\n!\n\
             ip dhcp pool STAFF\n network 10.10.10.0 255.255.255.0\n default-router 10.10.10.1\n \
             dns-server 10.10.0.53 8.8.8.8\n domain-name hq.example\n lease 0 8\n!\n\
             vlan 10\n name STAFF-PCS\n!\n\
             interface Vlan10\n ip address 10.10.10.250 255.255.255.0\n",
            Syntax::Ios,
        );
        assert_eq!(
            pools(&found),
            [
                "STAFF 10.10.10.0/24 10.10.10.100-10.10.10.199,10.10.10.201-10.10.10.249,\
                 10.10.10.251-10.10.10.254 gw=10.10.10.1 dns=10.10.0.53,8.8.8.8"
            ]
        );
        assert_eq!(found.pools[0].lease, Lease::stated(8 * 60 * 60));
        assert_eq!(found.pools[0].not_understood, Vec::<String>::new());
        assert_eq!(
            lans(&found),
            ["Vlan10 10.10.10.250 10.10.10.0/24 vlan=10/STAFF-PCS"]
        );
    }

    #[test]
    fn how_long_a_lease_lasts_is_said_or_is_what_such_a_router_does_by_itself() {
        let lease = |line: &str| {
            let text = format!("ip dhcp pool P\n network 10.0.0.0 /24\n{line}");
            let pool = handed(&text, Syntax::Ios).pools.remove(0);
            (pool.lease, pool.not_understood)
        };
        let fine = Vec::<String>::new;
        assert_eq!(lease(""), (Lease::usual(DAY_S), fine()));
        assert_eq!(lease(" lease 2 12 30\n"), (Lease::stated(217_800), fine()));
        assert_eq!(lease(" lease infinite\n"), (Lease::ENDLESS, fine()));
        assert_eq!(
            lease(" lease soon\n"),
            (Lease::usual(DAY_S), vec!["lease".to_string()])
        );
    }

    #[test]
    fn a_line_nobody_taught_it_is_named_by_its_first_words_and_guesses_nothing() {
        let found = handed(
            "ip dhcp pool A\n network 10.0.1.0 255.255.255.0\n frobnicate s3cr3t-Word 7\n!\n\
             ip dhcp pool B\n network 10.0.2.0 255.255.255.0\n class PHONES\n  address range 10.0.2.10 10.0.2.20\n!\n\
             ip dhcp pool C\n network 10.0.3.0\n!\n\
             ip dhcp pool D\n network 10.0.4.0 255.255.255.0\n address range 10.0.4.10 10.0.4.20\n",
            Syntax::Ios,
        );
        assert_eq!(
            pools(&found),
            [
                "A 10.0.1.0/24 10.0.1.1-10.0.1.254 gw= dns=",
                "B 10.0.2.0/24 not-known gw= dns=",
                "D 10.0.4.0/24 not-known gw= dns=",
            ],
            "a network without a length is none, and a pool that is narrowed is not the whole"
        );
        let named: Vec<&str> = found
            .pools
            .iter()
            .flat_map(|pool| &pool.not_understood)
            .map(String::as_str)
            .collect();
        assert_eq!(named, ["frobnicate", "class", "address range"]);
    }

    #[test]
    fn a_server_that_is_switched_off_hands_out_nothing_and_still_keeps_an_address() {
        let found = handed(
            "no service dhcp\nip dhcp pool A\n network 10.0.1.0 255.255.255.0\n!\n\
             ip dhcp pool PRINTER\n host 10.0.1.9 255.255.255.0\n client-identifier 01aa.bbcc.ddee.ff\n",
            Syntax::Ios,
        );
        assert_eq!(found.pools, []);
        assert_eq!(found.fixed.len(), 1);
        assert_eq!(found.fixed[0].first.text, "10.0.1.9");
        assert_eq!(found.fixed[0].pool.as_deref(), Some("PRINTER"));
    }

    #[test]
    fn what_is_left_out_in_one_vrf_is_handed_out_in_another() {
        let found = handed(
            "ip dhcp excluded-address vrf RED 10.0.1.1 10.0.1.9\n\
             ip dhcp excluded-address 10.0.1.100 10.0.1.254\n\
             ip dhcp pool RED\n vrf RED\n network 10.0.1.0 255.255.255.0\n!\n\
             ip dhcp pool BLUE\n network 10.0.1.0 255.255.255.0\n!\n\
             interface Vlan5\n vrf forwarding RED\n ip address 10.0.1.20 255.255.255.0\n \
             ip helper-address vrf SHARED 10.9.9.9\n ip helper-address 10.9.9.8\n ip helper-address global 10.9.9.9\n",
            Syntax::Ios,
        );
        assert_eq!(
            pools(&found),
            [
                "RED 10.0.1.0/24 10.0.1.10-10.0.1.19,10.0.1.21-10.0.1.254 gw= dns=",
                "BLUE 10.0.1.0/24 10.0.1.1-10.0.1.99 gw= dns=",
            ]
        );
        assert_eq!(
            lans(&found),
            ["Vlan5 10.0.1.20 10.0.1.0/24 vlan=5 to 10.9.9.9,10.9.9.8"]
        );
    }

    #[test]
    fn a_second_network_of_a_pool_has_a_gateway_of_its_own() {
        let found = handed(
            "ip dhcp pool P\n network 10.0.1.0 255.255.255.252\n \
             network 10.0.2.0 255.255.255.252 secondary\n  override default-router 10.0.2.1\n \
             default-router 10.0.1.1\n\
             interface GigabitEthernet0/0.30\n encapsulation dot1Q 30 native\n shutdown\n \
             ip address 10.0.1.1 255.255.255.252\n ip address 10.0.2.1 255.255.255.252 secondary\n",
            Syntax::Ios,
        );
        assert_eq!(
            pools(&found),
            [
                "P 10.0.1.0/30 10.0.1.2-10.0.1.2 gw=10.0.1.1 dns=",
                "P 10.0.2.0/30 10.0.2.2-10.0.2.2 gw=10.0.2.1 dns=",
            ]
        );
        assert_eq!(
            lans(&found),
            [
                "GigabitEthernet0/0.30 10.0.1.1 10.0.1.0/30 vlan=30 shut",
                "GigabitEthernet0/0.30 10.0.2.1 10.0.2.0/30 vlan=30 shut",
            ]
        );
    }

    #[test]
    fn in_the_other_grammars_the_server_is_known_and_its_range_is_not() {
        let found = handed(
            "dhcp server\n   subnet 10.10.30.0/24\n      range 10.10.30.100 10.10.30.200\n      \
             default-gateway 10.10.30.1\n      dns server 10.10.0.53\n",
            Syntax::Ios,
        );
        assert_eq!(
            pools(&found),
            ["10.10.30.0/24 10.10.30.0/24 not-known gw=10.10.30.1 dns=10.10.0.53"]
        );
        assert_eq!(found.pools[0].lease, Lease::NOT_READ);

        let found = handed(
            "vlan 10\n name staff\n#\nip pool staff\n gateway-list 10.9.10.1\n \
             network 10.9.10.0 mask 255.255.255.0\n excluded-ip-address 10.9.10.2 10.9.10.50\n dns-list 10.9.0.53\n#\n\
             interface Vlanif10\n ip address 10.9.10.1 255.255.255.0\n dhcp select global\n",
            Syntax::Vrp,
        );
        assert_eq!(
            pools(&found),
            ["staff 10.9.10.0/24 not-known gw=10.9.10.1 dns=10.9.0.53"]
        );
        assert_eq!(
            lans(&found),
            ["Vlanif10 10.9.10.1 10.9.10.0/24 vlan=10/staff"]
        );

        let found = handed(
            "set interfaces ge-0/0/6 unit 0 family inet address 10.2.10.1/24\n\
             set interfaces ethernet eth1 vif 20 address '10.3.0.1/24'\n\
             set access address-assignment pool STAFF family inet network 10.2.10.0/24\n\
             set access address-assignment pool STAFF family inet dhcp-attributes router 10.2.10.1\n\
             set service dhcp-server shared-network-name LAN subnet 10.3.0.0/24 default-router '10.3.0.1'\n\
             set service dhcp-server shared-network-name LAN subnet 10.3.0.0/24 name-server '10.3.0.53'\n\
             set system services dhcp pool 10.2.40.0/24 router 10.2.40.1\n",
            Syntax::Set,
        );
        assert_eq!(
            pools(&found),
            [
                "STAFF 10.2.10.0/24 not-known gw=10.2.10.1 dns=",
                "LAN 10.3.0.0/24 not-known gw=10.3.0.1 dns=10.3.0.53",
                "10.2.40.0/24 10.2.40.0/24 not-known gw=10.2.40.1 dns=",
            ]
        );
        assert_eq!(
            lans(&found),
            [
                "ge-0/0/6.0 10.2.10.1 10.2.10.0/24",
                "eth1.20 10.3.0.1 10.3.0.0/24 vlan=20",
            ]
        );
        assert_eq!(handed("auto eth0", Syntax::Flat), Handed::default());
    }

    /// The lines about DHCP of `/export terse` of two routers, each recorded
    /// on 1 January 2027: RouterOS 6.49.17 and 7.16.2, set up alike.
    const SIX: &str = "\
/interface vlan add comment=users interface=bridge1 name=vlan10 vlan-id=10
/interface vlan add interface=bridge1 name=vlan20 vlan-id=20
/ip pool add name=pool10 ranges=10.20.10.100-10.20.10.200
/ip dhcp-server add address-pool=pool10 disabled=no interface=vlan10 name=dhcp10
/ip address add address=10.20.10.1/24 comment=\"users gw\" interface=vlan10 network=10.20.10.0
/ip address add address=10.20.20.1/24 disabled=yes interface=vlan20 network=10.20.20.0
/ip dhcp-server network add address=10.20.10.0/24 dns-server=10.20.10.1 gateway=10.20.10.1
";
    const SEVEN: &str = "\
/interface vlan add comment=users interface=bridge1 name=vlan10 vlan-id=10
/interface vlan add interface=bridge1 name=vlan20 vlan-id=20
/ip pool add name=pool10 ranges=10.20.10.100-10.20.10.200
/ip address add address=10.20.10.1/24 comment=\"users gw\" interface=vlan10 network=10.20.10.0
/ip address add address=10.20.20.1/24 disabled=yes interface=vlan20 network=10.20.20.0
/ip dhcp-server add address-pool=pool10 interface=vlan10 name=dhcp10
/ip dhcp-server network add address=10.20.10.0/24 dns-server=10.20.10.1 gateway=10.20.10.1
";

    #[test]
    fn a_server_recorded_from_both_versions_of_a_router_is_read_alike() {
        for (text, version) in [(SIX, "6.49.17"), (SEVEN, "7.16.2"), (SIX, "")] {
            let tree = ConfigTree::parse(text, Syntax::Routeros);
            let found = read(&tree, Syntax::Routeros, version);
            assert_eq!(
                pools(&found),
                ["dhcp10 10.20.10.0/24 10.20.10.100-10.20.10.200 gw=10.20.10.1 dns=10.20.10.1"],
                "{version}"
            );
            let pool = &found.pools[0];
            assert_eq!(pool.lease, Lease::usual(HALF_AN_HOUR_S));
            assert_eq!(pool.interface.as_deref(), Some("vlan10"));
            assert_eq!(pool.not_understood, Vec::<String>::new());
            assert_eq!(
                lans(&found),
                [
                    "vlan10 10.20.10.1 10.20.10.0/24 vlan=10",
                    "vlan20 10.20.20.1 10.20.20.0/24 vlan=20 shut",
                ]
            );
        }
    }

    #[test]
    fn a_server_without_a_word_about_it_is_off_in_version_six_and_on_in_seven() {
        let tree = ConfigTree::parse(SEVEN, Syntax::Routeros);
        assert_eq!(read(&tree, Syntax::Routeros, "6.49.17").pools, []);
        // Nobody knows the version: it is shown, and what is not known named.
        let pools = read(&tree, Syntax::Routeros, "").pools;
        assert_eq!(
            pools[0].not_understood,
            ["whether the server is switched on"]
        );
        let off = SEVEN.replace(
            "dhcp-server add address-pool",
            "dhcp-server add disabled=yes address-pool",
        );
        let tree = ConfigTree::parse(&off, Syntax::Routeros);
        assert_eq!(read(&tree, Syntax::Routeros, "7.16.2").pools, []);
    }

    #[test]
    fn a_pool_goes_on_in_the_next_one_and_each_stretch_to_its_network() {
        let text = "\
/ip pool add name=a next-pool=b ranges=10.1.1.10-10.1.1.20,10.1.1.30
/ip pool add name=b next-pool=a ranges=10.1.2.128/25,10.1.1.250-10.1.2.5
/ip address add address=10.1.1.1/24 interface=lan network=10.1.1.0
/ip address add address=10.1.2.1/24 interface=lan network=10.1.2.0
/ip dhcp-server add address-pool=a interface=lan lease-time=1d2h name=s1
/ip dhcp-server add interface=lan name=s2 lease-time=00:10:00
/ip dhcp-server add address-pool=gone interface=lan name=s3
/ip dhcp-server network add address=10.1.1.0/24 dns-server=10.1.1.1,1.1.1.1 gateway=10.1.1.1
/ip dhcp-server lease add address=10.1.1.15 comment=printer mac-address=AA:BB:CC:DD:EE:FF server=s1
/ip dhcp-server lease add address=a mac-address=AA:BB:CC:DD:EE:00 server=s1
/ip dhcp-relay add dhcp-server=10.9.9.9,10.9.9.8 interface=lan name=r1
/ip dhcp-relay add dhcp-server=10.9.9.7 disabled=yes interface=lan name=r2
";
        let tree = ConfigTree::parse(text, Syntax::Routeros);
        let found = read(&tree, Syntax::Routeros, "7.16.2");
        assert_eq!(
            pools(&found),
            [
                "s1 10.1.1.0/24 10.1.1.10-10.1.1.20,10.1.1.30-10.1.1.30,10.1.1.250-10.1.1.254 \
                 gw=10.1.1.1 dns=10.1.1.1,1.1.1.1",
                // No row in the list of networks: the interface is in it.
                "s1 10.1.2.0/24 10.1.2.129-10.1.2.254,10.1.2.1-10.1.2.5 gw= dns=",
                "s2 10.1.1.0/24 only-known-clients gw=10.1.1.1 dns=10.1.1.1,1.1.1.1",
                "s2 10.1.2.0/24 only-known-clients gw= dns=",
                "s3 10.1.1.0/24 not-known gw=10.1.1.1 dns=10.1.1.1,1.1.1.1",
                "s3 10.1.2.0/24 not-known gw= dns=",
            ]
        );
        assert_eq!(found.pools[0].lease, Lease::stated(93_600));
        assert_eq!(found.pools[2].lease, Lease::stated(600));
        assert_eq!(found.pools[4].not_understood, ["address-pool"]);
        let fixed: Vec<(&str, Option<&str>)> = found
            .fixed
            .iter()
            .map(|claim| (claim.first.text.as_str(), claim.pool.as_deref()))
            .collect();
        assert_eq!(fixed, [("10.1.1.15", Some("printer"))]);
        assert_eq!(found.lans[0].relays, ["10.9.9.9", "10.9.9.8"]);
    }

    #[test]
    fn a_time_is_read_in_every_way_it_is_printed() {
        let seconds = |text: &str| duration(text).and_then(|lease| lease.seconds);
        assert_eq!(seconds("10m"), Some(600));
        assert_eq!(seconds("1w2d3h4m5s"), Some(788_645));
        assert_eq!(seconds("3d00:00:00"), Some(3 * DAY_S));
        assert_eq!(seconds("01:30:00"), Some(5_400));
        for nonsense in ["", "soon", "10", "1x", "1:2", "0s"] {
            assert_eq!(duration(nonsense), None, "{nonsense}");
        }
    }
}
