//! What Windows answers when it is asked for an echo, in the words of every other way.
//!
//! Nothing in here calls Windows. The numbers and the bytes are read here and tested on every
//! system, so that `helper.rs` is left with the call itself; the words for the numbers are also
//! those for what `ping.exe` prints, which asks the same call.

use std::fmt::{self, Write};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use super::icmp::{self, Family};
use super::{Echo, EchoError, reported_by, route};
use crate::ProbeError;

// `IP_STATUS` of the Windows SDK (ipexport.h).
const REPLY: u32 = 0;
const BUFFER_TOO_SMALL: u32 = 11_001;
pub(crate) const NET_UNREACHABLE: u32 = 11_002;
pub(crate) const HOST_UNREACHABLE: u32 = 11_003;
pub(crate) const PROTOCOL_UNREACHABLE: u32 = 11_004;
pub(crate) const PORT_UNREACHABLE: u32 = 11_005;
const NO_RESOURCES: u32 = 11_006;
const BAD_OPTION: u32 = 11_007;
const HARDWARE_ERROR: u32 = 11_008;
pub(crate) const TOO_BIG: u32 = 11_009;
pub(crate) const TIMED_OUT: u32 = 11_010;
const BAD_REQUEST: u32 = 11_011;
pub(crate) const BAD_ROUTE: u32 = 11_012;
pub(crate) const TTL_EXPIRED: u32 = 11_013;
pub(crate) const REASSEMBLY_EXPIRED: u32 = 11_014;
pub(crate) const PARAMETER_PROBLEM: u32 = 11_015;
const SOURCE_QUENCH: u32 = 11_016;
const OPTION_TOO_BIG: u32 = 11_017;
const BAD_DESTINATION: u32 = 11_018;
const NEGOTIATING_IPSEC: u32 = 11_032;
const UNREACHABLE_V6: u32 = 11_040;
const TIME_EXCEEDED_V6: u32 = 11_041;
const BAD_HEADER_V6: u32 = 11_042;
const UNRECOGNIZED_NEXT_HEADER: u32 = 11_043;
const ICMP_ERROR_V6: u32 = 11_044;
const SCOPE_MISMATCH: u32 = 11_045;
const GENERAL_FAILURE: u32 = 11_050;

/// All that Windows says about an echo it did not send.
pub(crate) const GENERAL_FAILURE_WORDS: &str = "general failure";

// Errors of Windows itself, for an echo that did not leave.
const ACCESS_DENIED: u32 = 5;
const INVALID_HANDLE: u32 = 6;
const INVALID_PARAMETER: u32 = 87;
const INVALID_NET_NAME: u32 = 1214;
const PORT_UNREACHABLE_ERROR: u32 = 1234;

/// How much longer than the caller waits Windows is told to, so that our clock decides and its
/// does not come first. Windows counts the time in ticks of half a second: it rounds down to
/// whole ones, and the first of them is the one that is running already. Told to wait for 999 ms
/// it was seen to give up after 9, told 1499 after 507. That is never two ticks early; the rest
/// is for a tick that is not exact.
const MARGIN: Duration = Duration::from_millis(1100);

/// The waiting time Windows is given for an echo that waits for `timeout`, in milliseconds.
pub(crate) fn system_wait(timeout: Duration) -> u32 {
    // The largest number means "for ever".
    u32::try_from(timeout.saturating_add(MARGIN).as_millis())
        .unwrap_or(u32::MAX)
        .min(u32::MAX - 1)
}

/// The round trip in milliseconds: what was measured here, but not more than Windows counted.
///
/// Windows counts whole milliseconds and cuts the rest off. Measured here the time is as fine as
/// a socket's, but it includes the way from the thread that is told of the reply to the task
/// that waits for it, which on a busy machine takes longer than a round trip on a local network.
pub(crate) fn round_trip(measured: Duration, counted_ms: u32) -> f64 {
    crate::util::millis(measured.min(Duration::from_millis(u64::from(counted_ms) + 1)))
}

/// The start of a reply buffer: all of the structure in front of the data.
pub(crate) const HEAD: usize = 40;

