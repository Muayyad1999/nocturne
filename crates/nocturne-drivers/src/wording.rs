//! One setting in two ways of writing it.
//!
//! A device keeps what a line says and not how it was typed, and prints it in
//! words of its own: `exec-timeout 5` comes back as `exec-timeout 5 0`,
//! `permit tcp any any eq 80` as `… eq www`. Held against its text, such a
//! line is missing after the change and another one is there that nobody sent,
//! and a right change is undone.
//!
//! * [`plain`] gives what every way to write a line has in common. It is made
//!   for comparing and is no line to send or to show.
//! * [`printed`] gives the line the way a device will print it, as far as that
//!   is known: where releases differ, the device's own configuration decides
//!   (one that has `ip domain name` somewhere writes it so everywhere).
//! * [`Number`]s of the entries of an access list, which some releases print
//!   and others keep to themselves.
//!
//! What is here holds for the whole family that models its command line on
//! IOS; where a maker differs from it, the two ways to write a line do not
//! mean two things on any of them. What only one device type does is a rule in
//! its profile (`config.equal_words`, [`EqualWords`]). Which lines are here and
//! where each is from is the table "What a device writes in its own words" in
//! `docs/dev/features/changes.md`.

use std::borrow::Cow;
use std::net::Ipv4Addr;
use std::sync::LazyLock;

use regex::Regex;

use crate::hier::numbered_kind;

/// How a line is wanted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    /// For comparing: every way to write it is the same text.
    Plain,
    /// For a person: the way devices print it.
    Printed,
}

/// Which grammar the entries of an access list have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Standard,
    Extended,
}

/// The access list a section is, by its header.
pub fn list_of(section: &str) -> Option<List> {
    let mut words = section.split_whitespace();
    match (words.next()?, words.next()?) {
        ("ip", "access-list") => match words.next()? {
            "standard" => Some(List::Standard),
            // NX-OS and EOS have no word for it: `ip access-list WEB`.
            _ => Some(List::Extended),
        },
        ("access-list", number) => kind_of(number),
        _ => None,
    }
}

fn kind_of(number: &str) -> Option<List> {
    match numbered_kind(number)? {
        "standard" => Some(List::Standard),
        _ => Some(List::Extended),
    }
}

/// What every way to write `line` has in common, in the section `section` (the
/// header of the innermost one that is open, nothing at the top level).
pub fn plain<'a>(section: &str, line: &'a str) -> Cow<'a, str> {
    match said(section, line, Style::Plain) {
        Some(plain) => Cow::Owned(plain),
        None => Cow::Borrowed(line),
    }
}

/// Whether two lines of one section say the same.
pub fn same(section: &str, one: &str, other: &str) -> bool {
    one == other || plain(section, one) == plain(section, other)
}

