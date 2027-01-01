//! Settings at the top level that hold a list: VLANs (`ip dhcp snooping vlan
//! 10,20`, `spanning-tree vlan 1-99 priority 24576`) and name servers.
//!
//! Typing one adds to what is there, and the switch prints every VLAN of which
//! it has the same to say in one line. So neither is `ip dhcp snooping vlan 30`
//! a line of its own afterwards, nor does `no ip dhcp snooping vlan 10,20` after
//! it leave only what was typed last. Of name servers some releases print a
//! line for each, and others one for all.

use std::collections::{BTreeMap, BTreeSet};

use crate::hier::{ConfigTree, Node, format_vlan_ranges, parse_vlan_ranges};

const NO_SPANNING_TREE: &str = "no spanning-tree vlan ";
const SPANNING_TREE: &str = "spanning-tree vlan ";
const HEADS: &[&str] = &[
    "ip dhcp snooping vlan ",
    "ip arp inspection vlan ",
    NO_SPANNING_TREE,
    SPANNING_TREE,
];

/// One line of such a setting.
#[derive(Clone, Debug, PartialEq)]
struct Setting<'a> {
    head: &'static str,
    vlans: BTreeSet<u16>,
    /// What is said of these VLANs, with the space in front of it: nothing
    /// where the list is all there is.
    says: &'a str,
}

