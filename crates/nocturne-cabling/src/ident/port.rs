//! Which port of a thing somebody meant.

use nocturne_drivers::ifname;

use super::{PortName, Ports, fold};

/// Why a port was not found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortMiss {
    /// There is none like that. `has` says which there are, in a few words.
    None { has: String },
    /// A copper port and an uplink are both number 5.
    Several(Vec<PortName>),
}

/// The key a port is stored under. `long`: the device's names are of the
/// family that is abbreviated, so `Gi1/0/5` and `GigabitEthernet1/0/5` are
/// one; everywhere else a name is the device's own spelling.
pub fn port_key(name: &str, long: bool) -> String {
    if long {
        ifname::long(name)
    } else {
        name.trim().to_owned()
    }
}

/// The number at the end of a port's name: the 5 of `Gi1/0/5`.
pub fn port_number(name: &str) -> Option<u32> {
    let digits = name.len() - name.trim_end_matches(|ch: char| ch.is_ascii_digit()).len();
    name[name.len() - digits..].parse().ok()
}

/// Whether a name is one of those nobody can plug a cable into. Told by the
/// name alone, for want of anything better: whoever knows the interface's type
/// says it in [`PortName::is_virtual`].
pub fn is_virtual(name: &str) -> bool {
    const PREFIXES: [&str; 37] = [
        "vlan",
        "vl",
        "loopback",
        "tunnel",
        "tu",
        "port-channel",
        "portchannel",
        "po",
        "bvi",
        "bdi",
        "null",
        "nu",
        "bridge",
        "br",
        "bond",
        "bonding",
        "lag",
        "ae",
        "irb",
        "virbr",
        "docker",
        "veth",
        "wg",
        "wireguard",
        "pppoe",
        "pppoe-out",
        "ppp",
        "l2tp",
        "ovpn",
        "sstp",
        "gre",
        "eoip",
        "ipip",
        "vxlan",
        "nve",
        "dummy",
        "bundle-ether",
    ];
    let name = name.trim().to_ascii_lowercase();
    let stem = name.trim_end_matches(|ch: char| {
        ch.is_ascii_digit() || matches!(ch, '/' | '.' | ':' | '_' | ' ')
    });
    let stem = stem.trim_end_matches('-');
    // `Gi0/0.100`: a piece of a port, not a port.
    let piece = name.rsplit_once('.').is_some_and(|(port, tag)| {
        port.ends_with(|ch: char| ch.is_ascii_digit())
            && tag.bytes().all(|b| b.is_ascii_digit())
            && port.contains(|ch: char| ch.is_ascii_alphabetic())
    });
    piece || name == "lo" || name == "lo0" || PREFIXES.contains(&stem)
}

/// Whether a name says that several ports are used as one: `Port-channel1`,
/// `Po1`, `bond1`, `ae0`, `Eth-Trunk2`, `Trk3`.
pub fn is_bundle(name: &str) -> bool {
    const STEMS: [&str; 11] = [
        "port-channel",
        "portchannel",
        "po",
        "bundle-ether",
        "bond",
        "bonding",
        "lag",
        "ae",
        "eth-trunk",
        "trk",
        "bridge-aggregation",
    ];
    let name = name.trim().to_ascii_lowercase();
    let stem = name.trim_end_matches(|ch: char| ch.is_ascii_digit() || matches!(ch, '/' | ' '));
    stem.len() < name.len() && STEMS.contains(&stem.trim_end_matches('-'))
}

