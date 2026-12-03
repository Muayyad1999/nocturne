//! Comparing a configuration with another one.
//!
//! Rendered text is the wrong thing to compare: a device puts a new `vlan 30`
//! among the other VLANs while the prediction appends it at the end, and
//! nobody would call that a difference. What matters is the set of lines and
//! the section each one is in, so that is what is compared — and what is
//! reported when they differ.

use std::collections::BTreeSet;

use nocturne_drivers::hier::{ConfigTree, Node, Syntax};

use crate::redact::Hider;

/// Every line of a configuration, each with the section it sits in.
pub fn lines_of(tree: &ConfigTree) -> BTreeSet<String> {
    fn walk(nodes: &[Node], prefix: &str, out: &mut BTreeSet<String>) {
        for node in nodes {
            let path = if prefix.is_empty() {
                node.text.trim().to_string()
            } else {
                format!("{prefix} / {}", node.text.trim())
            };
            out.insert(path.clone());
            walk(&node.children, &path, out);
        }
    }
    let mut lines = BTreeSet::new();
    walk(&tree.roots, "", &mut lines);
    lines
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

pub fn differences(expected: &ConfigTree, actual: &ConfigTree) -> Differences {
    let (wanted, found) = (lines_of(expected), lines_of(actual));
    let mut differences = Differences {
        missing: wanted.difference(&found).cloned().collect(),
        unexpected: found.difference(&wanted).cloned().collect(),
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
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
