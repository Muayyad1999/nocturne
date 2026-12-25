//! Names the way the device writes them.
//!
//! A device takes `interface fa0/1` and `interface vlan 99`, and writes
//! `interface FastEthernet0/1` and `interface Vlan99`. The prediction, the
//! protected resources, the way back and the check afterwards all go by the
//! text of a section's header, so a header has to be the one the device
//! writes before any of them sees it: another spelling was a section of its
//! own beside the real one, reported missing after the change and undone with
//! `default interface fa0/1`, which empties the port, or `no interface vlan
//! 99`, which deletes the interface the switch is managed through.
//!
//! What a header names is recognised here, never guessed: it is an interface
//! the configuration holds, or it is left as it was given.

use std::collections::HashMap;

use nocturne_drivers::hier::{ConfigTree, Node, Syntax};
use nocturne_drivers::ifname;

use crate::abbrev::{self, Verdict};

/// The interfaces a configuration holds, by [`ifname::key`].
#[derive(Default)]
pub(crate) struct Names {
    interfaces: HashMap<String, Interface>,
}

struct Interface {
    /// `Vlan99`, as the device writes it.
    name: String,
    /// What its header says after the name: the `point-to-point` of
    /// `interface Serial0/0/0.1 point-to-point`.
    rest: String,
}

/// A line that names an interface to do something with it.
struct Header {
    /// What stands in front of `interface`: `no`, `default`, or nothing.
    verb: &'static str,
    /// The name in one word: `vlan 99` is `vlan99`.
    name: String,
    rest: String,
}

/// Read `interface X …`, `no interface X` or `default interface X`.
fn header(line: &str) -> Option<Header> {
    let mut words = line.split_whitespace().peekable();
    let verb = ["no", "undo", "default"].into_iter().find(|verb| {
        words
            .peek()
            .is_some_and(|word| word.eq_ignore_ascii_case(verb))
    });
    if verb.is_some() {
        words.next();
    }
    if !words.next()?.eq_ignore_ascii_case("interface") {
        return None;
    }
    let mut name = words.next()?.to_string();
    let digit = |c: char| c.is_ascii_digit();
    // The kind apart from its number: `vlan 99`, `GigabitEthernet 0/1`.
    if !name.contains(digit)
        && let Some(number) = words.next_if(|word| word.starts_with(digit))
    {
        name.push_str(number);
    }
    Some(Header {
        verb: verb.unwrap_or_default(),
        name,
        rest: words.collect::<Vec<_>>().join(" "),
    })
}

impl Names {
    pub(crate) fn of(running: &ConfigTree) -> Names {
        let mut interfaces = HashMap::new();
        for node in &running.roots {
            if let Some(header) = header(&node.text).filter(|header| header.verb.is_empty()) {
                interfaces
                    .entry(ifname::key(&header.name))
                    .or_insert(Interface {
                        name: header.name,
                        rest: header.rest,
                    });
            }
        }
        Names { interfaces }
    }

    /// `line` as this device writes it, where it is the header of an
    /// interface the device has; `None` where it is anything else. An error
    /// is the reason why that interface cannot be meant.
    pub(crate) fn header(&self, line: &str) -> Result<Option<String>, String> {
        let Some(Header { verb, name, rest }) = header(line) else {
            return Ok(None);
        };
        let Some(interface) = self.interfaces.get(&ifname::key(&name)) else {
            return Ok(None);
        };
        let whole = format!("interface {} {}", interface.name, interface.rest);
        let whole = whole.trim_end();
        if !rest.is_empty() && !rest.eq_ignore_ascii_case(&interface.rest) {
            // Taken for a section of its own, its way back would remove the
            // interface that is there.
            return Err(format!(
                "`{}` says something else than the device has: `{whole}`. An interface does not become another kind by naming it again; write `interface {}` to change what is in it.",
                line.trim(),
                interface.name
            ));
        }
        Ok(Some(if verb.is_empty() {
            whole.to_string()
        } else {
            format!("{verb} interface {}", interface.name)
        }))
    }