fn said(section: &str, line: &str, style: Style) -> Option<String> {
    if let Some(positive) = line.strip_prefix("no ") {
        return said(section, positive, style).map(|positive| format!("no {positive}"));
    }
    if line.starts_with("banner ") {
        return banner(line, style);
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    if let Some(list) = list_of(section) {
        let (number, entry) = numbered(line);
        let entry = entry_said(list, entry, style)?;
        return Some(match number {
            Some(number) => format!("{number} {entry}"),
            None => entry,
        });
    }
    let out = match words.as_slice() {
        ["access-list", number, entry @ ..] => {
            let entry = entry_said(kind_of(number)?, &entry.join(" "), style)?;
            return Some(format!("access-list {number} {entry}"));
        }
        ["ip", "domain-name", rest @ ..] => joined(&["ip", "domain", "name"], rest),
        ["ip", "domain-lookup", rest @ ..] => joined(&["ip", "domain", "lookup"], rest),
        ["ip", "domain-list", rest @ ..] => joined(&["ip", "domain", "list"], rest),
        ["ip", "address" | "route", ..] if line.contains('/') => with_masks(&words),
        ["network", address, prefix] if prefix.starts_with('/') => {
            format!("network {address} {}", mask(prefix[1..].parse().ok()?)?)
        }
        ["network", _, _, "area", _] | ["area", ..] => with_numbered_areas(&words),
        ["logging", address, rest @ ..] if address.parse::<Ipv4Addr>().is_ok() => {
            joined(&["logging", "host", address], rest)
        }
        ["snmp-server", "community", community, rest @ ..] => {
            let rest: Vec<String> = rest
                .iter()
                .map(|word| match word.to_ascii_lowercase().as_str() {
                    "ro" => "RO".to_string(),
                    "rw" => "RW".to_string(),
                    _ => word.to_string(),
                })
                .collect();
            let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
            joined(&["snmp-server", "community", community], &rest)
        }
        ["spanning-tree", "portfast", "edge", rest @ ..] => {
            joined(&["spanning-tree", "portfast"], rest)
        }
        ["exec-timeout", minutes] => format!("exec-timeout {minutes} 0"),
        ["clock", "timezone", zone, hours] => format!("clock timezone {zone} {hours} 0"),
        ["storm-control", kind, "level", levels @ ..]
            if !levels.is_empty() && levels.iter().all(|level| level.parse::<f64>().is_ok()) =>
        {
            let levels: Vec<String> = levels
                .iter()
                .filter_map(|level| level.parse::<f64>().ok())
                .map(|level| format!("{level:.2}"))
                .collect();
            format!("storm-control {kind} level {}", levels.join(" "))
        }
        ["encapsulation", kind, rest @ ..] if kind.eq_ignore_ascii_case("dot1q") => {
            joined(&["encapsulation", "dot1Q"], rest)
        }
        ["police", "cir", ..] | ["police", ..] if rate_at(&words, 1).is_some() => {
            policed(&words, style)?
        }
        ["shape", kind, rate, rest @ ..] if bits(rate).is_some() => {
            format!("shape {kind} {}", joined(&[&bits(rate)?.to_string()], rest))
        }
        // The level every user has, and the one `enable` asks for. Whether a
        // device prints them is not known.
        ["username", name, "privilege", "1", rest @ ..]
            if !rest.is_empty() && style == Style::Plain =>
        {
            return Some(
                said(section, &joined(&["username", name], rest), style)
                    .unwrap_or_else(|| joined(&["username", name], rest)),
            );
        }
        ["enable", "secret", "level", "15", rest @ ..]
            if !rest.is_empty() && style == Style::Plain =>
        {
            return Some(
                said(section, &joined(&["enable", "secret"], rest), style)
                    .unwrap_or_else(|| joined(&["enable", "secret"], rest)),
            );
        }
        // `0` says that what follows is the value itself, as it is without it.
        // Some lines are printed with it and some are not.
        _ if style == Style::Plain => return without_nought(&words),
        _ => return None,
    };
    (out != line).then_some(out)
}

fn joined(start: &[&str], rest: &[&str]) -> String {
    [start, rest].concat().join(" ")
}

/// `password 0 X` → `password X`.
fn without_nought(words: &[&str]) -> Option<String> {
    let at = words.windows(3).position(|next| {
        matches!(
            next[0],
            "password" | "secret" | "key" | "key-string" | "md5" | "pre-shared-key"
        ) && next[1] == "0"
    })?;
    Some([&words[..=at], &words[at + 2..]].concat().join(" "))
}

/// `24` → `255.255.255.0`.
fn mask(length: u32) -> Option<Ipv4Addr> {
    (length <= 32).then(|| Ipv4Addr::from(u32::MAX.checked_shl(32 - length).unwrap_or(0)))
}

/// `10.1.1.0/24` → (`10.1.1.0`, 24).
fn prefix(word: &str) -> Option<(Ipv4Addr, u32)> {
    let (address, length) = word.split_once('/')?;
    let length = length.parse().ok().filter(|length| *length <= 32)?;
    Some((address.parse().ok()?, length))
}

/// An address with the length of its network written out as a mask, which is
/// how IOS has it; NX-OS and EOS print the length whichever was typed.
fn with_masks(words: &[&str]) -> String {
    words
        .iter()
        .map(
            |word| match prefix(word).and_then(|(ip, length)| Some((ip, mask(length)?))) {
                Some((address, mask)) => format!("{address} {mask}"),
                None => word.to_string(),
            },
        )
        .collect::<Vec<_>>()
        .join(" ")
}

/// `area 0.0.0.10` and `area 10` are one area.
fn with_numbered_areas(words: &[&str]) -> String {
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut area = false;
    for word in words {
        out.push(match word.parse::<Ipv4Addr>() {
            Ok(number) if area => u32::from(number).to_string(),
            _ => word.to_string(),
        });
        area = *word == "area";
    }
    out.join(" ")
}

/// `10m` → 10000000.
fn bits(rate: &str) -> Option<u64> {
    let (number, times) = match rate.char_indices().last()? {
        (at, 'k' | 'K') => (&rate[..at], 1_000),
        (at, 'm' | 'M') => (&rate[..at], 1_000_000),
        (at, 'g' | 'G') => (&rate[..at], 1_000_000_000),
        _ => (rate, 1),
    };
    number.parse::<u64>().ok()?.checked_mul(times)
}

fn rate_at(words: &[&str], at: usize) -> Option<u64> {
    let at = at + usize::from(words.get(at) == Some(&"cir"));
    bits(words.get(at)?)
}

/// `police 10m` is `police cir 10000000`. Printed, the word that was left out
/// stays out: whether a device adds it is not known.
fn policed(words: &[&str], style: Style) -> Option<String> {
    let rate = rate_at(words, 1)?;
    let named = words.get(1) == Some(&"cir");
    let rest = &words[2 + usize::from(named)..];
    let cir = if named || style == Style::Plain {
        "cir "
    } else {
        ""
    };
    Some(joined(&[&format!("police {cir}{rate}")], rest))
}

static BANNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)^banner\s+(\S+)\s+(\^C|\x03|\S)(.*)$").expect("banner pattern")
});