/// Look a typed port up. For a thing whose ports nobody knows the answer is
/// what was typed.
pub fn find_port(ports: &Ports, typed: &str) -> Result<PortName, PortMiss> {
    let typed = typed.trim();
    let all = match ports {
        Ports::Listed(all) => all,
        Ports::NotKnown { long } => {
            let key = port_key(typed, *long);
            return Ok(PortName {
                number: port_number(&key),
                is_virtual: is_virtual(&key),
                shown: typed.to_owned(),
                printed: None,
                key,
            });
        }
    };
    let only = |found: Vec<&PortName>| match found.as_slice() {
        [] => None,
        [one] => Some(Ok((*one).clone())),
        several => Some(Err(PortMiss::Several(
            several.iter().copied().cloned().collect(),
        ))),
    };
    let with =
        |fits: &dyn Fn(&PortName) -> bool| only(all.iter().filter(|port| fits(port)).collect());

    let number: Option<u32> = typed
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| typed.parse().ok())
        .flatten();
    // What is printed on the front comes first: that is what whoever stands
    // before it reads out.
    if let Some(answer) = with(&|port| {
        port.printed
            .as_deref()
            .is_some_and(|printed| printed.eq_ignore_ascii_case(typed))
    }) {
        return answer;
    }
    if let Some(answer) = with(&|port| port.shown == typed || port.key == typed) {
        return answer;
    }
    let key = fold(typed).key;
    if number.is_none() {
        if let Some(answer) =
            with(&|port| fold(&port.shown).key == key || fold(&port.key).key == key)
        {
            return answer;
        }
        if let Some(answer) = with(&|port| ifname::same(&port.shown, typed)) {
            return answer;
        }
        // `1/0/5` for `GigabitEthernet1/0/5`.
        if typed.starts_with(|ch: char| ch.is_ascii_digit())
            && let Some(answer) = with(&|port| {
                !port.is_virtual
                    && port
                        .shown
                        .trim_start_matches(|ch: char| !ch.is_ascii_digit())
                        == typed
            })
        {
            return answer;
        }
    }
    if let Some(number) = number {
        // One whose front says another number is not meant by its own.
        if let Some(answer) =
            with(&|port| !port.is_virtual && port.number == Some(number) && port.printed.is_none())
        {
            return answer;
        }
    }
    Err(PortMiss::None { has: which(all) })
}

