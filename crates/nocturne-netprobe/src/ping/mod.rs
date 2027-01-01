//! ICMP echo ("ping") with whatever this machine allows: unprivileged ICMP datagram sockets, raw
//! sockets, the echo call of Windows (its "ICMP helper"), or, when all of these are closed to
//! this process, the operating system's `ping` program.
//!
//! Whoever asks for an echo gets the same answer whichever of them sent it. What no way can send
//! is refused here, before any of them is asked; and each of them brings what it is told into the
//! same kinds of failure, the same words and the same meaning of a round trip. Only
//! [`Pinger::method`] says which one it is.

// Read and tested on every system, but only Windows gives such answers.
#[cfg_attr(not(windows), allow(dead_code))]
mod answer;
mod helper;
pub(crate) mod icmp;
mod route;
mod socket;
mod system;

use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinSet;

use self::icmp::Family;
use self::socket::{RawEndpoint, SocketKind};
use self::system::SystemPing;
use crate::util::{round3, summarize};
use crate::{ProbeError, dns};

/// How echo requests are sent on this machine.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Unprivileged ICMP datagram sockets (Linux with `ping_group_range`, macOS).
    IcmpDatagram,
    /// Raw ICMP sockets (root, `CAP_NET_RAW`, Administrator).
    IcmpRaw,
    /// The echo call of Windows, which asks for no rights.
    IcmpHelper,
    /// The operating system's `ping` program, one process per echo.
    SystemCommand,
}

impl Method {
    /// The ways that need no program, the best first.
    ///
    /// On Windows its own call comes first also for an administrator: the firewall Windows is
    /// delivered with lets replies through to a raw socket, but no error of a router, so that
    /// "host unreachable" would be silence there.
    fn preferred(windows: bool) -> &'static [Method] {
        if windows {
            &[Method::IcmpHelper, Method::IcmpRaw]
        } else {
            &[Method::IcmpDatagram, Method::IcmpRaw]
        }
    }

    /// The best way that `allowed` says this process may use. The program needs no permission
    /// of ours, so it is never asked about.
    fn detect(windows: bool, mut allowed: impl FnMut(Method) -> bool) -> Method {
        Method::preferred(windows)
            .iter()
            .copied()
            .find(|way| allowed(*way))
            .unwrap_or(Method::SystemCommand)
    }

    /// The ways an echo is tried one after the other before the `ping` program: this one, and
    /// those that are left when it turns out to be closed.
    fn before_the_program(self, windows: bool) -> impl Iterator<Item = Method> {
        Method::preferred(windows)
            .iter()
            .copied()
            .skip_while(move |way| *way != self)
    }
}

/// Asks one way after the other until one is open to this process. `None`: none of them is.
async fn first_open<Asked>(
    ways: impl Iterator<Item = Method>,
    mut ask: impl FnMut(Method) -> Asked,
) -> Option<Result<PingReply, EchoError>>
where
    Asked: Future<Output = Result<PingReply, EchoError>>,
{
    for way in ways {
        match ask(way).await {
            Err(EchoError::Denied) => {}
            answered => return Some(answered),
        }
    }
    None
}

/// What one way could only half tell, settled by `program`: its reply shows that there was one.
/// Anything else it says is no more than is known already.
async fn settled(
    unclear: ProbeError,
    program: impl Future<Output = Result<PingReply, ProbeError>>,
) -> Result<PingReply, ProbeError> {
    program.await.map_err(|_| unclear)
}

/// Options of [`Pinger::echo`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct EchoOptions {
    /// How long the echo waits for its reply.
    pub timeout_ms: u64,
    /// Data bytes of the request.
    pub payload: usize,
    /// Time to live (hop limit) of the request, 1 to 255; `None`: the system's own.
    pub ttl: Option<u8>,
    /// The address of this machine the request is sent from; `None`: the system chooses.
    pub source: Option<IpAddr>,
}