/// A banner is its text, whichever sign stands at both ends of it.
fn banner(line: &str, style: Style) -> Option<String> {
    let found = BANNER.captures(line)?;
    let (kind, sign, rest) = (&found[1], &found[2], &found[3]);
    let text = rest.split(sign).next().unwrap_or(rest);
    let text: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    let text = text.join("\n");
    match style {
        Style::Plain => Some(format!("banner {kind} ^C{text}^C")),
        Style::Printed => (sign != "^C").then(|| format!("banner {kind} ^C{text}^C")),
    }
}

// ------------------------------------------------------------ access lists

/// The number of an entry of an access list, where it has one, and what the
/// entry says.
pub fn numbered(entry: &str) -> (Option<u32>, &str) {
    let entry = entry.trim();
    match entry.split_once(' ') {
        Some((number, rest)) => match number.parse() {
            Ok(number) => (Some(number), rest.trim_start()),
            Err(_) => (None, entry),
        },
        None => (None, entry),
    }
}

/// The names the IOS family prints for the numbers of ports, from "Cisco IOS
/// Security Command Reference", `permit (IP)`. A number that two names have is
/// printed by the first.
const TCP: &[(&str, u16)] = &[
    ("bgp", 179),
    ("chargen", 19),
    ("cmd", 514),
    ("daytime", 13),
    ("discard", 9),
    ("domain", 53),
    ("drip", 3949),
    ("echo", 7),
    ("exec", 512),
    ("finger", 79),
    ("ftp", 21),
    ("ftp-data", 20),
    ("gopher", 70),
    ("hostname", 101),
    ("ident", 113),
    ("irc", 194),
    ("klogin", 543),
    ("kshell", 544),
    ("login", 513),
    ("lpd", 515),
    ("msrpc", 135),
    ("nntp", 119),
    ("pim-auto-rp", 496),
    ("pop2", 109),
    ("pop3", 110),
    ("smtp", 25),
    ("sunrpc", 111),
    ("syslog", 514),
    ("tacacs", 49),
    ("talk", 517),
    ("telnet", 23),
    ("time", 37),
    ("uucp", 540),
    ("whois", 43),
    ("www", 80),
];
const UDP: &[(&str, u16)] = &[
    ("biff", 512),
    ("bootpc", 68),
    ("bootps", 67),
    ("discard", 9),
    ("dnsix", 195),
    ("domain", 53),
    ("echo", 7),
    ("isakmp", 500),
    ("mobile-ip", 434),
    ("nameserver", 42),
    ("netbios-dgm", 138),
    ("netbios-ns", 137),
    ("netbios-ss", 139),
    ("non500-isakmp", 4500),
    ("ntp", 123),
    ("pim-auto-rp", 496),
    ("rip", 520),
    ("ripv6", 521),
    ("snmp", 161),
    ("snmptrap", 162),
    ("sunrpc", 111),
    ("syslog", 514),
    ("tacacs", 49),
    ("talk", 517),
    ("tftp", 69),
    ("time", 37),
    ("who", 513),
    ("xdmcp", 177),
];
/// Names other makers print, or that are only taken: never printed here.
const OTHER_PORTS: &[(&str, u16)] = &[("http", 80), ("https", 443), ("ssh", 22)];
/// The protocols the family prints by name.
const PROTOCOLS: &[(&str, &str)] = &[
    ("1", "icmp"),
    ("2", "igmp"),
    ("4", "ipinip"),
    ("6", "tcp"),
    ("17", "udp"),
    ("47", "gre"),
    ("50", "esp"),
    ("51", "ahp"),
    ("88", "eigrp"),
    ("89", "ospf"),
    ("94", "nos"),
    ("103", "pim"),
    ("108", "pcp"),
];

