//! Names the way the device writes them.
//!
//! A device takes `interface fa0/1` and `interface vlan 99`, and writes
//! `interface FastEthernet0/1` and `interface Vlan99`. The prediction, the
//! protected resources, the way back and the check afterwards all go by the
//! text of a line, so a name in it has to be the one the device writes before
//! any of them sees it: another spelling was a section of its own beside the
//! real one, reported missing after the change and undone with `default
//! interface fa0/1`, which empties the port, or `no interface vlan 99`, which
//! deletes the interface the switch is managed through.
//!
//! The first choice is the name the configuration holds. An interface it does
//! not hold is written the way the device writes the others of its kind, then
//! the way its device type says (`config.interface_kinds`), then in the long
//! form. What a name means is never guessed: one that can be two interfaces
//! is refused with both.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::OnceLock;

use nocturne_drivers::hier::{ConfigTree, Node};
use nocturne_drivers::ifname::{self, Header};
use nocturne_drivers::profile::{InterfaceNames, Platform};

/// The interfaces of a device, and how it writes their names.
#[derive(Default)]
pub(crate) struct Names<'a> {
    /// What the device is called, for what is said about it.
    device: String,
    running: Option<&'a ConfigTree>,
    /// Its lines that name an interface, by [`ifname::line_key`]: made when
    /// the first such line is asked for.
    lines: OnceLock<HashMap<String, &'a str>>,
    /// By [`ifname::key`].
    interfaces: BTreeMap<String, Interface>,
    /// The kinds of interface as this device writes them, those its
    /// configuration has first.
    kinds: Vec<String>,
    /// Of any other kind the long form is right (`interface_names: cisco`).
    long: bool,
    /// A port that is not in the configuration is not there.
    lists_every_port: bool,
}

struct Interface {
    /// `Vlan99`, as the device writes it.
    name: String,
    /// What its header says after the name: the `point-to-point` of
    /// `interface Serial0/0/0.1 point-to-point`.
    rest: String,
}

/// `a`, `b` and `c`, each quoted.
pub(crate) fn quoted<T: AsRef<str>>(names: &[T], last: &str) -> String {
    let quote = |name: &T| format!("`{}`", name.as_ref());
    match names {
        [] => String::new(),
        [one] => quote(one),
        [first @ .., end] => format!(
            "{} {last} {}",
            first.iter().map(quote).collect::<Vec<_>>().join(", "),
            quote(end)
        ),
    }
}

/// The first few of a list that may be long.
fn first_of(names: &[String]) -> String {
    const SHOWN: usize = 6;
    match names.len().checked_sub(SHOWN) {
        Some(more) if more > 1 => {
            let shown: Vec<String> = names[..SHOWN]
                .iter()
                .map(|name| format!("`{name}`"))
                .collect();
            format!("{} and {more} more", shown.join(", "))
        }
        _ => quoted(names, "and"),
    }
}

