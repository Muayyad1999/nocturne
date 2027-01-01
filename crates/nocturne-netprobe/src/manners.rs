//! What a search and a first look never do, and how much they ask at most.
//!
//! A network full of cameras, printers and door controllers is somebody's place of work. The
//! numbers here are what a small device bears while it goes on doing its job; the refusals are
//! the ones no switch takes back.

use std::net::{IpAddr, Ipv4Addr};
use std::ops::RangeInclusive;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;

use ipnet::IpNet;
use tokio::time::Instant;

/// The ports of printers that print whatever arrives. A connection alone makes some of them feed a
/// page, so they are not even opened.
pub const PRINTS_WHAT_ARRIVES: RangeInclusive<u16> = 9100..=9107;

/// The most questions one search sends in a second when it asks address after address. A switch of
/// the cheapest sort forwards that without noticing, and 254 addresses take half a second.
pub const QUESTIONS_A_SECOND: u32 = 500;
/// The most answers of one search that are taken in a second. Above it somebody is making them up:
/// a thousand cameras that answer three times need two seconds.
pub const ANSWERS_A_SECOND: u32 = 2_000;
/// The most answers one search takes from one address. Ten new cameras share their factory address,
/// sixty have been seen on one table; five hundred are a flood.
pub const ANSWERS_OF_ONE: u32 = 500;

/// A first look at one device: connections open at the same time.
pub const AT_ONCE: usize = 2;
/// Connections a first look makes in all. Small web servers have as many places as that.
pub const CONNECTIONS: u32 = 15;
/// Ports a first look knocks at, however many it was given. A closed port costs the device one
/// packet, so it does not count as a connection, but it is not for nothing either.
pub const KNOCKS: u32 = 32;
/// How long a first look takes at most, in milliseconds.
pub const LOOK_MS: u64 = 30_000;
/// Connections a second to everything behind one port of a switch: a radio link or a small switch
/// with cameras behind it has hardly more to give.
pub const BEHIND_ONE_PORT: u32 = 16;
/// How many silences or refusals of one family make it pointless to go on asking that way.
pub const FAMILY_GIVES_UP: u32 = 2;
/// A device whose connections take this many times as long as the first one is being hurt.
pub const SLOWER: u32 = 4;
/// And only above this: 3 ms after 0.5 ms is no sign of anything.
pub const SLOW_MS: u64 = 1_000;

/// Milliseconds to connect. Windows takes two seconds to say that a port is closed, and with less
/// than that nobody there could tell a closed one from a silent one.
pub const CONNECT_MS: u64 = 3_000;
/// Milliseconds for one answer, from the question to its last byte.
pub const ANSWER_MS: u64 = 5_000;
/// Bytes read from one device, a whole first look together.
pub const BYTES: usize = 256 * 1024;

/// What Nocturne calls itself wherever a question has a place for a name, so that whoever reads
/// the log of a device knows who asked.
pub const NAME: &str = concat!("Nocturne/", env!("CARGO_PKG_VERSION"));

/// Why an address is not asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotAsked {
    #[error("it is on the list of addresses that are never asked")]
    Never,
    #[error("it is a public address, and those are never asked")]
    Public,
    #[error("it is not the address of one device")]
    NoDevice,
}

/// Whether a question may go to this address at all. `own` are the networks this computer is in: a
/// public address in one of them belongs to the house, and an IPv6 address mostly is one.
pub fn may_be_asked(address: IpAddr, never: &[IpNet], own: &[IpNet]) -> Result<(), NotAsked> {
    if never.iter().any(|network| network.contains(&address)) {
        return Err(NotAsked::Never);
    }
    let no_device = match address {
        IpAddr::V4(v4) => v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast(),
        IpAddr::V6(v6) => v6.is_unspecified() || v6.is_multicast(),
    };
    if no_device {
        return Err(NotAsked::NoDevice);
    }
    if is_public(address) && !own.iter().any(|network| network.contains(&address)) {
        return Err(NotAsked::Public);
    }
    Ok(())
}

/// The addresses that may be asked, in their order, and each of the others with its reason. Whoever
/// starts a search passes its list of addresses never to ask through here; nothing below this
/// crate knows that list.
pub fn askable(
    addresses: impl IntoIterator<Item = IpAddr>,
    never: &[IpNet],
    own: &[IpNet],
) -> (Vec<IpAddr>, Vec<(IpAddr, NotAsked)>) {
    let mut asked = Vec::new();
    let mut left = Vec::new();
    for address in addresses {
        match may_be_asked(address, never, own) {
            Ok(()) => asked.push(address),
            Err(why) => left.push((address, why)),
        }
    }
    (asked, left)
}

