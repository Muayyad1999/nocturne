//! Addresses that are spoken for and never answer.
//!
//! An address list built from what answers offers the most dangerous addresses
//! of a network as free: the shared address of two routers, because the table
//! that was read is of neither; the gateway a DHCP pool hands out, because
//! somebody mistyped it; the address of an interface that is shut down until
//! tonight; the addresses a router translates to. All of them stand in the
//! devices' configurations, and those are stored. So does every address a
//! router has, which its interface table may have lost: a table read over
//! another protocol can list the interfaces and leave their addresses out.
//!
//! What is read here is the **grammar** of a configuration, never the make of
//! a device: the platform's profile says which grammar its configuration has,
//! and each line form below is looked for in every configuration of that
//! grammar. A line that is not understood says nothing. A device whose
//! configuration is not stored, or has a grammar this file cannot read, is
//! named wherever an answer rests on it ([`missing`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use nocturne_app::inventory::{self, DeviceFilter};
use nocturne_app::model::Transport;
use nocturne_app::store::Store;
use nocturne_app::{App, AppResult, profiles};
use nocturne_drivers::hier::{ConfigTree, Node, Syntax};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::model::{DhcpServed, Observation, Taken, TakenBy};
use crate::net::{self, Addr, Net};
use crate::prefixes::Entry;
use crate::{collected, db};