/// One entry of an access list, without its number.
fn entry_said(list: List, entry: &str, style: Style) -> Option<String> {
    let words: Vec<&str> = entry.split_whitespace().collect();
    let [action @ ("permit" | "deny"), rest @ ..] = words.as_slice() else {
        return None;
    };
    let mut out = vec![action.to_string()];
    let mut at = 0;
    match list {
        List::Standard => {
            let source = address(rest, &mut at, style)?;
            out.push(source.strip_prefix("host ").unwrap_or(&source).to_string());
        }
        List::Extended => {
            let protocol = *rest.first()?;
            let protocol = PROTOCOLS
                .iter()
                .find(|(number, _)| *number == protocol)
                .map_or(protocol, |(_, name)| *name);
            out.push(protocol.to_string());
            at = 1;
            for _ in 0..2 {
                out.push(address(rest, &mut at, style)?);
                out.extend(ports(protocol, rest, &mut at, style));
            }
        }
    }
    out.extend(rest[at..].iter().map(|word| word.to_string()));
    let out = out.join(" ");
    (out != entry).then_some(out)
}

/// The addresses an entry is for, at `at`.
fn address(words: &[&str], at: &mut usize, style: Style) -> Option<String> {
    let first = *words.get(*at)?;
    *at += 1;
    if first == "any" {
        return Some("any".into());
    }
    if let Some((address, length)) = prefix(first) {
        // Only a maker who prints them so takes them so.
        if style == Style::Printed {
            return Some(first.to_string());
        }
        return Some(range(address, !u32::from(mask(length)?)));
    }
    if matches!(first, "host" | "object-group" | "addrgroup") {
        let name = words.get(*at)?;
        *at += 1;
        return Some(format!("{first} {name}"));
    }
    let ip: Ipv4Addr = first.parse().ok()?;
    let Some(wildcard) = words
        .get(*at)
        .and_then(|word| word.parse::<Ipv4Addr>().ok())
    else {
        return Some(range(ip, 0));
    };
    *at += 1;
    Some(range(ip, u32::from(wildcard)))
}

/// What a wildcard covers is set in the address by the device too:
/// `10.1.1.5 0.0.0.255` is kept as `10.1.1.0 0.0.0.255`.
fn range(address: Ipv4Addr, wildcard: u32) -> String {
    let network = Ipv4Addr::from(u32::from(address) & !wildcard);
    match wildcard {
        0 => format!("host {address}"),
        u32::MAX => "any".into(),
        _ => format!("{network} {}", Ipv4Addr::from(wildcard)),
    }
}

/// What follows an address: `eq 80 443`, `range 1 1023`.
fn ports(protocol: &str, words: &[&str], at: &mut usize, style: Style) -> Vec<String> {
    let names = match protocol {
        "tcp" => TCP,
        "udp" => UDP,
        _ => return Vec::new(),
    };
    let most = match words.get(*at) {
        Some(&("eq" | "neq")) => usize::MAX,
        Some(&("gt" | "lt")) => 1,
        Some(&"range") => 2,
        _ => return Vec::new(),
    };
    let port = |word: &str| -> Option<String> {
        let number = word.parse::<u16>().ok().or_else(|| {
            [names, OTHER_PORTS]
                .concat()
                .iter()
                .find(|(name, _)| *name == word)
                .map(|(_, number)| *number)
        })?;
        let name = names.iter().find(|(_, other)| *other == number);
        Some(match (style, name) {
            // A name somebody typed is one the device knows.
            (Style::Printed, _) if word.parse::<u16>().is_err() => word.to_string(),
            (Style::Printed, Some((name, _))) => name.to_string(),
            _ => number.to_string(),
        })
    };
    let mut out = vec![words[*at].to_string()];
    *at += 1;
    while out.len() <= most
        && let Some(port) = words.get(*at).and_then(|word| port(word))
    {
        out.push(port);
        *at += 1;
    }
    out
}

