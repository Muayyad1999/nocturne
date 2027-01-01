//! What two devices have to differ in: their own names and addresses.
//!
//! Whoever lays two devices side by side asks why one of them behaves
//! differently. The answer drowns in lines that differ only because these are
//! two devices: the host name, the management address, the description that
//! names the other end of the cable. This module sets those lines aside.
//!
//! It must never set aside a difference that means something, so it is strict:
//!
//! * A line counts as the devices' own only when nothing else in it differs.
//! * A name stands for a name in the same role. "to SW2" on SW1 and "to SW1" on
//!   SW2 say the same thing; "to SW1" on SW1 and "to SW1" on SW2 do not.
//! * An address counts only where the two cannot be equal: two interface
//!   addresses in one network, or two addresses of a single host (a loopback).
//!   The same VLAN with an address in another network is what somebody
//!   compares two switches to find, and stays where it can be seen.
//! * What the two texts have in common is never touched. Lines are set aside
//!   among those that differ, not before the comparison, so that hiding names
//!   cannot make a difference where there was none.
//!
//! What was set aside is returned with the comparison: it is counted, and can
//! be looked at.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::LazyLock;

use nocturne_app::{App, collect, inventory};
use nocturne_drivers::hier::{self, DiffLine, TextDiff};
use nocturne_drivers::model::{Interface, Kind as Collected};
use regex::Regex;
use serde::Serialize;

use crate::outline::Outline;
use crate::scope::Target;

/// Two lines that say the same once each device's own name and addresses are set aside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OwnLine {
    pub old_line: usize,
    pub new_line: usize,
    pub old: String,
    pub new: String,
}

/// What was taken for one device's own, so that a person can tell why a line
/// was set aside and why another was not.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Identity {
    /// Longest first: the longer one is looked for before the one inside it.
    pub names: Vec<String>,
    /// With prefix length, as they stand on its interfaces.
    pub addresses: Vec<String>,
    #[serde(skip)]
    by_address: BTreeMap<IpAddr, u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Own {
    /// In the order of the first device's configuration. They are neither
    /// among the added nor among the removed lines.
    pub lines: Vec<OwnLine>,
    pub a: Identity,
    pub b: Identity,
}

/// An address with its mask or prefix length, the way every configuration
/// language here writes the address of an interface: after the word `address`.
static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\baddress[ =]\s*(?P<ip>[0-9a-f.:]+)(?:/(?P<length>\d{1,3})|\s+(?P<mask>\d+\.\d+\.\d+\.\d+))",
    )
    .expect("address pattern")
});

/// A line, or the block around it, that is about an interface.
static OF_INTERFACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\binterfaces?\b|^vlan ").expect("interface pattern"));

/// Whether `length` says that the network holds this one address and no other.
fn single(address: IpAddr, length: u8) -> bool {
    length >= if address.is_ipv4() { 32 } else { 128 }
}

/// The network an address lies in, as a number.
fn network(address: IpAddr, length: u8) -> u128 {
    let (bits, width) = match address {
        IpAddr::V4(v4) => (u128::from(u32::from(v4)), 32),
        IpAddr::V6(v6) => (u128::from(v6), 128),
    };
    let host = width - u32::from(length).min(width);
    // A shift by the whole width is no shift at all to the processor.
    if host >= 128 { 0 } else { bits >> host << host }
}

/// The prefix length a dotted mask stands for, if it is one.
fn mask_length(mask: &str) -> Option<u8> {
    let bits = u32::from(mask.parse::<std::net::Ipv4Addr>().ok()?);
    (bits.leading_ones() + bits.trailing_zeros() >= 32).then_some(bits.leading_ones() as u8)
}

