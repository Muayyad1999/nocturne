//! Protected resources: the things a change may not touch without a human
//! typing the device's name.
//!
//! The detector works on the commands that will actually be sent, with the
//! configuration section each one lands in, and compares them against what
//! the device looks like now: which interface carries the address Nocturne
//! reaches it on, which ports have neighbours, which VLANs have users, which
//! access lists guard the management session. It is deliberately
//! case-insensitive, whitespace-insensitive and blind to the order of the
//! commands, because every one of those is a way to hide a line from a
//! simpler check.
//!
//! What it cannot see is written down in [`Survey::notes`] and ends up in the
//! plan's warnings: a device whose management address is not in its own
//! configuration (reached by hostname, or through NAT), a platform whose
//! configuration grammar is not modelled, and neighbours that were never
//! collected.

use std::collections::{BTreeSet, HashMap, HashSet};

use nocturne_app::model::Device;
use nocturne_drivers::hier::{ConfigTree, Node, Syntax, parse_vlan_ranges};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Interface, Neighbor};
use nocturne_drivers::routeros;

use crate::model::ProtectedHit;

const TRUNK_ALLOWED: &str = "switchport trunk allowed vlan ";

/// Kinds that mean "this can take the device away from us": they are the
/// difference between `high` and `critical`.
pub fn is_management_or_access(kind: &str) -> bool {
    kind.starts_with("management_")
        || kind.starts_with("access_")
        || matches!(
            kind,
            "default_route" | "default_gateway" | "ip_routing" | QOS_ON_MANAGEMENT
        )
}

/// How the note that no neighbours were ever collected begins. A survey only
/// sees an empty list; the caller knows whether that list was read.
pub const NO_NEIGHBORS_NOTE: &str = "No LLDP/CDP neighbours have been collected from this device";

/// A policer, shaper or service policy on the way Nocturne reaches the
/// device: it can hold back or cut its own session.
pub const QOS_ON_MANAGEMENT: &str = "qos_on_management";
/// The same on an uplink: it holds back every device behind it.
pub const QOS_ON_UPLINK: &str = "qos_on_uplink";

/// Nothing in particular is touched, but the device type has nothing that
/// takes a change back by itself when a line of it cuts Nocturne off, and the
/// lines are a person's own.
pub const NO_DEAD_MAN_SWITCH: &str = "no_dead_man_switch";

/// What is worth protecting on one device, read off its running configuration
/// and its collected data.
#[derive(Clone, Debug, Default)]
pub struct Survey {
    /// The items of a RouterOS configuration.
    router: routeros::Config,
    /// Canonical name of the interface carrying the management address.
    pub management_interface: Option<String>,
    pub management_address: String,
    pub management_vlan: Option<u16>,
    pub management_vrf: Option<String>,
    /// Canonical interface name → what is on the other end.
    pub neighbors: HashMap<String, String>,
    /// Interfaces that carry more than one host: trunks, port-channels, routed links.
    pub uplinks: HashMap<String, String>,
    /// Interfaces that are trunks today.
    pub trunks: HashSet<String>,
    /// Allowed-VLAN list of each trunk; `None` = no list, so every VLAN is allowed.
    pub trunk_allowed: HashMap<String, Option<BTreeSet<u16>>>,
    /// Interfaces that exist in the running configuration.
    pub interfaces: HashSet<String>,
    /// VLAN → why removing it would hurt.
    pub used_vlans: HashMap<u16, String>,
    /// Access lists applied to the VTY lines or to the management interface.
    pub guarded_acls: HashSet<String>,
    /// Whether neighbours were collected from this device at all: none
    /// collected and none there are different facts. The caller knows which
    /// (a stored reading or not); [`survey`] assumes collected when it was
    /// handed any.
    pub neighbors_collected: bool,
    /// Nocturne's session is the simulator's console line (a lab device):
    /// nothing configured on an interface carries it.
    pub console_session: bool,
    /// Modular QoS: each policy (lower case) and the sections it applies in —
    /// its own attachments and those of every policy it is applied inside —
    /// as lower-cased section lines (`interface gigabitethernet0/1`,
    /// `control-plane`).
    pub qos_applies: HashMap<String, Vec<String>>,
    /// Each policy (lower case) and its classes, lower case.
    pub qos_classes: HashMap<String, Vec<String>>,
    /// Each class map (lower case) and the sections where a policy that uses
    /// it applies: changing what a class map takes in changes what the
    /// policers and shapers of those policies act on.
    pub class_applies: HashMap<String, Vec<String>>,
    /// Interface templates and port profiles (lower case) and the interfaces
    /// that take their configuration (`source template`, `inherit
    /// port-profile`).
    pub templates: HashMap<String, Vec<String>>,
    /// The templates and port profiles that hold traffic back: they carry a
    /// policy, a policer, a shaper or a rate limit.
    pub templates_holding: HashSet<String>,
    /// RouterOS queue trees: each queue (lower case) and its `parent=`.
    pub queue_parents: HashMap<String, String>,
    /// What is known of each interface that decides whether the management
    /// session passes through it.
    ports: HashMap<String, Port>,
    /// What could not be determined, in words for the plan's warnings.
    pub notes: Vec<String>,
}

/// One interface, as far as the way to the management address goes.
#[derive(Clone, Debug, Default)]
struct Port {
    /// A layer-3 port (`no switchport`, an address): it carries no VLAN.
    routed: bool,
    /// `switchport mode access`, or an access VLAN given.
    access: bool,
    access_vlan: Option<u16>,
    voice_vlan: Option<u16>,
    /// The port-channel (or RouterOS bridge) it is a member of.
    member_of: Option<String>,
    /// The interface it is carried on (a RouterOS VLAN interface; an IOS
    /// sub-interface is known by its name).
    carried_on: Option<String>,
}

fn key(name: &str) -> String {
    ifname::long(name.trim()).to_ascii_lowercase()
}

/// Everything after the first word, trimmed.
fn rest<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.strip_prefix(prefix).map(str::trim)
}

/// Lower-case, single-spaced, for matching.
fn norm(line: &str) -> String {
    line.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Read a device's running configuration and collected data.
pub fn survey(
    device: &Device,
    running: &ConfigTree,
    syntax: Syntax,
    neighbors: &[Neighbor],
    interfaces: &[Interface],
) -> Survey {
    let mut survey = Survey {
        management_address: device.address.trim().to_ascii_lowercase(),
        neighbors_collected: !neighbors.is_empty(),
        console_session: device.lab.is_some(),
        ..Survey::default()
    };
    for neighbor in neighbors {
        if neighbor.local_interface.trim().is_empty() {
            continue;
        }
        survey.neighbors.insert(
            key(&neighbor.local_interface),
            format!(
                "{} is on the other end of it",
                if neighbor.device.trim().is_empty() {
                    "another device".to_string()
                } else {
                    neighbor.device.clone()
                }
            ),
        );
    }
    if neighbors.is_empty() {
        survey.notes.push(format!(
            "{NO_NEIGHBORS_NOTE}, so Nocturne cannot tell which of its ports are uplinks."
        ));
    }

    match syntax {
        Syntax::Ios | Syntax::Vrp => survey_hierarchical(&mut survey, running),
        Syntax::Routeros => survey_routeros(&mut survey, running),
        _ => survey.notes.push(
            "This platform's configuration grammar is not modelled, so Nocturne cannot tell from the configuration which lines protect its own management access."
                .into(),
        ),
    }

    // The configuration may not hold the address at all (reached by hostname,
    // by DHCP, or through NAT); the collected interface data may.
    if survey.management_interface.is_none() {
        let address = survey.management_address.clone();
        if let Some(interface) = interfaces.iter().find(|interface| {
            interface.ipv4.iter().chain(&interface.ipv6).any(|cidr| {
                cidr.split('/')
                    .next()
                    .unwrap_or(cidr)
                    .eq_ignore_ascii_case(&address)
            })
        }) {
            survey.management_interface = Some(key(&interface.name));
            survey.management_vlan = vlan_of(&interface.name);
        }
    }
    if survey.management_interface.is_none() {
        survey.notes.push(format!(
            "Nocturne reaches this device at `{}`, which is not configured on any of its interfaces, so it cannot tell which interface carries its own session; check the change for anything that would cut it off.",
            device.address
        ));
    }
    survey
}

/// `Vlan10` → 10.
fn vlan_of(name: &str) -> Option<u16> {
    let long = ifname::long(name.trim());
    long.strip_prefix("Vlan")?.parse().ok()
}

/// Read an indented configuration (IOS or VRP): which interface carries the
/// management address, which ports are uplinks, which VLANs are in use, and
/// which access lists guard the way in.
fn survey_hierarchical(survey: &mut Survey, running: &ConfigTree) {
    for node in &running.roots {
        let words: Vec<&str> = node.text.split_whitespace().collect();
        if let ["policy-map", name] = words.as_slice() {
            let applies: Vec<String> = running
                .qos_applies(name)
                .into_iter()
                .map(|attached| norm(&attached.section))
                .collect();
            let classes: Vec<String> = running
                .qos_classes(name)
                .unwrap_or_default()
                .into_iter()
                .map(|(class, _)| class.to_ascii_lowercase())
                .collect();
            for class in &classes {
                let users = survey.class_applies.entry(class.clone()).or_default();
                for section in &applies {
                    if !users.contains(section) {
                        users.push(section.clone());
                    }
                }
            }
            survey
                .qos_classes
                .insert(name.to_ascii_lowercase(), classes);
            survey
                .qos_applies
                .insert(name.to_ascii_lowercase(), applies);
        }
        if let Some(name) = template_name(&norm(&node.text))
            && node
                .children
                .iter()
                .any(|child| holds_back(negation(&norm(&child.text)).1))
        {
            survey.templates_holding.insert(name.to_string());
        }
    }
    let interface_word = "interface ";
    for node in &running.roots {
        let line = norm(&node.text);
        if let Some(name) = rest(&line, interface_word) {
            let name = key(name);
            survey.interfaces.insert(name.clone());
            if let Some(vlan) = vlan_of(&name) {
                survey
                    .used_vlans
                    .insert(vlan, format!("VLAN {vlan} has a switch interface (SVI)"));
            }
            survey_interface(survey, &name, node);
            continue;
        }
        if line.starts_with("line vty") || line.starts_with("line con") {
            for child in &node.children {
                if let Some(acl) = rest(&norm(&child.text), "access-class ")
                    && let Some(name) = acl.split_whitespace().next()
                {
                    survey.guarded_acls.insert(name.to_string());
                }
            }
        }
    }
}

fn survey_interface(survey: &mut Survey, name: &str, node: &Node) {
    let mut has_address = false;
    // An address of any kind — given, from DHCP or PPP, borrowed from another
    // interface, IPv6 — makes a routed link: a branch router's way to the
    // rest of the network is as often `ip address dhcp` or `ip unnumbered` as
    // a written address.
    let mut routed_link = false;
    let mut port = Port::default();
    for child in &node.children {
        let line = norm(&child.text);
        if line.starts_with("ip address ")
            || line.starts_with("ip unnumbered ")
            || line.starts_with("ipv6 address ")
            || line == "ipv6 enable"
        {
            routed_link = true;
        }
        if line == "no switchport" || routed_link {
            port.routed = true;
        }
        if line == "switchport mode access" {
            port.access = true;
        }
        if let Some(vlan) = rest(&line, "switchport access vlan ").and_then(|id| id.parse().ok()) {
            port.access = true;
            port.access_vlan = Some(vlan);
        }
        if let Some(vlan) = rest(&line, "switchport voice vlan ").and_then(|id| id.parse().ok()) {
            port.voice_vlan = Some(vlan);
        }
        if let Some(group) = rest(&line, "channel-group ")
            .and_then(|rest| rest.split_whitespace().next())
            .filter(|group| group.chars().all(|c| c.is_ascii_digit()))
        {
            port.member_of = Some(format!("port-channel{group}"));
        }
        if let Some(template) = template_source(&line) {
            let users = survey.templates.entry(template.to_string()).or_default();
            if !users.iter().any(|user| user == name) {
                users.push(name.to_string());
            }
        }
        if let Some(address) = rest(&line, "ip address ")
            .and_then(|rest| rest.split_whitespace().next())
            .filter(|address| *address != "dhcp")
        {
            has_address = true;
            if address == survey.management_address {
                survey.management_interface = Some(name.to_string());
                survey.management_vlan = vlan_of(name);
            }
        }
        if let Some(vrf) =
            rest(&line, "vrf forwarding ").or_else(|| rest(&line, "ip vrf forwarding "))
            && survey.management_interface.as_deref() == Some(name)
        {
            survey.management_vrf = Some(vrf.to_string());
        }
        if line == "switchport mode trunk" {
            survey.trunks.insert(name.to_string());
            survey
                .uplinks
                .insert(name.to_string(), "it is a trunk".into());
        }
        if let Some(list) = rest(&line, TRUNK_ALLOWED) {
            let list = list.strip_prefix("add ").unwrap_or(list);
            let parsed = match list {
                "all" => None,
                // No VLAN at all: not the same as no list, which is every VLAN.
                "none" => Some(BTreeSet::new()),
                list => parse_vlan_ranges(list),
            };
            let entry = survey
                .trunk_allowed
                .entry(name.to_string())
                .or_insert(Some(BTreeSet::new()));
            match (entry.as_mut(), parsed) {
                (Some(current), Some(more)) => current.extend(more),
                _ => *entry = None,
            }
            for vlan in parse_vlan_ranges(list).unwrap_or_default() {
                survey
                    .used_vlans
                    .entry(vlan)
                    .or_insert_with(|| format!("VLAN {vlan} is carried by a trunk"));
            }
        }
        if let Some(vlan) = rest(&line, "switchport access vlan ").and_then(|id| id.parse().ok()) {
            survey
                .used_vlans
                .insert(vlan, format!("VLAN {vlan} has access ports"));
        }
        if line.starts_with("channel-group ") {
            survey
                .uplinks
                .insert(name.to_string(), "it is a member of a port-channel".into());
        }
    }
    if name.starts_with("port-channel") {
        survey
            .uplinks
            .insert(name.to_string(), "it is a port-channel".into());
    }
    if has_address || routed_link {
        survey
            .uplinks
            .entry(name.to_string())
            .or_insert_with(|| "it is a routed interface".into());
    }
    if survey.management_interface.as_deref() == Some(name) {
        for child in &node.children {
            if let Some(acl) = rest(&norm(&child.text), "ip access-group ")
                .and_then(|rest| rest.split_whitespace().next())
            {
                survey.guarded_acls.insert(acl.to_string());
            }
        }
    }
    survey.ports.insert(name.to_string(), port);
}

fn survey_routeros(survey: &mut Survey, running: &ConfigTree) {
    survey.router = routeros::Config::read(&running.render());
    for node in &running.roots {
        let line = norm(&node.text);
        if line.starts_with("/queue tree add")
            && let (Some(name), Some(parent)) = (property(&line, "name"), property(&line, "parent"))
        {
            survey.queue_parents.insert(name, parent);
        }
        // A port of a bridge carries what the bridge carries; a VLAN
        // interface is carried on the interface it is configured on.
        if line.starts_with("/interface bridge port add")
            && let (Some(bridge), Some(interface)) =
                (property(&line, "bridge"), property(&line, "interface"))
        {
            survey.ports.entry(key(&interface)).or_default().member_of = Some(key(&bridge));
        }
        if line.starts_with("/interface vlan add")
            && let (Some(name), Some(interface)) =
                (property(&line, "name"), property(&line, "interface"))
        {
            survey.ports.entry(key(&name)).or_default().carried_on = Some(key(&interface));
        }
        if line.starts_with("/ip address")
            && let Some(address) = line
                .split_whitespace()
                .find_map(|word| word.strip_prefix("address="))
            && address
                .split('/')
                .next()
                .is_some_and(|address| address == survey.management_address)
            && let Some(interface) = property(&line, "interface")
        {
            // Keyed as every interface a queue lands on is, so the two compare.
            survey.management_interface = Some(key(&interface));
        }
    }
}

// ------------------------------------------------------------------ walking

/// One command with the sections it lands in (several for `interface range`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// Section headers, lower-cased; empty at the top level. More than one
    /// when the section is an `interface range`.
    pub sections: Vec<String>,
    /// The command, lower-cased and single-spaced.
    pub line: String,
    /// The command as it will be sent.
    pub raw: String,
}