/// Whether one packet can be meant by both of two entries of a standard list.
/// What is not understood may be.
fn overlap(one: &str, other: &str) -> bool {
    let source = |entry: &str| -> Option<(u32, u32)> {
        let entry =
            entry_said(List::Standard, entry, Style::Plain).unwrap_or_else(|| entry.to_string());
        let mut words = entry.split_whitespace().skip(1);
        let first = words.next()?;
        if first == "any" {
            return Some((0, u32::MAX));
        }
        let address: Ipv4Addr = first.parse().ok()?;
        let wildcard = words
            .next()
            .and_then(|word| word.parse::<Ipv4Addr>().ok())
            .map_or(0, u32::from);
        Some((u32::from(address), wildcard))
    };
    match (source(one), source(other)) {
        (Some((a, wild_a)), Some((b, wild_b))) => (a ^ b) & !(wild_a | wild_b) == 0,
        _ => true,
    }
}

/// Whether two entries of a list may stand the other way round. In a standard
/// list IOS prints the hosts in an order of its own, and only where that
/// changes nothing: both do the same, or no packet is meant by both. A remark
/// is no entry.
pub fn may_swap(list: List, one: &str, other: &str) -> bool {
    let action = |entry: &str| entry.split_whitespace().next().unwrap_or("").to_string();
    let (first, second) = (action(one), action(other));
    list == List::Standard
        && (first == "remark" || second == "remark" || first == second || !overlap(one, other))
}

// ----------------------------------------------------- the way a device says it

/// Two ways to print one thing, where the release decides which.
struct Dialect {
    /// A line written the one way, and what makes it the other.
    here: Regex,
    there: &'static str,
}

/// Each pair of lines twice, once in each direction: the way to print a line
/// is the one the device has for another line of the same kind.
static DIALECTS: LazyLock<Vec<[Dialect; 2]>> = LazyLock::new(|| {
    let pair = |one: (&str, &'static str), other: (&str, &'static str)| {
        [one, other].map(|(here, there)| Dialect {
            here: Regex::new(here).expect("dialect pattern"),
            there,
        })
    };
    vec![
        pair(
            (r"^(no )?ip domain-(name|lookup|list)\b", "${1}ip domain $2"),
            (r"^(no )?ip domain (name|lookup|list)\b", "${1}ip domain-$2"),
        ),
        pair(
            (r"^logging (\d+\.\d+\.\d+\.\d+)", "logging host $1"),
            (r"^logging host (\d+\.\d+\.\d+\.\d+)", "logging $1"),
        ),
        pair(
            (r"^spanning-tree portfast edge\b", "spanning-tree portfast"),
            (
                r"^spanning-tree portfast($| trunk$| (?:bpduguard |bpdufilter )?default$)",
                "spanning-tree portfast edge$1",
            ),
        ),
    ]
});

/// `line` the way a device prints it, as far as that is known. `says` answers
/// whether a line of its configuration matches a pattern.
pub fn printed(section: &str, line: &str, says: &mut dyn FnMut(&Regex) -> bool) -> String {
    for [one, other] in DIALECTS.iter() {
        for (here, there) in [(one, other), (other, one)] {
            if here.here.is_match(line) {
                // In the words it was typed in, unless the device has the
                // other ones and not these.
                return if !says(&here.here) && says(&there.here) {
                    here.here.replace(line, here.there).into_owned()
                } else {
                    line.to_string()
                };
            }
        }
    }
    // The address and the area are printed as they were typed, by this maker
    // or the other.
    let first = line.trim_start_matches("no ").split(' ').next();
    if matches!(first, Some("ip" | "area")) || line.contains(" area ") {
        return line.to_string();
    }
    said(section, line, Style::Printed).unwrap_or_else(|| line.to_string())
}

// ------------------------------------------------- what is printed for a `no`

