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

use crate::model::{DhcpRange, Lease, LeaseFrom, TakenBy};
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
                        let range = DhcpRange {
                            start: net::text_of(4, from),
                            end: net::text_of(4, to.min(net.last())),
                        };
                        match served.iter_mut().find(|(known, _)| *known == net) {
                            Some((_, Some(list))) => list.push(range),
                            _ => served.push((net, Some(vec![range]))),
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
