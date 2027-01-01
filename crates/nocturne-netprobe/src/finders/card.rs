//! The network cards a question leaves by, and the sockets for it.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};

use if_addrs::{IfAddr, IfOperStatus};
use ipnet::{IpNet, Ipv4Net};
use nocturne_identify::finder::Hear;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use tokio::net::UdpSocket;

use crate::local;

/// Room for the answers of a full segment while the caller is busy with the last one: sixty
/// cameras answer within a few milliseconds, and the usual 200 KB of a system hold forty.
const ROOM: usize = 1024 * 1024;

/// One address of one network card, and the network it is in.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Card {
    /// As the system calls it: `eth0`, `Ethernet 2`.
    pub name: String,
    pub address: IpAddr,
    /// How many bits of the address name the network.
    pub prefix: u8,
    /// Whether it is the end of a tunnel (a VPN) and not a card: whoever is behind it is in
    /// somebody else's network.
    pub tunnel: bool,
}

impl Card {
    /// The network this card is in.
    pub fn network(&self) -> IpNet {
        IpNet::new(self.address, self.prefix)
            .map(|network| network.trunc())
            .unwrap_or_else(|_| self.address.into())
    }

    pub(super) fn v4(&self) -> Option<Ipv4Addr> {
        match self.address {
            IpAddr::V4(address) => Some(address),
            IpAddr::V6(_) => None,
        }
    }
}

/// Every card a question to everybody can leave by: up, with an IPv4 address, and with a network
/// behind it. Loopback is none, and neither is a line with two ends. A VPN that has a network is
/// one that is marked, because some of them do carry a question to everybody into an office far
/// away: it is asked only when a person names it.
///
/// Windows starts a program for it that takes a moment: nothing for a task others wait for.
pub fn cards() -> Vec<Card> {
    let mut cards = plain_cards();
    let all = local::interfaces();
    // Where no card has an address of its own, that only means that nobody could ask for them.
    let is_known = all.iter().any(|one| one.mac.is_some());
    for card in &mut cards {
        let mac = all.iter().find(|one| one.name == card.name);
        card.tunnel = is_known && is_tunnel(&card.name, mac.and_then(|one| one.mac.as_deref()));
    }
    cards
}

/// Every network card has a MAC address, and what only looks like one to the system has none, or
/// one of those the makers of such programs give to theirs: OpenVPN, Cisco AnyConnect and Palo Alto
/// GlobalProtect.
fn is_tunnel(name: &str, mac: Option<&str>) -> bool {
    const MADE_UP: [&str; 3] = ["00:ff:", "00:05:9a:3c:", "02:50:41:"];
    let said_by_linux = cfg!(target_os = "linux")
        && !name.contains('/')
        && std::path::Path::new("/sys/class/net")
            .join(name)
            .join("tun_flags")
            .exists();
    said_by_linux || mac.is_none_or(|mac| MADE_UP.iter().any(|front| mac.starts_with(front)))
}

/// [`cards`], without asking which of them are tunnels.
pub(super) fn plain_cards() -> Vec<Card> {
    let mut cards: Vec<Card> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|found| {
            !found.is_loopback()
                && matches!(found.oper_status, IfOperStatus::Up | IfOperStatus::Unknown)
        })
        .filter_map(|found| match found.addr {
            // 31 and 32 bits: two ends of a line, or a tunnel.
            IfAddr::V4(v4) if v4.prefixlen < 31 => Some(Card {
                name: found.name,
                address: v4.ip.into(),
                prefix: v4.prefixlen,
                tunnel: false,
            }),
            _ => None,
        })
        .collect();
    cards.sort_by(|a, b| (&a.name, a.address).cmp(&(&b.name, b.address)));
    cards.dedup();
    cards
}

/// Of these cards the ones in a network somebody asked for. A computer with a card in the office
/// and one in a customer's network asks only where it was told to, and through a VPN only when its
/// own network was named and not a large one that happens to hold it.
pub fn cards_in(cards: &[Card], networks: &[IpNet]) -> Vec<Card> {
    cards
        .iter()
        .filter(|card| {
            let own = card.network();
            networks
                .iter()
                .any(|network| own.contains(network) || (!card.tunnel && network.contains(&own)))
        })
        .cloned()
        .collect()
}

/// A socket that asks through this card and no other: bound to its address, which also decides the
/// way of a broadcast, and named as the way of a multicast.
pub(super) fn to_everybody(card: Ipv4Addr) -> io::Result<UdpSocket> {
    let socket = plain()?;
    socket.set_broadcast(true)?;
    socket.set_multicast_if_v4(&card)?;
    // A question to everybody here is not for the next network, whatever a router would do with it.
    socket.set_multicast_ttl_v4(1)?;
    // Our own packet comes back to us: that is how a firewall that lets nothing in is found out.
    socket.set_multicast_loop_v4(true)?;
    bound(socket, SocketAddrV4::new(card, 0))
}

/// A socket that asks one address after the other, whichever card leads there.
pub(super) fn to_each(v6: bool) -> io::Result<UdpSocket> {
    if !v6 {
        return bound(plain()?, SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0));
    }
    let socket = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_only_v6(true)?;
    let _ = socket.set_recv_buffer_size(ROOM);
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0)).into())?;
    UdpSocket::from_std(socket.into())
}