/// What a device that has it says by itself and, switched off, says with the
/// `no`: the family prints the negation of what is on by default. `section`:
/// where the line stands, as the start of the header.
const PRINTED_NEGATIVES: &[(&str, &str)] = &[
    ("", r"^aaa new-model$"),
    ("", r"^cdp run$"),
    ("", r"^ip bootp server$"),
    ("", r"^ip cef$"),
    ("", r"^ip domain[- ]lookup\b"),
    ("", r"^ip finger$"),
    ("", r"^ip forward-protocol nd$"),
    ("", r"^ip gratuitous-arps$"),
    ("", r"^ip http (?:secure-)?server$"),
    ("", r"^ip source-route$"),
    ("", r"^logging (?:buffered|console|monitor|on)$"),
    (
        "",
        r"^service (?:config|dhcp|pad|password-encryption|password-recovery)$",
    ),
    ("", r"^spanning-tree vlan \S+$"),
    ("interface ", r"^cdp enable$"),
    ("interface ", r"^ip address$"),
    (
        "interface ",
        r"^ip (?:mask-reply|proxy-arp|redirects|route-cache|unreachables)$",
    ),
    ("interface ", r"^ipv6 redirects$"),
    ("interface ", r"^keepalive$"),
    ("interface ", r"^lldp (?:receive|transmit)$"),
    ("interface ", r"^logging event link-status$"),
    ("interface ", r"^mop (?:enabled|sysid)$"),
    ("interface ", r"^snmp trap link-status$"),
    ("interface ", r"^switchport$"),
    ("router ", r"^auto-summary$"),
    ("line ", r"^exec$"),
];

static NEGATIVES: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    PRINTED_NEGATIVES
        .iter()
        .map(|(section, line)| (*section, Regex::new(line).expect("negative pattern")))
        .collect()
});

/// Whether the family prints `no <positive>` in this section, as a line of its
/// own, when it is switched off there.
pub fn prints_negative(section: &str, positive: &str) -> bool {
    NEGATIVES
        .iter()
        .filter(|(within, _)| {
            if within.is_empty() {
                section.is_empty()
            } else {
                section.starts_with(within)
            }
        })
        .any(|(_, line)| line.is_match(positive))
}

/// Whether a device that prints no such line has none: an entry of many, or
/// what a person gave it. Of anything else the silence may be the default, and
/// that may be on: `ip routing`, `cdp enable`.
pub fn is_gone_when_absent(positive: &str) -> bool {
    static THINGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:access-list |banner |description\b|enable (?:password|secret)\b|ip (?:access-group|dhcp excluded-address|dhcp snooping vlan|domain[- ]name|helper-address|host|name-server|prefix-list|route) ?\b|ipv6 route |logging (?:host )?\d|neighbor \S|network \S|ntp (?:peer|server) |radius-server host |service-policy |snmp-server (?:community|contact|group|host|location|view) |standby \d+|switchport (?:trunk allowed|voice) vlan\b|tacacs-server host |username )",
        )
        .expect("pattern of things")
    });
    THINGS.is_match(positive)
}

/// Settings of which the `no` form is the whole line and the other has a
/// value: `no ip address`, `no logging console`. The value takes back the
/// negation. Any other longer line is a command of its own: `switchport mode
/// access` leaves a port with `no switchport` a routed one.
const WITH_A_VALUE: &[&str] = &[
    "ip address",
    "logging buffered",
    "logging console",
    "logging monitor",
    "logging trap",
    "keepalive",
];

/// Whether typing `line` takes away the line `no <positive>`.
pub fn takes_back(section: &str, line: &str, positive: &str) -> bool {
    same(section, line, positive)
        || WITH_A_VALUE.contains(&positive)
            && line
                .strip_prefix(positive)
                .is_some_and(|value| value.starts_with(' '))
}

/// What a device never shows in its configuration, whatever was typed: "The
/// `snmp-server user` command … is not displayed when you enter the `show
/// running-config` command" of a user with a password. What is typed of it can
/// be neither checked nor undone by the configuration.
pub fn never_shown(line: &str) -> bool {
    let line = line.strip_prefix("no ").unwrap_or(line);
    line.starts_with("snmp-server user ")
}

/// A value the device works out by itself: `spanning-tree vlan 10 root
/// primary` is kept as the priority that makes the switch the root.
pub fn worked_out(typed: &str, printed: &str) -> bool {
    static ROOT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^spanning-tree vlan (\S+) root (?:primary|secondary)\b").expect("root macro")
    });
    if let Some(found) = ROOT.captures(typed) {
        return printed
            .strip_prefix(&format!("spanning-tree vlan {} priority ", &found[1]))
            .is_some_and(|priority| priority.trim().parse::<u32>().is_ok());
    }
    // A policer without a burst gets one, and the actions every policer has.
    let (Some(typed), Some(printed)) = (policer(typed), policer(printed)) else {
        return false;
    };
    let given = |what: &str| typed.iter().any(|(other, _)| *other == what);
    typed.iter().all(|term| printed.contains(term))
        && printed.iter().all(|(what, value)| {
            given(what)
                || match *what {
                    "bc" | "be" => value.parse::<u64>().is_ok(),
                    "conform-action" => value == "transmit",
                    "exceed-action" | "violate-action" => value == "drop",
                    _ => false,
                }
        })
}