/// Whether the address belongs to the public internet. Documentation and laboratory ranges do not.
pub fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_public_v4(v4),
            // 2000::/3 is the public range; 2001:db8::/32 in it is for documentation.
            None => {
                let first = v6.segments();
                first[0] & 0xe000 == 0x2000 && !(first[0] == 0x2001 && first[1] == 0x0db8)
            }
        },
    }
}

fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, ..] = address.octets();
    !(address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_unspecified()
        || address.is_multicast()
        || address.is_broadcast()
        || address.is_documentation()
        // Behind a provider's own translation (RFC 6598), and for measuring (RFC 2544).
        || a == 100 && (64..128).contains(&b)
        || a == 198 && (b == 18 || b == 19))
}

/// Lets a number of things happen a second and makes the rest wait for their turn, evenly and in
/// the order they came. Shared by everything that goes the same way, such as all first looks
/// behind one port of a switch.
#[derive(Debug)]
pub struct Pace {
    gap: Duration,
    next: Mutex<Option<Instant>>,
}

impl Pace {
    pub fn new(a_second: u32) -> Pace {
        Pace {
            gap: Duration::from_secs(1) / a_second.max(1),
            next: Mutex::new(None),
        }
    }

    /// Waits for the next free moment.
    pub async fn turn(&self) {
        let at = {
            let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
            let now = Instant::now();
            let at = next.map_or(now, |next| next.max(now));
            *next = Some(at + self.gap);
            at
        };
        tokio::time::sleep_until(at).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_public_address_is_asked_only_when_it_is_in_a_network_of_our_own() {
        for public in ["8.8.8.8", "100.128.0.1", "172.32.0.1", "2a00:1450::1"] {
            assert!(is_public(address(public)), "{public}");
            assert_eq!(
                may_be_asked(address(public), &[], &[]),
                Err(NotAsked::Public),
                "{public}"
            );
        }
        for house in [
            "10.1.2.3",
            "172.31.0.1",
            "192.168.1.108",
            "169.254.7.7",
            "100.64.0.1",
            "192.0.2.31",
            "127.0.0.1",
            "fe80::1",
            "fd00::1",
            "2001:db8::1",
        ] {
            assert_eq!(may_be_asked(address(house), &[], &[]), Ok(()), "{house}");
        }
        let own = ["203.0.114.0/24".parse().unwrap()];
        assert_eq!(may_be_asked(address("203.0.114.9"), &[], &own), Ok(()));
        for nobody in ["0.0.0.0", "239.255.255.250", "255.255.255.255", "ff02::c"] {
            assert_eq!(
                may_be_asked(address(nobody), &[], &[]),
                Err(NotAsked::NoDevice),
                "{nobody}"
            );
        }
    }

    #[test]
    fn what_is_never_asked_is_left_out_with_its_reason_wherever_it_lies() {
        let never = [
            "10.9.0.0/24".parse().unwrap(),
            "10.1.1.7/32".parse().unwrap(),
        ];
        let list = ["10.1.1.6", "10.1.1.7", "10.9.0.200", "9.9.9.9"].map(address);
        let (asked, left) = askable(list, &never, &[]);
        assert_eq!(asked, [address("10.1.1.6")]);
        assert_eq!(
            left,
            [
                (address("10.1.1.7"), NotAsked::Never),
                (address("10.9.0.200"), NotAsked::Never),
                (address("9.9.9.9"), NotAsked::Public),
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_pace_spreads_what_wants_to_happen_at_once() {
        let pace = Pace::new(BEHIND_ONE_PORT);
        let started = Instant::now();
        for _ in 0..33 {
            pace.turn().await;
        }
        assert_eq!(
            started.elapsed().as_millis() / 100,
            20,
            "32 gaps of 62.5 ms"
        );
        tokio::time::sleep(Duration::from_secs(60)).await;
        let later = Instant::now();
        pace.turn().await;
        pace.turn().await;
        assert!(
            later.elapsed() >= Duration::from_millis(60),
            "a quiet minute saves nothing up"
        );
    }
}