impl<'a> Names<'a> {
    pub(crate) fn of(running: &'a ConfigTree, platform: &Platform, device: &str) -> Names<'a> {
        let mut interfaces = BTreeMap::new();
        let mut kinds: Vec<String> = Vec::new();
        for node in &running.roots {
            let (Some(name), Some(Header { rest, .. })) =
                (ifname::name_of(&node.text), ifname::header(&node.text))
            else {
                continue;
            };
            let name = name.to_string();
            // With the blank after it, where that is how the device writes it.
            let (_, number) = ifname::split(&name);
            let kind = &name[..name.len() - number.len()];
            if !kind.is_empty() && !kinds.iter().any(|known| known == kind) {
                kinds.push(kind.to_string());
            }
            interfaces
                .entry(ifname::key(&name))
                .or_insert(Interface { name, rest });
        }
        let config = &platform.profile.config;
        kinds.extend(config.interface_kinds.iter().cloned());
        Names {
            device: device.to_string(),
            running: Some(running),
            lines: OnceLock::new(),
            interfaces,
            kinds,
            long: platform.profile.interface_names == InterfaceNames::Cisco,
            lists_every_port: config.lists_every_port,
        }
    }

    /// The interface of the device that `name` means.
    fn find(&self, name: &str) -> Result<Option<&Interface>, String> {
        if let Some(found) = self.interfaces.get(&ifname::key(name)) {
            return Ok(Some(found));
        }
        let (kind, number) = ifname::split(name);
        let (start, number) = (kind.to_ascii_lowercase(), ifname::plain_numbers(number));
        if start.is_empty() || number.is_empty() {
            return Ok(None);
        }
        // Cut shorter than anybody writes it down: `f0/1`.
        let found: Vec<&Interface> = self
            .interfaces
            .values()
            .filter(|interface| {
                let (kind, own) = ifname::split(&interface.name);
                ifname::plain_numbers(own) == number
                    && kind.to_ascii_lowercase().starts_with(&start)
            })
            .collect();
        match found.as_slice() {
            // A switch that calls its ports `1` and `2` takes `ethernet 1`.
            [] if "ethernet".starts_with(&start) => Ok(self.interfaces.get(&number)),
            [] => Ok(None),
            [one] => Ok(Some(one)),
            several => Err(self.in_doubt(
                name,
                several
                    .iter()
                    .map(|interface| interface.name.clone())
                    .collect(),
            )),
        }
    }

    fn in_doubt(&self, name: &str, meant: Vec<String>) -> String {
        format!(
            "`{name}` can be {} on `{}`: write the whole name",
            quoted(&meant, "or"),
            self.device
        )
    }

    /// `name` the way this device writes it, or would.
    pub(crate) fn spelled(&self, name: &str) -> Result<String, String> {
        if let Some(found) = self.find(name)? {
            return Ok(found.name.clone());
        }
        let (kind, number) = ifname::split(name);
        let number = ifname::plain_numbers(number);
        let several = |kinds: Vec<&str>| {
            let names = kinds.iter().map(|kind| format!("{kind}{number}")).collect();
            Err(self.in_doubt(name, names))
        };
        let start = kind.to_ascii_lowercase();
        if start.is_empty() || number.is_empty() {
            return Ok(format!("{kind}{number}"));
        }
        let long = ifname::long(kind);
        if let Some(own) = self
            .kinds
            .iter()
            .find(|own| ifname::long(own).eq_ignore_ascii_case(&long))
        {
            return Ok(format!("{own}{number}"));
        }
        let begins = |known: &&str| known.to_ascii_lowercase().starts_with(&start);
        let own: BTreeSet<&str> = self
            .kinds
            .iter()
            .map(String::as_str)
            .filter(begins)
            .collect();
        match own.into_iter().collect::<Vec<_>>().as_slice() {
            [] => {}
            [one] => return Ok(format!("{one}{number}")),
            more => return several(more.to_vec()),
        }
        if !self.long {
            return Ok(format!("{kind}{number}"));
        }
        if ifname::kinds().any(|known| known == long) {
            return Ok(format!("{long}{number}"));
        }
        match ifname::kinds()
            .filter(begins)
            .collect::<Vec<_>>()
            .as_slice()
        {
            [] => Ok(format!("{kind}{number}")),
            [one] => Ok(format!("{one}{number}")),
            more => several(more.to_vec()),
        }
    }

    /// The header of an interface, or the line that empties or removes one, as
    /// this device writes it. `None` for any other line. An error is the
    /// reason why that interface cannot be meant.
    pub(crate) fn header(&self, line: &str) -> Result<Option<String>, String> {
        let Some(Header { verb, name, rest }) = ifname::header(line) else {
            return Ok(None);
        };
        if !name.contains(|c: char| c.is_ascii_digit()) {
            return Ok(Some(ifname::tidy(line)));
        }
        let (own, own_rest) = match self.find(&name)? {
            Some(interface) => (interface.name.clone(), Some(&interface.rest)),
            None => (self.spelled(&name)?, None),
        };
        let whole = format!("interface {own} {}", own_rest.unwrap_or(&rest));
        let whole = whole.trim_end();
        if own_rest.is_some_and(|own| !rest.is_empty() && !rest.eq_ignore_ascii_case(own)) {
            // Taken for a section of its own, its way back would remove the
            // interface that is there.
            return Err(format!(
                "`{}` says something else than the device has: `{whole}`. An interface does not become another kind by naming it again; write `interface {own}` to change what is in it",
                line.trim(),
            ));
        }
        Ok(Some(if verb.is_empty() {
            whole.to_string()
        } else {
            format!("{verb} interface {own}")
        }))
    }

    /// The interfaces a header is for that names several: `interface range
    /// fa0/1 - 4 , gi0/1` (`said_range`), `interface Ethernet1/1-4,Ethernet1/6`.
    ///
    /// A port that is not there is an error, as it is on the device. "The
    /// interface range command only works with VLAN interfaces that have been
    /// configured with the interface vlan command" (Cisco, Catalyst 2960
    /// Configuration Guide, 15.2(1)E, Configuring Interface Characteristics):
    /// a VLAN interface, a loopback, a port channel can be new only where the
    /// list was given without the word.
    pub(crate) fn several(&self, list: &str, said_range: bool) -> Result<Vec<String>, String> {
        let (mut names, mut missing): (Vec<String>, Vec<String>) = Default::default();
        for name in ifname::list(list)? {
            let own = self.spelled(&name)?;
            let there = self.find(&name)?.is_some()
                || if ifname::is_made(&name) {
                    !said_range
                } else {
                    !self.lists_every_port
                };
            let to = if there { &mut names } else { &mut missing };
            if !to.contains(&own) {
                to.push(own);
            }
        }
        if missing.is_empty() {
            return Ok(names);
        }
        // The one that counts is most often a slip in the last number.
        let stem = |name: &str| {
            let end = name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            name[..end].to_ascii_lowercase()
        };
        let last = self
            .interfaces
            .values()
            .map(|interface| &interface.name)
            .filter(|name| missing.iter().any(|gone| stem(gone) == stem(name)))
            .max_by_key(|name| ifname::sort_key(name));
        Err(format!(
            "`{}` has no {}{}",
            self.device,
            first_of(&missing),
            last.map(|last| format!(" (the last one there is `{last}`)"))
                .unwrap_or_default()
        ))
    }

    /// A line with the interfaces it names written the way this device writes
    /// them. Where the device has the very line in other words, those: it
    /// keeps the ports of a mirror session by their short names.
    pub(crate) fn line(&self, line: &str) -> Result<String, String> {
        let mentions = ifname::mentions(line);
        if mentions.is_empty() {
            return Ok(ifname::tidy(line));
        }
        if let Some(own) = self.own_line(line) {
            return Ok(own);
        }
        let mut wrong = None;
        let spelled = ifname::respelled(line, &mentions, |name| {
            self.spelled(name).unwrap_or_else(|why| {
                wrong.get_or_insert(why);
                name.to_string()
            })
        });
        match wrong {
            Some(why) => Err(why),
            None => Ok(spelled),
        }
    }

    fn own_line(&self, line: &str) -> Option<String> {
        fn walk<'a>(nodes: &'a [Node], lines: &mut HashMap<String, &'a str>) {
            for node in nodes {
                if let Some(key) = ifname::line_key(&node.text) {
                    lines.entry(key).or_insert(&node.text);
                }
                walk(&node.children, lines);
            }
        }
        let line = line.trim();
        let (no, said) = match line.strip_prefix("no ") {
            Some(said) => ("no ", said.trim()),
            None => ("", line),
        };
        let lines = self.lines.get_or_init(|| {
            let mut lines = HashMap::new();
            if let Some(running) = self.running {
                walk(&running.roots, &mut lines);
            }
            lines
        });
        let own = lines.get(&ifname::line_key(said)?)?;
        Some(format!("{no}{own}"))
    }