impl Default for EchoOptions {
    fn default() -> Self {
        EchoOptions {
            timeout_ms: 1000,
            payload: 56,
            ttl: None,
            source: None,
        }
    }
}

/// One echo as every way of sending is asked for it.
#[derive(Clone, Copy, Debug)]
struct Echo {
    target: IpAddr,
    timeout: Duration,
    /// Data bytes.
    payload: usize,
    ttl: Option<u8>,
    source: Option<IpAddr>,
}

impl Echo {
    /// Refuses what cannot be sent. Left to themselves the ways would differ: one is refused by
    /// the system, one waits for an answer that cannot come, one prints how it is used.
    fn check(&self) -> Result<(), ProbeError> {
        check_payload(self.payload)?;
        if self.ttl == Some(0) {
            return Err(ProbeError::invalid(
                "an echo with a time to live of 0 does not leave this machine; use 1 to 255",
            ));
        }
        if self.target.is_unspecified() || self.target == IpAddr::V4(Ipv4Addr::BROADCAST) {
            return Err(ProbeError::invalid(format!(
                "{} is not the address of a host, so no echo can be sent to it",
                self.target
            )));
        }
        let Some(source) = self.source else {
            return Ok(());
        };
        if source.is_ipv4() != self.target.is_ipv4() {
            return Err(ProbeError::invalid(format!(
                "an echo to {} cannot be sent from {source}: one is an IPv4 address and the \
                 other an IPv6 address",
                self.target
            )));
        }
        route::way_out(self.target, Some(source))
    }
}

fn check_payload(payload: usize) -> Result<(), ProbeError> {
    if payload > icmp::MAX_PAYLOAD {
        return Err(ProbeError::invalid(format!(
            "a ping payload of {payload} bytes is too large; the maximum is {} bytes",
            icmp::MAX_PAYLOAD
        )));
    }
    Ok(())
}

/// Why one way of sending did not bring a reply.
#[derive(Debug)]
enum EchoError {
    /// This way is closed to this process; another one may still work.
    Denied,
    /// The echo was not sent, for this reason; or it was, and a reply came that this way cannot
    /// take. Windows has one number for both, its `ping` program can tell them apart.
    Unclear(ProbeError),
    Probe(ProbeError),
}

impl From<ProbeError> for EchoError {
    fn from(error: ProbeError) -> Self {
        EchoError::Probe(error)
    }
}

/// "host unreachable (reported by 10.0.0.1)"
fn reported_by(reason: &str, from: Option<IpAddr>) -> String {
    match from {
        Some(from) => format!("{reason} (reported by {from})"),
        None => reason.to_owned(),
    }
}

/// Sends echo requests. Cheap to clone; safe to use from many tasks at once.
#[derive(Clone)]
pub struct Pinger {
    inner: Arc<Inner>,
}

struct Inner {
    method: Method,
    raw_v4: Mutex<Option<Arc<RawEndpoint>>>,
    raw_v6: Mutex<Option<Arc<RawEndpoint>>>,
    system: SystemPing,
}

impl Pinger {
    /// Detects the best available method once: the echo call of Windows; elsewhere unprivileged
    /// ICMP datagram sockets, then raw sockets; otherwise the operating system's `ping` program.
    pub fn new() -> Pinger {
        let opens =
            |kind| socket::open(kind, Family::V4).is_ok() || socket::open(kind, Family::V6).is_ok();
        Pinger::with_method(Method::detect(cfg!(windows), |way| match way {
            Method::IcmpDatagram => opens(SocketKind::Datagram),
            Method::IcmpRaw => opens(SocketKind::Raw),
            Method::IcmpHelper => helper::opens(),
            Method::SystemCommand => true,
        }))
    }

    /// A pinger that uses `method` without probing for it — to compare methods, or to force the
    /// system command. A method this process may not use, or this system does not have, hands
    /// each echo to the next one, exactly as with [`Pinger::new`].
    pub fn with_method(method: Method) -> Pinger {
        Pinger {
            inner: Arc::new(Inner {
                method,
                raw_v4: Mutex::new(None),
                raw_v6: Mutex::new(None),
                system: SystemPing::new(),
            }),
        }
    }