/// Attribute every command to the section it will land in, whatever tricks
/// were played with the order, the case or the spacing.
pub fn locate(commands: &[String], syntax: Syntax) -> Vec<Located> {
    let mut located = Vec::with_capacity(commands.len());
    let mut sections: Vec<String> = Vec::new();
    // The sections of an `interface range` stand side by side, not inside
    // each other: leaving the range leaves them all.
    let mut range = false;
    for raw in commands {
        let line = norm(raw);
        if line.is_empty() || line.starts_with('!') {
            continue;
        }
        if line == "exit" || line == "quit" || line == "end" || line == "return" {
            // `exit` leaves one level, as the device does (from a class of a
            // policy map back to the policy map), `end` all of them.
            if range || line == "end" || line == "return" {
                sections.clear();
            } else {
                sections.pop();
            }
            range = false;
            located.push(Located {
                sections: sections.clone(),
                line,
                raw: raw.trim().to_string(),
            });
            continue;
        }
        if let Some(range_text) = rest(&line, "interface range ") {
            sections = expand_range(range_text)
                .into_iter()
                .map(|name| format!("interface {name}"))
                .collect();
            range = true;
            located.push(Located {
                sections: sections.clone(),
                line,
                raw: raw.trim().to_string(),
            });
            continue;
        }
        // An interface template or a port profile is a section of its own at
        // the top level, wherever it is typed: only a BGP peer template sits
        // inside another section (`router bgp`).
        if syntax == Syntax::Ios
            && (line.starts_with("port-profile ")
                || (line.starts_with("template ")
                    && !sections
                        .first()
                        .is_some_and(|open| open.starts_with("router "))))
        {
            sections = vec![line.clone()];
            range = false;
            located.push(Located {
                sections: sections.clone(),
                line,
                raw: raw.trim().to_string(),
            });
            continue;
        }
        if nocturne_drivers::hier::opens_section(&line, syntax) {
            // A nested section (`address-family` under `router bgp`, `class`
            // in a policy map) is added to the stack — in place of an open
            // one of the same kind, which the device leaves for it; anything
            // else starts a new one. Either way the rules below run for every
            // section the line is inside.
            if nocturne_drivers::hier::opens_nested(&line, syntax) && !sections.is_empty() && !range
            {
                let kind = line.split_whitespace().next();
                if sections.len() > 1
                    && sections
                        .last()
                        .is_some_and(|open| open.split_whitespace().next() == kind)
                {
                    sections.pop();
                }
                sections.push(line.clone());
            } else {
                sections = vec![line.clone()];
                range = false;
            }
        }
        located.push(Located {
            sections: sections.clone(),
            line,
            raw: raw.trim().to_string(),
        });
    }
    located
}

/// `gi0/1 - 4` / `gi0/1-4, gi0/9` → the ports it names.
fn expand_range(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for part in text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let part = part
            .replace(" - ", "-")
            .replace(" -", "-")
            .replace("- ", "-");
        match part.rsplit_once('-') {
            Some((first, last)) if last.chars().all(|c| c.is_ascii_digit()) => {
                let head = first.trim();
                names.push(head.to_string());
                let (prefix, start) = head.split_at(
                    head.rfind(|c: char| !c.is_ascii_digit())
                        .map(|at| at + 1)
                        .unwrap_or(0),
                );
                if let (Ok(start), Ok(last)) = (start.parse::<u32>(), last.parse::<u32>())
                    && last > start
                    && last - start < 256
                {
                    for index in start + 1..=last {
                        names.push(format!("{prefix}{index}"));
                    }
                }
            }
            _ => names.push(part.to_string()),
        }
    }
    names
}

// ----------------------------------------------------------------- detecting

/// Every protected resource the commands would touch.
pub fn detect(
    device: &Device,
    survey: &Survey,
    commands: &[String],
    syntax: Syntax,
) -> Vec<ProtectedHit> {
    let mut hits: Vec<ProtectedHit> = Vec::new();
    if device.protected {
        hits.push(ProtectedHit {
            kind: "protected_device".into(),
            subject: device.name.clone(),
            command: String::new(),
            why: format!(
                "`{}` is marked as a protected device: every change to it needs a human to confirm it by name.",
                device.name
            ),
        });
    }
    // A queue this change adds is a parent like the ones already there.
    let mut queue_parents = survey.queue_parents.clone();
    if syntax == Syntax::Routeros {
        for command in commands {
            let line = norm(command);
            if line.starts_with("/queue tree add")
                && let (Some(name), Some(parent)) =
                    (property(&line, "name"), property(&line, "parent"))
            {
                queue_parents.insert(name, parent);
            }
        }
    }
    if syntax == Syntax::Routeros {
        // A line that changes or removes an item names it by whatever finds
        // it. What the rules have to see is the item.
        let mut router = survey.router.clone();
        for item in locate(commands, syntax) {
            let about = router.play_out(&item.raw);
            let mut judge = |item: &Located| {
                routeros_rules(survey, item, &mut hits);
                if let Some(landing) = queue_landing(&queue_parents, &item.line) {
                    qos_hits(survey, &landing, item, &mut hits);
                }
            };
            if about.is_empty() {
                judge(&item);
            }
            for line in about {
                judge(&Located {
                    line: norm(&line),
                    ..item.clone()
                });
            }
        }
        // An item before and after the line is mostly about the same things.
        let mut seen = HashSet::new();
        hits.retain(|hit| {
            seen.insert((hit.kind.clone(), hit.subject.clone(), hit.command.clone()))
        });
        return hits;
    }
    let located = locate(commands, syntax);
    // A template this change gives a policy holds traffic back wherever it
    // is applied, like one that has a policy already.
    let mut holding = survey.templates_holding.clone();
    for item in &located {
        if let Some(name) = item.sections.first().and_then(|open| template_name(open))
            && item.line != item.sections[0]
            && holds_back(negation(&item.line).1)
        {
            holding.insert(name.to_string());
        }
    }
    for item in located {
        if item.sections.is_empty() {
            global_rules(survey, &item, &mut hits);
        }
        for section in &item.sections {
            section_rules(survey, section, &item, &mut hits);
        }
        if let Some(landing) = mqc_landing(survey, &holding, &item) {
            qos_hits(survey, &landing, &item, &mut hits);
        }
    }
    hits.dedup_by(|a, b| a.kind == b.kind && a.subject == b.subject && a.command == b.command);
    hits
}

/// How many of the hits are about something the change touches: what a list
/// counts as protected resources. That there is no dead-man switch is not one.
pub fn touched(hits: &[ProtectedHit]) -> usize {
    hits.iter()
        .filter(|hit| hit.kind != NO_DEAD_MAN_SWITCH)
        .count()
}

