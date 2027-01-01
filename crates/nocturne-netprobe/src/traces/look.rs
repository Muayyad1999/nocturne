//! The first look at a device nobody knows yet: which questions, in which order, and when to stop.
//!
//! It asks what the answers so far make worth asking. Whether it is a camera, and who built it, is
//! worked out by `nocturne-identify` between two rounds from what was seen, so nothing here names a
//! maker or a model.
//!
//! What a small device bears is set in [`crate::manners`] and held here, whatever the questions
//! want: [`Watched`] stands between them and the device and counts.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::FuturesUnordered;
use ipnet::IpNet;
use nocturne_identify::{Identity, Kind, Observation, Packs, State};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use super::{Dial, Duplex, End, Knocked, Knocking, Limits, Told, Trace, ask, knock};
use crate::manners::{self, Pace};
use crate::util;

/// Ports that say "a machine, a building or a patient depends on this": they are knocked at first,
/// and when one opens, nothing more is asked. Siemens S7, Modbus, DNP3, EtherNet/IP; medical images
/// and hospital messages.
pub const CAREFUL_PORTS: [u16; 7] = [102, 502, 20000, 44818, 104, 11112, 2575];
/// The ports a first look knocks at after them.
pub const FIRST_PORTS: [u16; 20] = [
    80, 443, 554, 37777, 8000, 22, 8080, 23, 631, 445, 21, 8443, 34567, 8291, 5060, 139, 8554,
    2020, 8899, 85,
];
/// Of those, the ones with a web page, the likelier first. ONVIF answers on the same.
const WEB: [u16; 6] = [80, 8080, 8000, 8899, 2020, 85];
const WEB_TLS: [u16; 2] = [443, 8443];
const VIDEO: [u16; 2] = [554, 8554];

/// How many of the other ports may be knocked at besides them.
const KNOCKS_LEFT: usize = manners::KNOCKS as usize - CAREFUL_PORTS.len();

/// What a first look starts from.
#[derive(Clone)]
pub struct Look<'a> {
    pub packs: &'a Packs,
    /// What is known already: its MAC address, what it answered to a search. It decides what is
    /// asked, and is not given back.
    pub known: &'a [Observation],
    /// [`FIRST_PORTS`], unless a person chose others. The careful ones are knocked at in any case.
    pub ports: &'a [u16],
    /// Questions that are switched off, by [`Trace::id`].
    pub off: &'a [String],
    /// Addresses that are never asked anything.
    pub never: &'a [IpNet],
    /// A person said that this one may be asked although it looks like something to be careful with.
    pub allowed: bool,
    /// What this device shares its way with: every connection waits for its turn in each of them.
    pub paces: Vec<Arc<Pace>>,
    pub limits: Limits,
    /// Milliseconds for all of it.
    pub within_ms: u64,
}

impl<'a> Look<'a> {
    pub fn new(packs: &'a Packs) -> Look<'a> {
        Look {
            packs,
            known: &[],
            ports: &FIRST_PORTS,
            off: &[],
            never: &[],
            allowed: false,
            paces: Vec::new(),
            limits: Limits::default(),
            within_ms: manners::LOOK_MS,
        }
    }
}

/// Why the look ended before every question was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Left {
    /// It stands on the list of what is never asked, or has an address that is not.
    Never,
    /// It looks like something a machine or a building depends on.
    Careful,
    /// It broke a connection off.
    Reset,
    /// Its answers took longer and longer.
    Slower,
    /// The ports, the connections or the bytes one device gets were used up.
    Enough,
    /// The time was.
    Time,
}

/// What a first look brought.
#[derive(Clone, Debug, PartialEq)]
pub struct Looked {
    pub seen: Vec<Observation>,
    pub left: Option<Left>,
    /// Connections that were opened.
    pub connections: u32,
}

/// Looks at one device for the first time, without signing in to anything.
pub async fn first_look(dial: &dyn Dial, look: &Look<'_>) -> Looked {
    let address = dial.address();
    let is_never = look.never.iter().any(|network| network.contains(&address));
    if is_never || dial.may_be_asked().is_err() {
        return Looked {
            seen: Vec::new(),
            left: Some(Left::Never),
            connections: 0,
        };
    }
    let watched = Watched {
        inner: dial,
        paces: &look.paces,
        bytes: Arc::new(AtomicUsize::new(0)),
        bytes_max: look.limits.bytes,
        places: Semaphore::new(manners::CONNECTIONS as usize),
        opened: AtomicU32::new(0),
        knocks: AtomicU32::new(0),
        quickest: Mutex::new(None),
        left: Arc::default(),
    };
    let round = Round {
        look,
        dial: &watched,
        seen: Mutex::new(Vec::new()),
        ports: Mutex::default(),
        gave_up: Mutex::new(HashMap::new()),
    };
    let whole = tokio::time::timeout(Duration::from_millis(look.within_ms), round.all()).await;
    let mut left = match whole {
        Ok(left) => left,
        Err(_) => Some(Left::Time),
    };
    left = watched.why_left().or(left);
    Looked {
        seen: round
            .seen
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner),
        left,
        connections: watched.opened.load(Ordering::Relaxed),
    }
}