/// The first bytes of the reply that `buffer` shows of itself.
///
/// The crate that wraps the call hands out neither the time to live of a reply nor, for IPv6,
/// who reported a failure; its `Debug` shows the bytes both are in. The version is pinned for
/// that (see the workspace's Cargo.toml), and a text in any other form gives `None`: unknown,
/// not guessed.
pub(crate) fn head_of(buffer: &impl fmt::Debug) -> Option<[u8; HEAD]> {
    const REPLY_DATA: &str = "reply_data: [";
    let mut shown = Start(String::with_capacity(Start::ENOUGH + 16));
    // An error only means that enough has been written.
    let _ = write!(shown, "{buffer:?}");
    let (_, bytes) = shown.0.split_once(REPLY_DATA)?;
    // The last number may have been cut off.
    let (whole, _) = bytes.rsplit_once(',')?;
    let mut head = [0; HEAD];
    let mut numbers = whole
        .split(|c: char| !c.is_ascii_digit())
        .filter(|number| !number.is_empty());
    for byte in &mut head {
        *byte = numbers.next()?.parse().ok()?;
    }
    Some(head)
}

/// Keeps the start of a text and refuses the rest: the data of an echo can be 65 KB.
struct Start(String);

impl Start {
    /// Room for [`HEAD`] numbers of three digits in groups of eight, and for what is in front.
    const ENOUGH: usize = 400;
}

impl Write for Start {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len() >= Start::ENOUGH {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

/// An `ICMP_ECHO_REPLY` or `ICMPV6_ECHO_REPLY`, as far as it is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Answer {
    pub status: u32,
    /// Who sent the reply, or reported that the echo got no further.
    pub from: Option<IpAddr>,
    /// Of an IPv4 reply; Windows does not tell it for IPv6.
    pub ttl: Option<u8>,
}

impl Answer {
    pub(crate) fn read(family: Family, head: &[u8; HEAD]) -> Option<Answer> {
        let long =
            |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        match family {
            Family::V4 => {
                let from = Ipv4Addr::new(head[0], head[1], head[2], head[3]);
                let status = long(4);
                Some(Answer {
                    status,
                    from: (!from.is_unspecified()).then_some(IpAddr::V4(from)),
                    ttl: (status == REPLY).then(|| ttl_of(head)).flatten(),
                })
            }
            Family::V6 => {
                let mut segments = [0; 8];
                for (segment, pair) in segments.iter_mut().zip(head[6..22].chunks_exact(2)) {
                    *segment = u16::from_be_bytes([pair[0], pair[1]]);
                }
                let from = Ipv6Addr::from(segments);
                Some(Answer {
                    status: long(28),
                    from: (!from.is_unspecified()).then_some(IpAddr::V6(from)),
                    ttl: None,
                })
            }
        }
    }