const ACTIONS: [&str; 3] = ["conform-action", "exceed-action", "violate-action"];

/// The terms of a policer, each with its value: `cir`, `bc`, `be`, what it does.
/// Nothing for one that is not written in those.
fn policer(line: &str) -> Option<Vec<(&'static str, String)>> {
    const TERMS: [&str; 7] = ["cir", "pir", "bc", "be", ACTIONS[0], ACTIONS[1], ACTIONS[2]];
    let line = plain("", line);
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.first() != Some(&"police") {
        return None;
    }
    let term = |word: &str| TERMS.into_iter().find(|term| *term == word);
    let mut out: Vec<(&'static str, Vec<&str>)> = Vec::new();
    for word in &words[1..] {
        match (term(word), out.last_mut()) {
            (Some(term), _) => out.push((term, Vec::new())),
            (None, Some((_, value))) => value.push(word),
            (None, None) => return None,
        }
    }
    Some(
        out.into_iter()
            .map(|(term, value)| (term, value.join(" ")))
            .collect(),
    )
}

/// `police 1000000` with `exceed-action drop` from a line of its own. `None`
/// where that cannot be said in one line: a second action for the same case.
pub fn with_action(policer: &str, action: &str) -> Option<String> {
    let at = |line: &str, action: &str| {
        line.find(action)
            .filter(|at| *at == 0 || line.as_bytes()[at - 1] == b' ')
    };
    let action = action.trim();
    let order = ACTIONS
        .iter()
        .position(|name| at(action, name) == Some(0))?;
    if let Some(start) = at(policer, ACTIONS[order]) {
        // Said again, it is the same one.
        return policer[start..]
            .strip_prefix(action)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
            .then(|| policer.to_string());
    }
    let behind = ACTIONS[order + 1..]
        .iter()
        .find_map(|later| at(policer, later))
        .unwrap_or(policer.len());
    let (before, after) = (policer[..behind].trim_end(), &policer[behind..]);
    Some(format!("{before} {action} {after}").trim_end().to_string())
}

/// A line that comes with another one, by the device's own doing: what was
/// typed, and what it brings.
const COMES_WITH: &[(&str, &str)] = &[
    (r"^aaa new-model$", r"^aaa session-id common$"),
    (
        r"^ip http secure-server$",
        r"^(?:crypto pki |ip http authentication |ip http client |no ip http server$)",
    ),
    (r"^(?:ip ssh |crypto key )", r"^crypto pki "),
    (
        r"^channel-group (\d+) ",
        r"^interface [Pp]ort-[Cc]hannel$1(?: / |$)",
    ),
    (
        r"^switchport (?:access|voice) vlan (\d+)$",
        r"^vlan $1(?: / |$)",
    ),
    (r"^(?:dot1x|aaa) ", r"^(?:dot1x|aaa) "),
];

/// How the lines begin that a device writes for `typed`, one for each thing it
/// is about, and not the line itself: `snmp-server enable traps` becomes one for
/// every kind of trap the release knows.
pub fn one_for_each(typed: &str) -> Option<&str> {
    match typed {
        "errdisable recovery cause all" => typed.strip_suffix("all"),
        _ if typed.starts_with("snmp-server enable traps") => Some(typed),
        _ => None,
    }
}

/// What goes when another line is typed, by the device's own doing: where it
/// stands, what was typed, what goes. A release may keep it all the same.
const GOES_WITH: &[(&str, &str, &str)] = &[
    // "When you put an interface that is in Layer 2 mode into Layer 3 mode, the
    // previous configuration information related to the affected interface might
    // be lost."
    ("interface ", "no switchport", "switchport "),
    ("interface ", "switchport", "ip "),
    ("interface ", "switchport", "ipv6 "),
    ("interface ", "switchport", "no ip address"),
    // The lines then ask the way `aaa authentication login` says.
    ("line ", "aaa new-model", "login"),
];

/// Which line that was sent takes `gone`, a line of `section`, away with it.
/// `sent` answers whether a line was sent in that section, or at the top level.
pub fn goes_with(
    section: &str,
    gone: &str,
    mut sent: impl FnMut(&str) -> bool,
) -> Option<&'static str> {
    GOES_WITH
        .iter()
        .find(|(within, typed, goes)| {
            section.starts_with(within)
                && gone.starts_with(goes)
                && !gone.starts_with("login authentication")
                && sent(typed)
        })
        .map(|(_, typed, _)| *typed)
}