/// The ways of asking that are given up each by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Family {
    Ports,
    Web,
    Encryption,
    Greeting,
    Video,
    Onvif,
    Paper,
    Telephone,
    Windows,
    Snmp,
    Names,
}

impl Family {
    fn of(trace: &Trace) -> Family {
        match trace {
            Trace::Ports(_) => Family::Ports,
            Trace::Page { .. }
            | Trace::Icon { .. }
            | Trace::Web { .. }
            | Trace::Description { .. }
            | Trace::WsDescription { .. } => Family::Web,
            Trace::Certificate { .. } => Family::Encryption,
            Trace::Greeting { .. } => Family::Greeting,
            Trace::Video { .. } => Family::Video,
            Trace::OnvifClock { .. } => Family::Onvif,
            Trace::Printer => Family::Paper,
            Trace::Telephone => Family::Telephone,
            Trace::NetBios | Trace::Smb => Family::Windows,
            Trace::SnmpEngine => Family::Snmp,
            Trace::ReverseName => Family::Names,
        }
    }
}

struct Round<'a> {
    look: &'a Look<'a>,
    dial: &'a Watched<'a>,
    seen: Mutex<Vec<Observation>>,
    ports: Mutex<Knocked>,
    gave_up: Mutex<HashMap<Family, u32>>,
}

