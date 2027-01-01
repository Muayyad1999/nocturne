//! Echo through the operating system's `ping` program, for machines where every other way is
//! closed to this process.
//!
//! The output is parsed without relying on its language: a reply is recognised by a duration in
//! milliseconds (or, on Windows, by the value in front of `TTL=`), and an echo Windows did not
//! send by the `PING:` in front of the line, never by words. Words are only the reason somebody
//! gave for not delivering the echo: a sentence that is known here is brought into the words of
//! the other ways, any other stays as the program put it.

use std::io;
use std::net::IpAddr;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use tokio::sync::Semaphore;

use super::icmp::{self, ECHO_HEADER, Family};
use super::{Echo, PingReply, answer, reported_by, route, socket};
use crate::ProbeError;
use crate::process::{self, RunError};

/// How many `ping` processes may run at once. Only this way of sending needs a limit: the
/// others wait for their replies without a thread or a process for each.
const MAX_PROCESSES: usize = 32;
/// Extra wall-clock time a `ping` process gets for starting up and exiting.
const PROCESS_GRACE: Duration = Duration::from_millis(1500);

pub(crate) struct SystemPing {
    permits: Semaphore,
}

impl SystemPing {
    pub(crate) fn new() -> Self {
        SystemPing {
            permits: Semaphore::new(MAX_PROCESSES),
        }
    }

    pub(crate) async fn echo(&self, echo: &Echo) -> Result<PingReply, ProbeError> {
        let _permit = self
            .permits
            .acquire()
            .await
            .expect("the semaphore is never closed");
        let (program, args) = command_line(echo);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let started = std::time::Instant::now();
        let output = match process::run(program, &args, echo.timeout + PROCESS_GRACE).await {
            Ok(output) => output,
            Err(RunError::TimedOut) => return Err(ProbeError::Timeout),
            Err(RunError::Missing) => return Err(no_way_left(OS, program, LastWay::Missing)),
            Err(RunError::Io(error)) if is_forbidden(&error) => {
                return Err(no_way_left(OS, program, LastWay::MayNotStart(&error)));
            }
            Err(RunError::Io(error)) => return Err(ProbeError::Io(error)),
        };
        // Windows exits with status 0 when a router answered with an ICMP error, so only the
        // Unix exit status says anything about a reply.
        let replied = output.success && !cfg!(windows);
        let said = output.combined();
        let outcome = parse_output(&said, replied, echo);
        concluded(outcome, echo, program, started.elapsed(), &said)
    }
}

/// What the run of `program` that ended `after` this time means for the `echo` it was sent for.
fn concluded(
    outcome: Outcome,
    echo: &Echo,
    program: &str,
    after: Duration,
    output: &str,
) -> Result<PingReply, ProbeError> {
    match outcome {
        // The program waits for longer than it was asked to: whole seconds on Linux, and see
        // `answer::system_wait` for Windows.
        Outcome::Reply { rtt_ms, .. } if rtt_ms > echo.timeout.as_secs_f64() * 1000.0 => {
            Err(ProbeError::Timeout)
        }
        Outcome::Reply { rtt_ms, ttl, bytes } => Ok(PingReply {
            rtt_ms,
            ttl,
            bytes: bytes.unwrap_or(ECHO_HEADER + echo.payload),
        }),
        Outcome::ReplyWithoutTime { ttl, bytes } => Ok(PingReply {
            // The program measured nothing, so this is what we measured:
            // the whole command, process start included. It is an upper
            // bound on the round trip and nothing finer is available —
            // only for a payload too small for `ping` to timestamp, which
            // is the one case where this arises.
            rtt_ms: after.as_secs_f64() * 1000.0,
            ttl,
            bytes: bytes.unwrap_or(ECHO_HEADER + echo.payload),
        }),
        Outcome::Unreachable(reason) => Err(ProbeError::Unreachable(reason)),
        Outcome::Local(kind, said) => Err(socket::send_error(
            io::Error::new(kind, said),
            echo.target,
            echo.payload,
        )),
        Outcome::TooLarge => Err(icmp::too_large(echo.payload, echo.target)),
        Outcome::FamilyMissing => Err(socket::family_missing(Family::of(echo.target))),
        Outcome::NotSent(said) => Err(route::not_sent(echo, &said)),
        Outcome::Denied(said) => Err(no_way_left(OS, program, LastWay::MayNotSend(&said))),
        Outcome::NoReply => Err(no_reply(cfg!(windows), after, echo.timeout, output)),
        Outcome::Unrecognized(line) => Err(ProbeError::protocol(format!(
            "the system ping reported a reply, but its output was not understood: {line}"
        ))),
    }
}

const OS: &str = std::env::consts::OS;

/// What became of the `ping` program, the last way there is.
#[derive(Clone, Copy)]
enum LastWay<'a> {
    Missing,
    MayNotStart(&'a io::Error),
    /// It ran, and was refused what it needs.
    MayNotSend(&'a str),
}

/// What a person is told when no way of sending an echo is left, and what helps on `system`.
///
/// "Not supported" also where permission was denied: that is what a search is told for an
/// address this machine may not send to, and it goes on to the next one. Here it has to end.
fn no_way_left(system: &str, program: &str, last: LastWay<'_>) -> ProbeError {
    let what = match last {
        LastWay::Missing => "was not found".to_owned(),
        LastWay::MayNotStart(error) => format!("could not be started ({error})"),
        LastWay::MayNotSend(said) => format!("may not send any either ({said})"),
    };
    let help = match (system, last) {
        ("windows", LastWay::Missing) => {
            "Look whether the System32 folder of Windows is in the PATH this program was started \
             with and still holds ping.exe, or start this program as an administrator"
        }
        ("windows", _) => {
            "Have ping.exe in the System32 folder of Windows allowed on this machine, or start \
             this program as an administrator"
        }
        ("linux", LastWay::Missing) => {
            "Install it (iputils-ping on Debian and Ubuntu), or allow echo requests without it: \
             sysctl net.ipv4.ping_group_range=\"0 2147483647\""
        }
        ("linux", _) => {
            "Allow them with sysctl net.ipv4.ping_group_range=\"0 2147483647\", or give this \
             program the capability CAP_NET_RAW"
        }
        _ => "Start this program with the rights of an administrator",
    };
    ProbeError::unsupported(format!(
        "this program may not send echo requests itself, and the system's `{program}` program \
         {what}. {help}"
    ))
}

/// Whether a program was not started because somebody forbade it, not for want of memory or
/// the like.
fn is_forbidden(error: &io::Error) -> bool {
    /// ERROR_ACCESS_DISABLED_BY_POLICY and its kin (AppLocker, Software Restriction Policies),
    /// and ERROR_VIRUS_INFECTED, which a virus scanner answers with.
    const BY_POLICY: [i32; 3] = [1260, 786, 225];
    error.kind() == io::ErrorKind::PermissionDenied
        || cfg!(windows)
            && error
                .raw_os_error()
                .is_some_and(|code| BY_POLICY.contains(&code))
}

/// The program and arguments for one echo with this platform's `ping`.
fn command_line(echo: &Echo) -> (&'static str, Vec<String>) {
    let millis = echo.timeout.as_millis().max(1).to_string();
    let seconds = echo.timeout.as_secs_f64().ceil().max(1.0).to_string();
    let payload = echo.payload.to_string();
    let v6 = echo.target.is_ipv6();
    let family = if v6 { "-6" } else { "-4" };
    let wait = answer::system_wait(echo.timeout).to_string();
    // The last two: how the options for the time to live and for the source address are called.
    let (program, mut args, ttl_option, source_option): (_, Vec<&str>, _, _) = if cfg!(windows) {
        let args = vec!["-n", "1", "-w", &wait, "-l", &payload, family];
        ("ping", args, "-i", "-S")
    } else if cfg!(any(target_os = "linux", target_os = "android")) {
        // iputils and busybox take whole seconds; the caller's timeout is enforced on top.
        let args = vec!["-n", "-c", "1", "-W", &seconds, "-s", &payload, family];
        ("ping", args, "-t", "-I")
    } else if v6 {
        ("ping6", vec!["-n", "-c", "1", "-s", &payload], "-h", "-S")
    } else if cfg!(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "dragonfly"
    )) {
        // BSD ping takes the wait time in milliseconds.
        let args = vec!["-n", "-c", "1", "-W", &millis, "-s", &payload];
        ("ping", args, "-m", "-S")
    } else {
        ("ping", vec!["-n", "-c", "1", "-s", &payload], "-t", "-I")
    };
    let ttl = echo.ttl.map(|ttl| ttl.to_string());
    if let Some(ttl) = &ttl {
        args.extend([ttl_option, ttl]);
    }
    let source = echo.source.map(|source| source.to_string());
    if let Some(source) = &source {
        args.extend([source_option, source]);
    }
    let address = echo.target.to_string();
    args.push(&address);
    (program, args.into_iter().map(str::to_owned).collect())
}

