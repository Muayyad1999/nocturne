//! Hierarchical configuration: parse, compare, and compute remediation.
//!
//! Given the configuration a device *has* and the configuration it *should
//! have*, [`remediate`] works out the exact commands that close the gap — the
//! same idea as Ansible's resource modules or `hier_config`, but as a pure
//! function over text. It is what powers "edit the config as a document and
//! push the difference", drift repair, compliance fixes and rollback (the
//! rollback of a change is simply the remediation in the other direction).
//!
//! The engine knows three things about a platform's grammar:
//!
//! * how to **negate** a line (`no …`, `undo …`, `delete …`) including the
//!   lines that need a shorter negation (`no username bob`, not the full line);
//! * which commands are **replace-style** — setting a new value overwrites the
//!   old one, so the old line must *not* be negated first (negating
//!   `ip address` on the interface you are managing the device through is how
//!   people lock themselves out);
//! * which sections are **order-sensitive** (access lists) and so are rebuilt
//!   rather than patched, unless what they lose and what they gain at the end
//!   makes the whole difference: a list that is in force is not taken away to
//!   take one entry out of it.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::ifname;
use crate::vlan_lists;
use crate::wording;

/// Configuration grammar family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Syntax {
    /// Indented blocks negated with `no` (IOS, IOS-XE, NX-OS, EOS, AOS-CX, OS10 …).
    #[default]
    Ios,
    /// Indented blocks negated with `undo`, sections left with `quit` (Huawei VRP, H3C Comware).
    Vrp,
    /// Flat `set …` lines removed with `delete …` (Junos `display set`, VyOS, EdgeOS).
    Set,
    /// RouterOS `/export terse`: one self-contained command per line.
    Routeros,
    /// Unknown grammar: text diff only, no remediation.
    Flat,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub text: String,
    pub children: Vec<Node>,
}

/// A configuration parsed into its block structure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigTree {
    pub roots: Vec<Node>,
}

impl ConfigTree {
    pub fn parse(text: &str, syntax: Syntax) -> ConfigTree {
        match syntax {
            Syntax::Ios | Syntax::Vrp => {
                let mut roots = parse_indented(text, syntax);
                if syntax == Syntax::Ios {
                    // A configuration somebody wrote reads like the one the
                    // device prints, so the two compare as equal.
                    canonical_qos(&mut roots);
                    canonical_vlans(&mut roots);
                    canonical_mirrors(&mut roots);
                }
                ConfigTree { roots }
            }
            Syntax::Set | Syntax::Routeros | Syntax::Flat => ConfigTree {
                roots: text
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .map(|line| Node {
                        text: line.to_string(),
                        children: Vec::new(),
                    })
                    .collect(),
            },
        }
    }

    /// Render back to indented text (one space per level).
    pub fn render(&self) -> String {
        fn walk(nodes: &[Node], depth: usize, out: &mut String) {
            for node in nodes {
                for (index, line) in node.text.lines().enumerate() {
                    // Continuation lines of a banner keep their own layout.
                    if index == 0 {
                        out.push_str(&" ".repeat(depth));
                    }
                    out.push_str(line);
                    out.push('\n');
                }
                walk(&node.children, depth + 1, out);
            }
        }
        let mut out = String::new();
        walk(&self.roots, 0, &mut out);
        out
    }

    /// The node at `path` (parent lines, outermost first), if present.
    pub fn find(&self, path: &[&str]) -> Option<&Node> {
        let mut nodes = &self.roots;
        let mut found = None;
        for segment in path {
            let node = nodes.iter().find(|node| node.text == *segment)?;
            nodes = &node.children;
            found = Some(node);
        }
        found
    }

    /// Top-level sections whose first line matches `pattern`, e.g. every `interface …` block.
    pub fn sections(&self, pattern: &Regex) -> Vec<&Node> {
        self.roots
            .iter()
            .filter(|node| pattern.is_match(&node.text))
            .collect()
    }
}

static BANNER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^banner\s+\S+\s+(\^C|\S)").expect("banner pattern"));

fn parse_indented(text: &str, syntax: Syntax) -> Vec<Node> {
    let comment = if syntax == Syntax::Vrp { '#' } else { '!' };
    // (indent, node) stack of open blocks.
    let mut roots: Vec<Node> = Vec::new();
    let mut stack: Vec<(usize, Node)> = Vec::new();

    fn close(stack: &mut Vec<(usize, Node)>, roots: &mut Vec<Node>, down_to: usize) {
        while stack.last().is_some_and(|(indent, _)| *indent >= down_to) {
            let Some((_, node)) = stack.pop() else { break };
            match stack.last_mut() {
                Some((_, parent)) => parent.children.push(node),
                None => roots.push(node),
            }
        }
    }

    let mut lines = text.lines().peekable();
    while let Some(raw) = lines.next() {
        let line = raw.trim_end();
        let content = line.trim_start();
        if content.is_empty() || content.starts_with(comment) || is_noise(content, syntax) {
            continue;
        }
        let indent = line.len() - content.len();
        let mut text = content.to_string();

        // A banner is one opaque value that may span lines up to its delimiter.
        if syntax == Syntax::Ios
            && let Some(delimiter) = BANNER.captures(content).and_then(|caps| caps.get(1))
        {
            let after = &content[delimiter.end()..];
            if !after.contains(delimiter.as_str()) {
                for next in lines.by_ref() {
                    text.push('\n');
                    text.push_str(next.trim_end());
                    if next.contains(delimiter.as_str()) {
                        break;
                    }
                }
            }
        }

        close(&mut stack, &mut roots, indent);
        stack.push((
            indent,
            Node {
                text,
                children: Vec::new(),
            },
        ));
    }
    close(&mut stack, &mut roots, 0);
    roots
}

/// Lines that are part of the display, not of the configuration.
fn is_noise(line: &str, syntax: Syntax) -> bool {
    match syntax {
        Syntax::Ios => {
            line == "end"
                || line.starts_with("Building configuration")
                || line.starts_with("Current configuration")
                || line.starts_with("Last configuration change")
                || line.starts_with("NVRAM config last updated")
                || closed_by(line).is_some()
        }
        Syntax::Vrp => line == "return",
        _ => false,
    }
}

/// What [`remediate`] says behind the name of a list that has to be removed and
/// typed again for its order. Whoever sends only what is added has to say
/// something else.
pub const REBUILT: &str = "is order-sensitive and is rebuilt from scratch";
/// And behind a line that is not wanted and that no command takes away.
pub const STAYS: &str = "cannot be removed automatically";

/// The commands that turn one configuration into another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remediation {
    /// Lines to send in configuration mode, in order.
    pub commands: Vec<String>,
    /// Things a human should look at before applying.
    pub warnings: Vec<String>,
    /// False when the grammar is unknown and no commands could be derived.
    pub supported: bool,
}

impl Remediation {
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

/// Compute the commands that transform `running` into `intended`.
pub fn remediate(running: &str, intended: &str, syntax: Syntax) -> Remediation {
    match syntax {
        Syntax::Ios | Syntax::Vrp => {
            let grammar = Grammar::for_syntax(syntax);
            let mut running = ConfigTree::parse(running, syntax);
            let mut intended = ConfigTree::parse(intended, syntax);
            if syntax == Syntax::Ios {
                align(&mut intended.roots, &running.roots, "");
            }
            let mut out = Output { grammar: &grammar, commands: Vec::new(), warnings: Vec::new(), open: Vec::new() };
            if syntax == Syntax::Ios {
                // What the device refuses to remove while it is in use is
                // taken off and removed first, in an order it accepts; the
                // difference that is left is then worked out from there.
                let teardown = mqc_teardown(&running.roots, &intended.roots, &mut out.warnings);
                if !teardown.is_empty() {
                    running.apply(&teardown, syntax);
                    out.commands.extend(teardown);
                }
                // Shares that change unit are taken off before anything takes
                // one in the other, and what a share is carved from grows
                // before the share does.
                for step in [free_vlan_names, shares_off, make_room] {
                    let first = step(&running.roots, &intended.roots, &mut out.warnings);
                    if !first.is_empty() {
                        running.apply(&first, syntax);
                        out.commands.extend(first);
                    }
                }
            }
            diff_level(&running.roots, &intended.roots, &mut Vec::new(), &mut out);
            out.leave_to(0);
            Remediation { commands: out.commands, warnings: out.warnings, supported: true }
        }
        Syntax::Set => remediate_set(running, intended),
        Syntax::Routeros => remediate_routeros(running, intended),
        Syntax::Flat => Remediation {
            commands: Vec::new(),
            warnings: vec![
                "This platform's configuration grammar is not modelled, so the change cannot be derived automatically. \
                 Provide the commands to send instead."
                    .into(),
            ],
            supported: false,
        },
    }
}

/// How one line is undone.
enum Negation {
    Command(String),
    /// The line cannot (or must not) be removed; say why.
    Skip(String),
    /// The line says that there is nothing, and no command says the contrary:
    /// `ip address` without one is refused.
    Nothing,
}

struct Grammar {
    syntax: Syntax,
    negate_word: &'static str,
    exit_word: &'static str,
    /// (pattern, replacement) — first match wins; an empty replacement means "cannot be removed".
    negations: Vec<(Regex, &'static str)>,
    /// Commands where a new value replaces the old one.
    replace_style: Vec<Regex>,
    /// Sections whose child order matters.
    ordered_sections: Vec<Regex>,
}

fn compile(patterns: &[&str]) -> Vec<Regex> {
    patterns
        .iter()
        .map(|pattern| Regex::new(pattern).expect("built-in grammar pattern"))
        .collect()
}

impl Grammar {
    fn for_syntax(syntax: Syntax) -> Grammar {
        match syntax {
            Syntax::Vrp => Grammar {
                syntax,
                negate_word: "undo",
                exit_word: "quit",
                negations: [
                    (r"^sysname ", ""),
                    (r"^(interface (?:LoopBack|Vlanif|Tunnel|Eth-Trunk|Bridge-Aggregation|Vlan-interface|NULL)\S*)", "undo $1"),
                    (r"^interface ", ""),
                    (r"^(local-user \S+)", "undo $1"),
                    (r"^description ", "undo description"),
                    (r"^(vlan \d+)$", "undo $1"),
                    (r"^(vlan batch) ", "undo $0"),
                    (r"^(ip address \S+ \S+)", "undo $1"),
                    (r"^(port link-type) ", "undo $1"),
                    (r"^(port default vlan) ", "undo $1"),
                    (r"^(port trunk pvid vlan)", "undo $1"),
                    (r"^user-interface ", ""),
                    (r"^aaa$", ""),
                ]
                .into_iter()
                .map(|(pattern, replacement)| (Regex::new(pattern).expect("vrp negation pattern"), replacement))
                .collect(),
                replace_style: compile(&[
                    r"^sysname ",
                    r"^description ",
                    r"^(ip address) \S+ \S+$",
                    r"^port link-type ",
                    r"^port default vlan ",
                    r"^port trunk pvid vlan ",
                    r"^speed ",
                    r"^duplex ",
                    r"^mtu ",
                    r"^name ",
                    r"^stp mode ",
                    r"^stp priority ",
                    r"^ospf cost ",
                    r"^router id ",
                    r"^clock timezone ",
                    r"^idle-timeout ",
                    r"^authentication-mode ",
                ]),
                ordered_sections: compile(&[r"^acl "]),
            },
            _ => Grammar {
                syntax,
                negate_word: "no",
                exit_word: "exit",
                negations: [
                    (r"^hostname ", ""),
                    (r"^version ", ""),
                    (r"^boot-(?:start|end)-marker", ""),
                    (r"^line (?:con|vty|aux|console) ", ""),
                    (r"^crypto key ", ""),
                    (r"^crypto pki ", ""),
                    (r"^(username \S+)\b.*", "no $1"),
                    (r"^(enable (?:secret|password))\b.*", "no $1"),
                    (r"^(banner \S+)\b[\s\S]*", "no $1"),
                    (r"^(snmp-server community \S+)\b.*", "no $1"),
                    (r"^description\b.*", "no description"),
                    (r"^(spanning-tree vlan \S+ priority) .*", "no $1"),
                    // Kept as the priority it was worked out to be.
                    (r"^(spanning-tree vlan \S+) root .*", "no $1 priority"),
                    (r"^switchport trunk allowed vlan .*", "no switchport trunk allowed vlan"),
                    (r"^(switchport access vlan) .*", "no $1"),
                    (r"^(switchport trunk native vlan) .*", "no $1"),
                    (r"^(switchport mode) .*", "no $1"),
                    (r"^(channel-group) .*", "no $1"),
                    (r"^(encapsulation dot1[qQ]) .*", "no $1"),
                    (r"^(ip ospf cost) .*", "no $1"),
                    (r"^(speed|duplex|mtu|bandwidth) .*", "no $1"),
                    (r"^(exec-timeout) .*", "no $1"),
                    // Sequence-numbered ACL entries are removed by number.
                    (r"^(\d+) (?:permit|deny|remark)\b.*", "no $1"),
                    (r"^(name) .*", "no $1"),
                    // A VLAN is one or the other, and prints only this one.
                    (r"^state suspend$", "state active"),
                    // A class of a policy map holds one of each of these, so
                    // the keyword alone names the one to take away. A shaper
                    // is taken away by its whole line (`no shape average
                    // 10000000`, which the command reference gives beside
                    // `no shape average`): the lab simulator refuses the
                    // short form, and a rollback that removed one stopped there.
                    (r"^(priority)(?: .*)?$", "no $1"),
                    (r"^(police)(?: .*)?$", "no $1"),
                    (r"^(set (?:ip )?dscp)\b.*", "no $1"),
                ]
                .into_iter()
                .map(|(pattern, replacement)| (Regex::new(pattern).expect("ios negation pattern"), replacement))
                .collect(),
                replace_style: compile(&[
                    r"^hostname ",
                    r"^(ip address) (?:dhcp\b.*|\S+ \S+)$",
                    r"^ip access-group \S+ (in|out)$",
                    r"^description ",
                    r"^switchport mode ",
                    r"^switchport access vlan ",
                    r"^switchport trunk native vlan ",
                    r"^switchport trunk encapsulation ",
                    r"^switchport voice vlan ",
                    r"^speed ",
                    r"^duplex ",
                    r"^mtu ",
                    r"^ip mtu ",
                    r"^bandwidth ",
                    r"^delay ",
                    r"^encapsulation ",
                    r"^channel-group ",
                    r"^ip ospf cost ",
                    r"^ip ospf priority ",
                    r"^ip ospf hello-interval ",
                    r"^ip ospf dead-interval ",
                    r"^ip ospf network ",
                    r"^spanning-tree mode ",
                    r"^(spanning-tree vlan \S+) (?:priority|root) ",
                    r"^spanning-tree cost ",
                    r"^spanning-tree port-priority ",
                    r"^standby \d+ priority ",
                    r"^(standby \d+ ip) \S+$",
                    r"^(standby \d+ timers) ",
                    r"^(standby \d+ name) ",
                    r"^(power inline) (?:auto|never|static)\b",
                    r"^(power inline port priority) ",
                    r"^(power inline consumption) ",
                    r"^(storm-control \S+ level) ",
                    r"^(spanning-tree portfast)(?: (?:edge|disable|network|trunk))*$",
                    r"^(spanning-tree bpduguard) ",
                    r"^(spanning-tree bpdufilter) ",
                    r"^(spanning-tree guard) ",
                    r"^(spanning-tree link-type) ",
                    r"^(spanning-tree port type) (?:edge|network|normal)\b",
                    r"^(spanning-tree vlan \S+ (?:cost|port-priority)) ",
                    r"^(spanning-tree mst \S+ (?:priority|cost|port-priority)) ",
                    r"^(spanning-tree pathcost method) ",
                    r"^(load-interval) ",
                    r"^(carrier-delay)(?: msec)? ",
                    r"^(keepalive) ",
                    r"^hold-queue \d+ (in|out)$",
                    r"^(arp timeout) ",
                    r"^(ip tcp adjust-mss) ",
                    r"^(ip verify unicast source) ",
                    r"^(ip igmp version) ",
                    r"^(ip pim dr-priority) ",
                    r"^(ip pim) (?:sparse|dense|sparse-dense)-mode$",
                    r"^(ip ospf \d+) area ",
                    r"^(ip ospf authentication-key) ",
                    r"^(ip ospf message-digest-key \d+) ",
                    r"^(ip dhcp snooping limit rate) ",
                    r"^(ip arp inspection limit) ",
                    r"^(switchport port-security maximum) \d+$",
                    r"^(switchport port-security violation) ",
                    r"^(switchport port-security aging (?:time|type)) ",
                    r"^(authentication (?:host-mode|order|priority|port-control|violation)) ",
                    r"^(authentication timer \S+) ",
                    r"^(access-session (?:host-mode|port-control)) ",
                    r"^(dot1x timeout \S+) ",
                    r"^(dot1x max-\S+) ",
                    r"^(lacp (?:rate|timer|port-priority|max-bundle|system-priority)) ",
                    r"^(flowcontrol (?:receive|send)) ",
                    r"^(media-type) ",
                    r"^(tunnel (?:source|destination|mode|key)) ",
                    r"^(vrrp \d+ priority) ",
                    r"^standby version ",
                    r"^router-id ",
                    r"^enable secret ",
                    r"^enable password ",
                    r"^username \S+ ",
                    r"^ip default-gateway ",
                    r"^ip domain[- ]name ",
                    r"^clock timezone ",
                    r"^snmp-server location ",
                    r"^snmp-server contact ",
                    r"^logging buffered ",
                    r"^logging trap ",
                    r"^exec-timeout ",
                    r"^transport input ",
                    r"^password ",
                    r"^vtp mode ",
                    r"^vtp domain ",
                    r"^name ",
                    r"^banner \S+ ",
                    r"^ntp source ",
                    r"^(ntp master)(?: |$)",
                    r"^(logging (?:console|monitor)) ",
                    r"^(logging facility) ",
                    r"^(logging source-interface) ",
                    r"^(logging origin-id) ",
                    r"^(logging rate-limit) ",
                    r"^(snmp-server (?:trap-source|chassis-id|engineID local|packetsize|queue-length)) ",
                    r"^(ip ssh (?:time-out|authentication-retries|source-interface|dh min size)) ",
                    r"^(ip ssh server algorithm \S+) ",
                    r"^(ip http (?:port|secure-port|access-class|max-connections|timeout-policy|secure-trustpoint)) ",
                    r"^(ip http authentication) ",
                    r"^(ip (?:radius|tacacs|ftp) source-interface) ",
                    r"^(ip ftp (?:username|password)) ",
                    r"^(mac[- ]address-table aging-time) ",
                    r"^(errdisable recovery interval) ",
                    r"^(port-channel load-balance) ",
                    r"^(udld message time) ",
                    r"^((?:cdp|lldp) (?:timer|holdtime|reinit)) ",
                    r"^(vtp (?:version|password|file|interface)) ",
                    r"^(login block-for) ",
                    r"^(login delay) ",
                    r"^(security passwords min-length) ",
                    r"^(aaa authentication (?:login|enable|dot1x|ppp) \S+) ",
                    r"^(aaa authorization (?:exec|network|commands \d+) \S+) ",
                    r"^(aaa accounting (?:exec|network|system|connection|dot1x|commands \d+) \S+) ",
                    r"^(session-timeout) ",
                    r"^(absolute-timeout) ",
                    r"^(transport (?:output|preferred)) ",
                    r"^(privilege level) ",
                    r"^access-class \S+ (in|out)\b",
                    r"^(length|width|stopbits|databits|parity) ",
                    r"^(client-identifier|hardware-address|bootfile|next-server) ",
                    r"^(default-metric) ",
                    r"^(rd) ",
                    r"^ip ssh version ",
                    r"^service timestamps (?:debug|log) ",
                    r"^default-router ",
                    r"^lease ",
                    r"^domain-name ",
                    r"^auto-cost reference-bandwidth ",
                    r"^maximum-paths ",
                    r"^ip tftp source-interface ",
                    r"^ip http client source-interface ",
                    r"^login",
                    // A class of a policy map: one priority (with or without a
                    // rate), one policer, one shaper, one marking and one
                    // child policy each; typing another replaces it, on IOS as
                    // in the simulator. `priority-queue` is another command.
                    r"^(priority)(?: |$)",
                    r"^(police)(?: |$)",
                    r"^(shape) (?:average|peak)\b",
                    r"^(set) (?:ip )?dscp ",
                    // `service-policy CHILD`; an interface's `service-policy
                    // input|output NAME` has three words and is not replaced
                    // but refused by the device while another is attached.
                    r"^(service-policy) \S+$",
                ]),
                ordered_sections: compile(&[r"^ip(?:v6)? access-list ", r"^access-list ", r"^class-map ", r"^policy-map "]),
            },
        }
    }

    fn negate(&self, line: &str) -> Negation {
        if self.syntax == Syntax::Ios && line == NO_ADDRESS {
            return Negation::Nothing;
        }
        if let Some(positive) = line
            .strip_prefix(self.negate_word)
            .and_then(|rest| rest.strip_prefix(' '))
        {
            return Negation::Command(positive.to_string());
        }
        // What configuration made, configuration removes; a port of the
        // hardware stays and is emptied.
        if self.syntax == Syntax::Ios
            && let Some(name) =
                ifname::name_of(line).filter(|name| name.contains(|c: char| c.is_ascii_digit()))
        {
            return Negation::Command(if ifname::is_made(name) {
                format!("no interface {name}")
            } else {
                format!("default interface {name}")
            });
        }
        for (pattern, replacement) in &self.negations {
            if let Some(caps) = pattern.captures(line) {
                if replacement.is_empty() {
                    return Negation::Skip(format!("`{}` {STAYS}", first_line(line)));
                }
                let mut expanded = String::new();
                caps.expand(replacement, &mut expanded);
                return Negation::Command(expanded);
            }
        }
        Negation::Command(format!("{} {}", self.negate_word, first_line(line)))
    }

    /// The "slot" a replace-style command occupies: which rule matched, and
    /// the part of the line that identifies the setting (the rule's capture
    /// group if it has one, otherwise everything it matched) — so that
    /// `spanning-tree vlan 10 priority …` and `spanning-tree vlan 20 priority …`
    /// are different slots, while two `ip address` lines are the same one.
    fn slot<'a>(&self, section: &str, line: &'a str) -> Option<(usize, Cow<'a, str>)> {
        // `ip domain-name x` and `ip domain name y` are one setting.
        match wording::plain(section, line) {
            Cow::Borrowed(line) if self.syntax == Syntax::Ios => self
                .slot_as_written(line)
                .map(|(index, key)| (index, Cow::Borrowed(key))),
            Cow::Owned(line) if self.syntax == Syntax::Ios => self
                .slot_as_written(&line)
                .map(|(index, key)| (index, Cow::Owned(key.to_string()))),
            _ => self
                .slot_as_written(line)
                .map(|(index, key)| (index, Cow::Borrowed(key))),
        }
    }

    fn slot_as_written<'a>(&self, line: &'a str) -> Option<(usize, &'a str)> {
        self.replace_style
            .iter()
            .enumerate()
            .find_map(|(index, pattern)| {
                let caps = pattern.captures(line)?;
                let key = caps.get(1).or_else(|| caps.get(0))?;
                Some((index, key.as_str()))
            })
    }

    fn is_ordered(&self, parent: &str) -> bool {
        self.ordered_sections
            .iter()
            .any(|pattern| pattern.is_match(parent))
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or(text)
}

struct Output<'g> {
    grammar: &'g Grammar,
    commands: Vec<String>,
    warnings: Vec<String>,
    /// The section path currently entered on the device.
    open: Vec<String>,
}

impl Output<'_> {
    /// Leave sections until at most `depth` remain open.
    fn leave_to(&mut self, depth: usize) {
        while self.open.len() > depth {
            self.open.pop();
            self.commands.push(self.grammar.exit_word.to_string());
        }
    }

    /// Make `path` the current section, entering and leaving blocks as needed.
    fn enter(&mut self, path: &[String]) {
        let shared = self
            .open
            .iter()
            .zip(path)
            .take_while(|(open, wanted)| open == wanted)
            .count();
        self.leave_to(shared);
        for segment in &path[shared..] {
            self.commands.push(segment.clone());
            self.open.push(segment.clone());
        }
    }

    fn emit(&mut self, path: &[String], command: String) {
        self.enter(path);
        self.commands.push(command);
    }

    /// Add a whole subtree.
    fn add(&mut self, path: &mut Vec<String>, node: &Node) {
        // A section with nothing in it is still entered on the device (a
        // class of a policy map that only classifies, an empty port), so what
        // follows has to leave it: it is entered here too. Below the top
        // level only a nested section is one (`ip vrf forwarding X` in an
        // interface reads like a section header and is a setting).
        let syntax = self.grammar.syntax;
        let enters = opens_section(&node.text, syntax)
            && (path.is_empty() || opens_nested(&node.text, syntax));
        if node.children.is_empty() && !enters {
            self.emit(path, node.text.clone());
            return;
        }
        path.push(node.text.clone());
        self.enter(path);
        for child in typed_order(&node.children, path, syntax) {
            self.add(path, child);
        }
        path.pop();
    }

    fn remove(&mut self, path: &[String], node: &Node) {
        match self.grammar.negate(&node.text) {
            Negation::Command(command) => self.emit(path, command),
            Negation::Skip(reason) => self.warnings.push(reason),
            Negation::Nothing => {}
        }
    }
}

fn diff_level(running: &[Node], intended: &[Node], path: &mut Vec<String>, out: &mut Output<'_>) {
    let ios = out.grammar.syntax == Syntax::Ios;
    if ios && is_policy_class(path) {
        class_level(running, intended, path, out);
        return;
    }
    // The classes of a policy map share what the interface has, and the
    // device refuses any line after which they would reserve more than it
    // allows: a class that goes, and a share that comes down, make room
    // before anything takes more. Sent in class order instead, a rollback
    // that moves share back raised one class while another still held its
    // share, and the device refused it half way.
    if ios && is_policy_map(path) {
        remove_level(running, intended, path, out, false);
        add_level(
            running,
            &shares_down_first(running, intended),
            path,
            out,
            false,
        );
        return;
    }
    let lists = (ios && path.is_empty())
        .then(|| vlan_lists::diff(running, intended))
        .flatten();
    let (running, intended) = match &lists {
        Some((commands, running, intended)) => {
            for command in commands {
                out.emit(path, command.clone());
            }
            (running.as_slice(), intended.as_slice())
        }
        None => (running, intended),
    };
    let moved;
    let running = if ios && is_port(path) {
        moved = other_layer(running, intended, path, out);
        moved.as_deref().unwrap_or(running)
    } else {
        running
    };
    // Everywhere but in a policy map additions come first — make before
    // break: replacing a default route, a logging host or an admin user by
    // removing the old entry first leaves a window with neither, and if that
    // window cuts the management session the second half never arrives. That
    // order fails safe: at worst the device rejects an addition that conflicts
    // with the entry about to be removed.
    // The allowed-VLAN list is a set spread over several lines; patch it as a set.
    let trunk_handled = diff_allowed_vlans(running, intended, path, out);
    // A class map before the policy maps that name it, a policy map before
    // the classes and interfaces that attach it: the device refuses a name it
    // has not seen yet. A policy goes on a port last, once the port has the
    // rate it is to share out: also after what the port loses.
    let order = if ios && path.is_empty() {
        qos_first(intended)
    } else {
        typed_order(intended, path, out.grammar.syntax)
    };
    let policies = if ios && is_port(path) {
        order.partition_point(|line| attachment(&line.text).is_none())
    } else {
        order.len()
    };
    add_level(running, &order[..policies], path, out, trunk_handled);
    remove_level(running, intended, path, out, trunk_handled);
    add_level(running, &order[policies..], path, out, trunk_handled);
}

/// Make a routed port one of the switch again, or the other way round, before
/// anything else is done to it: until `switchport` was typed the switch
/// refuses `switchport mode access` ("Command rejected: Gi1/0/1 not a
/// switching port"), and after `no switchport` every removal of such a line.
/// What belongs to the layer it leaves goes first. Gives what the port has
/// then, or nothing where it stays what it is.
fn other_layer(
    running: &[Node],
    intended: &[Node],
    path: &[String],
    out: &mut Output<'_>,
) -> Option<Vec<Node>> {
    let routed = |nodes: &[Node]| nodes.iter().any(|node| node.text == ROUTED);
    let (leaves, turns) = match (routed(running), routed(intended)) {
        (true, false) => (["ip address ", "ipv6 address "], SWITCHED),
        (false, true) => (["switchport ", "switchport "], ROUTED),
        _ => return None,
    };
    let goes = |node: &&Node| {
        leaves.iter().any(|start| node.text.starts_with(start))
            && !intended.iter().any(|other| other.text == node.text)
    };
    let (gone, mut stays): (Vec<&Node>, Vec<&Node>) = running.iter().partition(goes);
    for node in gone {
        out.remove(path, node);
    }
    out.emit(path, turns.to_string());
    stays.retain(|node| node.text != ROUTED);
    let mut now: Vec<Node> = stays.into_iter().cloned().collect();
    if turns == ROUTED {
        now.push(Node {
            text: ROUTED.into(),
            children: Vec::new(),
        });
    }
    Some(now)
}

/// The edit of a class that stays in its policy map. Its actions exclude each
/// other (a priority class cannot be given a bandwidth or a shaper, nor the
/// other way round), so what goes is taken away before what comes is added.
///
/// What the policy applied inside the class reserves is carved from the
/// class's shaper, so that policy changes while the rate is the larger one:
/// one that goes, or is swapped for another, before the class's own lines
/// (`make_room` has raised a rate that has to be larger already), one that
/// comes in after them.
fn class_level(running: &[Node], intended: &[Node], path: &mut Vec<String>, out: &mut Output<'_>) {
    let apart = |lines: &[Node]| -> (Option<Node>, Vec<Node>) {
        let (inside, own): (Vec<Node>, Vec<Node>) = lines
            .iter()
            .cloned()
            .partition(|line| child_policy(&line.text).is_some());
        (inside.into_iter().next(), own)
    };
    let ((inside, own), (wanted, wanted_own)) = (apart(running), apart(intended));
    match (&inside, &wanted) {
        (Some(inside), None) => out.remove(path, inside),
        (Some(inside), Some(wanted)) if inside.text != wanted.text => {
            out.emit(path, wanted.text.clone());
        }
        _ => {}
    }
    remove_level(&own, &wanted_own, path, out, false);
    let order: Vec<&Node> = wanted_own.iter().collect();
    add_level(&own, &order, path, out, false);
    if let (None, Some(wanted)) = (&inside, &wanted) {
        out.emit(path, wanted.text.clone());
    }
}

/// The lines of a section in the order they are typed. It matters where one
/// line is checked against another: the policy applied inside a class is
/// carved from the class's shaper and goes on after it; a port's policy, from
/// its `bandwidth`, which counts whatever its `speed` says. A device prints
/// them that way round; somebody writing a configuration may not.
fn typed_order<'a>(lines: &'a [Node], path: &[String], syntax: Syntax) -> Vec<&'a Node> {
    let mut order: Vec<&Node> = lines.iter().collect();
    if syntax == Syntax::Ios && is_policy_class(path) {
        order.sort_by_key(|line| child_policy(&line.text).is_some());
    } else if syntax == Syntax::Ios && is_port(path) {
        order.sort_by_key(|line| {
            (
                attachment(&line.text).is_some(),
                first_word(&line.text) != "bandwidth",
            )
        });
    }
    order
}

/// Add what is missing, in the order given, and descend into what both sides
/// have.
fn add_level(
    running: &[Node],
    intended: &[&Node],
    path: &mut Vec<String>,
    out: &mut Output<'_>,
    trunk_handled: bool,
) {
    let is_trunk_line = |text: &str| trunk_handled && text.starts_with(TRUNK_ALLOWED);
    let ios = out.grammar.syntax == Syntax::Ios;
    for node in intended {
        if is_trunk_line(&node.text) {
            continue;
        }
        if ios && path.is_empty() && numbered_entry(&node.text).is_some() {
            numbered_list(running, intended, node, out);
            continue;
        }
        let there = running
            .iter()
            .find(|other| other.text == node.text)
            .or_else(|| {
                other_action(running.iter(), &node.text).filter(|_| ios && path.is_empty())
            });
        match there {
            None => out.add(path, node),
            Some(existing) if existing.children == node.children => {
                if existing.text != node.text {
                    // `route-map X deny 10` is said by its header alone.
                    path.push(node.text.clone());
                    out.enter(path);
                    path.pop();
                }
            }
            Some(existing) => {
                let patchable = if out.grammar.syntax == Syntax::Ios
                    && path.is_empty()
                    && policy_map_name(&node.text).is_some()
                {
                    policy_patchable(existing, node)
                } else {
                    is_patchable_in_place(existing, node)
                };
                if out.grammar.is_ordered(&node.text) && !patchable {
                    out.warnings.push(format!(
                        "`{}` {REBUILT}; it is briefly absent while the new entries are applied",
                        first_line(&node.text)
                    ));
                    out.remove(path, existing);
                    out.add(path, node);
                } else {
                    path.push(node.text.clone());
                    diff_level(&existing.children, &node.children, path, out);
                    path.pop();
                }
            }
        }
    }
}

/// Remove what should no longer be there — unless a replace-style command in
/// the intended config has already overwritten it.
fn remove_level(
    running: &[Node],
    intended: &[Node],
    path: &[String],
    out: &mut Output<'_>,
    trunk_handled: bool,
) {
    let is_trunk_line = |text: &str| trunk_handled && text.starts_with(TRUNK_ALLOWED);
    let ios = out.grammar.syntax == Syntax::Ios;
    let mut lists_gone: BTreeSet<&str> = BTreeSet::new();
    let mut order: Vec<&Node> = running.iter().collect();
    if ios && is_port(path) {
        // Without its `bandwidth` a port shares out what its `speed` says: a
        // `speed` that goes too is gone by then.
        order.sort_by_key(|line| first_word(&line.text) == "bandwidth");
    }
    for node in order {
        if is_trunk_line(&node.text) || intended.iter().any(|other| other.text == node.text) {
            continue;
        }
        if ios && path.is_empty() && other_action(intended.iter(), &node.text).is_some() {
            // The entry stays, and does something else now.
            continue;
        }
        if ios
            && path.is_empty()
            && let Some((number, _)) = numbered_entry(&node.text)
        {
            // Removing one entry removes the list on a real device, and what
            // stays of it was seen to with what comes in (`numbered_list`).
            let stays = intended
                .iter()
                .any(|other| numbered_entry(&other.text).is_some_and(|(n, _)| n == number));
            if !stays && lists_gone.insert(number) {
                out.emit(path, format!("no access-list {number}"));
            }
            continue;
        }
        let section = path.last().map_or("", String::as_str);
        let replaced = out.grammar.slot(section, &node.text).is_some_and(|slot| {
            intended
                .iter()
                .any(|other| out.grammar.slot(section, &other.text).as_ref() == Some(&slot))
        });
        // `no ip http server` is taken back by `ip http server`, and `no
        // logging console` by the level it is to log at: what is wanted there
        // is among what is added. (`no ip address` needs nothing to take it
        // back: no command does.)
        let taken_back = || {
            matches!(
                out.grammar.negate(&node.text),
                Negation::Command(command)
                    if intended.iter().any(|other| {
                        (other.text == command
                            || ios && node.text.starts_with("no ")
                                && wording::takes_back(section, &other.text, &command))
                            && !running.iter().any(|now| now.text == other.text)
                    })
            )
        };
        if !replaced && !taken_back() {
            out.remove(path, node);
        }
    }
}