/// Raised when the reading below learns something, so that configurations
/// that have not changed are read again after an update.
const GRAMMAR: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS ipam_claim (
    id        INTEGER PRIMARY KEY,
    scope     TEXT NOT NULL,
    device_id TEXT NOT NULL,
    family    INTEGER NOT NULL,
    -- A pool is a run of addresses; a single one is a run of one.
    first_key TEXT NOT NULL,
    last_key  TEXT NOT NULL,
    body      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ipam_claim_range ON ipam_claim (scope, family, first_key);
CREATE INDEX IF NOT EXISTS ipam_claim_device ON ipam_claim (device_id);
-- The networks a device hands out addresses in.
CREATE TABLE IF NOT EXISTS ipam_served (
    id        INTEGER PRIMARY KEY,
    scope     TEXT NOT NULL,
    device_id TEXT NOT NULL,
    family    INTEGER NOT NULL,
    first_key TEXT NOT NULL,
    last_key  TEXT NOT NULL,
    body      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS ipam_served_range ON ipam_served (scope, family, first_key);
CREATE INDEX IF NOT EXISTS ipam_served_device ON ipam_served (device_id);
-- Which configuration of each device was read, so that it is read once.
CREATE TABLE IF NOT EXISTS ipam_config_read (
    device_id  TEXT PRIMARY KEY,
    scope      TEXT NOT NULL,
    device     TEXT NOT NULL,
    version_id INTEGER NOT NULL,
    grammar    INTEGER NOT NULL,
    syntax     TEXT NOT NULL,
    taken_at   INTEGER NOT NULL
) WITHOUT ROWID;
";

pub fn init(store: &Store) -> AppResult<()> {
    store.with(|conn| conn.execute_batch(SCHEMA))
}

// ---------------------------------------------------------------- the reading

/// What one configuration says about one address or run of addresses.
#[derive(Clone, Debug, PartialEq)]
pub struct Claim {
    pub why: TakenBy,
    pub first: Addr,
    pub last: Addr,
    pub interface: Option<String>,
    pub group: Option<String>,
    pub pool: Option<String>,
}

impl Claim {
    fn one(why: TakenBy, address: Addr) -> Claim {
        Claim {
            why,
            last: address.clone(),
            first: address,
            interface: None,
            group: None,
            pool: None,
        }
    }

    fn on(mut self, interface: &str) -> Claim {
        self.interface = Some(interface.to_string());
        self
    }

    fn group(mut self, group: &str) -> Claim {
        self.group = Some(group.to_string());
        self
    }

    fn pool(mut self, pool: &str) -> Claim {
        self.pool = Some(pool.trim_matches('"').to_string());
        self
    }
}

/// Every address a configuration speaks for without anything answering on it.
///
/// `None` for a grammar this cannot read, which is not the same as a
/// configuration that speaks for nothing.
pub fn read(tree: &ConfigTree, syntax: Syntax) -> Option<Vec<Claim>> {
    let mut claims = Vec::new();
    match syntax {
        Syntax::Ios | Syntax::Vrp => {
            for section in &tree.roots {
                indented(section, &mut claims);
            }
        }
        Syntax::Set => set_lines(&tree.roots, &mut claims),
        Syntax::Routeros => routeros_lines(&tree.roots, &mut claims),
        Syntax::Flat => return None,
    }
    let mut seen: HashSet<String> = HashSet::new();
    claims.retain(|claim| seen.insert(format!("{claim:?}")));
    Some(claims)
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// An address, alone or with a length behind it. Everything else is a word.
fn address(word: &str) -> Option<Addr> {
    let word = word.trim_matches(|c| c == '"' || c == ',' || c == ';');
    let bare = word.split('/').next().unwrap_or(word);
    let looks_right = bare.contains(':') || bare.split('.').count() == 4;
    if !looks_right {
        return None;
    }
    let found = net::addr(bare).ok()?;
    // An unset address, not an address.
    (found.value != 0).then_some(found)
}

/// The addresses at the start of `rest`, up to the first word that is none.
fn addresses<'a>(rest: &'a [&'a str]) -> impl Iterator<Item = Addr> + 'a {
    rest.iter().map_while(|word| address(word))
}

// ------------------------------------------------------------ indented blocks

fn indented(section: &Node, claims: &mut Vec<Claim>) {
    let words = words(&section.text);
    match words.as_slice() {
        ["interface", name @ ..] if !name.is_empty() => {
            interface(section, &name.join(" "), claims);
        }
        // An access switch that numbers its VLANs instead of naming an
        // interface for each: `vlan 10` holds the address itself.
        ["vlan", id] if id.chars().all(|c| c.is_ascii_digit()) => {
            interface(section, &format!("VLAN{id}"), claims);
        }
        // `router hsrp` / `interface X` / `address-family ipv4` / `hsrp 1` /
        // `address A`: the group stands apart from the interface it is on.
        ["router", "hsrp" | "vrrp"] => {
            for child in &section.children {
                let name = child.text.split_whitespace().skip(1).collect::<Vec<_>>();
                if child.text.starts_with("interface ") {
                    groups(child, &name.join(" "), None, claims);
                }
            }
        }
        ["ip", "dhcp", "pool", name @ ..] | ["ip", "pool", name @ ..] => {
            let name = name.join(" ");
            for child in &section.children {
                let words = self::words(&child.text);
                if let ["default-router" | "gateway-list", rest @ ..] = words.as_slice() {
                    claims.extend(
                        addresses(rest)
                            .map(|gateway| Claim::one(TakenBy::DhcpGateway, gateway).pool(&name)),
                    );
                }
            }
        }
        // `dhcp server` / `subnet N` / `default-gateway A`.
        ["dhcp", "server", ..] => {
            for subnet in &section.children {
                for child in &subnet.children {
                    let words = self::words(&child.text);
                    if let ["default-gateway", rest @ ..] = words.as_slice() {
                        let pool = subnet.text.split_whitespace().last().unwrap_or_default();
                        claims.extend(
                            addresses(rest).map(|gateway| {
                                Claim::one(TakenBy::DhcpGateway, gateway).pool(pool)
                            }),
                        );
                    }
                }
            }
        }
        ["ip", "nat", "pool", name, rest @ ..] => nat_pool(name, rest, &section.children, claims),
        ["nat", "address-group", name, rest @ ..] => {
            nat_pool(name, rest, &section.children, claims);
        }
        // The address on the far side of a fixed translation is the last one
        // of the line, whichever way the line translates.
        [
            "ip",
            "nat",
            "inside" | "outside",
            "source",
            "static",
            rest @ ..,
        ] => {
            fixed_translation(rest, claims);
        }
        _ => {}
    }
}

fn interface(section: &Node, name: &str, claims: &mut Vec<Claim>) {
    let has = |line: &str| section.children.iter().any(|child| child.text == line);
    let shut = has("shutdown");
    // Every router of the group answers with the same address and MAC.
    let everywhere = has("fabric forwarding mode anycast-gateway");
    for child in &section.children {
        let words = words(&child.text);
        match words.as_slice() {
            ["ip" | "ipv6", "virtual-router", "address", rest @ ..]
            | ["ip" | "ipv6", "address", "virtual", rest @ ..] => {
                claims.extend(
                    addresses(rest)
                        .take(1)
                        .map(|address| Claim::one(TakenBy::Anycast, address).on(name)),
                );
            }
            ["ip" | "ipv4" | "ipv6", "address", rest @ ..] => {
                let why = if everywhere {
                    TakenBy::Anycast
                } else if shut {
                    TakenBy::ShutInterface
                } else {
                    TakenBy::Configured
                };
                claims.extend(
                    addresses(rest)
                        .take(1)
                        .map(|address| Claim::one(why, address).on(name)),
                );
            }
            _ => {}
        }
    }
    groups(section, name, None, claims);
}

/// Redundancy groups under an interface, on one line (`standby 30 ip A`) or as
/// a block of their own (`hsrp 30` / `ip A`).
fn groups(
    section: &Node,
    interface: &str,
    inside: Option<(TakenBy, String)>,
    claims: &mut Vec<Claim>,
) {
    for child in &section.children {
        let words = words(&child.text);
        let protocol = match words.first() {
            Some(&"standby") | Some(&"hsrp") => Some(TakenBy::Hsrp),
            Some(&"vrrp") | Some(&"vrrpv3") | Some(&"vrrp6") => Some(TakenBy::Vrrp),
            Some(&"glbp") => Some(TakenBy::Glbp),
            _ => None,
        };
        if let Some(why) = protocol {
            let group = words
                .iter()
                .skip(1)
                .take(2)
                .find(|word| word.chars().all(|c| c.is_ascii_digit()))
                // `standby ip A` is group 0.
                .copied()
                .unwrap_or("0");
            let at = words
                .iter()
                .position(|word| matches!(*word, "ip" | "ipv4" | "ipv6" | "virtual-ip"));
            if let Some(at) = at
                && let Some(address) = words.get(at + 1).and_then(|word| address(word))
            {
                claims.push(Claim::one(why, address).on(interface).group(group));
            }
            groups(child, interface, Some((why, group.to_string())), claims);
            continue;
        }
        match (&inside, words.as_slice()) {
            (Some((why, group)), ["ip" | "address" | "virtual-ip-address", rest @ ..]) => {
                claims.extend(
                    addresses(rest)
                        .take(1)
                        .map(|address| Claim::one(*why, address).on(interface).group(group)),
                );
            }
            // `address-family ipv4` between the interface and its groups.
            _ if !child.children.is_empty() => {
                groups(child, interface, inside.clone(), claims);
            }
            _ => {}
        }
    }
}

fn nat_pool(name: &str, rest: &[&str], children: &[Node], claims: &mut Vec<Claim>) {
    // A rotary pool lists the servers behind the router, and those answer.
    if rest.contains(&"rotary")
        || children
            .iter()
            .any(|child| child.text.starts_with("type rotary"))
    {
        return;
    }
    let mut run = |words: &[&str]| {
        if let [first, last, ..] = words
            && let (Some(first), Some(last)) = (address(first), address(last))
            && first.family == last.family
            && first.value <= last.value
        {
            claims.push(Claim {
                last,
                ..Claim::one(TakenBy::NatPool, first).pool(name)
            });
        }
    };
    run(rest);
    for child in children {
        let words = words(&child.text);
        match words.as_slice() {
            ["address", rest @ ..] | ["section", _, rest @ ..] => run(rest),
            _ => {}
        }
    }
}

fn fixed_translation(rest: &[&str], claims: &mut Vec<Claim>) {
    let (whole_network, rest) = match rest {
        ["network", rest @ ..] => (true, rest),
        rest => (false, rest),
    };
    let found: Vec<Addr> = rest.iter().filter_map(|word| address(word)).collect();
    // Two addresses are a translation. One is a translation to whatever an
    // interface has, which is that interface's address and seen there.
    let [_, far, ..] = found.as_slice() else {
        return;
    };
    if !whole_network {
        claims.push(Claim::one(TakenBy::StaticNat, far.clone()));
        return;
    }
    let mask = rest
        .iter()
        .find(|word| word.starts_with('/'))
        .copied()
        .or_else(|| rest.get(2).copied());
    if let Some(mask) = mask
        && let Ok(block) = net::net(&format!(
            "{}{}{mask}",
            far.text,
            if mask.starts_with('/') { "" } else { " " }
        ))
    {
        claims.push(Claim {
            last: Addr::new(block.net.family, block.net.last()),
            ..Claim::one(
                TakenBy::StaticNat,
                Addr::new(block.net.family, block.net.base),
            )
        });
    }
}

// ------------------------------------------------------------- `set …` lines

/// The word behind `key`, wherever it stands in the line.
fn after<'a>(words: &[&'a str], key: &str) -> Option<&'a str> {
    words
        .iter()
        .position(|word| *word == key)
        .and_then(|at| words.get(at + 1))
        .copied()
}

fn set_lines(lines: &[Node], claims: &mut Vec<Claim>) {
    // `disable` stands on a line of its own, before or after the addresses.
    let mut down: HashSet<String> = HashSet::new();
    for line in lines {
        let words = words(&line.text);
        if words.first() == Some(&"set")
            && words.last() == Some(&"disable")
            && let Some((name, rest)) = set_interface(&words)
            && matches!(rest, ["disable"])
        {
            down.insert(name);
        }
    }
    for line in lines {
        let words = words(&line.text);
        if words.first() != Some(&"set") {
            continue;
        }
        if let Some((name, rest)) = set_interface(&words) {
            if let Some(shared) = after(rest, "virtual-gateway-address").and_then(address) {
                claims.push(Claim::one(TakenBy::Anycast, shared).on(&name));
                continue;
            }
            if let Some(shared) = after(rest, "virtual-address").and_then(address) {
                let group = after(rest, "vrrp-group")
                    .or_else(|| after(rest, "vrrp-inet6-group"))
                    .or_else(|| after(rest, "vrrp-group-id"))
                    .unwrap_or("0");
                claims.push(
                    Claim::one(TakenBy::Vrrp, shared)
                        .on(&name)
                        .group(group.trim_matches('\'')),
                );
                continue;
            }
            // The interface, or the unit of it, that carries the address.
            let physical = name.split('.').next().unwrap_or(&name).to_string();
            if let Some(own) = after(rest, "address").and_then(quoted_address) {
                let why = if down.contains(&name) || down.contains(&physical) {
                    TakenBy::ShutInterface
                } else {
                    TakenBy::Configured
                };
                claims.push(Claim::one(why, own).on(&name));
            }
            continue;
        }
        if let [
            "set",
            "high-availability",
            "vrrp",
            "group",
            group,
            rest @ ..,
        ] = words.as_slice()
        {
            if let Some(shared) = after(rest, "virtual-address")
                .or_else(|| after(rest, "address"))
                .and_then(quoted_address)
            {
                claims.push(Claim::one(TakenBy::Vrrp, shared).group(group));
            }
            continue;
        }
        let pool = after(&words, "pool")
            .or_else(|| after(&words, "shared-network-name"))
            .unwrap_or_default();
        let dhcp = words.contains(&"dhcp-attributes")
            || words.contains(&"dhcp")
            || words.contains(&"dhcp-server");
        if dhcp {
            if let Some(gateway) = after(&words, "router")
                .or_else(|| after(&words, "default-router"))
                .and_then(quoted_address)
            {
                claims.push(Claim::one(TakenBy::DhcpGateway, gateway).pool(pool));
            }
            continue;
        }
        if !words.contains(&"nat") {
            continue;
        }
        if words.contains(&"pool") {
            set_pool(&words, pool, claims);
        } else if (words.contains(&"static") || words.contains(&"destination"))
            && let Some(outside) = after(&words, "destination-address")
            && outside.ends_with("/32")
            && let Some(outside) = address(outside)
        {
            claims.push(Claim::one(TakenBy::StaticNat, outside));
        }
    }
}

fn quoted_address(word: &str) -> Option<Addr> {
    address(word.trim_matches('\''))
}

/// `set interfaces NAME …`, `set interfaces NAME unit 10 …`, `set interfaces
/// ethernet eth0 vif 10 …`: the name a person calls it, and the rest.
fn set_interface<'a, 'b>(words: &'b [&'a str]) -> Option<(String, &'b [&'a str])> {
    let ["set", "interfaces", name, rest @ ..] = words else {
        return None;
    };
    const KINDS: [&str; 6] = [
        "ethernet", "bonding", "bridge", "loopback", "dummy", "tunnel",
    ];
    let (name, rest) = match rest {
        [second, rest @ ..] if KINDS.contains(name) => (*second, rest),
        rest => (*name, rest),
    };
    Some(match rest {
        ["unit" | "vif", unit, rest @ ..] => (format!("{name}.{unit}"), rest),
        rest => (name.to_string(), rest),
    })
}