/// The addresses a configuration puts on the device's interfaces.
fn assigned(outline: &Outline) -> Vec<(IpAddr, u8)> {
    let mut found = Vec::new();
    for (index, line) in outline.lines.iter().enumerate() {
        let Some(caps) = ASSIGNED.captures(&line.text) else {
            continue;
        };
        // A peer's address has the same shape (`crypto isakmp key … address`,
        // an address list). Only what stands on an interface is the device's own.
        let on_interface = OF_INTERFACE.is_match(&line.text)
            || outline
                .path(index)
                .iter()
                .any(|section| OF_INTERFACE.is_match(section));
        if !on_interface {
            continue;
        }
        let length = match (caps.name("length"), caps.name("mask")) {
            (Some(length), _) => length.as_str().parse().ok(),
            (_, Some(mask)) => mask_length(mask.as_str()),
            _ => None,
        };
        if let (Ok(address), Some(length)) = (caps["ip"].parse::<IpAddr>(), length) {
            found.push((address, length));
        }
    }
    found
}

impl Identity {
    /// The names a device goes by and the addresses it has: those in the
    /// configuration that is compared, and those collected from it.
    pub(crate) fn of(app: &App, target: Option<&Target>, outline: &Outline) -> Identity {
        let mut names: Vec<String> = Vec::new();
        let mut addresses = assigned(outline);
        if let Some(target) = target {
            let device = &target.device;
            names.push(device.name.clone());
            // A lab names its devices "lab/router"; the router knows only its own part.
            names.extend(device.name.rsplit('/').next().map(str::to_string));
            if let Ok(state) = inventory::state_of(app, &device.id)
                && let Some(facts) = state.facts
            {
                names.push(facts.hostname);
            }
            if let Ok(Some(stored)) = collect::latest(app, &device.id, Collected::Interfaces) {
                for interface in stored.typed::<Interface>() {
                    for address in interface.ipv4.iter().chain(&interface.ipv6) {
                        let Some((ip, length)) = address.split_once('/') else {
                            continue;
                        };
                        if let (Ok(ip), Ok(length)) = (ip.parse(), length.parse()) {
                            addresses.push((ip, length));
                        }
                    }
                }
            }
        }
        Identity::new(names, addresses)
    }

    fn new(names: Vec<String>, addresses: Vec<(IpAddr, u8)>) -> Identity {
        let mut own: Vec<String> = Vec::new();
        for name in names {
            let name = name.trim().to_string();
            // A device called "7" would make every 7 of its configuration a name.
            let telling = name.chars().count() > 1 && name.chars().any(char::is_alphabetic);
            if telling && !own.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
                own.push(name);
            }
        }
        own.sort_by_key(|name| std::cmp::Reverse(name.len()));
        let mut by_address: BTreeMap<IpAddr, u8> = BTreeMap::new();
        for (address, length) in addresses {
            // The network itself is nobody's address, and neither is 0.0.0.0.
            let is_network = !single(address, length)
                && length < if address.is_ipv4() { 31 } else { 127 }
                && network(address, length) == network(address, u8::MAX);
            if !address.is_unspecified() && !is_network {
                by_address.entry(address).or_insert(length);
            }
        }
        Identity {
            names: own,
            addresses: by_address
                .iter()
                .map(|(address, length)| format!("{address}/{length}"))
                .collect(),
            by_address,
        }
    }

    /// The name of this device at the start of `rest`, as long as it is there.
    fn name_at(&self, rest: &str) -> Option<usize> {
        self.names
            .iter()
            .find(|name| {
                rest.get(..name.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(name))
                    && !rest[name.len()..].starts_with(is_word)
            })
            .map(String::len)
    }

    /// What stands for one of this device's addresses: its network, because
    /// only two addresses of one network have to differ.
    fn stand_in(&self, address: IpAddr) -> Option<String> {
        let length = *self.by_address.get(&address)?;
        Some(if single(address, length) {
            "host".to_string()
        } else {
            format!("{:x}/{length}", network(address, length))
        })
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `line` with the names and addresses of the device it is from, and those of
/// the device it is compared with, replaced by what they stand for.
fn masked(line: &str, own: &Identity, other: &Identity) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    let mut previous: Option<char> = None;
    while let Some(c) = line[at..].chars().next() {
        let rest = &line[at..];
        if !previous.is_some_and(is_word) {
            // Private-use characters, so that no configuration can contain a stand-in.
            // The longer name is the one that stands here: on "core", a line that
            // says "core-2" names the other device and not this one.
            let (mine, theirs) = (own.name_at(rest), other.name_at(rest));
            if let Some(length) = mine.max(theirs) {
                out.push_str(if mine >= theirs {
                    "\u{E000}name\u{E001}"
                } else {
                    "\u{E000}other name\u{E001}"
                });
                at += length;
                previous = Some('\u{E001}');
                continue;
            }
            let run: &str = &rest[..rest
                .find(|c: char| !(c.is_ascii_hexdigit() || c == '.' || c == ':'))
                .unwrap_or(rest.len())];
            // `address 10.0.0.1:` and "at 10.0.0.1." end a sentence, not an address.
            let word = run.trim_end_matches(['.', ':']);
            let stand_in = word.parse::<IpAddr>().ok().and_then(|address| {
                own.stand_in(address)
                    .map(|network| format!("\u{E000}address in {network}\u{E001}"))
                    .or_else(|| {
                        other
                            .stand_in(address)
                            .map(|network| format!("\u{E000}other address in {network}\u{E001}"))
                    })
            });
            if let Some(stand_in) = stand_in {
                out.push_str(&stand_in);
                at += word.len();
                previous = Some('\u{E001}');
                continue;
            }
        }
        out.push(c);
        previous = Some(c);
        at += c.len_utf8();
    }
    out
}