/// Which ports a thing has, in a few words: `1 to 48`, `ether1 to ether5,
/// sfp1`.
fn which(ports: &[PortName]) -> String {
    let real: Vec<&PortName> = ports.iter().filter(|port| !port.is_virtual).collect();
    let (Some(first), Some(last)) = (real.first(), real.last()) else {
        return String::new();
    };
    match real.len() {
        1 => first.shown.clone(),
        2 => format!("{} and {}", first.shown, last.shown),
        count => format!("{} to {}, {count} of them", first.shown, last.shown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn listed(names: &[&str]) -> Ports {
        Ports::Listed(
            names
                .iter()
                .map(|name| PortName {
                    key: name.to_string(),
                    shown: name.to_string(),
                    printed: None,
                    number: port_number(name),
                    is_virtual: is_virtual(name),
                })
                .collect(),
        )
    }

    fn key(ports: &Ports, typed: &str) -> String {
        match find_port(ports, typed) {
            Ok(port) => port.key,
            Err(PortMiss::None { has }) => format!("none of {has}"),
            Err(PortMiss::Several(ports)) => {
                let keys: Vec<_> = ports.into_iter().map(|port| port.key).collect();
                format!("one of {}", keys.join(" "))
            }
        }
    }

    #[test]
    fn several_ports_used_as_one_say_so_in_their_name() {
        for name in [
            "Port-channel1",
            "Po12",
            "bond1",
            "ae0",
            "Eth-Trunk2",
            "Trk3",
            "lag 4",
            "Bridge-Aggregation10",
        ] {
            assert!(is_bundle(name), "{name}");
        }
        // A bridge holds ports, and each of them stays itself.
        for name in [
            "Gi1/0/1", "bridge1", "Port 7", "po", "ether1", "Vlan10", "Po1.100",
        ] {
            assert!(!is_bundle(name), "{name}");
        }
    }

    #[test]
    fn a_port_is_found_by_every_way_people_write_it() {
        let switch = listed(&[
            "Vlan5",
            "GigabitEthernet1/0/4",
            "GigabitEthernet1/0/5",
            "TenGigabitEthernet1/1/1",
            "Port-channel5",
        ]);
        for typed in [
            "GigabitEthernet1/0/5",
            "Gi1/0/5",
            "gi 1/0/5",
            "gigabitethernet1/0/5",
            "1/0/5",
            "5",
        ] {
            assert_eq!(key(&switch, typed), "GigabitEthernet1/0/5", "{typed}");
        }
        assert_eq!(key(&switch, "po5"), "Port-channel5", "named, so meant");
        assert_eq!(
            key(&switch, "9"),
            "none of GigabitEthernet1/0/4 to TenGigabitEthernet1/1/1, 3 of them"
        );

        let router = listed(&["ether1", "ether2", "sfp-sfpplus1", "bridge1", "vlan10"]);
        assert_eq!(key(&router, "ether2"), "ether2");
        assert_eq!(key(&router, "2"), "ether2");
        assert_eq!(
            key(&router, "1"),
            "one of ether1 sfp-sfpplus1",
            "copper and uplink are both 1"
        );
        assert_eq!(key(&router, "SFP-SFPPLUS1"), "sfp-sfpplus1");
    }

    #[test]
    fn what_is_printed_on_the_front_is_what_a_number_means() {
        let Ports::Listed(ports) = listed(&["Gi0/1", "Gi0/2", "Gi0/3"]) else {
            unreachable!()
        };
        let mut ports = ports.to_vec();
        ports[0].printed = Some("2".into());
        ports[1].printed = Some("1".into());
        let ports = Ports::Listed(ports.into());
        assert_eq!(key(&ports, "2"), "Gi0/1");
        assert_eq!(key(&ports, "1"), "Gi0/2");
        assert_eq!(key(&ports, "3"), "Gi0/3");
        assert_eq!(
            key(&ports, "Gi0/2"),
            "Gi0/2",
            "its own name is its own name"
        );
        // Nobody who stands before it means the port whose front says 9.
        let Ports::Listed(ports) = ports else {
            unreachable!()
        };
        let mut ports = ports.to_vec();
        ports[2].printed = Some("9".into());
        let ports = Ports::Listed(ports.into());
        assert_eq!(key(&ports, "9"), "Gi0/3");
        assert_eq!(key(&ports, "3"), "none of Gi0/1 to Gi0/3, 3 of them");
    }

    #[test]
    fn a_thing_nobody_read_takes_a_port_as_it_is_typed() {
        assert_eq!(key(&Ports::NotKnown { long: false }, " 7 "), "7");
        assert_eq!(key(&Ports::NotKnown { long: false }, "ether7"), "ether7");
        // Once it is read it will say GigabitEthernet1/0/5, and that is the
        // same port.
        assert_eq!(
            key(&Ports::NotKnown { long: true }, "Gi1/0/5"),
            "GigabitEthernet1/0/5"
        );
    }

    #[test]
    fn what_no_cable_fits_into_is_told_by_its_name() {
        for name in [
            "Vlan10",
            "vlan10",
            "Loopback0",
            "Port-channel1",
            "bridge1",
            "bond0",
            "lo",
            "Tunnel1",
            "Gi0/0.100",
            "pppoe-out1",
            "Bundle-Ether3",
            "br-lan2",
            "wg0",
        ] {
            // `br-lan` is somebody's own word; only what is sure counts.
            assert_eq!(is_virtual(name), name != "br-lan2", "{name}");
        }
        for name in [
            "GigabitEthernet1/0/5",
            "ether1",
            "sfp-sfpplus1",
            "eth0",
            "1",
            "mgmt0",
            "wlan1",
            "Te1/1/4",
            "A1",
            "1.2",
        ] {
            assert!(!is_virtual(name), "{name}");
        }
    }
}
