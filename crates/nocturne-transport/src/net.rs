//! TCP connection establishment shared by the SSH and Telnet clients.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::time::Instant;

use crate::error::TransportError;

/// Idle time before the OS starts probing a silent peer, and the probe period.
const KEEPALIVE_IDLE: Duration = Duration::from_secs(60);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
/// No single address gets less than this, however many there are to try.
const MIN_ATTEMPT: Duration = Duration::from_secs(1);

/// `host:port`, with IPv6 literals bracketed.
pub(crate) fn host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Both ends of a TCP connection Nocturne opened, for
/// [`ConnectionInfo::local_addr`](crate::ConnectionInfo::local_addr) and
/// [`ConnectionInfo::peer_addr`](crate::ConnectionInfo::peer_addr).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SocketEnds {
    pub local: Option<String>,
    pub peer: Option<String>,
}

impl SocketEnds {
    /// An end the operating system will not name stays `None`: whatever
    /// stood in for it would be taken for the address a device sees the
    /// session come from.
    pub(crate) fn of(stream: &TcpStream) -> Self {
        Self {
            local: stream.local_addr().ok().map(on_the_wire),
            peer: stream.peer_addr().ok().map(on_the_wire),
        }
    }
}

/// `ip:port` as the address travels in packets, bracketed for IPv6 like
/// [`host_port`]. The zone of a link-local IPv6 address is left out: it
/// numbers an interface of this host, the device never sees it, and a
/// reader comparing addresses would trip over it. An IPv4 address that an
/// IPv6 socket carries (`::ffff:192.0.2.1`) is written as the IPv4 address
/// it is on the wire.
pub(crate) fn on_the_wire(address: SocketAddr) -> String {
    SocketAddr::new(address.ip().to_canonical(), address.port()).to_string()
}

/// Resolves `host` and connects to the first address that answers, within
/// `timeout` overall.
pub(crate) async fn connect(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<TcpStream, TransportError> {
    let deadline = Instant::now() + timeout;
    let addresses = resolve(host, port, deadline).await?;

    let mut failure: Option<TransportError> = None;
    for (index, address) in addresses.iter().enumerate() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        // Split what is left between the addresses still to try, so that one
        // black-holed address cannot eat the whole budget.
        let share = (remaining / (addresses.len() - index) as u32).max(MIN_ATTEMPT);
        let error =
            match tokio::time::timeout(share.min(remaining), TcpStream::connect(address)).await {
                Ok(Ok(stream)) => {
                    tune(&stream);
                    return Ok(stream);
                }
                Ok(Err(error)) => TransportError::from_connect(error),
                Err(_) => TransportError::ConnectTimeout,
            };
        tracing::debug!(%address, %error, "connection attempt failed");
        if failure
            .as_ref()
            .is_none_or(|kept| rank(&error) >= rank(kept))
        {
            failure = Some(error);
        }
    }
    Err(failure.unwrap_or(TransportError::ConnectTimeout))
}

async fn resolve(
    host: &str,
    port: u16,
    deadline: Instant,
) -> Result<Vec<SocketAddr>, TransportError> {
    let host = host.trim();
    if host.is_empty() {
        return Err(TransportError::Resolve("no host given".to_owned()));
    }
    // `lookup_host` wants bare IPv6 literals.
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let lookup = tokio::net::lookup_host((bare, port));
    let addresses: Vec<SocketAddr> = match tokio::time::timeout_at(deadline, lookup).await {
        Ok(Ok(addresses)) => addresses.collect(),
        Ok(Err(error)) => return Err(TransportError::Resolve(format!("{host}: {error}"))),
        Err(_) => {
            return Err(TransportError::Resolve(format!(
                "{host}: name lookup timed out"
            )));
        }
    };
    if addresses.is_empty() {
        return Err(TransportError::Resolve(format!("{host}: no address found")));
    }
    Ok(addresses)
}

/// When several addresses fail differently, report the most telling failure.
fn rank(error: &TransportError) -> u8 {
    match error {
        TransportError::Refused => 3,
        TransportError::ConnectTimeout => 2,
        TransportError::Unreachable(_) => 1,
        _ => 0,
    }
}