/// An ordered section can be edited in place when every entry carries its own
/// sequence number, or when the new version only appends entries — an access
/// list also when entries go out of it.
fn is_patchable_in_place(existing: &Node, intended: &Node) -> bool {
    let numbered = |node: &Node| {
        node.children.iter().all(|child| {
            child
                .text
                .split_whitespace()
                .next()
                .is_some_and(|word| word.parse::<u32>().is_ok())
        })
    };
    if numbered(existing) && numbered(intended) {
        return true;
    }
    if is_access_list(&existing.text) {
        let entries = |node: &Node| -> Vec<String> {
            node.children
                .iter()
                .map(|child| child.text.clone())
                .collect()
        };
        let (old, new) = (entries(existing), entries(intended));
        // `10 permit …` and `permit …` may be one entry: typed again beside
        // the other it is refused, and then taken out with it.
        let has_number = |entry: &String| first_word(entry).parse::<u32>().is_ok();
        return !old.iter().chain(&new).any(has_number) && keeps_its_order(&old, &new);
    }
    intended.children.len() >= existing.children.len()
        && existing
            .children
            .iter()
            .zip(&intended.children)
            .all(|(old, new)| old == new)
}

const TRUNK_ALLOWED: &str = "switchport trunk allowed vlan ";
/// What an interface without an address says. No command takes it away.
const NO_ADDRESS: &str = "no ip address";
/// What makes a port of a switch a routed one, and what makes it one of the
/// switch again. It refuses every other `switchport …` line in between.
const ROUTED: &str = "no switchport";
const SWITCHED: &str = "switchport";

/// Patch `switchport trunk allowed vlan` with `add`/`remove` instead of
/// restating the list. Restating it on a live trunk drops every VLAN that is
/// not in the new statement for the instant between the two commands, and a
/// mistyped list takes the uplink down outright.
fn diff_allowed_vlans(
    running: &[Node],
    intended: &[Node],
    path: &[String],
    out: &mut Output<'_>,
) -> bool {
    let collect = |nodes: &[Node]| -> Option<BTreeSet<u16>> {
        let mut set = BTreeSet::new();
        let mut seen = false;
        for node in nodes {
            let Some(list) = node.text.strip_prefix(TRUNK_ALLOWED) else {
                continue;
            };
            seen = true;
            let list = list.strip_prefix("add ").unwrap_or(list);
            match list.trim() {
                "all" => return None,
                "none" => {}
                ranges => set.extend(parse_vlan_ranges(ranges)?),
            }
        }
        seen.then_some(set)
    };
    let (Some(old), Some(new)) = (collect(running), collect(intended)) else {
        return false;
    };
    let added: Vec<u16> = new.difference(&old).copied().collect();
    let removed: Vec<u16> = old.difference(&new).copied().collect();
    if !added.is_empty() {
        out.emit(
            path,
            format!("{TRUNK_ALLOWED}add {}", format_vlan_ranges(&added)),
        );
    }
    if !removed.is_empty() {
        out.emit(
            path,
            format!("{TRUNK_ALLOWED}remove {}", format_vlan_ranges(&removed)),
        );
    }
    true
}

/// `"10,20,30-32"` → `{10, 20, 30, 31, 32}`.
pub fn parse_vlan_ranges(text: &str) -> Option<BTreeSet<u16>> {
    let mut set = BTreeSet::new();
    for part in text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        match part.split_once('-') {
            Some((low, high)) => {
                let (low, high) = (
                    low.trim().parse::<u16>().ok()?,
                    high.trim().parse::<u16>().ok()?,
                );
                if low > high || high > 4094 {
                    return None;
                }
                set.extend(low..=high);
            }
            None => {
                set.insert(part.parse::<u16>().ok().filter(|vlan| *vlan <= 4094)?);
            }
        }
    }
    Some(set)
}

/// `[10, 20, 30, 31, 32]` → `"10,20,30-32"`.
pub fn format_vlan_ranges(vlans: &[u16]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut iter = vlans.iter().copied().peekable();
    while let Some(start) = iter.next() {
        let mut end = start;
        while iter.peek() == Some(&(end + 1)) {
            end += 1;
            iter.next();
        }
        parts.push(if end == start {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
    }
    parts.join(",")
}

fn remediate_set(running: &str, intended: &str) -> Remediation {
    let lines = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| line.starts_with("set "))
            .map(str::to_string)
            .collect()
    };
    let (old, new) = (lines(running), lines(intended));
    let mut commands: Vec<String> = old
        .iter()
        .filter(|line| !new.contains(line))
        .map(|line| format!("delete {}", &line["set ".len()..]))
        .collect();
    commands.extend(new.iter().filter(|line| !old.contains(line)).cloned());
    Remediation {
        commands,
        warnings: Vec::new(),
        supported: true,
    }
}

static ROS_ADD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(/\S.*?) add (.+)$").expect("routeros add pattern"));
static ROS_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([A-Za-z0-9.\-]+)=("(?:[^"\\]|\\.)*"|\S+)"#).expect("routeros pair pattern")
});

fn remediate_routeros(running: &str, intended: &str) -> Remediation {
    let lines = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| line.starts_with('/'))
            .map(str::to_string)
            .collect()
    };
    let (old, new) = (lines(running), lines(intended));
    let mut commands = Vec::new();
    let mut warnings = Vec::new();

    // Make before break, as for the indented grammars.
    commands.extend(new.iter().filter(|line| !old.contains(line)).cloned());

    for line in old.iter().filter(|line| !new.contains(line)) {
        match ROS_ADD.captures(line) {
            Some(caps) => {
                // Identify the entry by its properties; secrets cannot be searched for.
                let filter: Vec<String> = ROS_PAIR
                    .captures_iter(&caps[2])
                    .filter(|pair| !matches!(&pair[1], "password" | "secret" | "passphrase" | "comment" | "private-key"))
                    .map(|pair| format!("{}={}", &pair[1], &pair[2]))
                    .collect();
                if filter.is_empty() {
                    warnings.push(format!("could not derive a removal for `{line}`"));
                } else {
                    commands.push(format!("{} remove [find {}]", &caps[1], filter.join(" ")));
                }
            }
            None => warnings.push(format!(
                "`{line}` is no longer wanted, but a `set` cannot be undone without knowing the default value"
            )),
        }
    }
    if !commands.is_empty() {
        warnings.push(
            "RouterOS remediation is derived line by line: an entry whose properties changed is removed and re-added. \
             Review the order if it touches the address or interface you manage the router through."
                .into(),
        );
    }
    Remediation {
        commands,
        warnings,
        supported: true,
    }
}

// ------------------------------------------------------ applying commands

/// What happened while applying configuration lines to a [`ConfigTree`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyReport {
    /// Things the caller should tell the user about the prediction.
    pub warnings: Vec<String>,
    /// Lines whose effect on the configuration could not be modelled; the
    /// prediction is incomplete where they appear.
    pub unmodelled: Vec<String>,
    /// Lines about something a device never shows in its configuration, so that
    /// neither what they did nor whether they were undone can be seen there.
    pub unseen: Vec<String>,
    /// False when the grammar has no block structure to apply lines to.
    pub supported: bool,
}

/// Does this line open a configuration section (so that what follows is
/// indented under it)?
pub fn opens_section(line: &str, syntax: Syntax) -> bool {
    let line = line.trim();
    match syntax {
        Syntax::Ios => opens_ios_section(line) || IOS_NESTED.is_match(line),
        Syntax::Vrp => VRP_SECTION.is_match(line),
        _ => false,
    }
}

fn opens_ios_section(line: &str) -> bool {
    IOS_SECTION.is_match(line) && !IOS_SETTING.is_match(line)
}

/// Does this line only make sense at the top level, so that typing it inside
/// a section is a mistake (or means the section was meant to be left first)?
pub fn is_global(line: &str, syntax: Syntax) -> bool {
    let line = line.trim();
    let line = line
        .strip_prefix("no ")
        .or_else(|| line.strip_prefix("undo "))
        .unwrap_or(line);
    match syntax {
        Syntax::Ios => {
            (IOS_GLOBAL.is_match(line) && !IOS_OF_A_PORT.is_match(line)) || opens_ios_section(line)
        }
        Syntax::Vrp => VRP_GLOBAL.is_match(line) || VRP_SECTION.is_match(line),
        _ => false,
    }
}

/// Whether a line that [`is_global`] is a line of the open `section` all the
/// same: NX-OS keeps the routes of a VRF inside `vrf context`.
pub fn belongs_in(line: &str, section: &str) -> bool {
    let line = line.trim();
    let line = line.strip_prefix("no ").unwrap_or(line);
    section.starts_with("vrf context ")
        && ["ip route ", "ipv6 route ", "ip domain", "ip name-server "]
            .iter()
            .any(|start| line.starts_with(start))
}

/// A section that is opened *inside* another one (`address-family` under
/// `router bgp`), rather than replacing it.
pub fn opens_nested(line: &str, syntax: Syntax) -> bool {
    syntax == Syntax::Ios && IOS_NESTED.is_match(line.trim())
}

static IOS_SECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:interface \S|router \S|line (?:con|vty|aux|console|tty|default$|template \S|\d)|vlan \d|ip(?:v6)? access-list \S|class-map \S|policy-map \S|route-map \S|vrf definition \S|vrf context \S|ip vrf \S|key chain \S|ip dhcp pool \S|crypto map \S+ \d|archive$|spanning-tree mst configuration$|control-plane(?: host)?$|monitor session \d+(?: type \S.*)?$|(?:radius|tacacs) server \S|aaa group server \S+ \S|crypto isakmp (?:policy \d|profile \S)|crypto ipsec profile \S|crypto keyring \S|crypto ikev2 (?:proposal|policy|keyring|profile) \S|crypto pki trustpoint \S|ip sla \d+$|event manager applet \S|time-range \S|object-group \S|track \d+ \S|flow (?:record|exporter|monitor) \S|ipv6 router \S|mac access-list extended \S|vpc domain \d|vlan configuration \d|aaa server radius dynamic-author$|controller \S|dial-peer voice \S|l2vpn \S|parameter-map type \S|pseudowire-class \S|redundancy$|telephony-service$|voice service \S|zone security \S|zone-pair security \S|management (?:api|ssh|telnet|console|security)\b|vlan access-map \S|daemon \S|fex \d+$|mlag(?: configuration)?$|stackwise-virtual$|switch virtual domain \d|call-home$|kron (?:policy-list|occurrence) \S|parser view \S|telemetry ietf subscription \d|aaa common-criteria policy \S|ip igmp profile \d|ipv6 dhcp pool \S|ipv6 nd raguard policy \S|ipv6 snooping policy \S|device-tracking policy \S)",
    )
    .expect("ios section pattern")
});

/// What only starts like a section: `ip vrf forwarding RED` puts an interface
/// into a VRF, and `ip access-list resequence WEB 10 10` numbers a list.
static IOS_SETTING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:ip vrf (?:forwarding|receive|select|sitemap|autoclassify)\b|ip access-list (?:(?:log-update|logging|resequence) |(?:match-local-traffic|persistent)$))")
        .expect("ios setting pattern")
});

static IOS_NESTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:address-family \S|class \S|template \S|af-interface \S|service-family \S|topology \S|service instance \d|destination$)",
    )
    .expect("ios nested pattern")
});

/// The lines the IOS family prints (and takes) at the end of some nested
/// sections, with how the section starts that each closes. They are how a
/// section ends and nothing it holds: a device prints them whoever typed them.
const CLOSES: &[(&str, &str)] = &[
    ("exit-address-family", "address-family"),
    ("exit-af-interface", "af-interface"),
    ("exit-af-topology", "topology"),
    ("exit-service-family", "service-family"),
    ("exit-peer-policy", "template"),
    ("exit-peer-session", "template"),
    ("exit-vrf", "vrf"),
];

/// Whether the IOS family ends a nested section with this line.
pub fn closes_section(line: &str) -> bool {
    closed_by(line).is_some()
}

fn closed_by(line: &str) -> Option<&'static str> {
    CLOSES
        .iter()
        .find(|(closes, _)| *closes == line)
        .map(|(_, opened)| *opened)
}

/// The sections of the IOS family that a line leaves by itself, with no `exit`
/// in front of it: how the section starts, and the lines that are its own. They
/// hold a line or two about the one thing their header says, people type the
/// next command right behind it, and the device takes that in the mode above.
const LEFT_BY_ITSELF: &[(&str, &str)] = &[
    (
        r"^track \d+ \S",
        r"^(?:no )?(?:default-state|delay|ip vrf|object|resolution|threshold)\b",
    ),
    // The policer of a class, whose actions may stand on lines of their own.
    (
        r"^police\b",
        r"^(?:no )?(?:conform-action|exceed-action|violate-action)\b",
    ),
];

static LEFT: LazyLock<Vec<(Regex, Regex)>> = LazyLock::new(|| {
    LEFT_BY_ITSELF
        .iter()
        .map(|(header, own)| {
            let compile = |pattern| Regex::new(pattern).expect("section that ends by itself");
            (compile(header), compile(own))
        })
        .collect()
});

/// Whether `line`, typed while the section `open` is the innermost one, ends it
/// by itself. Other sections are left with an `exit`, or the line is refused.
pub fn leaves_by_itself(open: &str, line: &str) -> bool {
    LEFT.iter()
        .find(|(header, _)| header.is_match(open))
        .is_some_and(|(_, own)| !own.is_match(line.trim()))
}

/// Whether this is an action of a policer, on a line of its own.
pub fn is_action(line: &str) -> bool {
    LEFT[1].1.is_match(line)
}

/// Commands that unambiguously belong at the top level: none of them is also
/// a sub-command of an interface, a line or a routing process.
static IOS_GLOBAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:hostname |sysname |switchport default |ip ospf name-lookup\b|username |enable (?:secret|password)\b|aaa |snmp-server |banner |clock |vtp |access-list |ip route |ipv6 route |ip domain|ip name-server |ip http |ip ssh |ip default-gateway |ip routing\b|ip forward-protocol |spanning-tree mode |spanning-tree vlan |spanning-tree portfast (?:edge |network |normal )?(?:bpduguard |bpdufilter )?default$|lldp run\b|cdp run\b|vlan internal |mac address-table |errdisable |boot system |crypto key |license |service (?:password-encryption|timestamps|compress|sequence|unsupported)\b)",
    )
    .expect("ios global pattern")
});

/// What only starts like one of those: one VLAN's cost on this port, the clock
/// of a serial line.
static IOS_OF_A_PORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:spanning-tree vlan \S+ (?:cost|port-priority)\b|clock (?:rate|source) )")
        .expect("ios port pattern")
});

static VRP_SECTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:interface \S|vlan \d|user-interface \S|acl \S|aaa$|ospf \d|bgp \d|isis \d)",
    )
    .expect("vrp section pattern")
});

static VRP_GLOBAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:sysname |vlan batch |ip route-static |snmp-agent |info-center |dns )")
        .expect("vrp global pattern")
});

/// The children at `path`, creating the sections on the way if they are missing.
fn children_at<'a>(roots: &'a mut Vec<Node>, path: &[String]) -> &'a mut Vec<Node> {
    let mut nodes = roots;
    for segment in path {
        let index = match nodes.iter().position(|node| node.text == *segment) {
            Some(index) => index,
            None => {
                nodes.push(Node {
                    text: segment.clone(),
                    children: Vec::new(),
                });
                nodes.len() - 1
            }
        };
        nodes = &mut nodes[index].children;
    }
    nodes
}

/// Add or replace one line among `nodes` (the lines of `section`), the way a
/// device would: a replace-style command takes over the line that holds the
/// same setting, one that says what a printed `no …` denies takes that away,
/// and anything else is appended unless it is already there, in whatever
/// words.
fn set_line(nodes: &mut Vec<Node>, section: &str, line: &str, grammar: &Grammar) -> bool {
    if let Some(rest) = line.strip_prefix(TRUNK_ALLOWED) {
        return set_allowed_vlans(nodes, rest.trim());
    }
    if grammar.syntax == Syntax::Ios && section.is_empty() && vlan_lists::set(nodes, line) {
        return true;
    }
    if grammar.syntax == Syntax::Ios && take_back(nodes, section, line) {
        return true;
    }
    if let Some(slot) = grammar.slot(section, line)
        && let Some(position) = nodes
            .iter()
            .position(|node| grammar.slot(section, &node.text).as_ref() == Some(&slot))
    {
        if grammar.syntax != Syntax::Ios || !wording::same(section, &nodes[position].text, line) {
            nodes[position].text = line.to_string();
            nodes[position].children.clear();
        }
        return true;
    }
    if !nodes.iter().any(|node| node.text == line)
        && !says(nodes, line)
        && !(grammar.syntax == Syntax::Ios && says_otherwise(nodes, section, line))
    {
        nodes.push(Node {
            text: line.to_string(),
            children: Vec::new(),
        });
    }
    true
}

/// Take away the `no …` that `line` takes back. Whether that is all there is
/// to it: a device that printed `no ip proxy-arp` prints nothing where it is
/// on, and some lines it prints either way.
fn take_back(nodes: &mut Vec<Node>, section: &str, line: &str) -> bool {
    const EITHER_WAY: &[&str] = &[
        "aaa new-model",
        "ip cef",
        "ip http server",
        "ip http secure-server",
        "service config",
        "service password-encryption",
    ];
    let denies = |node: &Node| {
        node.text
            .strip_prefix("no ")
            .is_some_and(|positive| wording::takes_back(section, line, positive))
    };
    let Some(at) = nodes.iter().position(denies) else {
        return false;
    };
    let positive = nodes.remove(at).text["no ".len()..].to_string();
    wording::same(section, line, &positive)
        && wording::prints_negative(section, &positive)
        && !EITHER_WAY.contains(&line)
}

/// Whether one of these lines says what `line` does in other words. Every way
/// to write a line begins with the same word, which spares reading the rest of
/// a configuration for each line that is typed.
fn says_otherwise(nodes: &[Node], section: &str, line: &str) -> bool {
    let word =
        |text: &str| -> String { first_word(text.strip_prefix("no ").unwrap_or(text)).into() };
    let first = word(line);
    let mut meant = None;
    nodes
        .iter()
        .filter(|node| word(&node.text) == first)
        .any(|node| {
            let meant = meant.get_or_insert_with(|| wording::plain(section, line));
            wording::plain(section, &node.text) == *meant
        })
}

/// Write the lines of `intended` that say what a line of `running` says the
/// way `running` has them: no two words for one thing are a difference.
fn align(intended: &mut [Node], running: &[Node], section: &str) {
    if wording::list_of(section).is_some() {
        align_entries(intended, running, section);
        return;
    }
    let there: HashMap<&str, &Node> = running
        .iter()
        .map(|node| (node.text.as_str(), node))
        .collect();
    let taken: HashSet<String> = intended.iter().map(|node| node.text.clone()).collect();
    // Only what is not there word for word is worth reading.
    let mut others: HashMap<Cow<'_, str>, &Node> = HashMap::new();
    if intended
        .iter()
        .any(|node| !there.contains_key(node.text.as_str()))
    {
        for node in running.iter().filter(|node| !taken.contains(&node.text)) {
            others
                .entry(wording::plain(section, &node.text))
                .or_insert(node);
        }
    }
    for node in intended {
        let now = match there.get(node.text.as_str()) {
            Some(now) => Some(*now),
            None => others.remove(wording::plain(section, &node.text).as_ref()),
        };
        if let Some(now) = now {
            node.text.clone_from(&now.text);
            align(&mut node.children, &now.children, &now.text);
        }
    }
}

/// The same for the entries of an access list, which one side may print with
/// their numbers and the other without.
fn align_entries(intended: &mut [Node], running: &[Node], section: &str) {
    let says = |entry: &str| wording::plain(section, wording::numbered(entry).1).into_owned();
    let is_numbered = |nodes: &[Node]| {
        let mut entries = nodes
            .iter()
            .filter(|node| !wording::numbered(&node.text).1.starts_with("remark"))
            .peekable();
        entries.peek().is_some() && entries.all(|node| wording::numbered(&node.text).0.is_some())
    };
    let (ours, theirs) = (is_numbered(intended), is_numbered(running));
    if ours && theirs {
        // Two numbers are two places: only the words are the device's.
        for node in intended.iter_mut() {
            let (number, entry) = (wording::numbered(&node.text).0, says(&node.text));
            if let Some(now) = running
                .iter()
                .find(|now| wording::numbered(&now.text).0 == number && says(&now.text) == entry)
            {
                node.text = now.text.clone();
            }
        }
        return;
    }
    if ours {
        // The numbers say the order, and that is the one they stand in.
        let order: Vec<u32> = intended
            .iter()
            .filter_map(|node| wording::numbered(&node.text).0)
            .collect();
        if order.is_sorted() {
            for node in intended.iter_mut() {
                node.text = wording::numbered(&node.text).1.to_string();
            }
        }
    }
    // One after the other, so that an entry is not taken for one that stands
    // before those it was found behind.
    let mut from = 0;
    let mut found: Vec<Option<usize>> = Vec::with_capacity(intended.len());
    for node in intended.iter() {
        let entry = says(&node.text);
        let at = running[from..]
            .iter()
            .position(|now| says(&now.text) == entry)
            .map(|at| from + at);
        from = at.map_or(from, |at| at + 1);
        found.push(at);
    }
    let last = running
        .iter()
        .filter_map(|node| wording::numbered(&node.text).0)
        .max()
        .unwrap_or(0);
    // What is new behind everything that is there gets the numbers a device
    // gives it, and the list is patched in place.
    let behind = found
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |at| at + 1);
    let all_behind = found[..behind].iter().all(Option::is_some);
    let mut next = last + 10;
    for (node, at) in intended.iter_mut().zip(found) {
        match at {
            Some(at) => node.text = running[at].text.clone(),
            None if theirs && all_behind && !node.text.starts_with("remark") => {
                node.text = format!("{next} {}", node.text);
                next += 10;
            }
            None => {}
        }
    }
}

/// Whether one of these lines says the same with an interface in it spelled
/// another way: `passive-interface Gi0/1`. A device keeps some lines with
/// short names in them (the ports of a mirror session) and most with long
/// ones.
fn says(nodes: &[Node], line: &str) -> bool {
    ifname::Meant::by(line).is_some_and(|meant| nodes.iter().any(|node| meant.is(&node.text)))
}

/// `switchport trunk allowed vlan …` edits one list, wherever the device
/// chooses to print it: `add` and `remove` patch it, a bare list replaces it,
/// and `add` on a trunk that has no list at all (every VLAN allowed) does
/// nothing.
fn set_allowed_vlans(nodes: &mut Vec<Node>, rest: &str) -> bool {
    let had_list = nodes
        .iter()
        .any(|node| node.text.starts_with(TRUNK_ALLOWED));
    let current: BTreeSet<u16> = nodes
        .iter()
        .filter_map(|node| node.text.strip_prefix(TRUNK_ALLOWED))
        .find_map(|list| parse_vlan_ranges(list.trim()))
        .unwrap_or_default();
    let next = if let Some(added) = rest.strip_prefix("add ") {
        if !had_list {
            return true;
        }
        match parse_vlan_ranges(added.trim()) {
            Some(added) => current.union(&added).copied().collect(),
            None => return false,
        }
    } else if let Some(removed) = rest.strip_prefix("remove ") {
        let Some(removed) = parse_vlan_ranges(removed.trim()) else {
            return false;
        };
        let base: BTreeSet<u16> = if had_list {
            current
        } else {
            (1..=4094).collect()
        };
        base.difference(&removed).copied().collect()
    } else if rest == "none" {
        BTreeSet::new()
    } else if rest == "all" {
        nodes.retain(|node| !node.text.starts_with(TRUNK_ALLOWED));
        return true;
    } else {
        match parse_vlan_ranges(rest) {
            Some(list) => list,
            None => return false,
        }
    };
    let list: Vec<u16> = next.into_iter().collect();
    let text = format!("{TRUNK_ALLOWED}{}", format_vlan_ranges(&list));
    let text = text.trim_end().to_string();
    let position = nodes
        .iter()
        .position(|node| node.text.starts_with(TRUNK_ALLOWED));
    nodes.retain(|node| !node.text.starts_with(TRUNK_ALLOWED));
    let node = Node {
        text,
        children: Vec::new(),
    };
    match position {
        Some(position) if position < nodes.len() => nodes.insert(position, node),
        _ => nodes.push(node),
    }
    true
}

impl ConfigTree {
    /// Apply configuration-mode lines to this tree, as the device would.
    ///
    /// This is the other half of [`remediate`]: it predicts what the running
    /// configuration will look like after a list of commands has been sent,
    /// so that a change can be compared with its own prediction afterwards
    /// instead of being taken on trust. Section headers enter blocks, `exit`
    /// and `end` leave them, `no …` removes, replace-style commands take over
    /// the line that holds the same setting, and the allowed-VLAN list of a
    /// trunk is patched as a set.
    ///
    /// Lines whose effect cannot be modelled are listed in the report rather
    /// than guessed at.
    pub fn apply(&mut self, commands: &[String], syntax: Syntax) -> ApplyReport {
        let mut report = ApplyReport {
            supported: matches!(syntax, Syntax::Ios | Syntax::Vrp),
            ..ApplyReport::default()
        };
        if !report.supported {
            report.warnings.push(
                "This platform's configuration grammar is not modelled, so the result of these commands cannot be predicted."
                    .into(),
            );
            return report;
        }
        let grammar = Grammar::for_syntax(syntax);
        let mut path: Vec<String> = Vec::new();
        let each = (syntax == Syntax::Ios).then(|| one_vlan_at_a_time(commands));
        for raw in each.as_deref().unwrap_or(commands) {
            self.apply_line(&mut path, raw, &grammar, &mut report);
        }
        report
    }

    /// One configuration-mode line; `path` is the section the device is in,
    /// before and after.
    fn apply_line(
        &mut self,
        path: &mut Vec<String>,
        raw: &str,
        grammar: &Grammar,
        report: &mut ApplyReport,
    ) {
        let syntax = grammar.syntax;
        let comment = if syntax == Syntax::Vrp { '#' } else { '!' };
        let line = raw.trim();
        if line.is_empty() || line.starts_with(comment) {
            return;
        }
        if line == grammar.exit_word {
            path.pop();
            return;
        }
        if line == "end" || line == "return" {
            path.clear();
            return;
        }
        if syntax == Syntax::Ios {
            if wording::never_shown(line) {
                report.unseen.push(line.to_string());
                return;
            }
            if path.last().is_some_and(|open| leaves_by_itself(open, line)) {
                path.pop();
            }
            if is_action(line) {
                self.give_action(path, line, report);
                return;
            }
            if let Some(opened) = closed_by(line) {
                if let Some(at) = path.iter().rposition(|open| first_word(open) == opened) {
                    path.truncate(at);
                }
                return;
            }
            if let Some(ports) = one_port_each(line, path.first().is_some_and(|open| mirrors(open)))
            {
                for port in ports {
                    self.apply_line(path, &port, grammar, report);
                }
                return;
            }
            if let [open] = path.as_slice()
                && let Some(number) = open.strip_prefix("access-list ")
            {
                let number = number.to_string();
                if self.edit_numbered(&number, line, report) {
                    return;
                }
                // Not an entry: the device looks for it in the mode above.
                path.clear();
            }
        }
        if let Some(target) = line
            .strip_prefix(grammar.negate_word)
            .and_then(|rest| rest.strip_prefix(' '))
        {
            let target = target.trim();
            if syntax == Syntax::Ios && remove_qos(&mut self.roots, path, target) {
                return;
            }
            if syntax == Syntax::Ios
                && let Some(entry) = route_map_entry(target)
            {
                let before = self.roots.len();
                self.roots
                    .retain(|node| route_map_entry(&node.text) != Some(entry));
                if self.roots.len() != before {
                    path.clear();
                }
                return;
            }
            if syntax == Syntax::Ios
                && path.first().is_some_and(|open| is_access_list(open))
                && target.parse::<u32>().is_ok()
                && children_at(&mut self.roots, path)
                    .iter()
                    .all(|node| wording::numbered(&node.text).0.is_none())
            {
                // Which entry has which number this device does not print.
                report.unmodelled.push(line.to_string());
                return;
            }
            remove_line(&mut self.roots, path, target, syntax);
            if syntax == Syntax::Ios {
                self.print_negative(path, target);
            }
            return;
        }
        if let Some(name) = line.strip_prefix("default interface ") {
            let section = format!("interface {}", name.trim());
            // The header can say more than the name does (`interface
            // Serial0/0/0.1 point-to-point`).
            let is_it = |text: &str| {
                text.get(..section.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(&section))
                    && matches!(text.as_bytes().get(section.len()), None | Some(b' '))
            };
            match self.roots.iter_mut().find(|node| is_it(&node.text)) {
                Some(node) => node.children.clear(),
                None => self.roots.push(Node {
                    text: section.clone(),
                    children: Vec::new(),
                }),
            }
            path.clear();
            report.warnings.push(format!(
                "`{line}` resets the port: the prediction assumes it removes every configuration line of `{section}`, and the device may also put back lines that belong to its defaults."
            ));
            return;
        }
        if line.to_ascii_lowercase().starts_with("interface range ") {
            report.unmodelled.push(line.to_string());
            return;
        }
        if opens_section(line, syntax) {
            enter_section(&mut self.roots, path, line, syntax);
            return;
        }
        let line = if syntax == Syntax::Ios {
            let roots = &self.roots;
            let section = path.last().map_or("", String::as_str);
            wording::printed(section, &spelled_in(path, line), &mut |pattern| {
                fn any(nodes: &[Node], pattern: &Regex) -> bool {
                    nodes
                        .iter()
                        .any(|node| pattern.is_match(&node.text) || any(&node.children, pattern))
                }
                any(roots, pattern)
            })
        } else {
            line.to_string()
        };
        if syntax == Syntax::Ios && line == VTP_SERVER {
            path.clear();
            self.roots.retain(|node| !node.text.starts_with(VTP_MODE));
            return;
        }
        let nodes = children_at(&mut self.roots, path);
        if path.first().is_some_and(|open| every_vlan_is(open, &line)) {
            let setting = first_word(&line);
            nodes.retain(|node| first_word(&node.text) != setting);
            return;
        }
        if syntax == Syntax::Ios && path.first().is_some_and(|open| is_access_list(open)) {
            set_entry(nodes, &path[0], &line);
            return;
        }
        let section = path.last().map_or("", String::as_str);
        if syntax == Syntax::Ios
            && path.len() == 1
            && is_port(path)
            && takes_addresses(nodes, &line)
        {
            nodes.retain(|node| !is_address(&node.text));
            report.warnings.push(format!(
                "`{line}` takes the addresses of `{}` away, as the device does when it puts an interface into another VRF: an address has to be given again after it.",
                path[0]
            ));
        }
        if !set_line(nodes, section, &line, grammar) {
            report.unmodelled.push(raw.trim().to_string());
        }
    }

    /// `exceed-action drop` on a line of its own, behind `police …` in a class
    /// of a policy map.
    fn give_action(&mut self, path: &mut Vec<String>, line: &str, report: &mut ApplyReport) {
        if path.last().is_some_and(|open| open.starts_with("police")) {
            path.pop();
        }
        let given = is_policy_class(path)
            .then(|| {
                let class = children_at(&mut self.roots, path);
                let policer = class
                    .iter_mut()
                    .find(|node| first_word(&node.text) == "police")?;
                policer.text = wording::with_action(&policer.text, line)?;
                Some(policer.text.clone())
            })
            .flatten();
        match given {
            // What follows is still about this policer, and an `exit` ends it
            // and not the class.
            Some(policer) => path.push(policer),
            None => report.unmodelled.push(line.to_string()),
        }
    }

    /// What is left where something was switched off that is on by default: the
    /// device prints the `no …` itself.
    fn print_negative(&mut self, path: &mut Vec<String>, target: &str) {
        let section = path.last().cloned().unwrap_or_default();
        if !wording::prints_negative(&section, target) {
            if section.is_empty() || !wording::prints_negative("", target) {
                return;
            }
            path.clear();
        }
        let nodes = children_at(&mut self.roots, path);
        let text = format!("no {target}");
        let section = path.last().map_or("", String::as_str);
        if section.is_empty() && vlan_lists::set(nodes, &text) {
            return;
        }
        if !says_otherwise(nodes, section, &text) {
            nodes.push(Node {
                text,
                children: Vec::new(),
            });
        }
    }

    /// A line typed in `ip access-list extended 101` where the device prints
    /// that list as `access-list 101 …`, a line for each entry. `false` for a
    /// line that is no entry.
    fn edit_numbered(&mut self, number: &str, line: &str, report: &mut ApplyReport) -> bool {
        let (removes, entry) = match line.strip_prefix("no ") {
            Some(entry) => (true, entry.trim()),
            None => (false, line),
        };
        let first = first_word(entry);
        if !first.is_empty() && first.chars().all(|c| c.is_ascii_digit()) {
            // Which entry has which number is not printed for such a list.
            report.unmodelled.push(line.to_string());
            return true;
        }
        if !matches!(first, "permit" | "deny" | "remark") {
            return false;
        }
        let text = format!("access-list {number} {entry}");
        if removes {
            self.roots
                .retain(|node| !wording::same("", &node.text, &text));
        } else if !says_otherwise(&self.roots, "", &text) {
            let after = self
                .roots
                .iter()
                .rposition(|node| numbered_entry(&node.text).is_some_and(|(n, _)| n == number))
                .map_or(self.roots.len(), |last| last + 1);
            self.roots.insert(
                after,
                Node {
                    text,
                    children: Vec::new(),
                },
            );
        }
        true
    }
}

/// Where a list of typed lines has got to: the sections that are open, the
/// outermost first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    open: Vec<String>,
    /// The policer that was typed last in the class that is open.
    policer: Option<String>,
}

impl Place {
    /// Leave the section that `line` ends by itself ([`leaves_by_itself`]).
    pub fn end_by_itself(&mut self, line: &str, syntax: Syntax) {
        let leaves = if syntax == Syntax::Vrp {
            "quit"
        } else {
            "exit"
        };
        if syntax == Syntax::Ios
            && line.trim() != leaves
            && self
                .open
                .last()
                .is_some_and(|open| leaves_by_itself(open, line))
        {
            self.open.pop();
        }
    }

    pub fn open(&self) -> &[String] {
        &self.open
    }