/// What one run of `ping -c 1` / `ping -n 1` reported.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Outcome {
    Reply {
        rtt_ms: f64,
        ttl: Option<u8>,
        /// Size of the ICMP reply, when the output states it in a known form.
        bytes: Option<usize>,
    },
    /// A reply the program printed without a round-trip time. `ping` reads the
    /// time out of a timestamp it writes into the payload, so a payload too
    /// small to hold one (under 16 bytes on Linux and the BSDs) gets a reply
    /// line with the size and the TTL and nothing else.
    ReplyWithoutTime {
        ttl: Option<u8>,
        bytes: Option<usize>,
    },
    /// Somebody on the way reported the echo undeliverable; the text says why and who.
    Unreachable(String),
    /// This machine did not send it, for a reason a socket is given as well.
    Local(io::ErrorKind, String),
    /// This machine did not send it: too much data for the way there.
    TooLarge,
    /// This machine did not send it: it runs without this address family.
    FamilyMissing,
    /// Windows did not send it; its program does not say why.
    NotSent(String),
    /// `ping` itself was refused what it needs.
    Denied(String),
    NoReply,
    /// The exit status says the host answered, but no line of the output looks like a reply.
    Unrecognized(String),
}

/// A duration in milliseconds after `=` or `<` ("time=0.41 ms", "Zeit<1ms", "время=1мс").
static DURATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[=<]\s*(\d+(?:[.,]\d+)?)\s*(?:ms|мс)").unwrap());
static TTL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:ttl|hlim)\s*[=:]\s*(\d+)").unwrap());
/// Any `key=number` / `key<number` value.
static VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[=<]\s*(\d+(?:[.,]\d+)?)").unwrap());
/// Windows, in every language, for a reply that does not carry what was sent: "bytes=16 (sent 32)".
static OTHER_SIZE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"=\s*(\d+) ?\(\D+\d+\)").unwrap());
static BYTES_FROM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+) bytes from ").unwrap());
/// "… <address>: <text>" — how every `ping` prints an ICMP error it received, in any language.
static REPORTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"((?:\d{1,3}\.){3}\d{1,3}|[0-9a-fA-F]*:[0-9a-fA-F:.]*:[0-9a-fA-F.]*)(?:%\w+)?\s?:\s+(\S.*)$")
        .unwrap()
});
/// Linux: "From 10.0.0.1 icmp_seq=1 Destination Host Unreachable".
static FROM_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^From ([0-9a-fA-F.:]+?)(?:%[\w.-]+)?:? icmp_seq=\d+ (.+)$").unwrap()
});
/// What the Unixes print first: "PING 192.0.2.1 (192.0.2.1) from 192.0.2.7 : 56(84) bytes of
/// data." It has an address and a colon and is nobody's report.
static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^PING6?[ (]").unwrap());
/// Windows, in every language, for an echo it did not send: "PING: transmit failed. General
/// failure.", in French "PING : échec de la transmission. …" (the space may not survive the
/// code page).
static WINDOWS_COMPLAINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^PING[\s\u{fffd}]?: *(.*)$").unwrap());
/// The name in front of what a program complains about: "/usr/bin/ping: connect: ".
static COMPLAINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\S*/)?(?:busybox: )?ping6?: (?:(?:connect|sendto|sendmsg|socket|bind): )?")
        .unwrap()
});
static UNREACHABLE_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)unreachable|prohibited|filtered|time to live exceeded|ttl expired|hop limit|no route|network is down|frag(mentation)? needed|needs to be fragmented|source route failed",
    )
    .unwrap()
});
/// The program was refused its socket (or, on Windows, the same call this process was refused);
/// the last is what Windows printed when that call was still kept for administrators.
static DENIED_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)socket: .*(?:not permitted|denied)|are you root|cap_net_raw|lacking privilege|unable to contact ip driver",
    )
    .unwrap()
});