impl<'a> Setting<'a> {
    fn read(line: &'a str) -> Option<Setting<'a>> {
        let head = HEADS.iter().find(|head| line.starts_with(**head))?;
        let rest = &line[head.len()..];
        let (list, says) = rest.split_at(rest.find(' ').unwrap_or(rest.len()));
        let setting = Setting {
            head,
            vlans: parse_vlan_ranges(list).filter(|vlans| !vlans.is_empty())?,
            says,
        };
        // `ip dhcp snooping vlan 10 information option …` is another command.
        let known = says.is_empty()
            || *head == SPANNING_TREE
                && matches!(
                    setting.kind(),
                    "priority" | "hello-time" | "forward-time" | "max-age"
                );
        known.then_some(setting)
    }

    /// Which setting of a VLAN it is, of which there is one: a switch keeps
    /// `root primary` as the priority it takes.
    fn kind(&self) -> &str {
        match self.says.split_whitespace().next().unwrap_or_default() {
            "root" => "priority",
            kind => kind,
        }
    }

    fn line(&self) -> String {
        line(self.head, &self.vlans, self.says)
    }
}

fn line(head: &str, vlans: &BTreeSet<u16>, says: &str) -> String {
    let vlans: Vec<u16> = vlans.iter().copied().collect();
    format!("{head}{}{says}", format_vlan_ranges(&vlans))
}

/// Take VLANs out of the lines of one setting; every setting of the head where
/// `kind` is nothing.
fn take(nodes: &mut Vec<Node>, head: &str, kind: &str, vlans: &BTreeSet<u16>) {
    nodes.retain_mut(|node| {
        let Some(mut there) = Setting::read(&node.text) else {
            return true;
        };
        if there.head != head
            || !kind.is_empty() && there.kind() != kind
            || there.vlans.is_disjoint(vlans)
        {
            return true;
        }
        there.vlans.retain(|vlan| !vlans.contains(vlan));
        let left = (!there.vlans.is_empty()).then(|| there.line());
        if let Some(left) = &left {
            node.text.clone_from(left);
        }
        left.is_some()
    });
}

const NAME_SERVER: &str = "ip name-server ";

/// A line of name servers: what stands in front of them, and each of them.
fn servers(line: &str) -> Option<(&str, Vec<&str>)> {
    let rest = line.strip_prefix(NAME_SERVER)?;
    let mut words = rest.split_whitespace().peekable();
    let mut head = NAME_SERVER.len();
    if words.next_if_eq(&"vrf").is_some() {
        head += "vrf ".len() + words.next()?.len() + 1;
    }
    let each: Vec<&str> = words.collect();
    (!each.is_empty()).then(|| (&line[..head], each))
}

/// A line of several name servers as one for each, which says the same.
pub fn each_server(line: &str) -> Option<Vec<String>> {
    let (head, each) = servers(line)?;
    Some(each.iter().map(|one| format!("{head}{one}")).collect())
}

fn set_servers(nodes: &mut Vec<Node>, line: &str) -> bool {
    let Some((head, each)) = servers(line) else {
        return false;
    };
    for server in each {
        let mut lines: Vec<(usize, usize)> = Vec::new();
        let mut there = false;
        for (at, node) in nodes.iter().enumerate() {
            if let Some((_, held)) = servers(&node.text).filter(|(other, _)| *other == head) {
                there |= held.contains(&server);
                lines.push((at, held.len()));
            }
        }
        if there {
            continue;
        }
        // In the way of this device, as far as it shows one.
        match lines.iter().find(|(_, held)| *held > 1) {
            Some((at, _)) => {
                let text = &mut nodes[*at].text;
                text.push(' ');
                text.push_str(server);
            }
            None => nodes.push(Node {
                text: format!("{head}{server}"),
                children: Vec::new(),
            }),
        }
    }
    true
}

fn take_servers(nodes: &mut Vec<Node>, target: &str) -> bool {
    let Some((head, gone)) = servers(target) else {
        return false;
    };
    nodes.retain_mut(|node| {
        let Some((_, held)) = servers(&node.text).filter(|(other, _)| *other == head) else {
            return true;
        };
        let left: Vec<&str> = held
            .iter()
            .copied()
            .filter(|server| !gone.contains(server))
            .collect();
        if left.len() == held.len() {
            return true;
        }
        let line = format!("{head}{}", left.join(" "));
        let stays = !left.is_empty();
        node.text = line;
        stays
    });
    true
}

/// These lines with every name server in one of its own.
fn apart(nodes: &[Node]) -> Vec<Node> {
    nodes
        .iter()
        .flat_map(|node| match each_server(&node.text) {
            Some(each) => each
                .into_iter()
                .map(|text| Node {
                    text,
                    children: Vec::new(),
                })
                .collect(),
            None => vec![node.clone()],
        })
        .collect()
}

/// What typing `line` at the top level makes of these lines. Whether it is such
/// a setting.
pub(crate) fn set(nodes: &mut Vec<Node>, line: &str) -> bool {
    if set_servers(nodes, line) {
        return true;
    }
    let Some(typed) = Setting::read(line) else {
        return false;
    };
    if typed.head == SPANNING_TREE && typed.says.is_empty() {
        // It runs in every VLAN unless a line says otherwise.
        take(nodes, NO_SPANNING_TREE, "", &typed.vlans);
        return true;
    }
    let same = |there: &Setting| there.head == typed.head && there.says == typed.says;
    if nodes
        .iter()
        .filter_map(|node| Setting::read(&node.text))
        .any(|there| same(&there) && typed.vlans.is_subset(&there.vlans))
    {
        return true;
    }
    take(nodes, typed.head, typed.kind(), &typed.vlans);
    for node in nodes.iter_mut() {
        if let Some(mut there) = Setting::read(&node.text).filter(same) {
            there.vlans.extend(&typed.vlans);
            let line = there.line();
            node.text = line;
            return true;
        }
    }
    nodes.push(Node {
        text: line.to_string(),
        children: Vec::new(),
    });
    true
}

/// What `no <target>` makes of them: `ip dhcp snooping vlan 30`, `spanning-tree
/// vlan 30 priority`, with the value or without.
pub(crate) fn remove(nodes: &mut Vec<Node>, target: &str) -> bool {
    if take_servers(nodes, target) {
        return true;
    }
    let Some(target) = Setting::read(target) else {
        return false;
    };
    take(nodes, target.head, target.kind(), &target.vlans);
    true
}

/// Whether the device has what `line` says, `None` for any other line.
pub fn holds(tree: &ConfigTree, line: &str) -> Option<bool> {
    if let Some(typed) = each_server(line) {
        let there: BTreeSet<String> = tree
            .roots
            .iter()
            .filter_map(|node| each_server(&node.text))
            .flatten()
            .collect();
        return Some(typed.iter().all(|server| there.contains(server)));
    }
    let typed = Setting::read(line)?;
    let mut left = typed.vlans.clone();
    for there in tree
        .roots
        .iter()
        .filter_map(|node| Setting::read(&node.text))
        .filter(|there| there.head == typed.head && there.says == typed.says)
    {
        left.retain(|vlan| !there.vlans.contains(vlan));
    }
    Some(left.is_empty())
}

/// The commands that make these lines of `running` those of `intended`, and the
/// two without them: nothing where neither has any.
pub(crate) fn diff(
    running: &[Node],
    intended: &[Node],
) -> Option<(Vec<String>, Vec<Node>, Vec<Node>)> {
    let is_one = |node: &&Node| Setting::read(&node.text).is_some();
    let lists_servers = |node: &Node| node.text.starts_with(NAME_SERVER);
    if running.iter().chain(intended).any(lists_servers) {
        let (running, intended) = (apart(running), apart(intended));
        return Some(vlans_differ(&running, &intended));
    }
    if !running.iter().chain(intended).any(|node| is_one(&node)) {
        return None;
    }
    Some(vlans_differ(running, intended))
}

fn vlans_differ(running: &[Node], intended: &[Node]) -> (Vec<String>, Vec<Node>, Vec<Node>) {
    let read = |nodes: &[Node]| -> BTreeMap<(&'static str, String), BTreeSet<u16>> {
        let mut out: BTreeMap<_, BTreeSet<u16>> = BTreeMap::new();
        for setting in nodes.iter().filter_map(|node| Setting::read(&node.text)) {
            out.entry((setting.head, setting.says.to_string()))
                .or_default()
                .extend(&setting.vlans);
        }
        out
    };
    let (have, want) = (read(running), read(intended));
    let none = BTreeSet::new();
    let mut commands = Vec::new();
    for ((head, says), vlans) in &want {
        let there = have.get(&(*head, says.clone())).unwrap_or(&none);
        let new: BTreeSet<u16> = vlans.difference(there).copied().collect();
        if !new.is_empty() {
            commands.push(line(head, &new, says));
        }
    }
    for ((head, says), vlans) in &have {
        let kind = |says: &str| {
            says.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let mut gone = vlans.clone();
        for ((other, now), vlans) in &want {
            // Another value of the same setting has taken its place.
            if other == head && kind(now) == kind(says) {
                gone.retain(|vlan| !vlans.contains(vlan));
            }
        }
        if !gone.is_empty() {
            let kind = match kind(says).as_str() {
                "" => String::new(),
                "root" => " priority".to_string(),
                kind => format!(" {kind}"),
            };
            commands.push(match head.strip_prefix("no ") {
                Some(positive) => line(positive, &gone, ""),
                None => format!("no {}", line(head, &gone, &kind)),
            });
        }
    }
    let rest = |nodes: &[Node]| {
        nodes
            .iter()
            .filter(|node| Setting::read(&node.text).is_none())
            .cloned()
            .collect::<Vec<Node>>()
    };
    (commands, rest(running), rest(intended))
}

/// The lines of these that say the same of several VLANs, by where they are:
/// the first with all the VLANs, the others with nothing.
pub fn together(nodes: &[Node]) -> BTreeMap<usize, Option<String>> {
    let mut out: BTreeMap<usize, Option<String>> = BTreeMap::new();
    let mut first: BTreeMap<(&str, &str), (usize, BTreeSet<u16>)> = BTreeMap::new();
    for (at, node) in nodes.iter().enumerate() {
        let Some(setting) = Setting::read(&node.text) else {
            continue;
        };
        first
            .entry((setting.head, setting.says))
            .or_insert_with(|| (at, BTreeSet::new()))
            .1
            .extend(&setting.vlans);
        out.insert(at, None);
    }
    for ((head, says), (at, vlans)) in first {
        out.insert(at, Some(line(head, &vlans, says)));
    }
    out
}

/// `wanted` with the priorities the device worked out for `root primary` and
/// `root secondary`, as far as `found` has one for each of those VLANs; and
/// which line became which. A switch prints the VLANs with those that have the
/// same priority already.
pub fn with_roots(wanted: &ConfigTree, found: &ConfigTree) -> (ConfigTree, Vec<(String, String)>) {
    let mut out = wanted.clone();
    let mut became = Vec::new();
    for node in &wanted.roots {
        let Some(root) =
            Setting::read(&node.text).filter(|setting| setting.says.starts_with(" root "))
        else {
            continue;
        };
        let mut left = root.vlans.clone();
        let mut lines = Vec::new();
        for there in found
            .roots
            .iter()
            .filter_map(|node| Setting::read(&node.text))
            .filter(|there| there.head == root.head && there.says.starts_with(" priority "))
        {
            let these: BTreeSet<u16> = left.intersection(&there.vlans).copied().collect();
            if !these.is_empty() {
                left.retain(|vlan| !these.contains(vlan));
                lines.push(line(there.head, &these, there.says));
            }
        }
        if left.is_empty() {
            for line in &lines {
                set(&mut out.roots, line);
            }
            became.push((node.text.clone(), lines.join(", ")));
        }
    }
    (out, became)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hier::{Syntax, remediate};

    fn after(running: &str, commands: &[&str]) -> String {
        let mut tree = ConfigTree::parse(running, Syntax::Ios);
        let commands: Vec<String> = commands.iter().map(|line| line.to_string()).collect();
        tree.apply(&commands, Syntax::Ios);
        tree.render()
    }

    #[test]
    fn a_vlan_joins_the_list_that_is_there() {
        let running = "ip dhcp snooping vlan 10,20\nspanning-tree vlan 10 priority 24576\n";
        for (typed, then) in [
            (
                "ip dhcp snooping vlan 30",
                "ip dhcp snooping vlan 10,20,30\nspanning-tree vlan 10 priority 24576\n",
            ),
            ("ip dhcp snooping vlan 20", running),
            (
                "no ip dhcp snooping vlan 10",
                "ip dhcp snooping vlan 20\nspanning-tree vlan 10 priority 24576\n",
            ),
            (
                "spanning-tree vlan 11 priority 24576",
                "ip dhcp snooping vlan 10,20\nspanning-tree vlan 10-11 priority 24576\n",
            ),
            (
                "spanning-tree vlan 10 priority 4096",
                "ip dhcp snooping vlan 10,20\nspanning-tree vlan 10 priority 4096\n",
            ),
            (
                "no spanning-tree vlan 10 priority",
                "ip dhcp snooping vlan 10,20\n",
            ),
            (
                "ip dhcp snooping vlan 10 information option format-type circuit-id string HALL",
                "ip dhcp snooping vlan 10,20\nspanning-tree vlan 10 priority 24576\nip dhcp snooping vlan 10 information option format-type circuit-id string HALL\n",
            ),
        ] {
            assert_eq!(after(running, &[typed]), then, "{typed}");
        }
        assert_eq!(
            after(
                "no spanning-tree vlan 10-12\n",
                &["spanning-tree vlan 11", "no spanning-tree vlan 20"]
            ),
            "no spanning-tree vlan 10,12,20\n"
        );
        for (running, then) in [
            (
                "ip name-server 10.0.0.2 10.0.0.3\n",
                "ip name-server 10.0.0.3 10.0.0.4\n",
            ),
            (
                "ip name-server 10.0.0.2\nip name-server 10.0.0.3\n",
                "ip name-server 10.0.0.3\nip name-server 10.0.0.4\n",
            ),
        ] {
            let typed = ["ip name-server 10.0.0.4", "no ip name-server 10.0.0.2"];
            assert_eq!(after(running, &typed), then);
        }
    }

    /// Typed the old way — the new line, and then `no` in front of the old one
    /// — only the VLAN that was added is left.
    #[test]
    fn a_list_is_changed_by_the_vlans_that_differ() {
        for (running, intended, commands) in [
            (
                "ip dhcp snooping vlan 10,20\n",
                "ip dhcp snooping vlan 10,30\n",
                vec!["ip dhcp snooping vlan 30", "no ip dhcp snooping vlan 20"],
            ),
            (
                "spanning-tree vlan 10,20 priority 24576\n",
                "spanning-tree vlan 10 priority 24576\nspanning-tree vlan 20 priority 4096\n",
                vec!["spanning-tree vlan 20 priority 4096"],
            ),
            (
                "spanning-tree vlan 1-99 priority 24576\n",
                "spanning-tree vlan 1-50 priority 24576\nspanning-tree vlan 51-99 priority 24576\n",
                vec![],
            ),
            (
                "spanning-tree vlan 1-99 priority 24576\n",
                "",
                vec!["no spanning-tree vlan 1-99 priority"],
            ),
            (
                "ip name-server 10.0.0.2 10.0.0.3\n",
                "ip name-server 10.0.0.3\nip name-server 10.0.0.4\n",
                vec!["ip name-server 10.0.0.4", "no ip name-server 10.0.0.2"],
            ),
            (
                "no spanning-tree vlan 10\n",
                "",
                vec!["spanning-tree vlan 10"],
            ),
        ] {
            let plan = remediate(running, intended, Syntax::Ios);
            assert_eq!(plan.commands, commands, "{running} -> {intended}");
            let mut tree = ConfigTree::parse(running, Syntax::Ios);
            tree.apply(&plan.commands, Syntax::Ios);
            let (commands, ..) = diff(&tree.roots, &ConfigTree::parse(intended, Syntax::Ios).roots)
                .unwrap_or_default();
            assert_eq!(commands, Vec::<String>::new(), "{}", tree.render());
        }
    }

    #[test]
    fn the_priority_a_switch_works_out_stands_with_the_vlans_that_have_it() {
        let wanted = ConfigTree::parse(
            "spanning-tree vlan 1-9 priority 24576\nspanning-tree vlan 10-11 root primary\n",
            Syntax::Ios,
        );
        let found = ConfigTree::parse(
            "spanning-tree vlan 1-10 priority 24576\nspanning-tree vlan 11 priority 20480\n",
            Syntax::Ios,
        );
        let (now, became) = with_roots(&wanted, &found);
        assert_eq!(now.render(), found.render());
        assert_eq!(
            became,
            [(
                "spanning-tree vlan 10-11 root primary".to_string(),
                "spanning-tree vlan 10 priority 24576, spanning-tree vlan 11 priority 20480"
                    .to_string()
            )]
        );
        // One VLAN without a priority, and nothing is taken for done.
        let found = ConfigTree::parse("spanning-tree vlan 1-10 priority 24576\n", Syntax::Ios);
        assert_eq!(with_roots(&wanted, &found), (wanted.clone(), vec![]));
    }
}
