//! Interface-name normalisation.
//!
//! The same port is `Gi1/0/1` in a MAC table, `GigabitEthernet1/0/1` in the
//! running config and `gigabitethernet 1/0/1` when typed. Joining data from
//! different commands (and drawing links between devices) needs one spelling.
//!
//! A configuration line names ports too, one ([`mentions`]) or many at once
//! ([`list`]).

use std::collections::HashSet;
use std::ops::Range;

/// `(canonical long name, accepted short spellings)` for IOS-style platforms.
const KINDS: &[(&str, &[&str])] = &[
    (
        "GigabitEthernet",
        &["gi", "gig", "ge", "gigabitethernet", "gigabiteth"],
    ),
    ("FastEthernet", &["fa", "fas", "fastethernet", "fe"]),
    (
        "TenGigabitEthernet",
        &[
            "te",
            "ten",
            "tengigabitethernet",
            "tengige",
            "xe",
            "tengigabiteth",
        ],
    ),
    ("TwoGigabitEthernet", &["tw", "twogigabitethernet"]),
    ("FiveGigabitEthernet", &["fi", "fivegigabitethernet"]),
    (
        "TwentyFiveGigE",
        &["twe", "twentyfivegige", "twentyfivegigabitethernet"],
    ),
    (
        "FortyGigabitEthernet",
        &["fo", "fortygigabitethernet", "fortygige"],
    ),
    (
        "HundredGigE",
        &["hu", "hundredgige", "hundredgigabitethernet"],
    ),
    ("Ethernet", &["et", "eth", "ethernet"]),
    ("Port-channel", &["po", "port-channel", "portchannel"]),
    ("Vlan", &["vl", "vlan"]),
    ("Loopback", &["lo", "loopback"]),
    ("Tunnel", &["tu", "tunnel"]),
    ("Serial", &["se", "serial"]),
    ("Management", &["ma", "management"]),
    ("mgmt", &["mgmt"]),
    ("Null", &["nu", "null"]),
    ("BDI", &["bdi"]),
    ("BVI", &["bvi"]),
    ("AppGigabitEthernet", &["ap", "appgigabitethernet"]),
    ("Bundle-Ether", &["be", "bundle-ether"]),
];

/// Split `Gi1/0/1.100` into its alphabetic kind and the rest.
pub fn split(name: &str) -> (&str, &str) {
    let name = name.trim();
    let end = name
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(name.len());
    (name[..end].trim_end(), &name[end..])
}

/// The long form: `Gi1/0/1` → `GigabitEthernet1/0/1`. Unknown kinds are
/// returned unchanged (apart from removing a space before the number).
pub fn long(name: &str) -> String {
    let (kind, rest) = split(name);
    let lowered = kind.to_ascii_lowercase();
    match KINDS
        .iter()
        .find(|(_, aliases)| aliases.contains(&lowered.as_str()))
    {
        Some((canonical, _)) => format!("{canonical}{rest}"),
        None => format!("{kind}{rest}"),
    }
}

/// The conventional short form: `GigabitEthernet1/0/1` → `Gi1/0/1`.
pub fn short(name: &str) -> String {
    let (kind, rest) = split(name);
    let lowered = kind.to_ascii_lowercase();
    match KINDS
        .iter()
        .find(|(_, aliases)| aliases.contains(&lowered.as_str()))
    {
        Some((canonical, aliases)) => {
            // The first alias is the display abbreviation.
            let abbreviation = aliases.first().copied().unwrap_or(canonical);
            let mut chars = abbreviation.chars();
            let capitalised: String = match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            };
            format!("{capitalised}{rest}")
        }
        None => format!("{kind}{rest}"),
    }
}

/// Whether two spellings name the same interface.
pub fn same(a: &str, b: &str) -> bool {
    long(a).eq_ignore_ascii_case(&long(b))
}

/// What every spelling of an interface's name has in common: its long form in
/// lower case, the numbers without leading zeros. `fa0/1`, `Fa 0/1` and
/// `fastethernet0/01` are one port to the device they are typed into.
pub fn key(name: &str) -> String {
    plain_numbers(&long(name)).to_ascii_lowercase()
}

/// `0010` → `10`, `1/0/01` → `1/0/1`: numbers the way a device writes them.
pub fn plain_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_number = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let digit_follows = chars.peek().is_some_and(char::is_ascii_digit);
        if c == '0' && !in_number && digit_follows {
            continue;
        }
        in_number = c.is_ascii_digit();
        out.push(c);
    }
    out
}

/// A line that names an interface to do something with it: `interface X …`,
/// `no interface X`, `default interface X`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// What stands in front of `interface`: `no`, `undo`, `default`, or
    /// nothing.
    pub verb: &'static str,
    /// The name in one word: `vlan 99` is `vlan99`.
    pub name: String,
    /// What follows the name: the `point-to-point` of `interface
    /// Serial0/0/0.1 point-to-point`.
    pub rest: String,
}

