//! Abbreviations, and why they are refused.
//!
//! A Cisco-style CLI accepts any unambiguous abbreviation: `int gi0/1`,
//! `sw tr al v 10`, `no shut`. A planner that only recognises full keywords
//! would read those lines as something it does not know, under-state their
//! risk, and fail to notice that `sw tr al v 10` is the replacing form of the
//! allowed-VLAN list that black-holes a trunk.
//!
//! Rather than re-implement a device's parser (and get it subtly wrong), the
//! planner refuses abbreviated keywords in a `Lines` intent and says what the
//! line reads as written out, all of the lines at once. Nobody has to type it
//! again, and nothing is sent that a person has not seen in full.
//!
//! The words of a line are read along the commands of the section it is typed
//! into ([`phrases`]), and where those do not go on, against the list below.
//! There only the leading keywords are examined: everything from the first
//! value (`10`, `Gi0/1`, `WEB`) or free-text word (`description to core sw`)
//! onwards is left alone. A word that is not a prefix of any keyword Nocturne
//! knows is *unknown*, not abbreviated: the line is kept as typed, and the
//! caller is told so it can refuse to call the change low risk.

use crate::phrases::{self, Mode, Reading};

/// A word that stands for a keyword without being it: cut short, or in
/// capitals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Short {
    /// Which word of the line it is, from nought.
    pub(crate) at: usize,
    /// The keywords it can stand for. One where there is no doubt.
    pub(crate) stands_for: Vec<&'static str>,
}

/// What the keywords of a line turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// Every one was written out, in the letters a device prints it in.
    Full,
    /// These were not. More than one only where there is no doubt about any.
    Short(Vec<Short>),
    /// A word Nocturne does not know. It may be perfectly valid — a platform
    /// Nocturne has no vocabulary for, or a command added by a newer release —
    /// but its effect cannot be judged.
    Unknown(String),
}

/// Why a word is refused, with the keywords it stands for: a clause.
pub(crate) fn why(word: &str, stands_for: &[&str]) -> String {
    match stands_for {
        [one] if one.eq_ignore_ascii_case(word) => {
            format!("`{word}` must be written in lower case (`{one}`)")
        }
        [one] => format!("`{word}` is an abbreviation of `{one}`"),
        several => format!(
            "`{word}` is an abbreviation ({})",
            several
                .iter()
                .take(4)
                .map(|keyword| format!("`{keyword}`"))
                .collect::<Vec<_>>()
                .join(" or ")
        ),
    }
}

/// Examine the keywords of one configuration line, typed in `mode` (`None`:
/// in a section whose commands are not known). `shown` is the line with its
/// secret value hidden.
///
/// Along the commands the line is read as it was typed: a value is where a
/// command has one, and is never the word that is reported, while the rules
/// that hide values take `ver` in `snmp-server host 10.1.1.1 ver 2c …` for the
/// community. The list only knows words, so it is given the line as it is
/// shown: a password in lower-case letters is no keyword cut short.
pub(crate) fn look(line: &str, shown: &str, mode: Option<Mode>) -> Look {
    let words: Vec<&str> = line.split_whitespace().collect();
    let shown: Vec<&str> = shown.split_whitespace().collect();
    // What is negated is a command like any other.
    let first = match words.as_slice() {
        [word, _, ..] => negates(word),
        _ => None,
    };
    let look = look_at(&words, &shown, usize::from(first.is_some()), mode);
    // `No shutdown`, as a phone writes it, takes something away on the device
    // and would be a line more in the prediction.
    let Some(no) = first.filter(|no| *no != words[0]) else {
        return look;
    };
    let no = Short {
        at: 0,
        stands_for: vec![no],
    };
    match look {
        Look::Short(short) if short.iter().any(|word| word.stands_for.len() > 1) => {
            Look::Short(short)
        }
        Look::Short(short) => Look::Short([vec![no], short].concat()),
        _ => Look::Short(vec![no]),
    }
}

