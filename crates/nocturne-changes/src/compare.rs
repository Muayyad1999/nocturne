//! Comparing a configuration with another one.
//!
//! Rendered text is the wrong thing to compare: a device puts a new `vlan 30`
//! among the other VLANs while the prediction appends it at the end, and
//! nobody would call that a difference. What matters is the set of lines and
//! the section each one is in, so that is what is compared — and what is
//! reported when they differ. A line that names a port is the same line
//! however the port is spelled: a switch keeps `interface fa0/1` in one place
//! as `FastEthernet0/1` and in another as `Fa0/1`.

use std::borrow::Cow;
use std::collections::BTreeMap;

use nocturne_drivers::hier::{ConfigTree, Node, Syntax};
use nocturne_drivers::{ifname, routeros};

use crate::redact::Hider;
use crate::sections;

/// A line of a configuration, by what every way to write it has in common.
struct Line {
    /// As it is written, with the sections it sits in.
    path: String,
    /// The header of a port, with nothing under it. That is no configuration:
    /// one device prints every port it has, another only those with a setting.
    empty_port: bool,
}

/// What every spelling of a line has in common.
fn key(text: &str) -> Cow<'_, str> {
    match ifname::line_key(text).or_else(|| sections::family(text)) {
        Some(key) => Cow::Owned(key),
        None => Cow::Borrowed(text),
    }
}

/// Every line of a configuration, each with the section it sits in.
fn lines_of(tree: &ConfigTree) -> BTreeMap<String, Line> {
    fn walk(nodes: &[Node], (path, known): (&str, &str), out: &mut BTreeMap<String, Line>) {
        for node in nodes {
            let text = node.text.trim();
            let (path, known) = if path.is_empty() {
                (text.to_string(), key(text).into_owned())
            } else {
                (
                    format!("{path} / {text}"),
                    format!("{known} / {}", key(text)),
                )
            };
            walk(&node.children, (&path, &known), out);
            let empty_port = node.children.is_empty()
                && ifname::header(text)
                    .is_some_and(|header| header.verb.is_empty() && !ifname::is_made(&header.name));
            out.entry(known).or_insert(Line { path, empty_port });
        }
    }
    let mut lines = BTreeMap::new();
    walk(&tree.roots, ("", ""), &mut lines);
    lines
}

/// The lines of `one` that `other` has not.
fn only_in(one: &BTreeMap<String, Line>, other: &BTreeMap<String, Line>) -> Vec<String> {
    one.iter()
        .filter(|(key, line)| !line.empty_port && !other.contains_key(*key))
        .map(|(_, line)| line.path.clone())
        .collect()
}

/// What is in `expected` but not on the device, and what is on the device but
/// was not expected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Differences {
    pub missing: Vec<String>,
    pub unexpected: Vec<String>,
}

impl Differences {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && self.unexpected.is_empty()
    }

    /// A sentence for a check's detail, listing at most `limit` lines of each.
    ///
    /// The lines that differ are as likely to be secrets as anything else in
    /// a configuration (a key somebody else changed is exactly what makes a
    /// device differ from its prediction), and this sentence ends up in a
    /// stored record, an event and a job log. So it names each line with its
    /// value hidden: which line differs is what a person needs, and the value
    /// is on the device and in the backup.
    pub fn describe(&self, limit: usize, hide: &Hider) -> String {
        let show = |label: &str, lines: &[String]| {
            if lines.is_empty() {
                return String::new();
            }
            let shown: Vec<String> = lines
                .iter()
                .take(limit)
                .map(|line| format!("`{}`", hide.path(line)))
                .collect();
            let more = lines.len().saturating_sub(shown.len());
            format!(
                "{label}: {}{}",
                shown.join(", "),
                if more > 0 {
                    format!(" (and {more} more)")
                } else {
                    String::new()
                }
            )
        };
        [
            show("missing from the device", &self.missing),
            show("on the device but not predicted", &self.unexpected),
        ]
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("; ")
    }
}