impl Round<'_> {
    async fn all(&self) -> Option<Left> {
        if self.is_careful() {
            return Some(Left::Careful);
        }
        if !self.is_off(&Trace::Ports(Vec::new())) {
            // Until one opens: then the rest is not even knocked at.
            let how = Knocking {
                silent: CAREFUL_PORTS.len(),
                first_open: !self.look.allowed,
            };
            let limits = &self.look.limits;
            let told = knock(self.dial, limits, &CAREFUL_PORTS, how, util::now_ms()).await;
            self.keep(told);
        }
        if self.is_careful() {
            return Some(Left::Careful);
        }
        let mut ports: Vec<u16> = self
            .look
            .ports
            .iter()
            .copied()
            .filter(|port| !CAREFUL_PORTS.contains(port))
            .collect();
        // A person may have chosen more than a small device is to be knocked at.
        let more = ports.split_off(ports.len().min(KNOCKS_LEFT));
        self.run(vec![Trace::Ports(ports)]).await;
        let is_cut = !more.is_empty() && !self.is_off(&Trace::Ports(Vec::new()));
        if is_cut {
            self.keep(Told {
                knocked: Knocked::not_asked(more),
                ..Told::answered(Vec::new())
            });
        }
        if self.is_careful() {
            return Some(Left::Careful);
        }
        self.run(self.first_questions()).await;
        if self.is_careful() {
            return Some(Left::Careful);
        }
        for question in self.questions_for_cameras() {
            if self.is_settled(&question) {
                continue;
            }
            self.run(vec![question]).await;
        }
        is_cut.then_some(Left::Enough)
    }

    /// What is worth asking of anything with these ports.
    fn first_questions(&self) -> Vec<Trace> {
        let open = self.open_ports();
        let has = |port: u16| open.contains(&port);
        let first = |ports: &[u16]| ports.iter().copied().find(|port| has(*port));
        let (plain, tls) = (first(&WEB), first(&WEB_TLS));
        let mut asked = Vec::new();
        asked.extend(first(&VIDEO).map(|port| Trace::Video { port }));
        asked.extend(match (plain, tls) {
            (Some(port), _) => Some(Trace::Page { port, tls: false }),
            (None, Some(port)) => Some(Trace::Page { port, tls: true }),
            (None, None) => None,
        });
        asked.push(Trace::SnmpEngine);
        asked.extend(tls.map(|port| Trace::Certificate { port }));
        asked.extend(
            [22, 23, 21]
                .into_iter()
                .filter(|port| has(*port))
                .map(|port| Trace::Greeting { port }),
        );
        if has(631) {
            asked.push(Trace::Printer);
        }
        if has(445) {
            asked.push(Trace::Smb);
        }
        if has(445) || has(139) || open.is_empty() {
            asked.push(Trace::NetBios);
        }
        let may_be_telephone = self.kinds().iter().any(|kind| {
            matches!(
                kind,
                Kind::Phone | Kind::Conference | Kind::Intercom | Kind::VoiceGateway
            )
        });
        if has(5060) || may_be_telephone {
            asked.push(Trace::Telephone);
        }
        asked.push(Trace::ReverseName);
        asked
    }

    /// What is worth asking only of a thing that serves video or may be a camera: its time in the
    /// way of ONVIF, and the makers' own addresses. Of those the one the evidence points to, and all
    /// of them where nothing does.
    fn questions_for_cameras(&self) -> Vec<Trace> {
        let open = self.open_ports();
        let identity = self.identity();
        let serves_video = self.has_value("rtsp.status") || self.has_value("onvif.answers");
        let may_be_camera = self
            .kinds()
            .iter()
            .any(|kind| matches!(kind, Kind::Camera | Kind::Recorder | Kind::Intercom));
        let mut asked = Vec::new();
        if serves_video || may_be_camera {
            asked.extend(
                WEB.iter()
                    .chain(&WEB_TLS)
                    .copied()
                    .filter(|port| open.contains(port))
                    .map(|port| Trace::OnvifClock { port }),
            );
        }
        let way = WEB
            .iter()
            .copied()
            .find(|port| open.contains(port))
            .map(|port| (port, false))
            .or_else(|| {
                WEB_TLS
                    .iter()
                    .copied()
                    .find(|port| open.contains(port))
                    .map(|port| (port, true))
            });
        let Some((port, tls)) = way else {
            return asked;
        };
        let builder = identity.builder.value.as_deref();
        asked.extend(
            self.look
                .packs
                .questions()
                .filter(|question| question.on)
                .filter(|question| match builder {
                    Some(builder) => question.maker == builder,
                    None => serves_video,
                })
                .map(|question| Trace::Web {
                    port,
                    tls,
                    question: question.clone().into(),
                }),
        );
        asked
    }

    /// Whether what this question is for has been answered by one before it.
    fn is_settled(&self, trace: &Trace) -> bool {
        match trace {
            Trace::OnvifClock { .. } => self.has_value("onvif.clock"),
            Trace::Web { question, .. } => {
                let builder = self.identity().builder.value;
                builder.is_some_and(|builder| builder != question.0.maker)
            }
            _ => false,
        }
    }

    /// Asks these and what follows from their answers, two at a time.
    async fn run(&self, questions: Vec<Trace>) {
        let mut waiting: VecDeque<Trace> = questions.into();
        let mut under_way = FuturesUnordered::new();
        loop {
            while under_way.len() < manners::AT_ONCE
                && self.dial.why_left().is_none()
                && let Some(next) = waiting.pop_front()
            {
                let family = Family::of(&next);
                if self.is_off(&next) || self.has_given_up(family) {
                    continue;
                }
                under_way.push(async move {
                    let told = ask(self.dial, &next, &self.look.limits).await;
                    (family, told)
                });
            }
            let Some((family, told)) = under_way.next().await else {
                return;
            };
            if matches!(told.end, Some(End::Closed | End::Silent | End::Reset)) {
                let mut gave_up = self.gave_up.lock().unwrap_or_else(PoisonError::into_inner);
                *gave_up.entry(family).or_default() += 1;
            }
            waiting.extend(self.keep(told));
        }
    }

    /// Takes in what an answer said, and gives back what to ask next.
    fn keep(&self, told: Told) -> Vec<Trace> {
        let mut known = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if told.knocked == Knocked::default() {
            known.extend(told.seen);
        } else {
            // Knocked at in two goes, and one observation.
            known.retain(|seen| !seen.field.starts_with("ports."));
            let via = self.dial.address().to_string();
            let mut ports = self.ports.lock().unwrap_or_else(PoisonError::into_inner);
            ports.join(told.knocked);
            known.extend(ports.seen(util::now_ms(), &via));
        }
        told.then
    }

    fn is_off(&self, trace: &Trace) -> bool {
        self.look.off.iter().any(|off| off == trace.id())
    }

    fn has_given_up(&self, family: Family) -> bool {
        self.gave_up
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&family)
            // The ports are knocked at in several goes, and a closed one is an answer.
            .is_some_and(|times| family != Family::Ports && *times >= manners::FAMILY_GIVES_UP)
    }

    fn everything(&self) -> Vec<Observation> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        self.look.known.iter().chain(seen.iter()).cloned().collect()
    }

    fn identity(&self) -> Identity {
        self.look.packs.identify(&self.everything(), util::now_ms())
    }

    fn kinds(&self) -> Vec<Kind> {
        self.identity()
            .kind
            .values()
            .iter()
            .filter_map(|kind| Kind::from_id(kind))
            .collect()
    }

    fn is_careful(&self) -> bool {
        !self.look.allowed && self.identity().careful
    }

    fn has_value(&self, field: &str) -> bool {
        self.everything()
            .iter()
            .any(|seen| seen.field == field && seen.state == State::Value)
    }

    fn open_ports(&self) -> Vec<u16> {
        let ports = self.ports.lock().unwrap_or_else(PoisonError::into_inner);
        ports.open.clone()
    }
}