/// Why the name of `device` has to be typed out, as the rest of a sentence
/// that begins with "this change" or "the change".
pub fn why_confirm(hits: &[ProtectedHit], device: &str) -> String {
    let touched: Vec<ProtectedHit> = hits
        .iter()
        .filter(|hit| hit.kind != NO_DEAD_MAN_SWITCH)
        .cloned()
        .collect();
    let mut why = Vec::new();
    if !touched.is_empty() {
        why.push(format!(
            "touches protected resources on `{device}` ({})",
            subjects(&touched)
        ));
    }
    if touched.len() < hits.len() {
        why.push(format!(
            "sends lines to `{device}` that nothing can take back if one of them cuts Nocturne off, because there is no dead-man switch on this device type"
        ));
    }
    why.join(" and ")
}

/// What the hits are about, each once and in order, for a sentence: one line
/// can be two kinds at once (a policer on a routed management interface is on
/// the way in and on an uplink).
pub fn subjects(hits: &[ProtectedHit]) -> String {
    let mut named: Vec<&str> = Vec::new();
    for hit in hits {
        if !named.contains(&hit.subject.as_str()) {
            named.push(&hit.subject);
        }
    }
    named.join(", ")
}

fn push(hits: &mut Vec<ProtectedHit>, kind: &str, subject: &str, item: &Located, why: String) {
    hits.push(ProtectedHit {
        kind: kind.to_string(),
        subject: subject.to_string(),
        command: item.raw.clone(),
        why,
    });
}

/// The negated form of a line, and the line itself with the negation removed.
fn negation(line: &str) -> (bool, &str) {
    match line
        .strip_prefix("no ")
        .or_else(|| line.strip_prefix("undo "))
    {
        Some(rest) => (true, rest.trim()),
        None => (false, line),
    }
}

fn global_rules(survey: &Survey, item: &Located, hits: &mut Vec<ProtectedHit>) {
    let (negated, bare) = negation(&item.line);
    if bare.starts_with("ip route 0.0.0.0 0.0.0.0") || bare.starts_with("ipv6 route ::/0") {
        push(
            hits,
            "default_route",
            "the default route",
            item,
            format!(
                "This {} the default route. Everything Nocturne reaches through it — including this device, if its session is routed — depends on it.",
                if negated { "removes" } else { "changes" }
            ),
        );
    }
    if bare.starts_with("ip default-gateway") {
        push(
            hits,
            "default_gateway",
            "the default gateway",
            item,
            "This changes the default gateway, which is how a switch without routing answers anything outside its own subnet — including Nocturne.".into(),
        );
    }
    if negated && (bare == "ip routing" || bare.starts_with("ip routing")) {
        push(
            hits,
            "ip_routing",
            "routing",
            item,
            "This turns routing off: every address the device does not have a direct interface on becomes unreachable.".into(),
        );
    }
    for (prefix, kind, what) in [
        ("username ", "access_user", "a login account"),
        ("enable secret", "access_enable", "the enable secret"),
        ("enable password", "access_enable", "the enable password"),
        ("aaa ", "access_aaa", "how logins are authenticated"),
        ("ip ssh ", "access_ssh", "the SSH server"),
        ("crypto key", "access_crypto", "the SSH host key"),
        ("ip http ", "access_http", "the web management server"),
    ] {
        if bare.starts_with(prefix) {
            push(
                hits,
                kind,
                what,
                item,
                format!("This changes {what}, which is how Nocturne logs in to this device."),
            );
        }
    }
    if let Some(acl) = rest(bare, "ip access-list ")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .filter(|name| survey.guarded_acls.contains(*name))
    {
        push(
            hits,
            "access_acl",
            acl,
            item,
            format!(
                "The access list `{acl}` is applied to the management session; changing its entries can lock Nocturne out."
            ),
        );
    }
    if let Some(number) = rest(bare, "access-list ")
        .and_then(|rest| rest.split_whitespace().next())
        .filter(|number| survey.guarded_acls.contains(*number))
    {
        push(
            hits,
            "access_acl",
            number,
            item,
            format!(
                "Access list {number} is applied to the management session; changing its entries can lock Nocturne out."
            ),
        );
    }
    // One line can remove many: `no vlan 10,30-32`.
    let removed = negated
        .then(|| rest(bare, "vlan ").and_then(parse_vlan_ranges))
        .flatten()
        .unwrap_or_default();
    vlans_go(survey, removed, "removing", item, hits);
    if bare.starts_with("spanning-tree mode") || bare.starts_with("spanning-tree vlan") {
        push(
            hits,
            "spanning_tree",
            "spanning tree",
            item,
            "Changing the spanning-tree mode or priority re-converges the topology: links block and unblock across the whole domain.".into(),
        );
    }
    if negated && bare.starts_with("router ") {
        push(
            hits,
            "routing_removal",
            bare,
            item,
            format!(
                "This removes the routing process `{bare}` and every route it learned or advertised."
            ),
        );
    }
    if bare.starts_with("hostname ") || bare.starts_with("sysname ") {
        push(
            hits,
            "hostname",
            bare.split_whitespace().nth(1).unwrap_or(bare),
            item,
            "Renaming the device changes its prompt in the middle of the session; Nocturne follows it, but anything matching on the old name (monitoring, syslog, other tools) will not.".into(),
        );
    }
    // Removing or defaulting an interface from the top level.
    let defaulted = rest(&item.line, "default interface ");
    let removed = negated.then(|| rest(bare, "interface ")).flatten();
    if let Some(name) = defaulted.or(removed) {
        let interface = key(name);
        interface_hits(survey, &interface, item, hits, true);
    }
}

/// VLANs that stop carrying traffic, removed or (`doing`) put out of service.
fn vlans_go(
    survey: &Survey,
    vlans: impl IntoIterator<Item = u16>,
    doing: &str,
    item: &Located,
    hits: &mut Vec<ProtectedHit>,
) {
    for vlan in vlans {
        if let Some(why) = survey.used_vlans.get(&vlan) {
            push(
                hits,
                "vlan_removal",
                &format!("VLAN {vlan}"),
                item,
                format!("{why}; {doing} it takes them off the network."),
            );
        }
        if survey.management_vlan == Some(vlan) {
            push(
                hits,
                "management_vlan",
                &format!("VLAN {vlan}"),
                item,
                format!("VLAN {vlan} carries the address Nocturne reaches this device on."),
            );
        }
    }
}

fn section_rules(survey: &Survey, section: &str, item: &Located, hits: &mut Vec<ProtectedHit>) {
    if let Some(name) = rest(section, "interface ") {
        let interface = key(name);
        if item.line == *section {
            return;
        }
        interface_section_rules(survey, &interface, item, hits);
        return;
    }
    if section.starts_with("line vty") || section.starts_with("line con") {
        if item.line == *section {
            return;
        }
        push(
            hits,
            "access_vty",
            section,
            item,
            format!(
                "`{section}` is how Nocturne (and everybody else) logs in; changing what is configured there can close the door behind this change."
            ),
        );
        return;
    }
    if let Some(name) = rest(section, "ip access-list ")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .filter(|name| survey.guarded_acls.contains(*name))
        && item.line != *section
    {
        push(
            hits,
            "access_acl",
            name,
            item,
            format!(
                "The access list `{name}` guards the management session; this line changes what it lets through."
            ),
        );
        return;
    }
    // A VLAN that is there and carries nothing is gone to everybody in it.
    if let Some(vlans) = rest(section, "vlan ").and_then(parse_vlan_ranges) {
        let doing = match item.line.as_str() {
            "state suspend" => "suspending",
            "shutdown" => "shutting down",
            _ => return,
        };
        vlans_go(survey, vlans, doing, item, hits);
        return;
    }
    if section.starts_with("router ") && item.line != *section {
        let (negated, bare) = negation(&item.line);
        if negated && (bare.starts_with("network ") || bare.starts_with("neighbor ")) {
            push(
                hits,
                "routing_removal",
                section,
                item,
                format!("This removes `{bare}` from `{section}`: the routes it carried disappear."),
            );
        }
    }
}

fn interface_section_rules(
    survey: &Survey,
    interface: &str,
    item: &Located,
    hits: &mut Vec<ProtectedHit>,
) {
    let (negated, bare) = negation(&item.line);
    let is_management = survey.management_interface.as_deref() == Some(interface);
    let pretty = ifname::long(interface);

    if is_management
        && (bare == "shutdown"
            || bare.starts_with("ip address")
            || bare.starts_with("vrf forwarding")
            || bare.starts_with("ip vrf forwarding")
            || bare.starts_with("switchport")
            || bare.starts_with("ip access-group"))
    {
        push(
            hits,
            "management_interface",
            &pretty,
            item,
            format!(
                "`{pretty}` carries the address `{}` Nocturne reaches this device on; this line changes it.",
                survey.management_address
            ),
        );
    }
    if !negated && bare == "shutdown" {
        interface_hits(survey, interface, item, hits, false);
    }
    if bare.starts_with(TRUNK_ALLOWED.trim_end()) {
        trunk_rules(survey, interface, item, negated, bare, hits);
    }
    if is_management && bare.starts_with("ip access-group") {
        // Already reported above as a management-interface hit.
    }
}

/// Shutting down, removing or defaulting an interface that matters.
fn interface_hits(
    survey: &Survey,
    interface: &str,
    item: &Located,
    hits: &mut Vec<ProtectedHit>,
    removal: bool,
) {
    let pretty = ifname::long(interface);
    let action = if removal {
        "removes the configuration of"
    } else {
        "shuts down"
    };
    if survey.management_interface.as_deref() == Some(interface) {
        push(
            hits,
            "management_interface",
            &pretty,
            item,
            format!(
                "This {action} `{pretty}`, which carries the address `{}` Nocturne reaches this device on.",
                survey.management_address
            ),
        );
    }
    if let Some(why) = survey.neighbors.get(interface) {
        push(
            hits,
            "uplink",
            &pretty,
            item,
            format!("This {action} `{pretty}` — {why}."),
        );
    } else if let Some(why) = survey.uplinks.get(interface) {
        push(
            hits,
            "uplink",
            &pretty,
            item,
            format!(
                "This {action} `{pretty}` — {why}, so it probably carries other devices' traffic."
            ),
        );
    }
}