    /// The interfaces these lines name that the device does not have, as far
    /// as its configuration tells. One they make is not missing.
    pub(crate) fn absent(&self, commands: &[String]) -> Vec<String> {
        // With no interface in it, a configuration tells nothing.
        if self.interfaces.is_empty() {
            return Vec::new();
        }
        let headers: Vec<Option<Header>> =
            commands.iter().map(|line| ifname::header(line)).collect();
        let made: BTreeSet<String> = headers
            .iter()
            .flatten()
            .filter(|header| header.verb.is_empty() && ifname::is_made(&header.name))
            .map(|header| ifname::key(&header.name))
            .collect();
        let mut absent: Vec<String> = Vec::new();
        let mut look = |name: &str| {
            // A sub-interface is made, and on a port that is there. That one
            // is there tells a port the configuration leaves out.
            let name = match name.split_once('.') {
                Some((port, _))
                    if made.contains(&ifname::key(name)) && {
                        let others = format!("{}.", ifname::key(port));
                        !self.interfaces.keys().any(|own| own.starts_with(&others))
                    } =>
                {
                    port
                }
                _ => name,
            };
            let key = ifname::key(name);
            let told = ifname::is_made(name) || self.lists_every_port;
            if told
                && name.contains(|c: char| c.is_ascii_digit())
                && !key.starts_with("null")
                && !made.contains(&key)
                && !self.interfaces.contains_key(&key)
                && !absent.iter().any(|known| known == name)
            {
                absent.push(name.to_string());
            }
        };
        for (line, header) in commands.iter().zip(&headers) {
            if let Some(header) = header {
                look(&header.name);
                continue;
            }
            for mention in ifname::mentions(line) {
                let mention = &line[mention];
                match ifname::list(mention) {
                    Ok(names) => names.iter().for_each(|name| look(name)),
                    Err(_) => ifname::names_in(mention)
                        .into_iter()
                        .for_each(|name| look(&mention[name])),
                }
            }
        }
        absent
    }