/// `… pool P address A/32`, `… address A/32 to B/32`, `… address-range low A
/// high B`.
fn set_pool(words: &[&str], pool: &str, claims: &mut Vec<Claim>) {
    let run = match words {
        [.., "address", first, "to", last] => address(first).zip(address(last)),
        [.., "address-range", "low", first, "high", last] => address(first).zip(address(last)),
        [.., "address", block] => net::net(block).ok().map(|block| {
            (
                Addr::new(block.net.family, block.net.base),
                Addr::new(block.net.family, block.net.last()),
            )
        }),
        _ => None,
    };
    // A pool of a destination translation lists the servers behind it.
    if words.contains(&"destination") {
        return;
    }
    if let Some((first, last)) = run
        && first.family == last.family
        && first.value <= last.value
    {
        claims.push(Claim {
            last,
            ..Claim::one(TakenBy::NatPool, first).pool(pool)
        });
    }
}

// --------------------------------------------------- `/path/to add key=value`

/// One line of a terse export: the menu, the verb, and the values.
struct Command<'a> {
    menu: String,
    verb: &'a str,
    values: HashMap<&'a str, String>,
}

/// Split on spaces that are not inside quotes.
fn tokens(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut quoted, mut escaped) = (None, false, false);
    for (at, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '"' => {
                quoted = !quoted;
                start.get_or_insert(at);
            }
            c if c.is_whitespace() && !quoted => {
                if let Some(from) = start.take() {
                    out.push(&line[from..at]);
                }
            }
            _ => {
                start.get_or_insert(at);
            }
        }
    }
    if let Some(from) = start {
        out.push(&line[from..]);
    }
    out
}

fn command(line: &str) -> Option<Command<'_>> {
    let tokens = tokens(line);
    let verb = tokens
        .iter()
        .position(|token| matches!(*token, "add" | "set"))?;
    let menu = tokens[..verb].join(" ");
    let mut values = HashMap::new();
    for token in &tokens[verb + 1..] {
        // `[ find default-name=ether1 ]` names its row the same way a value
        // is written, and the name is what is wanted of it.
        if let Some((key, value)) = token.trim_end_matches(']').split_once('=') {
            values
                .entry(key.trim_start_matches('['))
                .or_insert_with(|| value.trim_matches('"').to_string());
        }
    }
    Some(Command {
        menu,
        verb: tokens[verb],
        values,
    })
}

fn routeros_lines(lines: &[Node], claims: &mut Vec<Claim>) {
    let commands: Vec<Command<'_>> = lines
        .iter()
        .filter_map(|line| command(&line.text))
        .collect();
    let off = |command: &Command<'_>| {
        command
            .values
            .get("disabled")
            .is_some_and(|value| value == "yes")
    };
    // Interfaces that are switched off, by the name the addresses use.
    let mut down: HashSet<&str> = HashSet::new();
    // The groups, by the name of the interface that stands for each.
    let mut groups: HashMap<&str, (&str, &str)> = HashMap::new();
    for command in &commands {
        if !command.menu.starts_with("/interface") {
            continue;
        }
        let name = command
            .values
            .get("name")
            .or_else(|| command.values.get("default-name"));
        let Some(name) = name else { continue };
        if off(command) {
            down.insert(name);
        }
        if command.menu == "/interface vrrp" && command.verb == "add" {
            groups.insert(
                name,
                (
                    command.values.get("vrid").map_or("1", String::as_str),
                    command.values.get("interface").map_or("", String::as_str),
                ),
            );
        }
    }
    for command in &commands {
        if command.verb != "add" {
            continue;
        }
        let value = |key: &str| command.values.get(key).map(String::as_str);
        match command.menu.as_str() {
            "/ip address" | "/ipv6 address" => {
                let (Some(own), Some(interface)) =
                    (value("address").and_then(address), value("interface"))
                else {
                    continue;
                };
                if let Some((group, on)) = groups.get(interface) {
                    let on = if on.is_empty() { interface } else { on };
                    claims.push(Claim::one(TakenBy::Vrrp, own).on(on).group(group));
                } else {
                    let why = if off(command) || down.contains(interface) {
                        TakenBy::ShutInterface
                    } else {
                        TakenBy::Configured
                    };
                    claims.push(Claim::one(why, own).on(interface));
                }
            }
            "/ip dhcp-server network" => {
                let pool = value("comment")
                    .or_else(|| value("address"))
                    .unwrap_or_default();
                for gateway in value("gateway").unwrap_or_default().split(',') {
                    if let Some(gateway) = address(gateway) {
                        claims.push(Claim::one(TakenBy::DhcpGateway, gateway).pool(pool));
                    }
                }
            }
            "/ip firewall nat" if !off(command) => routeros_nat(&value, claims),
            _ => {}
        }
    }
}