fn trunk_rules(
    survey: &Survey,
    interface: &str,
    item: &Located,
    negated: bool,
    bare: &str,
    hits: &mut Vec<ProtectedHit>,
) {
    let pretty = ifname::long(interface);
    let is_trunk =
        survey.trunks.contains(interface) || survey.trunk_allowed.contains_key(interface);
    if !is_trunk {
        return;
    }
    let current = survey.trunk_allowed.get(interface).cloned().flatten();
    if negated {
        push(
            hits,
            "trunk_allowed",
            &pretty,
            item,
            format!(
                "This removes the allowed-VLAN list of the trunk `{pretty}`, so it goes back to carrying every VLAN."
            ),
        );
        return;
    }
    let Some(list) = rest(bare, TRUNK_ALLOWED) else {
        return;
    };
    if let Some(removed) = rest(list, "remove ") {
        let removed = parse_vlan_ranges(removed).unwrap_or_default();
        if let Some(vlan) = survey.management_vlan.filter(|vlan| removed.contains(vlan)) {
            push(
                hits,
                "management_vlan",
                &pretty,
                item,
                format!(
                    "This takes VLAN {vlan} — the VLAN Nocturne reaches this device on — off the trunk `{pretty}`."
                ),
            );
        }
        if survey.neighbors.contains_key(interface) {
            push(
                hits,
                "trunk_allowed",
                &pretty,
                item,
                format!(
                    "This takes VLAN(s) {} off the trunk `{pretty}`, which has a neighbour: anything in them stops passing over that link.",
                    removed
                        .iter()
                        .map(u16::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        return;
    }
    if list.starts_with("add ") {
        return;
    }
    // A bare list replaces the whole thing. This is the one that black-holes
    // every VLAN that is not in it.
    let wanted = if list == "none" {
        Some(BTreeSet::new())
    } else if list == "all" {
        None
    } else {
        parse_vlan_ranges(list)
    };
    let narrows = match (&current, &wanted) {
        // The trunk carries every VLAN today: any list at all takes VLANs away.
        (None, _) => true,
        (Some(_), None) => false,
        (Some(current), Some(wanted)) => !current.is_subset(wanted),
    };
    if narrows {
        let lost = match (&current, &wanted) {
            (Some(current), Some(wanted)) => current
                .difference(wanted)
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            _ => "every VLAN not in the list".to_string(),
        };
        push(
            hits,
            "trunk_allowed_replace",
            &pretty,
            item,
            format!(
                "`{}` replaces the allowed-VLAN list of the trunk `{pretty}` instead of editing it: {lost} would stop passing over that link the moment it is sent. Use `switchport trunk allowed vlan add …` / `… remove …` instead.",
                item.raw
            ),
        );
    }
}

// ------------------------------------------------------------------- QoS

/// What a QoS line acts on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Landing {
    /// Interfaces (canonical, lower case) whose traffic it acts on.
    interfaces: Vec<String>,
    /// Addresses and prefixes whose traffic it acts on (a RouterOS simple
    /// queue's target).
    addresses: Vec<String>,
    /// What reaches the device itself (control-plane policing).
    control_plane: bool,
    /// The traffic of every interface (a RouterOS queue on `global`; QoS
    /// switched on or off for a whole switch).
    everything: bool,
    /// What it acts on cannot be told from the line and the configuration.
    unknown: Option<String>,
    /// What the line changes, when that is not where it lands.
    via: Option<Via>,
}

/// The section a line changes on its way to the interfaces it lands on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Via {
    Policy(String),
    ClassMap(String),
    Template(String),
}

/// `key=value` on a lower-cased RouterOS line, quotes taken off.
fn property(line: &str, key: &str) -> Option<String> {
    line.split_whitespace()
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('='))
        .map(|value| value.trim_matches('"').to_string())
        .filter(|value| !value.is_empty())
}

/// The lines that hold traffic back: a policy attached, a policer, a shaper,
/// a rate limit — added, changed or taken away. `auto qos` is one of them
/// because it writes policies and policers of its own.
fn holds_back(bare: &str) -> bool {
    [
        "service-policy",
        "police",
        "shape",
        "rate-limit",
        "traffic-shape",
        "srr-queue bandwidth limit",
        "srr-queue bandwidth shape",
        "auto qos",
    ]
    .iter()
    .any(|word| bare == *word || bare.starts_with(&format!("{word} ")))
}

/// `template NAME` (an interface template) or `port-profile [type KIND]
/// NAME` → `NAME`.
fn template_name(section: &str) -> Option<&str> {
    let words: Vec<&str> = section.split_whitespace().collect();
    match words.as_slice() {
        ["template", name] | ["port-profile", name] | ["port-profile", "type", _, name] => {
            Some(name)
        }
        _ => None,
    }
}

/// `source template NAME` / `inherit port-profile NAME` on an interface →
/// `NAME`.
fn template_source(line: &str) -> Option<&str> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["source", "template", name] | ["inherit", "port-profile", name] => Some(name),
        _ => None,
    }
}

/// Where a modular-QoS line lands.
///
/// * On an interface (or several, through `interface range`) or the control
///   plane, a line that holds traffic back lands there, and so does `source
///   template` / `inherit port-profile` naming a template that holds traffic
///   back.
/// * In a template or a port profile, it lands on every interface that takes
///   the template.
/// * In a policy map, any line that changes it — a class added or taken out,
///   an action, a child policy — lands wherever the policy applies in the
///   running configuration, directly or inside another policy; in a class
///   map, wherever a policy that uses the class map applies. Such a change
///   names no interface at all, and it is the one most likely to hold back
///   the session Nocturne works over without anybody noticing.
/// * `mls qos` and `auto qos` at the top level switch QoS on or off for the
///   whole switch: from then on every port queues and marks differently, the
///   management port among them.
///
/// A policy, class map or template used nowhere lands nowhere: attaching it
/// is the line that lands.
fn mqc_landing(survey: &Survey, holding: &HashSet<String>, item: &Located) -> Option<Landing> {
    let (_, bare) = negation(&item.line);
    let Some(first) = item.sections.first() else {
        let global =
            bare == "mls qos" || bare.starts_with("mls qos ") || bare.starts_with("auto qos");
        return global.then(|| Landing {
            everything: true,
            ..Landing::default()
        });
    };
    if item.line == *first || matches!(item.line.as_str(), "exit" | "end" | "quit" | "return") {
        return None;
    }
    if first == "control-plane" || first.starts_with("control-plane ") {
        return holds_back(bare).then(|| Landing {
            control_plane: true,
            ..Landing::default()
        });
    }
    if first.starts_with("interface ") {
        let template = template_source(bare).is_some_and(|name| holding.contains(name));
        if !holds_back(bare) && !template {
            return None;
        }
        return Some(Landing {
            interfaces: item
                .sections
                .iter()
                .filter_map(|section| rest(section, "interface "))
                .map(key)
                .collect(),
            ..Landing::default()
        });
    }
    if let Some(name) = template_name(first) {
        if !holds_back(bare) {
            return None;
        }
        return Some(Landing {
            interfaces: survey.templates.get(name).cloned().unwrap_or_default(),
            via: Some(Via::Template(name.to_string())),
            ..Landing::default()
        });
    }
    if bare.starts_with("description ") {
        return None;
    }
    let words: Vec<&str> = first.split_whitespace().collect();
    let (applies, via) = match words.as_slice() {
        ["policy-map", policy] => {
            // Entering a class the policy already has changes nothing; a
            // class it does not have yet changes what its other classes take.
            let entered = item
                .sections
                .get(1)
                .filter(|open| **open == item.line)
                .and_then(|open| rest(open, "class "));
            if let Some(class) = entered
                && survey
                    .qos_classes
                    .get(*policy)
                    .is_some_and(|classes| classes.iter().any(|known| known == class))
            {
                return None;
            }
            (
                survey.qos_applies.get(*policy).cloned().unwrap_or_default(),
                Via::Policy(policy.to_string()),
            )
        }
        ["class-map", "match-any" | "match-all", class] | ["class-map", class] => (
            survey
                .class_applies
                .get(*class)
                .cloned()
                .unwrap_or_default(),
            Via::ClassMap(class.to_string()),
        ),
        _ => return None,
    };
    Some(Landing {
        control_plane: applies
            .iter()
            .any(|section| section.starts_with("control-plane")),
        interfaces: applies
            .iter()
            .filter_map(|section| rest(section, "interface "))
            .map(key)
            .collect(),
        via: Some(via),
        ..Landing::default()
    })
}

/// Whether the traffic of `interface` includes the session Nocturne reaches
/// the device over: `Some((true, how))` when it does, `Some((false, how))`
/// when the configuration cannot tell (taken the cautious way), `None` when
/// it does not. `how` completes a sentence that starts with the interface.
fn carries_management(survey: &Survey, interface: &str, depth: usize) -> Option<(bool, String)> {
    let management = survey.management_interface.as_deref()?;
    let shown = ifname::long(management);
    if interface == management {
        return Some((
            true,
            "is the interface Nocturne reaches this device through".into(),
        ));
    }
    // An address on a loopback or a tunnel is on no port of its own: the
    // session comes in through whichever port routing sends it to (or the
    // tunnel rides), and the configuration does not say which. So any port
    // may carry it, and is taken to — as when the address is on no
    // interface at all.
    if link_less(management) && !link_less(interface) {
        return Some((
            false,
            format!(
                "may carry the session: Nocturne reaches this device on `{shown}`, which is on no port of its own, so the session comes in through whichever port routing sends it to"
            ),
        ));
    }
    if depth > 4 {
        return None;
    }
    if parent_of(survey, management).as_deref() == Some(interface) {
        return Some((
            true,
            format!(
                "carries `{shown}`, the interface Nocturne reaches this device through, which is configured on it"
            ),
        ));
    }
    if parent_of(survey, interface).as_deref() == Some(management) {
        return Some((
            true,
            format!(
                "is configured on `{shown}`, the interface Nocturne reaches this device through, and shares its port"
            ),
        ));
    }
    if let Some(bundle) = survey
        .ports
        .get(interface)
        .and_then(|port| port.member_of.clone())
    {
        let (sure, how) = carries_management(survey, &bundle, depth + 1)?;
        return Some((
            sure,
            format!("is a member of `{}`, which {how}", ifname::long(&bundle)),
        ));
    }
    let vlan = survey.management_vlan?;
    let (sure, how) = carries_vlan(survey, interface, vlan)?;
    Some((
        sure,
        format!(
            "{how}, and Nocturne reaches this device through `{shown}`, the switch interface of that VLAN"
        ),
    ))
}

/// An interface no traffic arrives on by itself (canonical, lower case): a
/// loopback, a tunnel, the null interface.
fn link_less(interface: &str) -> bool {
    ["loopback", "tunnel", "null"]
        .iter()
        .any(|kind| interface.starts_with(kind))
}

/// The interface `interface` is carried on: an IOS sub-interface's port
/// (`gigabitethernet0/1.10` → `gigabitethernet0/1`), a RouterOS VLAN
/// interface's.
fn parent_of(survey: &Survey, interface: &str) -> Option<String> {
    if let Some(parent) = survey
        .ports
        .get(interface)
        .and_then(|port| port.carried_on.clone())
    {
        return Some(parent);
    }
    let (parent, unit) = interface.rsplit_once('.')?;
    (!parent.is_empty() && !unit.is_empty() && unit.chars().all(|c| c.is_ascii_digit()))
        .then(|| parent.to_string())
}

/// Does the switch port `interface` carry `vlan`? Same answer shape as
/// [`carries_management`].
fn carries_vlan(survey: &Survey, interface: &str, vlan: u16) -> Option<(bool, String)> {
    const LOGICAL: [&str; 9] = [
        "vlan", "loopback", "tunnel", "null", "bvi", "dialer", "virtual-", "nve", "mgmt",
    ];
    if LOGICAL.iter().any(|kind| interface.starts_with(kind)) || interface.contains('.') {
        return None;
    }
    let Some(port) = survey.ports.get(interface) else {
        return Some((
            false,
            format!(
                "may carry VLAN {vlan}: it is not in the running configuration, so what it carries cannot be told"
            ),
        ));
    };
    if port.routed {
        return None;
    }
    if survey.trunks.contains(interface) {
        return match survey.trunk_allowed.get(interface) {
            None | Some(None) => Some((
                true,
                format!("is a trunk that carries every VLAN, VLAN {vlan} among them"),
            )),
            Some(Some(allowed)) if allowed.contains(&vlan) => {
                Some((true, format!("is a trunk that carries VLAN {vlan}")))
            }
            Some(Some(_)) => None,
        };
    }
    if port.voice_vlan == Some(vlan) {
        return Some((true, format!("carries VLAN {vlan} as its voice VLAN")));
    }
    if port.access {
        return (port.access_vlan.unwrap_or(1) == vlan)
            .then(|| (true, format!("is an access port in VLAN {vlan}")));
    }
    Some((
        false,
        format!(
            "may carry VLAN {vlan}: no switchport mode is configured on it, so it is in whatever mode the platform starts a port in — an access port in VLAN 1, or a trunk if its neighbour asks for one"
        ),
    ))
}

