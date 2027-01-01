//! The headers of a configuration's sections, the way the device writes them.
//!
//! `vlan 0010` is VLAN 10, `line vty 0 15` is the two groups of lines a switch
//! prints, `ip access-list WEB` the list that is there as `ip access-list
//! extended WEB`. Taken for the text it is, each was a section the device does
//! not have: planned as a new one, reported missing after the change, and
//! undone by removing the one that was there.
//!
//! A header is one of three things here: the section the device has, in the
//! device's words; a new one; or refused with the reason, where the device
//! has it as something else and would refuse it, or take it for something
//! nobody asked for. (Interfaces are in [`names`](crate::names).)

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nocturne_drivers::hier::{self, ConfigTree, Node, Syntax};
use nocturne_drivers::ifname::plain_numbers;

use crate::names::quoted;

/// The sections a device has, and those a change has made or taken away so
/// far.
#[derive(Default)]
pub(crate) struct Sections {
    device: String,
    /// By the sections they stand in; no path is the top level.
    within: HashMap<Vec<String>, Within>,
    /// The access lists that are printed as `access-list 101 …`, a line for
    /// each entry.
    numbered: BTreeSet<String>,
}

#[derive(Default)]
struct Within {
    /// By which section it is ([`Said::what`]).
    headers: BTreeMap<String, Vec<Own>>,
    /// By its letters, whatever their case.
    letters: HashMap<String, Vec<String>>,
}

/// A header the device has.
#[derive(Clone)]
struct Own {
    header: String,
    /// [`Said::more`]
    more: String,
}

/// What a header says.
struct Said {
    /// The header with its numbers written the way a device writes them.
    header: String,
    /// Which section it is: the same for every way to say it.
    what: String,
    /// What it says besides.
    more: String,
    /// A header that leaves that out still means this section.
    may_be_left_out: bool,
}

fn is_number(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_ascii_digit())
}

/// Which words of a header are numbers, and not a name made of digits: the
/// pool `ip dhcp pool 010` is not the pool `10`.
fn numbers(words: &[&str]) -> std::ops::Range<usize> {
    let at = match words {
        ["router", "bgp" | "ospf" | "ospfv3" | "eigrp", _, ..]
        | ["ip", "sla", _]
        | ["vpc", "domain", _]
        | ["monitor", "session", _, ..]
        | ["service", "instance", _, ..] => 2,
        ["ipv6", "router", "ospf" | "eigrp", _]
        | ["route-map", _, "permit" | "deny", _]
        | ["crypto", "map", _, _, ..]
        | ["crypto", "isakmp" | "ikev1", "policy", _]
        | ["ip", "access-list", "standard" | "extended", _] => 3,
        ["line", _, _, ..] => return 2..words.len(),
        _ => return 0..0,
    };
    at..at + 1
}

/// The number of an autonomous system, in either way to write it: `65546` is
/// `1.10`.
fn system(word: &str) -> String {
    match word.split_once('.') {
        Some((high, low)) => match (high.parse::<u16>(), low.parse::<u16>()) {
            (Ok(high), Ok(low)) => ((u32::from(high) << 16) | u32::from(low)).to_string(),
            _ => word.to_string(),
        },
        None => word.to_string(),
    }
}

