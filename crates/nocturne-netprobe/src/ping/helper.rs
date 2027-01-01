//! Echo by the call Windows has for it, `IcmpSendEcho2Ex` / `Icmp6SendEcho2` ("the ICMP
//! helper"), which asks for no rights: what `ping.exe` itself is built on, without the process.
//!
//! One thread, started with the first echo and shared by all of them, hands the requests over and
//! is told of the answers, so hundreds can wait at the same time. An echo whose future is dropped
//! is told to nobody; a task that gave up waiting and lives on may be woken once more, for
//! nothing. What stays until the time it was given is over (see
//! [`answer::system_wait`]) is inside Windows, which has no way to take one request back: a
//! handle and the buffer for its reply.
//!
//! Everywhere else this way does not exist, and says so.

use super::{Echo, EchoError, PingReply};

#[cfg(windows)]
pub(super) use call::{echo, opens};

/// Whether this process can be given a handle for echoes of at least one family.
#[cfg(not(windows))]
pub(super) fn opens() -> bool {
    false
}

#[cfg(not(windows))]
pub(super) async fn echo(_echo: &Echo) -> Result<PingReply, EchoError> {
    Err(EchoError::Denied)
}

#[cfg(windows)]
mod call {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
    use std::sync::LazyLock;
    use std::time::Instant;

    use winping::{AsyncPinger, Buffer, CreateError, Error, IpPair};

    use super::{Echo, EchoError, PingReply};
    use crate::ProbeError;
    use crate::ping::answer::{self, Answer};
    use crate::ping::icmp::{self, Family};
    use crate::util;

    pub(in crate::ping) fn opens() -> bool {
        // With one family it is still the better way; an echo of the other goes to the program.
        !matches!(winping::Pinger::new(), Err(CreateError::None))
    }

    pub(in crate::ping) async fn echo(echo: &Echo) -> Result<PingReply, EchoError> {
        let family = Family::of(echo.target);
        let mut pinger = AsyncPinger::new();
        pinger.set_ttl(echo.ttl.unwrap_or_else(|| system_ttl(family)));
        pinger.set_timeout(answer::system_wait(echo.timeout));
        let request = Buffer::with_data(icmp::echo_payload(util::random_u64(), echo.payload));

        let sent_at = Instant::now();
        let waiting = match (echo.source, echo.target) {
            (Some(IpAddr::V4(src)), IpAddr::V4(dst)) => {
                pinger.send_from(IpPair::V4 { src, dst }, request)
            }
            (Some(IpAddr::V6(src)), IpAddr::V6(dst)) => {
                pinger.send_from(IpPair::V6 { src, dst }, request)
            }
            (_, target) => pinger.send(target, request),
        };
        let Ok(done) = tokio::time::timeout(echo.timeout, waiting).await else {
            return Err(ProbeError::Timeout.into());
        };
        let measured = sent_at.elapsed();

        let mut buffer = done.buffer;
        // Only the reply is of interest in what the buffer shows of itself.
        buffer.request_data = Vec::new();
        let answer = answer::head_of(&buffer).and_then(|head| Answer::read(family, &head));
        match done.result {
            Ok(counted_ms) => Ok(PingReply {
                rtt_ms: answer::round_trip(measured, counted_ms),
                ttl: answer
                    .filter(|answer| answer.is_reply_from(buffer.responding_ip()))
                    .and_then(|answer| answer.ttl),
                bytes: icmp::ECHO_HEADER + buffer.reply_data().len(),
            }),
            Err(error) => {
                let status = status_of(error);
                let by = answer
                    .filter(|answer| answer.status == status)
                    .and_then(|answer| answer.from)
                    .or(buffer.responding_ip().filter(|by| !by.is_unspecified()));
                Err(answer::failure(status, by, echo))
            }
        }
    }

    /// The number Windows gave; the crate has names for the usual ones.
    fn status_of(error: Error) -> u32 {
        match error {
            Error::Timeout => answer::TIMED_OUT,
            Error::NetUnreachable => answer::NET_UNREACHABLE,
            Error::HostUnreachable => answer::HOST_UNREACHABLE,
            Error::ProtocolUnreachable => answer::PROTOCOL_UNREACHABLE,
            Error::TtlExpired => answer::TTL_EXPIRED,
            Error::ReassemblyExpired => answer::REASSEMBLY_EXPIRED,
            Error::NeedsFragmented => answer::TOO_BIG,
            Error::Other(status) => status,
        }
    }

    /// The time to live this system gives its own packets, which is what the other ways send
    /// with; the call has to be told one.
    fn system_ttl(family: Family) -> u8 {
        /// What Windows is delivered with.
        const DELIVERED: u8 = 128;
        static V4: LazyLock<u8> = LazyLock::new(|| {
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
                .and_then(|socket| socket.ttl())
                .ok()
                .and_then(|ttl| u8::try_from(ttl).ok())
                .filter(|ttl| *ttl != 0)
                .unwrap_or(DELIVERED)
        });
        static V6: LazyLock<u8> = LazyLock::new(|| {
            UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))
                .and_then(|socket| socket2::SockRef::from(&socket).unicast_hops_v6())
                .ok()
                .and_then(|hops| u8::try_from(hops).ok())
                .filter(|hops| *hops != 0)
                .unwrap_or(DELIVERED)
        });
        match family {
            Family::V4 => *V4,
            Family::V6 => *V6,
        }
    }
}
