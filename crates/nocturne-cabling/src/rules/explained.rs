//! Whether everybody on a port is accounted for.
//!
//! A port with one address on it says where that address is. A port with
//! several says it only when there is a reason for the others: a computer
//! behind its phone, the clients of an access point. Without one there is
//! something between that nobody has named, and where that stands nobody
//! knows. This is the one place where that is decided.

use std::collections::BTreeSet;

use crate::ident::Ref;
use crate::model::GearKind;

/// One address that is learnt on the port.
#[derive(Clone, Debug)]
pub struct Learnt {
    /// As [`crate::ident::mac`] writes it.
    pub mac: String,
    /// The thing it belongs to, where somebody knows.
    pub thing: Option<Ref>,
    /// What that is; *unknown* where nobody said.
    pub kind: GearKind,
}

/// Everything that is known about one port.
#[derive(Clone, Debug, Default)]
pub struct OnPort<'a> {
    pub learnt: &'a [Learnt],
    /// What names itself there by a neighbour protocol.
    pub heard: &'a [Heard],
    /// What somebody wrote the port is for, and how many addresses are to be
    /// expected with it.
    pub used_for: Option<(&'a str, Expected)>,
}

/// How many addresses a use brings with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expected {
    One,
    Few,
    Many,
}

/// How many are still few.
const FEW: usize = 4;

/// Why there is nothing unnamed between the port and what is on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Explained {
    /// Nobody else is there.
    Alone,
    /// A phone, and the one computer plugged into it.
    Phone,
    /// An access point, with whoever is on its wireless.
    AccessPoint,
    /// Several addresses of one machine: its own, or those of the virtual
    /// ones in it.
    OneMachine,
    /// A recorder, with what hangs on its own sockets.
    Recorder,
    /// Somebody wrote that so many are to be expected there.
    Use(String),
}

/// Why everybody who is on a port is there, if that can be said.
pub fn explained(port: &OnPort<'_>) -> Option<Explained> {
    let learnt: Vec<&Learnt> = port
        .learnt
        .iter()
        .filter(|one| is_somebody(&one.mac))
        .collect();
    if learnt.len() <= 1 {
        return Some(Explained::Alone);
    }
    let things: BTreeSet<Option<&Ref>> = learnt.iter().map(|one| one.thing.as_ref()).collect();
    if things.len() == 1 && !things.contains(&None) {
        return Some(Explained::OneMachine);
    }
    // What hands on the traffic of others says nothing about whose it is, so
    // whoever is behind it may be anywhere behind it.
    let heard = |kind: GearKind| port.heard.iter().any(|heard| heard.kind == kind);
    if learnt.iter().any(|one| leads_on(one.kind))
        || port.heard.iter().any(|heard| heard.leads == Some(true))
    {
        return None;
    }
    if let Some((name, expected)) = port.used_for
        && (expected == Expected::Many || (expected == Expected::Few && learnt.len() <= FEW))
    {
        return Some(Explained::Use(name.to_owned()));
    }
    let of = |kind: GearKind| learnt.iter().filter(|one| one.kind == kind).count();
    if heard(GearKind::AccessPoint) || of(GearKind::AccessPoint) > 0 {
        return Some(Explained::AccessPoint);
    }
    // One phone and one more. Two would need a switch between.
    if learnt.len() == 2 && (of(GearKind::Phone) == 1 || heard(GearKind::Phone)) {
        return Some(Explained::Phone);
    }
    let virtual_ones = learnt.iter().filter(|one| is_virtual(one)).count();
    let hosts = of(GearKind::Hypervisor);
    let unnamed = learnt
        .iter()
        .filter(|one| one.kind == GearKind::Unknown && !is_virtual(one))
        .count();
    if learnt.len() - virtual_ones <= 1
        || (hosts == 1 && hosts + virtual_ones + unnamed == learnt.len())
    {
        return Some(Explained::OneMachine);
    }
    if of(GearKind::Recorder) == 1
        && learnt.iter().all(|one| {
            matches!(
                one.kind,
                GearKind::Recorder | GearKind::Camera | GearKind::Encoder | GearKind::Intercom
            ) || one.kind == GearKind::Unknown
        })
    {
        return Some(Explained::Recorder);
    }
    // Phones and laptops make up an address for every wireless network they
    // join. Where most are of that kind, they are on one.
    let made_up = learnt
        .iter()
        .filter(|one| is_private(&one.mac) && !is_virtual(one))
        .count();
    if made_up >= 3 && made_up * 2 > learnt.len() {
        return Some(Explained::AccessPoint);
    }
    None
}