/// A socket on the port where devices say things to everybody. Shared: the maker's own tool, and on
/// Windows the system itself, may sit on the same port, and both hear what goes to everybody.
///
/// The second value is `true` when the socket hears this card alone.
pub(super) fn listener(hear: &Hear, card: &Card, own: Ipv4Addr) -> io::Result<(UdpSocket, bool)> {
    let socket = plain()?;
    socket.set_reuse_address(true)?;
    // The BSDs and macOS share a port for multicast only when asked with this one as well.
    #[cfg(all(unix, not(target_os = "linux")))]
    socket.set_reuse_port(true)?;
    let (at, alone) = if cfg!(windows) {
        // Windows gives a socket bound to a card's address what goes to everybody there.
        (own, true)
    } else {
        // Elsewhere such a socket hears only what is for that address, so this one is bound to
        // none and tied to the card by its name, where the system allows that.
        (Ipv4Addr::UNSPECIFIED, tied(&socket, card))
    };
    if let Some(IpAddr::V4(group)) = hear.join {
        socket.join_multicast_v4(&group, &own)?;
    }
    Ok((bound(socket, SocketAddrV4::new(at, hear.udp))?, alone))
}

#[cfg(target_os = "linux")]
fn tied(socket: &Socket, card: &Card) -> bool {
    !card.name.is_empty() && socket.bind_device(Some(card.name.as_bytes())).is_ok()
}

#[cfg(not(target_os = "linux"))]
fn tied(_: &Socket, _: &Card) -> bool {
    false
}

fn plain() -> io::Result<Socket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Less room is slower to lose an answer in, not wrong.
    let _ = socket.set_recv_buffer_size(ROOM);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

fn bound(socket: Socket, at: SocketAddrV4) -> io::Result<UdpSocket> {
    socket.bind(&SockAddr::from(at))?;
    UdpSocket::from_std(socket.into())
}

/// The card whose network this address is in, the smallest such network first.
pub(super) fn card_of(cards: &[Card], address: IpAddr) -> Option<&Card> {
    cards
        .iter()
        .filter(|card| card.network().contains(&address))
        .max_by_key(|card| card.prefix)
}

/// The card the system itself would take to this address. Connecting a UDP socket looks the way up
/// and sends nothing.
pub(super) fn towards(cards: &[Card], address: IpAddr) -> Card {
    let any: SocketAddr = match address {
        IpAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        IpAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let own = std::net::UdpSocket::bind(any)
        .and_then(|socket| {
            socket.connect((address, 9))?;
            socket.local_addr()
        })
        .map_or(any.ip(), |own| own.ip());
    cards
        .iter()
        .find(|card| card.address == own)
        .cloned()
        .unwrap_or(Card {
            name: String::new(),
            address: own,
            prefix: if own.is_ipv6() { 128 } else { 32 },
            tunnel: false,
        })
}

/// Every network this computer is in.
pub(crate) fn own_networks() -> Vec<IpNet> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|found| match found.addr {
            IfAddr::V4(v4) => Ipv4Net::new(v4.ip, v4.prefixlen).ok().map(IpNet::V4),
            IfAddr::V6(v6) => ipnet::Ipv6Net::new(v6.ip, v6.prefixlen).ok().map(IpNet::V6),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, address: &str, prefix: u8) -> Card {
        Card {
            name: name.into(),
            address: address.parse().unwrap(),
            prefix,
            tunnel: name == "vpn",
        }
    }

    #[test]
    fn a_card_in_a_network_nobody_named_stays_silent() {
        let all = [
            card("office", "10.1.4.20", 24),
            card("cameras", "10.20.4.9", 22),
            card("vpn", "172.20.0.5", 16),
        ];
        let named = |text: &str| {
            cards_in(&all, &[text.parse().unwrap()])
                .into_iter()
                .map(|card| card.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(named("10.20.4.0/24"), ["cameras"], "a part of its network");
        assert_eq!(named("10.0.0.0/8"), ["office", "cameras"], "a wider one");
        assert_eq!(named("172.16.0.0/12"), [""; 0], "nobody meant the VPN");
        assert_eq!(named("172.20.0.0/16"), ["vpn"], "now somebody does");
        assert_eq!(named("192.168.0.0/16"), [""; 0]);
        assert!(
            cards_in(&all, &[]).is_empty(),
            "nothing named, nothing asked"
        );
    }

    #[test]
    fn what_has_no_mac_address_of_a_card_is_a_tunnel() {
        assert!(!is_tunnel("no such", Some("a4:83:e7:12:34:56")));
        // WireGuard, and the cards OpenVPN and AnyConnect make up on Windows.
        assert!(is_tunnel("no such", None));
        assert!(is_tunnel("no such", Some("00:ff:3c:11:22:33")));
        assert!(is_tunnel("no such", Some("00:05:9a:3c:7a:00")));
        assert!(
            !is_tunnel("no such", Some("00:05:9a:11:22:33")),
            "Cisco's hardware"
        );
    }

    #[test]
    fn an_address_belongs_to_the_smallest_network_that_holds_it() {
        let all = [card("wide", "10.0.0.1", 8), card("near", "10.20.4.9", 24)];
        let of = |text: &str| card_of(&all, text.parse().unwrap()).map(|c| c.name.as_str());
        assert_eq!(of("10.20.4.31"), Some("near"));
        assert_eq!(of("10.21.0.1"), Some("wide"));
        assert_eq!(of("192.168.1.108"), None);
    }

    #[test]
    fn the_cards_of_this_computer_are_neither_loopback_nor_lines() {
        for card in cards() {
            assert!(!card.address.is_loopback(), "{card:?}");
            assert!(card.prefix < 31, "{card:?}");
            assert!(card.network().contains(&card.address));
        }
    }
}