fn routeros_nat<'a>(value: &dyn Fn(&str) -> Option<&'a str>, claims: &mut Vec<Claim>) {
    let run = |text: &str| -> Option<(Addr, Addr)> {
        if let Some((first, last)) = text.split_once('-') {
            return address(first).zip(address(last));
        }
        if text.contains('/') {
            let block = net::net(text).ok()?.net;
            return Some((
                Addr::new(block.family, block.base),
                Addr::new(block.family, block.last()),
            ));
        }
        address(text).map(|only| (only.clone(), only))
    };
    match value("action") {
        // What is sent out carries these as its source.
        Some("src-nat" | "netmap" | "same") if value("chain") == Some("srcnat") => {
            if let Some((first, last)) = value("to-addresses").and_then(run)
                && first.value <= last.value
            {
                claims.push(Claim {
                    last,
                    ..Claim::one(TakenBy::NatPool, first).pool(value("comment").unwrap_or_default())
                });
            }
        }
        // What comes in for this address goes to somebody behind the router.
        Some("dst-nat" | "netmap") => {
            if let Some(outside) = value("dst-address")
                && !outside.contains(['-', '!'])
                && (!outside.contains('/') || outside.ends_with("/32"))
                && let Some(outside) = address(outside)
            {
                claims.push(Claim::one(TakenBy::StaticNat, outside));
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------ who serves DHCP

/// The networks a configuration hands out addresses in, each with the name of
/// its pool.
pub fn served(tree: &ConfigTree, syntax: Syntax) -> Vec<(String, Net)> {
    let mut found: Vec<(String, Net)> = Vec::new();
    let mut told: HashSet<(String, String)> = HashSet::new();
    let mut add = |pool: &str, network: &str| {
        // Without a length behind it, it is anybody's guess how much is meant.
        let whole = network.contains('/') || network.contains(' ');
        if whole && let Ok(block) = net::net(network) {
            // `set` grammars name one network on many lines.
            let pool = pool.trim_matches(['"', '\'']).to_string();
            if told.insert((pool.clone(), block.net.cidr())) {
                found.push((pool, block.net));
            }
        }
    };
    for root in &tree.roots {
        let line = words(&root.text);
        match (syntax, line.as_slice()) {
            (
                Syntax::Ios | Syntax::Vrp,
                ["ip", "dhcp", "pool", name @ ..] | ["ip", "pool", name @ ..],
            ) => {
                for child in &root.children {
                    match words(&child.text).as_slice() {
                        ["network", base, "mask", mask, ..] => {
                            add(&name.join(" "), &format!("{base} {mask}"));
                        }
                        ["network", network] => add(&name.join(" "), network),
                        ["network", base, mask, ..] if mask.starts_with('/') => {
                            add(&name.join(" "), &format!("{base}{mask}"));
                        }
                        ["network", base, mask, ..] => {
                            add(&name.join(" "), &format!("{base} {mask}"));
                        }
                        _ => {}
                    }
                }
            }
            (Syntax::Ios | Syntax::Vrp, ["dhcp", "server", ..]) => {
                for child in &root.children {
                    if let ["subnet", network, ..] = words(&child.text).as_slice() {
                        add(network, network);
                    }
                }
            }
            (Syntax::Set, ["set", rest @ ..]) => {
                let pool = after(rest, "shared-network-name").or_else(|| after(rest, "pool"));
                let network = if rest.contains(&"dhcp-server") {
                    after(rest, "subnet")
                } else if rest.contains(&"address-assignment") {
                    after(rest, "network")
                } else if rest.contains(&"dhcp") {
                    pool
                } else {
                    None
                };
                if let Some(network) = network {
                    let network = network.trim_matches('\'');
                    add(pool.unwrap_or_default(), network);
                }
            }
            (Syntax::Routeros, _) => {
                if let Some(command) = command(&root.text)
                    && command.menu == "/ip dhcp-server network"
                    && command.verb == "add"
                    && let Some(network) = command.values.get("address")
                {
                    add(command.values.get("comment").unwrap_or(network), network);
                }
            }
            _ => {}
        }
    }
    found
}

// ----------------------------------------------------------- the words for it

/// One sentence a person can act on, without a method, an id or a time in it.
fn says(taken: &Taken) -> String {
    let device = taken.device.as_deref().unwrap_or("a device");
    let place = match &taken.interface {
        Some(interface) if !interface.is_empty() => format!("{device} ({interface})"),
        _ => device.to_string(),
    };
    let named = |what: &str| match taken.pool.as_deref() {
        Some(pool) if !pool.is_empty() => format!("{what} {pool}"),
        _ => what.to_string(),
    };
    let group = |protocol: &str| match &taken.group {
        Some(group) => format!("the shared {protocol} address of group {group} on {place}"),
        None => format!("the shared {protocol} address on {place}"),
    };
    match taken.why {
        TakenBy::Hsrp => group("HSRP"),
        TakenBy::Vrrp => group("VRRP"),
        TakenBy::Glbp => group("GLBP"),
        TakenBy::Anycast => format!("the shared gateway address on {place}"),
        TakenBy::DhcpGateway => {
            format!(
                "the gateway that {} on {device} hands out",
                named("the DHCP pool")
            )
        }
        TakenBy::Configured => format!("configured on {place}"),
        TakenBy::ShutInterface => format!("configured on {place}, which is shut down"),
        TakenBy::NatPool => format!("in {} of {device}", named("the NAT pool")),
        TakenBy::StaticNat => format!("the outside address of a fixed translation on {device}"),
        TakenBy::PlannedGateway => "the gateway this block is planned with".to_string(),
    }
}

/// The gateway a block documents is as taken as one that is configured, and
/// is said the same way.
pub fn planned_gateway(gateway: &Addr) -> Taken {
    let mut taken = Taken {
        why: TakenBy::PlannedGateway,
        first: gateway.text.clone(),
        last: gateway.text.clone(),
        device_id: None,
        device: None,
        interface: None,
        group: None,
        pool: None,
        read_at: None,
        says: String::new(),
    };
    taken.says = says(&taken);
    taken
}

impl Taken {
    /// Several devices share it on purpose, so several MACs may answer for it.
    pub fn is_shared(&self) -> bool {
        matches!(
            self.why,
            TakenBy::Hsrp | TakenBy::Vrrp | TakenBy::Glbp | TakenBy::Anycast
        )
    }
}

// ----------------------------------------------------------------- the store

/// What is known about the configuration of one device.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Missing {
    pub device_id: String,
    pub device: String,
    /// Why nothing it is configured with can be taken into account.
    pub reason: String,
    /// Whether a backup of its configuration would tell. An end host has none
    /// to store, and nobody should be sent to look for one.
    pub can_be_stored: bool,
}

fn name_of(syntax: Syntax) -> &'static str {
    match syntax {
        Syntax::Ios => "ios",
        Syntax::Vrp => "vrp",
        Syntax::Set => "set",
        Syntax::Routeros => "routeros",
        Syntax::Flat => "flat",
    }
}

/// Read the stored configurations that were not read yet, of these devices or
/// of all of them. Answers with whether anything changed.
pub fn refresh(app: &App, device_ids: &[String]) -> AppResult<bool> {
    let store = app.store();
    let mut known: BTreeMap<String, (i64, i64, String, String)> = store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT device_id, version_id, grammar, syntax, device FROM ipam_config_read",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get(0)?,
                (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
            ))
        })?;
        rows.collect()
    })?;
    let mut syntaxes: HashMap<String, Syntax> = HashMap::new();
    let mut changed = false;
    for row in inventory::list(app, &DeviceFilter::default())? {
        let device = &row.device;
        let before = known.remove(&device.id);
        if !device_ids.is_empty() && !device_ids.contains(&device.id) {
            continue;
        }
        let Some(version) = store.config_latest(&device.id, "running")? else {
            if before.is_some() {
                forget(store, &device.id)?;
                changed = true;
            }
            continue;
        };
        let device_type = collected::device_type(&row);
        let syntax = *syntaxes.entry(device_type.to_string()).or_insert_with(|| {
            profiles::platform(app, device_type)
                .map(|platform| platform.profile.config.syntax)
                .unwrap_or(Syntax::Flat)
        });
        if before.is_some_and(|(id, grammar, read_as, name)| {
            id == version.id
                && grammar == GRAMMAR
                && read_as == name_of(syntax)
                && name == device.name
        }) {
            continue;
        }
        let (_, text) = store.config_get(version.id)?;
        let tree = ConfigTree::parse(&text, syntax);
        let claims = read(&tree, syntax).unwrap_or_default();
        let serves = served(&tree, syntax);
        let scope = collected::scope_of(device);
        store.transaction(|tx| {
            forget_claims(tx, "device_id", &device.id)?;
            let mut insert = tx.prepare_cached(
                "INSERT INTO ipam_claim (scope, device_id, family, first_key, last_key, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for claim in &claims {
                let mut taken = Taken {
                    why: claim.why,
                    first: claim.first.text.clone(),
                    last: claim.last.text.clone(),
                    device_id: Some(device.id.clone()),
                    device: Some(device.name.clone()),
                    interface: claim.interface.clone(),
                    group: claim.group.clone(),
                    pool: claim.pool.clone().filter(|pool| !pool.is_empty()),
                    read_at: Some(version.taken_at),
                    says: String::new(),
                };
                taken.says = says(&taken);
                let body = serde_json::to_string(&taken)
                    .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
                insert.execute(params![
                    scope,
                    device.id,
                    claim.first.family,
                    claim.first.key(),
                    claim.last.key(),
                    body
                ])?;
            }
            let mut insert = tx.prepare_cached(
                "INSERT INTO ipam_served (scope, device_id, family, first_key, last_key, body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for (pool, block) in &serves {
                let served = DhcpServed {
                    device_id: device.id.clone(),
                    device: device.name.clone(),
                    pool: Some(pool.clone()).filter(|pool| !pool.is_empty()),
                    cidr: block.cidr(),
                    read_at: version.taken_at,
                };
                let body = serde_json::to_string(&served)
                    .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
                insert.execute(params![
                    scope,
                    device.id,
                    block.family,
                    block.key(),
                    block.last_key(),
                    body
                ])?;
            }
            tx.execute(
                "INSERT OR REPLACE INTO ipam_config_read
                     (device_id, scope, device, version_id, grammar, syntax, taken_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    device.id,
                    scope,
                    device.name,
                    version.id,
                    GRAMMAR,
                    name_of(syntax),
                    version.taken_at
                ],
            )?;
            Ok(())
        })?;
        changed = true;
    }
    // What is left over belongs to devices the inventory no longer has.
    for device_id in known.keys() {
        forget(store, device_id)?;
        changed = true;
    }
    Ok(changed)
}