/// What hands on the traffic of others over cable, so that one of it may
/// stand in another building than what it hangs on.
pub fn leads_on(kind: GearKind) -> bool {
    kind.does().forwards && kind != GearKind::AccessPoint
}

/// Whether a thing of this kind is in the building of the switch it hangs on.
/// Only what ends a cable is: fibre goes from building to building, so a
/// switch says nothing about where the next one stands. Of what nobody has
/// said what it is, nothing is taken for granted.
pub fn inherits(kind: GearKind) -> bool {
    let does = kind.does();
    does.electronics && !leads_on(kind) && kind != GearKind::MediaConverter
}

fn bytes(mac: &str) -> Option<[u8; 6]> {
    let mut bytes = [0; 6];
    let mut parts = mac.split(':');
    for byte in &mut bytes {
        *byte = u8::from_str_radix(parts.next()?, 16).ok()?;
    }
    parts.next().is_none().then_some(bytes)
}

/// Whether an address in a table is a machine's own: not one that a group
/// listens to, and not one that several routers answer for together.
fn is_somebody(mac: &str) -> bool {
    bytes(mac).is_none_or(|mac| mac[0] & 1 == 0 && mac != [0; 6] && !is_shared(mac))
}

/// The addresses a group of routers answers for together (VRRP, and the
/// older protocols of that sort), as the standards give them out.
fn is_shared(mac: [u8; 6]) -> bool {
    matches!(
        mac,
        [0x00, 0x00, 0x5e, 0x00, 0x01 | 0x02, _]
            | [0x00, 0x00, 0x0c, 0x07, 0xac, _]
            | [0x00, 0x00, 0x0c, 0x9f, 0xf0..=0xff, _]
            | [0x00, 0x05, 0x73, 0xa0..=0xaf, _, _]
            | [0x00, 0x07, 0xb4, 0x00, _, _]
    )
}

/// An address that a machine made up instead of having been built with it.
fn is_private(mac: &str) -> bool {
    bytes(mac).is_some_and(|mac| mac[0] & 2 != 0)
}

/// A virtual machine, or a container: by what is known of it, else by the
/// block of addresses that the programs running them hand out.
fn is_virtual(one: &Learnt) -> bool {
    const BLOCKS: [[u8; 3]; 10] = [
        [0x00, 0x05, 0x69],
        [0x00, 0x0c, 0x29],
        [0x00, 0x15, 0x5d],
        [0x00, 0x16, 0x3e],
        [0x00, 0x1c, 0x14],
        [0x00, 0x1c, 0x42],
        [0x00, 0x50, 0x56],
        [0x08, 0x00, 0x27],
        [0x52, 0x54, 0x00],
        [0xbc, 0x24, 0x11],
    ];
    one.kind == GearKind::VirtualMachine
        || one.kind == GearKind::Unknown
            && bytes(&one.mac)
                .is_some_and(|[a, b, c, ..]| BLOCKS.contains(&[a, b, c]) || (a, b) == (0x02, 0x42))
}

/// What a neighbour says about itself: the capabilities in its announcement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub kind: GearKind,
    /// Whether it hands on what others send. `None`: it did not say.
    pub leads: Option<bool>,
}