    /// A word of `line` that is a port of this device in another spelling, at
    /// a place where Nocturne does not know a port to be named: the word, and
    /// the port.
    pub(crate) fn perhaps(&self, line: &str) -> Option<(String, String)> {
        let mentions = ifname::mentions(line);
        if ifname::header(line).is_some() {
            return None;
        }
        let command = &line[..ifname::text_from(line)];
        command.split_whitespace().find_map(|word| {
            let at = word.as_ptr() as usize - line.as_ptr() as usize;
            let (kind, number) = ifname::split(word);
            if kind.is_empty()
                || !number.contains('/')
                || mentions.iter().any(|mention| mention.contains(&at))
            {
                return None;
            }
            let own = &self.find(word).ok()??.name;
            (own != word).then(|| (word.to_string(), own.clone()))
        })
    }

    pub(crate) fn device(&self) -> &str {
        &self.device
    }
}

/// The configuration a way back leads to, for a device that holds `from`: `to`
/// with an empty section for every port that only `from` says something about.
///
/// A port is not made by configuring it. What a change put on it is taken off
/// line by line, and `default interface`, which takes everything, has no
/// place in a way back: the configuration may not show all the port has.
pub(crate) fn with_the_ports_of(from: &ConfigTree, to: &str) -> String {
    let named = |line: &str| {
        ifname::header(line)
            .filter(|header| header.verb.is_empty() && !ifname::is_made(&header.name))
            .map(|header| ifname::key(&header.name))
    };
    let there: BTreeSet<String> = to
        .lines()
        .filter(|line| line.starts_with("interface "))
        .filter_map(named)
        .collect();
    let mut out = to.to_string();
    for node in &from.roots {
        if named(&node.text).is_some_and(|key| !there.contains(&key)) {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&node.text);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use nocturne_drivers::hier::Syntax;
    use nocturne_drivers::profile::Registry;

    use super::*;

    const RUNNING: &str = "\
hostname SW1
!
interface Port-channel1
 switchport mode trunk
!
interface FastEthernet0/1
 description desk 1
!
interface FastEthernet0/10
 shutdown
!
interface GigabitEthernet0/1
 ip access-group GUARD in
!
interface GigabitEthernet0/1.100
 encapsulation dot1Q 100
!
interface Serial0/0/0.1 point-to-point
 ip address 10.1.1.1 255.255.255.252
!
interface Vlan99
 ip address 10.0.99.11 255.255.255.0
!
router ospf 1
 passive-interface Vlan99
!
monitor session 1 source interface Fa0/1 rx
!
end
";

    /// `line` read against `running` on a device of this type.
    fn with<T>(profile: &str, running: &str, ask: impl FnOnce(&Names) -> T) -> T {
        let (registry, _) = Registry::builtin();
        let platform = registry.get(profile).expect(profile);
        let tree = ConfigTree::parse(running, Syntax::Ios);
        ask(&Names::of(&tree, &platform, "SW1"))
    }

    fn header(line: &str) -> Result<Option<String>, String> {
        with("cisco_ios", RUNNING, |names| names.header(line))
    }

    #[test]
    fn a_header_is_the_one_of_the_interface_the_device_has() {
        for (given, expected) in [
            ("interface fa0/1", "interface FastEthernet0/1"),
            ("interface f0/1", "interface FastEthernet0/1"),
            ("interface Fa 0/1", "interface FastEthernet0/1"),
            ("INTERFACE FASTETHERNET0/01", "interface FastEthernet0/1"),
            (
                "interface  fastethernet  0/10",
                "interface FastEthernet0/10",
            ),
            ("interface vlan 99", "interface Vlan99"),
            ("interface port-channel 1", "interface Port-channel1"),
            ("interface po1", "interface Port-channel1"),
            ("interface gi0/1.100", "interface GigabitEthernet0/1.100"),
            // Its header says more than its name, and is entered by either.
            (
                "interface se0/0/0.1",
                "interface Serial0/0/0.1 point-to-point",
            ),
            (
                "interface Serial 0/0/0.1 point-to-point",
                "interface Serial0/0/0.1 point-to-point",
            ),
            ("no interface vlan 99", "no interface Vlan99"),
            (
                "default interface fa0/1",
                "default interface FastEthernet0/1",
            ),
            ("no interface se0/0/0.1", "no interface Serial0/0/0.1"),
        ] {
            assert_eq!(header(given), Ok(Some(expected.to_string())), "{given}");
        }
        for line in ["vlan 99", "description interface fa0/1", "interface"] {
            assert_eq!(header(line), Ok(None), "{line}");
        }
    }

    #[test]
    fn a_new_interface_is_written_like_the_others_of_its_kind() {
        for (profile, running, given, expected) in [
            // The way the configuration has the kind.
            (
                "cisco_ios",
                RUNNING,
                "interface vlan 0100",
                "interface Vlan100",
            ),
            (
                "cisco_ios",
                RUNNING,
                "interface po2",
                "interface Port-channel2",
            ),
            (
                "cisco_ios",
                RUNNING,
                "interface gi 0/1.200",
                "interface GigabitEthernet0/1.200",
            ),
            (
                "cisco_ios",
                RUNNING,
                "interface se0/0/0.2 multipoint",
                "interface Serial0/0/0.2 multipoint",
            ),
            // The long form where it has none.
            ("cisco_ios", RUNNING, "interface lo5", "interface Loopback5"),
            ("cisco_ios", RUNNING, "interface tun 5", "interface Tunnel5"),
            // What the maker prints, by the device type.
            (
                "cisco_nxos",
                "interface Ethernet1/1\n",
                "interface po 12",
                "interface port-channel12",
            ),
            (
                "cisco_nxos",
                "interface Ethernet1/1\n",
                "interface e1/1",
                "interface Ethernet1/1",
            ),
            (
                "cisco_nxos",
                "interface Ethernet1/1\n",
                "interface Loopback 0",
                "interface loopback0",
            ),
            (
                "arista_eos",
                "interface Ethernet1\n",
                "interface port-channel 1",
                "interface Port-Channel1",
            ),
            (
                "cisco_xr",
                "interface MgmtEth0/RP0/CPU0/0\n",
                "interface te0/0/0/10",
                "interface TenGigE0/0/0/10",
            ),
            // Ports that are nothing but a number.
            (
                "hp_procurve",
                "interface 1\n   name \"desk\"\n   exit\n",
                "interface ethernet 1",
                "interface 1",
            ),
            (
                "hp_procurve",
                "interface 1\n   name \"desk\"\n   exit\n",
                "interface 07",
                "interface 7",
            ),
        ] {
            assert_eq!(
                with(profile, running, |names| names.header(given)),
                Ok(Some(expected.to_string())),
                "{profile}: {given}"
            );
        }
    }

    #[test]
    fn a_name_that_can_be_two_interfaces_is_refused_with_both() {
        let running = "interface FastEthernet0/1\ninterface FortyGigabitEthernet0/1\n";
        let why = with("cisco_ios", running, |names| names.header("interface f0/1"))
            .expect_err("two ports");
        assert!(
            why.contains("`FastEthernet0/1` or `FortyGigabitEthernet0/1`"),
            "{why}"
        );
        // One that is new as well.
        let why = header("interface t5").expect_err("a tunnel or a port");
        assert!(why.contains("`Tunnel5`"), "{why}");
    }

    #[test]
    fn an_interface_that_is_there_as_another_kind_is_refused() {
        let why = header("interface Serial0/0/0.1 multipoint")
            .expect_err("a second section for an interface that is there");
        assert!(
            why.contains("`interface Serial0/0/0.1 point-to-point`"),
            "{why}"
        );
    }

    #[test]
    fn a_line_names_a_port_as_the_device_does() {
        for (given, expected) in [
            (
                "passive-interface gi0/1",
                "passive-interface GigabitEthernet0/1",
            ),
            (
                "no passive-interface vlan 99",
                "no passive-interface Vlan99",
            ),
            (
                "ip route 0.0.0.0 0.0.0.0 gi0/1  10.0.0.1 name to gi0/1",
                "ip route 0.0.0.0 0.0.0.0 GigabitEthernet0/1 10.0.0.1 name to gi0/1",
            ),
            (
                "ip nat inside source list 1 interface gi 0/1 overload",
                "ip nat inside source list 1 interface GigabitEthernet0/1 overload",
            ),
            // The device keeps this one by the short name.
            (
                "monitor session 1 source interface FastEthernet0/1 rx",
                "monitor session 1 source interface Fa0/1 rx",
            ),
            (
                "no monitor session 1 source interface fa 0/1 rx",
                "no monitor session 1 source interface Fa0/1 rx",
            ),
            (
                "monitor session 1 source interface fa0/10 rx",
                "monitor session 1 source interface FastEthernet0/10 rx",
            ),
            ("description to  gi0/1", "description to  gi0/1"),
            ("switchport  access vlan 10", "switchport access vlan 10"),
        ] {
            assert_eq!(
                with("cisco_ios", RUNNING, |names| names.line(given)),
                Ok(expected.to_string()),
                "{given}"
            );
        }
    }

    #[test]
    fn the_ports_of_a_range_are_the_ones_the_device_has() {
        let running = "interface FastEthernet0/1\ninterface FastEthernet0/2\ninterface FastEthernet0/3\ninterface GigabitEthernet0/1\ninterface Vlan10\n";
        let several = |list: &str, range: bool| {
            with("cisco_ios", running, |names| names.several(list, range))
        };
        assert_eq!(
            several("fa0/1 - 3 , gi0/1", true),
            Ok([
                "FastEthernet0/1",
                "FastEthernet0/2",
                "FastEthernet0/3",
                "GigabitEthernet0/1"
            ]
            .map(String::from)
            .to_vec())
        );
        let why = several("fa0/1 - 5", true).expect_err("ports that are not there");
        assert!(
            why.contains("no `FastEthernet0/4` and `FastEthernet0/5`")
                && why.contains("`FastEthernet0/3`"),
            "{why}"
        );
        let why = several("vlan 10 , vlan 20", true).expect_err("a range makes none");
        assert!(why.contains("no `Vlan20`"), "{why}");
        assert_eq!(
            several("vlan 10,vlan 20", false),
            Ok(vec!["Vlan10".to_string(), "Vlan20".to_string()])
        );
        // Where the configuration does not show a port that has none, it
        // cannot say that there is no such port.
        assert_eq!(
            with("hp_procurve", "interface 1\n", |names| names
                .several("1-3", false)),
            Ok(vec!["1".to_string(), "2".to_string(), "3".to_string()])
        );
    }

    #[test]
    fn a_port_the_configuration_does_not_have_is_named_and_what_a_change_makes_is_not() {
        let absent = |profile: &str, running: &str, lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
            with(profile, running, |names| names.absent(&lines))
        };
        assert_eq!(
            absent(
                "cisco_ios",
                RUNNING,
                &[
                    "interface FastEthernet0/99",
                    "description x",
                    "interface Vlan100",
                    "interface GigabitEthernet0/1",
                    "ntp source Vlan100",
                    "ntp source Loopback5",
                    "ip route 10.0.0.0 255.0.0.0 Null0",
                    "monitor session 1 destination interface FastEthernet0/10",
                ]
            ),
            ["FastEthernet0/99", "Loopback5"]
        );
        // A device that does not show every port does not say that one is
        // missing; a loopback that nobody made is missing everywhere.
        assert_eq!(
            absent(
                "cisco_xr",
                "interface Loopback0\n",
                &[
                    "interface TenGigE0/0/0/9",
                    "router static",
                    "update-source Loopback7"
                ]
            ),
            ["Loopback7"]
        );
        assert!(absent("cisco_ios", "hostname X\n", &["interface FastEthernet0/99"]).is_empty());
    }

    #[test]
    fn a_port_in_a_place_nobody_expects_one_is_pointed_at() {
        with("cisco_ios", RUNNING, |names| {
            assert_eq!(
                names.perhaps("frobnicate gi0/1 fast"),
                Some(("gi0/1".into(), "GigabitEthernet0/1".into()))
            );
            for line in [
                "frobnicate GigabitEthernet0/1",
                "passive-interface gi0/1",
                "description gi0/1",
                "frobnicate gi0/7",
                "ip address 10.0.0.1/24",
                "interface gi0/1",
            ] {
                assert_eq!(names.perhaps(line), None, "{line}");
            }
        });
    }

    #[test]
    fn a_way_back_empties_no_port_it_was_not_told_about() {
        let from = ConfigTree::parse(
            "interface FastEthernet0/1\n description a\ninterface FastEthernet0/9\n description b\ninterface Vlan30\n",
            Syntax::Ios,
        );
        assert_eq!(
            with_the_ports_of(&from, "interface FastEthernet0/1\n description c"),
            "interface FastEthernet0/1\n description c\ninterface FastEthernet0/9\n"
        );
    }
}