/// Whether two lines say the same of two numbers, `carrier-delay 2` and
/// `carrier-delay 5`, where the number is a value and no name: two VLANs, two
/// objects or two lists are two things, and both can be there.
pub fn other_number(one: &str, other: &str) -> bool {
    const NAMES: &[&str] = &[
        "area", "class", "feature", "group", "instance", "key", "list", "member", "object",
        "process", "profile", "sequence", "track", "vlan", "vni",
    ];
    let split = |line: &'_ str| -> Option<(String, u64)> {
        let (setting, number) = line.trim().rsplit_once(' ')?;
        Some((setting.to_string(), number.parse().ok()?))
    };
    let (Some((one, before)), Some((other, now))) = (split(one), split(other)) else {
        return false;
    };
    one == other
        && before != now
        && !one.starts_with("no ")
        && !NAMES.contains(&one.rsplit(' ').next().unwrap_or_default())
}

/// What the device made for itself and keeps when what brought it is undone:
/// the certificate of `ip http secure-server`. Taking it away is a question on
/// most releases, and no harm is done by it.
pub fn stays_behind(header: &str) -> bool {
    header.starts_with("crypto pki ")
}

/// Lines that say what many devices have anyway. Only a reason to ask one
/// whether it has: nothing is taken for a default without its answer.
pub fn may_be_default(section: &str, line: &str) -> bool {
    static OFTEN: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
        [
            (
                "interface ",
                r"^(?:speed auto|duplex auto|mtu 1500|switchport$|switchport access vlan 1|switchport trunk native vlan 1|switchport mode dynamic (?:auto|desirable)|power inline auto|standby \d+ priority 100|standby version 1|cdp enable|ip proxy-arp|ip redirects|ip unreachables|keepalive 10|load-interval 300|lldp (?:receive|transmit)|spanning-tree port-priority 128|arp timeout 14400|ip ospf priority 1|ip ospf (?:hello-interval 10|dead-interval 40)|carrier-delay 2)$",
            ),
            (
                "line ",
                r"^(?:exec-timeout 10(?: 0)?|privilege level 1|length 24|width 80|history size 20|stopbits 2|databits 8|parity none|exec|editing)$",
            ),
            ("router ", r"^(?:maximum-paths \d+|timers basic 30 180 180 240|distance \d+)$"),
            (
                "",
                r"^(?:logging (?:trap informational|facility local7|console(?: debugging)?|monitor(?: debugging)?|on)|ip (?:domain[- ]lookup|cef|source-route|ssh (?:time-out 120|authentication-retries 3))|cdp (?:run|timer 60|holdtime 180)|spanning-tree mode pvst|spanning-tree vlan \S+ priority 32768|vtp mode server|service password-recovery|ip forward-protocol nd)$",
            ),
        ]
        .into_iter()
        .map(|(within, line)| (within, Regex::new(line).expect("default pattern")))
        .collect()
    });
    let line = plain(section, line);
    let asked = |line: &str| {
        OFTEN.iter().any(|(within, often)| {
            if within.is_empty() {
                section.is_empty() && often.is_match(line)
            } else {
                section.starts_with(within) && often.is_match(line)
            }
        })
    };
    asked(&line)
}

/// Which of the lines that were sent brought `appeared` (with the sections it
/// sits in) along, where that is known.
pub fn came_with<'a>(mut sent: impl Iterator<Item = &'a str>, appeared: &str) -> Option<&'a str> {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        COMES_WITH
            .iter()
            .map(|(typed, brings)| (Regex::new(typed).expect("typed pattern"), *brings))
            .collect()
    });
    sent.find(|line| {
        RULES.iter().any(|(typed, brings)| {
            typed.captures(line).is_some_and(|found| {
                let number = found.get(1).map_or("", |number| number.as_str());
                Regex::new(&brings.replace("$1", number))
                    .is_ok_and(|brings| brings.is_match(appeared))
            })
        })
    })
}