/// Interprets the output of the system `ping` for one `echo` (any OS, any UI language).
///
/// `replied` is what the exit status says, on the systems where it is meaningful.
fn parse_output(output: &str, replied: bool, echo: &Echo) -> Outcome {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();

    for line in &lines {
        if let Some(rtt_ms) = reply_time(line) {
            return Outcome::Reply {
                rtt_ms,
                ttl: TTL
                    .captures(line)
                    .and_then(|captures| captures[1].parse().ok()),
                bytes: BYTES_FROM
                    .captures(line)
                    .and_then(|captures| captures[1].parse().ok())
                    .or_else(|| {
                        let data: usize = OTHER_SIZE.captures(line)?[1].parse().ok()?;
                        Some(ECHO_HEADER + data)
                    }),
            };
        }
    }

    // A reply line with a size but no time. Checked after the timed pass so a
    // normal reply is never read this way, and before the error passes so that
    // a line which is plainly a reply is not mistaken for a complaint.
    for line in &lines {
        if let Some(captures) = BYTES_FROM.captures(line)
            && TTL.is_match(line)
        {
            return Outcome::ReplyWithoutTime {
                ttl: TTL
                    .captures(line)
                    .and_then(|captures| captures[1].parse().ok()),
                bytes: captures[1].parse().ok(),
            };
        }
    }

    for line in &lines {
        if DENIED_WORDS.is_match(line) {
            return Outcome::Denied(without_program(line).to_owned());
        }
    }
    let family = Family::of(echo.target);
    for line in lines.iter().filter(|line| !HEADER.is_match(line)) {
        if let Some(captures) = FROM_LINE.captures(line) {
            let by = captures[1].parse().ok();
            return Outcome::Unreachable(words(family, &captures[2], by, echo.payload));
        }
        if let Some(captures) = REPORTED.captures(line) {
            let said = &captures[2];
            // A value in the text means a (non-reply) status line, not an error description.
            if !VALUE.is_match(said) || TOO_BIG.is_match(said) {
                // For IPv6 the program of Windows names the target here, not who reported it.
                let by = captures[1]
                    .parse()
                    .ok()
                    .filter(|by: &IpAddr| by.is_ipv4() || *by != echo.target);
                return Outcome::Unreachable(words(family, said, by, echo.payload));
            }
        }
    }
    for line in &lines {
        if let Some(captures) = WINDOWS_COMPLAINT.captures(line) {
            let said = plain(&captures[1]);
            return Outcome::NotSent(match said.ends_with(GENERAL_FAILURE) {
                true => answer::GENERAL_FAILURE_WORDS.to_owned(),
                false => said.to_owned(),
            });
        }
        if let Some(outcome) = local(line) {
            return outcome;
        }
        // Alone on its line, without who reported it: Windows, for IPv6 and for itself.
        let said = plain(line);
        if said == GENERAL_FAILURE {
            return match family == Family::V6 && icmp::could_be_too_big_v6(echo.payload) {
                true => Outcome::Unreachable(TOO_BIG_OR_NOT_SENT.to_owned()),
                false => Outcome::NotSent(answer::GENERAL_FAILURE_WORDS.to_owned()),
            };
        }
        if WINDOWS_ERRORS.iter().any(|(sentence, _)| *sentence == said) {
            return Outcome::Unreachable(words(family, said, None, echo.payload));
        }
    }
    for line in &lines {
        if UNREACHABLE_WORDS.is_match(line) {
            let said = without_program(line);
            return Outcome::Unreachable(words(family, said, None, echo.payload));
        }
    }
    match lines.first() {
        Some(first) if replied => Outcome::Unrecognized((*first).to_owned()),
        _ => Outcome::NoReply,
    }
}

/// The round-trip time on a reply line, or `None` if the line is not a reply.
fn reply_time(line: &str) -> Option<f64> {
    if let Some(captures) = DURATION.captures(line) {
        return parse_number(&captures[1]);
    }
    // Windows prints "bytes=32 time=1ms TTL=64" with the words — and, in some locales, the
    // unit — in the system language and code page. The value just before TTL is the time.
    let ttl = TTL.find(line)?;
    let before = &line[..ttl.start()];
    let values: Vec<_> = VALUE.captures_iter(before).collect();
    if values.len() < 2 {
        return None;
    }
    parse_number(&values.last()?[1])
}

fn parse_number(text: &str) -> Option<f64> {
    text.replace(',', ".").parse().ok()
}

/// "ping: connect: Network is unreachable" -> "Network is unreachable"
fn without_program(line: &str) -> &str {
    plain(&line[COMPLAINT.find(line).map_or(0, |name| name.end())..])
}

/// A sentence without the full stop Windows ends it with.
fn plain(sentence: &str) -> &str {
    sentence.trim().trim_end_matches('.')
}

/// Why this machine did not send an echo, as the programs of the Unixes pass on what their
/// socket was told ("ping: sendmsg: No route to host").
fn local(line: &str) -> Option<Outcome> {
    const SAID: [(&str, io::ErrorKind); 5] = [
        ("network is unreachable", io::ErrorKind::NetworkUnreachable),
        ("no route to host", io::ErrorKind::HostUnreachable),
        ("operation not permitted", io::ErrorKind::PermissionDenied),
        ("permission denied", io::ErrorKind::PermissionDenied),
        ("invalid argument", io::ErrorKind::InvalidInput),
    ];
    let said = &line[COMPLAINT.find(line)?.end()..];
    let lower = said.to_lowercase();
    if lower.contains("message too long") {
        return Some(Outcome::TooLarge);
    }
    if lower.contains("address family not supported") {
        return Some(Outcome::FamilyMissing);
    }
    if lower.contains("ping broadcast") {
        // What it asks when it is told "Permission denied" for an address.
        let said = "Permission denied".to_owned();
        return Some(Outcome::Local(io::ErrorKind::PermissionDenied, said));
    }
    SAID.iter()
        .find(|(ending, _)| lower.ends_with(ending))
        .map(|(_, kind)| Outcome::Local(*kind, said.to_owned()))
}

/// "Frag needed and DF set (mtu = 1400)" and "Packet too big: mtu=1400" (Linux), "frag needed and
/// DF set (MTU 1400)" (the BSDs).
static TOO_BIG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:frag needed and df set|packet too big)\W+mtu\W+(\d+)").unwrap()
});

/// What `ping` of Linux and the BSDs prints for the type and code of an ICMP error.
const ICMP_ERRORS: [(Family, &str, u8, u8); 27] = [
    (Family::V4, "Destination Net Unreachable", 3, 0),
    (Family::V4, "Destination Host Unreachable", 3, 1),
    (Family::V4, "Destination Protocol Unreachable", 3, 2),
    (Family::V4, "Destination Port Unreachable", 3, 3),
    (Family::V4, "Source Route Failed", 3, 5),
    (Family::V4, "Destination Net Unknown", 3, 6),
    (Family::V4, "Destination Host Unknown", 3, 7),
    (Family::V4, "Source Host Isolated", 3, 8),
    (Family::V4, "Destination Net Prohibited", 3, 9),
    (Family::V4, "Destination Host Prohibited", 3, 10),
    (
        Family::V4,
        "Destination Net Unreachable for Type of Service",
        3,
        11,
    ),
    (
        Family::V4,
        "Destination Host Unreachable for Type of Service",
        3,
        12,
    ),
    (Family::V4, "Packet filtered", 3, 13),
    (Family::V4, "Communication prohibited by filter", 3, 13),
    (Family::V4, "Precedence Violation", 3, 14),
    (Family::V4, "Precedence Cutoff", 3, 15),
    (Family::V4, "Time to live exceeded", 11, 0),
    (Family::V4, "Frag reassembly time exceeded", 11, 1),
    (Family::V6, "Destination unreachable: No route", 1, 0),
    (
        Family::V6,
        "Destination unreachable: Administratively prohibited",
        1,
        1,
    ),
    (
        Family::V6,
        "Destination unreachable: Beyond scope of source address",
        1,
        2,
    ),
    (
        Family::V6,
        "Destination unreachable: Address unreachable",
        1,
        3,
    ),
    (
        Family::V6,
        "Destination unreachable: Port unreachable",
        1,
        4,
    ),
    (
        Family::V6,
        "Destination unreachable: Source address failed ingress/egress policy",
        1,
        5,
    ),
    (
        Family::V6,
        "Destination unreachable: Reject route to destination",
        1,
        6,
    ),
    (Family::V6, "Time exceeded: Hop limit", 3, 0),
    (Family::V6, "Time exceeded: Defragmentation failure", 3, 1),
];