/// Take the lines that differ only in the devices' own names and addresses out
/// of the differences. `diff` holds every line of both texts; so does what is
/// returned, with the lines that were set aside as unchanged ones.
pub(crate) fn set_aside(diff: TextDiff, a: Identity, b: Identity) -> (TextDiff, Own) {
    let mut lines: Vec<DiffLine> = Vec::with_capacity(diff.lines.len());
    let mut own: Vec<OwnLine> = Vec::new();
    let mut removed: Vec<DiffLine> = Vec::new();
    let mut added: Vec<DiffLine> = Vec::new();
    for line in diff.lines {
        match line.tag.as_str() {
            "-" => removed.push(line),
            "+" => added.push(line),
            _ => {
                settle(&mut removed, &mut added, &a, &b, &mut lines, &mut own);
                lines.push(line);
            }
        }
    }
    settle(&mut removed, &mut added, &a, &b, &mut lines, &mut own);
    let count = |tag: &str| lines.iter().filter(|line| line.tag == tag).count();
    let diff = TextDiff {
        added: count("+"),
        removed: count("-"),
        lines,
    };
    (diff, Own { lines: own, a, b })
}

/// One stretch of differing lines: pair up those that say the same.
fn settle(
    removed: &mut Vec<DiffLine>,
    added: &mut Vec<DiffLine>,
    a: &Identity,
    b: &Identity,
    lines: &mut Vec<DiffLine>,
    own: &mut Vec<OwnLine>,
) {
    let (old, new) = (std::mem::take(removed), std::mem::take(added));
    if old.is_empty() || new.is_empty() {
        lines.extend(old);
        lines.extend(new);
        return;
    }
    let text = |side: &[DiffLine], of: &Identity, other: &Identity| -> String {
        side.iter()
            .map(|line| masked(&line.text, of, other) + "\n")
            .collect()
    };
    for line in hier::text_diff(&text(&old, a, b), &text(&new, b, a), None).lines {
        let from =
            |side: &[DiffLine], no: Option<usize>| no.and_then(|no| side.get(no - 1).cloned());
        match (from(&old, line.old_line), from(&new, line.new_line)) {
            (Some(left), Some(right)) => {
                let (old_line, new_line) = (left.old_line, right.new_line);
                if left.text != right.text {
                    own.push(OwnLine {
                        old_line: old_line.unwrap_or_default(),
                        new_line: new_line.unwrap_or_default(),
                        old: left.text.clone(),
                        new: right.text,
                    });
                }
                lines.push(DiffLine {
                    tag: " ".into(),
                    text: left.text,
                    old_line,
                    new_line,
                });
            }
            (Some(left), None) => lines.push(left),
            (None, Some(right)) => lines.push(right),
            (None, None) => {}
        }
    }
}