// ------------------------------------------------------------- the counting

/// The device behind its limits.
struct Watched<'a> {
    inner: &'a dyn Dial,
    paces: &'a [Arc<Pace>],
    bytes: Arc<AtomicUsize>,
    bytes_max: usize,
    /// One for each connection that may still be opened. Whoever tries holds one, so that two at once
    /// are not both the fifteenth, and gives it back when nobody opened.
    places: Semaphore,
    opened: AtomicU32,
    knocks: AtomicU32,
    /// The time the first connection took.
    quickest: Mutex<Option<Duration>>,
    left: Arc<Mutex<Option<Left>>>,
}

impl Watched<'_> {
    fn why_left(&self) -> Option<Left> {
        *self.left.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn leave(left: &Mutex<Option<Left>>, why: Left) {
    left.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert(why);
}

fn not_any_more() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "this device has been asked enough for a first look",
    )
}

#[async_trait]
impl Dial for Watched<'_> {
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
        if self.why_left().is_some() {
            return Err(not_any_more());
        }
        let knocks = self.knocks.fetch_add(1, Ordering::Relaxed);
        let place = self.places.acquire().await.ok();
        let Some(place) = place.filter(|_| knocks < manners::KNOCKS + manners::CONNECTIONS) else {
            leave(&self.left, Left::Enough);
            return Err(not_any_more());
        };
        let started = Instant::now();
        let stream = self.inner.tcp(port).await?;
        place.forget();
        if self.opened.fetch_add(1, Ordering::Relaxed) + 1 == manners::CONNECTIONS {
            self.places.close();
        }
        let took = started.elapsed();
        let first = *self
            .quickest
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(took);
        if took >= Duration::from_millis(manners::SLOW_MS) && took > first * manners::SLOWER {
            leave(&self.left, Left::Slower);
        }
        Ok(Box::new(Counted {
            inner: stream,
            bytes: self.bytes.clone(),
            bytes_max: self.bytes_max,
            heard: false,
            left: self.left.clone(),
        }))
    }

    async fn udp(&self, port: u16, bytes: &[u8], hear_ms: u64) -> io::Result<Vec<Vec<u8>>> {
        if self.why_left().is_some() {
            return Err(not_any_more());
        }
        self.inner.udp(port, bytes, hear_ms).await
    }

    fn address(&self) -> IpAddr {
        self.inner.address()
    }

    async fn ready(&self) {
        for pace in self.paces {
            pace.turn().await;
        }
        self.inner.ready().await;
    }

    async fn names(&self, answer_ms: u64) -> io::Result<Vec<String>> {
        self.inner.names(answer_ms).await
    }

    fn may_be_asked(&self) -> Result<(), String> {
        self.inner.may_be_asked()
    }
}

/// A connection whose bytes are counted, and that tells when the device breaks it off.
struct Counted {
    inner: Box<dyn Duplex>,
    bytes: Arc<AtomicUsize>,
    bytes_max: usize,
    /// Whether anything came at all. A connection broken off after its answer is a lazy way of
    /// closing it, which many small web servers have.
    heard: bool,
    left: Arc<Mutex<Option<Left>>>,
}

impl Counted {
    fn look_at<T>(&self, result: &io::Result<T>) {
        if let Err(error) = result
            && !self.heard
            && matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            )
        {
            leave(&self.left, Left::Reset);
        }
    }
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.bytes.load(Ordering::Relaxed) >= self.bytes_max {
            leave(&self.left, Left::Enough);
            return Poll::Ready(Err(not_any_more()));
        }
        let before = buf.filled().len();
        let result = std::task::ready!(Pin::new(&mut self.inner).poll_read(cx, buf));
        let came = buf.filled().len() - before;
        self.bytes.fetch_add(came, Ordering::Relaxed);
        self.heard |= came > 0;
        self.look_at(&result);
        Poll::Ready(result)
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        // Broken off before the question is out, it is the sending that fails.
        let result = std::task::ready!(Pin::new(&mut self.inner).poll_write(cx, buf));
        self.look_at(&result);
        Poll::Ready(result)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests;