    pub fn method(&self) -> Method {
        self.inner.method
    }

    /// One echo request to `target` carrying `payload` data bytes; [`Pinger::echo`] also lets the
    /// time to live and the source address be chosen.
    pub async fn ping_once(
        &self,
        target: IpAddr,
        timeout: Duration,
        payload: usize,
    ) -> Result<PingReply, ProbeError> {
        self.send(Echo {
            target,
            timeout,
            payload,
            ttl: None,
            source: None,
        })
        .await
    }

    /// One echo request to `target`.
    ///
    /// `Ok` on an echo reply. Errors: [`ProbeError::Timeout`] when nothing came back in time,
    /// [`ProbeError::Unreachable`] with the ICMP reason (and the router that reported it) when
    /// the network said the target cannot be reached, anything else for local failures.
    pub async fn echo(
        &self,
        target: IpAddr,
        options: &EchoOptions,
    ) -> Result<PingReply, ProbeError> {
        self.send(Echo {
            target,
            timeout: Duration::from_millis(options.timeout_ms),
            payload: options.payload,
            ttl: options.ttl,
            // "From any address" is the system's choice.
            source: options.source.filter(|source| !source.is_unspecified()),
        })
        .await
    }

    async fn send(&self, echo: Echo) -> Result<PingReply, ProbeError> {
        echo.check()?;
        let started = Instant::now();
        let ways = self.inner.method.before_the_program(cfg!(windows));
        let echo = &echo;
        let answered = first_open(ways, |way| async move {
            match way {
                Method::IcmpDatagram => socket::echo_datagram(echo).await,
                Method::IcmpRaw => self.echo_raw(echo).await,
                Method::IcmpHelper => helper::echo(echo).await,
                Method::SystemCommand => Err(EchoError::Denied),
            }
        })
        .await;
        match answered {
            Some(Ok(reply)) => Ok(reply),
            Some(Err(EchoError::Probe(error))) => Err(error),
            Some(Err(EchoError::Unclear(error))) => {
                // Known at once as a rule, so this is as good as all of the time.
                let left = Echo {
                    timeout: echo.timeout.saturating_sub(started.elapsed()),
                    ..*echo
                };
                settled(error, self.inner.system.echo(&left)).await
            }
            Some(Err(EchoError::Denied)) | None => self.inner.system.echo(echo).await,
        }
    }

    async fn echo_raw(&self, echo: &Echo) -> Result<PingReply, EchoError> {
        let family = Family::of(echo.target);
        let endpoint = if echo.ttl.is_none() && echo.source.is_none() {
            self.shared_raw_endpoint(family)?
        } else {
            Arc::new(RawEndpoint::open(family, echo.ttl, echo.source)?)
        };
        endpoint.echo(echo).await.map_err(EchoError::Probe)
    }

    /// The shared raw socket for `family`, opened on first use and reopened if it died.
    fn shared_raw_endpoint(&self, family: Family) -> Result<Arc<RawEndpoint>, EchoError> {
        let slot = match family {
            Family::V4 => &self.inner.raw_v4,
            Family::V6 => &self.inner.raw_v6,
        };
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(endpoint) = slot.as_ref().filter(|endpoint| endpoint.is_alive()) {
            return Ok(endpoint.clone());
        }
        let endpoint = Arc::new(RawEndpoint::open(family, None, None)?);
        *slot = Some(endpoint.clone());
        Ok(endpoint)
    }
}

impl Default for Pinger {
    fn default() -> Self {
        Pinger::new()
    }
}

impl std::fmt::Debug for Pinger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pinger")
            .field("method", &self.inner.method)
            .finish()
    }
}