impl Heard {
    /// From the words or letters a device's listing has for them. The same
    /// letter means another thing in the other protocol: `T` is a telephone
    /// in LLDP and a bridge in CDP, `P` a repeater and a phone.
    pub fn of(protocol: &str, capabilities: &str) -> Heard {
        let text = capabilities.to_ascii_lowercase();
        let lldp = protocol.to_ascii_lowercase().contains("lldp");
        let words: Vec<&str> = text
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        let has = |words_for: &[&str], letter: Option<&str>| {
            words_for.iter().any(|word| text.contains(word))
                || letter.is_some_and(|letter| words.contains(&letter))
        };
        let either =
            |lldp_is: &'static str, cdp_is: &'static str| Some(if lldp { lldp_is } else { cdp_is });
        let heard = |kind, leads| Heard {
            kind,
            leads: Some(leads),
        };
        if words.is_empty() {
            return Heard {
                kind: GearKind::Unknown,
                leads: None,
            };
        }
        if has(
            &["wlan", "access point", "access-point", "wireless"],
            lldp.then_some("w"),
        ) {
            return heard(GearKind::AccessPoint, false);
        }
        if has(&["phone"], either("t", "p")) {
            return heard(GearKind::Phone, false);
        }
        let switch = has(&["bridge", "switch"], either("b", "s")) || (!lldp && has(&[], Some("t")));
        if switch || (!lldp && has(&[], Some("b"))) {
            return heard(GearKind::Switch, true);
        }
        if has(&["router"], Some("r")) {
            return heard(GearKind::Router, true);
        }
        // *Station only*, *Host*: it ends here, and what it is it does not say.
        if has(&["station", "host"], either("s", "h")) {
            return heard(GearKind::Unknown, false);
        }
        Heard {
            kind: GearKind::Unknown,
            leads: None,
        }
    }
}

/// What the cable in a port is made of, as far as the port says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Copper,
    /// Glass: it may well end in another building.
    Fibre,
    /// A cage, with nobody knows what in it.
    Cage,
    NotKnown,
}

