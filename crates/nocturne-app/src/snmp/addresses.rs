//! The addresses a device has on its interfaces (IP-MIB).
//!
//! The newer of two tables knows IPv6 as well, and says how long the prefix
//! of an address is by pointing at a row of a third one, or points nowhere;
//! the older one has a mask. Agents fill the one, the other or both, and
//! seldom say the same in each.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};

use nocturne_snmp::{Oid, Value, oids};

use super::ask::Asked;
use super::{Reader, session, text};

/// The most addresses of its own one device may have.
const MOST_OWN: usize = 16_384;

/// Addresses in the form `10.0.0.1/24`, or without the length where the
/// agent does not say it, by ifIndex.
#[derive(Debug, Default)]
pub struct Addresses {
    on: BTreeMap<u32, BTreeMap<IpAddr, Option<u8>>>,
}

impl Addresses {
    pub fn v4(&self, index: u32) -> Vec<String> {
        self.of(index, IpAddr::is_ipv4)
    }

    pub fn v6(&self, index: u32) -> Vec<String> {
        self.of(index, IpAddr::is_ipv6)
    }

    fn of(&self, index: u32, wanted: impl Fn(&IpAddr) -> bool) -> Vec<String> {
        self.on
            .get(&index)
            .into_iter()
            .flatten()
            .filter(|(address, _)| wanted(address))
            .map(|(address, length)| match length {
                Some(length) => format!("{address}/{length}"),
                None => address.to_string(),
            })
            .collect()
    }
}

impl Reader {
    /// The device's own addresses.
    pub async fn addresses(&mut self) -> Asked<Addresses> {
        let mut found: BTreeMap<IpAddr, (u32, Option<u8>)> = BTreeMap::new();
        let mut any = false;
        let prefixes = session::oid(oids::IP_ADDRESS_PREFIX_ORIGIN);
        for row in self
            .agent
            .table(
                [
                    oids::IP_ADDRESS_IF_INDEX,
                    oids::IP_ADDRESS_TYPE,
                    oids::IP_ADDRESS_PREFIX,
                    oids::IP_ADDRESS_STATUS,
                ],
                MOST_OWN,
            )
            .await?
        {
            any = true;
            let (Some(address), Some(index)) = (text::last_ip(&row.index), row.number(0)) else {
                continue;
            };
            // A broadcast(3) address is nobody's, and one that is invalid(3)
            // or a duplicate(7) is not in use here.
            if row.number(1) == Some(3) || matches!(row.number(3), Some(3 | 7)) {
                continue;
            }
            let length = row.cells[2]
                .as_ref()
                .and_then(Value::as_oid)
                .and_then(|pointer| pointed_length(pointer, &prefixes, address));
            found.insert(address, (index, length));
        }
        for row in self
            .agent
            .table(
                [oids::IP_AD_ENT_IF_INDEX, oids::IP_AD_ENT_NET_MASK],
                MOST_OWN,
            )
            .await?
        {
            any = true;
            let address = text::octets(&row.index).and_then(|octets| text::ip(&octets));
            let (Some(address @ IpAddr::V4(_)), Some(index)) = (address, row.number(0)) else {
                continue;
            };
            let length = row.cells[1].as_ref().and_then(mask).and_then(length_of);
            let known = found.entry(address).or_insert((index, length));
            known.1 = known.1.or(length);
        }

        let mut addresses = Addresses::default();
        let mut elsewhere = 0;
        for (address, (index, length)) in found {
            if !says_where(address) {
                continue;
            }
            if self.interfaces.get(index).is_none() {
                elsewhere += 1;
                continue;
            }
            addresses
                .on
                .entry(index)
                .or_default()
                .insert(address, length);
        }
        if !any {
            // It has one, or it could not have been asked.
            self.missing("the agent does not say which IP addresses the device has".into());
        }
        if elsewhere > 0 {
            self.missing(format!(
                "{} on an interface the agent does not list",
                text::there_are(elsewhere, "IP address")
            ));
        }
        Ok(addresses)
    }
}

/// Whether an address says where on a network the device is, which one that
/// every device has does not.
fn says_where(address: IpAddr) -> bool {
    let everybodys = match address {
        IpAddr::V4(v4) => v4.is_link_local() || v4.is_broadcast(),
        IpAddr::V6(v6) => v6.is_unicast_link_local(),
    };
    !(everybodys || address.is_unspecified() || address.is_loopback() || address.is_multicast())
}

/// The length at the end of a pointer to a row of `ipAddressPrefixTable`.
/// An agent without that table points at nothing.
fn pointed_length(pointer: &Oid, prefixes: &Oid, address: IpAddr) -> Option<u8> {
    let longest = if address.is_ipv4() { 32 } else { 128 };
    pointer
        .suffix(prefixes)
        .and_then(|index| index.last().copied())
        .and_then(|length| u8::try_from(length).ok())
        .filter(|length| (1..=longest).contains(length))
}

/// A mask as agents give one: an `IpAddress`, or its four octets.
pub fn mask(value: &Value) -> Option<Ipv4Addr> {
    match value {
        Value::IpAddress(octets) => Some(Ipv4Addr::from(*octets)),
        _ => <[u8; 4]>::try_from(value.as_bytes()?)
            .ok()
            .map(Ipv4Addr::from),
    }
}

/// `255.255.255.0` as 24. `None` for a mask with a hole in it, and for one
/// that takes in every address there is, which is what an agent has that
/// does not know.
pub fn length_of(mask: Ipv4Addr) -> Option<u8> {
    let mask = u32::from(mask);
    (mask != 0 && mask.leading_ones() + mask.trailing_zeros() == 32)
        .then(|| u8::try_from(mask.leading_ones()).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_mask_is_a_length_only_when_it_has_no_hole() {
        for (given, expected) in [
            ("255.255.255.0", Some(24)),
            ("255.255.255.255", Some(32)),
            ("128.0.0.0", Some(1)),
            ("0.0.0.0", None),
            ("0.255.255.255", None),
            ("248.255.255.255", None),
        ] {
            assert_eq!(length_of(given.parse().unwrap()), expected, "{given}");
        }
        assert_eq!(
            mask(&Value::OctetString(vec![255, 255, 0, 0])),
            Some(Ipv4Addr::new(255, 255, 0, 0))
        );
        assert_eq!(mask(&Value::from("255.255.0.0")), None);
    }

    #[test]
    fn a_pointer_ends_in_the_length_of_the_prefix_and_may_point_nowhere() {
        let prefixes = session::oid(oids::IP_ADDRESS_PREFIX_ORIGIN);
        let length = |pointer: &str, address: &str| {
            pointed_length(
                &pointer.parse().unwrap(),
                &prefixes,
                address.parse().unwrap(),
            )
        };
        let to = |index: &str| format!("{prefixes}.{index}");
        assert_eq!(length(&to("3.1.4.10.0.0.0.24"), "10.0.0.1"), Some(24));
        let v6 = to("3.2.16.32.1.13.184.0.0.0.0.0.0.0.0.0.0.0.0.64");
        assert_eq!(length(&v6, "2001:db8::1"), Some(64));
        assert_eq!(length(&v6, "10.0.0.1"), None, "no IPv4 prefix is that long");
        assert_eq!(length("0.0", "10.0.0.1"), None);
        assert_eq!(length(&prefixes.to_string(), "10.0.0.1"), None);
        assert_eq!(length("1.3.6.1.4.1.9.24", "10.0.0.1"), None);
    }
}