/// What was read out of configurations, where this column has this value.
fn forget_claims(conn: &Connection, column: &'static str, value: &str) -> rusqlite::Result<()> {
    for table in ["ipam_claim", "ipam_served"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE {column} = ?1"),
            params![value],
        )?;
    }
    Ok(())
}

/// The networks inside this block, or around it, that a router hands out
/// addresses in. Until somebody reads the leases, an address that looks free
/// there may be leased to a machine that is switched off.
pub fn dhcp_served(store: &Store, scope: &str, block: &Net) -> AppResult<Vec<DhcpServed>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT body FROM ipam_served
              WHERE scope = ?1 AND family = ?2 AND first_key <= ?4 AND last_key >= ?3
              ORDER BY first_key, last_key, id",
        )?;
        let rows = statement.query_map(
            params![scope, block.family, block.key(), block.last_key()],
            read_body,
        )?;
        rows.collect()
    })
}

/// A device that is gone speaks for nothing any more.
pub fn forget(store: &Store, device_id: &str) -> AppResult<()> {
    store.transaction(|tx| {
        forget_claims(tx, "device_id", device_id)?;
        tx.execute(
            "DELETE FROM ipam_config_read WHERE device_id = ?1",
            params![device_id],
        )?;
        Ok(())
    })
}

/// The same for everything a lab's devices were configured with.
pub fn forget_scope(store: &Store, scope: &str) -> AppResult<()> {
    store.transaction(|tx| {
        forget_claims(tx, "scope", scope)?;
        tx.execute(
            "DELETE FROM ipam_config_read WHERE scope = ?1",
            params![scope],
        )?;
        Ok(())
    })
}

fn taken_of(row: &Row<'_>) -> rusqlite::Result<Taken> {
    read_body(row)
}

fn read_body<T: serde::de::DeserializeOwned>(row: &Row<'_>) -> rusqlite::Result<T> {
    let body: String = row.get(0)?;
    serde_json::from_str(&body).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })
}

/// Everything the configurations speak for inside a block, in address order.
fn in_block(store: &Store, scope: &str, block: &Net) -> AppResult<Vec<Taken>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT body FROM ipam_claim
              WHERE scope = ?1 AND family = ?2 AND first_key <= ?4 AND last_key >= ?3
              ORDER BY first_key, last_key, id",
        )?;
        let rows = statement.query_map(
            params![scope, block.family, block.key(), block.last_key()],
            taken_of,
        )?;
        rows.collect()
    })
}

/// Everything a namespace speaks for, in address order: for the rows of a whole
/// tree, which would otherwise be one query each.
fn in_scope(store: &Store, scope: &str) -> AppResult<Vec<Taken>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT body FROM ipam_claim WHERE scope = ?1 ORDER BY family, first_key, last_key, id",
        )?;
        let rows = statement.query_map(params![scope], taken_of)?;
        rows.collect()
    })
}

/// The claims without the configured addresses an interface table shows: those
/// are sightings, and in use.
///
/// One the table does not show stays, even when the table is the newer of the
/// two. It may have been taken off the router since, and then the next backup
/// takes it off here; offering a router's own address costs more than that.
fn not_shown(store: &Store, claims: Vec<Taken>) -> AppResult<Vec<Taken>> {
    // By device: the addresses in its newest table.
    let mut tables: HashMap<String, BTreeSet<Addr>> = HashMap::new();
    let mut kept = Vec::with_capacity(claims.len());
    for claim in claims {
        if claim.why == TakenBy::Configured
            && let Some(device_id) = &claim.device_id
            && let Ok(address) = net::addr(&claim.first)
        {
            if !tables.contains_key(device_id) {
                let shown = db::configured_on(store, device_id)?;
                tables.insert(device_id.clone(), shown);
            }
            if tables[device_id].contains(&address) {
                continue;
            }
        }
        kept.push(claim);
    }
    Ok(kept)
}

/// The claims on a stretch of the plan, with their ends as numbers: ready to
/// be asked address by address and to be counted.
#[derive(Clone, Debug, Default)]
pub struct Claims(Vec<Claimed>);

#[derive(Clone, Debug)]
struct Claimed {
    family: u8,
    from: u128,
    to: u128,
    taken: Taken,
}

impl Claims {
    /// What the stored configurations and the interfaces that are shut down
    /// speak for inside a block.
    pub fn in_block(store: &Store, scope: &str, block: &Net) -> AppResult<Claims> {
        let mut claims = Claims::default();
        claims.extend(not_shown(store, in_block(store, scope, block)?)?);
        claims.shut(&db::shut_in(store, scope, Some(block))?);
        Ok(claims)
    }

    /// The same for a whole namespace.
    pub fn in_scope(store: &Store, scope: &str) -> AppResult<Claims> {
        let mut claims = Claims::default();
        claims.extend(not_shown(store, in_scope(store, scope)?)?);
        claims.shut(&db::shut_in(store, scope, None)?);
        Ok(claims)
    }

    /// The same for one address.
    pub fn on(store: &Store, scope: &str, address: &Addr) -> AppResult<Claims> {
        let bits = if address.family == 4 { 32 } else { 128 };
        Claims::in_block(
            store,
            scope,
            &Net {
                family: address.family,
                base: address.value,
                len: bits,
            },
        )
    }

    fn extend(&mut self, taken: Vec<Taken>) {
        self.0.extend(taken.into_iter().filter_map(|taken| {
            let first = net::addr(&taken.first).ok()?;
            let last = net::addr(&taken.last).ok()?;
            Some(Claimed {
                family: first.family,
                from: first.value,
                to: last.value,
                taken,
            })
        }));
    }

    /// An interface that is shut down says so in the interface table as well,
    /// which is there when no configuration is.
    fn shut(&mut self, sightings: &[Observation]) {
        for sighting in sightings {
            let known = self.0.iter().any(|claim| {
                claim.taken.why == TakenBy::ShutInterface
                    && claim.taken.first == sighting.ip
                    && claim.taken.device_id.as_deref() == Some(sighting.device_id.as_str())
            });
            if !known {
                self.extend(vec![of_shut(sighting)]);
            }
        }
    }