pub fn header(line: &str) -> Option<Header> {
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

/// The name in the header of a section, as it stands there: `Vlan99`, and the
/// `ethernet 1/1/1` of a switch that prints a blank in front of the number.
pub fn name_of(header: &str) -> Option<&str> {
    let text = header.strip_prefix("interface ")?.trim_start();
    let word = |from: usize| {
        let rest = text[from..].trim_start();
        let start = text.len() - rest.len();
        start..start + rest.find(char::is_whitespace).unwrap_or(rest.len())
    };
    let first = word(0);
    let second = word(first.end);
    let digit = |c: char| c.is_ascii_digit();
    let end = if !text[first.clone()].contains(digit) && text[second.clone()].starts_with(digit) {
        second.end
    } else {
        first.end
    };
    Some(&text[..end]).filter(|name| !name.is_empty())
}

/// What every spelling of a configuration line has in common: its words, one
/// blank between them, and every interface it names by its [`key`]. `None` for
/// a line that names none.
pub fn line_key(line: &str) -> Option<String> {
    let line = line.trim();
    if let Some(Header { verb, name, rest }) = header(line) {
        let words = [verb, "interface", &key(&name), &rest].map(str::to_string);
        let said = words.into_iter().filter(|word| !word.is_empty());
        return Some(said.collect::<Vec<_>>().join(" "));
    }
    let mentions = mentions(line);
    if mentions.is_empty() {
        return None;
    }
    Some(respelled(line, &mentions, key))
}

/// A line to look for among many, whatever way the interface in it is spelled
/// there.
pub struct Meant {
    /// What stands in front of the first name, which is the same in every
    /// spelling. Most lines differ there already, and the key of a line costs
    /// a hundred times as much as that is to see: a router has thousands of
    /// `ip route … Gi0/1`.
    front: String,
    key: String,
}

impl Meant {
    /// `None` for a line that names no interface: it is found by its text.
    pub fn by(line: &str) -> Option<Meant> {
        let key = line_key(line)?;
        let front = match header(line) {
            Some(_) => line.split_whitespace().next().unwrap_or_default(),
            None => &line[..mentions(line).first()?.start],
        };
        Some(Meant {
            front: tidy(front),
            key,
        })
    }

    /// Whether `line` says the same.
    pub fn is(&self, line: &str) -> bool {
        self.rest_of(line).is_some_and(|rest| rest.is_empty())
    }

    /// Whether `line` says the same, or that and something after it.
    pub fn begins(&self, line: &str) -> bool {
        self.rest_of(line)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    }

    fn rest_of(&self, line: &str) -> Option<String> {
        // A device prints one blank between two words; where there are more,
        // the front says nothing.
        if !line.starts_with(&self.front) && !line.contains("  ") && !line.contains('\t') {
            return None;
        }
        line_key(line)?.strip_prefix(&self.key).map(str::to_string)
    }
}

/// `line` with the names in `mentions` written as `spell` has them, and one
/// blank between the words in front of whatever somebody chose.
pub fn respelled(
    line: &str,
    mentions: &[Range<usize>],
    mut spell: impl FnMut(&str) -> String,
) -> String {
    let mut out = String::with_capacity(line.len() + 16);
    let mut at = 0;
    for mention in mentions {
        for name in names_in(&line[mention.clone()]) {
            let name = mention.start + name.start..mention.start + name.end;
            out.push_str(&line[at..name.start]);
            out.push_str(&spell(&line[name.clone()]));
            at = name.end;
        }
    }
    out.push_str(&line[at..]);
    tidy(&out)
}

/// A line with one blank between the words of its command. What somebody chose
/// (a description, a password) stays as it is.
pub fn tidy(line: &str) -> String {
    let line = line.trim();
    let (command, text) = line.split_at(text_from(line));
    let mut out = command.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.trim_start().is_empty() {
        out.push(' ');
        out.push_str(text.trim_start());
    }
    out
}

/// The kinds of interface whose long form is known here.
pub fn kinds() -> impl Iterator<Item = &'static str> {
    KINDS.iter().map(|(kind, _)| *kind)
}

/// Kinds of interface that exist because somebody configured one, not because
/// the hardware has it (lower case).
const MADE: &[&str] = &[
    "loopback",
    "vlan",
    "tunnel",
    "port-channel",
    "bundle-ether",
    "bvi",
    "bdi",
    "irb",
    "dialer",
    "virtual-template",
    "virtual-ppp",
    "multilink",
    "group-async",
    "nve",
    "vxlan",
    "tunnel-te",
    "tunnel-ip",
    // VRP
    "vlanif",
    "eth-trunk",
    "bridge-aggregation",
    "vlan-interface",
];

/// Whether configuration makes an interface of this name: a VLAN interface, a
/// loopback, a tunnel, a port channel, a sub-interface. Any other is a port,
/// and a device has it or has not.
pub fn is_made(name: &str) -> bool {
    let canonical = long(name);
    let (kind, number) = split(&canonical);
    number.contains('.') || MADE.contains(&kind.to_ascii_lowercase().as_str())
}