/// An echo reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PingReply {
    /// Round-trip time, from the moment the request was handed to the system until its reply was
    /// in. Windows itself counts whole milliseconds and cuts the rest off: its echo call is timed
    /// here as well and never reported longer than that count allows; of its `ping` program there
    /// is only the count, where `time<1ms` is reported as 1.0.
    pub rtt_ms: f64,
    /// TTL / hop limit of the reply, when the platform reveals it.
    pub ttl: Option<u8>,
    /// Size of the ICMP reply: 8 header bytes plus the echoed data.
    pub bytes: usize,
}

/// Options of [`ping`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct PingOptions {
    /// Number of echo requests.
    pub count: u32,
    /// Time between the start of consecutive echoes.
    pub interval_ms: u64,
    /// How long each echo waits for its reply.
    pub timeout_ms: u64,
    /// Data bytes per echo.
    pub payload: usize,
}

impl Default for PingOptions {
    fn default() -> Self {
        PingOptions {
            count: 4,
            interval_ms: 1000,
            timeout_ms: 1000,
            payload: 56,
        }
    }
}

/// The outcome of one echo of a [`ping`] run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PingEcho {
    /// 1 for the first echo.
    pub seq: u32,
    pub rtt_ms: Option<f64>,
    pub ttl: Option<u8>,
    /// Why there was no reply (`None` on success).
    pub error: Option<String>,
}

/// The result of a [`ping`] run.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PingReport {
    /// The host as it was given.
    pub target: String,
    /// The address that was pinged.
    pub address: String,
    pub method: Method,
    pub sent: u32,
    pub received: u32,
    pub loss_pct: f64,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
    /// Population standard deviation of the round-trip times (what `ping` prints as mdev / stddev).
    pub stddev_ms: Option<f64>,
    /// One entry per echo, in sequence order.
    pub echoes: Vec<PingEcho>,
}

/// The most echoes one [`ping`] run may send.
const MAX_COUNT: u32 = 100_000;

/// Resolves `host`, sends `count` echoes `interval_ms` apart and reports.
///
/// Each echo is also sent to `progress` as it completes. A run in which nothing could be sent
/// at all (no permission, no `ping` program, …) is an error rather than a report of 100 % loss.
pub async fn ping(
    pinger: &Pinger,
    host: &str,
    options: &PingOptions,
    progress: Option<UnboundedSender<PingEcho>>,
) -> Result<PingReport, ProbeError> {
    if options.count == 0 || options.count > MAX_COUNT {
        return Err(ProbeError::invalid(format!(
            "the ping count must be between 1 and {MAX_COUNT}, not {}",
            options.count
        )));
    }
    if options.timeout_ms == 0 {
        return Err(ProbeError::invalid(
            "the ping timeout must be at least 1 ms",
        ));
    }
    check_payload(options.payload)?;
    let address = dns::resolve_one(host).await?;
    let timeout = Duration::from_millis(options.timeout_ms);
    let interval = Duration::from_millis(options.interval_ms);
    let payload = options.payload;

    let mut results: Vec<Option<Result<PingReply, ProbeError>>> =
        (0..options.count).map(|_| None).collect();
    let mut record = |index: usize, result: Result<PingReply, ProbeError>| {
        if let Some(progress) = &progress {
            // The receiver going away only means nobody is watching any more.
            let _ = progress.send(echo_of(index, &result));
        }
        results[index] = Some(result);
    };

    // Echoes run as tasks so that a slow reply does not delay the next request; dropping the
    // set (when this future is dropped) aborts them.
    let mut echoes = JoinSet::new();
    let started = Instant::now();
    for index in 0..options.count as usize {
        let due = tokio::time::Instant::from_std(started + interval * index as u32);
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(due) => break,
                Some(finished) = echoes.join_next() => {
                    let (index, result) = finished.map_err(task_failure)?;
                    record(index, result);
                }
            }
        }
        let pinger = pinger.clone();
        echoes.spawn(async move { (index, pinger.ping_once(address, timeout, payload).await) });
    }
    while let Some(finished) = echoes.join_next().await {
        let (index, result) = finished.map_err(task_failure)?;
        record(index, result);
    }

    let results: Vec<Result<PingReply, ProbeError>> = results
        .into_iter()
        .map(|result| result.expect("every echo task reports once"))
        .collect();
    let rtts: Vec<f64> = results
        .iter()
        .filter_map(|result| result.as_ref().ok().map(|reply| reply.rtt_ms))
        .collect();
    if rtts.is_empty()
        && results
            .iter()
            .all(|result| matches!(result, Err(e) if is_local(e)))
    {
        let first = results.into_iter().next().expect("count is at least 1");
        return Err(first.expect_err("no echo succeeded"));
    }

    let sent = options.count;
    let received = rtts.len() as u32;
    let summary = summarize(&rtts);
    Ok(PingReport {
        target: host.trim().to_owned(),
        address: address.to_string(),
        method: pinger.method(),
        sent,
        received,
        loss_pct: round3(f64::from(sent - received) * 100.0 / f64::from(sent)),
        min_ms: summary.map(|s| s.min),
        avg_ms: summary.map(|s| s.avg),
        max_ms: summary.map(|s| s.max),
        stddev_ms: summary.map(|s| s.stddev),
        echoes: results
            .iter()
            .enumerate()
            .map(|(index, result)| echo_of(index, result))
            .collect(),
    })
}