    /// Whether these bytes are the reply the crate reports: read from the right place, then.
    pub(crate) fn is_reply_from(&self, address: Option<IpAddr>) -> bool {
        self.status == REPLY && self.from.is_some() && self.from == address
    }
}

/// The time to live of the reply to an IPv4 echo. It stands behind a pointer to the echoed data,
/// and in front of one to the options, which directly follow that data in the buffer: that they
/// do tells which form of the structure this is. A 64-bit Windows knows two, with pointers of its
/// own size and, for programs of 32 bits and what `IcmpParseReplies` converts, with short ones.
fn ttl_of(head: &[u8; HEAD]) -> Option<u8> {
    let number = |at: usize, len: usize| {
        let mut bytes = [0; 8];
        bytes[..len].copy_from_slice(&head[at..at + len]);
        u64::from_le_bytes(bytes)
    };
    let data_len = number(12, 2);
    let ttl = |pointer: usize| {
        let data = number(16, pointer);
        // The options: time to live, type of service, flags, their length, the pointer.
        let options = 16 + pointer;
        let options_data = number(options + pointer.max(4), pointer);
        (data != 0 && data.checked_add(data_len) == Some(options_data)).then_some(head[options])
    };
    ttl(8).or_else(|| ttl(4))
}

/// What `status` says about an echo that somebody on the way reported undeliverable.
///
/// Windows has fewer numbers than there are reasons: "prohibited" comes under the same ones as
/// "unreachable". The words say so, because a filter is not a missing route, and whoever looks
/// for the fault should not be sent after the wrong one.
pub(crate) fn words(family: Family, status: u32) -> Option<&'static str> {
    use Family::{V4, V6};
    let icmp = |kind, code| icmp::error_text(family, kind, code);
    Some(match (status, family) {
        (NET_UNREACHABLE, V4) => "network unreachable or prohibited",
        (NET_UNREACHABLE, V6) => "no route to destination or prohibited",
        (HOST_UNREACHABLE, V4) => "host unreachable or prohibited",
        (HOST_UNREACHABLE, V6) => icmp(1, 3),
        (PROTOCOL_UNREACHABLE, V4) => icmp(3, 2),
        (PROTOCOL_UNREACHABLE, V6) => icmp(1, 1),
        (PORT_UNREACHABLE | PORT_UNREACHABLE_ERROR, V4) => icmp(3, 3),
        (PORT_UNREACHABLE | PORT_UNREACHABLE_ERROR, V6) => icmp(1, 4),
        (TOO_BIG, V4) => icmp(3, 4),
        (TOO_BIG, V6) => icmp(2, 0),
        (BAD_ROUTE, _) => icmp::error_text(V4, 3, 5),
        (TTL_EXPIRED, V4) => icmp(11, 0),
        (TTL_EXPIRED, V6) => icmp(3, 0),
        (REASSEMBLY_EXPIRED, V4) => icmp(11, 1),
        (REASSEMBLY_EXPIRED, V6) => icmp(3, 1),
        (PARAMETER_PROBLEM, V4) => icmp(12, 0),
        (PARAMETER_PROBLEM | BAD_HEADER_V6, V6) => icmp(4, 0),
        (SOURCE_QUENCH, _) => "source quench: asked to send less",
        (NEGOTIATING_IPSEC, _) => "IP security is still being negotiated",
        (UNREACHABLE_V6, _) => icmp::error_text(V6, 1, u8::MAX),
        (TIME_EXCEEDED_V6, _) => icmp::error_text(V6, 3, u8::MAX),
        (UNRECOGNIZED_NEXT_HEADER, _) => icmp::error_text(V6, 4, 1),
        (ICMP_ERROR_V6, _) => icmp::error_text(V6, u8::MAX, 0),
        (SCOPE_MISMATCH, _) => icmp::error_text(V6, 1, 2),
        _ => return None,
    })
}

/// Why an echo was not answered: `status` is the number Windows gave, `by` who reported it.
pub(crate) fn failure(status: u32, by: Option<IpAddr>, echo: &Echo) -> EchoError {
    let family = Family::of(echo.target);
    // Silence is nobody's report, and a reply that does not fit is none of a failure, whatever the
    // buffer was left with.
    if by.is_some() && !matches!(status, TIMED_OUT | BUFFER_TOO_SMALL) {
        return ProbeError::Unreachable(reported(family, status, by, echo.payload)).into();
    }
    let error = match status {
        TIMED_OUT => ProbeError::Timeout,
        // The handle for this family could not be opened, or may not be used.
        INVALID_HANDLE | ACCESS_DENIED => return EchoError::Denied,
        // Nobody reported it, so it is this machine that knows no way.
        NET_UNREACHABLE => {
            ProbeError::from_network_io(io::Error::from(io::ErrorKind::NetworkUnreachable))
        }
        HOST_UNREACHABLE => {
            ProbeError::from_network_io(io::Error::from(io::ErrorKind::HostUnreachable))
        }
        TOO_BIG | OPTION_TOO_BIG => icmp::too_large(echo.payload, echo.target),
        // Also what it says of a reply with more data than was sent, which did arrive.
        GENERAL_FAILURE => match route::not_sent(echo, GENERAL_FAILURE_WORDS) {
            refused @ ProbeError::Permission(_) => return EchoError::Unclear(refused),
            no_way_there => no_way_there,
        },
        INVALID_NET_NAME | INVALID_PARAMETER | BAD_DESTINATION | BAD_REQUEST | BAD_OPTION => {
            route::not_sendable(echo)
        }
        BUFFER_TOO_SMALL => {
            return EchoError::Unclear(ProbeError::protocol(format!(
                "{} answered with more data than the echo request carried",
                echo.target
            )));
        }
        NO_RESOURCES | HARDWARE_ERROR => ProbeError::Io(io::Error::other(format!(
            "Windows could not send the echo request ({})",
            if status == NO_RESOURCES {
                "out of resources"
            } else {
                "the network adapter failed"
            }
        ))),
        _ => match words(family, status) {
            Some(words) => ProbeError::Unreachable(words.to_owned()),
            // An error of Windows, which has words for it in the language of the system.
            None if status < 11_000 => ProbeError::Io(io::Error::from_raw_os_error(status as i32)),
            None => ProbeError::Io(io::Error::other(format!(
                "Windows could not send the echo request (error {status})"
            ))),
        },
    };
    error.into()
}