/// Whether a word is how somebody may write a kind of interface: the whole
/// word, an abbreviation, or the first letters of it.
fn is_kind(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    word.len() > 1
        && (KINDS.iter().any(|(kind, aliases)| {
            aliases.contains(&word.as_str()) || kind.to_ascii_lowercase().starts_with(&word)
        }) || MADE.iter().any(|kind| kind.starts_with(&word)))
}

/// How much of `text` is the number of a port at its start: `1/0/1.100`,
/// `0/RP0/CPU0/0`.
fn number_at(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut end = digits(0);
    while end > 0 && matches!(bytes.get(end), Some(b'/' | b'.' | b':')) {
        let mut at = end + 1;
        while bytes.get(at).is_some_and(u8::is_ascii_uppercase) {
            at += 1;
        }
        let next = digits(at);
        if next == at {
            break;
        }
        end = next;
    }
    end
}

/// How much of `text` is the name of an interface at its start, in one word or
/// in two (`GigabitEthernet 0/1`).
fn name_at(text: &str) -> Option<usize> {
    let kind = text
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
        .filter(|end| *end > 0 && !text.starts_with('-'))?;
    let blanks = text[kind..].len() - text[kind..].trim_start().len();
    if blanks > 0 && !is_kind(&text[..kind]) {
        return None;
    }
    let number = number_at(&text[kind + blanks..]);
    (number > 0).then_some(kind + blanks + number)
}

/// Whether a name or a number may end here: before a blank, a separator of a
/// list, or nothing.
fn ends_at(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_none_or(|c| c.is_whitespace() || c == ',' || c == '-')
}

/// How much of `text` is a name at its start, or a list of names:
/// `fa0/1 - 3 , gi0/1`.
fn list_at(text: &str) -> Option<usize> {
    let mut end = name_at(text).filter(|end| ends_at(text, *end))?;
    loop {
        let rest = &text[end..];
        let after = rest.trim_start();
        let Some(next) = after.strip_prefix([',', '-']) else {
            return Some(end);
        };
        let next = next.trim_start();
        let length = match number_at(next) {
            0 => name_at(next).unwrap_or(0),
            number => number,
        };
        if length == 0 || !ends_at(next, length) {
            return Some(end);
        }
        end = text.len() - next.len() + length;
    }
}

/// What stands in front of an interface that is named without the word
/// `interface`. `*` is any one word, `@` an address, a mask or a prefix.
const BEFORE_A_NAME: &[&str] = &[
    "ip route @ @",
    "ip route @",
    "ip route vrf * @ @",
    "ip route vrf * @",
    "ipv6 route @",
    "ipv6 route vrf * @",
    "ip mroute @ @",
    "ip mroute vrf * @ @",
    // IOS XR has its static routes in sections of their own.
    "@",
    "standby track",
    "standby * track",
    "vrrp * track",
    "ntp source",
    "ntp server * source",
    "ntp server vrf * * source",
    "ntp server * prefer source",
    "ntp server * version * source",
    "ntp peer * source",
    "snmp-server trap-source",
    "snmp-server source-interface *",
    "neighbor * update-source",
    "update-source",
    "neighbor @",
    "tunnel source",
    "ip unnumbered",
    "ipv6 unnumbered",
    "ip pim rp-candidate",
    "ip pim bsr-candidate",
    "ip pim send-rp-announce",
    "ip pim send-rp-discovery",
    "ip pim register-source",
    "ip pim vrf * rp-candidate",
    "ip pim vrf * bsr-candidate",
    "ip pim vrf * send-rp-announce",
    "ip pim vrf * send-rp-discovery",
    "ip pim vrf * register-source",
    "ip msdp originator-id",
    "ip msdp peer * connect-source",
    "mpls ldp router-id",
    "monitor session * source",
    "monitor session * destination",
    "ip flow-export source",
    "source",
    "crypto map * local-address",
    "distribute-list * in",
    "distribute-list * out",
    "distribute-list prefix * in",
    "distribute-list prefix * out",
    "offset-list * in *",
    "offset-list * out *",
    "arp @ * arpa",
    "arp vrf * @ * arpa",
    "peer-link",
];

/// Words after which a line is text somebody chose, or a value.
const TEXT_AFTER: &[&str] = &[
    "description",
    "remark",
    "banner",
    "name",
    "hostname",
    "alias",
    "location",
    "contact",
    "comment",
    "title",
    "action",
    "macro",
    "password",
    "secret",
    "key",
    "key-string",
    "community",
    "username",
];

/// The words of a line, each with where it stands.
fn words(line: &str) -> Vec<(usize, &str)> {
    line.split_whitespace()
        .map(|word| (word.as_ptr() as usize - line.as_ptr() as usize, word))
        .collect()
}

/// Where in a configuration line the words of its command end and what
/// somebody chose begins: a description, a name, a password. The word that
/// says so (`description`) still belongs to the command.
pub fn text_from(line: &str) -> usize {
    for (start, word) in words(line) {
        if word.starts_with('"') {
            return start;
        }
        if TEXT_AFTER.contains(&word.to_ascii_lowercase().as_str()) {
            return start + word.len();
        }
    }
    line.len()
}

fn is_address(word: &str) -> bool {
    let address = word.split('/').next().unwrap_or(word);
    address.parse::<std::net::IpAddr>().is_ok()
}