/// On RouterOS that is items, and not lines: a property said in another way, a
/// default that is spelled out or one that the router filled in is the same,
/// and a rule in another place, or there twice, is not.
pub fn differences(expected: &ConfigTree, actual: &ConfigTree, syntax: Syntax) -> Differences {
    if syntax == Syntax::Routeros {
        let read = |tree: &ConfigTree| routeros::Config::read(&tree.render());
        let routeros::Differences {
            missing,
            unexpected,
        } = routeros::differences(&read(expected), &read(actual));
        return Differences {
            missing,
            unexpected,
        };
    }
    let (wanted, found) = (lines_of(expected), lines_of(actual));
    let mut differences = Differences {
        missing: only_in(&wanted, &found),
        unexpected: only_in(&found, &wanted),
    };
    // The lines are compared as a set, because a device prints most things in
    // an order of its own (a class map typed again is printed after the
    // others, and means the same). The classes of a policy map are the
    // exception: a packet takes the first class that matches it, so the same
    // classes in another order are another policy, and a check that called
    // them "exactly what was predicted" would pass a change that sends voice
    // to the wrong queue.
    let orders = |tree: &ConfigTree| -> Vec<(String, Vec<String>)> {
        tree.roots
            .iter()
            .filter(|node| node.text.trim().starts_with("policy-map "))
            .map(|node| {
                let classes = node
                    .children
                    .iter()
                    .filter_map(|child| child.text.trim().strip_prefix("class "))
                    .map(|class| class.trim().to_string())
                    .collect();
                (node.text.trim().to_string(), classes)
            })
            .collect()
    };
    let found_orders = orders(actual);
    for (policy, wanted_classes) in orders(expected) {
        let Some((_, found_classes)) = found_orders.iter().find(|(other, _)| *other == policy)
        else {
            continue;
        };
        // Classes on one side only are differences of their own, above.
        let common = |list: &[String], other: &[String]| -> Vec<String> {
            list.iter()
                .filter(|class| other.contains(class))
                .cloned()
                .collect()
        };
        let (wanted_order, found_order) = (
            common(&wanted_classes, found_classes),
            common(found_classes, &wanted_classes),
        );
        if wanted_order != found_order {
            differences.missing.push(format!(
                "{policy} / classes in the order {}",
                wanted_order.join(", ")
            ));
            differences.unexpected.push(format!(
                "{policy} / classes in the order {}",
                found_order.join(", ")
            ));
        }
    }
    differences
}