/// From what a device calls the port and its type.
pub fn medium(name: &str, kind: &str) -> Medium {
    let kind = kind.to_ascii_lowercase();
    let kind: String = kind.chars().filter(|ch| !matches!(ch, '-' | ' ')).collect();
    let any = |words: &[&str]| words.iter().any(|word| kind.contains(word));
    // Twinax first: it is "10GBASE-CU", and "CR" begins no name of a glass.
    if any(&[
        "basecu", "basecx", "basecr", "twinax", "dac", "copper", "basetx", "baset", "rj45",
    ]) {
        return Medium::Copper;
    }
    if any(&[
        "basesx", "baselx", "baselh", "basezx", "basebx", "baseex", "basesr", "baselr", "baseer",
        "basezr", "baselrm", "basefx", "fiber", "fibre", "optical",
    ]) {
        return Medium::Fibre;
    }
    let name = name.to_ascii_lowercase();
    let speed = [
        "tengig",
        "twentyfive",
        "fortygig",
        "hundredgig",
        "te",
        "xe",
        "xge",
    ];
    if any(&["sfp", "xfp", "gbic"])
        || name.contains("sfp")
        || speed.iter().any(|word| {
            name.strip_prefix(word).is_some_and(|rest| {
                !rest.starts_with(|ch: char| ch.is_ascii_lowercase()) || word.len() > 3
            })
        })
    {
        return Medium::Cage;
    }
    if kind.is_empty() && !name.starts_with("ether") {
        return Medium::NotKnown;
    }
    if name.starts_with("ether") {
        // RouterOS calls its copper ports so, and the others `sfp`.
        return Medium::Copper;
    }
    Medium::NotKnown
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn one(n: u8, kind: GearKind) -> Learnt {
        Learnt {
            mac: format!("00:1b:21:00:00:{n:02x}"),
            thing: None,
            kind,
        }
    }

    fn at(mac: &str) -> Learnt {
        Learnt {
            mac: mac.into(),
            thing: None,
            kind: GearKind::Unknown,
        }
    }

    fn why(learnt: &[Learnt]) -> Option<Explained> {
        explained(&OnPort {
            learnt,
            ..OnPort::default()
        })
    }

    use GearKind::{
        AccessPoint, Camera, Computer, Hypervisor, Phone, Recorder, Switch, Unknown,
        UnmanagedSwitch,
    };

    #[test]
    fn a_phone_explains_one_computer_and_not_two() {
        assert_eq!(
            why(&[one(1, Phone), one(2, Unknown)]),
            Some(Explained::Phone)
        );
        assert_eq!(
            why(&[one(1, Phone), one(2, Unknown), one(3, Unknown)]),
            None
        );
        // It says so itself, and nobody knows which of the two it is.
        let heard = [Heard::of("lldp", "Bridge, Telephone")];
        let learnt = [one(1, Unknown), one(2, Unknown)];
        let port = OnPort {
            learnt: &learnt,
            heard: &heard,
            used_for: None,
        };
        assert_eq!(explained(&port), Some(Explained::Phone));
        assert_eq!(why(&learnt), None);
    }

    #[test]
    fn cameras_in_a_row_are_behind_something() {
        let cameras: Vec<Learnt> = (0..5).map(|n| one(n, Camera)).collect();
        assert_eq!(why(&cameras), None);
        assert_eq!(why(&cameras[..1]), Some(Explained::Alone));
        let mut with_recorder = cameras.clone();
        with_recorder.push(one(9, Recorder));
        assert_eq!(why(&with_recorder), Some(Explained::Recorder));
        with_recorder.push(one(10, Computer));
        assert_eq!(why(&with_recorder), None, "no recorder hands on a computer");
    }

    #[test]
    fn a_switch_among_them_explains_nobody() {
        for kind in [
            Switch,
            UnmanagedSwitch,
            GearKind::Router,
            GearKind::RadioBridge,
        ] {
            assert_eq!(why(&[one(1, kind), one(2, Phone)]), None, "{}", kind.word());
            assert_eq!(why(&[one(1, kind), one(2, AccessPoint)]), None);
            let learnt = [one(1, kind), one(2, Unknown)];
            let port = OnPort {
                learnt: &learnt,
                heard: &[],
                used_for: Some(("Server", Expected::Many)),
            };
            assert_eq!(explained(&port), None, "also where a use is written");
        }
        let heard = [Heard::of("cdp", "S I")];
        let learnt = [one(1, AccessPoint), one(2, Unknown)];
        let port = OnPort {
            learnt: &learnt,
            heard: &heard,
            used_for: None,
        };
        assert_eq!(explained(&port), None);
    }

    #[test]
    fn an_access_point_is_told_by_itself_or_by_addresses_that_were_made_up() {
        assert_eq!(
            why(&[one(1, AccessPoint), one(2, Unknown), one(3, Unknown)]),
            Some(Explained::AccessPoint)
        );
        let crowd = [
            at("00:1b:21:00:00:01"),
            at("da:a1:19:00:00:02"),
            at("3e:12:00:00:00:03"),
            at("9a:12:00:00:00:04"),
        ];
        assert_eq!(why(&crowd), Some(Explained::AccessPoint));
        assert_eq!(why(&crowd[..3]), None, "two are no crowd");
        let mixed: Vec<Learnt> = crowd
            .iter()
            .cloned()
            .chain((0..3).map(|n| one(n + 10, Camera)))
            .collect();
        assert_eq!(why(&mixed), None, "three of seven are not most");
    }

    #[test]
    fn a_machine_with_others_in_it_is_one_machine() {
        let guests = [
            at("00:1b:21:00:00:01"),
            at("00:50:56:00:00:02"),
            at("52:54:00:00:00:03"),
            at("02:42:ac:11:00:02"),
        ];
        assert_eq!(why(&guests), Some(Explained::OneMachine));
        let two_hosts = [&guests[..], &[at("00:1b:21:00:00:09")]].concat();
        assert_eq!(why(&two_hosts), None);
        let known = [one(1, Hypervisor), one(2, Unknown), one(3, Unknown)];
        assert_eq!(why(&known), Some(Explained::OneMachine));
        let same: Vec<Learnt> = (0..3)
            .map(|n| Learnt {
                thing: Ref::parse("gear:nvr"),
                ..one(n, Unknown)
            })
            .collect();
        assert_eq!(why(&same), Some(Explained::OneMachine));
    }

    #[test]
    fn addresses_of_a_group_or_of_several_routers_are_nobody() {
        assert_eq!(
            why(&[
                one(1, GearKind::Router),
                at("00:00:5e:00:01:0a"),
                at("00:00:0c:07:ac:0a"),
                at("01:00:5e:00:00:fb"),
                at("33:33:00:00:00:01"),
            ]),
            Some(Explained::Alone)
        );
    }

    #[test]
    fn a_written_use_explains_as_many_as_it_expects() {
        let learnt: Vec<Learnt> = (0..6).map(|n| one(n, Unknown)).collect();
        let with = |expected, count: usize| {
            explained(&OnPort {
                learnt: &learnt[..count],
                heard: &[],
                used_for: Some(("Server", expected)),
            })
        };
        let server = Some(Explained::Use("Server".into()));
        assert_eq!(with(Expected::Many, 6), server);
        assert_eq!(with(Expected::Few, 4), server);
        assert_eq!(with(Expected::Few, 5), None);
        assert_eq!(with(Expected::One, 2), None, "that is one too many");
    }

    #[test]
    fn the_letters_of_a_neighbour_are_read_in_its_own_protocol() {
        let cases = [
            ("cdp", "R S I", Switch, Some(true)),
            ("cdp", "H P M", Phone, Some(false)),
            ("cdp", "T B I", Switch, Some(true)),
            ("cdp", "H", Unknown, Some(false)),
            ("cdp", "Router Switch IGMP", Switch, Some(true)),
            ("cdp", "R", GearKind::Router, Some(true)),
            ("lldp", "B, T", Phone, Some(false)),
            ("lldp", "B, W, R", AccessPoint, Some(false)),
            ("lldp", "S", Unknown, Some(false)),
            ("lldp", "B, R", Switch, Some(true)),
            ("lldp", "Station Only", Unknown, Some(false)),
            (
                "mndp",
                "bridge,wlan-ap,router,station-only",
                AccessPoint,
                Some(false),
            ),
            ("mndp", "bridge,router", Switch, Some(true)),
            ("lldp", "", Unknown, None),
            ("lldp", "P", Unknown, None),
        ];
        for (protocol, capabilities, kind, leads) in cases {
            assert_eq!(
                Heard::of(protocol, capabilities),
                Heard { kind, leads },
                "{protocol} {capabilities}"
            );
        }
    }

    #[test]
    fn only_what_ends_a_cable_is_where_the_switch_is() {
        for kind in [
            Camera,
            Phone,
            AccessPoint,
            Recorder,
            Computer,
            GearKind::Printer,
        ] {
            assert!(inherits(kind), "{}", kind.word());
        }
        for kind in [
            Switch,
            UnmanagedSwitch,
            GearKind::Router,
            GearKind::Firewall,
            GearKind::RadioBridge,
            GearKind::MediaConverter,
            Unknown,
            GearKind::Panel,
        ] {
            assert!(!inherits(kind), "{}", kind.word());
        }
    }

    #[test]
    fn glass_and_cages_are_told_from_copper() {
        for (name, kind, is) in [
            ("GigabitEthernet1/0/5", "10/100/1000BaseTX", Medium::Copper),
            ("GigabitEthernet1/0/49", "1000BaseSX SFP", Medium::Fibre),
            (
                "GigabitEthernet1/0/49",
                "10/100/1000BaseTX SFP",
                Medium::Copper,
            ),
            ("TenGigabitEthernet1/1/1", "SFP-10GBase-LR", Medium::Fibre),
            ("TenGigabitEthernet1/1/1", "SFP-10GBase-CX1", Medium::Copper),
            ("TenGigabitEthernet1/1/1", "", Medium::Cage),
            ("Te1/1/1", "", Medium::Cage),
            ("GigabitEthernet1/0/5", "", Medium::NotKnown),
            ("ether5", "ether", Medium::Copper),
            ("sfp-sfpplus1", "ether", Medium::Cage),
            ("Gi1/0/49", "Not Present SFP", Medium::Cage),
        ] {
            assert_eq!(medium(name, kind), is, "{name} {kind}");
        }
    }
}