/// Whether these words are what stands in front of a name.
fn precede(words: &[(usize, &str)], pattern: &str) -> bool {
    let mut expected = pattern.split(' ');
    words.iter().all(|(_, word)| match expected.next() {
        Some("*") => true,
        Some("@") => is_address(word),
        Some(literal) => word.eq_ignore_ascii_case(literal),
        None => false,
    }) && expected.next().is_none()
}

/// Where a configuration line names an interface, or several at once, as an
/// argument: `Gi0/1` of `passive-interface Gi0/1`, `fa0/1 - 3` of `monitor
/// session 1 source interface fa0/1 - 3`. Not the header of a section.
///
/// It goes by what stands in front of the name, never by how a word looks: an
/// access list is as often called `VLAN10` as an interface is, and what
/// follows `description` is nobody's business.
pub fn mentions(line: &str) -> Vec<Range<usize>> {
    let words = words(&line[..text_from(line)]);
    let first = words
        .iter()
        .position(|(_, word)| !matches!(*word, "no" | "undo" | "default"))
        .unwrap_or(words.len());
    let words = &words[first..];
    let mut out: Vec<Range<usize>> = Vec::new();
    for (index, (start, word)) in words.iter().enumerate() {
        if out.last().is_some_and(|found| *start < found.end) {
            continue;
        }
        let lower = word.to_ascii_lowercase();
        let by_interface = lower.ends_with("-interface") || (lower == "interface" && index > 0);
        if !by_interface
            && !BEFORE_A_NAME
                .iter()
                .any(|pattern| precede(&words[..=index], pattern))
        {
            continue;
        }
        let Some((mut at, next)) = words.get(index + 1).copied() else {
            break;
        };
        // `source vlan 10` mirrors a VLAN, which is no interface.
        if !by_interface && lower == "source" && next.eq_ignore_ascii_case("vlan") && {
            let before = words[..index].last().map(|(_, word)| *word);
            index == 0 || before.is_some_and(|word| word.parse::<u32>().is_ok())
        } {
            continue;
        }
        while let Some(length) = list_at(&line[at..]) {
            out.push(at..at + length);
            // `match interface Gi0/1 Gi0/2` names one after the other.
            let rest = &line[at + length..];
            if !by_interface || rest.trim_start().is_empty() {
                break;
            }
            at = line.len() - rest.trim_start().len();
        }
    }
    out
}