/// Interactive traffic: no Nagle delay, and let the OS notice dead peers.
fn tune(stream: &TcpStream) {
    if let Err(error) = stream.set_nodelay(true) {
        tracing::debug!(%error, "cannot disable Nagle's algorithm");
    }
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(KEEPALIVE_IDLE)
        .with_interval(KEEPALIVE_INTERVAL);
    if let Err(error) = socket2::SockRef::from(stream).set_tcp_keepalive(&keepalive) {
        tracing::debug!(%error, "cannot enable TCP keep-alive");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_port_brackets_ipv6() {
        assert_eq!(host_port("10.0.0.1", 22), "10.0.0.1:22");
        assert_eq!(host_port("router.lab", 2222), "router.lab:2222");
        assert_eq!(host_port("fe80::1", 22), "[fe80::1]:22");
        assert_eq!(host_port("[::1]", 22), "[::1]:22");
    }

    #[test]
    fn an_address_is_written_as_it_travels() {
        use std::net::SocketAddrV6;

        let v4: SocketAddr = "192.0.2.10:51234".parse().unwrap();
        assert_eq!(on_the_wire(v4), "192.0.2.10:51234");

        // Bracketed exactly as `peer` writes an IPv6 literal.
        let v6 = SocketAddr::V6(SocketAddrV6::new(
            "2001:db8::10".parse().unwrap(),
            51234,
            0,
            0,
        ));
        assert_eq!(on_the_wire(v6), "[2001:db8::10]:51234");
        assert_eq!(on_the_wire(v6), host_port("2001:db8::10", 51234));
        // A reader gets the address back with `SocketAddr`'s own parser.
        for written in [v4, v6] {
            assert_eq!(on_the_wire(written).parse::<SocketAddr>().unwrap(), written);
        }

        // The zone (interface 3 of this host) and the flow label are not
        // part of the address the device sees.
        let link_local = SocketAddr::V6(SocketAddrV6::new(
            "fe80::1:2".parse().unwrap(),
            22,
            0x12345,
            3,
        ));
        assert_eq!(link_local.to_string(), "[fe80::1:2%3]:22");
        assert_eq!(on_the_wire(link_local), "[fe80::1:2]:22");

        // An IPv4 address carried by an IPv6 socket is IPv4 on the wire.
        let mapped = SocketAddr::V6(SocketAddrV6::new(
            "::ffff:192.0.2.1".parse().unwrap(),
            22,
            0,
            0,
        ));
        assert_eq!(on_the_wire(mapped), "192.0.2.1:22");
    }

    #[tokio::test]
    async fn both_ends_of_a_socket_are_the_ones_its_far_end_sees_reversed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stream = connect("127.0.0.1", port, Duration::from_secs(5))
            .await
            .unwrap();
        let (accepted, client) = listener.accept().await.unwrap();
        let ends = SocketEnds::of(&stream);
        assert_eq!(ends.local, Some(client.to_string()));
        assert_eq!(ends.peer, Some(accepted.local_addr().unwrap().to_string()));
    }

    /// Linux, where what a reset socket answers is known: it no longer has
    /// a peer to name.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn an_end_the_operating_system_will_not_name_is_not_known() {
        use tokio::io::AsyncReadExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut stream = connect("127.0.0.1", port, Duration::from_secs(5))
            .await
            .unwrap();
        let (accepted, _) = listener.accept().await.unwrap();
        // A zero linger turns the close into a reset.
        socket2::SockRef::from(&accepted)
            .set_linger(Some(Duration::ZERO))
            .unwrap();
        drop(accepted);
        let mut byte = [0u8; 1];
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut byte))
            .await
            .expect("the reset should arrive");
        assert!(read.is_err(), "{read:?}");
        assert!(stream.peer_addr().is_err());

        assert_eq!(SocketEnds::of(&stream).peer, None);
    }

    #[tokio::test]
    async fn connects_to_a_listener() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let stream = connect("127.0.0.1", port, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(stream.nodelay().unwrap());
    }

    #[tokio::test]
    async fn ipv6_literals_work_bare_and_bracketed() {
        let Ok(listener) = tokio::net::TcpListener::bind("[::1]:0").await else {
            return; // no IPv6 on this machine
        };
        let port = listener.local_addr().unwrap().port();
        for host in ["::1", "[::1]"] {
            let stream = connect(host, port, Duration::from_secs(5)).await.unwrap();
            assert!(stream.peer_addr().unwrap().is_ipv6(), "{host}");
        }
    }

    #[tokio::test]
    async fn refused_is_reported_as_refused() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let error = connect("127.0.0.1", port, Duration::from_secs(5))
            .await
            .unwrap_err();
        // Windows drops a connection to a port with nothing on it rather
        // than answering, so it times out where Linux is refused. The
        // mapping from the operating system's error to this code is
        // asserted exactly, on a constructed error, in `error.rs`.
        assert!(matches!(error.code(), "refused" | "timeout"), "{error:?}");
    }

    #[tokio::test]
    async fn bad_names_are_resolve_errors() {
        let error = connect("", 22, Duration::from_secs(1)).await.unwrap_err();
        assert_eq!(error.code(), "resolve");
        let error = connect("no-such-host.invalid", 22, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "resolve");
    }
}