    /// With the gateways these blocks are planned with.
    pub fn planned<'a>(mut self, entries: impl IntoIterator<Item = &'a Entry>) -> Claims {
        for entry in entries {
            if let Some(gateway) = entry
                .prefix
                .gateway
                .as_deref()
                .and_then(|gateway| net::addr(gateway).ok())
            {
                self.extend(vec![planned_gateway(&gateway)]);
            }
        }
        self
    }

    /// Why this address is taken: every reason, the one to hear first in
    /// front.
    pub fn of(&self, address: &Addr) -> Vec<Taken> {
        let mut reasons: Vec<Taken> = self
            .0
            .iter()
            .filter(|claim| {
                claim.family == address.family
                    && claim.from <= address.value
                    && address.value <= claim.to
            })
            .map(|claim| claim.taken.clone())
            .collect();
        reasons.sort_by(|a, b| (a.why, &a.device).cmp(&(b.why, &b.device)));
        reasons
    }

    /// The runs of numbers that are spoken for, joined where they touch.
    pub fn joined(&self, family: u8) -> Vec<(u128, u128)> {
        let mut runs: Vec<(u128, u128)> = self
            .0
            .iter()
            .filter(|claim| claim.family == family)
            .map(|claim| (claim.from, claim.to))
            .collect();
        runs.sort_unstable();
        let mut joined: Vec<(u128, u128)> = Vec::new();
        for (from, to) in runs {
            match joined.last_mut() {
                Some((_, end)) if from <= end.saturating_add(1) => *end = (*end).max(to),
                _ => joined.push((from, to)),
            }
        }
        joined
    }

    /// Everything that is spoken for, each once, in address order.
    pub fn list(&self) -> Vec<Taken> {
        let mut claims: Vec<&Claimed> = self.0.iter().collect();
        claims.sort_by(|a, b| {
            let place = |claim: &Claimed| (claim.family, claim.from, claim.to, claim.taken.why);
            (place(a), &a.taken.device).cmp(&(place(b), &b.taken.device))
        });
        claims
            .into_iter()
            .map(|claim| claim.taken.clone())
            .collect()
    }
}

/// The part of some joined runs a host of this block could have had.
pub fn inside(joined: &[(u128, u128)], block: &Net) -> Vec<(u128, u128)> {
    let (first, last) = block.host_range();
    let start = joined.partition_point(|(_, to)| *to < first);
    joined[start..]
        .iter()
        .take_while(|(from, _)| *from <= last)
        .map(|(from, to)| ((*from).max(first), (*to).min(last)))
        .collect()
}

fn of_shut(sighting: &Observation) -> Taken {
    let mut taken = Taken {
        why: TakenBy::ShutInterface,
        first: sighting.ip.clone(),
        last: sighting.ip.clone(),
        device_id: Some(sighting.device_id.clone()),
        device: Some(sighting.device.clone()),
        interface: Some(sighting.interface.clone()),
        group: None,
        pool: None,
        read_at: Some(sighting.collected_at),
        says: String::new(),
    };
    taken.says = says(&taken);
    taken
}

/// Is this address shared by several devices on purpose, by the word of a
/// stored configuration?
pub fn is_shared(store: &Store, scope: &str, address: &Addr) -> AppResult<bool> {
    Ok(Claims::on(store, scope, address)?
        .0
        .iter()
        .any(|claim| claim.taken.is_shared()))
}

/// Those of these devices whose configuration says nothing here, and why. An
/// answer about free addresses is only as good as this list is short.
pub fn missing(app: &App, devices: &[(String, String)]) -> AppResult<Vec<Missing>> {
    let store = app.store();
    let mut missing = Vec::new();
    for (device_id, device) in devices {
        let syntax: Option<String> = store.with(|conn| {
            conn.prepare_cached("SELECT syntax FROM ipam_config_read WHERE device_id = ?1")?
                .query_row(params![device_id], |row| row.get(0))
                .optional()
        })?;
        let (reason, can_be_stored) = match syntax.as_deref() {
            None => not_stored(app, device_id),
            Some("flat") => (
                "the stored configuration has a form that is not read for addresses",
                false,
            ),
            Some(_) => continue,
        };
        missing.push(Missing {
            device_id: device_id.clone(),
            device: device.clone(),
            reason: reason.to_string(),
            can_be_stored,
        });
    }
    Ok(missing)
}

