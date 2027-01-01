//! What a device wrote, made fit to be shown and compared.
//!
//! An agent's strings are data from the other end of a cable: a neighbour
//! can announce any name it likes, and some switches pad theirs with NULs or
//! put a line break in the middle.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use nocturne_snmp::Value;

/// The beginning of a sentence about how many: "1 route is", "2 addresses are".
pub fn there_are(count: usize, of_what: &str) -> String {
    match count {
        1 => format!("1 {of_what} is"),
        _ if of_what.ends_with('s') => format!("{count} {of_what}es are"),
        _ => format!("{count} {of_what}s are"),
    }
}

/// The most characters of one string that are kept. A `DisplayString` and
/// every string of LLDP end at 255; an agent that sends sixty thousand is not
/// naming anything.
const MOST: usize = 255;

/// A string as one line: no control characters, no invisible ones that turn
/// the text around or hide in it, runs of white space as one space. `None`
/// for one that is empty or is not text at all.
pub fn line(value: &Value) -> Option<String> {
    let text = value.as_text()?;
    let visible: String = text.chars().filter(|c| !is_invisible(*c)).collect();
    let mut line = String::with_capacity(visible.len().min(MOST));
    for word in visible.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if line.chars().count() > MOST {
        line = line.chars().take(MOST - 1).collect::<String>();
        line.push('…');
    }
    (!line.is_empty()).then_some(line)
}

/// An interface's name, or a word that may be one: visible characters as the
/// agent has them, inner spaces included, because other tables and other
/// people spell it that way too. `None` for one that is empty or not text.
pub fn name(value: &Value) -> Option<String> {
    let text: String = value
        .as_text()?
        .chars()
        .filter(|c| !is_invisible(*c))
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let name: String = text.trim().chars().take(MOST).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

/// Characters that show nothing and change how what is around them reads, or
/// make two names that look the same two: zero-width ones, the marks that
/// reverse the direction of text, soft hyphens, blank letters, variation
/// selectors and tags (Unicode's `Default_Ignorable_Code_Point`).
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
        | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}')
}

/// A cell as a profile's `where` tests compare it: integers in decimal,
/// object identifiers dotted with no leading dot, strings trimmed.
pub fn plain(value: &Value) -> Option<String> {
    match value {
        Value::Integer(number) => Some(number.to_string()),
        Value::Counter32(number) | Value::Gauge32(number) | Value::TimeTicks(number) => {
            Some(number.to_string())
        }
        Value::Counter64(number) => Some(number.to_string()),
        Value::Oid(oid) => Some(oid.to_string()),
        Value::IpAddress(_) => Some(value.display()),
        Value::OctetString(_) => value.as_text().map(|text| text.trim().to_string()),
        _ => None,
    }
}

/// Six octets as `aa:bb:cc:dd:ee:ff`.
pub fn mac(octets: &[u8]) -> Option<String> {
    let octets: &[u8; 6] = octets.try_into().ok()?;
    Some(octets.map(|octet| format!("{octet:02x}")).join(":"))
}

/// A MAC address as agents give one: six octets, or its spelling as text
/// (`00:1B:21:AA:BB:CC`, `001b.21aa.bbcc`, `0:1b:21:aa:b:cc`). `None` for
/// anything else.
pub fn mac_of(value: &Value) -> Option<String> {
    let bytes = value.as_bytes()?;
    if let Some(mac) = mac(bytes) {
        return Some(mac);
    }
    let text = value.as_text()?;
    let parts: Vec<&str> = text.trim().split([':', '-', '.']).collect();
    let digits: String = match parts.len() {
        // An octet may be written with one digit when it has a separator.
        6 => parts.iter().map(|part| format!("{part:0>2}")).collect(),
        _ => parts.concat(),
    };
    if digits.len() != 12 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    mac(&hex::decode(digits).ok()?)
}

/// The arcs of an index that are one octet each, or `None` when one is not.
pub fn octets(arcs: &[u32]) -> Option<Vec<u8>> {
    arcs.iter().map(|arc| u8::try_from(*arc).ok()).collect()
}

/// Whether a MAC is a station's: not all zeroes, and not a group address
/// (multicast, broadcast), which nothing is plugged in under.
pub fn is_station(mac: &str) -> bool {
    mac != "00:00:00:00:00:00"
        && u8::from_str_radix(mac.get(..2).unwrap_or_default(), 16)
            .is_ok_and(|first| first & 1 == 0)
}

/// Four or sixteen octets as an address.
pub fn ip(octets: &[u8]) -> Option<IpAddr> {
    if let Ok(octets) = <[u8; 4]>::try_from(octets) {
        return Some(IpAddr::V4(Ipv4Addr::from(octets)));
    }
    <[u8; 16]>::try_from(octets)
        .ok()
        .map(|octets| IpAddr::V6(Ipv6Addr::from(octets)))
}

/// `InetAddressType` and `InetAddress` as they stand at the end of an index.
/// Some agents (Cisco ASA, FS) leave out how long the address is, which the
/// number of arcs that are left says as well.
pub fn last_ip(arcs: &[u32]) -> Option<IpAddr> {
    match arcs {
        [1, address @ ..] if address.len() == 4 => ip(&octets(address)?),
        [2, address @ ..] if address.len() == 16 => ip(&octets(address)?),
        _ => indexed_ip(arcs)
            .filter(|(_, left)| left.is_empty())
            .map(|(address, _)| address),
    }
}