/// Keep `context` unchanged lines around each change, as `hier::text_diff` does.
pub(crate) fn fold(diff: TextDiff, context: usize) -> TextDiff {
    // How far each line is from the change before it and from the one after it.
    let mut keep = vec![false; diff.lines.len()];
    let mut mark = |indices: &mut dyn Iterator<Item = usize>| {
        let mut distance = usize::MAX;
        for index in indices {
            distance = if diff.lines[index].tag == " " {
                distance.saturating_add(1)
            } else {
                0
            };
            keep[index] |= distance <= context;
        }
    };
    mark(&mut (0..diff.lines.len()));
    mark(&mut (0..diff.lines.len()).rev());
    let mut lines: Vec<DiffLine> = Vec::new();
    let mut gap = false;
    for (line, keep) in diff.lines.into_iter().zip(keep) {
        if !keep {
            gap = true;
            continue;
        }
        if gap && !lines.is_empty() {
            lines.push(DiffLine {
                tag: "@".into(),
                text: "…".into(),
                old_line: None,
                new_line: None,
            });
        }
        gap = false;
        lines.push(line);
    }
    TextDiff { lines, ..diff }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nocturne_drivers::hier::Syntax;
    use pretty_assertions::assert_eq;

    fn identity(names: &[&str], addresses: &[&str]) -> Identity {
        Identity::new(
            names.iter().map(|name| name.to_string()).collect(),
            addresses
                .iter()
                .map(|address| {
                    let (ip, length) = address.split_once('/').unwrap();
                    (ip.parse().unwrap(), length.parse().unwrap())
                })
                .collect(),
        )
    }

    /// The lines that still differ, and the pairs that were set aside.
    fn compared(
        old: &str,
        new: &str,
        a: Identity,
        b: Identity,
    ) -> (Vec<String>, Vec<(String, String)>) {
        let (diff, own) = set_aside(hier::text_diff(old, new, None), a, b);
        let left = diff
            .lines
            .iter()
            .filter(|line| line.tag != " ")
            .map(|line| format!("{}{}", line.tag, line.text))
            .collect::<Vec<_>>();
        assert_eq!(
            left.iter().filter(|line| line.starts_with('+')).count(),
            diff.added
        );
        assert_eq!(
            left.iter().filter(|line| line.starts_with('-')).count(),
            diff.removed
        );
        let own = own
            .lines
            .into_iter()
            .map(|line| (line.old, line.new))
            .collect();
        (left, own)
    }

    /// `10.0.5.0/24` on an interface is how some print the network it is in. A
    /// route to it is not a line about the device itself.
    #[test]
    fn a_network_is_nobodys_own_address() {
        let of = |addresses: &[&str]| identity(&["SW1"], addresses).addresses;
        assert_eq!(
            of(&["10.0.5.0/24", "0.0.0.0/0", "10.0.5.1/24"]),
            ["10.0.5.1/24"]
        );
        // Where two share a link, and where there is one alone, all of them are addresses.
        assert_eq!(
            of(&["10.0.6.0/31", "10.0.7.0/32", "2001:db8::/127"]),
            ["10.0.6.0/31", "10.0.7.0/32", "2001:db8::/127"]
        );
        assert!(of(&["2001:db8::/64"]).is_empty());
    }

    #[test]
    fn names_and_addresses_that_must_differ_are_set_aside() {
        let (left, own) = compared(
            "hostname SW1\ninterface Vlan99\n ip address 10.0.99.11 255.255.255.0\ninterface Loopback0\n ip address 1.1.1.1 255.255.255.255\ninterface Gi0/1\n description to SW2 Gi0/1\n switchport access vlan 10\n",
            "hostname SW2\ninterface Vlan99\n ip address 10.0.99.12 255.255.255.0\ninterface Loopback0\n ip address 2.2.2.2 255.255.255.255\ninterface Gi0/1\n description to SW1 Gi0/1\n switchport access vlan 20\n",
            identity(&["SW1"], &["10.0.99.11/24", "1.1.1.1/32"]),
            identity(&["SW2"], &["10.0.99.12/24", "2.2.2.2/32"]),
        );
        assert_eq!(
            left,
            ["- switchport access vlan 10", "+ switchport access vlan 20"]
        );
        assert_eq!(
            own,
            [
                ("hostname SW1".to_string(), "hostname SW2".to_string()),
                (
                    " ip address 10.0.99.11 255.255.255.0".into(),
                    " ip address 10.0.99.12 255.255.255.0".into()
                ),
                (
                    " ip address 1.1.1.1 255.255.255.255".into(),
                    " ip address 2.2.2.2 255.255.255.255".into()
                ),
                (
                    " description to SW2 Gi0/1".into(),
                    " description to SW1 Gi0/1".into()
                ),
            ]
        );
    }

    #[test]
    fn an_address_in_another_network_stays_a_difference() {
        // The two VLAN interfaces were given each other's network: the fault
        // somebody compares two switches to find.
        let (left, own) = compared(
            "interface Vlan10\n ip address 10.0.10.1 255.255.255.0\n",
            "interface Vlan10\n ip address 10.0.20.2 255.255.255.0\n",
            identity(&["SW1"], &["10.0.10.1/24", "10.0.20.1/24"]),
            identity(&["SW2"], &["10.0.10.2/24", "10.0.20.2/24"]),
        );
        assert_eq!(left.len(), 2);
        assert!(own.is_empty());
        // Another mask on the same network is a difference too.
        let (left, own) = compared(
            " ip address 10.0.10.1 255.255.255.0\n",
            " ip address 10.0.10.2 255.255.0.0\n",
            identity(&["SW1"], &["10.0.10.1/24"]),
            identity(&["SW2"], &["10.0.10.2/16"]),
        );
        assert_eq!((left.len(), own.len()), (2, 0));
        // And where the line does not say the mask, and both networks begin alike.
        let (left, own) = compared(
            "logging source-address 10.0.0.1\n",
            "logging source-address 10.0.0.2\n",
            identity(&["SW1"], &["10.0.0.1/24"]),
            identity(&["SW2"], &["10.0.0.2/16"]),
        );
        assert_eq!((left.len(), own.len()), (2, 0));
    }

    #[test]
    fn a_line_that_differs_in_anything_else_is_not_the_devices_own() {
        let (left, own) = compared(
            "description SW1 uplink old\nntp server 192.0.2.1\n",
            "description SW2 uplink new\nntp server 192.0.2.2\n",
            identity(&["SW1"], &["10.0.0.1/24"]),
            identity(&["SW2"], &["10.0.0.2/24"]),
        );
        assert_eq!(
            (left.len(), own.len()),
            (4, 0),
            "an address nobody has is no own address"
        );
    }

    #[test]
    fn a_name_in_the_wrong_role_is_a_difference() {
        // Both descriptions name the first device, by its host name and by the name it
        // has in the inventory: "to SW1" on SW1 itself is a mistake somebody looks for.
        let two_names = || {
            (
                identity(&["SW1", "access-sw-1"], &[]),
                identity(&["SW2", "access-sw-2"], &[]),
            )
        };
        let (a, b) = two_names();
        let (left, own) = compared("description to SW1\n", "description to access-sw-1\n", a, b);
        assert_eq!((left.len(), own.len()), (2, 0));
        // Each naming the other, by whichever of its names, is what must differ.
        let (a, b) = two_names();
        let (left, own) = compared("description to access-sw-2\n", "description to SW1\n", a, b);
        assert_eq!((left.len(), own.len()), (0, 1));
        let (left, own) = compared(
            "description link to SW2\n",
            "description link to SW2\nsnmp-server location SW2\n",
            identity(&["SW1"], &[]),
            identity(&["SW2"], &[]),
        );
        assert_eq!(left, ["+snmp-server location SW2"]);
        assert!(
            own.is_empty(),
            "a line both have is not a difference to set aside"
        );
    }

    #[test]
    fn a_name_inside_another_word_is_not_that_name() {
        let (left, own) = compared(
            "description SW10 desk\nvlan 7\n",
            "description SW20 desk\nvlan 8\n",
            identity(&["SW1", "7"], &[]),
            identity(&["SW2", "8"], &[]),
        );
        assert_eq!((left.len(), own.len()), (4, 0));
        // Case aside, and next to punctuation, it is.
        let (left, own) = compared(
            "domain sw1.example.net, id=SW1\n",
            "domain sw2.example.net, id=SW2\n",
            identity(&["SW1"], &[]),
            identity(&["SW2"], &[]),
        );
        assert_eq!((left.len(), own.len()), (0, 1));
    }

    #[test]
    fn a_name_that_begins_like_the_other_is_told_apart_from_it() {
        let pair = || (identity(&["core"], &[]), identity(&["core-2"], &[]));
        let (a, b) = pair();
        let (left, own) = compared("description to core-2\n", "description to core\n", a, b);
        assert_eq!((left.len(), own.len()), (0, 1));
        let (a, b) = pair();
        let (left, own) = compared("hostname core\n", "hostname core-2\n", a, b);
        assert_eq!((left.len(), own.len()), (0, 1));
    }

    #[test]
    fn a_neighbour_statement_points_at_the_other_device() {
        let (left, own) = compared(
            "neighbor 10.0.12.2 remote-as 65000\nneighbor 10.0.12.2 weight 10\n",
            "neighbor 10.0.12.1 remote-as 65000\nneighbor 10.0.12.1 weight 20\n",
            identity(&["R1"], &["10.0.12.1/30"]),
            identity(&["R2"], &["10.0.12.2/30"]),
        );
        assert_eq!(own.len(), 1);
        assert_eq!(
            left,
            [
                "-neighbor 10.0.12.2 weight 10",
                "+neighbor 10.0.12.1 weight 20"
            ]
        );
    }

    #[test]
    fn the_devices_own_addresses_are_read_in_every_notation() {
        let read = |text: &str, syntax: Syntax| -> Vec<String> {
            Identity::new(Vec::new(), assigned(&Outline::parse(text, syntax))).addresses
        };
        assert_eq!(
            read(
                "interface Vlan10\n ip address 10.0.10.1 255.255.255.0\n ip address 10.0.11.1 255.255.255.0 secondary\n ipv6 address 2001:db8::1/64\ninterface Gi0/1\n ip address dhcp\n!\ncrypto isakmp key x address 203.0.113.9 255.255.255.255\nip route 10.9.0.0 255.255.0.0 10.0.10.254\n",
                Syntax::Ios
            ),
            ["10.0.10.1/24", "10.0.11.1/24", "2001:db8::1/64"],
            "a peer's address is not the device's own"
        );
        assert_eq!(
            read(
                "/ip address\nadd address=192.168.88.1/24 interface=bridge network=192.168.88.0\n/ip firewall address-list\nadd address=10.9.9.9/32 list=blocked\n",
                Syntax::Routeros
            ),
            ["192.168.88.1/24"]
        );
        assert_eq!(
            read(
                "set interfaces ge-0/0/0 unit 0 family inet address 10.0.0.1/31\nset interfaces lo0 unit 0 family inet address 1.1.1.1/32\n",
                Syntax::Set
            ),
            ["1.1.1.1/32", "10.0.0.1/31"]
        );
    }

    #[test]
    fn folding_keeps_the_same_lines_as_the_engine() {
        let old: String = (1..=60).map(|n| format!("line {n}\n")).collect();
        let new = old
            .replace("line 5\n", "line five\n")
            .replace("line 9\n", "")
            .replace("line 40\n", "line 40\nline 40b\n");
        for context in [0, 1, 3, 7, 100] {
            assert_eq!(
                fold(hier::text_diff(&old, &new, None), context),
                hier::text_diff(&old, &new, Some(context)),
                "context {context}"
            );
        }
    }

    #[test]
    fn a_name_in_another_script_does_not_break_a_line_apart() {
        let (left, own) = compared(
            "description مكتب SW1 الطابق\n",
            "description مكتب SW2 الطابق\n",
            identity(&["SW1", "مكتب-1"], &[]),
            identity(&["SW2", "مكتب-2"], &[]),
        );
        assert_eq!((left.len(), own.len()), (0, 1));
    }
}