/// The same for the words from `first` on.
fn look_at(words: &[&str], shown: &[&str], first: usize, mode: Option<Mode>) -> Look {
    let mut known = 0;
    if let Some(mode) = mode {
        // A device reads a command its mode does not have in the mode above.
        let mut readings = phrases::readings(&words[first..], mode);
        if readings.is_empty() && mode != Mode::Global {
            readings = phrases::readings(&words[first..], Mode::Global);
        }
        let short = short_words(&readings, &words[first..], first);
        if !short.is_empty() {
            return Look::Short(short);
        }
        if let [reading] = readings.as_slice() {
            known = first + reading.words.len();
        }
    }
    match leading_keywords(shown, known) {
        // A hidden value of several words stands in front of it: it is none of
        // the leading keywords.
        Look::Short(short)
            if short
                .iter()
                .any(|word| words.get(word.at) != shown.get(word.at)) =>
        {
            Look::Full
        }
        look => look,
    }
}

/// The word that turns the line after it round, whatever its letters.
fn negates(word: &str) -> Option<&'static str> {
    ["no", "undo", "default"]
        .into_iter()
        .find(|negates| word.eq_ignore_ascii_case(negates))
}

/// The words that are not what they stand for, in every way the line reads:
/// all of them where there is one way, and otherwise the first word on which
/// the ways part.
fn short_words(readings: &[Reading], words: &[&str], first: usize) -> Vec<Short> {
    let is_short = |typed: &str, known: &str| {
        typed != known
            // Printed with a capital in one place and without in another
            // (`encapsulation dot1Q`, `switchport trunk encapsulation dot1q`).
            && !(typed.eq_ignore_ascii_case(known) && known.contains(char::is_uppercase))
    };
    let mut short = Vec::new();
    for (at, typed) in words.iter().enumerate() {
        let mut stands_for: Vec<&'static str> = Vec::new();
        let mut a_value = false;
        for reading in readings {
            match reading.words.get(at).copied().flatten() {
                Some(known) if !stands_for.contains(&known) => stands_for.push(known),
                Some(_) => {}
                None => a_value = true,
            }
        }
        // It may be what somebody called something.
        if a_value {
            continue;
        }
        let word = Short {
            at: first + at,
            stands_for,
        };
        match word.stands_for.as_slice() {
            [] => {}
            [one] if !is_short(typed, one) => {}
            [_] => short.push(word),
            _ => return vec![word],
        }
    }
    short
}