fn echo_of(index: usize, result: &Result<PingReply, ProbeError>) -> PingEcho {
    PingEcho {
        seq: index as u32 + 1,
        rtt_ms: result.as_ref().ok().map(|reply| reply.rtt_ms),
        ttl: result.as_ref().ok().and_then(|reply| reply.ttl),
        error: result.as_ref().err().map(ToString::to_string),
    }
}

/// `true` for failures of this machine rather than answers (or silence) from the network.
fn is_local(error: &ProbeError) -> bool {
    !matches!(
        error,
        ProbeError::Timeout | ProbeError::Unreachable(_) | ProbeError::Refused
    )
}

fn task_failure(error: tokio::task::JoinError) -> ProbeError {
    ProbeError::Io(std::io::Error::other(format!(
        "a ping task failed: {error}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn options_default_and_deserialize_partially() {
        let options = PingOptions::default();
        assert_eq!(
            (
                options.count,
                options.interval_ms,
                options.timeout_ms,
                options.payload
            ),
            (4, 1000, 1000, 56)
        );
        let partial: PingOptions = serde_json::from_str(r#"{"count": 2}"#).unwrap();
        assert_eq!(
            partial,
            PingOptions {
                count: 2,
                ..PingOptions::default()
            }
        );
    }

    #[test]
    fn method_serializes_as_snake_case() {
        assert_eq!(
            serde_json::to_string(&Method::IcmpDatagram).unwrap(),
            r#""icmp_datagram""#
        );
        assert_eq!(
            serde_json::to_string(&Method::IcmpRaw).unwrap(),
            r#""icmp_raw""#
        );
        assert_eq!(
            serde_json::to_string(&Method::IcmpHelper).unwrap(),
            r#""icmp_helper""#
        );
        assert_eq!(
            serde_json::to_string(&Method::SystemCommand).unwrap(),
            r#""system_command""#
        );
    }

    #[test]
    fn windows_is_asked_itself_before_a_raw_socket_and_its_program_only_when_both_are_closed() {
        use Method::*;
        let every = |_| true;
        let none = |_| false;
        assert_eq!(Method::detect(true, every), IcmpHelper);
        assert_eq!(Method::detect(true, |way| way != IcmpHelper), IcmpRaw);
        assert_eq!(Method::detect(true, none), SystemCommand);
        // Everywhere else a datagram socket is the one that needs no rights.
        assert_eq!(Method::detect(false, every), IcmpDatagram);
        assert_eq!(Method::detect(false, |way| way != IcmpDatagram), IcmpRaw);
        assert_eq!(Method::detect(false, none), SystemCommand);

        let ways =
            |first: Method, windows| -> Vec<Method> { first.before_the_program(windows).collect() };
        assert_eq!(ways(IcmpHelper, true), [IcmpHelper, IcmpRaw]);
        assert_eq!(ways(IcmpRaw, true), [IcmpRaw]);
        assert_eq!(ways(SystemCommand, true), []);
        assert_eq!(ways(IcmpDatagram, false), [IcmpDatagram, IcmpRaw]);
        assert_eq!(ways(IcmpRaw, false), [IcmpRaw]);
        assert_eq!(ways(SystemCommand, false), []);
        // Not to be had there: the program at once.
        assert_eq!(ways(IcmpHelper, false), []);
        assert_eq!(ways(IcmpDatagram, true), []);
    }

    #[tokio::test]
    async fn a_way_that_is_closed_hands_the_echo_on_and_an_answer_ends_the_search() {
        let reply = PingReply {
            rtt_ms: 0.5,
            ttl: Some(64),
            bytes: 64,
        };
        let ask = async |answers: &[Result<PingReply, EchoError>]| {
            let asked = std::cell::RefCell::new(Vec::new());
            let ways = [Method::IcmpHelper, Method::IcmpRaw];
            let result = first_open(ways.into_iter(), |way| {
                asked.borrow_mut().push(way);
                let answer = match &answers[asked.borrow().len() - 1] {
                    Ok(reply) => Ok(reply.clone()),
                    Err(EchoError::Denied) => Err(EchoError::Denied),
                    Err(_) => Err(ProbeError::Timeout.into()),
                };
                async move { answer }
            })
            .await;
            (result, asked.into_inner())
        };

        let (result, asked) = ask(&[Err(EchoError::Denied), Ok(reply.clone())]).await;
        assert_eq!(result.unwrap().unwrap(), reply);
        assert_eq!(asked, [Method::IcmpHelper, Method::IcmpRaw]);

        // Silence is an answer: asking again another way would double every waiting time.
        let (result, asked) = ask(&[Err(ProbeError::Timeout.into()), Ok(reply)]).await;
        assert!(matches!(
            result,
            Some(Err(EchoError::Probe(ProbeError::Timeout)))
        ));
        assert_eq!(asked, [Method::IcmpHelper]);

        let (result, asked) = ask(&[Err(EchoError::Denied), Err(EchoError::Denied)]).await;
        assert!(result.is_none(), "{result:?}");
        assert_eq!(asked.len(), 2);
    }

    #[tokio::test]
    async fn a_reply_windows_calls_a_failure_is_still_a_reply() {
        let refused = || ProbeError::Permission("general failure".into());
        let reply = PingReply {
            rtt_ms: 1.0,
            ttl: Some(61),
            bytes: 240,
        };
        let answered = settled(refused(), async { Ok(reply.clone()) }).await;
        assert_eq!(answered.unwrap(), reply);
        // The program knows no more, or is not there to be asked: what is known already stays.
        for no_help in [ProbeError::Timeout, ProbeError::unsupported("no program")] {
            let answered = settled(refused(), async { Err(no_help) }).await;
            assert_eq!(
                answered.unwrap_err().to_string(),
                refused().to_string(),
                "the reason of the way that was asked first"
            );
        }
    }

    #[tokio::test]
    async fn what_no_way_can_send_is_refused_in_the_same_words_by_all_of_them() {
        let options = EchoOptions::default();
        let from = |source: &str| EchoOptions {
            source: Some(source.parse().unwrap()),
            ..EchoOptions::default()
        };
        let cases = [
            (
                "127.0.0.1",
                EchoOptions {
                    ttl: Some(0),
                    ..options.clone()
                },
                "an echo with a time to live of 0 does not leave this machine; use 1 to 255"
                    .to_owned(),
            ),
            (
                "127.0.0.1",
                EchoOptions {
                    payload: icmp::MAX_PAYLOAD + 1,
                    ..options.clone()
                },
                format!(
                    "a ping payload of {} bytes is too large; the maximum is {} bytes",
                    icmp::MAX_PAYLOAD + 1,
                    icmp::MAX_PAYLOAD
                ),
            ),
            (
                "0.0.0.0",
                options.clone(),
                "0.0.0.0 is not the address of a host, so no echo can be sent to it".to_owned(),
            ),
            (
                "::",
                options.clone(),
                ":: is not the address of a host, so no echo can be sent to it".to_owned(),
            ),
            (
                "255.255.255.255",
                options.clone(),
                "255.255.255.255 is not the address of a host, so no echo can be sent to it"
                    .to_owned(),
            ),
            (
                "127.0.0.1",
                from("::1"),
                "an echo to 127.0.0.1 cannot be sent from ::1: one is an IPv4 address and the \
                 other an IPv6 address"
                    .to_owned(),
            ),
            (
                "127.0.0.1",
                from("192.0.2.77"),
                "192.0.2.77 is not an address of this machine, so no echo can be sent from it"
                    .to_owned(),
            ),
        ];
        for method in [
            Method::IcmpDatagram,
            Method::IcmpRaw,
            Method::IcmpHelper,
            Method::SystemCommand,
        ] {
            let pinger = Pinger::with_method(method);
            for (target, options, expected) in &cases {
                let error = pinger
                    .echo(target.parse().unwrap(), options)
                    .await
                    .unwrap_err();
                let ProbeError::Invalid(said) = &error else {
                    panic!("{method:?}, {target}, {options:?}: {error:?}");
                };
                assert_eq!(said, expected, "{method:?}");
            }
        }
    }

    #[tokio::test]
    async fn from_any_address_leaves_the_source_to_the_system() {
        let options = EchoOptions {
            source: Some("::".parse().unwrap()),
            ..EchoOptions::default()
        };
        // Whether this machine may send echoes or not, nothing is wrong with what was asked.
        let result = Pinger::new()
            .echo("127.0.0.1".parse().unwrap(), &options)
            .await;
        assert!(!matches!(result, Err(ProbeError::Invalid(_))), "{result:?}");
    }

    #[test]
    fn echo_options_default_to_what_the_system_would_choose() {
        let options: EchoOptions = serde_json::from_str(r#"{"ttl": 1}"#).unwrap();
        assert_eq!(
            options,
            EchoOptions {
                timeout_ms: 1000,
                payload: 56,
                ttl: Some(1),
                source: None,
            }
        );
    }

    #[test]
    fn echo_entries_describe_success_and_failure() {
        let ok = Ok(PingReply {
            rtt_ms: 1.25,
            ttl: Some(64),
            bytes: 64,
        });
        assert_eq!(
            echo_of(0, &ok),
            PingEcho {
                seq: 1,
                rtt_ms: Some(1.25),
                ttl: Some(64),
                error: None
            }
        );
        let failed = Err(ProbeError::Unreachable(
            "host unreachable (reported by 10.0.0.1)".into(),
        ));
        assert_eq!(
            echo_of(2, &failed),
            PingEcho {
                seq: 3,
                rtt_ms: None,
                ttl: None,
                error: Some(
                    "destination unreachable: host unreachable (reported by 10.0.0.1)".into()
                ),
            }
        );
    }

    #[tokio::test]
    async fn invalid_options_are_rejected_with_the_reason() {
        let pinger = Pinger::with_method(Method::SystemCommand);
        let bad = [
            PingOptions {
                count: 0,
                ..PingOptions::default()
            },
            PingOptions {
                timeout_ms: 0,
                ..PingOptions::default()
            },
            PingOptions {
                payload: 70_000,
                ..PingOptions::default()
            },
        ];
        for options in bad {
            let error = ping(&pinger, "127.0.0.1", &options, None)
                .await
                .unwrap_err();
            assert!(
                matches!(error, ProbeError::Invalid(_)),
                "{options:?}: {error:?}"
            );
        }
        let error = pinger
            .ping_once("127.0.0.1".parse().unwrap(), Duration::from_secs(1), 70_000)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains(&icmp::MAX_PAYLOAD.to_string()),
            "{error}"
        );
    }
}