/// Where a RouterOS queue line lands: a simple queue on its `target`
/// (addresses or interfaces), a queue tree on the interface at the root of
/// its parents — followed through the queues of the configuration and of the
/// change itself.
fn queue_landing(parents: &HashMap<String, String>, line: &str) -> Option<Landing> {
    if !line.starts_with("/queue") || line.starts_with("/queue type") {
        return None;
    }
    if line.starts_with("/queue simple") {
        let Some(target) = property(line, "target") else {
            return Some(Landing {
                unknown: Some("the line names no `target=`".into()),
                ..Landing::default()
            });
        };
        let mut landing = Landing::default();
        for entry in target.split(',').filter(|entry| !entry.is_empty()) {
            if entry.starts_with(|c: char| c.is_ascii_digit()) || entry.contains(':') {
                landing.addresses.push(entry.to_string());
            } else {
                landing.interfaces.push(key(entry));
            }
        }
        return Some(landing);
    }
    if line.starts_with("/queue tree") {
        let Some(mut at) = property(line, "parent") else {
            return Some(Landing {
                unknown: Some("the line names no `parent=`".into()),
                ..Landing::default()
            });
        };
        let mut hops = 0;
        while let Some(next) = parents.get(&at)
            && hops < 16
        {
            at = next.clone();
            hops += 1;
        }
        if at == "global" {
            return Some(Landing {
                everything: true,
                ..Landing::default()
            });
        }
        return Some(Landing {
            interfaces: vec![key(&at)],
            ..Landing::default()
        });
    }
    Some(Landing {
        unknown: Some("Nocturne does not read this kind of queue line".into()),
        ..Landing::default()
    })
}

/// Does the address or prefix `entry` take in `address`? `None`: one of the
/// two is not an IPv4 address Nocturne can compare.
fn covers(entry: &str, address: &str) -> Option<bool> {
    let address: std::net::Ipv4Addr = address.parse().ok()?;
    let (network, length) = match entry.split_once('/') {
        Some((network, length)) => (network, length.parse::<u32>().ok()?),
        None => (entry, 32),
    };
    let network: std::net::Ipv4Addr = network.parse().ok()?;
    if length > 32 {
        return None;
    }
    let mask = if length == 0 {
        0
    } else {
        u32::MAX << (32 - length)
    };
    Some(u32::from(network) & mask == u32::from(address) & mask)
}

/// The two QoS kinds. A fact Nocturne does not have — which interface
/// carries its session, whether a port is an uplink, what a line acts on —
/// is taken the cautious way, and the reason says it was not known.
fn qos_hits(survey: &Survey, landing: &Landing, item: &Located, hits: &mut Vec<ProtectedHit>) {
    let address = &survey.management_address;
    let lands = |subject: &str| match &landing.via {
        None => format!("`{}` lands on {subject}", item.raw),
        Some(Via::Policy(policy)) => format!(
            "`{}` changes `policy-map {policy}`, which applies on {subject}",
            item.raw
        ),
        Some(Via::ClassMap(class)) => format!(
            "`{}` changes `class-map {class}`, which a policy that applies on {subject} uses",
            item.raw
        ),
        Some(Via::Template(template)) => format!(
            "`{}` changes the template `{template}`, which {subject} takes",
            item.raw
        ),
    };
    // The way Nocturne reaches the device. A lab device is reached over the
    // simulator's console line, which no interface, queue or control-plane
    // policer carries.
    let management: Option<(String, String)> = if survey.console_session {
        None
    } else if landing.everything {
        Some((
            "every interface".into(),
            "It acts on the traffic of every interface, the session Nocturne reaches this device over included: a policer or shaper there can hold that session back or cut it.".into(),
        ))
    } else if landing.control_plane {
        Some((
            "the control plane".into(),
            "It polices what reaches the device itself, and the session Nocturne reaches it over is part of that.".into(),
        ))
    } else if let Some(why) = &landing.unknown {
        Some((
            "the management session".into(),
            format!(
                "Nocturne cannot tell what this acts on ({why}), so it may hold back the session Nocturne reaches this device over at `{address}`."
            ),
        ))
    } else {
        let on_interface = match &survey.management_interface {
            // The interface itself, the port under it, the members of its
            // port-channel, the ports that carry its VLAN — a sure answer
            // first, then one that cannot be told and is taken the cautious
            // way.
            Some(_) => {
                let related: Vec<(&String, bool, String)> = landing
                    .interfaces
                    .iter()
                    .filter_map(|landed| {
                        carries_management(survey, landed, 0).map(|(sure, how)| (landed, sure, how))
                    })
                    .collect();
                related
                    .iter()
                    .find(|(_, sure, _)| *sure)
                    .or_else(|| related.first())
                    .map(|(landed, sure, how)| {
                        let pretty = ifname::long(landed);
                        let why = if *sure {
                            format!(
                                "{}, which {how}: a policer or shaper there can hold back or cut the session Nocturne reaches this device over at `{address}`.",
                                lands(&format!("`{pretty}`"))
                            )
                        } else {
                            format!(
                                "{}, which {how}. Nocturne cannot tell, so it takes the cautious view: if it does, a policer or shaper there can hold back or cut the session Nocturne reaches this device over at `{address}`.",
                                lands(&format!("`{pretty}`"))
                            )
                        };
                        (pretty, why)
                    })
            }
            None => landing.interfaces.first().map(|landed| {
                let pretty = ifname::long(landed);
                (
                    pretty.clone(),
                    format!(
                        "Nocturne reaches this device at `{address}`, which is on none of its interfaces, so it cannot tell whether `{pretty}` carries that session; if it does, a policer or shaper there can hold it back or cut it."
                    ),
                )
            }),
        };
        let on_address = landing.addresses.iter().find_map(|entry| {
            match covers(entry, address) {
                Some(true) => Some((
                    address.clone(),
                    format!(
                        "{}, whose traffic includes the address `{address}` Nocturne reaches this device on: a queue there can hold that session back.",
                        lands(&format!("`{entry}`"))
                    ),
                )),
                Some(false) => None,
                None => Some((
                    address.clone(),
                    format!(
                        "Nocturne cannot tell whether `{entry}` takes in `{address}`, the address it reaches this device on; if it does, a queue there can hold that session back."
                    ),
                )),
            }
        });
        on_interface.or(on_address)
    };
    if let Some((subject, why)) = management {
        push(hits, QOS_ON_MANAGEMENT, &subject, item, why);
    }

    // The traffic of other devices.
    if landing.everything {
        push(
            hits,
            QOS_ON_UPLINK,
            "every interface",
            item,
            "It acts on the traffic of every interface, the uplinks among them.".into(),
        );
    }
    for interface in &landing.interfaces {
        let pretty = ifname::long(interface);
        let why = if let Some(why) = survey.neighbors.get(interface) {
            format!(
                "`{pretty}` — {why}: a policy there acts on the traffic of everything behind it."
            )
        } else if let Some(why) = survey.uplinks.get(interface) {
            format!(
                "`{pretty}` — {why}, so it probably carries other devices' traffic, and a policy there acts on all of it."
            )
        } else if !survey.neighbors_collected {
            format!(
                "No neighbours have been collected from this device, so Nocturne cannot tell whether `{pretty}` is an uplink; if it is, a policy there acts on the traffic of everything behind it."
            )
        } else {
            continue;
        };
        push(hits, QOS_ON_UPLINK, &pretty, item, why);
    }
}