/// The names in a mention, each with where it stands: the two of
/// `fa0/1 - fa0/3`, the one of `fa0/1 - 3`.
pub fn names_in(mention: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < mention.len() {
        let rest = &mention[at..];
        let here = at == 0 || !mention.as_bytes()[at - 1].is_ascii_alphanumeric();
        match name_at(rest).filter(|_| here) {
            Some(length) => {
                out.push(at..at + length);
                at += length;
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

/// More than any device has: a slip of the hand, not a list.
const LONGEST_LIST: u64 = 4096;

/// Whether a text names more than one interface: the first name in it is
/// followed by a comma or a hyphen.
pub fn is_list(text: &str) -> bool {
    let text = text.trim_start();
    let first = name_at(text).unwrap_or_else(|| number_at(text));
    first > 0 && text[first..].trim_start().starts_with([',', '-'])
}

/// Every interface a list names, in its order and each once: `fa0/1 - 3,
/// gi0/1`, `Ethernet1/1-4,1/6`, `vlan 10 , vlan 20`, `A1-A4`. An error says
/// what in it cannot be read for certain.
pub fn list(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut kind = String::new();
    let mut shape = Vec::new();
    // All ranges together: a line of a few hundred long ones, typed or printed
    // by a device, would be a million names.
    let mut left = LONGEST_LIST;
    let mut seen = HashSet::new();
    let mut push = |name: String| {
        if seen.insert(name.clone()) {
            out.push(name);
        }
    };
    for item in text.split(',') {
        let item = item.trim();
        let (first, last) = match range_of(item) {
            Some((first, last)) => (first, Some(last)),
            None => (item, None),
        };
        let (given, number) = one(first).ok_or_else(|| {
            if item.is_empty() {
                "there is nothing between two commas".to_string()
            } else {
                format!("`{item}` is not an interface")
            }
        })?;
        let separators = shape_of(number);
        if !given.is_empty() {
            kind = given.to_string();
        } else if !kind.is_empty() && separators != shape {
            return Err(format!(
                "`{number}` does not say which interface it is: write the whole name"
            ));
        }
        shape = separators;
        let Some(last) = last else {
            push(format!("{kind}{number}"));
            continue;
        };
        let range = format!("`{item}`");
        let (end_kind, end) =
            one(last).ok_or_else(|| format!("{range} does not end with an interface"))?;
        if !end_kind.is_empty() && key(end_kind) != key(&kind) {
            return Err(format!(
                "{range} goes from one kind of interface to another"
            ));
        }
        let cut = number
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(0, |separator| separator + 1);
        let (stem, from) = number.split_at(cut);
        let to = match end.rfind(|c: char| !c.is_ascii_digit()) {
            None => end,
            Some(separator) if end[..=separator] == *stem => &end[separator + 1..],
            Some(_) => {
                return Err(format!(
                    "{range} counts on more than its last number: write one range for each part"
                ));
            }
        };
        let (Ok(from), Ok(to)) = (from.parse::<u64>(), to.parse::<u64>()) else {
            return Err(format!("{range} does not end with an interface"));
        };
        if to < from {
            return Err(format!("{range} counts backwards"));
        }
        if to - from >= left {
            return Err(format!(
                "{range} makes it more interfaces than a device has"
            ));
        }
        left -= to - from;
        for last in from..=to {
            push(format!("{kind}{stem}{last}"));
        }
    }
    Ok(out)
}

/// `fa0/1 - 4` → `fa0/1` and `4`; the hyphen of `Port-channel1` is none.
fn range_of(item: &str) -> Option<(&str, &str)> {
    let first = name_at(item).unwrap_or_else(|| number_at(item));
    let last = item[first..].trim_start().strip_prefix('-')?;
    (first > 0).then(|| (&item[..first], last.trim()))
}

/// One name of a list, with or without its kind, and nothing after it.
fn one(text: &str) -> Option<(&str, &str)> {
    let (kind, number) = split(text);
    let letters = kind.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    (letters && !number.is_empty() && number_at(number) == number.len()).then_some((kind, number))
}

fn shape_of(number: &str) -> Vec<char> {
    number.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// A sort key that orders `Gi1/0/2` before `Gi1/0/10` and groups by kind.
pub fn sort_key(name: &str) -> (String, Vec<u64>) {
    let canonical = long(name);
    let (kind, rest) = split(&canonical);
    let numbers = rest
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u64>().unwrap_or(u64::MAX))
        .collect();
    (kind.to_ascii_lowercase(), numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_found_in_every_spelling_and_no_other_is_taken_for_it() {
        let lines = [
            "ip route 10.0.0.0 255.0.0.0 GigabitEthernet0/1",
            "ip  route 10.0.0.0 255.0.0.0 gi0/1",
            "ip route 10.0.0.0 255.0.0.0 Gi 0/1",
            "ip route 10.0.0.0 255.0.0.0 GigabitEthernet0/1 250",
            "ip route 10.0.0.0 255.0.0.0 GigabitEthernet0/10",
            "ip route 10.0.0.0 255.0.0.0 10.0.0.1",
            "ip route 10.1.0.0 255.255.0.0 GigabitEthernet0/1",
            "no ip route 10.0.0.0 255.0.0.0 GigabitEthernet0/1",
            "interface GigabitEthernet0/1",
            "interface gi0/1",
            "default interface gi0/1",
            "hostname SW1",
            "",
        ];
        for wanted in lines {
            let Some(meant) = Meant::by(wanted) else {
                assert_eq!(line_key(wanted), None, "{wanted}");
                continue;
            };
            let key = line_key(wanted).unwrap();
            for line in lines {
                let other = line_key(line);
                assert_eq!(
                    meant.is(line),
                    other.as_ref() == Some(&key),
                    "{wanted} / {line}"
                );
                let more =
                    other.is_some_and(|other| format!("{other} ").starts_with(&format!("{key} ")));
                assert_eq!(meant.begins(line), more, "{wanted} / {line}");
            }
        }
    }

    #[test]
    fn the_name_in_a_header_is_told_as_it_stands() {
        for (header, name) in [
            ("interface Vlan99", Some("Vlan99")),
            ("interface ethernet 1/1/1", Some("ethernet 1/1/1")),
            ("interface 7", Some("7")),
            (
                "interface Serial0/0/0.1 point-to-point",
                Some("Serial0/0/0.1"),
            ),
            ("interface port-channel 1 mode x", Some("port-channel 1")),
            ("interface range", Some("range")),
            ("interface ", None),
            ("vlan 99", None),
        ] {
            assert_eq!(name_of(header), name, "{header}");
        }
    }

    #[test]
    fn expands_and_abbreviates() {
        for (given, expected) in [
            ("Gi1/0/1", "GigabitEthernet1/0/1"),
            ("gi 0/1", "GigabitEthernet0/1"),
            ("GigabitEthernet0/1", "GigabitEthernet0/1"),
            ("Fa0/24", "FastEthernet0/24"),
            ("Te1/1/4", "TenGigabitEthernet1/1/4"),
            ("Po12", "Port-channel12"),
            ("Vl99", "Vlan99"),
            ("lo0", "Loopback0"),
            ("Eth1/1", "Ethernet1/1"),
            ("Gi0/0.100", "GigabitEthernet0/0.100"),
            ("ether1", "ether1"),
            ("ge-0/0/1", "ge-0/0/1"),
            ("bridge1", "bridge1"),
        ] {
            assert_eq!(long(given), expected, "{given}");
        }
        assert_eq!(short("GigabitEthernet1/0/1"), "Gi1/0/1");
        assert_eq!(short("Port-channel5"), "Po5");
        assert_eq!(short("TenGigabitEthernet1/1/1"), "Te1/1/1");
        assert_eq!(short("ether1"), "ether1");
    }

    #[test]
    fn every_spelling_of_a_name_has_the_same_key() {
        for spellings in [
            &[
                "FastEthernet0/1",
                "fa0/1",
                "Fa 0/1",
                "FASTETHERNET0/1",
                "FastEthernet 0/1",
                "fa0/01",
            ][..],
            &["GigabitEthernet0/1.100", "gi0/1.100", "Gi 0/1.0100"],
            &["Vlan99", "vlan 99", "VLAN 099", "vl99"],
            &["port-channel1", "Port-channel1", "po 1", "Port-Channel1"],
            &["TenGigE0/0/0/10", "te0/0/0/10"],
            &["Loopback0", "lo0", "loopback 0", "lo00"],
            &["A2", "a2"],
        ] {
            for spelling in spellings {
                assert_eq!(key(spelling), key(spellings[0]), "{spelling}");
            }
        }
        // Not the same port, however close.
        for (one, other) in [
            ("fa0/1", "fa0/10"),
            ("fa0/10", "fa0/100"),
            ("fa0/1", "gi0/1"),
            ("gi0/1", "gi0/1.1"),
            ("gi1/0/1", "gi10/1"),
            ("vlan 9", "vlan 90"),
            ("vlan 10", "vlan 1"),
        ] {
            assert_ne!(key(one), key(other), "{one}, {other}");
        }
    }

    fn named(line: &str) -> Vec<&str> {
        mentions(line).into_iter().map(|at| &line[at]).collect()
    }

    #[test]
    fn a_line_names_a_port_where_a_port_is_named() {
        for (line, expected) in [
            ("passive-interface gi0/1", &["gi0/1"][..]),
            ("no passive-interface Vlan 10", &["Vlan 10"]),
            ("ip route 0.0.0.0 0.0.0.0 gi0/1", &["gi0/1"]),
            (
                "ip route 0.0.0.0 0.0.0.0 Gi0/1 10.0.0.1 200 name to-isp",
                &["Gi0/1"],
            ),
            (
                "no ip route vrf RED 10.0.0.0 255.0.0.0 vlan 10",
                &["vlan 10"],
            ),
            ("ip route 0.0.0.0/0 ethernet1/1 10.0.0.1", &["ethernet1/1"]),
            ("ipv6 route 2001:db8::/32 gi0/1 fe80::1", &["gi0/1"]),
            (
                "ip nat inside source list 1 interface gi0/0 overload",
                &["gi0/0"],
            ),
            (
                "ip nat inside source static tcp 10.0.0.5 80 interface Gi0/0 8080",
                &["Gi0/0"],
            ),
            (
                "monitor session 1 source interface fa0/1 - 3",
                &["fa0/1 - 3"],
            ),
            (
                "monitor session 1 source interface Gi1/0/1 , Gi1/0/3 - 5 rx",
                &["Gi1/0/1 , Gi1/0/3 - 5"],
            ),
            (
                "monitor session 1 destination interface fa0/24",
                &["fa0/24"],
            ),
            ("monitor session 1 source Ethernet1 both", &["Ethernet1"]),
            (
                "source interface ethernet 2/1-3, ethernet 3/1 rx",
                &["ethernet 2/1-3, ethernet 3/1"],
            ),
            ("logging source-interface lo0 vrf MGMT", &["lo0"]),
            ("snmp-server source-interface informs vlan 99", &["vlan 99"]),
            ("snmp-server trap-source lo0", &["lo0"]),
            ("track 1 interface gi0/1 line-protocol", &["gi0/1"]),
            ("standby 1 track gi0/1 20", &["gi0/1"]),
            ("ntp source Loopback 0", &["Loopback 0"]),
            ("ntp server 10.0.0.1 source lo0", &["lo0"]),
            ("neighbor 10.0.0.2 update-source lo0", &["lo0"]),
            ("tunnel source gi0/0", &["gi0/0"]),
            ("ip unnumbered vlan 10", &["vlan 10"]),
            ("match interface gi0/1 gi0/2", &["gi0/1", "gi0/2"]),
            ("set interface Null0", &["Null0"]),
            (
                "mac address-table static 0011.2233.4455 vlan 10 interface gi0/1",
                &["gi0/1"],
            ),
            ("switchport backup interface gi0/2", &["gi0/2"]),
            (
                "0.0.0.0/0 MgmtEth0/RP0/CPU0/0 10.0.0.1",
                &["MgmtEth0/RP0/CPU0/0"],
            ),
        ] {
            assert_eq!(named(line), expected, "{line}");
        }
    }

    #[test]
    fn a_word_that_only_looks_like_a_port_is_left_alone() {
        for line in [
            // Text somebody chose.
            "description uplink interface gi0/1",
            "neighbor 10.0.0.2 description interface gi0/1",
            "ip route 0.0.0.0 0.0.0.0 10.0.0.1 name gi0/1",
            "snmp-server location rack interface gi0/1",
            "snmp-server community interface gi0/1",
            "username interface gi0/1",
            "action 1.0 cli command \"interface gi0/1\"",
            // Names of something else.
            "ip access-group VLAN10 in",
            "access-class VLAN10 in",
            "service-policy input GI0/1",
            "ip vrf forwarding vlan10",
            // VLANs, tracks, addresses, numbers.
            "monitor session 1 source vlan 10",
            "source vlan 10 - 12",
            "standby 1 track 10 decrement 20",
            "neighbor 10.0.0.2 remote-as 65000",
            "neighbor 10.0.0.2 version 4",
            "tunnel source 10.0.0.1",
            "ip route 10.0.0.0 255.0.0.0 10.0.0.1",
            "ipv6 route 2001:db8::/32 fe80::1",
            "ntp server vlan10",
            "passive-interface default",
            "switchport access vlan 10",
            "switchport trunk allowed vlan 10-20",
            // A header, which is a section and no argument.
            "interface gi0/1",
            "no interface vlan 99",
            "default interface gi0/1",
        ] {
            assert_eq!(named(line), Vec::<&str>::new(), "{line}");
        }
    }

    #[test]
    fn what_somebody_chose_starts_after_the_word_that_says_so() {
        for (line, command) in [
            ("description  uplink  gi0/1", "description"),
            ("no description uplink", "no description"),
            (
                "ip route 0.0.0.0 0.0.0.0 10.0.0.1 name to isp",
                "ip route 0.0.0.0 0.0.0.0 10.0.0.1 name",
            ),
            ("snmp-server community public RO", "snmp-server community"),
            (
                "neighbor 10.0.0.2 password 7 0822455D0A16",
                "neighbor 10.0.0.2 password",
            ),
            ("name \"AP 01\"", "name"),
            ("trunk \"a b\" x", "trunk "),
            ("switchport mode access", "switchport mode access"),
        ] {
            assert_eq!(&line[..text_from(line)], command, "{line}");
        }
    }

    #[test]
    fn a_header_is_a_name_and_what_is_done_with_it() {
        let read = |line: &str| {
            header(line).map(|header| (header.verb, header.name.clone(), header.rest.clone()))
        };
        for (line, verb, name, rest) in [
            ("interface fa0/1", "", "fa0/1", ""),
            ("interface vlan 99", "", "vlan99", ""),
            (
                "INTERFACE GigabitEthernet  0/1",
                "",
                "GigabitEthernet0/1",
                "",
            ),
            ("no interface Vlan99", "no", "Vlan99", ""),
            ("default interface gi 0/1", "default", "gi0/1", ""),
            (
                "interface Serial0/0/0.1 point-to-point",
                "",
                "Serial0/0/0.1",
                "point-to-point",
            ),
            ("interface range fa0/1 - 4", "", "range", "fa0/1 - 4"),
        ] {
            assert_eq!(
                read(line),
                Some((verb, name.to_string(), rest.to_string())),
                "{line}"
            );
        }
        for line in ["interface", "vlan 99", "description interface gi0/1", ""] {
            assert_eq!(read(line), None, "{line}");
        }
    }

    #[test]
    fn every_spelling_of_a_line_has_the_same_key() {
        for (one, other) in [
            ("interface fa0/1", "interface  FastEthernet 0/1"),
            ("no interface vlan 99", "no interface Vlan99"),
            (
                "passive-interface gi0/1",
                "passive-interface GigabitEthernet0/1",
            ),
            (
                "monitor session 1 source  interface Gi1/0/1 rx",
                "monitor session 1 source interface GigabitEthernet 1/0/1 rx",
            ),
            (
                "ip route 10.0.0.0 255.0.0.0 vlan 10 name To  gi0/1",
                "ip route 10.0.0.0 255.0.0.0 Vlan10 name To  gi0/1",
            ),
        ] {
            assert!(line_key(one).is_some(), "{one}");
            assert_eq!(line_key(one), line_key(other), "{one}");
        }
        assert_ne!(
            line_key("passive-interface gi0/1"),
            line_key("passive-interface gi0/10")
        );
        // What somebody chose is part of the line as it stands.
        assert_ne!(
            line_key("ip route 10.0.0.0 255.0.0.0 vlan 10 name To gi0/1"),
            line_key("ip route 10.0.0.0 255.0.0.0 vlan 10 name To Gi0/1")
        );
        assert_eq!(line_key("switchport access vlan 10"), None);
    }

    #[test]
    fn blanks_are_tidied_in_the_command_and_kept_in_the_text() {
        for (line, tidied) in [
            (
                "  switchport   access\tvlan 10 ",
                "switchport access vlan 10",
            ),
            ("description   a  b   c", "description a  b   c"),
            ("name \"AP  01\"", "name \"AP  01\""),
            ("exit", "exit"),
        ] {
            assert_eq!(tidy(line), tidied, "{line:?}");
        }
    }

    #[test]
    fn a_list_is_told_from_a_name() {
        for text in [
            "fa0/1 - 4",
            "fa0/1-4",
            "Ethernet1/1,Ethernet1/2",
            "1-24",
            "vlan 10 , vlan 20",
            "A1-A4",
        ] {
            assert!(is_list(text), "{text}");
        }
        for text in [
            "Port-channel1",
            "Serial0/0/0.1 point-to-point",
            "gi0/1",
            "Bundle-Ether1.100",
            "24",
            "",
        ] {
            assert!(!is_list(text), "{text}");
        }
    }

    #[test]
    fn a_list_is_the_ports_it_names() {
        for (text, expected) in [
            ("fa0/1 - 4", &["fa0/1", "fa0/2", "fa0/3", "fa0/4"][..]),
            ("fa0/1-3, gi0/1", &["fa0/1", "fa0/2", "fa0/3", "gi0/1"]),
            (
                "gi1/0/11 - 12 , gi1/0/20",
                &["gi1/0/11", "gi1/0/12", "gi1/0/20"],
            ),
            ("fa0/1 - fa0/2", &["fa0/1", "fa0/2"]),
            ("fa0/1 - FastEthernet 0/2", &["fa0/1", "fa0/2"]),
            ("gi1/0/1 - 1/0/2", &["gi1/0/1", "gi1/0/2"]),
            ("vlan 10 , vlan 20", &["vlan10", "vlan20"]),
            ("vlan 10 - 12", &["vlan10", "vlan11", "vlan12"]),
            (
                "Ethernet1/1-2,Ethernet1/6",
                &["Ethernet1/1", "Ethernet1/2", "Ethernet1/6"],
            ),
            (
                "Ethernet1/1-2,1/6",
                &["Ethernet1/1", "Ethernet1/2", "Ethernet1/6"],
            ),
            ("Ethernet1-2,6", &["Ethernet1", "Ethernet2", "Ethernet6"]),
            ("port-channel 1 - 2", &["port-channel1", "port-channel2"]),
            ("Port-channel1-2", &["Port-channel1", "Port-channel2"]),
            ("gi0/1.10 - 11", &["gi0/1.10", "gi0/1.11"]),
            ("1-3,7", &["1", "2", "3", "7"]),
            ("A1-A3", &["A1", "A2", "A3"]),
            ("fa0/2, fa0/1 - 3", &["fa0/2", "fa0/1", "fa0/3"]),
            ("fa0/1", &["fa0/1"]),
        ] {
            assert_eq!(
                list(text).expect(text),
                expected
                    .iter()
                    .map(|name| name.to_string())
                    .collect::<Vec<_>>(),
                "{text}"
            );
        }
    }

    #[test]
    fn a_list_that_can_be_read_two_ways_is_not_read() {
        for (text, why) in [
            ("fa0/1 - 4, 7", "whole name"),
            ("fa0/1 - gi0/4", "one kind"),
            ("gi1/0/1 - 2/0/4", "last number"),
            ("gi1/0/1 - gi2/0/1", "last number"),
            ("fa0/4 - 1", "backwards"),
            ("fa0/1 - 40000000", "more interfaces"),
            ("fa0/1,,fa0/2", "nothing between"),
            ("macro uplinks", "not an interface"),
            ("uplinks", "not an interface"),
            ("fa0/1 - x", "does not end"),
            ("fa0/1 fa0/2", "not an interface"),
            ("", "nothing between"),
        ] {
            let error = list(text).expect_err(text);
            assert!(error.contains(why), "{text}: {error}");
        }
    }

    #[test]
    fn many_long_ranges_in_one_line_are_no_list_either() {
        let ranges = |slots: std::ops::RangeInclusive<u32>| {
            let each = slots.map(|slot| format!("Ethernet{slot}/1-2000"));
            each.collect::<Vec<_>>().join(",")
        };
        assert_eq!(list(&ranges(1..=2)).unwrap().len(), 4000);
        let error = list(&ranges(1..=500)).unwrap_err();
        assert!(
            error.contains("`Ethernet3/1-2000` makes it more interfaces"),
            "{error}"
        );
        // Said over and over, the same ones are as much work.
        list(&ranges(1..=1).repeat(3).replace("2000E", "2000,E")).unwrap_err();
    }

    #[test]
    fn what_configuration_makes_is_told_from_what_the_hardware_has() {
        for name in [
            "Vlan30",
            "vlan 30",
            "lo5",
            "Tunnel1",
            "port-channel7",
            "Port-Channel7",
            "Bundle-Ether1",
            "gi0/1.100",
            "Vlanif20",
        ] {
            assert!(is_made(name), "{name}");
        }
        for name in ["fa0/99", "Ethernet1/50", "Serial0/0/0", "mgmt0", "24", "A1"] {
            assert!(!is_made(name), "{name}");
        }
    }

    #[test]
    fn compares_and_sorts_naturally() {
        assert!(same("Gi0/1", "gigabitethernet0/1"));
        assert!(!same("Gi0/1", "Fa0/1"));
        let mut names = vec!["Gi1/0/10", "Gi1/0/2", "Fa0/1", "Gi1/0/1", "Vlan10", "Vlan2"];
        names.sort_by_key(|name| sort_key(name));
        assert_eq!(
            names,
            ["Fa0/1", "Gi1/0/1", "Gi1/0/2", "Gi1/0/10", "Vlan2", "Vlan10"]
        );
    }
}