/// What `ping.exe` prints in English for a number its echo call was given. Told from the
/// sentences of the Unixes by their capitals.
const WINDOWS_ERRORS: [(&str, u32); 9] = [
    ("Destination net unreachable", answer::NET_UNREACHABLE),
    ("Destination host unreachable", answer::HOST_UNREACHABLE),
    (
        "Destination protocol unreachable",
        answer::PROTOCOL_UNREACHABLE,
    ),
    ("Destination port unreachable", answer::PORT_UNREACHABLE),
    ("Packet needs to be fragmented but DF set", answer::TOO_BIG),
    ("TTL expired in transit", answer::TTL_EXPIRED),
    ("TTL expired during reassembly", answer::REASSEMBLY_EXPIRED),
    ("Invalid source route specified", answer::BAD_ROUTE),
    ("IP parameter problem", answer::PARAMETER_PROBLEM),
];

/// What `ping.exe` prints in English for an echo Windows did not send, and for a router that
/// says "packet too big" in IPv6, for which Windows has no number.
const GENERAL_FAILURE: &str = "General failure";
const TOO_BIG_OR_NOT_SENT: &str = "packet too big for a network on the way, or not sent by this \
                                   machine (Windows only says \"general failure\")";

/// Why there is no reply when the program `said` nothing that is known here, `after` this time.
fn no_reply(windows: bool, after: Duration, timeout: Duration, said: &str) -> ProbeError {
    // The program of Windows was told to wait for longer than that (see `answer::system_wait`),
    // so it did not run out of time.
    if windows && after < timeout {
        return ProbeError::Unreachable(unexplained(said));
    }
    ProbeError::Timeout
}

/// What `ping.exe` said about an echo that was neither answered nor waited for, where the
/// sentence is not known here: another language than English, or a reason nobody has seen.
fn unexplained(output: &str) -> String {
    let said = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        // What is pinged comes first, and the statistics last; both end with a colon.
        .find(|line| !line.ends_with(':'));
    match said {
        Some(said) => plain(said).to_owned(),
        None => "the ping program ended without an answer and without a reason".to_owned(),
    }
}