    /// A configuration somebody wrote, with the header of every interface the
    /// device has written the way the device writes it.
    pub(crate) fn config(&self, text: &str, syntax: Syntax) -> Result<String, String> {
        if !matches!(syntax, Syntax::Ios | Syntax::Vrp) {
            return Ok(text.to_string());
        }
        let mut tree = ConfigTree::parse(text, syntax);
        let mut rewritten = false;
        let mut roots: Vec<Node> = Vec::with_capacity(tree.roots.len());
        for mut node in tree.roots {
            if let Some(why) = cut_short(&node.text) {
                return Err(why);
            }
            if let Some(header) = self.header(&node.text)? {
                rewritten |= header != node.text;
                node.text = header;
                // One interface under two spellings is one section, as it is
                // on the device they are typed into.
                if let Some(open) = roots.iter_mut().find(|open| open.text == node.text) {
                    rewritten = true;
                    open.children.extend(node.children);
                    continue;
                }
            }
            roots.push(node);
        }
        tree.roots = roots;
        Ok(if rewritten {
            tree.render()
        } else {
            text.to_string()
        })
    }
}

/// `int gi0/1`: the header of an interface with its keyword cut short, which
/// no device prints. In a configuration it would be a line of its own that
/// the device completes and Nocturne does not find again.
fn cut_short(line: &str) -> Option<String> {
    let mut words = line.split_whitespace();
    let mut keyword = words.next()?.to_ascii_lowercase();
    if matches!(keyword.as_str(), "no" | "undo" | "default") {
        keyword = words.next()?.to_ascii_lowercase();
    }
    if keyword == "interface" || !"interface".starts_with(&keyword) {
        return None;
    }
    match abbrev::inspect(line) {
        Verdict::Refuse(why) => Some(why),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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
interface GigabitEthernet0/1.100
 encapsulation dot1Q 100
!
interface Serial0/0/0.1 point-to-point
 ip address 10.1.1.1 255.255.255.252
!
interface Vlan99
 ip address 10.0.99.11 255.255.255.0
!
end
";

    fn names() -> Names {
        Names::of(&ConfigTree::parse(RUNNING, Syntax::Ios))
    }

    #[test]
    fn a_header_is_the_one_of_the_interface_the_device_has() {
        let names = names();
        for (given, expected) in [
            ("interface fa0/1", "interface FastEthernet0/1"),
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
            assert_eq!(
                names.header(given),
                Ok(Some(expected.to_string())),
                "{given}"
            );
        }
    }

    #[test]
    fn what_the_device_does_not_have_is_left_as_it_was_given() {
        let names = names();
        for line in [
            "interface vlan 100",
            "interface fa0/2",
            "interface GigabitEthernet0/1",
            "interface gi0/1.10",
            "interface range fa0/1 - 10",
            "interface",
            "vlan 99",
            "description interface fa0/1",
            "no shutdown",
            "passive-interface fa0/1",
        ] {
            assert_eq!(names.header(line), Ok(None), "{line}");
        }
    }

    #[test]
    fn an_interface_that_is_there_as_another_kind_is_refused() {
        let why = names()
            .header("interface Serial0/0/0.1 multipoint")
            .expect_err("a second section for an interface that is there");
        assert!(
            why.contains("`interface Serial0/0/0.1 point-to-point`"),
            "{why}"
        );
    }

    #[test]
    fn a_configuration_has_one_section_for_an_interface_however_often_it_is_named() {
        let given = "\
interface fa0/1
 description desk 2
banner motd ^C
interface vlan 99
^C
interface FastEthernet0/1
 switchport mode access
interface vlan 100
 description new
";
        assert_eq!(
            names().config(given, Syntax::Ios).expect("a configuration"),
            "\
interface FastEthernet0/1
 description desk 2
 switchport mode access
banner motd ^C
interface vlan 99
^C
interface vlan 100
 description new
",
            "the text of a banner is not configuration"
        );
        // What needs nothing comes back as it was given, comments and all.
        assert_eq!(names().config(RUNNING, Syntax::Ios).as_deref(), Ok(RUNNING));
    }

    #[test]
    fn an_interface_with_its_keyword_cut_short_is_not_taken_for_a_new_section() {
        for line in ["int gi 0/1", "int fa0/1", "no int vlan 99", "Inter vlan 99"] {
            let why = names()
                .config(&format!("{line}\n"), Syntax::Ios)
                .expect_err(line);
            assert!(why.contains("`interface`"), "{line}: {why}");
        }
    }
}