/// `InetAddressType` and `InetAddress` as they stand in an index: the type,
/// how many octets follow, and the octets — the scoped types with their zone
/// behind the address. Gives the address and the arcs left over.
pub fn indexed_ip(arcs: &[u32]) -> Option<(IpAddr, &[u32])> {
    let (kind, rest) = arcs.split_first()?;
    let (length, rest) = rest.split_first()?;
    let length = usize::try_from(*length).ok()?;
    if rest.len() < length {
        return None;
    }
    let (address, left) = rest.split_at(length);
    let wanted = match kind {
        1 | 3 => 4,
        2 | 4 => 16,
        _ => return None,
    };
    let address = ip(&octets(address.get(..wanted)?)?)?;
    Some((address, left))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_string_from_a_device_is_one_line_of_visible_text() {
        for (given, expected) in [
            (&b"Gi0/1"[..], Some("Gi0/1")),
            (b"  uplink\r\n to  CORE\0\0", Some("uplink to CORE")),
            (b"", None),
            (b"   ", None),
            // Not text: a MAC address, a bitmap.
            (&[0x00, 0x1b, 0x21, 0xaa, 0xbb, 0xcc], None),
            // A terminal's escape sequence is not a name.
            (b"\x1b[2J\x1b[31mCORE1", None),
        ] {
            assert_eq!(
                line(&Value::OctetString(given.to_vec())).as_deref(),
                expected,
                "{given:?}"
            );
        }
        assert_eq!(line(&Value::Integer(7)), None);
        // Text that reads as something else than what it is.
        assert_eq!(
            line(&Value::from("CORE\u{202e}1WS\u{200b}")).as_deref(),
            Some("CORE1WS")
        );
        for hidden in ['\u{61c}', '\u{ad}', '\u{3164}', '\u{fe0f}', '\u{e0041}'] {
            let given = Value::from(format!("CO{hidden}RE1{hidden}").as_str());
            assert_eq!(line(&given).as_deref(), Some("CORE1"), "{hidden:?}");
            assert_eq!(name(&given).as_deref(), Some("CORE1"), "{hidden:?}");
        }
        let long = line(&Value::from("x".repeat(60_000))).unwrap();
        assert_eq!(long.chars().count(), 255);
        assert!(
            long.ends_with('…'),
            "and it shows that something is missing"
        );
    }

    #[test]
    fn an_interface_name_keeps_its_own_spaces() {
        let name = |given: &[u8]| super::name(&Value::OctetString(given.to_vec()));
        assert_eq!(
            name(b" Slot 0  Port 1 \0").as_deref(),
            Some("Slot 0  Port 1")
        );
        assert_eq!(name(b"ge\t1").as_deref(), Some("ge 1"));
        assert_eq!(name(b"  "), None);
        assert_eq!(name(&[0, 1, 2]), None);
    }

    #[test]
    fn a_mac_is_read_as_octets_and_as_the_text_some_agents_send() {
        let octets = Value::OctetString(vec![0x00, 0x1b, 0x21, 0xaa, 0x0b, 0xcc]);
        assert_eq!(mac_of(&octets).as_deref(), Some("00:1b:21:aa:0b:cc"));
        for text in [
            "00:1B:21:AA:0B:CC",
            "001b.21aa.0bcc",
            "00-1b-21-aa-0b-cc",
            "0:1b:21:aa:b:cc",
        ] {
            assert_eq!(
                mac_of(&Value::from(text)).as_deref(),
                Some("00:1b:21:aa:0b:cc"),
                "{text}"
            );
        }
        for not in [
            "",
            "a switch",
            "00:1b:21:aa:0b",
            "00:1b:21:aa:0b:zz",
            "é1b21aa0bcc",
        ] {
            assert_eq!(mac_of(&Value::from(not)), None, "{not}");
        }
        assert_eq!(mac_of(&Value::OctetString(vec![0; 8])), None);
        assert!(is_station("00:1b:21:aa:0b:cc"));
        for nobody in [
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "01:00:5e:00:00:01",
            "",
        ] {
            assert!(!is_station(nobody), "{nobody}");
        }
    }

    #[test]
    fn an_address_in_an_index_says_how_long_it_is() {
        let v4 = [1, 4, 10, 0, 0, 9, 24];
        assert_eq!(
            indexed_ip(&v4),
            Some(("10.0.0.9".parse().unwrap(), &[24u32][..]))
        );
        let mut v6 = vec![2, 16];
        v6.extend([
            0x20u32, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
        ]);
        assert_eq!(
            indexed_ip(&v6),
            Some(("2001:db8::1".parse().unwrap(), &[][..]))
        );
        // A scoped address carries its zone behind it.
        let mut scoped = vec![4, 20, 0xfe, 0x80];
        scoped.extend([0; 13]);
        scoped.extend([1, 0, 0, 0, 7, 99]);
        assert_eq!(
            indexed_ip(&scoped),
            Some(("fe80::1".parse().unwrap(), &[99u32][..]))
        );
        assert_eq!(last_ip(&v4[..6]), Some("10.0.0.9".parse().unwrap()));
        assert_eq!(last_ip(&v4), None, "there is more behind it");
        assert_eq!(
            last_ip(&[1, 10, 0, 0, 9]),
            Some("10.0.0.9".parse().unwrap()),
            "an agent that does not say how long it is"
        );
        for bad in [
            &[][..],
            &[1],
            &[1, 4, 10, 0, 0],
            &[1, 3, 10, 0, 0],
            &[16, 4, 1, 2, 3, 4],
            &[1, 4, 10, 0, 0, 300],
            &[1, u32::MAX, 10],
        ] {
            assert_eq!(indexed_ip(bad), None, "{bad:?}");
        }
    }
}
