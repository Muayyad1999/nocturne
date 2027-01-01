//! Whether an echo can leave this machine at all.
//!
//! Connecting a UDP socket sends nothing: the system looks up the way to the address and says
//! whether there is one. That is asked before an echo with a chosen source, and after one that a
//! way of sending only calls "not sent", so that the reason has the same words in all of them.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

use super::Echo;
use crate::ProbeError;

/// Any port does; nothing is sent to it.
const PORT: u16 = 9;

/// `Err` says why this machine cannot send from `source` (`None`: whichever address the system
/// takes) to `target`.
pub(crate) fn way_out(target: IpAddr, source: Option<IpAddr>) -> Result<(), ProbeError> {
    let any = match target {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let socket =
        UdpSocket::bind(SocketAddr::new(source.unwrap_or(any), 0)).map_err(
            |error| match source {
                Some(source) => not_ours(error, source),
                None => ProbeError::Io(error),
            },
        )?;
    match socket.connect(SocketAddr::new(target, PORT)) {
        Ok(()) => Ok(()),
        // An address of this machine that does not lead there: loopback to the outside, or the
        // other way round. Linux calls that an invalid argument.
        Err(error)
            if source.is_some()
                && matches!(
                    error.kind(),
                    io::ErrorKind::AddrNotAvailable | io::ErrorKind::InvalidInput
                ) =>
        {
            Err(ProbeError::invalid(format!(
                "no echo can be sent to {target} from {}",
                source.unwrap_or(any)
            )))
        }
        Err(error) => Err(ProbeError::from_network_io(error)),
    }
}

/// Why nothing can be sent from `source`, as binding a socket to it said.
pub(crate) fn not_ours(error: io::Error, source: IpAddr) -> ProbeError {
    match error.kind() {
        io::ErrorKind::AddrNotAvailable => ProbeError::invalid(format!(
            "{source} is not an address of this machine, so no echo can be sent from it"
        )),
        io::ErrorKind::InvalidInput => ProbeError::invalid(format!(
            "no echo can be sent from {source} ({error}); link-local IPv6 addresses need an \
             interface scope, which a bare address cannot carry"
        )),
        _ => ProbeError::Io(error),
    }
}

/// Why this machine cannot send an echo between these addresses, when the way that was asked
/// calls them wrong without saying what is.
pub(crate) fn not_sendable(echo: &Echo) -> ProbeError {
    match way_out(echo.target, echo.source) {
        Err(error) => error,
        Ok(()) => ProbeError::invalid(match echo.source {
            Some(source) => format!("no echo can be sent to {} from {source}", echo.target),
            None => format!("no echo can be sent to {}", echo.target),
        }),
    }
}

/// Whether `address` is one of this machine's.
pub(crate) fn is_ours(address: IpAddr) -> bool {
    UdpSocket::bind(SocketAddr::new(address, 0)).is_ok()
}

/// Why this machine did not send an echo, when the way that was asked says no more than that it
/// did not (`said`): there is no route, or there is one and the system refused all the same.
pub(crate) fn not_sent(echo: &Echo, said: &str) -> ProbeError {
    match way_out(echo.target, echo.source) {
        Err(error) => error,
        Ok(()) => {
            ProbeError::from_network_io(io::Error::new(io::ErrorKind::PermissionDenied, said))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_that_does_not_lead_to_the_target_is_named() {
        let (source, target): (IpAddr, IpAddr) = (
            "127.0.0.1".parse().unwrap(),
            "198.51.100.9".parse().unwrap(),
        );
        match way_out(target, Some(source)).unwrap_err() {
            // So says Windows, and a machine without any network.
            ProbeError::Unreachable(_) => {}
            error => assert_eq!(
                error.to_string(),
                "invalid input: no echo can be sent to 198.51.100.9 from 127.0.0.1"
            ),
        }
    }

    #[test]
    fn a_machine_that_knows_no_way_is_not_told_of_its_firewall() {
        let echo = |target: &str| Echo {
            target: target.parse().unwrap(),
            timeout: std::time::Duration::from_secs(1),
            payload: 56,
            ttl: None,
            source: Some("127.0.0.1".parse().unwrap()),
        };
        // From loopback nothing leads to another machine, on any system.
        let no_way = not_sent(&echo("198.51.100.9"), "general failure");
        assert!(!matches!(no_way, ProbeError::Permission(_)), "{no_way:?}");
        let refused = not_sent(&echo("127.0.0.1"), "general failure");
        assert!(matches!(refused, ProbeError::Permission(_)), "{refused:?}");
    }

    #[test]
    fn the_addresses_of_this_machine_are_known_as_its_own() {
        assert!(is_ours("127.0.0.1".parse().unwrap()));
        assert!(!is_ours("192.0.2.77".parse().unwrap()));
    }
}