/// Why an echo of `payload` bytes was not delivered: what the program `said`, in the words of the
/// other ways where the sentence is known, and who reported it.
fn words(family: Family, said: &str, by: Option<IpAddr>, payload: usize) -> String {
    let said = plain(said);
    if let Some((.., kind, code)) = ICMP_ERRORS
        .iter()
        .find(|(of, sentence, ..)| *of == family && *sentence == said)
    {
        return reported_by(icmp::error_text(family, *kind, *code), by);
    }
    if let Some(captures) = TOO_BIG.captures(said) {
        let mtu = captures[1].parse().unwrap_or(0);
        return reported_by(&icmp::too_big_sentence(family, mtu), by);
    }
    if let Some((_, status)) = WINDOWS_ERRORS
        .iter()
        .find(|(sentence, _)| *sentence == said)
    {
        return answer::reported(family, *status, by, payload);
    }
    reported_by(said, by)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn reply(rtt_ms: f64, ttl: Option<u8>, bytes: Option<usize>) -> Outcome {
        Outcome::Reply { rtt_ms, ttl, bytes }
    }

    fn undelivered(reason: &str) -> Outcome {
        Outcome::Unreachable(reason.into())
    }

    fn echo_to(target: &str) -> Echo {
        Echo {
            target: target.parse().unwrap(),
            timeout: Duration::from_millis(800),
            payload: 56,
            ttl: None,
            source: None,
        }
    }

    /// Reads the output of an echo whose address plays no part in the case.
    fn parse_output(output: &str, replied: bool) -> Outcome {
        super::parse_output(output, replied, &echo_to("198.51.100.200"))
    }

    fn parse_v6(output: &str, target: &str) -> Outcome {
        super::parse_output(output, false, &echo_to(target))
    }

    #[test]
    fn linux_iputils() {
        let ok = "PING 192.168.1.1 (192.168.1.1) 56(84) bytes of data.\n\
                  64 bytes from 192.168.1.1: icmp_seq=1 ttl=64 time=0.412 ms\n\
                  \n\
                  --- 192.168.1.1 ping statistics ---\n\
                  1 packets transmitted, 1 received, 0% packet loss, time 0ms\n\
                  rtt min/avg/max/mdev = 0.412/0.412/0.412/0.000 ms\n";
        assert_eq!(parse_output(ok, true), reply(0.412, Some(64), Some(64)));

        let slow = "PING 8.8.8.8 (8.8.8.8) 1400(1428) bytes of data.\n\
                    1408 bytes from 8.8.8.8: icmp_seq=1 ttl=117 time=1024 ms\n";
        assert_eq!(
            parse_output(slow, true),
            reply(1024.0, Some(117), Some(1408))
        );

        let v6 = "PING ::1(::1) 56 data bytes\n\
                  64 bytes from ::1: icmp_seq=1 ttl=64 time=0.045 ms\n";
        assert_eq!(parse_output(v6, true), reply(0.045, Some(64), Some(64)));

        let timeout = "PING 10.255.255.1 (10.255.255.1) 56(84) bytes of data.\n\
                       \n\
                       --- 10.255.255.1 ping statistics ---\n\
                       1 packets transmitted, 0 received, 100% packet loss, time 0ms\n\n";
        assert_eq!(parse_output(timeout, false), Outcome::NoReply);

        // A payload too small to hold a timestamp: `ping` prints the reply with
        // no time in it. This is verbatim from a GitHub Linux runner, where it
        // used to be reported as "its output was not understood".
        let tiny = "PING 127.0.0.1 (127.0.0.1) 0(28) bytes of data.\n\
                    8 bytes from 127.0.0.1: icmp_seq=1 ttl=64\n\
                    \n--- 127.0.0.1 ping statistics ---\n\
                    1 packets transmitted, 1 received, 0% packet loss, time 0ms\n";
        assert_eq!(
            parse_output(tiny, true),
            Outcome::ReplyWithoutTime {
                ttl: Some(64),
                bytes: Some(8)
            }
        );
        let eight = "PING 127.0.0.1 (127.0.0.1) 8(36) bytes of data.\n\
                     16 bytes from 127.0.0.1: icmp_seq=1 ttl=64\n";
        assert_eq!(
            parse_output(eight, true),
            Outcome::ReplyWithoutTime {
                ttl: Some(64),
                bytes: Some(16)
            }
        );
        // A timed reply is still read as one, never through that path.
        let timed = "64 bytes from 127.0.0.1: icmp_seq=1 ttl=64 time=0.041 ms\n";
        assert_eq!(parse_output(timed, true), reply(0.041, Some(64), Some(64)));

        let unreachable = "PING 192.168.1.77 (192.168.1.77) 56(84) bytes of data.\n\
                           From 192.168.1.10 icmp_seq=1 Destination Host Unreachable\n\
                           \n\
                           --- 192.168.1.77 ping statistics ---\n\
                           1 packets transmitted, 0 received, +1 errors, 100% packet loss, time 0ms\n";
        assert_eq!(
            parse_output(unreachable, false),
            undelivered("host unreachable (reported by 192.168.1.10)")
        );

        let filtered = "PING 10.9.9.9 (10.9.9.9) 56(84) bytes of data.\n\
                        From 10.0.0.1 icmp_seq=1 Packet filtered\n";
        assert_eq!(
            parse_output(filtered, false),
            undelivered(
                "communication administratively prohibited (filtered) (reported by 10.0.0.1)"
            )
        );

        let ttl = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n\
                   From 10.0.0.1 icmp_seq=1 Time to live exceeded\n";
        assert_eq!(
            parse_output(ttl, false),
            undelivered("time to live exceeded in transit (reported by 10.0.0.1)")
        );

        let too_big = "PING 10.201.3.10 (10.201.3.10) 1400(1428) bytes of data.\n\
                       From 10.201.1.254 icmp_seq=1 Frag needed and DF set (mtu = 1400)\n";
        assert_eq!(
            parse_output(too_big, false),
            undelivered(
                "fragmentation needed but the don't-fragment bit is set; at most 1400 bytes \
                 pass there, 1372 of them data (reported by 10.201.1.254)"
            )
        );

        // A sentence nobody has seen stays as it is.
        let odd = "From 10.0.0.1 icmp_seq=1 Dest Unreachable, Bad Code: 77\n";
        assert_eq!(
            parse_output(odd, false),
            undelivered("Dest Unreachable, Bad Code: 77 (reported by 10.0.0.1)")
        );

        assert_eq!(
            parse_output("\nping: connect: Network is unreachable\n", false),
            Outcome::Local(
                io::ErrorKind::NetworkUnreachable,
                "Network is unreachable".into()
            )
        );
        assert_eq!(
            parse_output("ping: sendmsg: No route to host\n", false),
            Outcome::Local(io::ErrorKind::HostUnreachable, "No route to host".into())
        );

        let denied = "ping: socktype: SOCK_RAW\n\
                      ping: socket: Operation not permitted\n\
                      ping: => missing cap_net_raw+p capability or setuid?\n";
        assert_eq!(
            parse_output(denied, false),
            Outcome::Denied("Operation not permitted".into())
        );
    }

    /// Printed by iputils 20240117 on Ubuntu 24.04.
    #[test]
    fn what_linux_would_not_send_is_no_silence() {
        // The program was not refused its socket: a firewall of this machine drops the echo.
        assert_eq!(
            parse_output("/usr/bin/ping: sendmsg: Operation not permitted\n", false),
            Outcome::Local(
                io::ErrorKind::PermissionDenied,
                "Operation not permitted".into()
            )
        );
        let broadcast = "/usr/bin/ping: Do you want to ping broadcast? Then -b. If not, check \
                         your local firewall rules\n";
        assert_eq!(
            parse_output(broadcast, false),
            Outcome::Local(io::ErrorKind::PermissionDenied, "Permission denied".into())
        );
        let without_v6 = "/usr/bin/ping: socktype: SOCK_DGRAM\n\
                          /usr/bin/ping: socket: Address family not supported by protocol\n";
        assert_eq!(parse_v6(without_v6, "::1"), Outcome::FamilyMissing);
        let too_long = "PING 127.0.0.1 (127.0.0.1) 65508(65536) bytes of data.\n\
                        /usr/bin/ping: local error: message too long, mtu=65535\n\
                        \n\
                        --- 127.0.0.1 ping statistics ---\n\
                        1 packets transmitted, 0 received, +1 errors, 100% packet loss, time 0ms\n";
        assert_eq!(parse_output(too_long, false), Outcome::TooLarge);
    }

    #[test]
    fn the_first_line_with_a_chosen_source_is_nobodys_report() {
        // iputils 20240117, `ping -c 1 -I 127.0.0.1 192.0.2.1`, which nobody answered.
        let silent = "PING 192.0.2.1 (192.0.2.1) from 127.0.0.1 : 56(84) bytes of data.\n\
                      \n\
                      --- 192.0.2.1 ping statistics ---\n\
                      1 packets transmitted, 0 received, 100% packet loss, time 0ms\n";
        assert_eq!(parse_output(silent, false), Outcome::NoReply);
        let expired = "PING 192.0.2.1 (192.0.2.1) from 192.0.2.7 : 56(84) bytes of data.\n\
                       From 192.0.2.7 icmp_seq=1 Destination Host Unreachable\n";
        assert_eq!(
            parse_output(expired, false),
            undelivered("host unreachable (reported by 192.0.2.7)")
        );
    }

    #[test]
    fn linux_icmpv6_errors() {
        let said = |text: &str| {
            let output = format!(
                "PING fd77::9(fd77::9) 56 data bytes\n\
                 From fd77::1 icmp_seq=1 {text}\n"
            );
            parse_v6(&output, "fd77::9")
        };
        for (text, expected) in [
            (
                "Destination unreachable: No route",
                "no route to destination (reported by fd77::1)",
            ),
            (
                "Destination unreachable: Administratively prohibited",
                "communication administratively prohibited (filtered) (reported by fd77::1)",
            ),
            (
                "Destination unreachable: Address unreachable",
                "address unreachable (reported by fd77::1)",
            ),
            (
                "Time exceeded: Hop limit",
                "hop limit exceeded in transit (reported by fd77::1)",
            ),
            (
                "Packet too big: mtu=1400",
                "packet too big; at most 1400 bytes pass there, 1352 of them data \
                 (reported by fd77::1)",
            ),
        ] {
            assert_eq!(said(text), undelivered(expected));
        }
        // The target itself can be the one: a firewall on it that refuses echoes aloud.
        let by_target = "From fd77::9 icmp_seq=1 Destination unreachable: Port unreachable\n";
        assert_eq!(
            parse_v6(by_target, "fd77::9"),
            undelivered("port unreachable (reported by fd77::9)")
        );
    }

    #[test]
    fn busybox() {
        let ok = "PING 10.0.0.1 (10.0.0.1): 56 data bytes\n\
                  64 bytes from 10.0.0.1: seq=0 ttl=64 time=0.331 ms\n\
                  \n\
                  --- 10.0.0.1 ping statistics ---\n\
                  1 packets transmitted, 1 packets received, 0% packet loss\n\
                  round-trip min/avg/max = 0.331/0.331/0.331 ms\n";
        assert_eq!(parse_output(ok, true), reply(0.331, Some(64), Some(64)));
    }

    #[test]
    fn macos() {
        let ok = "PING 192.168.1.1 (192.168.1.1): 56 data bytes\n\
                  64 bytes from 192.168.1.1: icmp_seq=0 ttl=64 time=1.234 ms\n\
                  \n\
                  --- 192.168.1.1 ping statistics ---\n\
                  1 packets transmitted, 1 packets received, 0.0% packet loss\n\
                  round-trip min/avg/max/stddev = 1.234/1.234/1.234/0.000 ms\n";
        assert_eq!(parse_output(ok, true), reply(1.234, Some(64), Some(64)));

        let v6 = "PING6(56=40+8+8 bytes) ::1 --> ::1\n\
                  16 bytes from ::1, icmp_seq=0 hlim=64 time=0.058 ms\n\
                  \n\
                  --- ::1 ping6 statistics ---\n\
                  1 packets transmitted, 1 packets received, 0.0% packet loss\n\
                  round-trip min/avg/max/std-dev = 0.058/0.058/0.058/0.000 ms\n";
        assert_eq!(parse_output(v6, true), reply(0.058, Some(64), Some(16)));

        let timeout = "PING 10.255.255.1 (10.255.255.1): 56 data bytes\n\
                       \n\
                       --- 10.255.255.1 ping statistics ---\n\
                       1 packets transmitted, 0 packets received, 100.0% packet loss\n";
        assert_eq!(parse_output(timeout, false), Outcome::NoReply);

        let unreachable = "PING 192.168.1.77 (192.168.1.77): 56 data bytes\n\
                           92 bytes from 192.168.1.1: Destination Host Unreachable\n\
                           Vr HL TOS  Len   ID Flg  off TTL Pro  cks      Src      Dst\n\
                           \x204  5  00 5400 a1b2   0 0000  3f  01 5c1b 192.168.1.10  192.168.1.77 \n\
                           \n\
                           --- 192.168.1.77 ping statistics ---\n\
                           1 packets transmitted, 0 packets received, 100.0% packet loss\n";
        assert_eq!(
            parse_output(unreachable, false),
            undelivered("host unreachable (reported by 192.168.1.1)")
        );

        assert_eq!(
            parse_output(
                "PING 10.1.1.1 (10.1.1.1): 56 data bytes\nping: sendto: No route to host\n",
                false
            ),
            Outcome::Local(io::ErrorKind::HostUnreachable, "No route to host".into())
        );
    }

    #[test]
    fn windows_english() {
        let ok = "\r\nPinging 192.168.1.1 with 32 bytes of data:\r\n\
                  Reply from 192.168.1.1: bytes=32 time=1ms TTL=64\r\n\
                  \r\n\
                  Ping statistics for 192.168.1.1:\r\n\
                  \x20   Packets: Sent = 1, Received = 1, Lost = 0 (0% loss),\r\n\
                  Approximate round trip times in milli-seconds:\r\n\
                  \x20   Minimum = 1ms, Maximum = 1ms, Average = 1ms\r\n";
        assert_eq!(parse_output(ok, true), reply(1.0, Some(64), None));

        let fast = "\r\nPinging 127.0.0.1 with 32 bytes of data:\r\n\
                    Reply from 127.0.0.1: bytes=32 time<1ms TTL=128\r\n";
        assert_eq!(parse_output(fast, true), reply(1.0, Some(128), None));

        let v6 = "\r\nPinging ::1 with 32 bytes of data:\r\nReply from ::1: time<1ms \r\n";
        assert_eq!(parse_output(v6, true), reply(1.0, None, None));

        let timeout = "\r\nPinging 10.255.255.1 with 32 bytes of data:\r\n\
                       Request timed out.\r\n\
                       \r\n\
                       Ping statistics for 10.255.255.1:\r\n\
                       \x20   Packets: Sent = 1, Received = 0, Lost = 1 (100% loss),\r\n";
        assert_eq!(parse_output(timeout, false), Outcome::NoReply);

        // Windows exits with status 0 here: the "reply" is a router's ICMP error.
        let unreachable_host = "\r\nPinging 192.0.2.77 with 32 bytes of data:\r\n\
                                Reply from 192.0.2.10: Destination host unreachable.\r\n\
                                \r\n\
                                Ping statistics for 192.0.2.77:\r\n\
                                \x20   Packets: Sent = 1, Received = 1, Lost = 0 (0% loss),\r\n";
        assert_eq!(
            parse_output(unreachable_host, false),
            undelivered("host unreachable or prohibited (reported by 192.0.2.10)")
        );

        let expired = "\r\nPinging 8.8.8.8 with 32 bytes of data:\r\n\
                       Reply from 10.0.0.1: TTL expired in transit.\r\n";
        assert_eq!(
            parse_output(expired, false),
            undelivered("time to live exceeded in transit (reported by 10.0.0.1)")
        );
    }

    /// Printed by ping.exe of Windows Server 2025 (10.0.26100) towards a Linux router that was
    /// told what to answer.
    #[test]
    fn what_ping_exe_prints_for_an_error_is_told_in_the_words_of_the_other_ways() {
        let v4 = |line: &str| {
            let output = format!(
                "\r\nPinging 10.77.7.2 with 32 bytes of data:\r\n{line}\r\n\r\n\
                 Ping statistics for 10.77.7.2:\r\n\
                 \x20   Packets: Sent = 1, Received = 1, Lost = 0 (0% loss),\r\n"
            );
            parse_output(&output, false)
        };
        for (line, expected) in [
            (
                "Reply from 172.20.231.179: Destination net unreachable.",
                "network unreachable or prohibited (reported by 172.20.231.179)",
            ),
            (
                "Reply from 172.20.231.179: Destination protocol unreachable.",
                "protocol unreachable (reported by 172.20.231.179)",
            ),
            (
                "Reply from 172.20.231.179: Destination port unreachable.",
                "port unreachable (reported by 172.20.231.179)",
            ),
            (
                "Packet needs to be fragmented but DF set.",
                "fragmentation needed but the don't-fragment bit is set",
            ),
            (
                "Reply from 172.20.231.179: Invalid source route specified.",
                "source route failed (reported by 172.20.231.179)",
            ),
            (
                "Reply from 172.20.231.179: IP parameter problem.",
                "IP header parameter problem (reported by 172.20.231.179)",
            ),
        ] {
            assert_eq!(v4(line), undelivered(expected));
        }

        let v6 = |line: &str| {
            let output = format!(
                "\r\nPinging fd77:0:0:5::9 with 32 bytes of data:\r\n{line}\r\n\r\n\
                 Ping statistics for fd77:0:0:5::9:\r\n\
                 \x20   Packets: Sent = 1, Received = 0, Lost = 1 (100% loss),\r\n"
            );
            parse_v6(&output, "fd77:0:0:5::9")
        };
        for (line, expected) in [
            (
                "Destination net unreachable.",
                "no route to destination or prohibited",
            ),
            ("Destination host unreachable.", "address unreachable"),
            ("Destination port unreachable.", "port unreachable"),
            ("IP parameter problem.", "IPv6 header parameter problem"),
            // The router was fd77::1. The program names the target, so nobody is named here.
            (
                "Reply from fd77:0:0:5::9: TTL expired in transit.",
                "hop limit exceeded in transit",
            ),
        ] {
            assert_eq!(v6(line), undelivered(expected));
        }
    }

    /// Windows Server 2025, with a rule of its firewall against the echo, and for a router that
    /// said "packet too big" about 1400 bytes.
    #[test]
    fn a_bare_general_failure_is_no_silence() {
        let output = |target: &str| {
            format!(
                "\r\nPinging {target} with 32 bytes of data:\r\nGeneral failure.\r\n\r\n\
                 Ping statistics for {target}:\r\n\
                 \x20   Packets: Sent = 1, Received = 0, Lost = 1 (100% loss),\r\n"
            )
        };
        assert_eq!(
            parse_output(&output("10.77.0.1"), false),
            Outcome::NotSent("general failure".into())
        );
        assert_eq!(
            parse_v6(&output("fd77::1"), "fd77::1"),
            Outcome::NotSent("general failure".into())
        );
        // So much data may also have been too much for a network on the way: both are said.
        let large = Echo {
            payload: 1400,
            ..echo_to("fd77::1")
        };
        assert_eq!(
            super::parse_output(&output("fd77::1"), false, &large),
            undelivered(
                "packet too big for a network on the way, or not sent by this machine (Windows \
                 only says \"general failure\")"
            )
        );
    }

    #[test]
    fn a_sentence_in_another_language_is_passed_on_as_the_reason() {
        let german = "\r\nPing wird ausgeführt für fd77::1 mit 32 Bytes Daten:\r\n\
                      Allgemeiner Fehler.\r\n\
                      \r\n\
                      Ping-Statistik für fd77::1:\r\n\
                      \x20   Pakete: Gesendet = 1, Empfangen = 0, Verloren = 1\r\n";
        let told = |windows, after| {
            let timeout = Duration::from_millis(800);
            no_reply(windows, Duration::from_millis(after), timeout, german).to_string()
        };
        assert_eq!(
            told(true, 20),
            "destination unreachable: Allgemeiner Fehler"
        );
        // It waited: whatever the sentence says, it says that nobody answered.
        assert_eq!(told(true, 1300), "timed out waiting for a reply");
        // The programs of the other systems are not told to wait for longer.
        assert_eq!(told(false, 20), "timed out waiting for a reply");
        assert_eq!(
            unexplained("\r\n"),
            "the ping program ended without an answer and without a reason"
        );
    }

    /// Windows Server 2025, from a host that answers with more or less than it was sent.
    #[test]
    fn a_reply_of_another_size_is_told_with_its_own() {
        let more = "Reply from 10.78.200.1: bytes=232 (sent 32) time<1ms TTL=61\r\n";
        assert_eq!(parse_output(more, false), reply(1.0, Some(61), Some(240)));
        let less = "Reply from 10.78.200.2: bytes=16 (sent 32) time<1ms TTL=61\r\n";
        assert_eq!(parse_output(less, false), reply(1.0, Some(61), Some(24)));
    }

    #[test]
    fn a_reply_that_came_after_the_time_was_over_is_none() {
        let echo = echo_to("192.0.2.9");
        let after = Duration::from_millis(1400);
        let came = |rtt_ms| {
            let outcome = reply(rtt_ms, Some(64), None);
            concluded(outcome, &echo, "ping", after, "")
        };
        // 800 ms were asked for; the program was told to wait for longer.
        assert_eq!(came(800.0).unwrap().bytes, 64);
        assert!(matches!(came(801.0), Err(ProbeError::Timeout)));
    }

    #[test]
    fn what_windows_did_not_send_is_no_silence_in_any_language() {
        // Windows Server 2025, `ping -n 1 -S 127.0.0.1 192.0.2.1`; without a route the same.
        let english = "\r\nPinging 192.0.2.1 from 127.0.0.1 with 32 bytes of data:\r\n\
                       PING: transmit failed. General failure. \r\n\r\n\
                       Ping statistics for 192.0.2.1:\r\n\
                       \x20   Packets: Sent = 1, Received = 0, Lost = 1 (100% loss),\r\n";
        assert_eq!(
            parse_output(english, false),
            Outcome::NotSent("general failure".into())
        );
        assert_eq!(
            parse_output(
                "PING: Fehler bei der Übertragung. Allgemeiner Fehler.\r\n",
                false
            ),
            Outcome::NotSent("Fehler bei der Übertragung. Allgemeiner Fehler".into())
        );
        // French has a space before the colon, which may be lost in the code page.
        for space in [" ", "\u{a0}", "\u{fffd}"] {
            let french =
                format!("PING{space}: échec de la transmission. Défaillance générale.\r\n");
            assert_eq!(
                parse_output(&french, false),
                Outcome::NotSent("échec de la transmission. Défaillance générale".into())
            );
        }
        // Not that: the first line of the programs of the Unixes.
        let unix = "PING 192.0.2.1 (192.0.2.1): 56 data bytes\n";
        assert_eq!(parse_output(unix, false), Outcome::NoReply);
    }

    #[test]
    fn windows_in_other_languages() {
        let german = "\r\nPing wird ausgeführt für 192.168.1.1 mit 32 Bytes Daten:\r\n\
                      Antwort von 192.168.1.1: Bytes=32 Zeit=3ms TTL=64\r\n\
                      \r\n\
                      Ping-Statistik für 192.168.1.1:\r\n\
                      \x20   Pakete: Gesendet = 1, Empfangen = 1, Verloren = 0\r\n\
                      \x20   (0% Verlust),\r\n\
                      Ca. Zeitangaben in Millisek.:\r\n\
                      \x20   Minimum = 3ms, Maximum = 3ms, Mittelwert = 3ms\r\n";
        assert_eq!(parse_output(german, true), reply(3.0, Some(64), None));

        let german_timeout = "\r\nPing wird ausgeführt für 10.255.255.1 mit 32 Bytes Daten:\r\n\
                              Zeitüberschreitung der Anforderung.\r\n\
                              \r\n\
                              Ping-Statistik für 10.255.255.1:\r\n\
                              \x20   Pakete: Gesendet = 1, Empfangen = 0, Verloren = 1\r\n\
                              \x20   (100% Verlust),\r\n";
        assert_eq!(parse_output(german_timeout, false), Outcome::NoReply);

        let german_unreachable = "\r\nPing wird ausgeführt für 192.168.1.77 mit 32 Bytes Daten:\r\n\
                                  Antwort von 192.168.1.10: Zielhost nicht erreichbar.\r\n";
        assert_eq!(
            parse_output(german_unreachable, false),
            undelivered("Zielhost nicht erreichbar (reported by 192.168.1.10)")
        );

        // French puts a space before the colon and inside the duration.
        let french = "\r\nEnvoi d'une requête 'Ping'  192.168.1.1 avec 32 octets de données :\r\n\
                      Réponse de 192.168.1.1 : octets=32 temps=12 ms TTL=64\r\n";
        assert_eq!(parse_output(french, true), reply(12.0, Some(64), None));
        let french_fast = "Réponse de 192.168.1.1 : octets=32 temps<1ms TTL=64\r\n";
        assert_eq!(parse_output(french_fast, true), reply(1.0, Some(64), None));

        let russian = "\r\nОбмен пакетами с 192.168.1.1 по с 32 байтами данных:\r\n\
                       Ответ от 192.168.1.1: число байт=32 время=2мс TTL=64\r\n";
        assert_eq!(parse_output(russian, true), reply(2.0, Some(64), None));

        // The same line after a lossy decode of the OEM code page: only ASCII survives.
        let garbled = "\r\n����� �������� � 192.168.1.1 �� � 32 ������� ������:\r\n\
                       ����� �� 192.168.1.1: ����� ����=32 �����=2�� TTL=64\r\n";
        assert_eq!(parse_output(garbled, true), reply(2.0, Some(64), None));

        let japanese = "\r\n192.168.1.1 に ping を送信しています 32 バイトのデータ:\r\n\
                        192.168.1.1 からの応答: バイト数 =32 時間 =1ms TTL=64\r\n";
        assert_eq!(parse_output(japanese, true), reply(1.0, Some(64), None));

        let chinese = "\r\n正在 Ping 192.168.1.1 具有 32 字节的数据:\r\n\
                       来自 192.168.1.1 的回复: 字节=32 时间<1ms TTL=64\r\n";
        assert_eq!(parse_output(chinese, true), reply(1.0, Some(64), None));

        let spanish_decimal_comma = "64 bytes desde 10.0.0.1: icmp_seq=1 ttl=64 tiempo=0,512 ms\n";
        assert_eq!(
            parse_output(spanish_decimal_comma, true),
            reply(0.512, Some(64), None)
        );
    }

    #[test]
    fn statistics_alone_are_not_a_reply() {
        // No reply line: the summary's "= 3ms" values must not be taken for one.
        let only_summary = "    Packets: Sent = 1, Received = 0, Lost = 1 (100% loss),\r\n";
        assert_eq!(parse_output(only_summary, false), Outcome::NoReply);
        assert_eq!(parse_output("", false), Outcome::NoReply);
        assert_eq!(parse_output("\n\n\n", true), Outcome::NoReply);
    }

    #[test]
    fn a_reply_per_exit_status_with_unknown_output_is_flagged() {
        // Exit status 0 on Unix means "answered"; a reply must not be invented from it.
        let odd = "PONG from 10.0.0.1 in a format nobody has seen\n";
        assert_eq!(
            parse_output(odd, true),
            Outcome::Unrecognized("PONG from 10.0.0.1 in a format nobody has seen".into())
        );
        assert_eq!(parse_output(odd, false), Outcome::NoReply);
    }

    #[test]
    fn command_lines_pass_the_address_as_a_plain_argument() {
        let (program, args) = command_line(&echo_to("192.0.2.9"));
        assert!(program.starts_with("ping"));
        assert_eq!(args.last().map(String::as_str), Some("192.0.2.9"));
        assert!(args.contains(&"56".to_owned()));
        if cfg!(target_os = "linux") {
            assert_eq!(
                args,
                ["-n", "-c", "1", "-W", "1", "-s", "56", "-4", "192.0.2.9"]
            );
            let (_, v6) = command_line(&Echo {
                timeout: Duration::from_millis(2500),
                payload: 0,
                ..echo_to("2001:db8::1")
            });
            assert_eq!(
                v6,
                ["-n", "-c", "1", "-W", "3", "-s", "0", "-6", "2001:db8::1"]
            );
        }
    }

    #[test]
    fn a_chosen_time_to_live_and_source_are_handed_to_the_program() {
        let (_, args) = command_line(&Echo {
            ttl: Some(3),
            source: Some("192.0.2.7".parse().unwrap()),
            ..echo_to("192.0.2.9")
        });
        let expected: &[&str] = if cfg!(windows) {
            &["-4", "-i", "3", "-S", "192.0.2.7", "192.0.2.9"]
        } else if cfg!(target_os = "linux") {
            &["-4", "-t", "3", "-I", "192.0.2.7", "192.0.2.9"]
        } else {
            return;
        };
        assert_eq!(args[args.len() - expected.len()..], *expected);
    }

    #[test]
    fn the_program_of_windows_is_told_to_wait_for_longer_than_whoever_asked() {
        if !cfg!(windows) {
            return;
        }
        // Left with 800 ms it gives up after anything between nothing and 500.
        let (_, args) = command_line(&echo_to("192.0.2.9"));
        let wait = args.iter().position(|arg| arg == "-w").unwrap() + 1;
        assert!(args[wait].parse::<u32>().unwrap() > 800 + 1000, "{args:?}");
    }

    #[test]
    fn when_no_way_is_left_a_person_is_told_what_helps_on_this_system() {
        let error = no_way_left("windows", "ping", LastWay::Missing);
        assert_eq!(
            error.to_string(),
            "not supported: this program may not send echo requests itself, and the system's \
             `ping` program was not found. Look whether the System32 folder of Windows is in the \
             PATH this program was started with and still holds ping.exe, or start this program \
             as an administrator"
        );
        let blocked = io::Error::other("This program is blocked by group policy.");
        let error = no_way_left("windows", "ping", LastWay::MayNotStart(&blocked));
        assert_eq!(
            error.to_string(),
            "not supported: this program may not send echo requests itself, and the system's \
             `ping` program could not be started (This program is blocked by group policy.). Have \
             ping.exe in the System32 folder of Windows allowed on this machine, or start this \
             program as an administrator"
        );
        // Nothing of another system's: `sysctl` is no help on Windows, nor System32 on Linux.
        let error = no_way_left("linux", "ping", LastWay::Missing).to_string();
        assert!(error.contains("iputils-ping"), "{error}");
        assert!(error.contains("net.ipv4.ping_group_range"), "{error}");
        assert!(!error.contains("Windows"), "{error}");
        let error = no_way_left(
            "linux",
            "ping",
            LastWay::MayNotSend("Operation not permitted"),
        );
        assert!(matches!(error, ProbeError::Unsupported(_)), "{error:?}");
        assert!(error.to_string().contains("CAP_NET_RAW"), "{error}");
    }

    #[test]
    fn a_program_that_was_forbidden_is_told_from_one_there_was_no_memory_for() {
        assert!(is_forbidden(&io::ErrorKind::PermissionDenied.into()));
        assert!(!is_forbidden(&io::ErrorKind::OutOfMemory.into()));
        if cfg!(windows) {
            assert!(is_forbidden(&io::Error::from_raw_os_error(1260)));
        }
    }
}