/// What `status` says about an echo of `payload` bytes that was reported undeliverable; `by` is
/// who did, where that is known.
pub(crate) fn reported(family: Family, status: u32, by: Option<IpAddr>, payload: usize) -> String {
    let words = match status {
        // This machine itself: nobody answered for the address on its own network. That is
        // never a filter.
        HOST_UNREACHABLE if family == Family::V4 && by.is_some_and(route::is_ours) => {
            icmp::error_text(family, 3, 1).to_owned()
        }
        // Windows has no number for "packet too big" in IPv6 and calls it a general failure.
        GENERAL_FAILURE if family == Family::V6 && icmp::could_be_too_big_v6(payload) => {
            icmp::error_text(family, 2, 0).to_owned()
        }
        _ => match words(family, status) {
            Some(words) => words.to_owned(),
            None => format!("undeliverable, for a reason Windows only numbers ({status})"),
        },
    };
    reported_by(&words, by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Looks like the crate's buffer when it is printed.
    #[derive(Debug)]
    #[allow(dead_code)]
    struct Buffer {
        request_data: Vec<u8>,
        reply_data: Vec<Chunk>,
        state: State,
    }
    #[derive(Clone, Debug)]
    #[allow(dead_code)]
    struct Chunk([u8; 8]);
    #[derive(Debug)]
    #[allow(dead_code)]
    enum State {
        Filled4 { data_len: usize },
    }

    fn head(chunks: &[[u8; 8]]) -> [u8; HEAD] {
        head_of(&Buffer {
            request_data: Vec::new(),
            reply_data: chunks.iter().copied().map(Chunk).collect(),
            state: State::Filled4 { data_len: 32 },
        })
        .expect("forty bytes were printed")
    }

    // The replies below are what Windows Server 2025 (10.0.26100) left in the buffer.

    #[test]
    fn an_ipv4_reply_tells_the_time_to_live_it_came_with() {
        // 10.77.0.1, behind a delay of 5.2 ms.
        let bytes = head(&[
            [10, 77, 0, 1, 0, 0, 0, 0],
            [5, 0, 0, 0, 32, 0, 0, 0],
            [216, 216, 75, 84, 141, 1, 0, 0],
            [64, 0, 0, 0, 0, 0, 0, 0],
            [248, 216, 75, 84, 141, 1, 0, 0],
            [0, 1, 2, 3, 4, 5, 6, 7],
        ]);
        let answer = Answer::read(Family::V4, &bytes).unwrap();
        let from: IpAddr = "10.77.0.1".parse().unwrap();
        assert_eq!(
            answer,
            Answer {
                status: 0,
                from: Some(from),
                ttl: Some(64)
            }
        );
        assert!(answer.is_reply_from(Some(from)));
        assert!(!answer.is_reply_from(None));
        assert!(!answer.is_reply_from(Some("10.77.0.2".parse().unwrap())));
    }

    #[test]
    fn a_short_form_of_the_reply_is_read_as_well_and_any_other_is_unknown_not_guessed() {
        // By hand, after `ICMP_ECHO_REPLY32`: pointers of four bytes.
        let mut short = [0; HEAD];
        short[..4].copy_from_slice(&[10, 77, 0, 1]);
        short[12] = 32;
        short[16..20].copy_from_slice(&0x0012_f01cu32.to_le_bytes());
        short[20..24].copy_from_slice(&[57, 0, 0, 0]);
        short[24..28].copy_from_slice(&0x0012_f03cu32.to_le_bytes());
        let ttl = |bytes: [u8; HEAD]| Answer::read(Family::V4, &bytes).unwrap().ttl;
        assert_eq!(ttl(short), Some(57));
        // The second pointer does not follow the data: not the structure that is known here.
        short[24] ^= 1;
        assert_eq!(ttl(short), None);
        assert_eq!(ttl([0; HEAD]), None);
    }

    #[test]
    fn a_failure_names_who_reported_it_in_both_families() {
        // 10.77.5.9 with a time to live of 1; the 64 is the router's own.
        let bytes = head(&[
            [172, 20, 231, 179, 5, 43, 0, 0],
            [0, 0, 0, 0, 0, 0, 0, 0],
            [232, 212, 75, 84, 141, 1, 0, 0],
            [64, 48, 0, 0, 0, 0, 0, 0],
            [232, 212, 75, 84, 141, 1, 0, 0],
        ]);
        assert_eq!(
            Answer::read(Family::V4, &bytes).unwrap(),
            Answer {
                status: TTL_EXPIRED,
                from: Some("172.20.231.179".parse().unwrap()),
                ttl: None
            }
        );
        // Silence: nobody.
        let bytes = head(&[[0, 0, 0, 0, 2, 43, 0, 0], [0; 8], [0; 8], [0; 8], [0; 8]]);
        assert_eq!(
            Answer::read(Family::V4, &bytes).unwrap(),
            Answer {
                status: TIMED_OUT,
                from: None,
                ttl: None
            }
        );
        // Nobody at an address beside this machine's own, after three seconds.
        let bytes = head(&[
            [0, 0, 0, 0, 0, 0, 254, 128],
            [0, 0, 0, 0, 0, 0, 201, 64],
            [184, 59, 51, 236, 132, 93, 0, 0],
            [0, 0, 0, 0, 251, 42, 0, 0],
            [189, 11, 0, 0, 0, 0, 0, 0],
        ]);
        assert_eq!(
            Answer::read(Family::V6, &bytes).unwrap(),
            Answer {
                status: HOST_UNREACHABLE,
                from: Some("fe80::c940:b83b:33ec:845d".parse().unwrap()),
                ttl: None
            }
        );
        // A reply: Windows does not tell the hop limit.
        let bytes = head(&[
            [0, 0, 0, 0, 0, 0, 253, 119],
            [0; 8],
            [0, 0, 0, 0, 0, 1, 0, 0],
            [0; 8],
            [0, 0, 0, 0, 0, 1, 2, 3],
        ]);
        let answer = Answer::read(Family::V6, &bytes).unwrap();
        assert!(answer.is_reply_from(Some("fd77::1".parse().unwrap())));
        assert_eq!(answer.ttl, None);
    }

    #[test]
    fn a_buffer_that_shows_itself_otherwise_tells_nothing() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct Other {
            reply: Vec<u8>,
        }
        assert_eq!(head_of(&Other { reply: vec![1; 64] }), None);
        let short = Buffer {
            request_data: Vec::new(),
            reply_data: vec![Chunk([1; 8]); 4],
            state: State::Filled4 { data_len: 0 },
        };
        assert_eq!(head_of(&short), None, "32 bytes are not the structure");
    }

    #[test]
    fn the_largest_reply_is_not_printed_to_the_end() {
        /// Counts what is printed of it.
        struct Endless<'a>(&'a std::cell::Cell<usize>);
        impl fmt::Debug for Endless<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("Buffer { request_data: [], reply_data: [")?;
                for _ in 0..8192 {
                    self.0.set(self.0.get() + 1);
                    f.write_str("Chunk([255, 255, 255, 255, 255, 255, 255, 255]), ")?;
                }
                f.write_str("] }")
            }
        }
        let printed = std::cell::Cell::new(0);
        assert_eq!(head_of(&Endless(&printed)), Some([255; HEAD]));
        assert!(printed.get() < 12, "{} of 8192 parts", printed.get());
    }

    #[test]
    fn a_round_trip_is_as_fine_as_measured_and_never_longer_than_windows_counted() {
        let millis = |measured: u64, counted| round_trip(Duration::from_micros(measured), counted);
        assert_eq!(millis(350, 0), 0.35);
        // Windows cuts off what is behind the point.
        assert_eq!(millis(5_892, 5), 5.892);
        assert_eq!(millis(21_610, 21), 21.61);
        // The machine was busy: the reply was in long before its task was woken.
        assert_eq!(millis(37_000, 0), 1.0);
        assert_eq!(millis(80_000, 5), 6.0);
    }

    #[test]
    fn windows_waits_longer_than_whoever_asked() {
        // As Windows counts: whole ticks of 500 ms, the first of which may be all but over.
        let gives_up_after = |told: u32| (told / 500 - 1) * 500;
        for timeout in (0..5000u32).step_by(7) {
            let told = system_wait(Duration::from_millis(u64::from(timeout)));
            assert!(
                gives_up_after(told) > timeout,
                "{timeout} ms: told {told} ms, Windows can give up after {}",
                gives_up_after(told)
            );
        }
        // All ones would mean "for ever".
        assert_eq!(system_wait(Duration::MAX), u32::MAX - 1);
    }

    fn echo_to(target: &str, payload: usize) -> Echo {
        Echo {
            target: target.parse().unwrap(),
            timeout: Duration::from_secs(1),
            payload,
            ttl: None,
            source: None,
        }
    }

    fn told(status: u32, by: Option<&str>, echo: &Echo) -> String {
        match failure(status, by.map(|by| by.parse().unwrap()), echo) {
            EchoError::Denied => "denied".to_owned(),
            EchoError::Unclear(error) => format!("unclear: {error}"),
            EchoError::Probe(error) => error.to_string(),
        }
    }

    #[test]
    fn every_number_somebody_on_the_way_can_cause_has_the_words_of_its_icmp_message() {
        // (number, IPv4, IPv6); "-": Windows has it for the other family only.
        let numbered =
            |status: u32| format!("undeliverable, for a reason Windows only numbers ({status})");
        let unknown = numbered(11_050);
        let table: [(u32, &str, &str); 19] = [
            (
                11_002,
                "network unreachable or prohibited",
                "no route to destination or prohibited",
            ),
            (
                11_003,
                "host unreachable or prohibited",
                "address unreachable",
            ),
            (
                11_004,
                "protocol unreachable",
                "communication administratively prohibited (filtered)",
            ),
            (11_005, "port unreachable", "port unreachable"),
            (
                11_009,
                "fragmentation needed but the don't-fragment bit is set",
                "packet too big",
            ),
            (11_012, "source route failed", "source route failed"),
            (
                11_013,
                "time to live exceeded in transit",
                "hop limit exceeded in transit",
            ),
            (
                11_014,
                "fragment reassembly time exceeded",
                "fragment reassembly time exceeded",
            ),
            (
                11_015,
                "IP header parameter problem",
                "IPv6 header parameter problem",
            ),
            (
                11_016,
                "source quench: asked to send less",
                "source quench: asked to send less",
            ),
            (
                11_032,
                "IP security is still being negotiated",
                "IP security is still being negotiated",
            ),
            (11_040, "-", "destination unreachable"),
            (11_041, "-", "time exceeded"),
            (11_042, "-", "IPv6 header parameter problem"),
            (11_043, "-", "unrecognized next header"),
            (11_044, "-", "ICMPv6 error"),
            (11_045, "-", "beyond scope of the source address"),
            (1_234, "port unreachable", "port unreachable"),
            (11_050, &unknown, &unknown),
        ];
        for (status, v4, v6) in table {
            if v4 != "-" {
                assert_eq!(
                    told(status, Some("192.0.2.1"), &echo_to("198.51.100.9", 56)),
                    format!("destination unreachable: {v4} (reported by 192.0.2.1)"),
                );
            }
            assert_eq!(
                told(status, Some("2001:db8::1"), &echo_to("2001:db8:1::9", 56)),
                format!("destination unreachable: {v6} (reported by 2001:db8::1)"),
            );
        }
        // Every other number names itself; none of them is silence or passes for a reply.
        for status in 11_000..=11_255 {
            if matches!(status, TIMED_OUT | BUFFER_TOO_SMALL)
                || table.iter().any(|(known, ..)| *known == status)
            {
                continue;
            }
            assert_eq!(
                told(status, Some("192.0.2.1"), &echo_to("198.51.100.9", 56)),
                format!(
                    "destination unreachable: {} (reported by 192.0.2.1)",
                    numbered(status)
                ),
            );
        }
    }

    #[test]
    fn a_router_that_says_packet_too_big_is_heard_though_windows_calls_it_a_general_failure() {
        assert_eq!(
            told(11_050, Some("2001:db8::1"), &echo_to("2001:db8:1::9", 1400)),
            "destination unreachable: packet too big (reported by 2001:db8::1)"
        );
        // An echo every IPv6 network carries whole is not that.
        assert!(
            told(11_050, Some("2001:db8::1"), &echo_to("2001:db8:1::9", 1232)).contains("11050")
        );
    }

    #[test]
    fn nobody_at_an_address_beside_this_machine_is_not_called_a_filter() {
        // 127.0.0.1 is an address of every machine these tests run on.
        assert_eq!(
            told(11_003, Some("127.0.0.1"), &echo_to("198.51.100.9", 56)),
            "destination unreachable: host unreachable (reported by 127.0.0.1)"
        );
    }

    #[test]
    fn what_this_machine_itself_says_is_told_as_a_socket_would() {
        let echo = echo_to("127.0.0.1", 56);
        let table = [
            (11_010, "timed out waiting for a reply"),
            (
                11_002,
                "destination unreachable: the network is unreachable from this machine",
            ),
            (11_003, "destination unreachable: no route to the host"),
            (11_004, "destination unreachable: protocol unreachable"),
            (
                11_009,
                "invalid input: a payload of 56 bytes is too large to send to 127.0.0.1",
            ),
            (
                11_017,
                "invalid input: a payload of 56 bytes is too large to send to 127.0.0.1",
            ),
            (
                11_050,
                "unclear: permission denied: the operating system refused to send to this destination \
                 (general failure); a local firewall rule or a broadcast address is the usual \
                 cause",
            ),
            (1_214, "invalid input: no echo can be sent to 127.0.0.1"),
            (87, "invalid input: no echo can be sent to 127.0.0.1"),
            (11_007, "invalid input: no echo can be sent to 127.0.0.1"),
            (11_011, "invalid input: no echo can be sent to 127.0.0.1"),
            (11_018, "invalid input: no echo can be sent to 127.0.0.1"),
            (
                11_001,
                "unclear: protocol error: 127.0.0.1 answered with more data than the echo request carried",
            ),
            (
                11_006,
                "Windows could not send the echo request (out of resources)",
            ),
            (
                11_008,
                "Windows could not send the echo request (the network adapter failed)",
            ),
            (
                11_255,
                "Windows could not send the echo request (error 11255)",
            ),
            // The handle for this family is not to be had: another way may do.
            (5, "denied"),
            (6, "denied"),
        ];
        for (status, expected) in table {
            assert_eq!(told(status, None, &echo), expected, "{status}");
        }
        assert_eq!(
            told(11_010, Some("192.0.2.1"), &echo),
            "timed out waiting for a reply",
            "an address left in the buffer does not make a report of silence"
        );
        assert_eq!(
            told(11_001, Some("127.0.0.1"), &echo),
            "unclear: protocol error: 127.0.0.1 answered with more data than the echo request \
             carried",
            "nor an undeliverable echo of a reply that does not fit"
        );
        // An error of Windows that is none of the call's own keeps its number for the callers
        // that try again when the machine is out of memory.
        let EchoError::Probe(ProbeError::Io(error)) = failure(1450, None, &echo) else {
            panic!("expected an error of the system");
        };
        assert_eq!(error.raw_os_error(), Some(1450));

        // The call finds both addresses together wrong; whose fault it is, is found out.
        let not_ours = Echo {
            source: Some("192.0.2.77".parse().unwrap()),
            ..echo
        };
        assert_eq!(
            told(1_214, None, &not_ours),
            "invalid input: 192.0.2.77 is not an address of this machine, so no echo can be \
             sent from it"
        );
    }
}