fn said(header: &str) -> Said {
    let mut words: Vec<String> = header.split_whitespace().map(str::to_string).collect();
    let given: Vec<&str> = words.iter().map(String::as_str).collect();
    let numbers = numbers(&given);
    for word in &mut words[numbers] {
        if is_number(word) {
            *word = plain_numbers(word);
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (what, more, may_be_left_out) = match words.as_slice() {
        // A device has one, whatever its number.
        ["router", "bgp", number, rest @ ..] => (
            "router bgp".to_string(),
            [&[system(number).as_str()], rest].concat().join(" "),
            false,
        ),
        ["router", protocol, process, rest @ ..] => (
            format!("router {protocol} {process}"),
            rest.join(" "),
            false,
        ),
        // It has one of these as well: `line con 0`, `line console`.
        ["line", "con" | "console", ..] => ("line console".to_string(), String::new(), true),
        ["ip", "access-list", kind @ ("standard" | "extended"), name] => {
            (format!("ip access-list {name}"), kind.to_string(), true)
        }
        ["ip", "vrf", name] => (format!("vrf {name}"), "ip vrf".to_string(), false),
        ["vrf", form @ ("definition" | "context" | "instance"), name] => {
            (format!("vrf {name}"), format!("vrf {form}"), false)
        }
        // NX-OS prints the type of a map for QoS, and takes it without.
        ["class-map", rest @ ..] => match rest.strip_prefix(&["type", "qos"]).unwrap_or(rest) {
            [kind @ ("match-any" | "match-all"), name] => {
                (format!("class-map {name}"), kind.to_string(), true)
            }
            rest => (format!("class-map {}", rest.join(" ")), String::new(), true),
        },
        ["policy-map", "type", "qos", name] => (format!("policy-map {name}"), String::new(), true),
        ["route-map", name, action @ ("permit" | "deny"), number] if is_number(number) => (
            format!("route-map {name} {number}"),
            action.to_string(),
            false,
        ),
        ["crypto", "map", name, number, rest @ ..] => {
            (format!("crypto map {name} {number}"), rest.join(" "), true)
        }
        ["service", "instance", number, rest @ ..] => {
            (format!("service instance {number}"), rest.join(" "), true)
        }
        // `address-family ipv4 unicast` is printed without its last word by
        // IOS, and with it by NX-OS.
        ["address-family", rest @ ..] => {
            let rest = rest.iter().filter(|word| **word != "unicast").copied();
            let family = rest.collect::<Vec<_>>().join(" ");
            (format!("address-family {family}"), String::new(), true)
        }
        words => (words.join(" "), String::new(), true),
    };
    Said {
        header: words.join(" "),
        what,
        more,
        may_be_left_out,
    }
}

/// Which address family a header opens: `address-family ipv4 unicast` and
/// `address-family ipv4` are one section, and which of the two a device prints
/// is its own business.
pub(crate) fn family(header: &str) -> Option<String> {
    header
        .starts_with("address-family ")
        .then(|| said(header).what)
}

/// `line vty 5 15` → 5 and 15. No device has as many as the numbers read here
/// can count; what is more is a slip, and not a group to reckon with.
fn vty(header: &str) -> Option<(u32, u32)> {
    let mut numbers = header.strip_prefix("line vty ")?.split_whitespace();
    let number = |word: &str| word.parse::<u16>().ok().map(u32::from);
    let first = number(numbers.next()?)?;
    let last = numbers.next().map_or(Some(first), number)?;
    (numbers.next().is_none() && first <= last).then_some((first, last))
}

fn vty_header((first, last): (u32, u32)) -> String {
    if first == last {
        format!("line vty {first}")
    } else {
        format!("line vty {first} {last}")
    }
}

/// `10 , 20 - 30` of `vlan 10 , 20 - 30` in the way a device writes a list.
fn vlans(list: &str) -> Option<String> {
    let list: String = list.split_whitespace().collect();
    list.starts_with(|c: char| c.is_ascii_digit())
        .then(|| hier::parse_vlan_ranges(&list))
        .flatten()
        .map(|vlans| hier::format_vlan_ranges(&vlans.into_iter().collect::<Vec<_>>()))
}

/// The section in which the entries of a numbered access list are edited.
fn numbered_section(number: &str) -> String {
    let kind = hier::numbered_kind(number).unwrap_or("extended");
    format!("ip access-list {kind} {number}")
}

impl Within {
    /// The headers of the sections whose `what` starts with this.
    fn beginning<'a>(&'a self, start: &'a str) -> impl Iterator<Item = &'a Own> {
        self.headers
            .range(start.to_string()..)
            .take_while(move |(what, _)| what.starts_with(start))
            .flat_map(|(_, own)| own)
    }
}

impl Sections {
    pub(crate) fn of(running: &ConfigTree, syntax: Syntax, device: &str) -> Sections {
        fn walk(nodes: &[Node], path: &mut Vec<String>, syntax: Syntax, out: &mut Sections) {
            for node in nodes {
                if node.children.is_empty() && !hier::opens_section(&node.text, syntax) {
                    continue;
                }
                if !(path.is_empty() && node.text.starts_with("interface ")) {
                    out.made(path, &node.text);
                }
                path.push(node.text.clone());
                walk(&node.children, path, syntax, out);
                path.pop();
            }
        }
        let mut sections = Sections {
            device: device.to_string(),
            ..Sections::default()
        };
        if syntax != Syntax::Ios {
            return sections;
        }
        walk(&running.roots, &mut Vec::new(), syntax, &mut sections);
        sections.numbered = running
            .roots
            .iter()
            .filter_map(|node| node.text.strip_prefix("access-list "))
            .filter_map(|list| list.split(' ').next())
            .filter(|number| is_number(number))
            .map(str::to_string)
            .collect();
        sections
    }

    /// The sections there are that are the one `what` names.
    fn there(&self, path: &[String], what: &str) -> &[Own] {
        self.within
            .get(path)
            .and_then(|within| within.headers.get(what))
            .map_or(&[], Vec::as_slice)
    }

    /// A section is there from here on.
    pub(crate) fn made(&mut self, path: &[String], header: &str) {
        let Said { what, more, .. } = said(header);
        let within = self.within.entry(path.to_vec()).or_default();
        let there = within.headers.entry(what).or_default();
        if there.iter().any(|own| own.header == header) {
            return;
        }
        there.push(Own {
            header: header.to_string(),
            more,
        });
        within
            .letters
            .entry(header.to_ascii_lowercase())
            .or_default()
            .push(header.to_string());
    }

    /// And one is not any more, or all the entries of a route map.
    pub(crate) fn gone(&mut self, header: &str) {
        if let Some(number) = header.strip_prefix("access-list ") {
            self.numbered.remove(number);
            return;
        }
        let what = said(header).what;
        let of_it = format!("{what} ");
        if let Some(within) = self.within.get_mut(&Vec::new()) {
            let entries = what.starts_with("route-map ");
            within
                .headers
                .retain(|known, _| *known != what && !(entries && known.starts_with(&of_it)));
        }
    }

    pub(crate) fn has(&self, path: &[String], header: &str) -> bool {
        self.there(path, &said(header).what)
            .iter()
            .any(|own| own.header == header)
    }

    /// The sections `header` enters when it is typed in `path`, the way the
    /// device writes them: one, or the several `line vty 0 15` can be.
    pub(crate) fn header(&self, path: &[String], header: &str) -> Result<Vec<String>, String> {
        if path.is_empty() {
            if let Some(list) = header.strip_prefix("vlan ").and_then(vlans) {
                return Ok(vec![format!("vlan {list}")]);
            }
            if header == "line vty" || header.starts_with("line vty ") {
                return self.lines(header);
            }
            if header.starts_with("route-map ") {
                return self.route_map(header).map(|own| vec![own]);
            }
        }
        match self.own(path, header) {
            Ok(own) => Ok(vec![own]),
            Err(why) => Err(format!("{why}: write that, or remove it first")),
        }
    }

    /// The section that is removed by `no <header>`, without the `no`: in the
    /// device's words, however little of them was given.
    pub(crate) fn removed(&self, header: &str) -> Result<String, String> {
        if let Some(list) = header.strip_prefix("vlan ").and_then(vlans) {
            return Ok(format!("vlan {list}"));
        }
        if header.starts_with("line vty ") {
            let own = self.lines(header)?;
            return match own.as_slice() {
                [one] => Ok(one.clone()),
                several => Err(format!(
                    "`{header}` is {} on `{}`: remove one of them by its own numbers",
                    quoted(several, "and"),
                    self.device
                )),
            };
        }
        let Said {
            header, what, more, ..
        } = said(header);
        if let ["route-map", name, ..] = header.split(' ').collect::<Vec<_>>().as_slice() {
            // Without a number it is the whole map; with one, that entry,
            // whatever it does.
            return match self.there(&[], &what) {
                [entry, ..] => Ok(entry.header.clone()),
                [] if header.split(' ').count() == 3 => Err(format!(
                    "`{header}` does not say which entry of `route-map {name}`: write its number"
                )),
                [] => Ok(header),
            };
        }
        let own = match self.there(&[], &what) {
            [one] if more.is_empty() => one.header.clone(),
            _ => self
                .own(&[], &header)
                .map_err(|why| format!("{why}: write that"))?,
        };
        Ok(match self.printed_as_lines(&own) {
            Some(number) => format!("access-list {number}"),
            None => own,
        })
    }

    /// The one header there is for what `header` says. An error is a clause:
    /// what the device has instead.
    fn own(&self, path: &[String], header: &str) -> Result<String, String> {
        let given = said(header);
        if let Some(number) = given.what.strip_prefix("ip access-list ")
            && self.numbered.contains(number)
            && given.more.is_empty()
        {
            return Ok(numbered_section(number));
        }
        let there = self.there(path, &given.what);
        if there.is_empty() {
            return Ok(given.header);
        }
        let says_the_same = |own: &&Own| {
            own.more == given.more
                || given.may_be_left_out && (given.more.is_empty() || own.more.is_empty())
        };
        if let Some(own) = there
            .iter()
            .find(|own| own.header == given.header)
            .or_else(|| there.iter().find(says_the_same))
        {
            return Ok(own.header.clone());
        }
        // The type of a class map can be changed by naming it again, where
        // the header does not say what the map is for.
        if given.what.starts_with("class-map ")
            && there.iter().all(|own| !own.header.contains(" type "))
        {
            return Ok(given.header);
        }
        let why = if given.what == "router bgp" {
            "a device runs BGP once, for one autonomous system"
        } else if given.what.starts_with("router ") {
            "one process has one header"
        } else if given.what.starts_with("ip access-list ") {
            "one name is one access list"
        } else {
            "one name is one section"
        };
        Err(format!(
            "`{header}` is there on `{}` as `{}`, and {why}",
            self.device, there[0].header
        ))
    }

    /// `line vty 0 15` where the device has `line vty 0 4` and `line vty 5 15`
    /// is the two of them, and a new one for the lines it does not have.
    fn lines(&self, header: &str) -> Result<Vec<String>, String> {
        let there: Vec<&str> = self
            .within
            .get(&Vec::new())
            .into_iter()
            .flat_map(|within| within.beginning("line vty"))
            .map(|own| own.header.as_str())
            .collect();
        let mut groups: Vec<(u32, u32)> = there.iter().filter_map(|own| vty(own)).collect();
        groups.sort_unstable();
        let own: Vec<String> = groups.iter().copied().map(vty_header).collect();
        let Some((first, last)) = vty(&said(header).header) else {
            return if header == "line vty" && !own.is_empty() {
                Err(format!(
                    "`line vty` does not say which lines: `{}` has {}",
                    self.device,
                    quoted(&own, "and")
                ))
            } else {
                Ok(vec![header.to_string()])
            };
        };
        if there.contains(&"line vty") {
            return Err(format!(
                "`{}` has one `line vty` for all of them: write it without numbers",
                self.device
            ));
        }
        let mut out = Vec::new();
        let mut next = first;
        for group in groups
            .iter()
            .filter(|(from, to)| *to >= first && *from <= last)
        {
            if group.0 < first || group.1 > last {
                return Err(format!(
                    "`{header}` would take a part of `{}`, and how `{}` prints the lines once they are set apart cannot be told beforehand. It has {}: write a section for {}",
                    vty_header(*group),
                    self.device,
                    quoted(&own, "and"),
                    if own.len() == 1 {
                        "that"
                    } else {
                        "each you mean"
                    }
                ));
            }
            if next < group.0 {
                out.push(vty_header((next, group.0 - 1)));
            }
            out.push(vty_header(*group));
            next = group.1 + 1;
        }
        if next <= last {
            out.push(vty_header((next, last)));
        }
        Ok(out)
    }

    /// The header of an entry of a route map, by its number. Typed without
    /// one it is the entry there is, and entry 10 where there is none; with
    /// several the device does not know which either.
    fn route_map(&self, header: &str) -> Result<String, String> {
        let given = said(header).header;
        let words: Vec<&str> = given.split(' ').collect();
        let (name, action) = match words.as_slice() {
            ["route-map", name] => (*name, None),
            ["route-map", name, action @ ("permit" | "deny")] => (*name, Some(*action)),
            _ => return Ok(given),
        };
        let of_it = format!("route-map {name} ");
        let mut entries: Vec<(u32, &Own)> = self
            .within
            .get(&Vec::new())
            .into_iter()
            .flat_map(|within| within.beginning(&of_it))
            .filter_map(|own| Some((own.header.rsplit(' ').next()?.parse().ok()?, own)))
            .collect();
        entries.sort_by_key(|(number, _)| *number);
        let written = |action: &str, number: u32| Ok(format!("route-map {name} {action} {number}"));
        match entries.as_slice() {
            [] => written(action.unwrap_or("permit"), 10),
            [(number, own)] => written(action.unwrap_or(&own.more), *number),
            several => {
                let there: Vec<&str> = several.iter().map(|(_, own)| own.header.as_str()).collect();
                Err(format!(
                    "`{header}` does not say which entry: `{}` has {}",
                    self.device,
                    quoted(&there, "and")
                ))
            }
        }
    }

    /// Whether a line of the top level can be read where it stands. An access
    /// list with a number is printed as lines or as a section, and a line of
    /// the one does not say what it does to the other.
    pub(crate) fn line(&self, line: &str) -> Result<(), String> {
        let (removes, said) = match line.strip_prefix("no ") {
            Some(said) => (true, said),
            None => (false, line),
        };
        let Some((number, entry)) = numbered_line(said) else {
            return Ok(());
        };
        let section = self.list(&number);
        if removes && !entry.is_empty() {
            // Cisco, IP Access List Overview, IOS 15M&T: "You cannot delete an
            // entry from a numbered access list; trying to do so will delete
            // the entire access list."
            return Err(format!(
                "`{line}` takes the whole of access list {number} away, and not only that entry. Write `{}` and in it `no {entry}`",
                section.unwrap_or(&numbered_section(&number))
            ));
        }
        match section {
            Some(section) if !entry.is_empty() => Err(format!(
                "`{}` has access list {number} as `{section}`. Write that, and in it `{entry}`",
                self.device
            )),
            _ => Ok(()),
        }
    }

    /// The section the device has the access list of this number as.
    pub(crate) fn list(&self, number: &str) -> Option<&str> {
        self.there(&[], &format!("ip access-list {number}"))
            .first()
            .map(|own| own.header.as_str())
    }

    /// The number of the access list this header opens, where the device
    /// prints that list as lines and not as a section.
    pub(crate) fn printed_as_lines(&self, header: &str) -> Option<&str> {
        let what = said(header).what;
        let number = what.strip_prefix("ip access-list ")?;
        self.numbered.get(number).map(String::as_str)
    }

    /// The section that is there in the same words with other capitals, where
    /// none is in these.
    pub(crate) fn nearly(&self, path: &[String], header: &str) -> Option<&str> {
        let alike = self
            .within
            .get(path)?
            .letters
            .get(&header.to_ascii_lowercase())?;
        alike
            .iter()
            .all(|own| own != header)
            .then(|| alike[0].as_str())
    }

    pub(crate) fn device(&self) -> &str {
        &self.device
    }
}

/// `access-list 101 permit ip any any` → `101` and the entry; the entry is
/// empty where the line names the list alone.
pub(crate) fn numbered_line(line: &str) -> Option<(String, String)> {
    let mut words = line.strip_prefix("access-list ")?.split_whitespace();
    let number = words.next().filter(|word| is_number(word))?;
    Some((plain_numbers(number), words.collect::<Vec<_>>().join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNNING: &str = "\
hostname R1
vlan 10
 name users
vrf definition RED
 rd 65001:1
 address-family ipv4
 exit-address-family
class-map match-any VOICE
 match dscp ef
policy-map WAN
 class VOICE
  priority percent 10
router ospf 1
 network 10.0.0.0 0.0.0.255 area 0
router ospf 2 vrf RED
 network 10.1.0.0 0.0.0.255 area 0
router bgp 65546
 address-family ipv4
  neighbor 10.0.0.2 activate
 exit-address-family
ip access-list extended WEB
 permit tcp any any eq www
ip access-list standard ADMINS
 permit 10.0.0.0 0.0.0.255
ip access-list extended 120
 permit ip any any
access-list 101 permit ip any any
access-list 10 permit 10.0.0.0 0.0.0.255
route-map ONE permit 10
route-map TWO permit 100
route-map TWO deny 20
crypto map VPN 10 ipsec-isakmp
 set peer 192.0.2.1
ip dhcp pool 010
 network 10.0.0.0 255.255.255.0
line con 0
line vty 0 4
 transport input ssh
line vty 5 15
 transport input none
";

    fn sections() -> Sections {
        Sections::of(&ConfigTree::parse(RUNNING, Syntax::Ios), Syntax::Ios, "R1")
    }

    #[test]
    fn a_header_in_other_words_is_the_section_the_device_has() {
        let sections = sections();
        for (given, own) in [
            ("vlan 0010", "vlan 10"),
            ("vlan 10 , 20 - 22", "vlan 10,20-22"),
            ("router ospf 01", "router ospf 1"),
            ("router bgp 1.10", "router bgp 65546"),
            ("line console 0", "line con 0"),
            ("line con 0", "line con 0"),
            ("line vty 5 15", "line vty 5 15"),
            ("line vty 00 04", "line vty 0 4"),
            ("ip access-list WEB", "ip access-list extended WEB"),
            (
                "ip access-list extended 0101",
                "ip access-list extended 101",
            ),
            ("ip access-list 101", "ip access-list extended 101"),
            ("ip access-list 10", "ip access-list standard 10"),
            ("ip access-list 120", "ip access-list extended 120"),
            ("class-map VOICE", "class-map match-any VOICE"),
            ("route-map ONE", "route-map ONE permit 10"),
            ("route-map ONE permit", "route-map ONE permit 10"),
            ("route-map ONE permit 010", "route-map ONE permit 10"),
            ("crypto map VPN 10", "crypto map VPN 10 ipsec-isakmp"),
            // New ones, and a name that is made of digits.
            ("route-map NEW", "route-map NEW permit 10"),
            ("route-map NEW deny", "route-map NEW deny 10"),
            ("vlan 020", "vlan 20"),
            ("ip dhcp pool 010", "ip dhcp pool 010"),
            ("ip dhcp pool 10", "ip dhcp pool 10"),
            ("class-map match-all VOICE", "class-map match-all VOICE"),
        ] {
            assert_eq!(
                sections.header(&[], given),
                Ok(vec![own.to_string()]),
                "{given}"
            );
        }
        let bgp = ["router bgp 65546".to_string()];
        assert_eq!(
            sections.header(&bgp, "address-family ipv4 unicast"),
            Ok(vec!["address-family ipv4".to_string()])
        );
        assert_eq!(
            sections.header(&bgp, "address-family ipv6 unicast"),
            Ok(vec!["address-family ipv6 unicast".to_string()])
        );
    }

    #[test]
    fn the_terminal_lines_are_the_groups_the_device_has() {
        let sections = sections();
        let lines = |header: &str| sections.header(&[], header);
        let own = |lines: &[&str]| Ok(lines.iter().map(|line| line.to_string()).collect());
        assert_eq!(
            lines("line vty 0 15"),
            own(&["line vty 0 4", "line vty 5 15"])
        );
        assert_eq!(
            lines("line vty 0 20"),
            own(&["line vty 0 4", "line vty 5 15", "line vty 16 20"])
        );
        assert_eq!(lines("line vty 16 16"), own(&["line vty 16"]));
        for part in ["line vty 0 2", "line vty 3 10", "line vty 4"] {
            let why = lines(part).expect_err(part);
            assert!(why.contains("a part of `line vty 0 4`"), "{part}: {why}");
        }
        let why = lines("line vty").expect_err("which lines");
        assert!(why.contains("`line vty 0 4` and `line vty 5 15`"), "{why}");

        let one = Sections::of(
            &ConfigTree::parse("line console\nline vty\n", Syntax::Ios),
            Syntax::Ios,
            "NX1",
        );
        assert_eq!(one.header(&[], "line con 0"), own(&["line console"]));
        assert_eq!(one.header(&[], "line vty"), own(&["line vty"]));
        let why = one.header(&[], "line vty 0 4").expect_err("no numbers");
        assert!(why.contains("without numbers"), "{why}");

        // Lines between two groups, which the device does not show, are typed
        // like all the others: left out, they would keep their old password.
        let apart = Sections::of(
            &ConfigTree::parse(
                "line vty 0 4\n login local\nline vty 10 15\n login local\n",
                Syntax::Ios,
            ),
            Syntax::Ios,
            "R1",
        );
        assert_eq!(
            apart.header(&[], "line vty 0 15"),
            own(&["line vty 0 4", "line vty 5 9", "line vty 10 15"])
        );
    }

    #[test]
    fn a_header_the_device_has_as_something_else_is_refused_with_that() {
        let sections = sections();
        for (given, own) in [
            ("router ospf 2", "`router ospf 2 vrf RED`"),
            ("router ospf 1 vrf RED", "`router ospf 1`"),
            ("router bgp 65001", "`router bgp 65546`"),
            (
                "ip access-list standard WEB",
                "`ip access-list extended WEB`",
            ),
            ("ip vrf RED", "`vrf definition RED`"),
            ("crypto map VPN 10 gdoi", "`crypto map VPN 10 ipsec-isakmp`"),
            (
                "route-map TWO",
                "`route-map TWO deny 20` and `route-map TWO permit 100`",
            ),
        ] {
            let why = sections.header(&[], given).expect_err(given);
            assert!(why.contains(own), "{given}: {why}");
        }
    }

    #[test]
    fn a_section_is_removed_by_the_name_the_device_has_for_it() {
        let sections = sections();
        for (given, own) in [
            ("vlan 0010", "vlan 10"),
            ("router ospf 01", "router ospf 1"),
            // It takes less to say which one goes than to make it.
            ("router ospf 2", "router ospf 2 vrf RED"),
            ("ip access-list WEB", "ip access-list extended WEB"),
            // The device has it as lines, which one line removes.
            ("ip access-list extended 101", "access-list 101"),
            ("ip access-list extended 120", "ip access-list extended 120"),
            ("route-map TWO", "route-map TWO"),
            ("route-map TWO permit 20", "route-map TWO deny 20"),
            ("line vty 5 15", "line vty 5 15"),
            // What is not there is not found.
            ("router ospf 9", "router ospf 9"),
        ] {
            assert_eq!(sections.removed(given), Ok(own.to_string()), "{given}");
        }
        for given in [
            "line vty 0 15",
            "router bgp 65001",
            "ip access-list standard WEB",
            "route-map TWO permit",
        ] {
            assert!(sections.removed(given).is_err(), "{given}");
        }
    }

    #[test]
    fn an_entry_of_a_numbered_list_is_not_removed_with_the_whole_of_it() {
        let sections = sections();
        let why = sections
            .line("no access-list 101 permit ip any any")
            .expect_err("the whole list");
        assert!(
            why.contains("`ip access-list extended 101`") && why.contains("`no permit ip any any`"),
            "{why}"
        );
        let why = sections
            .line("access-list 120 deny ip any any")
            .expect_err("a section");
        assert!(why.contains("`ip access-list extended 120`"), "{why}");
        for line in [
            "access-list 101 deny ip any any",
            "access-list 11 permit any",
            "no access-list 101",
            "ip route 0.0.0.0 0.0.0.0 10.0.0.1",
        ] {
            assert_eq!(sections.line(line), Ok(()), "{line}");
        }
        assert_eq!(sections.list("120"), Some("ip access-list extended 120"));
        assert_eq!(sections.list("101"), None);
        assert_eq!(
            sections.printed_as_lines("ip access-list extended 101"),
            Some("101")
        );
        assert_eq!(
            sections.printed_as_lines("ip access-list extended 120"),
            None
        );
    }

    #[test]
    fn what_a_change_did_to_a_section_counts_for_its_next_lines() {
        let mut sections = sections();
        sections.gone("router bgp 65546");
        assert_eq!(
            sections.header(&[], "router bgp 65001"),
            Ok(vec!["router bgp 65001".to_string()])
        );
        sections.made(&[], "router bgp 65001");
        assert!(sections.header(&[], "router bgp 65002").is_err());
        sections.gone("route-map TWO");
        assert_eq!(
            sections.header(&[], "route-map TWO"),
            Ok(vec!["route-map TWO permit 10".to_string()])
        );
        // Capitals tell names apart, and that is said.
        assert_eq!(
            sections.nearly(&[], "ip access-list extended web"),
            Some("ip access-list extended WEB")
        );
        assert_eq!(sections.nearly(&[], "ip access-list extended WEB"), None);
        assert_eq!(sections.nearly(&[], "ip access-list extended NEW"), None);
    }

    #[test]
    fn an_address_family_is_the_same_with_and_without_unicast() {
        for (one, other, same) in [
            ("address-family ipv4 unicast", "address-family ipv4", true),
            (
                "address-family ipv4 unicast vrf RED",
                "address-family ipv4 vrf RED",
                true,
            ),
            ("address-family ipv4", "address-family ipv6", false),
            (
                "address-family ipv4 multicast",
                "address-family ipv4",
                false,
            ),
        ] {
            assert_eq!(family(one) == family(other), same, "{one}, {other}");
        }
        assert_eq!(family("neighbor 10.0.0.1"), None);
    }
}