    /// Go where `line` leads: into the section it opens, out of the one it
    /// leaves, or nowhere.
    pub fn follow(&mut self, line: &str, syntax: Syntax) {
        let line = line.trim();
        self.end_by_itself(line, syntax);
        if syntax == Syntax::Ios && is_policy_class(&self.open) {
            if is_action(line) {
                self.open.extend(self.policer.take());
                return;
            }
            self.policer = (first_word(line) == "police").then(|| line.to_string());
        }
        let leaves = if syntax == Syntax::Vrp {
            "quit"
        } else {
            "exit"
        };
        if line == leaves {
            self.open.pop();
        } else if line == "end" || line == "return" || line.starts_with("default interface ") {
            self.open.clear();
        } else if let Some(opened) = closed_by(line).filter(|_| syntax == Syntax::Ios) {
            if let Some(at) = self
                .open
                .iter()
                .rposition(|open| first_word(open) == opened)
            {
                self.open.truncate(at);
            }
        } else if opens_section(line, syntax) {
            enter(&mut self.open, line, syntax);
        }
    }
}

/// Go from the open sections `path` into the one `line` opens. Whether that
/// is one inside them.
fn enter(path: &mut Vec<String>, line: &str, syntax: Syntax) -> bool {
    // Only a BGP peer template is a template inside another section; an
    // interface template typed from an interface opens at the top level, as
    // the device reads a command its mode does not have in the mode above.
    let nests = !(first_word(line) == "template"
        && !path.first().is_some_and(|open| open.starts_with("router ")));
    if !opens_nested(line, syntax) || path.is_empty() || !nests {
        path.clear();
        path.push(line.to_string());
        return false;
    }
    // A section of the kind that is open already is its sibling: `class
    // VIDEO` typed in class VOICE of a policy map moves to class VIDEO,
    // because IOS reads a command its mode does not have in the mode
    // above. (`address-family` under `router bgp` alike.)
    if let Some(at) = path
        .iter()
        .skip(1)
        .rposition(|open| first_word(open) == first_word(line))
    {
        path.truncate(at + 1);
    }
    path.push(line.to_string());
    true
}

/// Open the section `line` starts, the way the device moves between modes.
fn enter_section(roots: &mut Vec<Node>, path: &mut Vec<String>, line: &str, syntax: Syntax) {
    if enter(path, line, syntax) {
        // IOS keeps `class class-default` the last class of a policy map,
        // wherever a new class is typed.
        if syntax == Syntax::Ios
            && path.len() == 2
            && policy_map_name(&path[0]).is_some()
            && class_of(line).is_some_and(|name| name != CLASS_DEFAULT)
        {
            let classes = children_at(roots, &path[..1]);
            if !classes.iter().any(|node| node.text == line) {
                let at = classes
                    .iter()
                    .position(|node| class_of(&node.text) == Some(CLASS_DEFAULT))
                    .unwrap_or(classes.len());
                classes.insert(
                    at,
                    Node {
                        text: line.to_string(),
                        children: Vec::new(),
                    },
                );
            }
        }
        children_at(roots, path);
        return;
    }
    path.clear();
    let mut header = line.to_string();
    if syntax == Syntax::Ios
        && let Some(number) = numbered_section(line)
        && roots
            .iter()
            .any(|node| numbered_entry(&node.text).is_some_and(|(n, _)| n == number))
    {
        // The list is there, as lines of its own: see `edit_numbered`.
        path.push(format!("access-list {number}"));
        return;
    }
    if syntax == Syntax::Ios
        && let Some(entry) = route_map_entry(line)
        && let Some(existing) = roots
            .iter_mut()
            .find(|node| route_map_entry(&node.text) == Some(entry))
    {
        // An entry of a route map is one per number: naming it again with
        // the other action changes that and keeps its statements.
        existing.text = header.clone();
    }
    if syntax == Syntax::Ios
        && let Some(name) = class_map_name(line)
    {
        // A class map is one per name: naming it again with a match type
        // changes the type and keeps its statements, naming it without one
        // enters it as it is (a new one is `match-all`).
        let typed = class_map_header(line).unwrap_or_else(|| line.to_string());
        let explicit = line.split_whitespace().count() == 3;
        match roots
            .iter_mut()
            .find(|node| class_map_name(&node.text) == Some(name))
        {
            Some(existing) => {
                if explicit {
                    existing.text = typed;
                }
                header = existing.text.clone();
            }
            None => header = typed,
        }
    }
    path.push(header);
    children_at(roots, path);
}

fn first_word(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

/// The VLANs of a line that is for several: `vlan 10,20,30-32`.
fn several_vlans(line: &str) -> Option<BTreeSet<u16>> {
    line.trim()
        .strip_prefix("vlan ")
        .filter(|list| list.contains([',', '-']))
        .and_then(parse_vlan_ranges)
}

/// Whether this line of the section `header` says what a VLAN is anyway, so
/// that no device prints it: that it is active, or `name VLAN0040` in VLAN 40,
/// which is what one without a name is called.
fn every_vlan_is(header: &str, line: &str) -> bool {
    let Some(list) = header
        .strip_prefix("vlan ")
        .filter(|list| list.starts_with(|first: char| first.is_ascii_digit()))
    else {
        return false;
    };
    line == "state active"
        || line.strip_prefix("name ").is_some_and(|name| {
            list.parse::<u16>()
                .is_ok_and(|vlan| name == format!("VLAN{vlan:04}"))
        })
}

/// A switch refuses a name that another of its VLANs has ("VLAN name printers
/// is already in use"). Where a name moves from one VLAN to another, the one
/// that has it gives it up first, whether it stays, takes another or goes: two
/// that change names have no other order.
fn free_vlan_names(running: &[Node], intended: &[Node], _: &mut Vec<String>) -> Vec<String> {
    let name_of = |node: &Node| -> Option<String> {
        node.text.strip_prefix("vlan ")?;
        let named = |line: &&Node| line.text.starts_with("name ");
        node.children
            .iter()
            .find(named)
            .map(|line| line.text.clone())
    };
    let names = |roots: &[Node]| -> HashMap<String, String> {
        let named = |node: &Node| Some((node.text.clone(), name_of(node)?));
        roots.iter().filter_map(named).collect()
    };
    let (now, then) = (names(running), names(intended));
    // Who gets a name it does not have now.
    let given: HashSet<&String> = then
        .iter()
        .filter(|(vlan, name)| now.get(*vlan) != Some(*name))
        .map(|(_, name)| name)
        .collect();
    let mut out = Vec::new();
    for node in running {
        if let Some(name) = now.get(&node.text)
            && then.get(&node.text) != Some(name)
            && given.contains(name)
        {
            out.extend([node.text.clone(), "no name".into(), "exit".into()]);
        }
    }
    out
}

/// Whether a configuration that has `line` (in `section`, or at the top level)
/// says no more than one without it, which is why none that a device prints
/// has it. Asked for, it still takes away what the device has in its place.
pub fn is_said_anyway(section: Option<&str>, line: &str) -> bool {
    match section {
        Some(section) => every_vlan_is(section, line),
        None => line == VTP_SERVER,
    }
}

/// How a switch shares its VLANs with others (VTP), and what it is when nobody
/// has said: then it prints no such line.
const VTP_MODE: &str = "vtp mode ";
const VTP_SERVER: &str = "vtp mode server";

/// A section for each VLAN of a line that is for several. Devices print those
/// that have nothing of their own like that (NX-OS and EOS all of them, and
/// the ones with a name again by themselves). As one line, a VLAN more made it
/// another line: the way from one to the other removed them all.
fn canonical_vlans(roots: &mut Vec<Node>) {
    roots.retain(|node| node.text != VTP_SERVER);
    for node in roots.iter_mut() {
        let Node { text, children } = node;
        children.retain(|line| !every_vlan_is(text, &line.text));
    }
    if !roots.iter().any(|node| several_vlans(&node.text).is_some()) {
        return;
    }
    let mut out: Vec<Node> = Vec::with_capacity(roots.len());
    let mut known: HashMap<String, usize> = HashMap::new();
    for node in std::mem::take(roots) {
        let headers: Vec<String> = match several_vlans(&node.text) {
            Some(vlans) => vlans.iter().map(|vlan| format!("vlan {vlan}")).collect(),
            None if node.text.starts_with("vlan ") => vec![node.text.clone()],
            None => {
                out.push(node);
                continue;
            }
        };
        for header in headers {
            let at = *known.entry(header.clone()).or_insert_with(|| {
                out.push(Node {
                    text: header,
                    children: Vec::new(),
                });
                out.len() - 1
            });
            for child in &node.children {
                if !out[at].children.contains(child) {
                    out[at].children.push(child.clone());
                }
            }
        }
    }
    *roots = out;
}

/// Typed lines with those for several VLANs at once written out for each: what
/// they leave behind is a section per VLAN, some of which may have been there.
pub fn one_vlan_at_a_time(commands: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(commands.len());
    let mut at = 0;
    while at < commands.len() {
        let line = commands[at].trim();
        let (negate, header) = match line.strip_prefix("no ") {
            Some(target) => ("no ", target),
            None => ("", line),
        };
        let Some(vlans) = several_vlans(header) else {
            out.push(commands[at].clone());
            at += 1;
            continue;
        };
        at += 1;
        let body = at;
        if negate.is_empty() {
            while commands.get(at).is_some_and(|line| {
                let line = line.trim();
                line != "exit" && line != "end" && !is_global(line, Syntax::Ios)
            }) {
                at += 1;
            }
        }
        for vlan in vlans {
            out.push(format!("{negate}vlan {vlan}"));
            out.extend(commands[body..at].iter().cloned());
        }
    }
    out
}

// ------------------------------------- lines that are one thing in many words

/// `access-list 101 permit ip any any` → (`101`, `permit ip any any`).
fn numbered_entry(text: &str) -> Option<(&str, &str)> {
    let (number, entry) = text.strip_prefix("access-list ")?.split_once(' ')?;
    let is_number = number.parse::<u32>().is_ok();
    (is_number && !entry.trim().is_empty()).then_some((number, entry.trim()))
}

/// Which kind of access list a number is, by the ranges the IOS family has.
pub fn numbered_kind(number: &str) -> Option<&'static str> {
    match number.parse::<u32>().ok()? {
        1..=99 | 1300..=1999 => Some("standard"),
        100..=199 | 2000..=2699 => Some("extended"),
        _ => None,
    }
}

/// `ip access-list extended 101` → `101`: the section in which the entries of
/// a numbered list are edited one by one.
fn numbered_section(header: &str) -> Option<&str> {
    let words: Vec<&str> = header.split_whitespace().collect();
    match words.as_slice() {
        ["ip", "access-list", kind, number] if numbered_kind(number) == Some(*kind) => Some(number),
        _ => None,
    }
}

fn is_access_list(header: &str) -> bool {
    header.starts_with("ip access-list ") || header.starts_with("ipv6 access-list ")
}

fn is_address(line: &str) -> bool {
    line.starts_with("ip address ") || line.starts_with("ipv6 address ")
}

/// Whether `line` puts an interface that has an address into another VRF: "%
/// Interface GigabitEthernet0/1 IPv4 disabled and address(es) removed due to
/// enabling VRF RED".
fn takes_addresses(nodes: &[Node], line: &str) -> bool {
    (line.starts_with("vrf forwarding ") || line.starts_with("ip vrf forwarding "))
        && !nodes.iter().any(|node| node.text == line)
        && nodes.iter().any(|node| is_address(&node.text))
}

/// Put an entry into an access list where the device puts it: one with a number
/// in its place, one without behind the others. A list that prints its numbers
/// gives the new one ten more than the last has.
fn set_entry(nodes: &mut Vec<Node>, list: &str, line: &str) {
    let (number, entry) = wording::numbered(line);
    let is_remark = |text: &str| wording::numbered(text).1.starts_with("remark");
    let numbers: Vec<Option<u32>> = nodes
        .iter()
        .map(|node| wording::numbered(&node.text).0)
        .collect();
    let prints = nodes.iter().any(|node| !is_remark(&node.text))
        && nodes
            .iter()
            .zip(&numbers)
            .all(|(node, number)| number.is_some() || is_remark(&node.text));
    let there = nodes.iter().zip(&numbers).any(|(node, other)| {
        wording::same(list, wording::numbered(&node.text).1, entry)
            && (number.is_none() || other.is_none() || *other == number)
    });
    // The same remark may stand in a list twice; the same entry is not taken
    // again.
    if there && !(is_remark(line) && number.is_none()) {
        return;
    }
    let (at, text) = match number {
        None if prints && !is_remark(line) => {
            let last = numbers.iter().flatten().max().copied().unwrap_or(0);
            (nodes.len(), format!("{} {entry}", last + 10))
        }
        None => (nodes.len(), line.to_string()),
        Some(number) => {
            // Not printed, the numbers are those a device gives: ten, twenty.
            let mut given = 0;
            let at = nodes.iter().zip(&numbers).position(|(node, other)| {
                let own = other.unwrap_or_else(|| {
                    given += if is_remark(&node.text) { 0 } else { 10 };
                    given
                });
                own > number
            });
            (at.unwrap_or(nodes.len()), line.to_string())
        }
    };
    nodes.insert(
        at,
        Node {
            text,
            children: Vec::new(),
        },
    );
}

/// Whether `no permit ip any any` takes this entry out of an access list: that
/// one, by its number where it has one, and not `permit ip any any log`.
fn entry_is(list: &str, entry: &str, target: &str) -> bool {
    let (number, says) = wording::numbered(entry);
    entry == target
        || number.is_some_and(|number| target.parse() == Ok(number))
        || match wording::numbered(target) {
            (None, target) => wording::same(list, says, target),
            (wanted, target) => number == wanted && wording::same(list, says, target),
        }
}

/// Whether what `old` loses, and what `new` has after everything that stays,
/// is the whole difference between two lists whose order counts.
fn keeps_its_order(old: &[String], new: &[String]) -> bool {
    let stays: Vec<&String> = old.iter().filter(|entry| new.contains(entry)).collect();
    new.len() >= stays.len()
        && stays.iter().zip(new).all(|(stays, entry)| *stays == entry)
        // A remark can stand in a list twice; which of them a line means
        // that says it again cannot be told.
        && !new[stays.len()..].iter().any(|entry| old.contains(entry))
}

/// Make a numbered access list what it should be. A device prints it as a
/// line for each entry, and takes `no access-list 101 permit …` for `no
/// access-list 101`: "You cannot delete an entry from a numbered access list;
/// trying to do so will delete the entire access list" (Cisco, IP Access List
/// Overview, IOS 15M&T). Entries are taken out of it where they can be, in
/// `ip access-list extended 101`.
fn numbered_list(running: &[Node], intended: &[&Node], node: &Node, out: &mut Output<'_>) {
    let Some((number, _)) = numbered_entry(&node.text) else {
        return;
    };
    fn entries<'a>(nodes: impl Iterator<Item = &'a Node>, number: &str) -> Vec<String> {
        nodes
            .filter_map(|node| numbered_entry(&node.text))
            .filter(|(other, _)| *other == number)
            .map(|(_, entry)| entry.to_string())
            .collect()
    }
    // The list is dealt with once, where its first entry stands.
    let first = intended
        .iter()
        .find(|other| numbered_entry(&other.text).is_some_and(|(n, _)| n == number));
    if !first.is_some_and(|first| std::ptr::eq(*first, node)) {
        return;
    }
    let old = entries(running.iter(), number);
    let new = entries(intended.iter().copied(), number);
    let line = |entry: &String| format!("access-list {number} {entry}");
    if new.starts_with(&old) {
        for entry in &new[old.len()..] {
            out.emit(&[], line(entry));
        }
        return;
    }
    if keeps_its_order(&old, &new)
        && let Some(kind) = numbered_kind(number)
    {
        let section = [format!("ip access-list {kind} {number}")];
        for entry in new.iter().filter(|entry| !old.contains(entry)) {
            out.emit(&section, entry.clone());
        }
        for entry in old.iter().filter(|entry| !new.contains(entry)) {
            out.emit(&section, format!("no {entry}"));
        }
        return;
    }
    out.warnings.push(format!(
        "`access-list {number}` {REBUILT}; it is briefly absent while the new entries are applied"
    ));
    out.emit(&[], format!("no access-list {number}"));
    for entry in &new {
        out.emit(&[], line(entry));
    }
}

/// `route-map NAME permit 10` → (`NAME`, `10`). The entry of that number is
/// the same one whatever it does.
fn route_map_entry(text: &str) -> Option<(&str, &str)> {
    let mut words = text.strip_prefix("route-map ")?.split_whitespace();
    let (name, action, number) = (words.next()?, words.next()?, words.next()?);
    (matches!(action, "permit" | "deny") && number.parse::<u32>().is_ok() && words.next().is_none())
        .then_some((name, number))
}

/// The line among `nodes` that is the same entry of a route map as `text`, in
/// other words than those.
fn other_action<'a>(mut nodes: impl Iterator<Item = &'a Node>, text: &str) -> Option<&'a Node> {
    let entry = route_map_entry(text)?;
    nodes.find(|node| route_map_entry(&node.text) == Some(entry))
}

/// Whether the lines of this section may name the ports of a mirror session
/// (NX-OS has them in one).
fn mirrors(header: &str) -> bool {
    header.starts_with("monitor session ")
}

/// A line that gives a mirror session several ports, or takes them from it,
/// as a line for each. Which of them a device prints together depends on
/// which were given together, and not on what is mirrored. `in_session` in
/// the section NX-OS has for a session.
pub fn one_port_each(line: &str, in_session: bool) -> Option<Vec<String>> {
    let target = line.strip_prefix("no ").unwrap_or(line);
    if !(mirrors(target) || in_session && matches!(first_word(target), "source" | "destination")) {
        return None;
    }
    let mentions = ifname::mentions(line);
    let [at] = mentions.as_slice() else {
        return None;
    };
    let ports = ifname::list(&line[at.clone()]).ok()?;
    (ports.len() > 1).then(|| {
        ports
            .iter()
            .map(|port| format!("{}{port}{}", &line[..at.start], &line[at.end..]))
            .collect()
    })
}

fn canonical_mirrors(roots: &mut Vec<Node>) {
    fn each(nodes: &mut Vec<Node>, in_session: bool) {
        for node in std::mem::take(nodes) {
            let lines = one_port_each(&node.text, in_session).unwrap_or_default();
            if lines.is_empty() {
                nodes.push(node);
                continue;
            }
            for text in lines {
                if !nodes.iter().any(|other| other.text == text) {
                    nodes.push(Node {
                        text,
                        children: Vec::new(),
                    });
                }
            }
        }
    }
    if !roots.iter().any(|node| mirrors(&node.text)) {
        return;
    }
    each(roots, false);
    for node in roots.iter_mut().filter(|node| mirrors(&node.text)) {
        each(&mut node.children, true);
    }
}

/// `no …` / `undo …`: inside the open section first, as the device does, then
/// at the top level.
fn remove_line(roots: &mut Vec<Node>, path: &mut Vec<String>, target: &str, syntax: Syntax) {
    let matches = |text: &str| text == target || text.starts_with(&format!("{target} "));
    // Spelled another way than the device has it (see `says`).
    let meant = ifname::Meant::by(target);
    let means = |text: &str| meant.as_ref().is_some_and(|meant| meant.begins(text));
    // In other words than the device has: `no logging 10.1.1.1` where it has
    // `logging host 10.1.1.1`.
    let in_other_words = |section: &str, text: &str| {
        if syntax != Syntax::Ios || first_word(text) != first_word(target) {
            return false;
        }
        let (text, target) = (
            wording::plain(section, text),
            wording::plain(section, target),
        );
        text == target
            || text
                .strip_prefix(target.as_ref())
                .is_some_and(|rest| rest.starts_with(' '))
    };
    // `no class VIDEO` typed in class VOICE of a policy map takes VIDEO out of
    // the policy: like `class VIDEO` (`enter_section`) it is read in the mode
    // above, and that is where the device is after it.
    if path.len() > 1
        && path.last().is_some_and(|open| {
            opens_nested(open, syntax) && first_word(open) == first_word(target)
        })
    {
        path.pop();
        children_at(roots, path).retain(|node| !(matches(&node.text) || means(&node.text)));
        return;
    }
    if !path.is_empty() {
        let list = is_access_list(&path[0]).then(|| path[0].clone());
        let section = path[path.len() - 1].clone();
        let nodes = children_at(roots, path);
        if target.starts_with(TRUNK_ALLOWED.trim_end()) {
            nodes.retain(|node| !node.text.starts_with(TRUNK_ALLOWED));
            return;
        }
        let before = nodes.len();
        nodes.retain(|node| {
            !if let Some(list) = &list {
                entry_is(list, &node.text, target)
            } else {
                matches(&node.text)
            }
        });
        if nodes.len() == before {
            nodes.retain(|node| !(means(&node.text) || in_other_words(&section, &node.text)));
        }
        if nodes.len() != before || target == "shutdown" {
            return;
        }
    }
    if syntax == Syntax::Ios && vlan_lists::remove(roots, target) {
        path.clear();
        return;
    }
    let before = roots.len();
    roots.retain(|node| !matches(&node.text));
    if roots.len() == before {
        roots.retain(|node| !(means(&node.text) || in_other_words("", &node.text)));
    }
    if roots.len() != before {
        path.clear();
    }
}

// ------------------------------------------------------------ modular QoS
//
// Class maps, policy maps and the service policies that attach them (the
// modular QoS command line of the IOS family). Three things about it decide
// whether a plan can be applied in the order it gives and whether a device
// that did what was asked matches its prediction:
//
// * what depends on what: a policy map uses the class maps its classes name,
//   an interface (or a class of a parent policy) uses the policy it attaches.
//   IOS — and the simulator — refuses to remove what is in use, to name a
//   class map or policy map that does not exist yet, and to attach a second
//   policy in one direction;
// * a class holds one priority, bandwidth, policer, shaper, marking and child
//   policy each: typing another replaces it (the replace-style rules above);
// * a marking is kept as a code point and printed back by name where it has
//   one, the values of a `match` statement in ascending order.
//
// Only the plain forms are read here (`class-map [match-any|match-all] NAME`,
// `policy-map NAME`, `service-policy input|output NAME`); `… type …` maps
// (inspection, control plane) are left to the generic rules.

/// The class a policy map always ends with.
const CLASS_DEFAULT: &str = "class-default";

/// `class-map [match-any | match-all] NAME` → `NAME`.
fn class_map_name(text: &str) -> Option<&str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["class-map", "match-any" | "match-all", name] => Some(name),
        ["class-map", name] if !matches!(*name, "type" | "match-any" | "match-all") => Some(name),
        _ => None,
    }
}

/// The header a device prints a class map with: `match-all` when no type
/// was typed.
fn class_map_header(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["class-map", kind @ ("match-any" | "match-all"), name] => {
            Some(format!("class-map {kind} {name}"))
        }
        ["class-map", name] if !matches!(*name, "type" | "match-any" | "match-all") => {
            Some(format!("class-map match-all {name}"))
        }
        _ => None,
    }
}

/// `policy-map NAME` → `NAME`.
fn policy_map_name(text: &str) -> Option<&str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["policy-map", name] if *name != "type" => Some(name),
        _ => None,
    }
}

/// `class NAME` → `NAME`.
fn class_of(text: &str) -> Option<&str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["class", name] => Some(name),
        _ => None,
    }
}

/// `service-policy input|output NAME` → (`input`|`output`, `NAME`): a policy
/// attached to the section the line is in (an interface, the control plane).
fn attachment(text: &str) -> Option<(&str, &str)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["service-policy", direction @ ("input" | "output"), name] => Some((direction, name)),
        _ => None,
    }
}

/// `service-policy NAME` in a class: the policy applied to that class's traffic.
fn child_policy(text: &str) -> Option<&str> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        ["service-policy", name] if !matches!(*name, "input" | "output" | "type") => Some(name),
        _ => None,
    }
}

/// Is `path` a class of a policy map?
fn is_policy_class(path: &[String]) -> bool {
    path.len() == 2 && policy_map_name(&path[0]).is_some() && class_of(&path[1]).is_some()
}

/// Is `path` a policy map itself (the level of its classes)?
fn is_policy_map(path: &[String]) -> bool {
    path.len() == 1 && policy_map_name(&path[0]).is_some()
}

/// Is `path` an interface: where a policy is attached, and what gives it the
/// rate it shares out?
fn is_port(path: &[String]) -> bool {
    path.len() == 1 && path[0].starts_with("interface ")
}

fn find_policy<'a>(nodes: &'a [Node], name: &str) -> Option<&'a Node> {
    nodes
        .iter()
        .find(|node| policy_map_name(&node.text) == Some(name))
}

fn find_class_map<'a>(nodes: &'a [Node], name: &str) -> Option<&'a Node> {
    nodes
        .iter()
        .find(|node| class_map_name(&node.text) == Some(name))
}

/// The class names of a policy map, in order.
fn classes_of(policy: &Node) -> impl Iterator<Item = &str> {
    policy
        .children
        .iter()
        .filter_map(|class| class_of(&class.text))
}

/// The policies applied inside the classes of a policy map.
fn child_policies(policy: &Node) -> impl Iterator<Item = &str> {
    policy
        .children
        .iter()
        .flat_map(|class| class.children.iter())
        .filter_map(|action| child_policy(&action.text))
}

/// How deep policies are followed into each other: a device takes three
/// levels. What was looked at once is not looked at again either (`entered`,
/// `seen`): a configuration in which policies hold each other, which no device
/// could have and one may still answer with, would take for ever.
const NESTED: usize = 8;

/// The top-level sections in an order a device takes them in: class maps,
/// then policy maps (one applied inside another before it), then the rest.
fn qos_first(nodes: &[Node]) -> Vec<&Node> {
    fn place<'a>(
        node: &'a Node,
        policies: &[&'a Node],
        entered: &mut Vec<&'a Node>,
        placed: &mut Vec<&'a Node>,
        depth: usize,
    ) {
        if depth > NESTED || entered.iter().any(|seen| std::ptr::eq(*seen, node)) {
            return;
        }
        entered.push(node);
        for child in child_policies(node) {
            if let Some(found) = policies
                .iter()
                .find(|policy| policy_map_name(&policy.text) == Some(child))
            {
                place(found, policies, entered, placed, depth + 1);
            }
        }
        placed.push(node);
    }
    let mut out: Vec<&Node> = nodes
        .iter()
        .filter(|node| node.text.starts_with("class-map "))
        .collect();
    let policies: Vec<&Node> = nodes
        .iter()
        .filter(|node| node.text.starts_with("policy-map "))
        .collect();
    let (mut entered, mut placed) = (Vec::new(), Vec::new());
    for policy in &policies {
        place(policy, &policies, &mut entered, &mut placed, 0);
    }
    out.extend(placed);
    out.extend(nodes.iter().filter(|node| {
        !node.text.starts_with("class-map ") && !node.text.starts_with("policy-map ")
    }));
    out
}

/// A policy map can be edited in place when its classes keep their order:
/// the device adds a new class at the end (before `class-default`), so a
/// class that is new may only follow every class that stays. Inside a class
/// the actions are patched: a new value replaces the old one.
fn policy_patchable(existing: &Node, intended: &Node) -> bool {
    let classes = |node: &Node| -> Vec<String> {
        classes_of(node)
            .filter(|name| *name != CLASS_DEFAULT)
            .map(str::to_string)
            .collect()
    };
    let (old, new) = (classes(existing), classes(intended));
    let staying = |list: &[String], other: &[String]| -> Vec<String> {
        list.iter()
            .filter(|name| other.contains(name))
            .cloned()
            .collect()
    };
    if staying(&old, &new) != staying(&new, &old) {
        return false;
    }
    let last_kept = new.iter().rposition(|name| old.contains(name));
    let first_added = new.iter().position(|name| !old.contains(name));
    !matches!((last_kept, first_added), (Some(kept), Some(added)) if added < kept)
}

/// What a policy's `priority` and `bandwidth` may reserve together, in
/// percent: they "cannot exceed 99 percent of the total bandwidth available
/// on the interface" (Cisco, QoS Congestion Management Configuration Guide,
/// "Low Latency Queueing with Priority Percentage Support",
/// <https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/qos_conmgt/configuration/xe-16/qos-conmgt-xe-16-book/qos-conmgt-llq-pps.html>).
/// The simulator refuses the line that goes over, as IOS does.
const RESERVABLE_PERCENT: u64 = 99;

/// What a class of a policy map reserves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Share {
    Percent(u64),
    Kbps(u64),
}

impl Share {
    /// How much it is, in its own unit.
    fn size(self) -> u64 {
        match self {
            Share::Percent(size) | Share::Kbps(size) => size,
        }
    }
}

/// The share a `priority` or `bandwidth` line reserves: `priority percent
/// 10`, `bandwidth 2000`, with or without a burst after it. `priority`
/// without a rate polices nothing and reserves nothing; `bandwidth
/// remaining` shares out what is left and reserves nothing either.
fn share_of(line: &str) -> Option<(&str, Share)> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        [verb @ ("priority" | "bandwidth"), "percent", value, ..] => {
            Some((*verb, Share::Percent(value.parse().ok()?)))
        }
        [verb @ ("priority" | "bandwidth"), value, ..] => {
            Some((*verb, Share::Kbps(value.parse().ok()?)))
        }
        _ => None,
    }
}

/// The share a class reserves, and the line that reserves it: its priority
/// rate when it has one, else its bandwidth guarantee — as the device counts
/// a class that (wrongly) holds both.
fn reservation(class: &Node) -> Option<(&str, Share)> {
    let shares: Vec<(&str, Share, &str)> = class
        .children
        .iter()
        .filter_map(|action| {
            share_of(&action.text).map(|(verb, share)| (verb, share, action.text.as_str()))
        })
        .collect();
    shares
        .iter()
        .find(|(verb, _, _)| *verb == "priority")
        .or_else(|| shares.first())
        .map(|(_, share, line)| (*line, *share))
}

/// Whether two shares are given in the same unit. In different ones they
/// cannot be told apart by size: what a percentage comes to is a share of a
/// rate the configuration may not give.
fn same_unit(one: Share, other: Share) -> bool {
    matches!(
        (one, other),
        (Share::Percent(_), Share::Percent(_)) | (Share::Kbps(_), Share::Kbps(_))
    )
}

/// The children of a policy map in the order their edits stay within what
/// may be reserved: lines that are not classes, then the classes whose share
/// comes down, those whose share stays, the one whose share changes unit
/// where it is, those whose share goes up, and the new classes last, in their
/// order (the device adds a class at the end, so that is where they go
/// whenever they are typed). The classes that go are taken out before all of
/// these (`diff_level`), and every other share that changes unit before that
/// (`shares_off`).
///
/// In that order each class holds, after any line, no more than it did where
/// the change starts, until every one of them holds no more than it will
/// where the change ends: so what is reserved fits wherever both ends do,
/// whatever the rate, without knowing it.
fn shares_down_first<'a>(running: &[Node], intended: &'a [Node]) -> Vec<&'a Node> {
    let rank = |node: &Node| -> u8 {
        if class_of(&node.text).is_none() {
            return 0;
        }
        let Some(existing) = running.iter().find(|other| other.text == node.text) else {
            return 5;
        };
        let old = reservation(existing).map(|(_, share)| share);
        let new = reservation(node).map(|(_, share)| share);
        match (old, new) {
            (None, None) => 2,
            (Some(_), None) => 1,
            (None, Some(_)) => 4,
            (Some(old), Some(new)) if !same_unit(old, new) => 3,
            (Some(old), Some(new)) => match new.size().cmp(&old.size()) {
                std::cmp::Ordering::Less => 1,
                std::cmp::Ordering::Equal => 2,
                std::cmp::Ordering::Greater => 4,
            },
        }
    };
    let mut order: Vec<&Node> = intended.iter().collect();
    order.sort_by_key(|node| rank(node));
    order
}

/// What the classes of a policy map give their `bandwidth` in. The device
/// takes one unit for all of them: "The bandwidth units within the same
/// policy map must be identical" (Cisco, "Low Latency Queueing with Priority
/// Percentage Support"; the rate of a priority class may be in the other).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Percent,
    Kbps,
    /// `bandwidth remaining …`: a share of what the others leave.
    Remaining,
}

/// The unit of a `bandwidth` line in a class, `None` for any other line.
fn bandwidth_unit(line: &str) -> Option<Unit> {
    let mut words = line.split_whitespace();
    if words.next()? != "bandwidth" {
        return None;
    }
    match words.next()? {
        "percent" => Some(Unit::Percent),
        "remaining" => Some(Unit::Remaining),
        rate => rate.parse::<u64>().ok().map(|_| Unit::Kbps),
    }
}

/// The unit a class gives its `bandwidth` in, when it has one.
fn unit_of(class: &Node) -> Option<Unit> {
    class
        .children
        .iter()
        .find_map(|line| bandwidth_unit(&line.text))
}

/// The shares that are taken off before anything else is changed, because
/// they are given back in another unit and no order of the replacements alone
/// is one the device takes for certain:
///
/// * the device takes one unit for the `bandwidth` of a policy's classes, so
///   when that changes, the first class typed in the new one is refused while
///   another still has the old one;
/// * of two shares that cross between percent and kbit/s, which one has to
///   move first depends on the rate they are carved from. One of them may
///   stay where it is (`shares_down_first` changes it while every other class
///   holds the least it will): a priority class if there is one, so that
///   voice is not left to wait with the rest, however briefly.
///
/// The classes that go are left to `diff_level`, which takes them out before
/// any share comes in.
fn shares_off(running: &[Node], intended: &[Node], warnings: &mut Vec<String>) -> Vec<String> {
    let mut commands = Vec::new();
    for node in running {
        let Some(name) = policy_map_name(&node.text) else {
            continue;
        };
        let Some(wanted) = find_policy(intended, name) else {
            continue;
        };
        let unit = |policy: &Node| policy.children.iter().find_map(unit_of);
        let unit_changes =
            matches!((unit(node), unit(wanted)), (Some(old), Some(new)) if old != new);
        let mut off: Vec<(&Node, &str)> = Vec::new();
        // The classes that stay and give their share in another unit after.
        let mut crossing: Vec<(&Node, &str, bool)> = Vec::new();
        for class in &node.children {
            let Some(other) = wanted
                .children
                .iter()
                .find(|other| other.text == class.text)
            else {
                continue;
            };
            if unit_changes && unit_of(class).is_some() {
                off.push((class, "bandwidth"));
                continue;
            }
            if let (Some((old, now)), Some((new, then))) = (reservation(class), reservation(other))
                && !same_unit(now, then)
            {
                let served_first = [old, new].iter().all(|line| first_word(line) == "priority");
                crossing.push((class, first_word(old), served_first));
            }
        }
        if let Some(stays) = crossing
            .iter()
            .position(|(_, _, served_first)| *served_first)
            .or((!crossing.is_empty()).then_some(0))
        {
            crossing.remove(stays);
        }
        off.extend(crossing.iter().map(|(class, verb, _)| (*class, *verb)));
        if off.is_empty() {
            continue;
        }
        commands.push(node.text.clone());
        for (class, verb) in &off {
            commands.extend([class.text.clone(), format!("no {verb}"), "exit".into()]);
        }
        commands.push("exit".into());
        let classes: Vec<String> = off
            .iter()
            .map(|(class, _)| format!("`{}`", class.text))
            .collect();
        warnings.push(format!(
            "`{}` gives shares in another unit (percent or kbit/s) than it did, and the device would refuse them one at a time beside the old ones: {} without {} share for a moment, until it is given back in the new unit",
            node.text,
            match classes.as_slice() {
                [one] => format!("{one} is"),
                several => format!("{} are", several.join(", ")),
            },
            if classes.len() == 1 { "its" } else { "their" }
        ));
    }
    commands
}