/// The leading keywords against the list. The first `known` words are known to
/// be right.
fn leading_keywords(words: &[&str], known: usize) -> Look {
    let short =
        |at: usize, stands_for: Vec<&'static str>| Look::Short(vec![Short { at, stands_for }]);
    let mut skip_next = false;
    // Keywords that may stand between a `NAMED` keyword and the name.
    let mut qualifiers: &[&'static str] = &[];
    // The keyword before this word: `cos` is the word itself only where a
    // marking is meant (see `COS_AFTER`).
    let mut previous: Option<String> = None;
    for (at, raw) in words.iter().enumerate() {
        let token = raw.trim_end_matches(',');
        let lower = token.to_ascii_lowercase();
        if skip_next {
            // `class-map match-any NAME`, `service-policy output NAME`: the
            // name is the word after the qualifier, which is a keyword.
            if let Some(qualifier) = qualifiers.iter().find(|known| **known == lower) {
                if token != lower && at >= known {
                    return short(at, vec![qualifier]);
                }
                qualifiers = &[];
                continue;
            }
            // A qualifier cut short with the name still to come
            // (`service-policy inp WAN`, `class-map match-an VOICE`) is an
            // abbreviation like any other: the device completes it, so it is
            // not what the device prints back, and the line that attaches a
            // policy is not recognised as one by the rules that read it. A
            // last word is the name: a child policy (`service-policy in`).
            let cut: Vec<&'static str> = qualifiers
                .iter()
                .copied()
                .filter(|qualifier| qualifier.starts_with(&lower))
                .collect();
            if !cut.is_empty() && at + 1 < words.len() && at >= known {
                return short(at, cut);
            }
            // The word after `username` (and friends) is a name somebody chose.
            skip_next = false;
            qualifiers = &[];
            continue;
        }
        if token.is_empty() {
            return Look::Full;
        }
        // `cos` is also the start of `cost` (`ip ospf cost`, `spanning-tree
        // cost`): anywhere a marking is not meant it is that abbreviation,
        // refused as it always was.
        let cut_cost = lower == "cos"
            && !previous
                .as_deref()
                .is_some_and(|word| COS_AFTER.contains(&word));
        if let Some(keyword) = keyword(&lower).filter(|_| !cut_cost) {
            if token != lower && at >= known && !EITHER_CASE.contains(&keyword) {
                // Behind words that are not all known it is as likely what
                // somebody called something (`ip nat inside source list NAT`,
                // `aaa authentication login CON local`), and written small it
                // would be another one.
                if at > 0 && is_capitals(token) {
                    return Look::Unknown(token.to_string());
                }
                return short(at, vec![keyword]);
            }
            if FREE_TEXT.contains(&keyword) || VALUES.contains(&keyword) {
                // The rest of the line is a value chosen by a human.
                return Look::Full;
            }
            if keyword == "interface" {
                // What follows is a name, in two words as well as in one:
                // `Vlan 99` is no keyword in capitals, and the `fa` of
                // `fa 0/1` no `fair-queue` cut short. So it is after `range`.
                let name = at + 1 + usize::from(words.get(at + 1) == Some(&"range"));
                let (kind, number) = (words.get(name), words.get(name + 1));
                if kind.is_some_and(|word| !word.eq_ignore_ascii_case("range"))
                    && number.is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit()))
                {
                    return Look::Full;
                }
            }
            skip_next = NAMED.contains(&keyword);
            qualifiers = match keyword {
                "class-map" => &["match-any", "match-all"],
                "service-policy" => &["input", "output"],
                "access-group" => &["name"],
                _ => &[],
            };
            previous = Some(lower);
            continue;
        }
        let letters = |lower_only: bool| {
            token.chars().all(|c| {
                c.is_ascii_lowercase()
                    || (!lower_only && c.is_ascii_uppercase())
                    || c == '-'
                    || c == '_'
            })
        };
        // A line starts with a keyword, whatever its case: `Inter vlan 99` is
        // one cut short, and further on in a line a word in capitals is a
        // label.
        let starts = previous
            .as_deref()
            .is_none_or(|word| matches!(word, "no" | "undo" | "default"));
        if !letters(!starts) {
            // A value: an interface name, an address, a number, a label.
            return Look::Full;
        }
        if at < known {
            previous = Some(lower);
            continue;
        }
        let stands_for: Vec<&'static str> = KEYWORDS
            .iter()
            .copied()
            .filter(|keyword| keyword.starts_with(&lower) && *keyword != lower)
            .collect();
        return if stands_for.is_empty() {
            Look::Unknown(token.to_string())
        } else {
            short(at, stands_for)
        };
    }
    Look::Full
}

/// Words the IOS family prints with a capital in one command and without in
/// another.
const EITHER_CASE: &[&str] = &["dot1q"];

/// The keywords `cos` follows where it means a class-of-service marking:
/// `match cos`, `set cos`, `mls qos trust cos`, `mls qos cos 5`, `switchport
/// priority extend cos 3`.
const COS_AFTER: &[&str] = &["extend", "match", "set", "trust", "qos"];

fn is_capitals(word: &str) -> bool {
    !word.contains(|c: char| c.is_ascii_lowercase())
}

fn keyword(lower: &str) -> Option<&'static str> {
    KEYWORDS.binary_search(&lower).ok().map(|at| KEYWORDS[at])
}

/// Keywords after which the next word is a name, not a keyword. A class or a
/// policy is named by whoever wrote it, in any case: `class voice`,
/// `service-policy input int` (after an optional qualifier, see
/// `leading_keywords`).
/// So is an access list, which is as often named after what it does
/// (`ip access-list extended DROP`, `ip access-group POLICE in`, `match
/// access-group name DSCP`) as after a word of the QoS vocabulary.
const NAMED: &[&str] = &[
    "username",
    "vrf",
    "route-map",
    "class",
    "class-map",
    "policy-map",
    "service-policy",
    "extended",
    "standard",
    "access-group",
    "prefix-list",
    "keychain",
    "tacacs-server",
    "radius-server",
    "track",
];

/// Keywords after which the rest of the line is values: markings by number
/// or name (`match dscp ef af41`, `set cos 5`), whatever words they are.
const VALUES: &[&str] = &["dscp", "cos", "precedence"];