/// Why there is no configuration of this device, and whether there could be.
fn not_stored(app: &App, device_id: &str) -> (&'static str, bool) {
    let row = inventory::get(app, device_id).and_then(|device| inventory::row(app, device));
    let Ok(row) = row else {
        return ("no longer in the inventory", false);
    };
    if row.device.transport == Transport::None {
        return ("only watched, there is no way to log in", false);
    }
    let has_none = profiles::platform(app, collected::device_type(&row))
        .is_ok_and(|platform| platform.profile.config.running.trim().is_empty());
    if has_none {
        (
            "the device type has no command that shows a configuration",
            false,
        )
    } else {
        ("no configuration is stored yet", true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `why first[-last] interface/group/pool`, one line a claim. An address an
    /// interface simply has is left out: there is one on nearly every line.
    fn claims(text: &str, syntax: Syntax) -> Vec<String> {
        every_claim(text, syntax)
            .into_iter()
            .filter(|claim| !claim.starts_with("configured "))
            .collect()
    }

    fn every_claim(text: &str, syntax: Syntax) -> Vec<String> {
        read(&ConfigTree::parse(text, syntax), syntax)
            .expect("a grammar this file reads")
            .into_iter()
            .map(|claim| {
                let why = serde_json::to_value(claim.why).unwrap();
                let run = if claim.first == claim.last {
                    claim.first.text.clone()
                } else {
                    format!("{}-{}", claim.first.text, claim.last.text)
                };
                let place = [claim.interface, claim.group, claim.pool]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("/");
                format!("{} {run} {place}", why.as_str().unwrap())
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    // The line forms below are the ones the vendors' command references give;
    // where one was recorded from a device, the test says so.

    #[test]
    fn the_shared_address_of_two_routers_is_read_in_every_indented_grammar() {
        // One line under the interface.
        assert_eq!(
            claims(
                "interface Vlan30\n ip address 10.10.30.2 255.255.255.0\n standby version 2\n \
                 standby 30 ip 10.10.30.1\n standby 30 priority 110\n standby 30 ip 10.10.30.254 secondary\n!\n\
                 interface Vlan40\n standby ip 10.10.40.1\n vrrp 4 ip 10.10.40.3\n glbp 7 ip 10.10.40.4\n\
                 interface Vlan50\n standby 50 ip\n standby 51 ipv6 autoconfig\n standby 52 ipv6 2001:db8::1/64\n",
                Syntax::Ios
            ),
            [
                "hsrp 10.10.30.1 Vlan30/30",
                "hsrp 10.10.30.254 Vlan30/30",
                "hsrp 10.10.40.1 Vlan40/0",
                "vrrp 10.10.40.3 Vlan40/4",
                "glbp 10.10.40.4 Vlan40/7",
                "hsrp 2001:db8::1 Vlan50/52",
            ],
            "a group without an address of its own speaks for none"
        );
        // A block of its own under the interface.
        assert_eq!(
            claims(
                "interface Vlan10\n  no shutdown\n  ip address 10.1.10.2/24\n  hsrp 10\n    preempt\n    \
                 ip 10.1.10.1\n  vrrp 11\n    address 10.1.10.4\ninterface Vlan11\n vrrp 12 address-family ipv4\n  \
                 address 10.1.11.1 primary\n  exit-vrrp\n",
                Syntax::Ios
            ),
            [
                "hsrp 10.1.10.1 Vlan10/10",
                "vrrp 10.1.10.4 Vlan10/11",
                "vrrp 10.1.11.1 Vlan11/12",
            ]
        );
        // The groups in a section apart from the interfaces.
        assert_eq!(
            claims(
                "router hsrp\n interface GigabitEthernet0/0/0/1\n  address-family ipv4\n   hsrp 5 version 1\n    \
                 address 10.5.5.1\n",
                Syntax::Ios
            ),
            ["hsrp 10.5.5.1 GigabitEthernet0/0/0/1/5"]
        );
        // One address on every router.
        assert_eq!(
            claims(
                "interface Vlan20\n   ip address 10.1.20.2/24\n   ip virtual-router address 10.1.20.1\n\
                 interface Vlan21\n   ip address virtual 10.1.21.1/24\n\
                 interface Vlan22\n  ip address 10.1.22.1/24\n  fabric forwarding mode anycast-gateway\n",
                Syntax::Ios
            ),
            [
                "anycast 10.1.20.1 Vlan20",
                "anycast 10.1.21.1 Vlan21",
                "anycast 10.1.22.1 Vlan22",
            ]
        );
        // The other indented family.
        assert_eq!(
            claims(
                "interface Vlanif10\n ip address 10.9.10.2 255.255.255.0\n vrrp vrid 10 virtual-ip 10.9.10.1\n#\n\
                 ip pool staff\n gateway-list 10.9.10.1\n network 10.9.10.0 mask 255.255.255.0\n#\n\
                 nat address-group 1 203.0.113.1 203.0.113.9\n",
                Syntax::Vrp
            ),
            [
                "vrrp 10.9.10.1 Vlanif10/10",
                "dhcp_gateway 10.9.10.1 staff",
                "nat_pool 203.0.113.1-203.0.113.9 1",
            ]
        );
    }

    #[test]
    fn a_pools_gateway_a_shut_interface_and_what_is_translated_to_are_taken() {
        assert_eq!(
            claims(
                "ip dhcp pool STAFF\n network 10.10.10.0 255.255.255.0\n default-router 10.10.10.1 10.10.10.2\n \
                 dns-server 10.10.10.53\n!\n\
                 interface Vlan99\n ip address 10.10.99.12 255.255.255.0\n ip address 10.10.98.12 255.255.255.0 secondary\n \
                 shutdown\n!\n\
                 interface Vlan98\n ip address 10.10.97.12 255.255.255.0\n!\n\
                 ip nat pool PUBLIC 203.0.113.10 203.0.113.20 netmask 255.255.255.0\n\
                 ip nat pool SERVERS 10.10.20.5 10.10.20.9 netmask 255.255.255.0 type rotary\n\
                 ip nat inside source static 10.10.20.5 203.0.113.5\n\
                 ip nat inside source static tcp 10.10.20.6 443 203.0.113.6 443 extendable\n\
                 ip nat inside source static tcp 10.10.20.7 22 interface GigabitEthernet0/0 2222\n\
                 ip nat inside source static network 10.10.20.0 198.51.100.0 /28\n",
                Syntax::Ios
            ),
            [
                "dhcp_gateway 10.10.10.1 STAFF",
                "dhcp_gateway 10.10.10.2 STAFF",
                "shut_interface 10.10.99.12 Vlan99",
                "shut_interface 10.10.98.12 Vlan99",
                "nat_pool 203.0.113.10-203.0.113.20 PUBLIC",
                "static_nat 203.0.113.5",
                "static_nat 203.0.113.6",
                "static_nat 198.51.100.0-198.51.100.15",
            ],
            "an address on an interface that is up answers for itself, and servers in a rotary pool do too"
        );
    }

    #[test]
    fn a_configuration_of_set_lines_is_read_too() {
        assert_eq!(
            claims(
                "set interfaces irb unit 10 family inet address 10.2.10.2/24 vrrp-group 1 virtual-address 10.2.10.1\n\
                 set interfaces irb unit 20 family inet address 10.2.20.2/24 virtual-gateway-address 10.2.20.1\n\
                 set interfaces ge-0/0/5 disable\n\
                 set interfaces ge-0/0/5 unit 0 family inet address 10.2.30.1/24\n\
                 set interfaces ge-0/0/6 unit 0 family inet address 10.2.31.1/24\n\
                 set access address-assignment pool STAFF family inet dhcp-attributes router 10.2.10.1\n\
                 set security nat source pool OUT address 203.0.113.30/32 to 203.0.113.39/32\n\
                 set security nat destination pool WEB address 10.2.40.5/32\n\
                 set security nat static rule-set S rule R match destination-address 203.0.113.44/32\n\
                 set high-availability vrrp group LAN virtual-address '10.3.0.1/24'\n\
                 set service dhcp-server shared-network-name LAN subnet 10.3.0.0/24 default-router '10.3.0.1'\n",
                Syntax::Set
            ),
            [
                "vrrp 10.2.10.1 irb.10/1",
                "anycast 10.2.20.1 irb.20",
                "shut_interface 10.2.30.1 ge-0/0/5.0",
                "dhcp_gateway 10.2.10.1 STAFF",
                "nat_pool 203.0.113.30-203.0.113.39 OUT",
                "static_nat 203.0.113.44",
                "vrrp 10.3.0.1 LAN",
                "dhcp_gateway 10.3.0.1 LAN",
            ]
        );
    }

    #[test]
    fn a_terse_export_is_read_too() {
        assert_eq!(
            claims(
                "/interface bridge add name=bridge\n\
                 /interface ethernet set [ find default-name=ether5 ] disabled=yes\n\
                 /interface vlan add disabled=yes interface=bridge name=vlan30 vlan-id=30\n\
                 /interface vrrp add interface=vlan10 name=vrrp-lan priority=200 vrid=10\n\
                 /ip address add address=10.4.10.2/24 interface=vlan10 network=10.4.10.0\n\
                 /ip address add address=10.4.10.1/32 comment=\"shared, do not touch\" interface=vrrp-lan network=10.4.10.1\n\
                 /ip address add address=10.4.30.1/24 interface=vlan30 network=10.4.30.0\n\
                 /ip address add address=10.4.50.1/24 interface=ether5 network=10.4.50.0\n\
                 /ip address add address=10.4.60.1/24 disabled=yes interface=bridge network=10.4.60.0\n\
                 /ip dhcp-server network add address=10.4.10.0/24 comment=staff gateway=10.4.10.1\n\
                 /ip firewall nat add action=masquerade chain=srcnat out-interface=ether1\n\
                 /ip firewall nat add action=src-nat chain=srcnat comment=guests to-addresses=203.0.113.50-203.0.113.59\n\
                 /ip firewall nat add action=src-nat chain=srcnat disabled=yes to-addresses=203.0.113.70\n\
                 /ip firewall nat add action=dst-nat chain=dstnat dst-address=203.0.113.60 dst-port=443 protocol=tcp to-addresses=10.4.10.5\n",
                Syntax::Routeros
            ),
            [
                "vrrp 10.4.10.1 vlan10/10",
                "shut_interface 10.4.30.1 vlan30",
                "shut_interface 10.4.50.1 ether5",
                "shut_interface 10.4.60.1 bridge",
                "dhcp_gateway 10.4.10.1 staff",
                "nat_pool 203.0.113.50-203.0.113.59 guests",
                "static_nat 203.0.113.60",
            ]
        );
    }

    #[test]
    fn an_export_recorded_from_a_router_is_read() {
        // Lines of `/export terse` of a RouterOS 7.16.2, recorded on
        // 1 January 2027.
        let text = "\
# 2027-01-01 06:38:42 by RouterOS 7.16.2
/interface vlan add comment=users interface=bridge1 name=vlan10 vlan-id=10
/interface vlan add interface=bridge1 name=vlan20 vlan-id=20
/ip pool add name=pool10 ranges=10.20.10.100-10.20.10.200
/ip address add address=10.213.6.2/24 interface=ether1 network=10.213.6.0
/ip address add address=10.20.10.1/24 comment=\"users gw\" interface=vlan10 network=10.20.10.0
/ip address add address=10.20.20.1/24 disabled=yes interface=vlan20 network=10.20.20.0
/ip address add address=10.255.0.1 interface=loop0 network=10.255.0.1
/ip dhcp-server add address-pool=pool10 interface=vlan10 name=dhcp10
/ip dhcp-server network add address=10.20.10.0/24 dns-server=10.20.10.1 gateway=10.20.10.1
/ip firewall address-list add address=10.0.0.0/8 list=mgmt
/ip firewall nat add action=masquerade chain=srcnat out-interface=ether1
/ip route add comment=\"to lab\" dst-address=10.99.0.0/16 gateway=10.20.10.254
/ip service set winbox address=10.213.0.0/16
/system identity set name=edge-6
";
        assert_eq!(
            every_claim(text, Syntax::Routeros),
            [
                "configured 10.213.6.2 ether1",
                "configured 10.20.10.1 vlan10",
                "shut_interface 10.20.20.1 vlan20",
                "configured 10.255.0.1 loop0",
                "dhcp_gateway 10.20.10.1 10.20.10.0/24",
            ]
        );
        let served: Vec<String> =
            served(&ConfigTree::parse(text, Syntax::Routeros), Syntax::Routeros)
                .into_iter()
                .map(|(_, block)| block.cidr())
                .collect();
        assert_eq!(served, ["10.20.10.0/24"]);
    }

    #[test]
    fn the_addresses_a_device_has_are_read_in_every_grammar() {
        assert_eq!(
            every_claim(
                "interface Vlan10\n ip address 10.1.10.1 255.255.255.0\n ip address 10.1.11.1 255.255.255.0 secondary\n\
                 interface Vlan20\n ip address dhcp\n ipv6 address 2001:db8::1/64\n",
                Syntax::Ios
            ),
            [
                "configured 10.1.10.1 Vlan10",
                "configured 10.1.11.1 Vlan10",
                "configured 2001:db8::1 Vlan20",
            ]
        );
        assert_eq!(
            every_claim(
                "set interfaces ge-0/0/6 unit 0 family inet address 10.2.31.1/24\n",
                Syntax::Set
            ),
            ["configured 10.2.31.1 ge-0/0/6.0"]
        );
        assert_eq!(
            every_claim(
                "/ip address add address=10.4.10.2/24 interface=vlan10 network=10.4.10.0\n",
                Syntax::Routeros
            ),
            ["configured 10.4.10.2 vlan10"]
        );
    }

    #[test]
    fn the_networks_a_router_hands_out_addresses_in_are_read_in_every_grammar() {
        let networks = |text: &str, syntax: Syntax| -> Vec<String> {
            served(&ConfigTree::parse(text, syntax), syntax)
                .into_iter()
                .map(|(pool, block)| format!("{pool} {}", block.cidr()))
                .collect()
        };
        assert_eq!(
            networks(
                "ip dhcp pool STAFF\n network 10.10.10.0 255.255.255.0\n default-router 10.10.10.1\n!\n\
                 ip dhcp pool PRINTER\n host 10.10.10.9 255.255.255.0\n!\n\
                 ip dhcp pool GUESTS\n network 10.10.20.0 /23\n!\n\
                 dhcp server\n   subnet 10.10.30.0/24\n      range 10.10.30.100 10.10.30.200\n",
                Syntax::Ios
            ),
            [
                "STAFF 10.10.10.0/24",
                "GUESTS 10.10.20.0/23",
                "10.10.30.0/24 10.10.30.0/24",
            ],
            "a pool of one host is a fixed address and hands out nothing"
        );
        assert_eq!(
            networks(
                "ip pool staff\n gateway-list 10.9.10.1\n network 10.9.10.0 mask 255.255.255.0\n",
                Syntax::Vrp
            ),
            ["staff 10.9.10.0/24"]
        );
        assert_eq!(
            networks(
                "set access address-assignment pool STAFF family inet network 10.2.10.0/24\n\
                 set access address-assignment pool STAFF family inet dhcp-attributes router 10.2.10.1\n\
                 set service dhcp-server shared-network-name LAN subnet 10.3.0.0/24 default-router '10.3.0.1'\n\
                 set service dhcp-server shared-network-name LAN subnet 10.3.0.0/24 range 0 start '10.3.0.100'\n\
                 set system services dhcp pool 10.2.40.0/24 router 10.2.40.1\n",
                Syntax::Set
            ),
            [
                "STAFF 10.2.10.0/24",
                "LAN 10.3.0.0/24",
                "10.2.40.0/24 10.2.40.0/24",
            ]
        );
        assert_eq!(
            networks(
                "/ip dhcp-server network add address=10.4.10.0/24 comment=staff gateway=10.4.10.1\n\
                 /ip dhcp-server network add address=10.4.20.0/24 gateway=10.4.20.1\n",
                Syntax::Routeros
            ),
            ["staff 10.4.10.0/24", "10.4.20.0/24 10.4.20.0/24"]
        );
    }

    #[test]
    fn a_grammar_nobody_taught_it_is_not_read_as_a_configuration_without_claims() {
        assert!(read(&ConfigTree::parse("auto eth0", Syntax::Flat), Syntax::Flat).is_none());
        assert_eq!(
            read(&ConfigTree::parse("hostname SW1", Syntax::Ios), Syntax::Ios),
            Some(Vec::new())
        );
    }

    #[test]
    fn overlapping_claims_are_counted_once_and_only_inside_the_block() {
        let claim = |first: &str, last: &str| Taken {
            first: first.into(),
            last: last.into(),
            ..planned_gateway(&net::addr(first).unwrap())
        };
        let mut claims = Claims::default();
        claims.extend(vec![
            claim("10.1.0.1", "10.1.0.1"),
            claim("10.1.1.25", "10.1.1.39"),
            claim("10.1.1.20", "10.1.1.29"),
            claim("10.1.1.40", "10.1.1.40"),
            // Half of this pool is in the next block, and the broadcast
            // address was never one to give away.
            claim("10.1.1.250", "10.1.2.9"),
            claim("2001:db8::1", "2001:db8::1"),
        ]);
        let block = net::net("10.1.1.0/24").unwrap().net;
        let ends: Vec<(u128, u128)> = inside(&claims.joined(4), &block)
            .iter()
            .map(|(from, to)| (from - block.base, to - block.base))
            .collect();
        assert_eq!(ends, [(20, 40), (250, 254)]);
        let both = claims.of(&net::addr("10.1.1.27").unwrap());
        assert_eq!(both.len(), 2, "every reason is told, not the first one");
        assert!(claims.of(&net::addr("10.1.1.41").unwrap()).is_empty());
    }

    #[test]
    fn every_reason_is_a_sentence_that_names_the_device_and_never_an_id() {
        for why in [
            TakenBy::Hsrp,
            TakenBy::Vrrp,
            TakenBy::Glbp,
            TakenBy::Anycast,
            TakenBy::DhcpGateway,
            TakenBy::Configured,
            TakenBy::ShutInterface,
            TakenBy::NatPool,
            TakenBy::StaticNat,
        ] {
            let text = says(&Taken {
                why,
                first: "10.1.1.1".into(),
                last: "10.1.1.1".into(),
                device_id: Some("x3yf9q".into()),
                device: Some("DS1".into()),
                interface: Some("Vlan30".into()),
                group: Some("30".into()),
                pool: Some("STAFF".into()),
                read_at: Some(1_794_614_077_077),
                says: String::new(),
            });
            assert!(text.contains("DS1"), "{text}");
            assert!(!text.contains("x3yf9q") && !text.contains("1794"), "{text}");
        }
        let gateway = planned_gateway(&net::addr("10.1.1.1").unwrap());
        assert_eq!(gateway.says, "the gateway this block is planned with");
    }
}