/// What each class of `policy` reserves in percent, in class order (a class
/// that reserves nothing, or kbit/s, is not listed).
fn percent_shares(tree: &ConfigTree, policy: &str) -> Vec<(String, u64)> {
    find_policy(&tree.roots, policy)
        .map(|node| {
            node.children
                .iter()
                .filter_map(|class| {
                    let name = class_of(&class.text)?;
                    match reservation(class)? {
                        (_, Share::Percent(percent)) => Some((name.to_string(), percent)),
                        (_, Share::Kbps(_)) => None,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn total(shares: &[(String, u64)]) -> u64 {
    shares
        .iter()
        .fold(0, |sum, (_, percent)| sum.saturating_add(*percent))
}

/// `priority percent N` or `bandwidth percent N`: a line that can take a
/// policy over what it may reserve.
fn sets_a_percentage(line: &str) -> bool {
    matches!(share_of(line), Some((_, Share::Percent(_))))
}

/// The most a policy of this device may reserve, in percent: what is
/// documented, or what one of its policies reserves already when that is
/// more. A device that holds such a policy takes it, whatever the page says,
/// and to refuse a change to it on the page's word would leave no way to
/// change it at all.
fn reservable(start: &ConfigTree) -> u64 {
    start
        .qos_policies()
        .iter()
        .map(|policy| total(&percent_shares(start, policy)))
        .fold(RESERVABLE_PERCENT, u64::max)
}

/// What a policy reserves in percent where that is more than the device
/// takes: a clause that follows "after this line".
fn over_the_limit(now: &ConfigTree, policy: &str, limit: u64) -> Option<String> {
    let shares = percent_shares(now, policy);
    let total = total(&shares);
    (total > limit).then(|| {
        let listed: Vec<String> = shares
            .iter()
            .map(|(class, percent)| format!("{class} {percent}"))
            .collect();
        format!(
            "`policy-map {policy}` would reserve {total} percent ({}), and the device takes {limit} percent at most",
            listed.join(", ")
        )
    })
}

/// The refusal for a share line after which its policy reserves more than
/// may be reserved — with the way past, worked out from where the change
/// starts (`start`) and where all of `commands` would take it.
fn over_reserved(
    start: &ConfigTree,
    now: &ConfigTree,
    path: &[String],
    line: &str,
    commands: &[String],
) -> Option<String> {
    if !is_policy_class(path) || !sets_a_percentage(line) {
        return None;
    }
    let policy = policy_map_name(&path[0])?;
    let limit = reservable(start);
    let over = format!("after it {}", over_the_limit(now, policy, limit)?);
    let mut end = start.clone();
    end.apply(commands, Syntax::Ios);
    let before = percent_shares(start, policy);
    let after = percent_shares(&end, policy);
    let ends_at = total(&after);
    if ends_at > limit {
        let kept: Vec<String> = after
            .iter()
            .filter(|share| before.contains(share))
            .map(|(class, percent)| format!("{class} keeps {percent}"))
            .collect();
        return Some(format!(
            "{over} — and it would still reserve {ends_at} percent once every line of this change is in: give the classes shares that add up to {limit} percent at most{}",
            if kept.is_empty() {
                String::new()
            } else {
                format!(" ({})", kept.join(", "))
            }
        ));
    }
    // The change as a whole fits; its order does not, and `qos_room_first`
    // found none that does with these lines (a class is set twice, say). What
    // comes down, sent first as a change of its own, makes room for the rest.
    let lowered: Vec<String> = start
        .qos_policy(policy)
        .map(|node| {
            node.children
                .iter()
                .filter_map(|class| {
                    let name = class_of(&class.text)?;
                    let (old_line, old) = reservation(class)?;
                    let Share::Percent(old) = old else {
                        return None;
                    };
                    let header = format!("policy-map {policy}");
                    let Some(left) = end.qos_policy(policy).and_then(|node| {
                        node.children.iter().find(|other| other.text == class.text)
                    }) else {
                        return Some(format!("`{header} / no class {name}`"));
                    };
                    let verb = first_word(old_line);
                    match reservation(left) {
                        Some((line, Share::Percent(new))) if new < old => {
                            if first_word(line) == verb {
                                Some(format!("`{header} / class {name} / {line}`"))
                            } else {
                                Some(format!(
                                    "`{header} / class {name} / no {verb}` and `{line}`"
                                ))
                            }
                        }
                        Some((_, Share::Percent(_))) => None,
                        _ => Some(format!("`{header} / class {name} / no {verb}`")),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(if lowered.is_empty() {
        format!(
            "{over}; it ends at {ends_at} percent, but in this order a share goes up before another comes down: put the lines that lower a share before the ones that raise one"
        )
    } else {
        format!(
            "{over}; it ends at {ends_at} percent, but in this order a share goes up before another comes down: put the lines that lower a share before the ones that raise one, or run it as two changes, first {}, then this one",
            lowered.join(", ")
        )
    })
}

/// The classes beside the one `line` is typed in whose `bandwidth` is in the
/// other unit (percent or kbit/s) than the one `line` gives, each with its
/// line. `bandwidth remaining` is left to the device: whether it takes that
/// beside the others differs between releases.
fn in_the_other_unit(tree: &ConfigTree, path: &[String], line: &str) -> Vec<(String, String)> {
    let plain = |unit: &Unit| *unit != Unit::Remaining;
    let (true, Some(unit)) = (is_policy_class(path), bandwidth_unit(line).filter(plain)) else {
        return Vec::new();
    };
    let Some(policy) = tree.roots.iter().find(|node| node.text == path[0]) else {
        return Vec::new();
    };
    policy
        .children
        .iter()
        .filter(|class| class.text != path[1])
        .filter_map(|class| {
            let line = class.children.iter().find(|line| {
                bandwidth_unit(&line.text)
                    .filter(plain)
                    .is_some_and(|theirs| theirs != unit)
            })?;
            Some((class.text.clone(), line.text.clone()))
        })
        .collect()
}

/// Whether a policy of this configuration gives bandwidth in both units: the
/// device that holds it takes it, whatever the page says (see `reservable`).
fn holds_both_units(tree: &ConfigTree) -> bool {
    tree.roots
        .iter()
        .filter(|node| policy_map_name(&node.text).is_some())
        .any(|policy| {
            let has = |unit| {
                policy
                    .children
                    .iter()
                    .any(|class| unit_of(class) == Some(unit))
            };
            has(Unit::Percent) && has(Unit::Kbps)
        })
}

/// The refusal for a `bandwidth` in percent beside one in kbit/s in the same
/// policy, or the other way round, with the way past. Where the change gives
/// every class its share in the new unit no order of its lines helps: the
/// first one is refused while another class still has the old one, which has
/// to be taken off first.
fn mixed_units(
    start: &ConfigTree,
    now: &ConfigTree,
    path: &[String],
    line: &str,
    commands: &[String],
) -> Option<String> {
    let beside = in_the_other_unit(now, path, line);
    if beside.is_empty() || holds_both_units(start) {
        return None;
    }
    let mut end = start.clone();
    end.apply(commands, Syntax::Ios);
    let left = in_the_other_unit(&end, path, line);
    let listed: Vec<String> = beside
        .iter()
        .map(|(class, line)| format!("`{class}` has `{line}`"))
        .collect();
    let refused = format!(
        "the device takes one unit, percent or kbit/s, for the bandwidth of all the classes of a policy, and in `{}` {}",
        path[0],
        listed.join(", ")
    );
    Some(if left.is_empty() {
        let off: Vec<String> = beside
            .iter()
            .map(|(class, _)| format!("`{} / {class} / no bandwidth`", path[0]))
            .collect();
        format!(
            "{refused} until later in this change: no order of these lines works, so take the old shares off in a change of its own, first {}, then this one",
            off.join(", ")
        )
    } else {
        let kept: Vec<String> = left
            .iter()
            .map(|(class, line)| format!("`{class}` keeps `{line}`"))
            .collect();
        format!(
            "{refused} — and once every line of this change is in, {}: give all of them their bandwidth in one unit",
            kept.join(", ")
        )
    })
}

/// Hand-written lines put in an order the device takes ([`qos_room_first`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomFirst {
    /// The same lines, each once, those that make room first.
    pub commands: Vec<String>,
    /// The lines that went first, each with the sections it is in
    /// (`policy-map P / class C / bandwidth percent 20`).
    pub moved: Vec<String>,
    /// The lines that are not sent, named the same way: they are typed in a
    /// class these lines take out again, and after it is gone they would make
    /// it anew.
    pub left_out: Vec<String>,
    /// What the order they were given in would have come to.
    pub why: String,
}

/// A line somebody typed: the section the device was in before it, and the
/// one it is in after it.
struct Typed<'a> {
    from: Vec<String>,
    line: &'a str,
    then: Vec<String>,
}

impl Typed<'_> {
    fn label(&self) -> String {
        format!("{} / {}", self.then.join(" / "), self.line)
    }

    /// Type this line after others were taken away from in front of it, which
    /// may have left the device in another section.
    fn follow(&self, out: &mut Output<'_>) {
        if out.open != self.from {
            if self.line == out.grammar.exit_word {
                return out.enter(&self.then);
            }
            let opens = opens_section(self.line, out.grammar.syntax);
            let read_in = &self.then[..self.then.len().saturating_sub(usize::from(opens))];
            // A section is opened from inside its neighbours too.
            if !(opens && out.open.starts_with(read_in)) {
                out.enter(read_in);
            }
        }
        out.commands.push(self.line.to_string());
        out.open = self.then.clone();
    }
}

/// When a typed line is sent once typed lines are put in another order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// First, because all it does is make room: a share that comes down or is
    /// taken off, a rate that has to be the larger one, a class that goes.
    MakesRoom,
    /// Next, where that alone is not enough: a percentage given up for kbit/s
    /// makes room for another percentage, and takes room from the kbit/s.
    GivesUpPercent,
    /// Where it was given.
    AsGiven,
    /// Never ([`RoomFirst::left_out`]).
    LeftOut,
}

/// When each of the typed lines is sent once they are put in another order.
fn turns(start: &[Node], end: &[Node], typed: &[Typed<'_>]) -> Vec<Turn> {
    // The classes these lines take out, each with the first line that does.
    let mut taken_out: Vec<(Vec<String>, usize)> = Vec::new();
    for (at, line) in typed.iter().enumerate() {
        if let Some(class) = line.line.strip_prefix("no ").map(str::trim)
            && is_policy_map(&line.then)
            && class_of(class).is_some()
        {
            let class = vec![line.then[0].clone(), class.to_string()];
            if section(start, &class).is_some()
                && taken_out.iter().all(|(known, _)| *known != class)
            {
                taken_out.push((class, at));
            }
        }
    }
    typed
        .iter()
        .enumerate()
        .map(|(at, line)| {
            let gone = taken_out
                .iter()
                .find(|(class, _)| line.then.starts_with(class))
                .map(|(_, gone)| *gone);
            match gone {
                _ if taken_out.iter().any(|(_, gone)| *gone == at) => Turn::MakesRoom,
                Some(gone) if at < gone => Turn::LeftOut,
                // Typed after its class was taken out, it makes it anew.
                Some(_) => Turn::AsGiven,
                None if makes_room(start, end, &line.then, line.line) => Turn::MakesRoom,
                None if gives_up_a_percentage(start, end, &line.then, line.line) => {
                    Turn::GivesUpPercent
                }
                None => Turn::AsGiven,
            }
        })
        .collect()
}

/// The same change in an order the device takes, when the one the lines were
/// given in is all that is wrong with them: `None` when it is fine as it is,
/// or when no order helps (`qos_refusal` then says why).
///
/// Somebody who writes the shares of a policy down class by class, or a
/// template run again, does not know the shares the device has: a share that
/// goes up is typed before the one that makes room for it, and the device
/// refuses it although the policy as a whole fits. So the lines that make
/// room are sent first ([`Turn`]), and the others follow as they were given:
/// the same lines, none more, and none less but what is typed in a class that
/// goes, which comes to nothing.
pub fn qos_room_first(running: &str, commands: &[String]) -> Option<RoomFirst> {
    let grammar = Grammar::for_syntax(Syntax::Ios);
    let start = ConfigTree::parse(running, Syntax::Ios);
    let mut end = start.clone();
    let mut report = ApplyReport::default();
    let mut path: Vec<String> = Vec::new();
    let mut typed: Vec<Typed<'_>> = Vec::new();
    for raw in commands {
        let from = path.clone();
        end.apply_line(&mut path, raw, &grammar, &mut report);
        typed.push(Typed {
            from,
            line: raw.trim(),
            then: path.clone(),
        });
    }
    let refused = goes_over_on_the_way(&start, &end, commands, false);
    let certain = refused.is_some();
    let why = refused.or_else(|| goes_over_on_the_way(&start, &end, commands, true))?;

    let turns = turns(&start.roots, &end.roots, &typed);
    let lines = || typed.iter().zip(turns.iter().copied());
    // A percentage is given up early only where a line would be refused for
    // certain.
    let attempts: &[&[Turn]] = if certain {
        &[&[Turn::MakesRoom], &[Turn::MakesRoom, Turn::GivesUpPercent]]
    } else {
        &[&[Turn::MakesRoom]]
    };
    for &early in attempts {
        let first: Vec<&Typed<'_>> = early
            .iter()
            .flat_map(|turn| lines().filter(move |(_, its)| its == turn))
            .map(|(line, _)| line)
            .collect();
        if first.is_empty() {
            continue;
        }
        let mut out = Output {
            grammar: &grammar,
            commands: Vec::new(),
            warnings: Vec::new(),
            open: Vec::new(),
        };
        for line in &first {
            out.emit(&line.then, line.line.to_string());
        }
        out.leave_to(0);
        for (line, turn) in lines() {
            if turn != Turn::LeftOut && !early.contains(&turn) {
                line.follow(&mut out);
            }
        }
        let reordered = out.commands;

        // It has to lead to the same place, on a way without what was wrong
        // with the one given. (No line that is moved or left out changes the
        // order of the classes; what goes to a device is held to it anyway.)
        let mut reached = start.clone();
        reached.apply(&reordered, Syntax::Ios);
        let same = same_lines(&reached.roots, &end.roots)
            && reached
                .qos_policies()
                .iter()
                .all(|policy| reached.qos_classes(policy) == end.qos_classes(policy));
        if same
            && goes_over_on_the_way(&start, &end, &reordered, !certain).is_none()
            && qos_refusal(running, &reordered).is_none()
        {
            return Some(RoomFirst {
                commands: reordered,
                moved: first.iter().map(|line| line.label()).collect(),
                // The lines that lead into such a class set nothing.
                left_out: lines()
                    .filter(|(line, turn)| {
                        *turn == Turn::LeftOut && !opens_section(line.line, Syntax::Ios)
                    })
                    .map(|(line, _)| line.label())
                    .collect(),
                why,
            });
        }
    }
    None
}

/// What the first of `commands` does after which a policy asks for more than
/// there is, or perhaps more, although the change does not end there: a clause
/// that starts with "after". A percentage is refused (`qos_refusal`); this is
/// for the shares in kbit/s, which are the device's to judge, once no better
/// order was found ([`qos_room_first`]): a class that is given a share twice,
/// up and then down, has none.
pub fn qos_over_on_the_way(running: &str, commands: &[String]) -> Option<String> {
    let start = ConfigTree::parse(running, Syntax::Ios);
    let mut end = start.clone();
    end.apply(commands, Syntax::Ios);
    goes_over_on_the_way(&start, &end, commands, true)
}

/// What a policy reserves, in percent and in kbit/s: the two cannot be added
/// up without the rate they are carved from.
fn reserved(tree: &ConfigTree, policy: &str) -> (u64, u64) {
    find_policy(&tree.roots, policy)
        .into_iter()
        .flat_map(|node| node.children.iter())
        .filter_map(reservation)
        .fold((0, 0), |(percent, kbps), (_, share)| match share {
            Share::Percent(more) => (percent.saturating_add(more), kbps),
            Share::Kbps(more) => (percent, kbps.saturating_add(more)),
        })
}

/// Whether `policy` applies to what leaves a port somewhere at a rate the
/// configuration does not give: the port has neither `bandwidth` nor `speed`,
/// and no shaper stands around the policy.
fn rate_unknown(nodes: &[Node], policy: &str) -> bool {
    fn reaches<'a>(
        nodes: &'a [Node],
        at: &'a str,
        policy: &str,
        given: bool,
        seen: &mut HashSet<(&'a str, bool)>,
        depth: usize,
    ) -> bool {
        if at == policy {
            return !given;
        }
        depth < NESTED
            && seen.insert((at, given))
            && find_policy(nodes, at).is_some_and(|node| {
                node.children.iter().any(|class| {
                    inside(class).is_some_and(|child| {
                        let given = given || shaped_to(class).is_some();
                        reaches(nodes, child, policy, given, seen, depth + 1)
                    })
                })
            })
    }
    let mut seen = HashSet::new();
    nodes
        .iter()
        .filter(|node| node.text.starts_with("interface "))
        .any(|port| {
            let given = port_rate(port).is_some();
            port.children
                .iter()
                .filter_map(|line| attachment(&line.text))
                .any(|(direction, attached)| {
                    direction == "output" && reaches(nodes, attached, policy, given, &mut seen, 0)
                })
        })
}

/// What the first line does after which a policy asks for more than there is,
/// although it does not where the change ends: more percent than the device
/// takes, a second unit, more than a rate the configuration gives has room
/// for — and, with `by_total`, more than it reserves at either end, where it
/// has shares in kbit/s and applies at a rate the configuration does not give:
/// the device may refuse that line.
fn goes_over_on_the_way(
    start: &ConfigTree,
    end: &ConfigTree,
    commands: &[String],
    by_total: bool,
) -> Option<String> {
    // Most changes have nothing to do with any of it.
    if !commands.iter().any(|raw| touches_a_share(raw.trim())) {
        return None;
    }
    let limit = reservable(start);
    let both_units = holds_both_units(start);
    // Where either end does not fit by the rates the configuration gives, they
    // are not what this device goes by.
    let rates_count = start.qos_short().is_none() && end.qos_short().is_none();
    let grammar = Grammar::for_syntax(Syntax::Ios);
    let mut report = ApplyReport::default();
    let mut now = start.clone();
    let mut path: Vec<String> = Vec::new();
    for raw in commands {
        let line = raw.trim();
        now.apply_line(&mut path, raw, &grammar, &mut report);
        // It fitted before this line, so only a line about what is shared out
        // can have changed that, and one on a port only for that port. To ask
        // every port after every line took minutes for a change to all the
        // ports of a stack.
        if rates_count
            && touches_a_share(line)
            && let Some(short) = if is_port(&path) {
                section(&now.roots, &path)
                    .and_then(|port| short_on(&now.roots, port, &mut HashSet::new()))
            } else if is_policy_class(&path) {
                now.qos_short()
            } else {
                None
            }
        {
            return Some(format!("after `{line}` {short}"));
        }
        if !is_policy_class(&path) || share_of(line).is_none() {
            continue;
        }
        let policy = policy_map_name(&path[0]).unwrap_or_default();
        if total(&percent_shares(end, policy)) <= limit
            && let Some(over) = over_the_limit(&now, policy, limit)
        {
            return Some(format!("after `{line}` {over}"));
        }
        if !both_units
            && in_the_other_unit(end, &path, line).is_empty()
            && let Some((class, theirs)) = in_the_other_unit(&now, &path, line).first()
        {
            return Some(format!(
                "at `{line}` `{class}` of `{}` still has `{theirs}`, and the device takes one unit, percent or kbit/s, for the bandwidth of all the classes of a policy",
                path[0]
            ));
        }
        let (percent, kbps) = reserved(&now, policy);
        // Both ends fit, so what is no more than one of them, in either unit,
        // does too.
        let within = |(most_percent, most_kbps)| percent <= most_percent && kbps <= most_kbps;
        if by_total
            && kbps > 0
            && (!rates_count || rate_unknown(&now.roots, policy))
            && !within(reserved(start, policy))
            && !within(reserved(end, policy))
        {
            let asked = if percent > 0 {
                format!("{percent} percent and {kbps} kbit/s")
            } else {
                format!("{kbps} kbit/s")
            };
            return Some(format!(
                "after `{line}` `{}` would reserve {asked}, more than before the change or after it, and the device refuses what it has no room for",
                path[0]
            ));
        }
    }
    None
}

/// Whether a line of a port or a class can change whether what is reserved
/// there fits: it gives or takes a share, the rate one is carved from, or the
/// policy.
fn touches_a_share(line: &str) -> bool {
    let bare = line.strip_prefix("no ").unwrap_or(line).trim_start();
    matches!(
        first_word(bare),
        "bandwidth" | "speed" | "priority" | "shape" | "service-policy"
    )
}

/// The section at `path` in a configuration.
fn section<'a>(nodes: &'a [Node], path: &[String]) -> Option<&'a Node> {
    let (first, rest) = path.split_first()?;
    let node = nodes.iter().find(|node| node.text == *first)?;
    if rest.is_empty() {
        Some(node)
    } else {
        section(&node.children, rest)
    }
}

/// Whether a line typed in `path` leaves more room than there was, seen from
/// both ends of the change: it lowers a share or takes one off, or belongs to
/// a rate that has to be the larger one before the shares carved from it go
/// up. (A class that is taken out does too: `turns`.)
fn makes_room(start: &[Node], end: &[Node], path: &[String], line: &str) -> bool {
    let taken = line.strip_prefix("no ").map(str::trim);
    let bare = taken.unwrap_or(line);
    let (Some(before), Some(after)) = (section(start, path), section(end, path)) else {
        return false;
    };
    let verb = first_word(bare);
    if is_port(path) {
        return matches!(verb, "bandwidth" | "speed") && port_grows(start, end, before, after);
    }
    if !is_policy_class(path) {
        return false;
    }
    match verb {
        "priority" | "bandwidth" => {
            taken.is_some()
                || matches!(
                    (reservation(before), reservation(after)),
                    (Some((_, old)), Some((_, new))) if same_unit(old, new) && new.size() < old.size()
                )
                // A priority without a rate reserves nothing.
                || matches!((reservation(before), reservation(after)), (Some(_), None))
        }
        "shape" => shaper_grows(start, end, before, after),
        _ => false,
    }
}

/// Whether a line gives a class in kbit/s what it had in percent.
fn gives_up_a_percentage(start: &[Node], end: &[Node], path: &[String], line: &str) -> bool {
    let share = |nodes: &[Node]| {
        section(nodes, path)
            .and_then(reservation)
            .map(|(_, share)| share)
    };
    is_policy_class(path)
        && matches!(share_of(line), Some((_, Share::Kbps(_))))
        && matches!(
            (share(start), share(end)),
            (Some(Share::Percent(_)), Some(Share::Kbps(_)))
        )
}

/// Whether two configurations hold the same lines in the same sections,
/// whatever their order.
fn same_lines(one: &[Node], other: &[Node]) -> bool {
    one.len() == other.len()
        && one.iter().all(|node| {
            other
                .iter()
                .any(|twin| twin.text == node.text && same_lines(&twin.children, &node.children))
        })
}

/// The named code points of RFC 2474, 2597 and 3246, as the IOS family
/// spells them in a configuration (and the simulator, which prints them back
/// the same way).
const DSCP_NAMES: [(u8, &str); 21] = [
    (0, "default"),
    (8, "cs1"),
    (10, "af11"),
    (12, "af12"),
    (14, "af13"),
    (16, "cs2"),
    (18, "af21"),
    (20, "af22"),
    (22, "af23"),
    (24, "cs3"),
    (26, "af31"),
    (28, "af32"),
    (30, "af33"),
    (32, "cs4"),
    (34, "af41"),
    (36, "af42"),
    (38, "af43"),
    (40, "cs5"),
    (46, "ef"),
    (48, "cs6"),
    (56, "cs7"),
];

/// A marking as typed: a name in any case, or a number from 0 to 63.
fn dscp_value(text: &str) -> Option<u8> {
    if let Some((value, _)) = DSCP_NAMES
        .iter()
        .find(|(_, name)| name.eq_ignore_ascii_case(text))
    {
        return Some(*value);
    }
    let digits = !text.is_empty() && text.len() <= 2 && text.bytes().all(|b| b.is_ascii_digit());
    digits
        .then(|| text.parse::<u8>().ok())
        .flatten()
        .filter(|value| *value <= 63)
}

fn dscp_text(value: u8) -> String {
    DSCP_NAMES
        .iter()
        .find(|(code, _)| *code == value)
        .map_or_else(|| value.to_string(), |(_, name)| (*name).to_string())
}

/// A `match [ip] dscp …` statement: whether it says `ip`, and its code
/// points in ascending order. `None` for any other line, and for one the
/// device would refuse (more than eight values, a value it does not know).
fn dscp_statement(line: &str) -> Option<(bool, Vec<u8>)> {
    let mut words = line.split_whitespace();
    if words.next()? != "match" {
        return None;
    }
    let mut word = words.next()?;
    let ip = word == "ip";
    if ip {
        word = words.next()?;
    }
    if word != "dscp" {
        return None;
    }
    let mut values = words.map(dscp_value).collect::<Option<Vec<u8>>>()?;
    if values.is_empty() || values.len() > 8 {
        return None;
    }
    values.sort_unstable();
    values.dedup();
    Some((ip, values))
}

fn dscp_statement_text(ip: bool, values: &[u8]) -> String {
    let names: Vec<String> = values.iter().map(|value| dscp_text(*value)).collect();
    format!(
        "match {}dscp {}",
        if ip { "ip " } else { "" },
        names.join(" ")
    )
}

/// `set [ip] dscp V` the way the device prints it back.
fn canonical_set(line: &str) -> Option<String> {
    let mut words = line.split_whitespace();
    if words.next()? != "set" {
        return None;
    }
    let mut word = words.next()?;
    let ip = word == "ip";
    if ip {
        word = words.next()?;
    }
    if word != "dscp" {
        return None;
    }
    let value = dscp_value(words.next()?)?;
    if words.next().is_some() {
        return None;
    }
    Some(format!(
        "set {}dscp {}",
        if ip { "ip " } else { "" },
        dscp_text(value)
    ))
}

/// Why a hand-typed `match [ip] dscp …` or `set [ip] dscp V` line (or its
/// `no` form) cannot be predicted the way the device will print it: a
/// marking that is neither a number from 0 to 63 nor a name the IOS family
/// spells in its configuration (an abbreviation such as `e` is completed by
/// the device, and the prediction cannot know to what), or more markings
/// than one `match dscp` statement holds. Such a line would be sent and the
/// change rolled back by its own verification, so it is refused before
/// anything is sent. `None` for every other line, and for these when they
/// are fine; `set dscp` with more than one word after it (`set dscp cos
/// table MAP`, `set dscp tunnel V`) is left as typed.
pub fn marking_problem(line: &str) -> Option<String> {
    let line = line.trim();
    let bare = line.strip_prefix("no ").map(str::trim).unwrap_or(line);
    let mut words = bare.split_whitespace();
    let verb = words.next()?;
    if verb != "match" && verb != "set" {
        return None;
    }
    let mut word = words.next()?;
    if word == "ip" {
        word = words.next()?;
    }
    if word != "dscp" {
        return None;
    }
    let values: Vec<&str> = words.collect();
    if verb == "set" && values.len() > 1 {
        return None;
    }
    let names = DSCP_NAMES
        .iter()
        .map(|(_, name)| *name)
        .collect::<Vec<_>>()
        .join(", ");
    if values.is_empty() {
        return Some(format!(
            "it names no marking: give a number from 0 to 63 or one of {names}"
        ));
    }
    if let Some(bad) = values.iter().find(|value| dscp_value(value).is_none()) {
        return Some(format!(
            "`{bad}` is not a DSCP marking written out in full: give a number from 0 to 63 or one of {names}"
        ));
    }
    if verb == "match" && values.len() > 8 {
        return Some(format!(
            "it lists {} markings, and one `match dscp` statement takes eight at most: split them over two statements",
            values.len()
        ));
    }
    None
}

/// The device's spelling of the QoS lines of a parsed configuration.
fn canonical_qos(roots: &mut [Node]) {
    for root in roots.iter_mut() {
        if let Some(header) = class_map_header(&root.text) {
            root.text = header;
            for statement in &mut root.children {
                if let Some((ip, values)) = dscp_statement(&statement.text) {
                    statement.text = dscp_statement_text(ip, &values);
                }
            }
            // The device keeps one of two statements that say the same.
            let mut seen: Vec<String> = Vec::new();
            root.children.retain(|statement| {
                let fresh = !seen.contains(&statement.text);
                seen.push(statement.text.clone());
                fresh
            });
        } else if policy_map_name(&root.text).is_some() {
            for class in root
                .children
                .iter_mut()
                .filter(|class| class_of(&class.text).is_some())
            {
                for action in &mut class.children {
                    if let Some(text) = canonical_set(&action.text) {
                        action.text = text;
                    }
                    // Newer releases print the actions of a policer below it.
                    if first_word(&action.text) == "police" && !action.children.is_empty() {
                        let whole = action
                            .children
                            .iter()
                            .try_fold(action.text.clone(), |policer, line| {
                                wording::with_action(&policer, &line.text)
                            });
                        if let Some(whole) = whole {
                            action.text = whole;
                            action.children.clear();
                        }
                    }
                }
            }
        }
    }
}

/// A line typed in `path`, as the device prints it back.
fn spelled_in(path: &[String], line: &str) -> String {
    if path.len() == 1
        && class_map_name(&path[0]).is_some()
        && let Some((ip, values)) = dscp_statement(line)
    {
        return dscp_statement_text(ip, &values);
    }
    if is_policy_class(path)
        && let Some(text) = canonical_set(line)
    {
        return text;
    }
    line.to_string()
}

/// The `no …` lines of modular QoS that do something other than remove the
/// line they repeat. Returns whether `target` was one.
fn remove_qos(roots: &mut Vec<Node>, path: &mut Vec<String>, target: &str) -> bool {
    // `no match dscp ef` takes the value out of whichever statements list
    // it, and a statement left with none goes.
    if path.len() == 1
        && class_map_name(&path[0]).is_some()
        && let Some((ip, values)) = dscp_statement(target)
    {
        let statements = children_at(roots, path);
        for statement in statements.iter_mut() {
            if let Some((same, listed)) = dscp_statement(&statement.text)
                && same == ip
            {
                let kept: Vec<u8> = listed
                    .into_iter()
                    .filter(|value| !values.contains(value))
                    .collect();
                statement.text = if kept.is_empty() {
                    String::new()
                } else {
                    dscp_statement_text(ip, &kept)
                };
            }
        }
        statements.retain(|statement| !statement.text.is_empty());
        return true;
    }
    // A class map is removed by its name, whatever match type the line says.
    if let Some(name) = class_map_name(target) {
        let before = roots.len();
        roots.retain(|node| class_map_name(&node.text) != Some(name));
        if roots.len() != before {
            path.clear();
        }
        return true;
    }
    false
}

/// Whether `policy`, or one applied inside it, is not what it will be.
fn edited(running: &[Node], intended: &[Node], policy: &str) -> bool {
    fn within<'a>(
        running: &'a [Node],
        intended: &[Node],
        policy: &'a str,
        seen: &mut HashSet<&'a str>,
        depth: usize,
    ) -> bool {
        if depth > NESTED || !seen.insert(policy) {
            return false;
        }
        match (find_policy(running, policy), find_policy(intended, policy)) {
            (Some(now), Some(wanted)) => {
                now.children != wanted.children
                    || child_policies(now)
                        .any(|child| within(running, intended, child, seen, depth + 1))
            }
            _ => true,
        }
    }
    within(running, intended, policy, &mut HashSet::new(), 0)
}

/// What has to come off a device, in an order it accepts, before the rest of
/// a remediation can be made: what is in use cannot be removed, and an
/// interface takes one policy per direction.
///
/// 1. An attachment (`service-policy input|output P`) whose policy goes, or
///    that the intended configuration does not have, is taken off.
/// 2. A policy that goes is taken out of the classes of a parent that stays,
///    and the class of a class map that goes out of a policy that stays. So is
///    a policy that stays and is edited out of a class it leaves: edited while
///    it is still there, it would have to fit in both places.
/// 3. Policy maps that go, a parent before the policies inside it.
/// 4. Class maps that go.
///
/// A policy map "goes" when it is removed, when its classes change order (it
/// is then typed again in full), or when a class map it uses is rebuilt. A
/// class map goes when it is removed, retyped with another match type, or
/// changed other than by statements added at the end (the device takes a
/// value out of every statement that lists it, so statements are not edited
/// one by one). What is put back — the rebuilt maps, the attachments — is
/// then ordinary remediation from the configuration this leaves.
fn mqc_teardown(running: &[Node], intended: &[Node], warnings: &mut Vec<String>) -> Vec<String> {
    let mut maps_removed: Vec<&str> = Vec::new();
    let mut maps_rebuilt: Vec<&str> = Vec::new();
    for node in running {
        let Some(name) = class_map_name(&node.text) else {
            continue;
        };
        match find_class_map(intended, name) {
            None => maps_removed.push(name),
            Some(wanted)
                if wanted.text != node.text
                    || (wanted.children != node.children
                        && !is_patchable_in_place(node, wanted)) =>
            {
                maps_rebuilt.push(name)
            }
            Some(_) => {}
        }
    }
    let mut policies_down: Vec<&str> = Vec::new();
    let mut policies_rebuilt: Vec<&str> = Vec::new();
    for node in running {
        let Some(name) = policy_map_name(&node.text) else {
            continue;
        };
        match find_policy(intended, name) {
            None => policies_down.push(name),
            Some(wanted) => {
                let reordered = wanted.children != node.children && !policy_patchable(node, wanted);
                let uses_rebuilt = classes_of(node).any(|class| maps_rebuilt.contains(&class));
                if reordered || uses_rebuilt {
                    policies_down.push(name);
                    policies_rebuilt.push(name);
                }
            }
        }
    }

    let mut commands: Vec<String> = Vec::new();
    // 1.
    for node in running {
        let wanted = intended.iter().find(|other| other.text == node.text);
        let off: Vec<&Node> = node
            .children
            .iter()
            .filter(|child| {
                attachment(&child.text).is_some_and(|(_, policy)| {
                    policies_down.contains(&policy)
                        || !wanted.is_some_and(|wanted| {
                            wanted.children.iter().any(|kept| kept.text == child.text)
                        })
                })
            })
            .collect();
        if off.is_empty() {
            continue;
        }
        commands.push(node.text.clone());
        for child in &off {
            commands.push(format!("no {}", child.text));
            let Some((direction, old)) = attachment(&child.text) else {
                continue;
            };
            let next = wanted.and_then(|wanted| {
                wanted
                    .children
                    .iter()
                    .filter_map(|kept| attachment(&kept.text))
                    .find(|(dir, policy)| *dir == direction && *policy != old)
            });
            if let Some((_, next)) = next {
                warnings.push(format!(
                    "`{}` has `service-policy {direction} {old}` taken off before `service-policy {direction} {next}` goes on (the device takes one policy per direction), so for a moment no {direction} policy applies there",
                    node.text
                ));
            }
        }
        commands.push("exit".into());
    }
    // 2.
    for node in running {
        let Some(name) = policy_map_name(&node.text) else {
            continue;
        };
        if policies_down.contains(&name) {
            continue;
        }
        let wanted = find_policy(intended, name);
        let mut lines: Vec<String> = Vec::new();
        for class in &node.children {
            let Some(class_name) = class_of(&class.text) else {
                continue;
            };
            if maps_removed.contains(&class_name) {
                lines.push(format!("no {}", class.text));
                continue;
            }
            let Some(child) = inside(class) else {
                continue;
            };
            let next = wanted
                .and_then(|wanted| {
                    wanted
                        .children
                        .iter()
                        .find(|other| other.text == class.text)
                })
                .and_then(inside);
            let leaves = next != Some(child) && edited(running, intended, child);
            if !leaves && !policies_down.contains(&child) {
                continue;
            }
            lines.push(class.text.clone());
            lines.push(format!("no service-policy {child}"));
            lines.push("exit".into());
            if let (true, Some(next)) = (leaves, next) {
                warnings.push(format!(
                    "`{}` of `{}` has `service-policy {child}` taken out before `service-policy {next}` goes in, because `policy-map {child}` changes too: for a moment no policy applies inside it",
                    class.text, node.text
                ));
            }
        }
        if !lines.is_empty() {
            commands.push(node.text.clone());
            commands.extend(lines);
            commands.push("exit".into());
        }
    }
    // 3.
    let mut left = policies_down.clone();
    while !left.is_empty() {
        let unused = left.iter().position(|name| {
            !left.iter().any(|other| {
                other != name
                    && find_policy(running, other)
                        .is_some_and(|parent| child_policies(parent).any(|child| child == *name))
            })
        });
        // Policies cannot contain each other; were they to, the last one
        // goes and the device says what it thinks of that.
        let at = unused.unwrap_or(left.len() - 1);
        let name = left.remove(at);
        commands.push(format!("no policy-map {name}"));
    }
    // 4.
    for node in running {
        if let Some(name) = class_map_name(&node.text)
            && (maps_removed.contains(&name) || maps_rebuilt.contains(&name))
        {
            commands.push(format!("no {}", node.text));
        }
    }
    for name in &policies_rebuilt {
        warnings.push(format!(
            "`policy-map {name}` is removed and typed again in full (its classes change order, or a class map it uses is rebuilt): what attaches it is taken off first and put back afterwards, so for a moment it applies nowhere"
        ));
    }
    for name in &maps_rebuilt {
        warnings.push(format!(
            "`class-map {name}` is removed and typed again in full (its statements change other than by one added at the end), and with it every policy map that uses it"
        ));
    }
    commands
}

/// The rate a line of `section` gives, and the line: `bandwidth N` (kbit/s)
/// and `speed N` (Mbit/s) on an interface, `shape average R` (bit/s) in a
/// class.
fn rate_line<'a>(section: &'a Node, verb: &str) -> Option<(u64, &'a str)> {
    section.children.iter().find_map(|line| {
        let words: Vec<&str> = line.text.split_whitespace().collect();
        let rate = match (verb, words.as_slice()) {
            ("bandwidth", ["bandwidth", rate]) | ("speed", ["speed", rate]) => rate,
            ("shape", ["shape", "average", rate, ..]) => rate,
            _ => return None,
        };
        Some((rate.parse().ok()?, line.text.as_str()))
    })
}

/// What a port shares out, in kbit/s, as far as its configuration says: its
/// `bandwidth`, else its `speed`. `None` is the port's own rate, which a
/// configuration does not give (1544 kbit/s on a serial port, what the link
/// came up at on an Ethernet one).
fn port_rate(port: &Node) -> Option<u64> {
    rate_line(port, "bandwidth")
        .map(|(kbps, _)| kbps)
        .or_else(|| rate_line(port, "speed").map(|(mbps, _)| mbps.saturating_mul(1000)))
}

/// What a class's shaper gives the policy applied inside it, in kbit/s.
fn shaped_to(class: &Node) -> Option<u64> {
    rate_line(class, "shape").map(|(bps, _)| bps / 1000)
}

/// The policy applied inside a class.
fn inside(class: &Node) -> Option<&str> {
    class
        .children
        .iter()
        .find_map(|action| child_policy(&action.text))
}

/// Where a policy reserves more than there is, by the rates a configuration
/// gives.
struct Short {
    /// The share that does not fit any more, and where it is.
    line: String,
    class: String,
    policy: String,
    /// What it comes to and what is left for it, in kbit/s.
    asked: u64,
    left: u64,
    /// What it is carved from.
    of: String,
}

/// The first share of `policy` (one of `nodes`), or of a policy applied inside
/// it, that does not fit in what it is carved from, worked out as the device
/// does: each level may reserve 99 percent of its rate, a share in percent
/// being that much of the rate; a class with a shaper gives the policy inside
/// it the shape rate, one without, the same rate. A level whose rate is not
/// known (`given` is `None` and there is no shaper) is not judged. `seen` has
/// the policies that fit already, each with the rate it fits in.
fn short<'a>(
    nodes: &'a [Node],
    policy: &'a str,
    given: Option<(u64, String)>,
    seen: &mut HashSet<(&'a str, Option<u64>)>,
    depth: usize,
) -> Option<Short> {
    if !seen.insert((policy, given.as_ref().map(|(kbps, _)| *kbps))) {
        return None;
    }
    let node = find_policy(nodes, policy)?;
    let mut left = given
        .as_ref()
        .map(|(kbps, _)| kbps.saturating_mul(RESERVABLE_PERCENT) / 100);
    for class in &node.children {
        if let (Some(room), Some((kbps, of)), Some((line, share))) =
            (left, &given, reservation(class))
        {
            let asked = match share {
                Share::Kbps(asked) => asked,
                Share::Percent(percent) => kbps.saturating_mul(percent) / 100,
            };
            if asked > room {
                return Some(Short {
                    line: line.to_string(),
                    class: class.text.clone(),
                    policy: node.text.clone(),
                    asked,
                    left: room,
                    of: of.clone(),
                });
            }
            left = Some(room - asked);
        }
        if let Some(child) = inside(class)
            && depth < NESTED
        {
            let shaped = rate_line(class, "shape").map(|(bps, line)| {
                (
                    bps / 1000,
                    format!("`{} / {} / {line}`", node.text, class.text),
                )
            });
            let found = short(
                nodes,
                child,
                shaped.or_else(|| given.clone()),
                seen,
                depth + 1,
            );
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

/// The same of the policies attached to what leaves `port`, as a clause.
fn short_on<'a>(
    nodes: &'a [Node],
    port: &'a Node,
    seen: &mut HashSet<(&'a str, Option<u64>)>,
) -> Option<String> {
    let attached: Vec<&str> = port
        .children
        .iter()
        .filter_map(|line| attachment(&line.text))
        .filter(|(direction, _)| *direction == "output")
        .map(|(_, policy)| policy)
        .collect();
    // Most ports have none, and there are hundreds of them.
    if attached.is_empty() {
        return None;
    }
    let given = port_rate(port).map(|kbps| {
        let line = ["bandwidth", "speed"]
            .iter()
            .find_map(|verb| rate_line(port, verb))
            .map_or_else(String::new, |(_, line)| line.to_string());
        (kbps, format!("`{} / {line}`", port.text))
    });
    attached
        .into_iter()
        .find_map(|policy| short(nodes, policy, given.clone(), seen, 0))
        .map(|short| {
            format!(
                "`{} / {} / {}` needs {} kbit/s where {} leaves {}",
                short.policy, short.class, short.line, short.asked, short.of, short.left
            )
        })
}

/// Whether what `policy` (one of `nodes`) reserves fits in `kbps`.
fn fits(nodes: &[Node], policy: &str, kbps: u64) -> bool {
    short(
        nodes,
        policy,
        Some((kbps, String::new())),
        &mut HashSet::new(),
        0,
    )
    .is_none()
}

/// Whether a rate has to change before the shares carved from it do: when it
/// is the larger one after. Where the configuration gives both rates, that is
/// plain. Where it gives one, and the other is the port's own rate or the
/// rate above the class, the shares say it: a rate that is taken away and is
/// too small for what will be carved from it (`needed` does not fit) leaves a
/// larger one, and one that comes in and has room for what is carved from it
/// now (`held` fits) is safe to put in at once. Otherwise the change is after
/// the shares, which is safe whichever is the larger.
fn grows(
    old: Option<u64>,
    new: Option<u64>,
    held: impl Fn(u64) -> bool,
    needed: impl Fn(u64) -> bool,
) -> bool {
    match (old, new) {
        (Some(old), Some(new)) => new > old,
        (Some(old), None) => !needed(old),
        (None, Some(new)) => held(new),
        (None, None) => false,
    }
}

/// Whether the rate of a port that stays has to change before the shares of
/// the policies attached to it now do. Queueing is shared out on the way out
/// only.
fn port_grows(running: &[Node], intended: &[Node], port: &Node, wanted: &Node) -> bool {
    let policies: Vec<&str> = port
        .children
        .iter()
        .filter_map(|line| attachment(&line.text))
        .filter(|(direction, _)| *direction == "output")
        .map(|(_, policy)| policy)
        .collect();
    let all_fit =
        |nodes: &[Node], kbps: u64| policies.iter().all(|policy| fits(nodes, policy, kbps));
    !policies.is_empty()
        && grows(
            port_rate(port),
            port_rate(wanted),
            |kbps| all_fit(running, kbps),
            |kbps| all_fit(intended, kbps),
        )
}

/// Whether the shaper of a class that stays has to change before the shares
/// of the policy inside it do. Without a policy inside now, or after,
/// `class_level` has the order right by itself.
fn shaper_grows(running: &[Node], intended: &[Node], class: &Node, wanted: &Node) -> bool {
    match (inside(class), inside(wanted)) {
        (Some(held), Some(needed)) => grows(
            shaped_to(class),
            shaped_to(wanted),
            |kbps| fits(running, held, kbps),
            |kbps| fits(intended, needed, kbps),
        ),
        _ => false,
    }
}

/// What has to grow before a remediation can give a share more: the rate of a
/// port (its `bandwidth`, else its `speed`), which the policy attached there
/// shares out, and the `shape` of a class, which the policy applied inside it
/// shares out. Left in the usual order, a policy map (or a child, which goes
/// before its parent) raised its share while the rate it is carved from was
/// still the smaller one, and the device refused it. A rate that comes down
/// stays where it falls: after the shares that come down with it.
///
/// From the outside in, ports before shapers and a policy before the one
/// inside it: a shaper that is taken away leaves the rate above it, which has
/// to be the larger one by then.
fn make_room(running: &[Node], intended: &[Node], _: &mut Vec<String>) -> Vec<String> {
    let mut commands = Vec::new();
    let staying = |node: &Node| intended.iter().find(|other| other.text == node.text);
    let line_of = |section: &Node, verb: &str| {
        section
            .children
            .iter()
            .find(|line| first_word(&line.text) == verb)
            .map(|line| line.text.clone())
    };
    for port in running
        .iter()
        .filter(|node| node.text.starts_with("interface "))
    {
        // A policy that goes is off by now, and one that comes goes on after
        // the port's own lines.
        let Some(wanted) =
            staying(port).filter(|wanted| port_grows(running, intended, port, wanted))
        else {
            continue;
        };
        commands.push(port.text.clone());
        match rate_line(wanted, "bandwidth") {
            // It counts whatever the `speed` says, which goes where it falls.
            Some((_, bandwidth)) => commands.push(bandwidth.to_string()),
            // The other way round, a `speed` shows only once the `bandwidth`
            // is gone: it is the one it will be by then.
            None => {
                let (old, new) = (line_of(port, "speed"), line_of(wanted, "speed"));
                if old != new {
                    commands.push(new.unwrap_or_else(|| "no speed".into()));
                }
                if line_of(port, "bandwidth").is_some() {
                    commands.push("no bandwidth".into());
                }
            }
        }
        commands.push("exit".into());
    }
    // `qos_first` places a policy after the ones inside it.
    for policy in qos_first(running)
        .into_iter()
        .filter(|node| policy_map_name(&node.text).is_some())
        .rev()
    {
        let Some(wanted) = staying(policy) else {
            continue;
        };
        let mut lines: Vec<String> = Vec::new();
        for class in &policy.children {
            let Some(other) = wanted
                .children
                .iter()
                .find(|other| other.text == class.text)
                .filter(|other| shaper_grows(running, intended, class, other))
            else {
                continue;
            };
            let line = match (rate_line(class, "shape"), rate_line(other, "shape")) {
                (_, Some((_, new))) => new.to_string(),
                (Some((_, old)), None) => format!("no {old}"),
                (None, None) => continue,
            };
            lines.push(class.text.clone());
            // A class that is served first takes no shaper: one that gives
            // that up for a shaper does so before the shaper goes on.
            if line_of(class, "priority").is_some() && line_of(other, "priority").is_none() {
                lines.push("no priority".into());
            }
            lines.extend([line, "exit".into()]);
        }
        if !lines.is_empty() {
            commands.push(policy.text.clone());
            commands.extend(lines);
            commands.push("exit".into());
        }
    }
    commands
}

/// Where a QoS policy is attached: by `section` (an interface, the control
/// plane), for traffic leaving (`output`) or arriving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub section: String,
    pub output: bool,
    pub policy: String,
}

impl ConfigTree {
    /// Where a policy reserves more than there is, by the rates the
    /// configuration gives (a port's `bandwidth` or `speed`, a shaper), as a
    /// clause; `None` when none does, or no rate is given.
    ///
    /// Not a refusal. A device refuses such a line in words its driver knows
    /// (`I/f … requested bandwidth … Available only …`), and what it goes by
    /// is its own: how much of a rate may be reserved, and whether a port's
    /// `bandwidth` counts at all, differs between releases and platforms.
    pub fn qos_short(&self) -> Option<String> {
        let mut seen = HashSet::new();
        self.roots
            .iter()
            .filter(|node| node.text.starts_with("interface "))
            .find_map(|port| short_on(&self.roots, port, &mut seen))
    }

    /// Every `service-policy input|output NAME` of the configuration.
    pub fn qos_attached(&self) -> Vec<Attached> {
        let mut found = Vec::new();
        for node in &self.roots {
            for child in &node.children {
                if let Some((direction, policy)) = attachment(&child.text) {
                    found.push(Attached {
                        section: node.text.clone(),
                        output: direction == "output",
                        policy: policy.to_string(),
                    });
                }
            }
        }
        found
    }

    /// The attachments through which `policy` applies: its own, and those of
    /// every policy it is applied inside.
    pub fn qos_applies(&self, policy: &str) -> Vec<Attached> {
        let mut names = vec![policy.to_string()];
        let mut at = 0;
        while at < names.len() && names.len() <= 16 {
            let name = names[at].clone();
            for node in &self.roots {
                if let Some(parent) = policy_map_name(&node.text)
                    && child_policies(node).any(|child| child == name)
                    && !names.iter().any(|known| known == parent)
                {
                    names.push(parent.to_string());
                }
            }
            at += 1;
        }
        self.qos_attached()
            .into_iter()
            .filter(|attached| names.contains(&attached.policy))
            .collect()
    }

    /// The names of the policy maps of the configuration, in order.
    pub fn qos_policies(&self) -> Vec<String> {
        self.roots
            .iter()
            .filter_map(|node| policy_map_name(&node.text).map(str::to_string))
            .collect()
    }

    /// A policy map's section, to tell whether two configurations differ in it.
    pub fn qos_policy(&self, name: &str) -> Option<&Node> {
        find_policy(&self.roots, name)
    }

    /// A class map's section, to tell whether two configurations differ in it.
    pub fn qos_class_map(&self, name: &str) -> Option<&Node> {
        find_class_map(&self.roots, name)
    }

    /// The classes of `policy`, in order, each with the policy applied
    /// inside it; `None` when the configuration has no such policy map.
    pub fn qos_classes(&self, policy: &str) -> Option<Vec<(String, Option<String>)>> {
        let node = find_policy(&self.roots, policy)?;
        Some(
            node.children
                .iter()
                .filter_map(|class| {
                    let name = class_of(&class.text)?;
                    let child = class
                        .children
                        .iter()
                        .find_map(|action| child_policy(&action.text));
                    Some((name.to_string(), child.map(str::to_string)))
                })
                .collect(),
        )
    }
}

/// A line the device would refuse for a QoS reason: removing a class map or
/// policy map that is in use, naming one that does not exist yet, attaching
/// a second policy in one direction, a share after which its policy reserves
/// more than 99 percent, or a class's bandwidth in another unit than the
/// others'.
///
/// Not all of those refusals are worded so that the IOS device type's error
/// patterns see them: the simulator's of the first and the third are not, and
/// how every release words the others is not known. Sent, such a change would
/// be half taken and perhaps only caught by its verification. So each is
/// refused before anything is sent, with the way past it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QosRefusal {
    /// Index into the commands of the line the device would refuse.
    pub index: usize,
    pub message: String,
}

/// The first line of `commands` that the device would refuse on `running`,
/// for one of those reasons, followed through the lines before it (IOS
/// syntax).
pub fn qos_refusal(running: &str, commands: &[String]) -> Option<QosRefusal> {
    let grammar = Grammar::for_syntax(Syntax::Ios);
    let start = ConfigTree::parse(running, Syntax::Ios);
    let mut tree = start.clone();
    let mut path: Vec<String> = Vec::new();
    let mut report = ApplyReport::default();
    for (index, raw) in commands.iter().enumerate() {
        let line = raw.trim();
        if let Some(message) = refusal_of(&tree, &path, line) {
            return Some(QosRefusal { index, message });
        }
        tree.apply_line(&mut path, raw, &grammar, &mut report);
        if let Some(message) = mixed_units(&start, &tree, &path, line, commands)
            .or_else(|| over_reserved(&start, &tree, &path, line, commands))
        {
            return Some(QosRefusal { index, message });
        }
    }
    None
}

fn refusal_of(tree: &ConfigTree, path: &[String], line: &str) -> Option<String> {
    if let Some(target) = line.strip_prefix("no ") {
        let target = target.trim();
        if let Some(name) = policy_map_name(target) {
            let user = tree
                .qos_applies(name)
                .into_iter()
                .find(|attached| attached.policy == name);
            if let Some(user) = user {
                return Some(format!(
                    "`policy-map {name}` is attached to `{}` ({}), and the device refuses to remove a policy map that is in use: take it off there first (`no service-policy {} {name}`)",
                    user.section,
                    if user.output { "output" } else { "input" },
                    if user.output { "output" } else { "input" },
                ));
            }
            let parent = tree.roots.iter().find_map(|node| {
                let parent = policy_map_name(&node.text)?;
                child_policies(node)
                    .any(|child| child == name)
                    .then_some(parent)
            });
            return parent.map(|parent| format!(
                "`policy-map {name}` is applied inside `policy-map {parent}`, and the device refuses to remove a policy map that is in use: take `service-policy {name}` out of that policy first"
            ));
        }
        if let Some(name) = class_map_name(target) {
            let user = tree.roots.iter().find_map(|node| {
                let policy = policy_map_name(&node.text)?;
                classes_of(node)
                    .any(|class| class == name)
                    .then_some(policy)
            });
            return user.map(|policy| format!(
                "`class-map {name}` is used by `policy-map {policy}`, and the device refuses to remove a class map that is in use: take `class {name}` out of that policy (or remove the policy) first"
            ));
        }
        return None;
    }
    if path.len() == 1
        && let Some((direction, name)) = attachment(line)
    {
        if find_policy(&tree.roots, name).is_none() {
            return Some(format!(
                "`policy-map {name}` does not exist at this point: define it before the line that attaches it"
            ));
        }
        let section = tree.roots.iter().find(|node| node.text == path[0])?;
        let other = section
            .children
            .iter()
            .filter_map(|child| attachment(&child.text))
            .find(|(dir, other)| *dir == direction && *other != name);
        return other.map(|(_, other)| format!(
            "`{}` already has `service-policy {direction} {other}`, and the device refuses a second policy in the same direction: take that one off first (`no service-policy {direction} {other}`)",
            path[0]
        ));
    }
    if is_policy_class(path)
        && let Some(child) = child_policy(line)
        && find_policy(&tree.roots, child).is_none()
    {
        return Some(format!(
            "`policy-map {child}` does not exist at this point: define it before the class that applies it"
        ));
    }
    if path
        .first()
        .is_some_and(|open| policy_map_name(open).is_some())
        && let Some(class) = class_of(line)
        && class != CLASS_DEFAULT
        && find_class_map(&tree.roots, class).is_none()
    {
        return Some(format!(
            "`class-map {class}` does not exist at this point: define it before the policy that names it"
        ));
    }
    None
}

/// One line of a unified diff, for display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    /// `" "`, `"+"` or `"-"`.
    pub tag: String,
    pub text: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextDiff {
    pub lines: Vec<DiffLine>,
    pub added: usize,
    pub removed: usize,
}

/// A line diff of two texts with `context` unchanged lines around each change
/// (`None` keeps everything).
pub fn text_diff(old: &str, new: &str, context: Option<usize>) -> TextDiff {
    use similar::ChangeTag;

    let diff = similar::TextDiff::from_lines(old, new);
    let mut all: Vec<DiffLine> = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for change in diff.iter_all_changes() {
        let tag = match change.tag() {
            ChangeTag::Equal => " ",
            ChangeTag::Insert => {
                added += 1;
                "+"
            }
            ChangeTag::Delete => {
                removed += 1;
                "-"
            }
        };
        all.push(DiffLine {
            tag: tag.to_string(),
            text: change.value().trim_end_matches(['\n', '\r']).to_string(),
            old_line: change.old_index().map(|index| index + 1),
            new_line: change.new_index().map(|index| index + 1),
        });
    }
    let lines = match context {
        None => all,
        Some(radius) => {
            let changed: Vec<usize> = all
                .iter()
                .enumerate()
                .filter(|(_, line)| line.tag != " ")
                .map(|(index, _)| index)
                .collect();
            let keep = |index: usize| changed.iter().any(|at| index.abs_diff(*at) <= radius);
            let mut kept = Vec::new();
            let mut gap = false;
            for (index, line) in all.into_iter().enumerate() {
                if keep(index) {
                    if gap && !kept.is_empty() {
                        kept.push(DiffLine {
                            tag: "@".into(),
                            text: "…".into(),
                            old_line: None,
                            new_line: None,
                        });
                    }
                    gap = false;
                    kept.push(line);
                } else {
                    gap = true;
                }
            }
            kept
        }
    };
    TextDiff {
        lines,
        added,
        removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const RUNNING: &str = "\
Building configuration...

Current configuration : 2048 bytes
!
version 15.2
hostname SW1
!
enable secret 5 $1$old$hash
username admin privilege 15 secret 5 $1$a$b
username olduser privilege 1 secret 5 $1$c$d
!
vlan 10
 name Staff
!
vlan 20
 name Guests
!
interface GigabitEthernet0/1
 description to-core
 switchport trunk allowed vlan 10,20
 switchport mode trunk
!
interface GigabitEthernet0/2
 description printer
 switchport access vlan 10
 switchport mode access
 spanning-tree portfast
!
interface Vlan10
 ip address 10.0.10.2 255.255.255.0
 no shutdown
!
interface Loopback9
 ip address 9.9.9.9 255.255.255.255
!
ip route 0.0.0.0 0.0.0.0 10.0.10.1
!
line vty 0 4
 exec-timeout 5 0
 transport input telnet ssh
!
end
";

    fn fix(intended: &str) -> Vec<String> {
        let result = remediate(RUNNING, intended, Syntax::Ios);
        assert!(result.supported);
        result.commands
    }

    #[test]
    fn identical_configs_need_nothing() {
        let result = remediate(RUNNING, RUNNING, Syntax::Ios);
        assert_eq!(
            result,
            Remediation {
                commands: vec![],
                warnings: vec![],
                supported: true
            }
        );
    }

    #[test]
    fn parses_blocks_and_ignores_display_noise() {
        let tree = ConfigTree::parse(RUNNING, Syntax::Ios);
        assert_eq!(tree.roots[0].text, "version 15.2");
        let port = tree.find(&["interface GigabitEthernet0/2"]).unwrap();
        assert_eq!(port.children.len(), 4);
        assert!(tree.find(&["interface Vlan10", "no shutdown"]).is_some());
        assert!(
            tree.roots
                .iter()
                .all(|node| node.text != "end" && !node.text.starts_with('!'))
        );
        assert_eq!(
            ConfigTree::parse(&tree.render(), Syntax::Ios),
            tree,
            "render/parse round-trips"
        );
    }

    #[test]
    fn adds_a_vlan_and_extends_the_trunk_without_restating_it() {
        let intended = RUNNING
            .replace(
                "vlan 20\n name Guests\n",
                "vlan 20\n name Guests\n!\nvlan 30\n name Voice\n",
            )
            .replace("allowed vlan 10,20", "allowed vlan 10,20,30");
        assert_eq!(
            fix(&intended),
            vec![
                "vlan 30",
                "name Voice",
                "exit",
                "interface GigabitEthernet0/1",
                "switchport trunk allowed vlan add 30",
                "exit",
            ]
        );
    }

    /// Devices print the VLANs that have no name on one line. As one setting,
    /// `vlan 10,20` and `vlan 10,20,30` were two different lines: a VLAN more
    /// was `vlan 10,20,30`, then `no vlan 10,20`.
    #[test]
    fn a_line_of_several_vlans_is_a_section_for_each_so_one_more_removes_none() {
        let between = |running: &str, intended: &str| {
            let commands = remediate(running, intended, Syntax::Ios).commands;
            let after = apply_to(
                running,
                &commands.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            assert_eq!(
                canonical(&after, Syntax::Ios),
                canonical(intended, Syntax::Ios)
            );
            commands
        };
        assert_eq!(
            between("vlan 10,20\n", "vlan 10,20,30\n"),
            ["vlan 30", "exit"]
        );
        assert_eq!(
            between("vlan 10,20,30-32\n", "vlan 10,30-32\n"),
            ["no vlan 20"]
        );
        // The way NX-OS and EOS print them: all on one line, and the ones with
        // a name again by themselves.
        assert_eq!(
            between(
                "vlan 1,10,20\nvlan 10\n  name Staff\n",
                "vlan 1,10,20-21\nvlan 10\n  name Staff\nvlan 21\n  name Voice\n"
            ),
            ["vlan 21", "name Voice", "exit"]
        );
        assert_eq!(
            ConfigTree::parse("vlan 1,10,20\nvlan 10\n  name Staff\n", Syntax::Ios).render(),
            "vlan 1\nvlan 10\n name Staff\nvlan 20\n"
        );
        // Anything else that starts like one is left as it is.
        for line in [
            "vlan 10",
            "vlan internal allocation policy ascending",
            "vlan 10,x",
        ] {
            assert_eq!(
                ConfigTree::parse(line, Syntax::Ios).render(),
                format!("{line}\n")
            );
        }
    }

    /// `vlan 10,30` typed where VLAN 10 is there already makes one VLAN, and
    /// undoing it takes that one away again and leaves VLAN 10 alone.
    #[test]
    fn several_vlans_typed_on_one_line_are_undone_without_the_ones_that_were_there() {
        let running = "vlan 10\n name Staff\ninterface Gi0/1\n shutdown\n";
        let after = apply_to(
            running,
            &[
                "vlan 10,30-31",
                "state suspend",
                "interface Gi0/1",
                "no shutdown",
            ],
        );
        assert_eq!(
            after,
            "vlan 10\n name Staff\n state suspend\ninterface Gi0/1\nvlan 30\n state suspend\nvlan 31\n state suspend\n"
        );
        let made = apply_to(running, &["vlan 10,30", "exit", "ntp server 10.0.0.9"]);
        assert_eq!(
            remediate(&made, running, Syntax::Ios).commands,
            ["no vlan 30", "no ntp server 10.0.0.9"]
        );
        assert_eq!(
            apply_to(&made, &["no vlan 30,40"]),
            "vlan 10\n name Staff\ninterface Gi0/1\n shutdown\nntp server 10.0.0.9\n"
        );
    }

    /// Every VLAN is active, and no device says so. Typed, the line was one
    /// that the device did not have afterwards.
    #[test]
    fn a_vlan_made_active_again_is_one_that_is_no_longer_suspended() {
        let (suspended, active) = ("vlan 20\n state suspend\n", "vlan 20\n name Voice\n");
        assert_eq!(
            apply_to(suspended, &["vlan 20", "name Voice", "state active"]),
            active
        );
        assert_eq!(
            remediate(suspended, active, Syntax::Ios).commands,
            ["vlan 20", "name Voice", "state active", "exit"]
        );
        assert!(remediate(active, "vlan 20\n name Voice\n state active\n", Syntax::Ios).is_empty());
    }

    /// `name VLAN0020` typed in VLAN 20 takes the name away, and is printed by
    /// no switch. `VLAN20` is a name like any other.
    #[test]
    fn the_name_a_vlan_has_anyway_is_no_name() {
        let (named, bare) = ("vlan 20\n name Voice\n", "vlan 20\n");
        assert_eq!(apply_to(named, &["vlan 20", "name VLAN0020"]), bare);
        assert_eq!(apply_to("", &["vlan 2001", "name VLAN2001"]), "vlan 2001\n");
        assert!(remediate(bare, "vlan 20\n name VLAN0020\n", Syntax::Ios).is_empty());
        for name in ["VLAN20", "VLAN0021", "VLan0020"] {
            let own = format!("vlan 20\n name {name}\n");
            assert_eq!(apply_to(named, &["vlan 20", &format!("name {name}")]), own);
            assert_eq!(
                remediate(bare, &own, Syntax::Ios).commands,
                ["vlan 20", &format!("name {name}"), "exit"]
            );
        }
    }

    /// No two VLANs of a switch have one name, so it is free before it is given
    /// to another: also where two change names, and where the first one goes.
    #[test]
    fn a_name_is_taken_from_one_vlan_before_another_gets_it() {
        let (one, other) = (
            "vlan 30\n name printers\nvlan 40\n name cameras\n",
            "vlan 30\n name cameras\nvlan 40\n name printers\n",
        );
        for (from, to, sent) in [
            (
                one,
                other,
                &[
                    "vlan 30",
                    "no name",
                    "exit",
                    "vlan 40",
                    "no name",
                    "exit",
                    "vlan 30",
                    "name cameras",
                    "exit",
                    "vlan 40",
                    "name printers",
                    "exit",
                ][..],
            ),
            (
                "vlan 30\n name old\nvlan 40\n name printers\n",
                "vlan 30\n name printers\n",
                &[
                    "vlan 40",
                    "no name",
                    "exit",
                    "vlan 30",
                    "name printers",
                    "exit",
                    "no vlan 40",
                ],
            ),
            // The name stays where it is: nothing is given up.
            (one, "vlan 30\n name printers\n", &["no vlan 40"]),
            // Nor where two had it already, as a test device may.
            (
                "vlan 20\n name voice\nvlan 30\n name voice\n",
                "vlan 20\n name voice\n",
                &["no vlan 30"],
            ),
        ] {
            let commands = remediate(from, to, Syntax::Ios).commands;
            assert_eq!(commands, sent);
            let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
            assert_eq!(apply_to(from, &commands), to);
        }
    }

    /// A switch nobody has set is a VTP server, and prints no mode: `vtp mode
    /// server` was a line that it did not have afterwards.
    #[test]
    fn a_switch_made_a_vtp_server_again_prints_no_mode() {
        let (transparent, server) = ("vtp mode transparent\nhostname A\n", "hostname A\n");
        assert_eq!(apply_to(transparent, &["vtp mode server"]), server);
        assert_eq!(
            apply_to(
                transparent,
                &["vlan 20", "vtp mode server", "ntp server 10.0.0.9"]
            ),
            "hostname A\nvlan 20\nntp server 10.0.0.9\n"
        );
        assert!(remediate(server, "vtp mode server\nhostname A\n", Syntax::Ios).is_empty());
        assert_eq!(
            remediate(server, transparent, Syntax::Ios).commands,
            ["vtp mode transparent"]
        );
    }

    #[test]
    fn trunk_vlan_removal_uses_remove_and_handles_ranges_and_add_lines() {
        let running = "interface Gi1\n switchport trunk allowed vlan 10,20,30-35\n switchport trunk allowed vlan add 100,200\n";
        let intended = "interface Gi1\n switchport trunk allowed vlan 10,30-33,100,300\n";
        assert_eq!(
            remediate(running, intended, Syntax::Ios).commands,
            vec![
                "interface Gi1",
                "switchport trunk allowed vlan add 300",
                "switchport trunk allowed vlan remove 20,34-35,200",
                "exit",
            ]
        );
        // From "all VLANs" to a list there is nothing to patch: state the list.
        let open = "interface Gi1\n switchport mode trunk\n";
        let restricted =
            "interface Gi1\n switchport mode trunk\n switchport trunk allowed vlan 10,20\n";
        assert_eq!(
            remediate(open, restricted, Syntax::Ios).commands,
            vec![
                "interface Gi1",
                "switchport trunk allowed vlan 10,20",
                "exit"
            ]
        );
        assert_eq!(
            remediate(restricted, open, Syntax::Ios).commands,
            vec!["interface Gi1", "no switchport trunk allowed vlan", "exit"]
        );
    }

    #[test]
    fn replace_style_commands_are_not_negated_first() {
        let intended = RUNNING
            .replace(
                "ip address 10.0.10.2 255.255.255.0",
                "ip address 10.0.10.3 255.255.255.0",
            )
            .replace("description printer", "description scanner")
            .replace("switchport access vlan 10", "switchport access vlan 20")
            .replace("hostname SW1", "hostname SW1-NEW")
            .replace("enable secret 5 $1$old$hash", "enable secret 5 $1$new$hash");
        assert_eq!(
            fix(&intended),
            vec![
                "hostname SW1-NEW",
                "enable secret 5 $1$new$hash",
                "interface GigabitEthernet0/2",
                "description scanner",
                "switchport access vlan 20",
                "exit",
                "interface Vlan10",
                "ip address 10.0.10.3 255.255.255.0",
                "exit",
            ]
        );
    }

    #[test]
    fn removals_use_the_right_negation_for_each_line() {
        let intended = RUNNING
            .replace("username olduser privilege 1 secret 5 $1$c$d\n", "")
            .replace(" description printer\n", "")
            .replace(" spanning-tree portfast\n", "")
            .replace(" no shutdown\n", "")
            .replace(
                "interface Loopback9\n ip address 9.9.9.9 255.255.255.255\n",
                "",
            )
            .replace("ip route 0.0.0.0 0.0.0.0 10.0.10.1\n", "")
            .replace("vlan 20\n name Guests\n", "");
        assert_eq!(
            fix(&intended),
            vec![
                "interface GigabitEthernet0/2",
                "no description",
                "no spanning-tree portfast",
                "exit",
                "interface Vlan10",
                "shutdown",
                "exit",
                "no username olduser",
                "no vlan 20",
                "no interface Loopback9",
                "no ip route 0.0.0.0 0.0.0.0 10.0.10.1",
            ]
        );
    }

    #[test]
    fn physical_interfaces_are_defaulted_and_unremovable_lines_warn() {
        let intended = RUNNING
            .replace("interface GigabitEthernet0/2\n description printer\n switchport access vlan 10\n switchport mode access\n spanning-tree portfast\n", "")
            .replace("line vty 0 4\n exec-timeout 5 0\n transport input telnet ssh\n", "")
            .replace("hostname SW1\n", "");
        let result = remediate(RUNNING, &intended, Syntax::Ios);
        assert_eq!(
            result.commands,
            vec!["default interface GigabitEthernet0/2"]
        );
        assert_eq!(result.warnings.len(), 2);
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("hostname SW1"))
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("line vty 0 4"))
        );
    }

    #[test]
    fn replacements_are_made_before_the_old_entry_is_removed() {
        let running = "interface Vlan10\n ip address dhcp\n ip access-group OLD in\n ip access-group EGRESS out\nip route 0.0.0.0 0.0.0.0 10.0.0.1\nlogging host 10.0.0.5\n";
        let intended = "interface Vlan10\n ip address 10.0.10.2 255.255.255.0\n ip access-group NEW in\n ip access-group EGRESS out\nip route 0.0.0.0 0.0.0.0 10.0.0.254\nlogging host 10.0.0.6\n";
        assert_eq!(
            remediate(running, intended, Syntax::Ios).commands,
            vec![
                "interface Vlan10",
                "ip address 10.0.10.2 255.255.255.0",
                "ip access-group NEW in",
                "exit",
                "ip route 0.0.0.0 0.0.0.0 10.0.0.254",
                "logging host 10.0.0.6",
                "no ip route 0.0.0.0 0.0.0.0 10.0.0.1",
                "no logging host 10.0.0.5",
            ]
        );
    }

    #[test]
    fn nested_sections_enter_and_exit_correctly() {
        let running = "router bgp 65001\n neighbor 10.0.0.2 remote-as 65002\n address-family ipv4\n  network 10.1.0.0 mask 255.255.0.0\n";
        let intended = "router bgp 65001\n neighbor 10.0.0.2 remote-as 65002\n neighbor 10.0.0.3 remote-as 65003\n address-family ipv4\n  network 10.1.0.0 mask 255.255.0.0\n  network 10.2.0.0 mask 255.255.0.0\n  neighbor 10.0.0.3 activate\nntp server 10.0.0.9\n";
        assert_eq!(
            remediate(running, intended, Syntax::Ios).commands,
            vec![
                "router bgp 65001",
                "neighbor 10.0.0.3 remote-as 65003",
                "address-family ipv4",
                "network 10.2.0.0 mask 255.255.0.0",
                "neighbor 10.0.0.3 activate",
                "exit",
                "exit",
                "ntp server 10.0.0.9",
            ]
        );
    }

    #[test]
    fn access_lists_append_in_place_or_are_rebuilt() {
        let running = "ip access-list extended WEB\n permit tcp any any eq 80\n deny ip any any\n";
        let appended = "ip access-list extended WEB\n permit tcp any any eq 80\n deny ip any any\n permit icmp any any\n";
        assert_eq!(
            remediate(running, appended, Syntax::Ios).commands,
            vec!["ip access-list extended WEB", "permit icmp any any", "exit"]
        );

        let reordered = "ip access-list extended WEB\n permit tcp any any eq 443\n permit tcp any any eq 80\n deny ip any any\n";
        let result = remediate(running, reordered, Syntax::Ios);
        assert_eq!(
            result.commands,
            vec![
                "no ip access-list extended WEB",
                "ip access-list extended WEB",
                "permit tcp any any eq 443",
                "permit tcp any any eq 80",
                "deny ip any any",
                "exit",
            ]
        );
        assert!(result.warnings[0].contains("order-sensitive"));

        let numbered_old =
            "ip access-list extended WEB\n 10 permit tcp any any eq 80\n 20 deny ip any any\n";
        let numbered_new = "ip access-list extended WEB\n 10 permit tcp any any eq 80\n 15 permit tcp any any eq 443\n";
        assert_eq!(
            remediate(numbered_old, numbered_new, Syntax::Ios).commands,
            vec![
                "ip access-list extended WEB",
                "15 permit tcp any any eq 443",
                "no 20",
                "exit"
            ]
        );
    }

    #[test]
    fn banners_are_single_values() {
        let running = "hostname R1\nbanner motd ^C\nAuthorised users only\nSecond line\n^C\nntp server 1.1.1.1\n";
        let tree = ConfigTree::parse(running, Syntax::Ios);
        assert_eq!(tree.roots.len(), 3);
        assert_eq!(
            tree.roots[1].text,
            "banner motd ^C\nAuthorised users only\nSecond line\n^C"
        );

        let changed = running.replace("Authorised users only", "Keep out");
        assert_eq!(
            remediate(running, &changed, Syntax::Ios).commands,
            vec!["banner motd ^C\nKeep out\nSecond line\n^C"]
        );
        let removed = "hostname R1\nntp server 1.1.1.1\n";
        assert_eq!(
            remediate(running, removed, Syntax::Ios).commands,
            vec!["no banner motd"]
        );
        let inline = ConfigTree::parse("banner login #Welcome#\nhostname X\n", Syntax::Ios);
        assert_eq!(inline.roots.len(), 2);
    }

    #[test]
    fn rollback_is_remediation_in_reverse() {
        let intended = RUNNING
            .replace(
                "vlan 20\n name Guests\n",
                "vlan 20\n name Guests\n!\nvlan 30\n name Voice\n",
            )
            .replace("allowed vlan 10,20", "allowed vlan 10,20,30")
            .replace("description printer", "description scanner");
        assert_eq!(
            remediate(&intended, RUNNING, Syntax::Ios).commands,
            vec![
                "interface GigabitEthernet0/1",
                "switchport trunk allowed vlan remove 30",
                "exit",
                "interface GigabitEthernet0/2",
                "description printer",
                "exit",
                "no vlan 30",
            ]
        );
    }

    #[test]
    fn vrp_uses_undo_and_quit() {
        let running = "#\nsysname SW-A\n#\nvlan batch 10 20\n#\ninterface GigabitEthernet0/0/1\n description old\n port link-type access\n port default vlan 10\n#\ninterface LoopBack0\n ip address 1.1.1.1 255.255.255.255\n#\nreturn\n";
        let intended = "#\nsysname SW-A\n#\nvlan batch 10 20\n#\ninterface GigabitEthernet0/0/1\n description new\n port link-type access\n port default vlan 20\n stp edged-port enable\n#\nreturn\n";
        assert_eq!(
            remediate(running, intended, Syntax::Vrp).commands,
            vec![
                "interface GigabitEthernet0/0/1",
                "description new",
                "port default vlan 20",
                "stp edged-port enable",
                "quit",
                "undo interface LoopBack0",
            ]
        );
    }

    #[test]
    fn set_style_configs_delete_then_set() {
        let running = "set system host-name old\nset system name-server 8.8.8.8\nset vlans staff vlan-id 10\n";
        let intended = "set system host-name new\nset system name-server 8.8.8.8\nset vlans staff vlan-id 10\nset vlans voice vlan-id 30\n";
        assert_eq!(
            remediate(running, intended, Syntax::Set).commands,
            vec![
                "delete system host-name old",
                "set system host-name new",
                "set vlans voice vlan-id 30"
            ]
        );
    }

    #[test]
    fn routeros_adds_and_finds_entries_to_remove() {
        let running = "/interface vlan add interface=bridge1 name=vlan20 vlan-id=20\n/ip address add address=10.0.20.1/24 interface=vlan20 comment=\"guest net\"\n/ip dns set servers=1.1.1.1\n";
        let intended = "/interface vlan add interface=bridge1 name=vlan20 vlan-id=20\n/interface vlan add interface=bridge1 name=vlan30 vlan-id=30\n/ip dns set servers=9.9.9.9\n";
        let result = remediate(running, intended, Syntax::Routeros);
        assert_eq!(
            result.commands,
            vec![
                "/interface vlan add interface=bridge1 name=vlan30 vlan-id=30",
                "/ip dns set servers=9.9.9.9",
                "/ip address remove [find address=10.0.20.1/24 interface=vlan20]",
            ]
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("cannot be undone"))
        );
    }

    #[test]
    fn unknown_grammar_is_reported_not_guessed() {
        let result = remediate("a", "b", Syntax::Flat);
        assert!(!result.supported && result.commands.is_empty() && !result.warnings.is_empty());
    }

    /// Every line of a configuration with the section it sits in, sorted:
    /// "the same configuration", whatever order the device prints it in.
    fn canonical(text: &str, syntax: Syntax) -> Vec<String> {
        fn walk(nodes: &[Node], prefix: &str, out: &mut Vec<String>) {
            for node in nodes {
                let path = if prefix.is_empty() {
                    node.text.clone()
                } else {
                    format!("{prefix} / {}", node.text)
                };
                out.push(path.clone());
                walk(&node.children, &path, out);
            }
        }
        let mut lines = Vec::new();
        walk(&ConfigTree::parse(text, syntax).roots, "", &mut lines);
        lines.sort();
        lines
    }

    fn apply_to(running: &str, commands: &[&str]) -> String {
        let mut tree = ConfigTree::parse(running, Syntax::Ios);
        let commands: Vec<String> = commands.iter().map(|line| line.to_string()).collect();
        let report = tree.apply(&commands, Syntax::Ios);
        assert!(
            report.supported && report.unmodelled.is_empty(),
            "{report:?}"
        );
        tree.render()
    }

    #[test]
    fn applying_a_remediation_reaches_the_intended_configuration() {
        let variants = [
            // add a VLAN and extend a trunk
            RUNNING
                .replace(
                    "vlan 20\n name Guests\n",
                    "vlan 20\n name Guests\n!\nvlan 30\n name Voice\n",
                )
                .replace("allowed vlan 10,20", "allowed vlan 10,20,30"),
            // change values held in a "slot"
            RUNNING
                .replace("description printer", "description scanner")
                .replace("switchport access vlan 10", "switchport access vlan 20")
                .replace(
                    "ip address 10.0.10.2 255.255.255.0",
                    "ip address 10.0.10.3 255.255.255.0",
                ),
            // remove things of several shapes
            RUNNING
                .replace("username olduser privilege 1 secret 5 $1$c$d\n", "")
                .replace(" spanning-tree portfast\n", "")
                .replace("ip route 0.0.0.0 0.0.0.0 10.0.10.1\n", "")
                .replace("vlan 20\n name Guests\n", "")
                .replace(
                    "interface Loopback9\n ip address 9.9.9.9 255.255.255.255\n",
                    "",
                ),
            // nested sections
            format!("{RUNNING}router ospf 1\n network 10.0.10.0 0.0.0.255 area 0\n"),
        ];
        for intended in variants {
            let commands = remediate(RUNNING, &intended, Syntax::Ios).commands;
            let predicted = apply_to(
                RUNNING,
                &commands.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            assert_eq!(
                canonical(&predicted, Syntax::Ios),
                canonical(&intended, Syntax::Ios),
                "commands: {commands:?}"
            );
            // And the remediation in the other direction undoes it exactly.
            let back = remediate(&predicted, RUNNING, Syntax::Ios).commands;
            let restored = apply_to(
                &predicted,
                &back.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            assert_eq!(
                canonical(&restored, Syntax::Ios),
                canonical(RUNNING, Syntax::Ios),
                "rollback commands: {back:?}"
            );
        }
    }

    #[test]
    fn sections_are_entered_and_left_the_way_a_device_does() {
        let running =
            "hostname SW1\ninterface Gi0/1\n description old\n shutdown\nvlan 10\n name Staff\n";
        let after = apply_to(
            running,
            &[
                "interface Gi0/1",
                "description new",
                "no shutdown",
                "exit",
                "ntp server 10.0.0.9",
                "vlan 10",
                "name Users",
                "end",
                "hostname SW2",
            ],
        );
        assert_eq!(
            after,
            "hostname SW2\ninterface Gi0/1\n description new\nvlan 10\n name Users\nntp server 10.0.0.9\n"
        );
        // A section header typed inside a section switches to it, as on the device.
        let switched = apply_to(
            running,
            &["interface Gi0/1", "vlan 10", "name Users", "exit"],
        );
        assert!(switched.contains("vlan 10\n name Users\n"), "{switched}");
    }

    #[test]
    fn removals_sub_commands_and_whole_sections() {
        let running = "hostname SW1\ninterface Gi0/2\n description printer\n switchport access vlan 10\nvlan 20\n name Guests\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n";
        assert_eq!(
            apply_to(
                running,
                &[
                    "interface Gi0/2",
                    "no description",
                    "exit",
                    "no vlan 20",
                    "no ip route 0.0.0.0 0.0.0.0 10.0.0.1",
                    "no username nobody",
                ]
            ),
            "hostname SW1\ninterface Gi0/2\n switchport access vlan 10\n"
        );
        // `default interface` empties the port and says so.
        let mut tree = ConfigTree::parse(running, Syntax::Ios);
        let report = tree.apply(&["default interface Gi0/2".to_string()], Syntax::Ios);
        assert_eq!(
            tree.render(),
            "hostname SW1\ninterface Gi0/2\nvlan 20\n name Guests\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n"
        );
        assert!(report.warnings[0].contains("resets the port"), "{report:?}");
        // The same one where its header says more than its name, and never
        // one whose name only begins with it.
        assert_eq!(
            apply_to(
                "interface Serial0/0/0.10 point-to-point\n ip address 10.0.0.9 255.255.255.252\ninterface Serial0/0/0.1 point-to-point\n ip address 10.0.0.1 255.255.255.252\n",
                &["default interface Serial0/0/0.1"],
            ),
            "interface Serial0/0/0.10 point-to-point\n ip address 10.0.0.9 255.255.255.252\ninterface Serial0/0/0.1 point-to-point\n"
        );
    }

    #[test]
    fn entries_go_out_of_an_access_list_where_they_stand() {
        // Taken away and typed again, the list is gone for a moment and then
        // short: whoever is let in by its last line is out.
        let running = "ip access-list extended MGMT\n permit tcp host 10.0.0.5 any eq 22\n permit tcp host 10.0.0.6 any eq 22\n remark the rest\n deny ip any any\n";
        let without = running.replace(" permit tcp host 10.0.0.6 any eq 22\n", "");
        assert_eq!(
            reaches(running, &without),
            strings(&[
                "ip access-list extended MGMT",
                "no permit tcp host 10.0.0.6 any eq 22",
                "exit"
            ])
        );
        let other_end = without.replace(" deny ip any any\n", " deny ip any any log\n");
        assert_eq!(
            reaches(running, &other_end),
            strings(&[
                "ip access-list extended MGMT",
                "deny ip any any log",
                "no permit tcp host 10.0.0.6 any eq 22",
                "no deny ip any any",
                "exit"
            ])
        );
        // An entry that belongs before one that stays has no place without
        // a number: the list is typed again.
        let between = running.replace(
            " remark the rest\n",
            " permit udp host 10.0.0.7 any eq 161\n remark the rest\n",
        );
        assert_eq!(
            remediate(running, &between, Syntax::Ios).commands[0],
            "no ip access-list extended MGMT"
        );
        // With numbers on one side only it cannot be told what is new.
        let numbered = "ip access-list extended MGMT\n 10 permit tcp host 10.0.0.5 any eq 22\n";
        assert_eq!(
            remediate(numbered, running, Syntax::Ios).commands[0],
            "no ip access-list extended MGMT"
        );
    }

    #[test]
    fn a_numbered_access_list_is_not_taken_away_for_one_of_its_entries() {
        let running = "access-list 10 permit 10.0.0.0 0.0.0.255\naccess-list 101 permit tcp any any eq 22\naccess-list 101 permit tcp any any eq 443\naccess-list 101 deny ip any any\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n";
        let without = running.replace("access-list 101 permit tcp any any eq 443\n", "");
        assert_eq!(
            reaches(running, &without),
            strings(&[
                "ip access-list extended 101",
                "no permit tcp any any eq 443",
                "exit"
            ])
        );
        // One more at the end is a line of its own.
        let more = running.replace(
            "access-list 101 deny ip any any\n",
            "access-list 101 deny ip any any\naccess-list 101 remark end\n",
        );
        assert_eq!(
            reaches(running, &more),
            strings(&["access-list 101 remark end"])
        );
        let other = without.replace(
            "access-list 10 permit 10.0.0.0",
            "access-list 10 permit 10.9.0.0",
        );
        assert_eq!(
            reaches(running, &other),
            strings(&[
                "ip access-list standard 10",
                "permit 10.9.0.0 0.0.0.255",
                "no permit 10.0.0.0 0.0.0.255",
                "exit",
                "ip access-list extended 101",
                "no permit tcp any any eq 443",
                "exit"
            ])
        );
        // The whole list goes with one line, not with one for each entry.
        let gone = "access-list 10 permit 10.0.0.0 0.0.0.255\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n";
        assert_eq!(reaches(running, gone), strings(&["no access-list 101"]));
        // In another order it is another list.
        let turned = "access-list 10 permit 10.0.0.0 0.0.0.255\naccess-list 101 deny ip any any\naccess-list 101 permit tcp any any eq 22\naccess-list 101 permit tcp any any eq 443\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n";
        let result = remediate(running, turned, Syntax::Ios);
        assert_eq!(result.commands[0], "no access-list 101");
        assert_eq!(result.commands.len(), 4, "{:?}", result.commands);
        assert!(
            result.warnings[0].contains("`access-list 101` is order-sensitive"),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn a_numbered_access_list_edited_in_a_section_is_still_the_same_list() {
        let running = "access-list 101 permit tcp any any eq 22\naccess-list 101 permit tcp any any eq 443\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n";
        assert_eq!(
            apply_to(
                running,
                &[
                    "ip access-list extended 101",
                    "no permit tcp any any eq 443",
                    "permit icmp any any",
                    "exit",
                    "hostname R1",
                ],
            ),
            "access-list 101 permit tcp any any eq 22\naccess-list 101 permit icmp any any\nip route 0.0.0.0 0.0.0.0 10.0.0.1\nhostname R1\n"
        );
        // By the number the device prints, or by what the entry says.
        let with_numbers = "ip access-list extended WEB\n 10 permit tcp any any eq 80\n 20 permit tcp any any eq 443\n 30 permit tcp any any eq 443 log\n";
        assert_eq!(
            apply_to(
                with_numbers,
                &[
                    "ip access-list extended WEB",
                    "no 10",
                    "no permit tcp any any eq 443",
                ],
            ),
            "ip access-list extended WEB\n 30 permit tcp any any eq 443 log\n"
        );
        // Another command ends the section, as it does on the device.
        assert_eq!(
            apply_to(running, &["ip access-list extended 101", "hostname R1"]),
            format!("{running}hostname R1\n")
        );
        // Where an entry of a number belongs is not printed.
        let mut tree = ConfigTree::parse(running, Syntax::Ios);
        let report = tree.apply(
            &strings(&["ip access-list extended 101", "5 permit icmp any any"]),
            Syntax::Ios,
        );
        assert_eq!(report.unmodelled, strings(&["5 permit icmp any any"]));
        assert_eq!(tree.render(), running);
    }

    #[test]
    fn an_entry_of_a_route_map_is_the_same_one_whatever_it_does() {
        let running = "route-map OUT permit 10\n match ip address 101\n set metric 5\nroute-map OUT permit 20\n";
        let denied = running.replace("OUT permit 10", "OUT deny 10");
        assert_eq!(
            apply_to(running, &["route-map OUT deny 10"]),
            denied,
            "what it matches stays"
        );
        assert_eq!(
            reaches(running, &denied),
            strings(&["route-map OUT deny 10", "exit"])
        );
        // Back again, and never with a line that removes the entry.
        let less = denied.replace(" set metric 5\n", "");
        assert_eq!(
            reaches(&less, running),
            strings(&["route-map OUT permit 10", "set metric 5", "exit"])
        );
        assert_eq!(
            apply_to(running, &["no route-map OUT deny 10"]),
            "route-map OUT permit 20\n"
        );
        assert_eq!(apply_to(running, &["no route-map OUT"]), "");
    }

    #[test]
    fn a_mirror_session_has_a_line_for_each_port_it_is_given() {
        let running = "monitor session 1 source interface Gi1/0/1 - 3 , Gi1/0/7 rx\nmonitor session 1 destination interface Gi1/0/24\nmonitor session 2 source vlan 10 , 20\n";
        let each = "monitor session 1 source interface Gi1/0/1 rx\nmonitor session 1 source interface Gi1/0/2 rx\nmonitor session 1 source interface Gi1/0/3 rx\nmonitor session 1 source interface Gi1/0/7 rx\nmonitor session 1 destination interface Gi1/0/24\nmonitor session 2 source vlan 10 , 20\n";
        assert_eq!(ConfigTree::parse(running, Syntax::Ios).render(), each);
        assert_eq!(remediate(running, each, Syntax::Ios).commands, strings(&[]));
        assert_eq!(
            apply_to(
                running,
                &[
                    "no monitor session 1 source interface Gi1/0/2 - 3 rx",
                    "monitor session 1 source interface Gi1/0/8 , Gi1/0/9 rx",
                ],
            ),
            "monitor session 1 source interface Gi1/0/1 rx\nmonitor session 1 source interface Gi1/0/7 rx\nmonitor session 1 destination interface Gi1/0/24\nmonitor session 2 source vlan 10 , 20\nmonitor session 1 source interface Gi1/0/8 rx\nmonitor session 1 source interface Gi1/0/9 rx\n"
        );
        // NX-OS has the ports of a session in a section of its own.
        assert_eq!(
            ConfigTree::parse(
                "monitor session 1\n  source interface Ethernet1/1-2 both\n  destination interface Ethernet1/9\n  no shut\n",
                Syntax::Ios
            )
            .render(),
            "monitor session 1\n source interface Ethernet1/1 both\n source interface Ethernet1/2 both\n destination interface Ethernet1/9\n no shut\n"
        );
    }

    #[test]
    fn a_line_is_the_same_one_with_a_port_in_it_spelled_another_way() {
        let running = "monitor session 1 source interface Gi1/0/1 rx\nrouter ospf 1\n passive-interface GigabitEthernet1/0/1\n network 10.0.0.0 0.0.0.255 area 0\n";
        assert_eq!(
            apply_to(
                running,
                &[
                    "monitor session 1 source interface GigabitEthernet1/0/1 rx",
                    "router ospf 1",
                    "passive-interface Gi1/0/1",
                ],
            ),
            running
        );
        assert_eq!(
            apply_to(
                running,
                &[
                    "no monitor session 1 source interface GigabitEthernet1/0/1",
                    "router ospf 1",
                    "no passive-interface gi1/0/1",
                ],
            ),
            "router ospf 1\n network 10.0.0.0 0.0.0.255 area 0\n"
        );
        // Another port is another line.
        assert_eq!(
            apply_to(
                running,
                &["no monitor session 1 source interface GigabitEthernet1/0/10"],
            ),
            running
        );
    }

    #[test]
    fn what_configuration_made_is_removed_and_a_port_is_emptied_in_any_makers_words() {
        for (header, undone) in [
            ("interface Port-channel7", "no interface Port-channel7"),
            // EOS, NX-OS
            ("interface Port-Channel7", "no interface Port-Channel7"),
            ("interface port-channel7", "no interface port-channel7"),
            ("interface loopback1", "no interface loopback1"),
            ("interface Vlan30", "no interface Vlan30"),
            ("interface Bundle-Ether1", "no interface Bundle-Ether1"),
            (
                "interface GigabitEthernet0/0.30",
                "no interface GigabitEthernet0/0.30",
            ),
            (
                "interface Serial0/0/0.1 point-to-point",
                "no interface Serial0/0/0.1",
            ),
            (
                "interface GigabitEthernet0/9",
                "default interface GigabitEthernet0/9",
            ),
            ("interface Ethernet1/9", "default interface Ethernet1/9"),
        ] {
            let new = format!("{header}\n description new\n");
            assert_eq!(
                remediate(&new, "", Syntax::Ios).commands,
                strings(&[undone]),
                "{header}"
            );
        }
    }

    #[test]
    fn the_line_that_ends_a_section_is_no_line_of_it() {
        let running = "router bgp 65000\n neighbor 10.0.0.2 remote-as 65001\n !\n address-family ipv4\n  neighbor 10.0.0.2 activate\n exit-address-family\n";
        let typed = [
            "router bgp 65000",
            "address-family ipv4 vrf RED",
            "neighbor 10.1.0.2 remote-as 65002",
            "exit-address-family",
            "neighbor 10.0.0.3 remote-as 65003",
        ];
        assert_eq!(
            apply_to(running, &typed),
            "router bgp 65000\n neighbor 10.0.0.2 remote-as 65001\n address-family ipv4\n  neighbor 10.0.0.2 activate\n address-family ipv4 vrf RED\n  neighbor 10.1.0.2 remote-as 65002\n neighbor 10.0.0.3 remote-as 65003\n"
        );
    }

    #[test]
    fn a_setting_of_an_interface_that_reads_like_a_section_stays_in_it() {
        let running = "ip vrf RED\n rd 1:1\ncrypto map VPN 10 ipsec-isakmp\n set peer 10.9.9.9\ninterface GigabitEthernet0/1\n description to-isp\n";
        assert_eq!(
            apply_to(
                running,
                &[
                    "interface GigabitEthernet0/1",
                    "ip vrf forwarding RED",
                    "crypto map VPN",
                    "ip address 10.1.0.1 255.255.255.0",
                ],
            ),
            format!(
                "{running} ip vrf forwarding RED\n crypto map VPN\n ip address 10.1.0.1 255.255.255.0\n"
            )
        );
        for section in ["ip vrf BLUE", "crypto map VPN 20 ipsec-isakmp"] {
            assert!(opens_section(section, Syntax::Ios), "{section}");
        }
    }

    #[test]
    fn where_typed_lines_have_got_to_is_where_the_device_is() {
        let mut place = Place::default();
        for (line, open) in [
            ("router bgp 65000", &["router bgp 65000"][..]),
            ("neighbor 10.0.0.2 remote-as 1", &["router bgp 65000"]),
            (
                "address-family ipv4",
                &["router bgp 65000", "address-family ipv4"],
            ),
            (
                "address-family ipv6",
                &["router bgp 65000", "address-family ipv6"],
            ),
            ("exit-address-family", &["router bgp 65000"]),
            (
                "address-family ipv4",
                &["router bgp 65000", "address-family ipv4"],
            ),
            ("exit", &["router bgp 65000"]),
            ("interface Gi0/1", &["interface Gi0/1"]),
            ("ip vrf forwarding RED", &["interface Gi0/1"]),
            (
                "service instance 1 ethernet",
                &["interface Gi0/1", "service instance 1 ethernet"],
            ),
            ("policy-map WAN", &["policy-map WAN"]),
            ("class VOICE", &["policy-map WAN", "class VOICE"]),
            ("class VIDEO", &["policy-map WAN", "class VIDEO"]),
            ("end", &[]),
            ("radius server R1", &["radius server R1"]),
            ("default interface Gi0/2", &[]),
        ] {
            place.follow(line, Syntax::Ios);
            assert_eq!(place.open(), strings(open), "after `{line}`");
        }
        place.follow("interface Vlanif10", Syntax::Vrp);
        place.follow("exit", Syntax::Vrp);
        assert_eq!(place.open().len(), 1);
        place.follow("quit", Syntax::Vrp);
        assert_eq!(place.open().len(), 0);
    }

    #[test]
    fn the_allowed_vlan_list_of_a_trunk_is_patched_as_a_set() {
        let trunk = "interface Gi0/1\n switchport mode trunk\n switchport trunk allowed vlan 10,20\n description uplink\n";
        let add = apply_to(
            trunk,
            &["interface Gi0/1", "switchport trunk allowed vlan add 30,40"],
        );
        assert!(
            add.contains(" switchport trunk allowed vlan 10,20,30-40\n")
                || add.contains(" switchport trunk allowed vlan 10,20,30,40\n"),
            "{add}"
        );
        // the list keeps its place among the other lines
        assert!(add.ends_with(" description uplink\n"), "{add}");
        assert!(
            apply_to(
                trunk,
                &["interface Gi0/1", "switchport trunk allowed vlan remove 20"]
            )
            .contains(" switchport trunk allowed vlan 10\n")
        );
        assert!(
            apply_to(
                trunk,
                &["interface Gi0/1", "switchport trunk allowed vlan 99"]
            )
            .contains(" switchport trunk allowed vlan 99\n"),
            "a bare list replaces — which is exactly why the planner flags it"
        );
        assert!(
            apply_to(
                trunk,
                &["interface Gi0/1", "no switchport trunk allowed vlan"]
            )
            .contains("interface Gi0/1\n switchport mode trunk\n description uplink\n")
        );
        // On a trunk with no list every VLAN is allowed: `add` changes nothing,
        // `remove` has to state the list the device is left with.
        let open = "interface Gi0/1\n switchport mode trunk\n";
        assert_eq!(
            apply_to(
                open,
                &["interface Gi0/1", "switchport trunk allowed vlan add 30"]
            ),
            open
        );
        let removed = apply_to(
            open,
            &[
                "interface Gi0/1",
                "switchport trunk allowed vlan remove 4000-4094",
            ],
        );
        assert!(
            removed.contains(" switchport trunk allowed vlan 1-3999\n"),
            "{removed}"
        );
    }

    #[test]
    fn what_cannot_be_predicted_is_reported_not_guessed() {
        let mut tree = ConfigTree::parse("interface Gi0/1\n description x\n", Syntax::Ios);
        let report = tree.apply(
            &[
                "interface range Gi0/1 - 4".to_string(),
                "shutdown".to_string(),
            ],
            Syntax::Ios,
        );
        assert_eq!(report.unmodelled, vec!["interface range Gi0/1 - 4"]);

        let mut flat = ConfigTree::parse("/ip address add address=10.0.0.1/24", Syntax::Routeros);
        let report = flat.apply(
            &["/ip dns set servers=9.9.9.9".to_string()],
            Syntax::Routeros,
        );
        assert!(!report.supported && !report.warnings.is_empty());
        assert_eq!(flat.roots.len(), 1, "nothing is guessed at");
    }

    #[test]
    fn sections_and_global_commands_are_recognised() {
        for line in [
            "interface Vlan10",
            "router ospf 1",
            "line vty 0 4",
            "vlan 30",
            "ip access-list extended WEB",
            "ip dhcp pool LAN",
            "ip access-list logging-hosts",
            "controller E1 0/0/0",
            "aaa server radius dynamic-author",
            "redundancy",
        ] {
            assert!(opens_section(line, Syntax::Ios), "{line}");
        }
        for line in [
            "vlan internal allocation policy ascending",
            "description vlan 30",
            "switchport trunk allowed vlan 10",
            "spanning-tree portfast",
            "ip access-list resequence WEB 10 10",
            "ip access-list logging interval 10",
            "redundancy force-switchover",
        ] {
            assert!(!opens_section(line, Syntax::Ios), "{line}");
        }
        for line in [
            "hostname SW2",
            "username bob privilege 15 secret x",
            "no ip route 0.0.0.0 0.0.0.0 10.0.0.1",
            "ip default-gateway 10.0.0.1",
            "enable secret 5 x",
            "spanning-tree mode rapid-pvst",
            "interface Vlan10",
        ] {
            assert!(is_global(line, Syntax::Ios), "{line}");
        }
        // Sub-commands that merely look global must stay with their section.
        for line in [
            "ip address 10.0.0.1 255.255.255.0",
            "spanning-tree portfast",
            "service-policy input SHAPE",
            "logging event link-status",
            "switchport mode trunk",
        ] {
            assert!(!is_global(line, Syntax::Ios), "{line}");
        }
    }

    #[test]
    fn vrp_lines_are_applied_with_undo_and_quit() {
        let running = "sysname SW-A\ninterface GigabitEthernet0/0/1\n description old\n port default vlan 10\n";
        let mut tree = ConfigTree::parse(running, Syntax::Vrp);
        let commands = [
            "interface GigabitEthernet0/0/1",
            "description new",
            "undo port default vlan",
            "quit",
            "sysname SW-B",
        ]
        .map(String::from)
        .to_vec();
        assert!(tree.apply(&commands, Syntax::Vrp).supported);
        assert_eq!(
            tree.render(),
            "sysname SW-B\ninterface GigabitEthernet0/0/1\n description new\n"
        );
    }

    #[test]
    fn vlan_range_helpers() {
        let set = parse_vlan_ranges("10, 20,30-32").unwrap();
        assert_eq!(
            set.iter().copied().collect::<Vec<_>>(),
            vec![10, 20, 30, 31, 32]
        );
        assert_eq!(format_vlan_ranges(&[1, 2, 3, 7, 9, 10]), "1-3,7,9-10");
        assert!(
            parse_vlan_ranges("10-5").is_none()
                && parse_vlan_ranges("5000").is_none()
                && parse_vlan_ranges("x").is_none()
        );
    }

    #[test]
    fn text_diff_counts_and_trims_context() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let new = "a\nb\nC\nd\ne\nf\ng\nh\ni\n";
        let full = text_diff(old, new, None);
        assert_eq!((full.added, full.removed), (2, 1));
        assert_eq!(full.lines.len(), 10);
        let trimmed = text_diff(old, new, Some(1));
        let shown: Vec<String> = trimmed
            .lines
            .iter()
            .map(|line| format!("{}{}", line.tag, line.text))
            .collect();
        assert_eq!(shown, vec![" b", "-c", "+C", " d", "@…", " h", "+i"]);
    }

    // ------------------------------------------------------- modular QoS

    fn applied(running: &str, commands: &[&str]) -> Vec<String> {
        canonical(&apply_to(running, commands), Syntax::Ios)
    }

    fn strings(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    /// The commands work on a device in the order given: nothing in use is
    /// removed, nothing is named before it exists, no interface gets a
    /// second policy in one direction — and they reach `intended`.
    fn reaches(running: &str, intended: &str) -> Vec<String> {
        let commands = remediate(running, intended, Syntax::Ios).commands;
        assert_eq!(
            qos_refusal(running, &commands),
            None,
            "the device would refuse a line of {commands:#?}"
        );
        let refs: Vec<&str> = commands.iter().map(String::as_str).collect();
        assert_eq!(
            applied(running, &refs),
            canonical(intended, Syntax::Ios),
            "commands: {commands:#?}"
        );
        commands
    }

    const WAN: &str = "\
class-map match-any WAN-VOICE
 match dscp ef
class-map match-any WAN-VIDEO
 match dscp af41 af42 af43
policy-map WAN
 class WAN-VOICE
  priority percent 10
 class WAN-VIDEO
  bandwidth percent 20
policy-map WAN-SHAPE
 class class-default
  shape average 50000000
  service-policy WAN
interface GigabitEthernet0/1
 description wan
 service-policy output WAN-SHAPE
";

    #[test]
    fn a_value_typed_again_into_a_class_replaces_the_one_it_had() {
        // h2-qos-templates-and-sim-0: the prediction kept the old line beside
        // the new one, so a device that replaced it — as IOS does — differed.
        let running = "policy-map P\n class V\n  priority percent 10\n  police 8000\n class class-default\n  shape average 50000000\n  set dscp ef\n  service-policy CHILD\n";
        assert_eq!(
            applied(
                running,
                &[
                    "policy-map P",
                    "class V",
                    "priority percent 15",
                    "police cir 16000",
                    "exit",
                    "class class-default",
                    "shape average 40000000",
                    "set dscp 26",
                    "service-policy OTHER",
                ]
            ),
            canonical(
                "policy-map P\n class V\n  priority percent 15\n  police cir 16000\n class class-default\n  shape average 40000000\n  set dscp af31\n  service-policy OTHER\n",
                Syntax::Ios
            )
        );
        // `priority` with and without a rate is one setting; `priority-queue` is another command.
        assert_eq!(
            applied(
                "policy-map P\n class V\n  priority percent 10\n",
                &["policy-map P", "class V", "priority"]
            ),
            canonical("policy-map P\n class V\n  priority\n", Syntax::Ios)
        );
        assert_eq!(
            applied(
                "interface Gi0/1\n priority-queue out\n",
                &["interface Gi0/1", "priority 1"]
            )
            .len(),
            3
        );
    }

    #[test]
    fn the_way_back_takes_a_policy_off_and_removes_what_uses_before_what_is_used() {
        // h2-qos-templates-and-sim-1: removals followed the running order —
        // class maps first, a child policy before its parent — and the device
        // refused every one of them while they were in use.
        let before = "interface GigabitEthernet0/1\n description wan\n";
        let back = reaches(WAN, before);
        assert_eq!(
            back,
            strings(&[
                "interface GigabitEthernet0/1",
                "no service-policy output WAN-SHAPE",
                "exit",
                "no policy-map WAN-SHAPE",
                "no policy-map WAN",
                "no class-map match-any WAN-VOICE",
                "no class-map match-any WAN-VIDEO",
            ])
        );
        // And the other way: definitions before what names them, a child
        // policy before its parent, whatever order the text lists them in.
        let scrambled = "interface GigabitEthernet0/1\n description wan\n service-policy output WAN-SHAPE\npolicy-map WAN-SHAPE\n class class-default\n  shape average 50000000\n  service-policy WAN\npolicy-map WAN\n class WAN-VOICE\n  priority percent 10\n class WAN-VIDEO\n  bandwidth percent 20\nclass-map match-any WAN-VIDEO\n match dscp af41 af42 af43\nclass-map match-any WAN-VOICE\n match dscp ef\n";
        reaches(before, scrambled);
    }

    #[test]
    fn taking_a_marking_out_of_a_statement_keeps_the_others_in_it() {
        // h2-qos-templates-and-sim-7: `no match dscp af42` takes the value
        // out of the statement that lists it, as IOS does.
        let running =
            "class-map match-any VIDEO\n match dscp af41 af42 af43\n match ip dscp af42\n";
        assert_eq!(
            applied(
                running,
                &["class-map match-any VIDEO", "no match dscp af42"]
            ),
            canonical(
                "class-map match-any VIDEO\n match dscp af41 af43\n match ip dscp af42\n",
                Syntax::Ios
            )
        );
        assert_eq!(
            applied(
                running,
                &["class-map match-any VIDEO", "no match dscp 34 36 38"]
            ),
            canonical(
                "class-map match-any VIDEO\n match ip dscp af42\n",
                Syntax::Ios
            ),
            "a statement left with nothing goes"
        );
    }

    #[test]
    fn markings_are_predicted_the_way_the_device_prints_them() {
        assert_eq!(
            applied(
                "",
                &[
                    "class-map match-any V",
                    "match dscp ef 44",
                    "match dscp EF",
                    "policy-map P",
                    "class V",
                    "set dscp 46",
                ]
            ),
            canonical(
                "class-map match-any V\n match dscp 44 ef\n match dscp ef\npolicy-map P\n class V\n  set dscp ef\n",
                Syntax::Ios
            )
        );
        // The prediction itself is spelled that way, not only a reading of it:
        // the change pipeline compares the device with the tree as predicted.
        let predicted = apply_to(
            "",
            &[
                "class-map match-any V",
                "match dscp ef 44",
                "policy-map P",
                "class V",
                "set dscp 46",
            ],
        );
        assert!(
            predicted.contains(" match dscp 44 ef\n") && predicted.contains("  set dscp ef\n"),
            "{predicted}"
        );
        // A configuration somebody wrote reads like one the device printed.
        assert_eq!(
            canonical(
                "class-map C\n match dscp 46 10\n match dscp af11 ef\n",
                Syntax::Ios
            ),
            canonical("class-map match-all C\n match dscp af11 ef\n", Syntax::Ios)
        );
        // What the device would refuse is left as it was typed.
        assert_eq!(
            applied("", &["class-map match-any V", "match dscp 64"]),
            canonical("class-map match-any V\n match dscp 64\n", Syntax::Ios)
        );
    }

    #[test]
    fn a_class_named_from_inside_another_one_moves_to_it() {
        // Without `exit` between classes, as people type them.
        assert_eq!(
            applied(
                "",
                &[
                    "policy-map P",
                    "class A",
                    "priority",
                    "class B",
                    "bandwidth 100",
                    "class class-default",
                    "set dscp 0",
                ]
            ),
            canonical(
                "policy-map P\n class A\n  priority\n class B\n  bandwidth 100\n class class-default\n  set dscp default\n",
                Syntax::Ios
            )
        );
        // `class-default` stays the last class.
        let mut tree = ConfigTree::parse(
            "policy-map P\n class A\n class class-default\n  set dscp default\n",
            Syntax::Ios,
        );
        tree.apply(&strings(&["policy-map P", "class C"]), Syntax::Ios);
        let classes: Vec<&str> = tree.roots[0]
            .children
            .iter()
            .map(|node| node.text.as_str())
            .collect();
        assert_eq!(classes, vec!["class A", "class C", "class class-default"]);
        // A class map is one per name: typed again with another type it changes.
        assert_eq!(
            applied(
                "class-map match-any V\n match dscp ef\n",
                &["class-map match-all V", "match dscp cs5"]
            ),
            canonical(
                "class-map match-all V\n match dscp ef\n match dscp cs5\n",
                Syntax::Ios
            )
        );
        assert_eq!(
            applied(
                "class-map match-any V\n match dscp ef\n",
                &["class-map V", "match dscp cs5"]
            ),
            canonical(
                "class-map match-any V\n match dscp ef\n match dscp cs5\n",
                Syntax::Ios
            )
        );
    }

    #[test]
    fn an_attached_policy_whose_classes_keep_their_order_is_edited_where_it_is() {
        let intended = WAN
            .replace("priority percent 10", "priority percent 15")
            .replace("shape average 50000000", "shape average 40000000");
        assert_eq!(
            reaches(WAN, &intended),
            strings(&[
                "policy-map WAN",
                "class WAN-VOICE",
                "priority percent 15",
                "exit",
                "exit",
                "policy-map WAN-SHAPE",
                "class class-default",
                "shape average 40000000",
                "exit",
                "exit",
            ]),
            "nothing is taken off the interface"
        );
        // Actions that exclude each other: what goes before what comes.
        let swapped = WAN.replace("priority percent 10", "bandwidth percent 10");
        let commands = reaches(WAN, &swapped);
        let at = |line: &str| commands.iter().position(|sent| sent == line).unwrap();
        assert!(
            at("no priority") < at("bandwidth percent 10"),
            "{commands:?}"
        );
        // A class added at the end, one taken away.
        let grown = WAN.replace(
            "policy-map WAN\n",
            "class-map match-any WAN-BULK\n match dscp cs1\npolicy-map WAN\n",
        )
        .replace(" class WAN-VIDEO\n  bandwidth percent 20\n", " class WAN-VIDEO\n  bandwidth percent 20\n class WAN-BULK\n  bandwidth percent 5\n");
        let commands = reaches(WAN, &grown);
        assert!(
            !commands.iter().any(|line| line.starts_with("no ")),
            "{commands:?}"
        );
        let shrunk = WAN
            .replace(
                "class-map match-any WAN-VIDEO\n match dscp af41 af42 af43\n",
                "",
            )
            .replace(" class WAN-VIDEO\n  bandwidth percent 20\n", "");
        let commands = reaches(WAN, &shrunk);
        let at = |line: &str| commands.iter().position(|sent| sent == line).unwrap();
        assert!(
            at("no class WAN-VIDEO") < at("no class-map match-any WAN-VIDEO"),
            "{commands:?}"
        );
        assert!(
            !commands
                .iter()
                .any(|line| line.starts_with("no policy-map")),
            "{commands:?}"
        );
    }

    #[test]
    fn a_policy_whose_classes_change_order_is_taken_off_typed_again_and_put_back() {
        let reordered = WAN.replace(
            " class WAN-VOICE\n  priority percent 10\n class WAN-VIDEO\n  bandwidth percent 20\n",
            " class WAN-VIDEO\n  bandwidth percent 20\n class WAN-VOICE\n  priority percent 10\n",
        );
        let result = remediate(WAN, &reordered, Syntax::Ios);
        let commands = reaches(WAN, &reordered);
        let at = |line: &str| commands.iter().position(|sent| sent == line).unwrap();
        // WAN is the child of WAN-SHAPE, which stays: it is taken out of the
        // parent's class, not off the interface.
        assert!(
            at("no service-policy WAN") < at("no policy-map WAN"),
            "{commands:?}"
        );
        assert!(
            at("no policy-map WAN") < at("policy-map WAN"),
            "{commands:?}"
        );
        assert!(
            at("policy-map WAN") < at("service-policy WAN"),
            "{commands:?}"
        );
        assert!(
            !commands.contains(&"no service-policy output WAN-SHAPE".to_string()),
            "{commands:?}"
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("`policy-map WAN` is removed and typed again")),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn a_class_map_that_changes_takes_the_policies_that_use_it_with_it() {
        // Taking one value out of a statement takes it out of every statement
        // that lists it, so a changed class map is typed again, and the
        // device only lets it go once no policy names it.
        let moved = WAN.replace(" match dscp ef\n", " match dscp cs5\n");
        let commands = reaches(WAN, &moved);
        let at = |line: &str| commands.iter().position(|sent| sent == line).unwrap();
        assert!(
            at("no policy-map WAN") < at("no class-map match-any WAN-VOICE"),
            "{commands:?}"
        );
        assert!(
            at("no class-map match-any WAN-VOICE") < at("class-map match-any WAN-VOICE"),
            "{commands:?}"
        );
        // An added statement is just added.
        let more = WAN.replace(" match dscp ef\n", " match dscp ef\n match dscp cs5\n");
        assert_eq!(
            reaches(WAN, &more),
            strings(&["class-map match-any WAN-VOICE", "match dscp cs5", "exit"])
        );
    }

    #[test]
    fn a_second_policy_in_one_direction_goes_on_only_after_the_first_is_off() {
        let running = "policy-map A\n class class-default\n  shape average 8000000\npolicy-map B\n class class-default\n  shape average 9000000\ninterface Gi0/1\n service-policy output A\n";
        let intended = running.replace("service-policy output A", "service-policy output B");
        let result = remediate(running, &intended, Syntax::Ios);
        let commands = reaches(running, &intended);
        let at = |line: &str| commands.iter().position(|sent| sent == line).unwrap();
        assert!(
            at("no service-policy output A") < at("service-policy output B"),
            "{commands:?}"
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("no output policy applies there")),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn a_line_the_device_refuses_for_a_qos_reason_is_named_with_the_reason() {
        let refusal = |commands: &[&str]| qos_refusal(WAN, &strings(commands));
        let refused = refusal(&["no policy-map WAN-SHAPE"]).expect("in use on the interface");
        assert_eq!(refused.index, 0);
        assert!(
            refused.message.contains("interface GigabitEthernet0/1"),
            "{}",
            refused.message
        );
        let refused = refusal(&["no policy-map WAN"]).expect("in use inside WAN-SHAPE");
        assert!(
            refused.message.contains("policy-map WAN-SHAPE"),
            "{}",
            refused.message
        );
        let refused = refusal(&["no class-map match-any WAN-VOICE"]).expect("in use");
        assert!(
            refused.message.contains("policy-map WAN"),
            "{}",
            refused.message
        );
        let refused = refusal(&[
            "policy-map OTHER",
            "class class-default",
            "shape average 8000000",
            "interface GigabitEthernet0/1",
            "service-policy output OTHER",
        ])
        .expect("a second output policy");
        assert_eq!(refused.index, 4);
        assert!(
            refused
                .message
                .contains("no service-policy output WAN-SHAPE"),
            "{}",
            refused.message
        );
        assert!(refusal(&["interface GigabitEthernet0/1", "service-policy input NOPE"]).is_some());
        assert!(refusal(&["policy-map X", "class NOPE"]).is_some());
        assert!(refusal(&["policy-map X", "class class-default", "service-policy NOPE"]).is_some());
        // In an order the device takes, the same lines are fine.
        assert_eq!(
            refusal(&[
                "policy-map OTHER",
                "class class-default",
                "shape average 8000000",
                "interface GigabitEthernet0/1",
                "no service-policy output WAN-SHAPE",
                "service-policy output OTHER",
                "exit",
                "no policy-map WAN-SHAPE",
                "no policy-map WAN",
                "no class-map match-any WAN-VOICE",
            ]),
            None
        );
    }

    /// A WAN policy with voice, video, critical data and a class somebody
    /// added by hand, attached to a port: the configuration of the
    /// review:qos-sim reproduction, with the shares a test gives it.
    fn shares(voice: u32, video: u32, critical: u32, other: u32) -> String {
        format!(
            "class-map match-any VOICE\n match dscp ef\nclass-map match-any VIDEO\n match dscp af41\nclass-map match-any CRITICAL\n match dscp af21\nclass-map match-any OTHER\n match dscp cs1\npolicy-map WAN-EDGE\n class VOICE\n  priority percent {voice}\n class VIDEO\n  bandwidth percent {video}\n class CRITICAL\n  bandwidth percent {critical}\n class OTHER\n  bandwidth percent {other}\ninterface GigabitEthernet0/1\n service-policy output WAN-EDGE\n"
        )
    }

    /// The most `policy` reserves, in percent, after any line of `commands`
    /// sent to `running` — worked out here line by line from the tree, not
    /// with the engine's own refusal check.
    fn peak(running: &str, commands: &[String], policy: &str) -> u64 {
        let header = format!("policy-map {policy}");
        (0..=commands.len())
            .map(|sent| {
                let mut tree = ConfigTree::parse(running, Syntax::Ios);
                tree.apply(&commands[..sent], Syntax::Ios);
                tree.roots
                    .iter()
                    .filter(|node| node.text == header)
                    .flat_map(|node| node.children.iter())
                    .filter_map(|class| {
                        class.children.iter().find_map(|action| {
                            let words: Vec<&str> = action.text.split_whitespace().collect();
                            match words.as_slice() {
                                ["priority" | "bandwidth", "percent", value, ..] => {
                                    value.parse::<u64>().ok()
                                }
                                _ => None,
                            }
                        })
                    })
                    .sum::<u64>()
            })
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn inside_a_policy_a_share_is_lowered_before_another_is_raised() {
        // review:qos-sim: the way back from voice 10 / video 50 to voice 30 /
        // video 10 raised voice first, in class order, and passed through
        // 110 percent with the class added by hand: the device refused it,
        // and the rollback stopped there twice.
        let (before, after) = (shares(30, 10, 10, 20), shares(10, 50, 10, 20));
        let back = reaches(&after, &before);
        let at = |line: &str| back.iter().position(|sent| sent == line).unwrap();
        assert!(
            at("bandwidth percent 10") < at("priority percent 30"),
            "{back:#?}"
        );
        // 90 where it starts, never more on the way.
        assert_eq!(peak(&after, &back, "WAN-EDGE"), 90, "{back:#?}");
        // The same the other way, and for every share moved at once.
        let forth = reaches(&before, &after);
        assert_eq!(peak(&before, &forth, "WAN-EDGE"), 90, "{forth:#?}");
        let (low, high) = (shares(5, 5, 5, 80), shares(80, 5, 5, 5));
        for (from, to) in [(&low, &high), (&high, &low)] {
            let commands = reaches(from, to);
            assert_eq!(peak(from, &commands, "WAN-EDGE"), 95, "{commands:#?}");
        }
        // A class that gives up its priority for a smaller guarantee frees
        // what a class before it takes.
        let from = shares(10, 60, 10, 10).replace("bandwidth percent 60", "priority percent 60");
        let to = shares(50, 20, 10, 10);
        let commands = reaches(&from, &to);
        assert_eq!(peak(&from, &commands, "WAN-EDGE"), 90, "{commands:#?}");
    }

    /// Where `line` stands in `commands`, at or after the first `section`.
    fn place(commands: &[String], section: &str, line: &str) -> usize {
        let start = commands
            .iter()
            .position(|sent| sent == section)
            .unwrap_or_else(|| panic!("no `{section}` in {commands:#?}"));
        start
            + commands[start..]
                .iter()
                .position(|sent| sent == line)
                .unwrap_or_else(|| panic!("no `{line}` after `{section}` in {commands:#?}"))
    }

    /// Two or three classes in a policy `P` on a port, each with one share.
    fn policy_of(shares: &[(&str, &str)], port: &str) -> String {
        let mut out = String::new();
        for (class, _) in shares {
            out.push_str(&format!("class-map match-any {class}\n match dscp ef\n"));
        }
        out.push_str("policy-map P\n");
        for (class, share) in shares {
            out.push_str(&format!(" class {class}\n  {share}\n"));
        }
        out.push_str(&format!(
            "interface GigabitEthernet0/1\n{port} service-policy output P\n"
        ));
        out
    }

    #[test]
    fn of_two_shares_that_cross_between_percent_and_kbit_s_one_is_off_while_the_other_changes() {
        // Which of the two has to move first depends on the rate they are
        // carved from: at 10 000 kbit/s the first pair has to give up its 60
        // percent first (60 and 40 are 100), the second its 6000 kbit/s (5000
        // and 6000 are more than 9900). A policy does not say the rate of its
        // port, so neither order is safe — and what is off reserves nothing.
        for (one, other) in [
            (
                [("A", "priority percent 60"), ("B", "bandwidth 3000")],
                [("A", "priority 5000"), ("B", "bandwidth percent 40")],
            ),
            (
                [("A", "priority percent 10"), ("B", "bandwidth 6000")],
                [("A", "priority 5000"), ("B", "bandwidth percent 40")],
            ),
        ] {
            let (one, other) = (policy_of(&one, ""), policy_of(&other, ""));
            for (from, to) in [(&one, &other), (&other, &one)] {
                let commands = reaches(from, to);
                let off = place(&commands, "class B", "no bandwidth");
                let voice = place(&commands, "class A", "exit") - 1;
                let back = commands
                    .iter()
                    .rposition(|line| line.starts_with("bandwidth "))
                    .unwrap();
                assert!(off < voice && voice < back, "{commands:#?}");
                assert!(
                    !commands.contains(&"no priority".to_string()),
                    "a priority class is served all along: {commands:#?}"
                );
            }
        }
        // One that changes unit alone needs none of that.
        let commands = reaches(
            &policy_of(&[("A", "priority percent 10"), ("B", "bandwidth 3000")], ""),
            &policy_of(&[("A", "priority 1000"), ("B", "bandwidth 3000")], ""),
        );
        assert_eq!(
            commands,
            strings(&["policy-map P", "class A", "priority 1000", "exit", "exit"])
        );
    }

    #[test]
    fn of_two_priority_classes_that_cross_one_is_served_all_along_and_the_other_gives_way() {
        // No `bandwidth` changes its unit here, so nothing else takes a share
        // off. At 10 000 kbit/s the way there fits line by line, and the way
        // back asks for 60 percent beside 40.
        let one = policy_of(&[("A", "priority percent 60"), ("B", "priority 3000")], "");
        let other = policy_of(&[("A", "priority 5000"), ("B", "priority percent 40")], "");
        for (from, to, served, again) in [
            (&one, &other, "priority 5000", "priority percent 40"),
            (&other, &one, "priority percent 60", "priority 3000"),
        ] {
            let commands = reaches(from, to);
            let off = place(&commands, "class B", "no priority");
            let served = place(&commands, "class A", served);
            let again = commands.iter().rposition(|line| line == again).unwrap();
            assert!(off < served && served < again, "{commands:#?}");
            let gives_way = commands.iter().filter(|line| *line == "no priority");
            assert_eq!(gives_way.count(), 1, "{commands:#?}");
        }

        // It is a class of the other kind that gives way where there is one,
        // wherever it stands: what is not served first can wait.
        let one = policy_of(&[("A", "bandwidth percent 40"), ("B", "priority 3000")], "");
        let other = policy_of(&[("A", "priority 5000"), ("B", "priority percent 40")], "");
        let commands = reaches(&one, &other);
        assert!(
            place(&commands, "class A", "no bandwidth")
                < place(&commands, "class B", "priority percent 40"),
            "{commands:#?}"
        );
        assert!(
            !commands.contains(&"no priority".to_string()),
            "{commands:#?}"
        );
    }

    #[test]
    fn a_policy_given_in_the_other_unit_has_every_old_bandwidth_off_before_the_first_new_one() {
        // "The bandwidth units within the same policy map must be identical":
        // edited class by class, the first one was refused beside the others.
        let percent = policy_of(
            &[
                ("VOICE", "priority percent 30"),
                ("VIDEO", "bandwidth percent 20"),
                ("BULK", "bandwidth percent 10"),
            ],
            "",
        );
        let kbps = policy_of(
            &[
                ("VOICE", "priority 30000"),
                ("VIDEO", "bandwidth 20000"),
                ("BULK", "bandwidth 10000"),
            ],
            "",
        );
        assert_eq!(
            reaches(&percent, &kbps),
            strings(&[
                "policy-map P",
                "class VIDEO",
                "no bandwidth",
                "exit",
                "class BULK",
                "no bandwidth",
                "exit",
                "exit",
                "policy-map P",
                "class VOICE",
                "priority 30000",
                "exit",
                "class VIDEO",
                "bandwidth 20000",
                "exit",
                "class BULK",
                "bandwidth 10000",
                "exit",
                "exit",
            ])
        );
        reaches(&kbps, &percent);
        let said = remediate(&percent, &kbps, Syntax::Ios).warnings.join(" ");
        assert!(
            said.contains("`class VIDEO`, `class BULK` are without their share for a moment"),
            "{said}"
        );
        // A class that takes the new unit in place of its priority does not
        // meet the old one either.
        let swapped = policy_of(
            &[
                ("VOICE", "bandwidth 3000"),
                ("VIDEO", "priority percent 20"),
                ("BULK", "bandwidth 10000"),
            ],
            "",
        );
        reaches(&percent, &swapped);
        reaches(&swapped, &percent);
    }

    #[test]
    fn a_class_that_goes_frees_its_share_before_a_new_class_takes_one() {
        // The class map stays (another policy may use it); only the class
        // goes out of this policy, and another class comes in with its share.
        let running = shares(40, 5, 5, 45);
        let intended = running
            .replace(
                "class-map match-any OTHER\n",
                "class-map match-any BULK\n match dscp cs2\nclass-map match-any OTHER\n",
            )
            .replace(
                " class OTHER\n  bandwidth percent 45\n",
                " class BULK\n  bandwidth percent 45\n",
            );
        let commands = reaches(&running, &intended);
        let at = |line: &str| commands.iter().position(|sent| sent == line).unwrap();
        assert!(at("no class OTHER") < at("class BULK"), "{commands:#?}");
        assert_eq!(peak(&running, &commands, "WAN-EDGE"), 95, "{commands:#?}");
    }

    #[test]
    fn what_a_share_is_carved_from_grows_before_the_share_does() {
        // A share in kbit/s has to fit in the interface's `bandwidth`, and a
        // child policy's in the `shape` of the class it sits in. Going back
        // from a change that cut both, the policy (a policy map comes before
        // the interface, a child before its parent) raised its share while
        // the interface, or the shaper, still had the smaller rate: the
        // simulator refuses it as IOS does (`I/f … requested bandwidth …
        // Available only …`), and the rollback was left half done.
        let before = "class-map match-any BULK\n match dscp cs1\npolicy-map P\n class BULK\n  bandwidth 15000\ninterface GigabitEthernet0/1\n bandwidth 20000\n service-policy output P\n";
        let after = before
            .replace("  bandwidth 15000", "  bandwidth 5000")
            .replace(" bandwidth 20000", " bandwidth 10000");
        let back = reaches(&after, before);
        let at = |line: &str| back.iter().position(|sent| sent == line).unwrap();
        assert!(at("bandwidth 20000") < at("bandwidth 15000"), "{back:#?}");
        // The cut itself stays after the shares that come down with it.
        let forth = reaches(before, &after);
        let at = |line: &str| forth.iter().position(|sent| sent == line).unwrap();
        assert!(at("bandwidth 5000") < at("bandwidth 10000"), "{forth:#?}");

        let shaped = "class-map match-any BULK\n match dscp cs1\npolicy-map CHILD\n class BULK\n  bandwidth 15000\npolicy-map PARENT\n class class-default\n  shape average 20000000\n  service-policy CHILD\ninterface GigabitEthernet0/1\n service-policy output PARENT\n";
        let cut = shaped
            .replace("  bandwidth 15000", "  bandwidth 5000")
            .replace("shape average 20000000", "shape average 10000000");
        let back = reaches(&cut, shaped);
        let at = |line: &str| back.iter().position(|sent| sent == line).unwrap();
        assert!(
            at("shape average 20000000") < at("bandwidth 15000"),
            "{back:#?}"
        );
    }

    #[test]
    fn a_rate_taken_away_goes_first_when_the_shares_need_more_than_it_gave() {
        // Without its `bandwidth` a port shares out its own rate, and without
        // its `shape` a class gives the policy inside it the rate above it:
        // figures the configuration does not give. Going back from a change
        // that set one and cut the kbit/s share carved from it, the share was
        // raised while the smaller figure was still there, and the simulator
        // refused it as IOS does.
        let at = |commands: &[String], section: &str, line: &str| {
            let start = commands
                .iter()
                .position(|sent| sent == section)
                .unwrap_or_else(|| panic!("no `{section}` in {commands:#?}"));
            start
                + commands[start..]
                    .iter()
                    .position(|sent| sent == line)
                    .unwrap_or_else(|| panic!("no `{line}` after `{section}` in {commands:#?}"))
        };
        let port = "interface GigabitEthernet0/1";
        let before = "class-map match-any BULK\n match dscp cs1\npolicy-map P\n class BULK\n  bandwidth 150000\ninterface GigabitEthernet0/1\n service-policy output P\n";
        let after = before
            .replace("  bandwidth 150000", "  bandwidth 5000")
            .replace(
                " service-policy output P",
                " bandwidth 10000\n service-policy output P",
            );
        let back = reaches(&after, before);
        assert!(
            at(&back, port, "no bandwidth") < at(&back, "class BULK", "bandwidth 150000"),
            "{back:#?}"
        );

        let shaped = "class-map match-any BULK\n match dscp cs1\npolicy-map CHILD\n class BULK\n  bandwidth 15000\npolicy-map PARENT\n class class-default\n  service-policy CHILD\ninterface GigabitEthernet0/1\n service-policy output PARENT\n";
        let cut = shaped
            .replace("  bandwidth 15000", "  bandwidth 5000")
            .replace(
                "  service-policy CHILD",
                "  shape average 10000000\n  service-policy CHILD",
            );
        let back = reaches(&cut, shaped);
        assert!(
            at(&back, "class class-default", "no shape average 10000000")
                < at(&back, "class BULK", "bandwidth 15000"),
            "{back:#?}"
        );

        // Shares that fit in the figure taken away need no room. What is left
        // may be the smaller (a serial port's own rate is 1544 kbit/s), so the
        // line stays where it falls, after them — and the same for a shaper.
        let small = before.replace("  bandwidth 150000", "  bandwidth 8000");
        let back = reaches(&after, &small);
        assert!(
            at(&back, "class BULK", "bandwidth 8000") < at(&back, port, "no bandwidth"),
            "{back:#?}"
        );
        let small = shaped.replace("  bandwidth 15000", "  bandwidth 8000");
        let back = reaches(&cut, &small);
        assert!(
            at(&back, "class BULK", "bandwidth 8000")
                < at(&back, "class class-default", "no shape average 10000000"),
            "{back:#?}"
        );

        // A share in percent takes that much of the figure, beside the kbit/s
        // ones: 5000 kbit/s and half of 10000 do not fit in 99 percent of it.
        let mixed = "class-map match-any A\n match dscp ef\nclass-map match-any B\n match dscp af41\npolicy-map P\n class A\n  priority 5000\n class B\n  bandwidth percent 50\ninterface GigabitEthernet0/1\n service-policy output P\n";
        let narrowed = mixed
            .replace("  bandwidth percent 50", "  bandwidth percent 40")
            .replace(
                " service-policy output P",
                " bandwidth 10000\n service-policy output P",
            );
        let back = reaches(&narrowed, mixed);
        assert!(
            at(&back, port, "no bandwidth") < at(&back, "class B", "bandwidth percent 50"),
            "{back:#?}"
        );
    }

    #[test]
    fn what_is_around_a_shaper_grows_before_that_shaper_is_taken_away() {
        // Without its shaper a class gives the policy inside it the rate above
        // it, and until that is raised it is the smaller one here: taken away
        // first, 9000 kbit/s would have to come out of 4000.
        let nested = |around: &str, within: &str, share: &str| {
            format!(
                "class-map match-any BULK\n match dscp cs1\npolicy-map P\n class BULK\n  {share}\npolicy-map PARENT\n class class-default\n{within}  service-policy P\npolicy-map TOP\n class class-default\n  {around}\n  service-policy PARENT\ninterface GigabitEthernet0/1\n service-policy output TOP\n"
            )
        };
        let commands = reaches(
            &nested(
                "shape average 4000000",
                "  shape average 10000000\n",
                "bandwidth 9000",
            ),
            &nested("shape average 20000000", "", "bandwidth 15000"),
        );
        let raised = place(&commands, "policy-map TOP", "shape average 20000000");
        let gone = place(&commands, "policy-map PARENT", "no shape average 10000000");
        let more = place(&commands, "policy-map P", "bandwidth 15000");
        assert!(raised < gone && gone < more, "{commands:#?}");
    }

    #[test]
    fn a_class_gives_up_being_served_first_before_the_shaper_it_gets_for_it() {
        // The shaper gives the policy inside the class more than the port has,
        // so it goes on before a share in there grows; and a class that still
        // has its priority takes no shaper.
        let around = |class: &str, share: &str| {
            format!(
                "class-map match-any VOICE\n match dscp ef\nclass-map match-any BULK\n match dscp cs1\npolicy-map P\n class BULK\n  {share}\npolicy-map PARENT\n class VOICE\n  {class}\n  service-policy P\ninterface GigabitEthernet0/1\n bandwidth 4000\n service-policy output PARENT\n"
            )
        };
        let commands = reaches(
            &around("priority 1000", "bandwidth 500"),
            &around("shape average 10000000", "bandwidth 6000"),
        );
        let last = place(&commands, "class VOICE", "no priority");
        let shaped = place(&commands, "class VOICE", "shape average 10000000");
        let more = place(&commands, "class BULK", "bandwidth 6000");
        assert!(last < shaped && shaped < more, "{commands:#?}");
    }

    #[test]
    fn a_rate_that_comes_in_goes_first_when_what_is_carved_from_it_fits_already() {
        let port = "interface GigabitEthernet0/1";
        // The port shares out what its `speed` says until it has a
        // `bandwidth`: 5000 kbit/s fit in either.
        let slow = policy_of(&[("BULK", "bandwidth 5000")], " speed 10\n");
        let fast = policy_of(
            &[("BULK", "bandwidth 30000")],
            " bandwidth 50000\n speed 10\n",
        );
        let commands = reaches(&slow, &fast);
        assert!(
            place(&commands, port, "bandwidth 50000")
                < place(&commands, "class BULK", "bandwidth 30000"),
            "{commands:#?}"
        );
        // Shares that do not fit in it come down first: what the port shares
        // out now is more than that.
        let wide = policy_of(&[("BULK", "bandwidth 150000")], "");
        let narrow = policy_of(&[("BULK", "bandwidth 5000")], " bandwidth 10000\n");
        let commands = reaches(&wide, &narrow);
        assert!(
            place(&commands, "class BULK", "bandwidth 5000")
                < place(&commands, port, "bandwidth 10000"),
            "{commands:#?}"
        );
        // And a shaper put around a policy.
        let around = |shaper: &str, share: &str| {
            format!(
                "class-map match-any BULK\n match dscp cs1\npolicy-map CHILD\n class BULK\n  {share}\npolicy-map PARENT\n class class-default\n{shaper}  service-policy CHILD\ninterface GigabitEthernet0/1\n bandwidth 10000\n service-policy output PARENT\n"
            )
        };
        let commands = reaches(
            &around("", "bandwidth 5000"),
            &around("  shape average 50000000\n", "bandwidth 30000"),
        );
        assert!(
            place(&commands, "class class-default", "shape average 50000000")
                < place(&commands, "class BULK", "bandwidth 30000"),
            "{commands:#?}"
        );
    }

    #[test]
    fn a_ports_speed_goes_up_before_the_shares_and_never_shows_through_a_bandwidth_that_goes() {
        let port = "interface GigabitEthernet0/1";
        let slow = policy_of(&[("BULK", "bandwidth 5000")], " speed 10\n");
        let fast = policy_of(&[("BULK", "bandwidth 50000")], " speed 100\n");
        let commands = reaches(&slow, &fast);
        assert!(
            place(&commands, port, "speed 100") < place(&commands, "class BULK", "bandwidth 50000"),
            "{commands:#?}"
        );
        let commands = reaches(&fast, &slow);
        assert!(
            place(&commands, "class BULK", "bandwidth 5000") < place(&commands, port, "speed 10"),
            "{commands:#?}"
        );
        // Without its `bandwidth` this port shares out 10 Mbit/s, until its
        // `speed` is changed too: that goes first.
        let held = policy_of(
            &[("BULK", "bandwidth 15000")],
            " bandwidth 20000\n speed 10\n",
        );
        for next in [" speed 100\n", " speed auto\n", ""] {
            let commands = reaches(&held, &policy_of(&[("BULK", "bandwidth 15000")], next));
            let speed = if next.is_empty() {
                "no speed"
            } else {
                next.trim()
            };
            assert!(
                place(&commands, port, speed) < place(&commands, port, "no bandwidth"),
                "{commands:#?}"
            );
        }
        // Nothing is moved on a port no policy shares out.
        let plain = "interface GigabitEthernet0/1\n description a\n bandwidth 1000\n";
        assert_eq!(
            reaches(
                plain,
                &plain
                    .replace("description a", "description b")
                    .replace("1000", "2000")
            ),
            strings(&[port, "bandwidth 2000", "description b", "exit"])
        );
    }

    #[test]
    fn a_policy_is_taken_out_of_the_class_it_leaves_before_it_is_edited() {
        // P goes from a class shaped to 20 Mbit/s to one that is not, and its
        // share up with it: raised where it was, it did not fit.
        let inside = |class: &str, shaper: &str, share: &str| {
            format!(
                "class-map match-any BULK\n match dscp cs1\npolicy-map P\n class BULK\n  {share}\npolicy-map PARENT\n class {class}\n{shaper}  service-policy P\ninterface GigabitEthernet0/1\n service-policy output PARENT\n"
            )
        };
        let from = inside("BULK", "  shape average 20000000\n", "bandwidth 15000");
        let to = inside("class-default", "", "bandwidth 80000");
        let commands = reaches(&from, &to);
        assert!(
            place(&commands, "policy-map PARENT", "no service-policy P")
                < place(&commands, "policy-map P", "bandwidth 80000"),
            "{commands:#?}"
        );
        // Left as it is, it stays until its class goes.
        let commands = reaches(&from, &inside("class-default", "", "bandwidth 15000"));
        assert!(
            !commands.contains(&"no service-policy P".to_string()),
            "{commands:#?}"
        );
    }

    #[test]
    fn a_policy_inside_a_class_is_swapped_while_the_class_still_has_the_larger_rate() {
        let shaped = |rate: u32, child: &str| {
            format!(
                "class-map match-any BULK\n match dscp cs1\npolicy-map BIG\n class BULK\n  bandwidth 15000\npolicy-map SMALL\n class BULK\n  bandwidth 5000\npolicy-map PARENT\n class class-default\n  shape average {rate}\n  service-policy {child}\ninterface GigabitEthernet0/1\n service-policy output PARENT\n"
            )
        };
        let (wide, narrow) = (shaped(20_000_000, "BIG"), shaped(10_000_000, "SMALL"));
        assert_eq!(
            reaches(&wide, &narrow),
            strings(&[
                "policy-map PARENT",
                "class class-default",
                "service-policy SMALL",
                "shape average 10000000",
                "exit",
                "exit",
            ])
        );
        let commands = reaches(&narrow, &wide);
        assert!(
            place(&commands, "class class-default", "shape average 20000000")
                < place(&commands, "class class-default", "service-policy BIG"),
            "{commands:#?}"
        );
        // And one that only leaves the class, staying on the device.
        let without = narrow.replace("  service-policy SMALL\n", "");
        assert_eq!(
            reaches(&wide, &without),
            strings(&[
                "policy-map PARENT",
                "class class-default",
                "no service-policy BIG",
                "shape average 10000000",
                "exit",
                "exit",
            ])
        );
    }

    #[test]
    fn a_section_somebody_wrote_is_typed_with_the_policy_after_the_rate_it_shares_out() {
        // A device prints them that way round; this was written by hand.
        let written = "class-map match-any BULK\n match dscp cs1\npolicy-map P\n class BULK\n  bandwidth 15000\npolicy-map PARENT\n class class-default\n  service-policy P\n  shape average 20000000\ninterface GigabitEthernet0/1\n service-policy output PARENT\n speed 100\n bandwidth 20000\n";
        let commands = reaches("interface GigabitEthernet0/1\n bandwidth 1000\n", written);
        let port = "interface GigabitEthernet0/1";
        assert!(
            place(&commands, port, "bandwidth 20000") < place(&commands, port, "speed 100")
                && place(&commands, port, "speed 100")
                    < place(&commands, port, "service-policy output PARENT"),
            "{commands:#?}"
        );
        assert!(
            place(&commands, "class class-default", "shape average 20000000")
                < place(&commands, "class class-default", "service-policy P"),
            "{commands:#?}"
        );
        // A policy goes on after what the port loses, too.
        let commands = reaches(
            "policy-map Q\n class class-default\n  shape average 8000000\ninterface GigabitEthernet0/1\n bandwidth 1000\n",
            "policy-map Q\n class class-default\n  shape average 8000000\ninterface GigabitEthernet0/1\n service-policy output Q\n",
        );
        assert_eq!(
            commands,
            strings(&[port, "no bandwidth", "service-policy output Q", "exit"])
        );
    }

    #[test]
    fn lines_are_put_in_order_when_the_one_they_are_in_is_all_that_is_wrong() {
        let running = shares(10, 20, 60, 5);
        let typed = strings(&[
            "class-map match-any VOICE",
            "match dscp cs5",
            "policy-map WAN-EDGE",
            "class VOICE",
            "priority percent 50",
            "exit",
            "class VIDEO",
            "bandwidth percent 20",
            "class CRITICAL",
            "no bandwidth",
            "priority percent 20",
            "interface GigabitEthernet0/1",
            "service-policy output WAN-EDGE",
        ]);
        let order = qos_room_first(&running, &typed).expect("130 percent and more on the way");
        assert_eq!(
            order.commands,
            strings(&[
                "policy-map WAN-EDGE",
                "class CRITICAL",
                "no bandwidth",
                "priority percent 20",
                "exit",
                "exit",
                "class-map match-any VOICE",
                "match dscp cs5",
                "policy-map WAN-EDGE",
                "class VOICE",
                "priority percent 50",
                "exit",
                "class VIDEO",
                "bandwidth percent 20",
                "class CRITICAL",
                "interface GigabitEthernet0/1",
                "service-policy output WAN-EDGE",
            ])
        );
        assert_eq!(
            order.moved,
            strings(&[
                "policy-map WAN-EDGE / class CRITICAL / no bandwidth",
                "policy-map WAN-EDGE / class CRITICAL / priority percent 20",
            ])
        );
        assert!(
            order.why.contains(
                "after `priority percent 50` `policy-map WAN-EDGE` would reserve 135 percent (VOICE 50, VIDEO 20, CRITICAL 60, OTHER 5)"
            ),
            "{}",
            order.why
        );
        assert_eq!(qos_refusal(&running, &order.commands), None);

        // Fine as they are: nothing is moved, however little room there is.
        let lowered_first = strings(&[
            "policy-map WAN-EDGE",
            "class CRITICAL",
            "bandwidth percent 20",
            "class VOICE",
            "priority percent 50",
        ]);
        assert_eq!(qos_room_first(&running, &lowered_first), None);
        // Over 99 percent at the end: no order helps, and the refusal stands.
        let over = strings(&[
            "policy-map WAN-EDGE",
            "class VOICE",
            "priority percent 50",
            "class CRITICAL",
            "bandwidth percent 30",
        ]);
        assert_eq!(qos_room_first(&running, &over), None);
        assert!(qos_refusal(&running, &over).is_some());
        // A class set twice goes over by itself; the change to make first is
        // named instead.
        let twice = strings(&[
            "policy-map WAN-EDGE",
            "class CRITICAL",
            "bandwidth percent 70",
            "class VOICE",
            "priority percent 40",
            "class CRITICAL",
            "bandwidth percent 20",
        ]);
        assert_eq!(qos_room_first(&running, &twice), None);
        let refused = qos_refusal(&running, &twice).expect("105 percent at 70");
        assert!(
            refused.message.contains(
                "run it as two changes, first `policy-map WAN-EDGE / class CRITICAL / bandwidth percent 20`, then this one"
            ),
            "{}",
            refused.message
        );
    }

    #[test]
    fn what_is_typed_in_a_class_that_goes_is_left_out_when_the_lines_are_put_in_order() {
        let running = shares(10, 20, 60, 5);
        // As somebody types it who leaves out every `exit`: the class is taken
        // out from inside itself.
        let given_and_gone = strings(&[
            "policy-map WAN-EDGE",
            "class VOICE",
            "priority percent 60",
            "class CRITICAL",
            "shape average 5000000",
            "class CRITICAL",
            "no class CRITICAL",
            "class VIDEO",
            "bandwidth percent 15",
            "class OTHER",
            "set dscp cs1",
        ]);
        let order = qos_room_first(&running, &given_and_gone).expect("145 percent on the way");
        assert_eq!(
            order.commands,
            strings(&[
                "policy-map WAN-EDGE",
                "no class CRITICAL",
                "class VIDEO",
                "bandwidth percent 15",
                "exit",
                "exit",
                "policy-map WAN-EDGE",
                "class VOICE",
                "priority percent 60",
                "class VIDEO",
                "class OTHER",
                "set dscp cs1",
            ])
        );
        assert_eq!(
            order.moved,
            strings(&[
                "policy-map WAN-EDGE / no class CRITICAL",
                "policy-map WAN-EDGE / class VIDEO / bandwidth percent 15",
            ])
        );
        assert_eq!(
            order.left_out,
            strings(&["policy-map WAN-EDGE / class CRITICAL / shape average 5000000"])
        );

        // What is typed in the policy after it is still typed in the policy.
        for (typed, rest) in [
            (
                [
                    "class CRITICAL",
                    "shape average 5000000",
                    "exit",
                    "description shares",
                    "no class CRITICAL",
                ]
                .as_slice(),
                ["exit", "description shares"].as_slice(),
            ),
            (
                &["no class CRITICAL", "description shares"],
                &["exit", "description shares"],
            ),
            (
                &[
                    "exit",
                    "class CRITICAL",
                    "set dscp cs1",
                    "exit",
                    "no class CRITICAL",
                    "exit",
                ],
                &["exit", "exit"],
            ),
        ] {
            let voice = ["policy-map WAN-EDGE", "class VOICE", "priority percent 60"];
            let typed = strings(&[&voice, typed].concat());
            let order = qos_room_first(&running, &typed).expect("145 percent on the way");
            let first = ["policy-map WAN-EDGE", "no class CRITICAL", "exit"];
            assert_eq!(
                order.commands,
                strings(&[&first, &voice, rest].concat()),
                "{typed:?}"
            );
        }

        // Taken out and typed again it is a new class, and what is typed in it
        // from there on is sent where it was given.
        let typed_again = strings(&[
            "policy-map WAN-EDGE",
            "class VOICE",
            "priority percent 60",
            "class CRITICAL",
            "bandwidth percent 70",
            "exit",
            "no class CRITICAL",
            "class CRITICAL",
            "bandwidth percent 10",
        ]);
        let order = qos_room_first(&running, &typed_again).expect("145 percent on the way");
        assert_eq!(
            order.commands,
            strings(&[
                "policy-map WAN-EDGE",
                "no class CRITICAL",
                "exit",
                "policy-map WAN-EDGE",
                "class VOICE",
                "priority percent 60",
                "exit",
                "class CRITICAL",
                "bandwidth percent 10",
            ])
        );
        assert_eq!(
            order.left_out,
            strings(&["policy-map WAN-EDGE / class CRITICAL / bandwidth percent 70"])
        );
    }

    #[test]
    fn a_class_is_taken_out_of_the_policy_from_inside_another_class_too() {
        // IOS reads a command its mode does not have in the mode above, and is
        // in that one after it: `no class CRITICAL` like `class CRITICAL`.
        let mut tree = ConfigTree::parse(&shares(10, 20, 60, 5), Syntax::Ios);
        tree.apply(
            &strings(&[
                "policy-map WAN-EDGE",
                "class VOICE",
                "no class CRITICAL",
                "description shares",
            ]),
            Syntax::Ios,
        );
        let classes: Vec<String> = tree
            .qos_classes("WAN-EDGE")
            .expect("the policy")
            .into_iter()
            .map(|(class, _)| class)
            .collect();
        assert_eq!(classes, ["VOICE", "VIDEO", "OTHER"]);
        assert!(
            tree.find(&["policy-map WAN-EDGE", "description shares"])
                .is_some(),
            "{}",
            tree.render()
        );
    }

    #[test]
    fn lines_that_would_come_to_something_else_in_another_order_are_left_as_they_are() {
        // The first class is given a bandwidth, loses it and becomes a
        // priority class. With the line that takes the bandwidth away sent
        // before the one that gives it, it would end with both.
        let running = policy_of(
            &[("A", "bandwidth percent 20"), ("B", "bandwidth percent 60")],
            "",
        );
        let typed = strings(&[
            "policy-map P",
            "class A",
            "bandwidth percent 30",
            "no bandwidth",
            "priority percent 50",
            "class B",
            "bandwidth percent 10",
        ]);
        assert_eq!(qos_room_first(&running, &typed), None);
        let refused = qos_refusal(&running, &typed).expect("110 percent at A's priority");
        assert!(
            refused.message.contains(
                "run it as two changes, first `policy-map P / class B / bandwidth percent 10`, then this one"
            ),
            "{}",
            refused.message
        );
    }

    #[test]
    fn a_percentage_given_up_for_kbit_s_goes_first_when_nothing_else_makes_the_room() {
        let running = shares(60, 20, 10, 5);
        let typed = strings(&[
            "policy-map WAN-EDGE",
            "class VIDEO",
            "bandwidth percent 70",
            "class VOICE",
            "priority 5000",
        ]);
        let order = qos_room_first(&running, &typed).expect("145 percent on the way");
        assert_eq!(
            order.moved,
            strings(&["policy-map WAN-EDGE / class VOICE / priority 5000"])
        );
        assert_eq!(qos_refusal(&running, &order.commands), None);
        assert_eq!(peak(&running, &order.commands, "WAN-EDGE"), 95);
    }

    #[test]
    fn lines_that_another_order_does_not_help_are_left_as_they_are() {
        // A goes to 9000 before it comes down to 3000: B gives up 1000 for it,
        // first or last, and 10 000 has no room for it either way.
        let running = policy_of(
            &[("A", "bandwidth 2000"), ("B", "bandwidth 6000")],
            " bandwidth 10000\n",
        );
        let typed = strings(&[
            "policy-map P",
            "class A",
            "bandwidth 9000",
            "bandwidth 3000",
            "class B",
            "bandwidth 5000",
        ]);
        assert_eq!(qos_room_first(&running, &typed), None);

        // Put in order, these would still be refused for the class map that is
        // in use. They are refused as they were typed, so that the line the
        // refusal points at is where the person typed it.
        let typed = strings(&[
            "policy-map WAN-EDGE",
            "class VOICE",
            "priority percent 50",
            "class CRITICAL",
            "bandwidth percent 20",
            "no class-map match-any VIDEO",
        ]);
        let running = shares(10, 20, 60, 5);
        assert_eq!(qos_room_first(&running, &typed), None);
        let refused = qos_refusal(&running, &typed).expect("135 percent at voice");
        assert_eq!(refused.index, 2, "{}", refused.message);
        assert!(qos_room_first(&running, &typed[..5]).is_some());
    }

    #[test]
    fn typed_shares_in_kbit_s_make_room_first_where_the_rate_is_too_small_or_not_known() {
        let on = |port: &str| policy_of(&[("A", "bandwidth 2000"), ("B", "bandwidth 6000")], port);
        let typed = strings(&[
            "policy-map P",
            "class A",
            "bandwidth 5000",
            "class B",
            "bandwidth 3000",
        ]);
        // 11 000 kbit/s on the way: more than 10 000 has room for, and maybe
        // more than the port's own rate, which nothing gives, has.
        for (port, why) in [
            (
                " bandwidth 10000\n",
                "needs 6000 kbit/s where `interface GigabitEthernet0/1 / bandwidth 10000` leaves 4900",
            ),
            (
                "",
                "would reserve 11000 kbit/s, more than before the change or after it",
            ),
        ] {
            let order = qos_room_first(&on(port), &typed).expect("over on the way");
            assert_eq!(
                order.moved,
                strings(&["policy-map P / class B / bandwidth 3000"])
            );
            assert!(order.why.contains(why), "{}", order.why);
        }
        // 20 000 has room for all of it: the lines stay as they were typed.
        assert_eq!(qos_room_first(&on(" bandwidth 20000\n"), &typed), None);
        // And a rate raised after the share that needs it goes before it.
        let order = qos_room_first(
            &on(" bandwidth 10000\n"),
            &strings(&[
                "policy-map P",
                "class B",
                "bandwidth 16000",
                "exit",
                "exit",
                "interface GigabitEthernet0/1",
                "bandwidth 20000",
            ]),
        )
        .expect("16 000 do not fit in 10 000");
        assert_eq!(
            order.moved,
            strings(&["interface GigabitEthernet0/1 / bandwidth 20000"])
        );
    }

    #[test]
    fn bandwidth_in_two_units_is_refused_with_what_to_take_off_first() {
        let running = shares(30, 10, 10, 20);
        let typed = |classes: &[&str]| -> Vec<String> {
            let mut out = strings(&["policy-map WAN-EDGE"]);
            for class in classes {
                out.push(format!("class {class}"));
                out.push("bandwidth 5000".into());
            }
            out
        };
        let refused = qos_refusal(&running, &typed(&["VIDEO", "CRITICAL", "OTHER"]))
            .expect("the first in kbit/s beside two in percent");
        assert_eq!(refused.index, 2);
        for says in [
            "`class CRITICAL` has `bandwidth percent 10`, `class OTHER` has `bandwidth percent 20`",
            "no order of these lines works",
            "first `policy-map WAN-EDGE / class CRITICAL / no bandwidth`, `policy-map WAN-EDGE / class OTHER / no bandwidth`, then this one",
        ] {
            assert!(
                refused.message.contains(says),
                "{says}: {}",
                refused.message
            );
        }
        let refused = qos_refusal(&running, &typed(&["VIDEO", "CRITICAL"])).expect("OTHER stays");
        assert!(
            refused
                .message
                .contains("`class OTHER` keeps `bandwidth percent 20`: give all of them their bandwidth in one unit"),
            "{}",
            refused.message
        );
        // The rate of a priority class may be in either.
        assert_eq!(
            qos_refusal(
                &running,
                &strings(&["policy-map WAN-EDGE", "class VOICE", "priority 5000"])
            ),
            None
        );
        // Lines that take the old shares off themselves, in between: those go
        // first, and nothing is refused.
        let mut by_class = strings(&["policy-map WAN-EDGE"]);
        for class in ["VIDEO", "CRITICAL", "OTHER"] {
            by_class.push(format!("class {class}"));
            by_class.push("no bandwidth".into());
            by_class.push("bandwidth 5000".into());
        }
        assert!(qos_refusal(&running, &by_class).is_some());
        let order = qos_room_first(&running, &by_class).expect("the old shares off first");
        assert_eq!(order.moved.len(), 3, "{:?}", order.moved);
        assert!(
            order
                .why
                .contains("at `bandwidth 5000` `class CRITICAL` of `policy-map WAN-EDGE` still has `bandwidth percent 10`"),
            "{}",
            order.why
        );
        assert_eq!(qos_refusal(&running, &order.commands), None);
        // A share of what the others leave is not a second unit: whether it is
        // taken beside one differs between releases, and the device says so.
        for bandwidth in [
            "bandwidth remaining percent 20",
            "bandwidth remaining ratio 4",
        ] {
            let rest = strings(&["policy-map WAN-EDGE", "class OTHER", bandwidth]);
            assert_eq!(qos_refusal(&running, &rest), None, "{bandwidth}");
            assert_eq!(qos_room_first(&running, &rest), None, "{bandwidth}");
        }
        // A device that holds a policy with both takes it.
        let both = running.replace("bandwidth percent 20", "bandwidth 2000");
        assert_eq!(qos_refusal(&both, &typed(&["VIDEO"])), None);
    }

    #[test]
    fn a_device_that_holds_more_than_99_percent_is_not_held_to_99() {
        // Some releases take 100. One that does could not be changed at all,
        // not even to lower a share, had the documented limit the last word.
        let full = shares(30, 30, 20, 20);
        let set = |video: u32| {
            strings(&[
                "policy-map WAN-EDGE",
                "class VOICE",
                "priority percent 25",
                "class VIDEO",
                &format!("bandwidth percent {video}"),
            ])
        };
        assert_eq!(qos_refusal(&full, &set(35)), None);
        let refused = qos_refusal(&full, &set(36)).expect("101 percent");
        assert!(
            refused
                .message
                .contains("the device takes 100 percent at most"),
            "{}",
            refused.message
        );
    }

    #[test]
    fn what_does_not_fit_by_the_rates_a_configuration_gives_is_named() {
        let short = |text: &str| ConfigTree::parse(text, Syntax::Ios).qos_short();
        let shares = [("A", "priority 5000"), ("B", "bandwidth percent 50")];
        assert_eq!(
            short(&policy_of(&shares, " bandwidth 10000\n")).as_deref(),
            Some(
                "`policy-map P / class B / bandwidth percent 50` needs 5000 kbit/s where `interface GigabitEthernet0/1 / bandwidth 10000` leaves 4900"
            )
        );
        assert_eq!(short(&policy_of(&shares, " bandwidth 20000\n")), None);
        // A port's `speed` is what it shares out when it has no `bandwidth`.
        assert!(short(&policy_of(&shares, " speed 10\n")).is_some());
        // Nothing says what this port runs at.
        assert_eq!(short(&policy_of(&shares, "")), None);
        assert_eq!(short(&policy_of(&shares, " speed auto\n")), None);
        // Inside a shaped class it is the shaper that counts, whatever the
        // port says.
        let shaped = "class-map match-any A\n match dscp ef\npolicy-map P\n class A\n  bandwidth 9000\npolicy-map PARENT\n class class-default\n  shape average 8000000\n  service-policy P\ninterface GigabitEthernet0/1\n service-policy output PARENT\n";
        assert_eq!(
            short(shaped).as_deref(),
            Some(
                "`policy-map P / class A / bandwidth 9000` needs 9000 kbit/s where `policy-map PARENT / class class-default / shape average 8000000` leaves 7920"
            )
        );
        // One policy in two places has to fit in the smaller one, whichever
        // comes first: on two ports, and inside two shapers.
        for (first, second) in [(20_000, 10_000), (10_000, 20_000)] {
            let ports = format!(
                "{}interface GigabitEthernet0/2\n bandwidth {second}\n service-policy output P\n",
                policy_of(&shares, &format!(" bandwidth {first}\n"))
            );
            let said = short(&ports).expect("one of them has no room");
            assert!(said.contains("bandwidth 10000` leaves 4900"), "{said}");
            let shapers = format!(
                "policy-map P\n class A\n  bandwidth 12000\npolicy-map PARENT\n class A\n  shape average {first}000\n  service-policy P\n class B\n  shape average {second}000\n  service-policy P\ninterface GigabitEthernet0/1\n service-policy output PARENT\n"
            );
            let said = short(&shapers).expect("one of them has no room");
            assert!(
                said.contains("shape average 10000000` leaves 9900"),
                "{said}"
            );
        }
        // Arriving traffic is not queued.
        assert_eq!(
            short(&policy_of(&shares, " bandwidth 10000\n").replace("output P", "input P")),
            None
        );
    }

    #[test]
    fn a_line_after_which_a_policy_reserves_more_than_99_percent_is_refused_with_the_way_past() {
        let running = shares(10, 20, 60, 0).replace(" class OTHER\n  bandwidth percent 0\n", "");
        let lines = |order: &[(&str, &str)]| -> Vec<String> {
            let mut out = strings(&["policy-map WAN-EDGE"]);
            for (class, share) in order {
                out.push(format!("class {class}"));
                out.push((*share).to_string());
                out.push("exit".into());
            }
            out
        };
        // The WAN template run again to move share from critical data to
        // voice sets voice first, and the device refuses that line.
        let refused = qos_refusal(
            &running,
            &lines(&[
                ("VOICE", "priority percent 50"),
                ("VIDEO", "bandwidth percent 20"),
                ("CRITICAL", "bandwidth percent 20"),
            ]),
        )
        .expect("130 percent after voice");
        assert_eq!(refused.index, 2);
        for says in [
            "`policy-map WAN-EDGE` would reserve 130 percent",
            "VOICE 50, VIDEO 20, CRITICAL 60",
            "it ends at 90 percent",
            "`policy-map WAN-EDGE / class CRITICAL / bandwidth percent 20`",
        ] {
            assert!(
                refused.message.contains(says),
                "{says}: {}",
                refused.message
            );
        }
        // Lowered first, the same shares are taken.
        assert_eq!(
            qos_refusal(
                &running,
                &lines(&[
                    ("CRITICAL", "bandwidth percent 20"),
                    ("VOICE", "priority percent 50"),
                    ("VIDEO", "bandwidth percent 20"),
                ]),
            ),
            None
        );
        // A change that would end above 99 percent is refused whatever its
        // order, and says which shares it does not set.
        let refused = qos_refusal(
            &shares(30, 10, 10, 20),
            &lines(&[
                ("VOICE", "priority percent 10"),
                ("VIDEO", "bandwidth percent 50"),
                ("CRITICAL", "bandwidth percent 30"),
            ]),
        )
        .expect("110 percent at critical");
        assert_eq!(refused.index, 8);
        for says in [
            "would reserve 110 percent",
            "still reserve 110 percent once every line of this change is in",
            "add up to 99 percent at most",
            "OTHER keeps 20",
        ] {
            assert!(
                refused.message.contains(says),
                "{says}: {}",
                refused.message
            );
        }
        // A share in kbit/s is not a percentage of anything here, and taking a
        // share away never goes over.
        assert_eq!(
            qos_refusal(
                &running,
                &strings(&[
                    "policy-map WAN-EDGE",
                    "class VOICE",
                    "priority 50000",
                    "no priority"
                ]),
            ),
            None
        );
    }

    /// A device prints some things it does not do. What takes such a line back
    /// is the line that was asked for, and it was sent twice.
    #[test]
    fn a_line_and_its_negation_are_one_command_apart() {
        for (from, to) in [
            ("no ip http server\n", "ip http server\n"),
            ("ip http server\n", "no ip http server\n"),
        ] {
            assert_eq!(
                remediate(from, to, Syntax::Ios).commands,
                [to.trim_end()],
                "{from} -> {to}"
            );
        }
        let port = |lines: &str| format!("interface GigabitEthernet0/1\n{lines}");
        assert_eq!(
            remediate(
                &port(" no ip address\n shutdown\n"),
                &port(" ip address 10.0.0.1 255.255.255.0\n no shutdown\n"),
                Syntax::Ios
            )
            .commands,
            strings(&[
                "interface GigabitEthernet0/1",
                "ip address 10.0.0.1 255.255.255.0",
                "no shutdown",
                "exit",
            ])
        );
        // What is asked for beside it does not take these back: left out, the
        // port stayed a routed one.
        for (from, to, back) in [
            (
                "interface GigabitEthernet0/1\n no switchport\n",
                "interface GigabitEthernet0/1\n switchport mode access\n",
                "switchport",
            ),
            (
                "no ip domain lookup\n",
                "ip domain lookup source-interface Vlan1\n",
                "ip domain lookup",
            ),
        ] {
            let commands = remediate(from, to, Syntax::Ios).commands;
            assert!(commands.iter().any(|line| line == back), "{commands:?}");
        }
    }

    /// No device takes a policy that is inside itself, and one that answers
    /// with such a configuration must not keep Nocturne busy for ever: every
    /// class used to double the work of the level above it. Nor may what it
    /// says a class reserves add up to less than one of them.
    #[test]
    fn a_configuration_no_device_could_hold_is_read_to_its_end() {
        let inside_itself = |share: &str| {
            let mut config = String::new();
            for policy in ["P", "Q"] {
                config.push_str(&format!("policy-map {policy}\n"));
                for class in 0..40 {
                    config.push_str(&format!(
                        " class C{class}\n  {share}\n  service-policy {}\n",
                        if class % 2 == 0 { "P" } else { "Q" }
                    ));
                }
            }
            format!(
                "{config}interface GigabitEthernet0/1\n bandwidth 10000\n service-policy output P\n"
            )
        };
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (one, other) = (inside_itself("bandwidth 1"), inside_itself("bandwidth 2"));
            let swapped = one.replace("  service-policy Q", "  shape average 9000000");
            // A class lets go of a policy that stays as it is.
            let parent = "policy-map PARENT\n class class-default\n  shape average 9000000\n";
            let (holds, lets_go) = (
                format!("{one}{parent}  service-policy P\n"),
                format!("{one}{parent}"),
            );
            for (from, to) in [(&one, &other), (&one, &swapped), (&holds, &lets_go)] {
                let commands = remediate(from, to, Syntax::Ios).commands;
                let _ = qos_refusal(&one, &commands);
                let _ = qos_room_first(&one, &commands);
            }
            let no_rate = one.replace(" bandwidth 10000\n", "");
            let typed = ["policy-map Q", "class C1", "bandwidth 500"];
            let _ = qos_room_first(&no_rate, &typed.map(str::to_string));
            let _ = done.send(());
        });
        let waited = finished.recv_timeout(std::time::Duration::from_secs(60));
        assert!(waited.is_ok(), "still at it after a minute");

        let defined = "class-map match-any A\nclass-map match-any B\n";
        let most = u64::MAX;
        let huge = format!(
            "{defined}policy-map P\n class A\n  bandwidth percent {most}\n class B\n  bandwidth percent 2\n"
        );
        let typed = ["policy-map P", "class B", "bandwidth percent 3"].map(str::to_string);
        assert_eq!(qos_refusal(&huge, &typed), None, "it holds more than that");
        let typed = [
            "policy-map P",
            "class A",
            "bandwidth percent 2",
            "class B",
            &format!("bandwidth percent {most}"),
        ]
        .map(str::to_string);
        let refusal = qos_refusal(defined, &typed).expect("more than there is");
        assert_eq!(refusal.index, 4);
    }

    #[test]
    fn a_child_policy_applies_where_its_parent_is_attached() {
        let tree = ConfigTree::parse(WAN, Syntax::Ios);
        let attached = Attached {
            section: "interface GigabitEthernet0/1".into(),
            output: true,
            policy: "WAN-SHAPE".into(),
        };
        assert_eq!(tree.qos_attached(), vec![attached.clone()]);
        assert_eq!(tree.qos_applies("WAN"), vec![attached.clone()]);
        assert_eq!(tree.qos_applies("WAN-SHAPE"), vec![attached]);
        assert_eq!(
            tree.qos_classes("WAN-SHAPE"),
            Some(vec![("class-default".to_string(), Some("WAN".to_string()))])
        );
        assert_eq!(tree.qos_classes("NOPE"), None);
    }

    #[test]
    fn a_change_to_every_port_of_a_stack_is_judged_in_a_moment_and_by_the_rate_of_the_right_port() {
        // Eight switches of 48 ports; the last port has the policy, which
        // reserves 9000 of its 10000 kbit/s.
        let mut running = String::from(
            "class-map match-any VOICE\n match dscp ef\npolicy-map WAN\n class VOICE\n  bandwidth 9000\n",
        );
        let mut typed = Vec::new();
        for port in 0..384 {
            let name = format!(
                "interface GigabitEthernet{}/0/{}",
                port / 48 + 1,
                port % 48 + 1
            );
            running += &format!("{name}\n switchport mode access\n");
            if port == 383 {
                running += " bandwidth 10000\n service-policy output WAN\n";
            }
            typed.push(name);
            typed.extend(
                [
                    "switchport access vlan 20",
                    "speed 100",
                    "spanning-tree portfast",
                ]
                .map(str::to_string),
            );
        }
        // Every port was asked again after every line, which took minutes. The
        // limit is far above what it takes, for a busy machine.
        let started = std::time::Instant::now();
        assert!(qos_room_first(&running, &typed).is_none());
        assert_eq!(qos_over_on_the_way(&running, &typed), None);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );

        // The rate of another port is nothing to the policy; its own is, also
        // for the moment between two lines.
        let for_a_moment = |port: &str| {
            let lines = [port, "bandwidth 5000", "bandwidth 10000"].map(str::to_string);
            qos_over_on_the_way(&running, &lines)
        };
        assert_eq!(for_a_moment("interface GigabitEthernet1/0/1"), None);
        assert_eq!(
            for_a_moment("interface GigabitEthernet8/0/48").as_deref(),
            Some(
                "after `bandwidth 5000` `policy-map WAN / class VOICE / bandwidth 9000` needs 9000 kbit/s where `interface GigabitEthernet8/0/48 / bandwidth 5000` leaves 4950"
            )
        );
    }

    #[test]
    fn a_shaper_a_speed_or_a_policy_that_does_not_fit_for_a_moment_is_said_too() {
        let running = "policy-map WAN\n class VOICE\n  bandwidth 9000\npolicy-map BIG\n class VOICE\n  bandwidth 20000\npolicy-map SHAPE\n class class-default\n  shape average 10000000\n  service-policy WAN\ninterface Gi0/1\n bandwidth 10000\n service-policy output WAN\ninterface Gi0/2\n service-policy output SHAPE\ninterface Gi0/3\n speed 100\n service-policy output BIG\n";
        let for_a_moment = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
            qos_over_on_the_way(running, &lines)
        };
        assert_eq!(
            for_a_moment(&[
                "policy-map SHAPE",
                "class class-default",
                "shape average 5000000",
                "shape average 10000000",
            ])
            .as_deref(),
            Some(
                "after `shape average 5000000` `policy-map WAN / class VOICE / bandwidth 9000` needs 9000 kbit/s where `policy-map SHAPE / class class-default / shape average 5000000` leaves 4950"
            )
        );
        assert_eq!(
            for_a_moment(&["interface Gi0/3", "speed 10", "speed 100"]).as_deref(),
            Some(
                "after `speed 10` `policy-map BIG / class VOICE / bandwidth 20000` needs 20000 kbit/s where `interface Gi0/3 / speed 10` leaves 9900"
            )
        );
        assert_eq!(
            for_a_moment(&[
                "interface Gi0/1",
                "no service-policy output WAN",
                "service-policy output BIG",
                "no service-policy output BIG",
                "service-policy output WAN",
            ])
            .as_deref(),
            Some(
                "after `service-policy output BIG` `policy-map BIG / class VOICE / bandwidth 20000` needs 20000 kbit/s where `interface Gi0/1 / bandwidth 10000` leaves 9900"
            )
        );
    }
}