/// Keywords after which the rest of the line is free text.
const FREE_TEXT: &[&str] = &[
    "description",
    "name",
    "banner",
    "remark",
    "hostname",
    "alias",
    "contact",
    "location",
    "key-string",
    "comment",
];

/// Configuration keywords Nocturne knows, sorted (`binary_search`).
///
/// It does not have to be complete: a word that is not here and is not a
/// prefix of anything here is reported as unknown, which keeps the line but
/// stops the change from being called low risk. But what *is* a word and
/// starts a longer one has to be here beside it (`proxy` beside `proxy-arp`,
/// `up` beside `uplinkfast`), or nobody can send a line with it.
const KEYWORDS: &[&str] = &[
    "aaa",
    "access",
    "access-class",
    "access-group",
    "access-list",
    "accounting",
    "activate",
    "add",
    "address",
    "address-family",
    "alias",
    "all",
    "allow",
    "allowed",
    "any",
    "area",
    "arp",
    "auth",
    "authentication",
    "authorization",
    "auto",
    "auto-cost",
    "aux",
    "average",
    "backup",
    "band",
    "bandwidth",
    "banner",
    "bgp",
    "boot",
    "both",
    "bpdu",
    "bpduguard",
    "bridge",
    "bridge-domain",
    "broadcast",
    "cdp",
    "channel-group",
    "channel-protocol",
    "cir",
    "class",
    "class-default",
    "class-map",
    "clock",
    "comment",
    "compress",
    "con",
    "conform-action",
    "connect",
    "connected",
    "console",
    "contact",
    "cos",
    "cost",
    "crypto",
    "dead-interval",
    "default",
    "default-information",
    "default-router",
    "defaultoriginate",
    "delay",
    "deny",
    "description",
    "dh",
    "dhcp",
    "dhcpv6",
    "disable",
    "domain",
    "domain-list",
    "domain-lookup",
    "domain-name",
    "dot1q",
    "drop",
    "dscp",
    "duplex",
    "dynamic",
    "edge",
    "enable",
    "encapsulation",
    "end",
    "eq",
    "errdisable",
    "exceed-action",
    "except",
    "exec",
    "exec-timeout",
    "exit",
    "exit-address-family",
    "exit-af-interface",
    "exit-af-topology",
    "exit-peer-policy",
    "exit-peer-session",
    "exit-service-family",
    "exit-vrf",
    "exp",
    "export",
    "extend",
    "extended",
    "fair-queue",
    "filter",
    "first",
    "flow",
    "flowcontrol",
    "forward",
    "forward-protocol",
    "forwarding",
    "full",
    "gateway",
    "global",
    "gt",
    "guard",
    "half",
    "hello",
    "hello-interval",
    "helper-address",
    "history",
    "host",
    "hostname",
    "http",
    "icmp",
    "id",
    "idle",
    "igmp",
    "import",
    "in",
    "input",
    "inside",
    "instance",
    "interface",
    "ip",
    "ipv6",
    "isis",
    "key",
    "key-string",
    "keychain",
    "lacp",
    "last",
    "lease",
    "level",
    "limit",
    "line",
    "link",
    "link-status",
    "list",
    "lldp",
    "load",
    "load-interval",
    "local",
    "location",
    "log",
    "logging",
    "login",
    "loop",
    "loopback",
    "lt",
    "mac",
    "mac-address",
    "match",
    "match-all",
    "match-any",
    "max",
    "maximum",
    "maximum-paths",
    "md5",
    "member",
    "mls",
    "mode",
    "monitor",
    "monitoring",
    "motd",
    "mst",
    "mtu",
    "multicast",
    "name",
    "name-server",
    "nameif",
    "nat",
    "native",
    "negotiate",
    "negotiation",
    "neighbor",
    "net",
    "network",
    "next-hop",
    "no",
    "none",
    "nonegotiate",
    "nssa",
    "ntp",
    "ospf",
    "out",
    "output",
    "outside",
    "overload",
    "pagp",
    "passive",
    "passive-interface",
    "password",
    "peer",
    "percent",
    "permit",
    "pim",
    "poe",
    "point-to-point",
    "police",
    "policy",
    "policy-map",
    "port",
    "port-channel",
    "port-priority",
    "portfast",
    "power",
    "ppp",
    "pppoe",
    "pre-share",
    "pre-shared-key",
    "precedence",
    "preempt",
    "prefix",
    "prefix-list",
    "primary",
    "priority",
    "priority-queue",
    "priv",
    "private-vlan",
    "privilege",
    "protocol",
    "proxy",
    "proxy-arp",
    "pvst",
    "qos",
    "queue",
    "queue-limit",
    "radius",
    "random-detect",
    "range",
    "rapid-pvst",
    "rate",
    "rate-limit",
    "receive",
    "redirect",
    "redistribute",
    "redundancy",
    "remaining",
    "remark",
    "remote",
    "remote-as",
    "remove",
    "reset",
    "restrict",
    "root",
    "route",
    "route-map",
    "route-static",
    "router",
    "router-id",
    "routing",
    "rp-address",
    "run",
    "runts",
    "schedule",
    "scheduler",
    "secondary",
    "secret",
    "send",
    "seq",
    "sequence",
    "serve",
    "server",
    "service",
    "service-policy",
    "session",
    "set",
    "shape",
    "shutdown",
    "snmp",
    "snmp-server",
    "source",
    "source-interface",
    "spanning-tree",
    "speed",
    "ssh",
    "standard",
    "standby",
    "static",
    "sticky",
    "storm-control",
    "stub",
    "summary",
    "summary-address",
    "suppress",
    "switch",
    "switchport",
    "sysname",
    "system",
    "tacacs",
    "tacacs-server",
    "tag",
    "tcp",
    "telnet",
    "time",
    "timeout",
    "timer",
    "timers",
    "timezone",
    "track",
    "traffic",
    "transmit",
    "transport",
    "trap",
    "trap-source",
    "traps",
    "trunk",
    "trust",
    "trusted",
    "tunnel",
    "udld",
    "udp",
    "undo",
    "unicast",
    "untrusted",
    "up",
    "uplink",
    "uplinkfast",
    "use",
    "user",
    "username",
    "version",
    "violate-action",
    "vlan",
    "vlans",
    "voice",
    "vrf",
    "vrrp",
    "vrrpv3",
    "vtp",
    "vty",
    "wait",
    "write",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    enum Verdict {
        Full,
        Refuse(String),
        Unknown(String),
    }

    /// What is said of a line by itself, wherever it is typed.
    fn inspect(line: &str) -> Verdict {
        match look(line, line, None) {
            Look::Full => Verdict::Full,
            Look::Unknown(word) => Verdict::Unknown(word),
            Look::Short(short) => {
                let words: Vec<&str> = line.split_whitespace().collect();
                Verdict::Refuse(why(words[short[0].at], &short[0].stands_for))
            }
        }
    }

    #[test]
    fn the_words_of_a_line_are_read_along_the_commands_of_its_section() {
        let shorts = |line: &str, mode: Mode| match look(line, line, Some(mode)) {
            Look::Short(short) => short
                .into_iter()
                .map(|word| (word.at, word.stands_for))
                .collect(),
            _ => Vec::new(),
        };
        // Each of these words is short for several, and for one where it
        // stands.
        assert_eq!(
            shorts("sw acc vl 10", Mode::Interface),
            [
                (0, vec!["switchport"]),
                (1, vec!["access"]),
                (2, vec!["vlan"])
            ]
        );
        assert_eq!(shorts("no shut", Mode::Interface), [(1, vec!["shutdown"])]);
        // `add` is a word, of another command.
        assert_eq!(
            shorts("ip add 10.0.0.1 255.255.255.0", Mode::Interface),
            [(1, vec!["address"])]
        );
        assert_eq!(
            shorts("switchport trunk allowed vlan add 10", Mode::Interface),
            []
        );
        // Behind a value as well.
        assert_eq!(
            shorts("channel-group 1 mode act", Mode::Interface),
            [(3, vec!["active"])]
        );
        // A command of the mode above.
        assert_eq!(shorts("host SW2", Mode::Interface), [(0, vec!["hostname"])]);
        // In doubt it is one word, and all it can be.
        assert_eq!(
            shorts("channel-group 1 mode a", Mode::Interface),
            [(3, vec!["active", "auto"])]
        );
        // Capitals are other letters than the device prints.
        assert_eq!(
            shorts("Switchport MODE access", Mode::Interface),
            [(0, vec!["switchport"]), (1, vec!["mode"])]
        );
        // Where a device prints one, it is right either way.
        for line in ["encapsulation dot1Q 100", "encapsulation dot1q 100"] {
            assert_eq!(
                look(line, line, Some(Mode::Interface)),
                Look::Full,
                "{line}"
            );
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
        // What the section does not know is looked up in the list.
        assert_eq!(
            look(
                "frobnicate the-widget",
                "frobnicate the-widget",
                Some(Mode::Interface)
            ),
            Look::Unknown("frobnicate".into())
        );
        assert_eq!(
            shorts("permit tc any any eq 80", Mode::AccessList),
            [(1, vec!["tcp"])]
        );
    }

    #[test]
    fn the_keyword_list_is_sorted_and_unique() {
        let mut sorted = KEYWORDS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted, KEYWORDS,
            "KEYWORDS must be sorted for binary_search"
        );
    }

    #[test]
    fn full_lines_pass() {
        for line in [
            "interface GigabitEthernet0/1",
            "switchport trunk allowed vlan add 10,20",
            "no shutdown",
            "ip address 10.0.0.2 255.255.255.0",
            "description to core sw",
            "name Voice",
            "banner motd ^C Keep out ^C",
            "spanning-tree portfast",
            "vlan 30",
            "ntp server 192.0.2.1",
            "ip access-list extended WEB",
            "permit tcp any any eq 80",
            "line vty 0 4",
            "exit",
            "",
        ] {
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
    }

    #[test]
    fn abbreviations_are_refused_with_the_full_form() {
        let message = match inspect("int gi0/1") {
            Verdict::Refuse(message) => message,
            other => panic!("expected a refusal, got {other:?}"),
        };
        assert!(message.contains("`interface`"), "{message}");

        let message = match inspect("sw tr al v 10") {
            Verdict::Refuse(message) => message,
            other => panic!("expected a refusal, got {other:?}"),
        };
        assert!(message.contains("`switchport`"), "{message}");

        assert!(matches!(inspect("no shut"), Verdict::Refuse(_)));
        assert!(matches!(inspect("desc uplink"), Verdict::Refuse(_)));
        assert!(matches!(inspect("spanning-tree portf"), Verdict::Refuse(_)));
        // Ambiguous abbreviations name the candidates.
        match inspect("se something") {
            Verdict::Refuse(message) => assert!(message.contains(" or "), "{message}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn keywords_must_be_lower_case_so_that_text_can_be_compared() {
        match inspect("INTERFACE Gi0/1") {
            Verdict::Refuse(message) => assert!(message.contains("lower case"), "{message}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
        assert!(matches!(
            inspect("  Switchport   Mode   trunk "),
            Verdict::Refuse(_)
        ));
        // A label in capitals is a value, not a keyword, and one that happens
        // to be a keyword is left to whoever reads the plan: in small letters
        // it is another list.
        assert_eq!(inspect("ip access-list extended WEB"), Verdict::Full);
        assert_eq!(
            inspect("ip nat inside source list NAT pool P overload"),
            Verdict::Unknown("NAT".into())
        );
    }

    #[test]
    fn the_name_of_an_interface_is_a_name_in_two_words_as_well() {
        for line in [
            "interface Vlan 99",
            "interface VLAN 99",
            "interface vlan 99",
            "interface fa 0/1",
            "interface gi 0/1",
            "interface Port-channel 1",
            "no interface Vlan 99",
            "default interface fa 0/1",
            "ip nat inside source list 1 interface fa 0/1 overload",
        ] {
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
        // The keyword in front of it is a keyword like any other.
        for line in [
            "int fa 0/1",
            "int vlan 99",
            "INTERFACE Vlan 99",
            "Inter vlan 99",
            "no INT vlan 99",
        ] {
            assert!(
                matches!(inspect(line), Verdict::Refuse(message) if message.contains("`interface`")),
                "{line}"
            );
        }
    }

    #[test]
    fn a_class_or_policy_name_is_a_name_in_any_case() {
        // The word after `class-map` used to be skipped as the name, and for
        // `class-map match-any NAME` that word is `match-any`: the name was
        // then examined as a keyword — refused in capitals, unknown in lower
        // case, and refused outright where it looked like an abbreviation.
        for line in [
            "class-map match-any voice",
            "class-map match-all voice",
            "class-map match-any VOICE",
            "class-map voice",
            "policy-map voice",
            "class voice",
            "class VOICE",
            "class net",
            "class class-default",
            "service-policy output voice",
            "service-policy input int",
            "service-policy WAN-EDGE",
            "no class-map match-any int",
        ] {
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
        // The qualifier is a keyword like any other.
        assert!(matches!(
            inspect("class-map MATCH-ANY voice"),
            Verdict::Refuse(message) if message.contains("lower case")
        ));
    }

    #[test]
    fn the_words_of_modular_qos_are_words_not_abbreviations_of_others() {
        for line in [
            "set cos 5",
            "match cos 3 4",
            "match dscp ef af41",
            "match ip dscp cs5",
            "set dscp ef",
            "match precedence 5",
            "priority percent 10",
            "bandwidth remaining percent 30",
            "shape average 50000000",
            "police cir 8000 conform-action transmit exceed-action drop",
            "conform-action transmit",
            "exceed-action drop",
            "violate-action drop",
            "random-detect",
            "fair-queue",
            "queue-limit 64 packets",
            "mls qos",
            "mls qos trust dscp",
            "priority-queue out",
            "rate-limit output 8000 1500 2000 conform-action transmit exceed-action drop",
        ] {
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
        // Cut short, they are still refused.
        assert!(matches!(inspect("pol 8000"), Verdict::Refuse(_)));
        assert!(matches!(inspect("shape av 8000"), Verdict::Refuse(_)));
    }

    #[test]
    fn the_new_words_let_nothing_through_that_was_refused_before() {
        // Each of these was refused before the QoS words were known, and is
        // still: a qualifier cut short in front of the name is an
        // abbreviation, not the name, and `cos` outside a marking is the
        // start of `cost`. The device would complete each one, so what it
        // prints back is not what was sent.
        for (line, full) in [
            ("service-policy inp WAN-EDGE", "`input`"),
            ("service-policy i WAN-EDGE", "`input`"),
            ("service-policy o WAN-EDGE", "`output`"),
            ("service-policy outp shape", "`output`"),
            ("class-map match-an VOICE", "`match-any`"),
            ("class-map m VOICE", "`match-any` or `match-all`"),
            ("ip ospf cos 10", "`cost`"),
            ("spanning-tree cos 19", "`cost`"),
        ] {
            match inspect(line) {
                Verdict::Refuse(message) => assert!(message.contains(full), "{line}: {message}"),
                other => panic!("`{line}` is let through: {other:?}"),
            }
        }
        // As a name — the last word, a child policy — such a word is a name.
        for line in [
            "service-policy in",
            "service-policy o",
            "class-map m",
            "match cos 5",
            "set cos 5",
            "mls qos trust cos",
            "mls qos cos 5",
        ] {
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
    }

    #[test]
    fn an_access_list_named_like_a_qos_word_is_a_name() {
        // `drop`, `police`, `dscp` and `cos` are keywords now; an access list
        // is often named after what it is for, in capitals.
        for line in [
            "ip access-list extended DROP",
            "ip access-list standard POLICE",
            "ip access-list extended dscp",
            "ip access-group DROP in",
            "ip access-group 101 out",
            "match access-group name DSCP",
            "match access-group 101",
        ] {
            assert_eq!(inspect(line), Verdict::Full, "{line}");
        }
        // What follows the name is still read.
        assert!(matches!(
            inspect("ip access-group DROP i"),
            Verdict::Refuse(message) if message.contains("abbreviation")
        ));
    }

    #[test]
    fn unknown_words_are_reported_as_unknown_not_guessed() {
        assert_eq!(
            inspect("frobnicate the-widget"),
            Verdict::Unknown("frobnicate".into())
        );
        assert_eq!(
            inspect("switchport frobnicate"),
            Verdict::Unknown("frobnicate".into())
        );
    }
}