/// The same, from text.
pub fn differences_of(expected: &str, actual: &str, syntax: Syntax) -> Differences {
    differences(
        &ConfigTree::parse(expected, syntax),
        &ConfigTree::parse(actual, syntax),
        syntax,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_a_router_the_order_of_rules_is_a_difference_and_the_wording_is_not() {
        let accept =
            "/ip firewall filter add action=accept chain=forward dst-address=10.0.0.0/24\n";
        let drop = "/ip firewall filter add action=drop chain=forward\n";
        let (a, b) = (format!("{accept}{drop}"), format!("{drop}{accept}"));
        assert!(!differences_of(&a, &b, Syntax::Routeros).is_empty());
        let worded = "/ip firewall filter\nadd chain=forward action=accept \\\n    dst-address=10.0.0.0/24\nadd chain=forward action=drop disabled=no\n";
        assert!(differences_of(&a, worded, Syntax::Routeros).is_empty());
        let twice = format!("{a}{drop}");
        assert!(!differences_of(&a, &twice, Syntax::Routeros).is_empty());
    }

    #[test]
    fn order_is_not_a_difference_but_content_is() {
        let a = "vlan 10\n name Staff\nvlan 20\n name Guests\ninterface Gi0/1\n description x\n";
        let reordered =
            "interface Gi0/1\n description x\nvlan 20\n name Guests\nvlan 10\n name Staff\n";
        assert!(differences_of(a, reordered, Syntax::Ios).is_empty());

        let changed = "vlan 10\n name Staff\ninterface Gi0/1\n description y\n";
        let differences = differences_of(a, changed, Syntax::Ios);
        assert_eq!(
            differences.missing,
            vec![
                "interface Gi0/1 / description x",
                "vlan 20",
                "vlan 20 / name Guests"
            ]
        );
        assert_eq!(
            differences.unexpected,
            vec!["interface Gi0/1 / description y"]
        );
        let hide = Hider::for_patterns(&[]);
        assert!(
            differences
                .describe(2, &hide)
                .contains("missing from the device: `interface Gi0/1 / description x`"),
            "{}",
            differences.describe(2, &hide)
        );
        assert!(differences.describe(2, &hide).contains("and 1 more"));
    }

    #[test]
    fn a_line_is_the_same_however_the_port_in_it_is_spelled() {
        let typed = "interface fa0/1\n description to gi0/1\nmonitor session 1 source interface FastEthernet0/2\nrouter ospf 1\n passive-interface vlan 10\nrouter bgp 65001\n address-family ipv4 unicast\n  neighbor 10.0.0.2 activate\n";
        let printed = "interface FastEthernet0/1\n description to gi0/1\nrouter bgp 65001\n address-family ipv4\n  neighbor 10.0.0.2 activate\n exit-address-family\nrouter ospf 1\n passive-interface Vlan10\nmonitor session 1 source interface Fa0/2\n";
        assert_eq!(
            differences_of(typed, printed, Syntax::Ios),
            Differences::default()
        );
        // Another port is another line, and what somebody wrote about one is
        // text.
        let other = printed
            .replace("Vlan10", "Vlan11")
            .replace("to gi0/1", "to Gi0/1");
        let differences = differences_of(typed, &other, Syntax::Ios);
        assert_eq!(
            differences.missing,
            [
                "interface fa0/1 / description to gi0/1",
                "router ospf 1 / passive-interface vlan 10"
            ]
        );
        assert_eq!(
            differences.unexpected,
            [
                "interface FastEthernet0/1 / description to Gi0/1",
                "router ospf 1 / passive-interface Vlan11"
            ]
        );
    }

    #[test]
    fn a_port_with_nothing_on_it_is_no_difference_and_an_empty_section_that_was_made_is() {
        let all = "hostname SW1\ninterface GigabitEthernet0/1\ninterface GigabitEthernet0/2\n shutdown\ninterface Vlan30\nvlan 30\n";
        let differences = differences_of(all, "hostname SW1\n", Syntax::Ios);
        assert_eq!(
            differences.missing,
            [
                "interface GigabitEthernet0/2",
                "interface GigabitEthernet0/2 / shutdown",
                "interface Vlan30",
                "vlan 30"
            ]
        );
        assert!(
            differences_of("interface Gi0/1\n", "", Syntax::Ios).is_empty()
                && differences_of("", "interface Gi0/1\n", Syntax::Ios).is_empty()
        );
    }

    #[test]
    fn the_classes_of_a_policy_map_in_another_order_are_another_policy() {
        let policy = "class-map match-any VOICE\n match dscp ef\nclass-map match-any VIDEO\n match dscp af41\npolicy-map WAN\n class VOICE\n  priority percent 10\n class VIDEO\n  bandwidth percent 20\n class class-default\n  fair-queue\n";
        // Class maps printed in another order are the same configuration.
        let maps_moved = "class-map match-any VIDEO\n match dscp af41\nclass-map match-any VOICE\n match dscp ef\npolicy-map WAN\n class VOICE\n  priority percent 10\n class VIDEO\n  bandwidth percent 20\n class class-default\n  fair-queue\n";
        assert!(differences_of(policy, maps_moved, Syntax::Ios).is_empty());
        // The same classes in another order are not: video would be served
        // before voice is even looked at.
        let swapped = "class-map match-any VOICE\n match dscp ef\nclass-map match-any VIDEO\n match dscp af41\npolicy-map WAN\n class VIDEO\n  bandwidth percent 20\n class VOICE\n  priority percent 10\n class class-default\n  fair-queue\n";
        let differences = differences_of(policy, swapped, Syntax::Ios);
        assert_eq!(
            differences.missing,
            vec!["policy-map WAN / classes in the order VOICE, VIDEO, class-default"]
        );
        assert_eq!(
            differences.unexpected,
            vec!["policy-map WAN / classes in the order VIDEO, VOICE, class-default"]
        );
        // A class that is on one side only is reported as itself, and does
        // not make the others out of order.
        let added = policy.replace(
            " class class-default\n",
            " class CRITICAL\n  bandwidth percent 5\n class class-default\n",
        );
        let differences = differences_of(policy, &added, Syntax::Ios);
        assert!(differences.missing.is_empty(), "{differences:?}");
        assert_eq!(
            differences.unexpected,
            vec![
                "policy-map WAN / class CRITICAL",
                "policy-map WAN / class CRITICAL / bandwidth percent 5"
            ]
        );
    }

    #[test]
    fn a_line_that_differs_is_named_without_the_secret_in_it() {
        let planned = "enable secret 5 $1$old0$OldEnab1eHashOldEnab1e\nline vty 0 4\n password Pl4inLinePw\n transport input ssh\n";
        let found = "enable secret 5 $1$new0$NewEnab1eHashNewEnab1e\nline vty 0 4\n transport input ssh\nsnmp-server community Intrud3rRW RW\n";
        let sentence =
            differences_of(planned, found, Syntax::Ios).describe(8, &Hider::for_patterns(&[]));
        assert_eq!(
            sentence,
            "missing from the device: `enable secret 5 <hidden>`, `line vty 0 4 / password <hidden>`; \
             on the device but not predicted: `enable secret 5 <hidden>`, `snmp-server community <hidden> RW`"
        );
    }
}