fn routeros_rules(survey: &Survey, item: &Located, hits: &mut Vec<ProtectedHit>) {
    // `chain="input"`, as a `find` has to write it, is the same chain.
    let line = &item.line.replace('"', "");
    for (prefix, kind, what) in [
        (
            "/ip service",
            "access_service",
            "the management services (SSH, API, Winbox)",
        ),
        ("/user", "access_user", "the login accounts"),
        ("/ip ssh", "access_ssh", "the SSH server"),
    ] {
        if line.starts_with(prefix) {
            push(
                hits,
                kind,
                what,
                item,
                format!("This changes {what}, which is how Nocturne logs in to this router."),
            );
        }
    }
    if line.starts_with("/ip firewall filter") && line.contains("chain=input") {
        push(
            hits,
            "access_firewall",
            "the input firewall chain",
            item,
            "This changes the firewall chain that decides who may reach the router itself.".into(),
        );
    }
    if line.starts_with("/ip route") && line.contains("dst-address=0.0.0.0/0") {
        push(
            hits,
            "default_route",
            "the default route",
            item,
            "This changes the router's default route.".into(),
        );
    }
    if line.starts_with("/ip address") && line.contains(&survey.management_address) {
        push(
            hits,
            "management_interface",
            survey
                .management_interface
                .as_deref()
                .unwrap_or("the management address"),
            item,
            format!(
                "This line touches `{}`, the address Nocturne reaches this router on.",
                survey.management_address
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNNING: &str = "\
hostname SW1
vlan 10
 name users
vlan 20
 name voice
interface GigabitEthernet0/1
 description uplink
 switchport mode trunk
 switchport trunk allowed vlan 10,20
interface GigabitEthernet0/2
 switchport mode access
 switchport access vlan 10
interface Vlan1
 ip address 10.0.0.2 255.255.255.0
 ip access-group MGMT in
ip default-gateway 10.0.0.1
ip access-list extended MGMT
 permit ip 10.9.0.0 0.0.0.255 any
line vty 0 4
 access-class VTY in
 transport input ssh
";

    fn device() -> Device {
        Device {
            id: "dev1".into(),
            name: "SW1".into(),
            address: "10.0.0.2".into(),
            ..Device::default()
        }
    }

    fn surveyed() -> Survey {
        let tree = ConfigTree::parse(RUNNING, Syntax::Ios);
        survey(
            &device(),
            &tree,
            Syntax::Ios,
            &[Neighbor {
                local_interface: "GigabitEthernet0/1".into(),
                device: "CORE1".into(),
                ..Neighbor::default()
            }],
            &[],
        )
    }

    fn kinds(lines: &[&str]) -> Vec<String> {
        let commands: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        detect(&device(), &surveyed(), &commands, Syntax::Ios)
            .into_iter()
            .map(|hit| hit.kind)
            .collect()
    }

    #[test]
    fn the_survey_finds_what_matters_on_this_device() {
        let survey = surveyed();
        assert_eq!(survey.management_interface.as_deref(), Some("vlan1"));
        assert_eq!(survey.management_vlan, Some(1));
        assert!(survey.trunks.contains("gigabitethernet0/1"));
        assert!(survey.neighbors.contains_key("gigabitethernet0/1"));
        assert!(survey.uplinks.contains_key("vlan1"), "a routed interface");
        assert_eq!(
            survey.trunk_allowed.get("gigabitethernet0/1"),
            Some(&Some([10u16, 20].into_iter().collect()))
        );
        assert!(survey.used_vlans.contains_key(&10) && survey.used_vlans.contains_key(&20));
        // Names are compared in lower case: `VTY` and `vty` are different
        // access lists on IOS, but treating them as one can only over-protect.
        assert!(survey.guarded_acls.contains("vty") && survey.guarded_acls.contains("mgmt"));
        assert!(survey.notes.is_empty(), "{:?}", survey.notes);
    }

    #[test]
    fn a_device_whose_address_is_nowhere_in_its_configuration_says_so() {
        let mut device = device();
        device.address = "switch.example.com".into();
        let tree = ConfigTree::parse(RUNNING, Syntax::Ios);
        let survey = survey(&device, &tree, Syntax::Ios, &[], &[]);
        assert!(survey.management_interface.is_none());
        assert!(
            survey
                .notes
                .iter()
                .any(|note| note.contains("not configured on any of its interfaces")),
            "{:?}",
            survey.notes
        );
        assert!(
            survey
                .notes
                .iter()
                .any(|note| note.contains("No LLDP/CDP neighbours")),
            "{:?}",
            survey.notes
        );
    }

    #[test]
    fn every_way_of_writing_the_same_dangerous_line_is_caught() {
        // Case, spacing and section distance make no difference.
        for lines in [
            vec!["interface Vlan1", "shutdown"],
            vec!["INTERFACE VLAN1", "SHUTDOWN"],
            vec!["interface   vlan1", "   shutdown  "],
            vec!["interface Vlan1", "description x", "shutdown"],
            vec![
                "interface GigabitEthernet0/2",
                "description a quiet port",
                "exit",
                "interface Vlan1",
                "shutdown",
            ],
            vec!["interface range Vlan1 , GigabitEthernet0/2", "shutdown"],
            vec!["no interface Vlan1"],
            vec!["default interface Vlan1"],
        ] {
            assert!(
                kinds(&lines).contains(&"management_interface".to_string()),
                "{lines:?} → {:?}",
                kinds(&lines)
            );
        }
    }

    #[test]
    fn a_replacing_trunk_list_is_caught_but_a_delta_is_not() {
        let narrowing = kinds(&[
            "interface GigabitEthernet0/1",
            "switchport trunk allowed vlan 10",
        ]);
        assert!(narrowing.contains(&"trunk_allowed_replace".to_string()));

        // Adding and removing explicitly is the safe form.
        assert!(
            !kinds(&[
                "interface GigabitEthernet0/1",
                "switchport trunk allowed vlan add 30",
            ])
            .contains(&"trunk_allowed_replace".to_string())
        );
        // A list that only widens takes nothing away.
        assert!(
            !kinds(&[
                "interface GigabitEthernet0/1",
                "switchport trunk allowed vlan 10,20,30",
            ])
            .contains(&"trunk_allowed_replace".to_string())
        );
        // Removing VLANs from a trunk with a neighbour is still worth a look.
        assert!(
            kinds(&[
                "interface GigabitEthernet0/1",
                "switchport trunk allowed vlan remove 20",
            ])
            .contains(&"trunk_allowed".to_string())
        );
        // A port that is not a trunk today cannot black-hole anything.
        assert!(
            !kinds(&[
                "interface GigabitEthernet0/2",
                "switchport mode trunk",
                "switchport trunk allowed vlan 10",
            ])
            .contains(&"trunk_allowed_replace".to_string())
        );
    }

    #[test]
    fn the_way_in_is_protected_including_the_access_lists_that_guard_it() {
        for (lines, expected) in [
            (vec!["line vty 0 4", "transport input telnet"], "access_vty"),
            (
                vec!["ip access-list extended VTY", "10 deny ip any any"],
                "access_acl",
            ),
            (vec!["ip access-list extended MGMT", "no 10"], "access_acl"),
            (vec!["no username admin"], "access_user"),
            (vec!["enable secret 0 hunter2"], "access_enable"),
            (vec!["aaa new-model"], "access_aaa"),
            (vec!["no ip ssh version 2"], "access_ssh"),
            (vec!["crypto key zeroize rsa"], "access_crypto"),
            (vec!["no ip default-gateway 10.0.0.1"], "default_gateway"),
            (vec!["no ip routing"], "ip_routing"),
            (vec!["no router ospf 1"], "routing_removal"),
            (
                vec!["router ospf 1", "no network 10.0.0.0 0.0.0.255 area 0"],
                "routing_removal",
            ),
            (vec!["no vlan 10"], "vlan_removal"),
            // Several on one line used to pass for none.
            (vec!["no vlan 8-12,40"], "vlan_removal"),
            (vec!["no vlan 1-3,40"], "management_vlan"),
            // A VLAN that is still there, and carries nothing.
            (vec!["vlan 10", "state suspend"], "vlan_removal"),
            (vec!["vlan 8-12,40", "shutdown"], "vlan_removal"),
            (vec!["vlan 1", "shutdown"], "management_vlan"),
            (vec!["spanning-tree vlan 10 priority 4096"], "spanning_tree"),
            (vec!["hostname OTHER"], "hostname"),
        ] {
            assert!(
                kinds(&lines).contains(&expected.to_string()),
                "{lines:?} should be `{expected}`, got {:?}",
                kinds(&lines)
            );
        }
        // An access list nobody has applied to the way in is ordinary work.
        assert!(kinds(&["ip access-list extended GUESTS", "permit ip any any"]).is_empty());
    }

    #[test]
    fn ordinary_access_port_work_hits_nothing() {
        assert!(
            kinds(&[
                "interface GigabitEthernet0/2",
                "description desk 14",
                "switchport access vlan 20",
                "exit",
                "vlan 30",
                "name guests",
                "exit",
                "ntp server 192.0.2.1",
            ])
            .is_empty()
        );
    }

    fn qos_kinds(device: &Device, survey: &Survey, lines: &[&str], syntax: Syntax) -> Vec<String> {
        let commands: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        detect(device, survey, &commands, syntax)
            .into_iter()
            .filter(|hit| hit.kind.starts_with("qos_"))
            .map(|hit| hit.kind)
            .collect()
    }

    #[test]
    fn qos_on_the_way_in_is_critical_and_on_an_uplink_high() {
        // Vlan1 carries the address Nocturne uses; Gi0/1 is a trunk with a
        // neighbour; Gi0/2 is an access port, and neighbours were collected.
        let (device, survey) = (device(), surveyed());
        let kinds = |lines: &[&str]| qos_kinds(&device, &survey, lines, Syntax::Ios);
        for lines in [
            vec!["interface Vlan1", "service-policy input LIMIT"],
            vec!["interface Vlan1", "no service-policy output SHAPE"],
            vec![
                "interface Vlan1",
                "rate-limit input 64000 8000 8000 conform-action transmit exceed-action drop",
            ],
            vec!["INTERFACE VLAN1", "SERVICE-POLICY INPUT LIMIT"],
        ] {
            // Vlan1 is routed, so it counts as an uplink as well.
            assert!(
                kinds(&lines).contains(&QOS_ON_MANAGEMENT.to_string()),
                "{lines:?}"
            );
        }
        assert_eq!(
            kinds(&[
                "interface GigabitEthernet0/1",
                "service-policy output SHAPE"
            ]),
            vec![QOS_ON_UPLINK]
        );
        assert!(kinds(&["interface GigabitEthernet0/2", "service-policy input MARK"]).is_empty());
        // What only classifies or describes is not a policy landing anywhere.
        assert!(kinds(&["interface Vlan1", "description managed"]).is_empty());
        assert!(kinds(&["class-map match-any VOICE", "match dscp ef"]).is_empty());
        // The critical one decides the level, as for the other management kinds.
        assert!(
            is_management_or_access(QOS_ON_MANAGEMENT) && !is_management_or_access(QOS_ON_UPLINK)
        );
    }

    #[test]
    fn a_policer_or_shaper_lands_wherever_its_policy_applies() {
        let running = format!(
            "{RUNNING}policy-map LIMIT\n class class-default\n  police 64000\npolicy-map CHILD\n class class-default\n  set dscp default\npolicy-map PARENT\n class class-default\n  shape average 8000000\n  service-policy CHILD\npolicy-map SPARE\n class class-default\n  shape average 1000000\n"
        )
        .replace(" ip access-group MGMT in\n", " ip access-group MGMT in\n service-policy input LIMIT\n")
        .replace(" description uplink\n", " description uplink\n service-policy output PARENT\n");
        let survey = survey(
            &device(),
            &ConfigTree::parse(&running, Syntax::Ios),
            Syntax::Ios,
            &[Neighbor {
                local_interface: "GigabitEthernet0/1".into(),
                device: "CORE1".into(),
                ..Neighbor::default()
            }],
            &[],
        );
        let kinds = |lines: &[&str]| qos_kinds(&device(), &survey, lines, Syntax::Ios);
        assert!(
            kinds(&["policy-map LIMIT", "class class-default", "police 8000"])
                .contains(&QOS_ON_MANAGEMENT.to_string())
        );
        // A child policy applies where its parent is attached.
        assert_eq!(
            kinds(&["policy-map CHILD", "class class-default", "police 8000"]),
            vec![QOS_ON_UPLINK]
        );
        assert_eq!(
            kinds(&[
                "policy-map PARENT",
                "class class-default",
                "exit",
                "class class-default",
                "shape average 4000000"
            ]),
            vec![QOS_ON_UPLINK]
        );
        // A policy attached nowhere holds nothing back until it is attached.
        assert!(
            kinds(&[
                "policy-map SPARE",
                "class class-default",
                "shape average 2000000"
            ])
            .is_empty()
        );
    }

    #[test]
    fn a_qos_fact_nocturne_does_not_have_is_taken_the_cautious_way_and_said() {
        let tree = ConfigTree::parse(RUNNING, Syntax::Ios);
        let mut far = device();
        far.address = "switch.example.com".into();
        let unknown = survey(&far, &tree, Syntax::Ios, &[], &[]);
        assert!(!unknown.neighbors_collected);
        let hits = detect(
            &far,
            &unknown,
            &[
                "interface GigabitEthernet0/2".to_string(),
                "service-policy input MARK".to_string(),
            ],
            Syntax::Ios,
        );
        let management = hits
            .iter()
            .find(|hit| hit.kind == QOS_ON_MANAGEMENT)
            .expect("management");
        assert!(management.why.contains("cannot tell"), "{}", management.why);
        let uplink = hits
            .iter()
            .find(|hit| hit.kind == QOS_ON_UPLINK)
            .expect("uplink");
        assert!(
            uplink.why.contains("No neighbours have been collected"),
            "{}",
            uplink.why
        );

        // A lab device is reached over the simulator's console: no interface
        // carries its session, which is a fact and not a gap.
        let mut lab = far.clone();
        lab.lab = Some(nocturne_app::model::LabRef {
            lab_id: "lab".into(),
            node: "SW1".into(),
        });
        let console = survey(&lab, &tree, Syntax::Ios, &[], &[]);
        let kinds = qos_kinds(
            &lab,
            &console,
            &["interface GigabitEthernet0/2", "service-policy input MARK"],
            Syntax::Ios,
        );
        assert_eq!(
            kinds,
            vec![QOS_ON_UPLINK],
            "the uplink fact is still unknown"
        );
        // Nor do QoS for the whole switch or control-plane policing reach a
        // console line; they still reach every uplink.
        for lines in [
            vec!["mls qos"],
            vec!["control-plane", "service-policy input COPP"],
        ] {
            let kinds = qos_kinds(&lab, &console, &lines, Syntax::Ios);
            assert!(
                !kinds.contains(&QOS_ON_MANAGEMENT.to_string()),
                "{lines:?}: {kinds:?}"
            );
        }
        assert_eq!(
            qos_kinds(&lab, &console, &["mls qos"], Syntax::Ios),
            vec![QOS_ON_UPLINK]
        );
    }

    #[test]
    fn control_plane_policing_is_on_the_way_in() {
        let kinds = qos_kinds(
            &device(),
            &surveyed(),
            &["control-plane", "service-policy input COPP"],
            Syntax::Ios,
        );
        assert_eq!(kinds, vec![QOS_ON_MANAGEMENT]);
    }

    #[test]
    fn a_routeros_queue_over_the_management_address_or_interface_is_protected() {
        let running = "/ip address add address=192.168.88.1/24 interface=ether2\n/queue tree add name=wan parent=ether1 max-limit=20M\n";
        let mut router = device();
        router.address = "192.168.88.1".into();
        let survey = survey(
            &router,
            &ConfigTree::parse(running, Syntax::Routeros),
            Syntax::Routeros,
            &[],
            &[],
        );
        let kinds = |line: &str| qos_kinds(&router, &survey, &[line], Syntax::Routeros);
        assert_eq!(
            kinds("/queue simple add name=all target=192.168.88.0/24 max-limit=1M/1M"),
            vec![QOS_ON_MANAGEMENT]
        );
        assert!(
            kinds(
                "/queue simple add name=sub-1042 target=192.168.88.251/32 max-limit=5000k/15000k"
            )
            .is_empty()
        );
        assert_eq!(
            kinds("/queue tree add name=mgmt parent=ether2 max-limit=1M").len(),
            2,
            "on the management interface, and its uplink status unknown"
        );
        assert!(
            kinds("/queue tree add name=mgmt parent=ether2 max-limit=1M")
                .contains(&QOS_ON_MANAGEMENT.to_string())
        );
        // Through its parent `wan` to ether1: not the management interface,
        // and nobody has said whether ether1 is an uplink.
        assert_eq!(
            kinds("/queue tree add name=wan-voice parent=wan packet-mark=wan-voice priority=1"),
            vec![QOS_ON_UPLINK]
        );
        let global = kinds("/queue tree add name=all parent=global max-limit=100M");
        assert!(
            global.contains(&QOS_ON_MANAGEMENT.to_string())
                && global.contains(&QOS_ON_UPLINK.to_string())
        );
        // A line that does not say what it acts on.
        assert_eq!(
            kinds("/queue simple set [find name=sub-1042] max-limit=1M/1M"),
            vec![QOS_ON_MANAGEMENT]
        );
        assert!(kinds("/queue type add name=pcq-down kind=pcq").is_empty());
    }

    #[test]
    fn a_routeros_line_is_judged_by_the_item_it_finds() {
        let running = "/ip address add address=192.168.88.1/24 interface=ether2 comment=office\n/ip route add gateway=192.168.88.254\n/ip firewall filter add chain=input action=accept comment=mgmt\n/queue simple add name=q1 target=10.20.10.0/24 max-limit=1M/1M\n/queue simple add name=q2 target=ether2 max-limit=1M/1M\n";
        let mut router = device();
        router.address = "192.168.88.1".into();
        let survey = survey(
            &router,
            &ConfigTree::parse(running, Syntax::Routeros),
            Syntax::Routeros,
            &[],
            &[],
        );
        let kinds = |line: &str| -> Vec<String> {
            detect(&router, &survey, &[line.to_string()], Syntax::Routeros)
                .into_iter()
                .map(|hit| hit.kind)
                .collect()
        };
        assert_eq!(
            kinds("/ip address remove [find where comment=\"office\"]"),
            vec!["management_interface"]
        );
        assert_eq!(
            kinds("/ip firewall filter set [find where comment=\"mgmt\"] action=drop"),
            vec!["access_firewall"]
        );
        // An export leaves the destination of a default route out.
        assert_eq!(
            kinds("/ip route remove [find where gateway=\"192.168.88.254\"]"),
            vec!["default_route"]
        );
        // The queue says whose traffic it holds, and that is not ours.
        assert!(kinds("/queue simple set [find where name=\"q1\"] max-limit=5M/5M").is_empty());
        assert_eq!(
            kinds("/queue simple set [find where name=\"q1\"] target=192.168.88.0/24"),
            vec![QOS_ON_MANAGEMENT]
        );
        assert!(
            kinds("/queue simple remove [find where name=\"q2\"]")
                .contains(&QOS_ON_MANAGEMENT.to_string())
        );
    }

    #[test]
    fn an_interface_range_is_expanded_and_nested_sections_keep_their_parent() {
        let located = locate(
            &[
                "interface range Gi0/1 - 3, Gi0/9".to_string(),
                "shutdown".into(),
            ],
            Syntax::Ios,
        );
        assert_eq!(
            located[1].sections,
            vec![
                "interface gi0/1",
                "interface gi0/2",
                "interface gi0/3",
                "interface gi0/9"
            ]
        );
        let nested = locate(
            &[
                "router bgp 65001".to_string(),
                "address-family ipv4".into(),
                "no network 10.0.0.0 mask 255.255.255.0".into(),
            ],
            Syntax::Ios,
        );
        assert_eq!(
            nested[2].sections,
            vec!["router bgp 65001", "address-family ipv4"]
        );
    }

    // ------------------------------------------------- QoS on the way in

    /// The device as `config` describes it, reached at `address`, with its
    /// neighbours collected (none).
    fn surveyed_as(config: &str, address: &str) -> (Device, Survey) {
        let mut device = device();
        device.address = address.into();
        let survey = survey(
            &device,
            &ConfigTree::parse(config, Syntax::Ios),
            Syntax::Ios,
            &[],
            &[],
        );
        (device, survey)
    }

    fn management_hit(device: &Device, survey: &Survey, lines: &[&str]) -> Option<ProtectedHit> {
        let commands: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        detect(device, survey, &commands, Syntax::Ios)
            .into_iter()
            .find(|hit| hit.kind == QOS_ON_MANAGEMENT)
    }

    /// A router reached on a sub-interface, and on a port-channel.
    const ROUTED: &str = "\
interface GigabitEthernet0/0
 no ip address
interface GigabitEthernet0/0.10
 encapsulation dot1Q 10
 ip address 10.0.10.1 255.255.255.0
interface GigabitEthernet0/0.20
 encapsulation dot1Q 20
 ip address 10.0.20.1 255.255.255.0
interface GigabitEthernet0/1
 no switchport
 channel-group 1 mode active
interface GigabitEthernet0/2
 no switchport
 channel-group 1 mode active
interface GigabitEthernet0/3
 ip address 192.0.2.1 255.255.255.252
interface Port-channel1
 no switchport
 ip address 10.0.99.1 255.255.255.0
interface Port-channel1.30
 encapsulation dot1Q 30
 ip address 10.0.30.1 255.255.255.0
";

    #[test]
    fn a_policy_under_or_over_the_management_sub_interface_is_on_the_way_in() {
        let (device, survey) = surveyed_as(ROUTED, "10.0.10.1");
        assert_eq!(
            survey.management_interface.as_deref(),
            Some("gigabitethernet0/0.10")
        );
        // The port the sub-interface is carried on.
        let parent = management_hit(
            &device,
            &survey,
            &[
                "interface GigabitEthernet0/0",
                "service-policy output SHAPE",
            ],
        )
        .expect("the parent port carries the session");
        assert!(
            parent.why.contains("carries `GigabitEthernet0/0.10`"),
            "{}",
            parent.why
        );
        // The sub-interface itself, by its short name.
        assert!(
            management_hit(
                &device,
                &survey,
                &[
                    "interface Gi0/0.10",
                    "rate-limit input 64000 8000 8000 conform-action transmit exceed-action drop"
                ]
            )
            .is_some()
        );
        // Another VLAN on the same port is another session's.
        assert!(
            management_hit(
                &device,
                &survey,
                &[
                    "interface GigabitEthernet0/0.20",
                    "service-policy input LIMIT"
                ]
            )
            .is_none()
        );

        // Reached on the port itself: a sub-interface of it shares the port.
        let (device, survey) = surveyed_as(
            "interface GigabitEthernet0/0\n ip address 10.0.0.1 255.255.255.0\n",
            "10.0.0.1",
        );
        let child = management_hit(
            &device,
            &survey,
            &[
                "interface GigabitEthernet0/0.40",
                "encapsulation dot1Q 40",
                "service-policy output SHAPE",
            ],
        )
        .expect("a sub-interface shares the port");
        assert!(child.why.contains("shares its port"), "{}", child.why);
    }

    #[test]
    fn a_policy_on_a_member_of_the_management_port_channel_is_on_the_way_in() {
        let (device, survey) = surveyed_as(ROUTED, "10.0.99.1");
        for port in ["GigabitEthernet0/1", "GigabitEthernet0/2", "Port-channel1"] {
            let hit = management_hit(
                &device,
                &survey,
                &[&format!("interface {port}"), "service-policy input POLICE"],
            )
            .unwrap_or_else(|| panic!("{port}"));
            assert_eq!(hit.subject, port);
        }
        let member = management_hit(
            &device,
            &survey,
            &[
                "interface GigabitEthernet0/1",
                "service-policy input POLICE",
            ],
        )
        .unwrap();
        assert!(
            member.why.contains("a member of `Port-channel1`"),
            "{}",
            member.why
        );
        assert!(
            management_hit(
                &device,
                &survey,
                &[
                    "interface GigabitEthernet0/3",
                    "service-policy input POLICE"
                ]
            )
            .is_none(),
            "a port that is not in the channel"
        );

        // Reached on a sub-interface of the channel: its members carry it.
        let (device, survey) = surveyed_as(ROUTED, "10.0.30.1");
        let hit = management_hit(
            &device,
            &survey,
            &["interface GigabitEthernet0/2", "shape average 1000000"],
        )
        .expect("a member of the channel under the session");
        assert!(hit.why.contains("Port-channel1.30"), "{}", hit.why);
    }

    /// A switch reached on its VLAN 10 interface.
    const SWITCHED: &str = "\
interface GigabitEthernet1/0/1
 switchport mode trunk
 switchport trunk allowed vlan 10,20
interface GigabitEthernet1/0/2
 switchport mode trunk
 switchport trunk allowed vlan 20,30
interface GigabitEthernet1/0/3
 switchport mode access
 switchport access vlan 10
 source template ACCESS
interface GigabitEthernet1/0/4
 switchport mode access
 switchport access vlan 30
 switchport voice vlan 10
interface GigabitEthernet1/0/5
 switchport mode access
 switchport access vlan 30
interface GigabitEthernet1/0/6
interface GigabitEthernet1/0/7
 switchport mode trunk
 channel-group 2 mode active
interface GigabitEthernet1/0/8
 switchport mode access
 switchport access vlan 30
 inherit port-profile EDGE
interface Port-channel2
 switchport mode trunk
interface Vlan10
 ip address 10.10.0.2 255.255.255.0
template ACCESS
 description access ports
template SHAPED
 service-policy output SHAPE
port-profile type ethernet EDGE
 description edge ports
policy-map SHAPE
 class class-default
  shape average 1000000
";

    #[test]
    fn a_policy_on_a_port_that_carries_the_management_vlan_is_on_the_way_in() {
        let (device, survey) = surveyed_as(SWITCHED, "10.10.0.2");
        assert_eq!(survey.management_vlan, Some(10));
        let on = |port: &str| {
            management_hit(
                &device,
                &survey,
                &[&format!("interface {port}"), "service-policy input LIMIT"],
            )
        };
        let trunk = on("GigabitEthernet1/0/1").expect("a trunk that allows VLAN 10");
        assert!(
            trunk.why.contains("a trunk that carries VLAN 10"),
            "{}",
            trunk.why
        );
        assert!(
            on("GigabitEthernet1/0/2").is_none(),
            "a trunk without VLAN 10"
        );
        assert!(
            on("GigabitEthernet1/0/3").is_some(),
            "an access port in VLAN 10"
        );
        assert!(
            on("GigabitEthernet1/0/4").is_some(),
            "VLAN 10 is its voice VLAN"
        );
        assert!(
            on("GigabitEthernet1/0/5").is_none(),
            "an access port in another VLAN"
        );
        let member = on("GigabitEthernet1/0/7").expect("a member of a trunk channel");
        assert!(member.why.contains("Port-channel2"), "{}", member.why);
        // Nothing configured: the platform decides, and Nocturne says so.
        let unknown = on("GigabitEthernet1/0/6").expect("a port in its default mode");
        assert!(unknown.why.contains("cannot tell"), "{}", unknown.why);
        assert!(
            on("GigabitEthernet1/0/48")
                .expect("a port not in the configuration")
                .why
                .contains("cannot tell")
        );
        // The SVI itself.
        assert!(on("Vlan10").is_some());
    }

    #[test]
    fn a_template_or_port_profile_carries_a_policy_to_the_management_port() {
        let (device, survey) = surveyed_as(SWITCHED, "10.10.0.2");
        // A policy put into a template lands on every port that takes it.
        let hit = management_hit(
            &device,
            &survey,
            &["template ACCESS", "service-policy input LIMIT"],
        )
        .expect("Gi1/0/3 takes the template and carries VLAN 10");
        assert_eq!(hit.subject, "GigabitEthernet1/0/3");
        assert!(hit.why.contains("the template `access`"), "{}", hit.why);
        // Typed straight after an interface, the template is still its own section.
        assert!(
            management_hit(
                &device,
                &survey,
                &[
                    "interface GigabitEthernet1/0/5",
                    "description spare",
                    "template ACCESS",
                    "service-policy input LIMIT"
                ],
            )
            .is_some()
        );
        // A port that takes a template holding a policy takes the policy.
        assert!(
            management_hit(
                &device,
                &survey,
                &["interface GigabitEthernet1/0/3", "source template SHAPED"],
            )
            .is_some()
        );
        assert!(
            management_hit(
                &device,
                &survey,
                &["interface GigabitEthernet1/0/3", "source template ACCESS"],
            )
            .is_none(),
            "a template that holds nothing back"
        );
        // ... and so does one that this change gives a policy.
        assert!(
            management_hit(
                &device,
                &survey,
                &[
                    "template FRESH",
                    "service-policy input LIMIT",
                    "exit",
                    "interface GigabitEthernet1/0/1",
                    "source template FRESH",
                ],
            )
            .is_some()
        );
        // A port profile, the same way: Gi1/0/8 is in VLAN 30, so the
        // management session is not on it, but the profile still lands there.
        let edge = detect(
            &device,
            &survey,
            &[
                "port-profile type ethernet EDGE".to_string(),
                "service-policy type qos input LIMIT".to_string(),
            ],
            Syntax::Ios,
        );
        assert_eq!(
            edge.iter()
                .map(|hit| hit.subject.as_str())
                .collect::<Vec<_>>(),
            vec!["GigabitEthernet1/0/8"],
            "{edge:?}"
        );
    }

    /// Vlan1 is policed by LIMIT, which uses the class map SSH.
    fn policed_management() -> (Device, Survey) {
        let running = format!(
            "{RUNNING}class-map match-any SSH\n match dscp cs2\npolicy-map LIMIT\n class SSH\n  police 64000\n class class-default\n  bandwidth percent 10\npolicy-map UNUSED\n class class-default\n  shape average 1000000\n"
        )
        .replace(" ip access-group MGMT in\n", " ip access-group MGMT in\n service-policy input LIMIT\n");
        let device = device();
        let survey = survey(
            &device,
            &ConfigTree::parse(&running, Syntax::Ios),
            Syntax::Ios,
            &[],
            &[],
        );
        (device, survey)
    }

    #[test]
    fn changing_a_policy_or_class_map_already_attached_to_the_way_in_is_on_the_way_in() {
        let (device, survey) = policed_management();
        // None of these lines names an interface.
        for lines in [
            vec!["policy-map LIMIT", "class SSH", "police 8000"],
            vec![
                "policy-map LIMIT",
                "class class-default",
                "bandwidth percent 1",
            ],
            vec![
                "policy-map LIMIT",
                "class class-default",
                "no bandwidth percent 10",
            ],
            vec!["policy-map LIMIT", "no class SSH"],
            vec!["policy-map LIMIT", "class TELNET", "drop"],
            vec!["policy-map LIMIT", "class TELNET"],
            vec!["class-map match-any SSH", "match dscp default"],
            vec!["class-map match-any SSH", "no match dscp cs2"],
            vec!["class-map SSH", "match any"],
        ] {
            let hit = management_hit(&device, &survey, &lines)
                .unwrap_or_else(|| panic!("{lines:?} is not caught"));
            assert_eq!(hit.subject, "Vlan1", "{lines:?}");
            assert!(
                hit.why.contains("which applies on `Vlan1`")
                    || hit.why.contains("a policy that applies on `Vlan1`"),
                "{}",
                hit.why
            );
        }
        // Moving about the policy changes nothing, and neither does a
        // policy or class map that is attached nowhere.
        for lines in [
            vec![
                "policy-map LIMIT",
                "class SSH",
                "exit",
                "class class-default",
                "exit",
            ],
            vec!["policy-map LIMIT", "description why the session is policed"],
            vec![
                "policy-map UNUSED",
                "class class-default",
                "shape average 2000000",
            ],
            vec!["class-map match-any VOICE", "match dscp ef"],
        ] {
            assert!(
                management_hit(&device, &survey, &lines).is_none(),
                "{lines:?}"
            );
        }
        // Attaching a policy that already exists is caught by the line that attaches it.
        assert!(
            management_hit(
                &device,
                &survey,
                &["interface Vlan1", "service-policy output UNUSED"]
            )
            .is_some()
        );
    }

    #[test]
    fn a_range_that_takes_in_the_management_port_is_on_the_way_in() {
        let (device, survey) = surveyed_as(SWITCHED, "10.10.0.2");
        let hit = management_hit(
            &device,
            &survey,
            &["interface range Gi1/0/4 - 5", "service-policy input LIMIT"],
        )
        .expect("Gi1/0/4 carries VLAN 10 as its voice VLAN");
        assert_eq!(hit.subject, "GigabitEthernet1/0/4");
        assert!(
            management_hit(
                &device,
                &survey,
                &[
                    "interface range Gi1/0/5, Gi1/0/2",
                    "service-policy input LIMIT"
                ],
            )
            .is_none()
        );
    }

    #[test]
    fn switching_qos_on_for_the_whole_switch_is_on_the_way_in_and_on_every_uplink() {
        let (device, survey) = surveyed_as(SWITCHED, "10.10.0.2");
        for line in ["mls qos", "no mls qos", "auto qos srnd4"] {
            let kinds = qos_kinds(&device, &survey, &[line], Syntax::Ios);
            assert!(
                kinds.contains(&QOS_ON_MANAGEMENT.to_string())
                    && kinds.contains(&QOS_ON_UPLINK.to_string()),
                "{line}: {kinds:?}"
            );
        }
        assert!(
            qos_kinds(
                &device,
                &survey,
                &["mls qos map cos-dscp 0 8 16 24 32 46 48 56"],
                Syntax::Ios
            )
            .len()
                == 2
        );
        assert!(qos_kinds(&device, &survey, &["ntp server 192.0.2.1"], Syntax::Ios).is_empty());
    }

    /// A branch router reached on its loopback, with a DHCP and an unnumbered
    /// link to the outside and a LAN port; neighbours collected, none found.
    const LOOPBACK: &str = "\
interface Loopback0
 ip address 10.255.0.1 255.255.255.255
interface GigabitEthernet0/0
 ip address dhcp
interface Serial0/0
 ip unnumbered Loopback0
interface GigabitEthernet0/1
 ip address 192.168.1.1 255.255.255.0
";

    #[test]
    fn a_router_reached_on_its_loopback_may_be_reached_through_any_of_its_ports() {
        // The loopback is on no link: the session comes in through whichever
        // port routing sends it to, and the configuration does not say which.
        let (device, survey) = surveyed_as(LOOPBACK, "10.255.0.1");
        assert_eq!(survey.management_interface.as_deref(), Some("loopback0"));
        for port in ["GigabitEthernet0/0", "Serial0/0", "GigabitEthernet0/1"] {
            let hit = management_hit(
                &device,
                &survey,
                &[&format!("interface {port}"), "service-policy input POLICE"],
            )
            .unwrap_or_else(|| panic!("{port} may carry the session"));
            assert!(
                hit.why.contains("Loopback0") && hit.why.contains("cautious"),
                "{}",
                hit.why
            );
        }
    }

    #[test]
    fn a_port_with_an_address_from_dhcp_or_borrowed_is_routed_and_so_an_uplink() {
        // Reached on the LAN port: the DHCP and unnumbered links are routed
        // links to the rest of the network, whatever way their address is
        // given, and a policy there acts on everything behind them.
        let (device, survey) = surveyed_as(LOOPBACK, "192.168.1.1");
        for port in ["GigabitEthernet0/0", "Serial0/0"] {
            assert_eq!(
                qos_kinds(
                    &device,
                    &survey,
                    &[&format!("interface {port}"), "service-policy input POLICE"],
                    Syntax::Ios
                ),
                vec![QOS_ON_UPLINK],
                "{port}"
            );
            // And shutting it down is shutting an uplink.
            assert!(
                detect(
                    &device,
                    &survey,
                    &[format!("interface {port}"), "shutdown".to_string()],
                    Syntax::Ios
                )
                .iter()
                .any(|hit| hit.kind == "uplink"),
                "{port}"
            );
        }
    }

    #[test]
    fn a_routeros_queue_over_any_way_to_the_management_address_is_protected() {
        let running = "\
/interface bridge add name=bridge1
/interface bridge port add bridge=bridge1 interface=ether3
/interface vlan add interface=ether4 name=vlan100 vlan-id=100
/ip address add address=192.168.88.1/24 interface=bridge1
/ip address add address=10.100.0.1/24 interface=vlan100
";
        for (address, line) in [
            (
                "192.168.88.1",
                "/queue simple add name=all target=0.0.0.0/0 max-limit=10M/10M",
            ),
            (
                "192.168.88.1",
                "/queue simple add name=lan target=192.168.0.0/16 max-limit=10M/10M",
            ),
            (
                "192.168.88.1",
                "/queue simple add name=port target=bridge1 max-limit=10M/10M",
            ),
            (
                "192.168.88.1",
                "/queue simple add name=port target=ether3 max-limit=10M/10M",
            ),
            (
                "192.168.88.1",
                "/queue tree add name=up parent=ether3 max-limit=10M",
            ),
            (
                "10.100.0.1",
                "/queue tree add name=up parent=ether4 max-limit=10M",
            ),
            (
                "10.100.0.1",
                "/queue simple add name=vlan target=vlan100 max-limit=1M/1M",
            ),
        ] {
            let mut router = device();
            router.address = address.into();
            let survey = survey(
                &router,
                &ConfigTree::parse(running, Syntax::Routeros),
                Syntax::Routeros,
                &[],
                &[],
            );
            let kinds = qos_kinds(&router, &survey, &[line], Syntax::Routeros);
            assert!(
                kinds.contains(&QOS_ON_MANAGEMENT.to_string()),
                "{address}: {line}: {kinds:?}"
            );
        }
        let mut router = device();
        router.address = "192.168.88.1".into();
        let survey = survey(
            &router,
            &ConfigTree::parse(running, Syntax::Routeros),
            Syntax::Routeros,
            &[],
            &[],
        );
        for line in [
            "/queue simple add name=other target=ether5 max-limit=1M/1M",
            "/queue simple add name=sub target=10.0.0.0/8 max-limit=1M/1M",
            "/queue tree add name=up parent=ether4 max-limit=10M",
        ] {
            assert!(
                !qos_kinds(&router, &survey, &[line], Syntax::Routeros)
                    .contains(&QOS_ON_MANAGEMENT.to_string()),
                "{line}"
            );
        }
    }
}
