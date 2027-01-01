//! One question to one device, and its answer or its refusal as observations.
//!
//! [`trace`] asks one [`Trace`]; [`first_look()`] asks what is worth asking of a device nobody knows
//! yet, within the limits of [`crate::manners`]. Neither ever signs in: a login question is read,
//! because the words in it tell who made the device, and left alone.
//!
//! The way to the device is handed in ([`Dial`]). [`Direct`] opens sockets of this computer; for a
//! thing in a simulated network the caller hands in one that stays inside it, and nothing here
//! knows the difference.

pub(crate) mod certificate;
mod dial;
mod greeting;
pub mod look;
mod paper;
mod telephone;
mod video;
pub(crate) mod web;
mod windows;

use std::borrow::Cow;
use std::io;
use std::time::Duration;

use nocturne_identify::finder::{Unread, WebQuestion};
use nocturne_identify::{Observation, State};
use serde_json::Value;

pub use dial::{Dial, Direct, Duplex};
pub use look::{Left, Look, Looked, first_look};

use crate::finders::common::{engine, netbios};
use crate::manners;
use crate::util;

/// What is asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Trace {
    /// One `GET /`, following up to three redirects on the same device.
    Page { port: u16, tls: bool },
    /// The picture of that page.
    Icon { port: u16, tls: bool, path: String },
    /// One handshake, and a second in older words when it cannot speak ours.
    Certificate { port: u16 },
    /// What a server says first.
    Greeting { port: u16 },
    /// Two questions of RTSP without a login: what it can do, and what it shows.
    Video { port: u16 },
    /// The time, which a device of the ONVIF standard tells everybody.
    OnvifClock { port: u16 },
    /// An address that only one maker's firmware has. The refusal is the answer.
    Web {
        port: u16,
        tls: bool,
        question: Asking,
    },
    /// What a UPnP device says about itself, where its own answer to a search said it stands.
    Description { port: u16, path: String },
    /// The same for a printer or computer that answered WS-Discovery.
    WsDescription {
        port: u16,
        path: String,
        endpoint: String,
    },
    /// Which of these ports are open: a connection and nothing more.
    Ports(Vec<u16>),
    /// The printing protocol (IPP), reading only.
    Printer,
    /// One SIP `OPTIONS`. It does not ring.
    Telephone,
    /// The names of a Windows computer.
    NetBios,
    /// The first answer of Windows file sharing, before anybody signs in.
    Smb,
    /// The number of its SNMP engine.
    SnmpEngine,
    /// What the name server calls its address.
    ReverseName,
}

/// A question of the packs, comparable by what it is.
#[derive(Clone, Debug)]
pub struct Asking(pub WebQuestion);

impl PartialEq for Asking {
    fn eq(&self, other: &Asking) -> bool {
        self.0.id == other.0.id
    }
}

impl From<WebQuestion> for Asking {
    fn from(question: WebQuestion) -> Asking {
        Asking(question)
    }
}

/// How long one question may take and how much of the answer is read. The usual ones are those of
/// [`crate::manners`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub connect_ms: u64,
    pub answer_ms: u64,
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            connect_ms: manners::CONNECT_MS,
            answer_ms: manners::ANSWER_MS,
            bytes: manners::BYTES,
        }
    }
}

impl Limits {
    fn connect(&self) -> Duration {
        Duration::from_millis(self.connect_ms)
    }

    fn answer(&self) -> Duration {
        Duration::from_millis(self.answer_ms)
    }
}

/// What one question brought.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub seen: Vec<Observation>,
    /// What may be asked next of the same device, and nowhere else.
    pub then: Vec<Trace>,
    /// `None` when it answered.
    pub(crate) end: Option<End>,
    pub(crate) knocked: Knocked,
}

/// Why there was no answer, as far as it decides whether to go on asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// Nobody listens there.
    Closed,
    Silent,
    /// It broke the connection off. Small devices do that when they have had enough.
    Reset,
    /// It answered something else, or the question could not be put.
    Other,
}

/// A question that got no answer.
#[derive(Clone, Debug)]
pub(crate) struct Fail {
    pub state: State,
    pub end: End,
    pub why: String,
}

impl Fail {
    pub fn broken(why: impl Into<String>) -> Fail {
        Fail {
            state: State::Broken,
            end: End::Other,
            why: why.into(),
        }
    }

    pub fn silent(why: impl Into<String>) -> Fail {
        Fail {
            state: State::Timeout,
            end: End::Silent,
            why: why.into(),
        }
    }

    pub fn of(error: &io::Error) -> Fail {
        let (state, end, why) = match error.kind() {
            io::ErrorKind::ConnectionRefused => (
                State::Closed,
                End::Closed,
                "nobody listens there".to_owned(),
            ),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
                return Fail::silent("no answer in time");
            }
            io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => (
                State::Timeout,
                End::Silent,
                "there is no way to it from this computer".to_owned(),
            ),
            io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe => (
                State::Broken,
                End::Reset,
                "it broke the connection off".to_owned(),
            ),
            io::ErrorKind::UnexpectedEof => (
                State::Broken,
                End::Other,
                "it closed the connection without an answer".to_owned(),
            ),
            // `Direct` and the limits of a first look refuse with this.
            io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported => {
                (State::NotAsked, End::Other, error.to_string())
            }
            _ => (State::Timeout, End::Other, error.to_string()),
        };
        Fail { state, end, why }
    }

    fn told(self, field: &str, at: i64, via: &str) -> Told {
        Told {
            seen: vec![Observation::nothing(field, self.state, at, via).because(&self.why)],
            then: Vec::new(),
            end: Some(self.end),
            knocked: Knocked::default(),
        }
    }
}

impl Told {
    pub(crate) fn answered(seen: Vec<Observation>) -> Told {
        Told {
            seen,
            then: Vec::new(),
            end: None,
            knocked: Knocked::default(),
        }
    }
}

/// Asks one thing and gives back what was seen. It never fails: a question without an answer is an
/// observation that says so, with the reason.
pub async fn trace(dial: &dyn Dial, what: &Trace, limits: &Limits) -> Vec<Observation> {
    ask(dial, what, limits).await.seen
}

/// The same with the questions that follow from the answer: the icon of a page.
pub async fn ask(dial: &dyn Dial, what: &Trace, limits: &Limits) -> Told {
    let told = asked(dial, what, limits).await;
    Told {
        seen: told.seen.into_iter().map(Observation::cut).collect(),
        ..told
    }
}

async fn asked(dial: &dyn Dial, what: &Trace, limits: &Limits) -> Told {
    let at = util::now_ms();
    let via = what.via(dial.address());
    if let Err(why) = dial.may_be_asked() {
        let fail = Fail {
            state: State::NotAsked,
            end: End::Other,
            why,
        };
        return fail.told(&what.field(), at, &via);
    }
    let result = match what {
        Trace::Page { port, tls } => web::page(dial, limits, *port, *tls, at, &via).await,
        Trace::Icon { port, tls, path } => {
            web::icon(dial, limits, *port, *tls, path, at, &via).await
        }
        Trace::Web {
            port,
            tls,
            question,
        } => web::question(dial, limits, *port, *tls, &question.0, at, &via).await,
        Trace::Description { port, path } => {
            web::description(dial, limits, *port, path, at, &via).await
        }
        Trace::WsDescription {
            port,
            path,
            endpoint,
        } => web::ws_description(dial, limits, *port, path, endpoint, at, &via).await,
        Trace::Certificate { port } => certificate::look(dial, limits, *port, at, &via).await,
        Trace::Greeting { port } => greeting::hear(dial, limits, *port, at, &via).await,
        Trace::Video { port } => video::ask(dial, limits, *port, at, &via).await,
        Trace::OnvifClock { port } => video::clock(dial, limits, *port, at, &via).await,
        Trace::Ports(ports) => {
            let how = Knocking {
                silent: SILENT_PORTS,
                first_open: false,
            };
            Ok(knock(dial, limits, ports, how, at).await)
        }
        Trace::Printer => paper::ask(dial, limits, at, &via).await,
        Trace::Telephone => telephone::ask(dial, limits, at, &via).await,
        Trace::Smb => windows::ask(dial, limits, at, &via).await,
        Trace::NetBios => {
            let question = netbios::bytes();
            datagram(dial, limits, netbios::PORT, &question, |bytes| {
                netbios::read(bytes, at, &via)
            })
            .await
        }
        Trace::SnmpEngine => {
            let question = engine::bytes();
            datagram(dial, limits, engine::PORT, &question, |bytes| {
                engine::read(bytes, at, &via)
            })
            .await
        }
        Trace::ReverseName => match dial.names(limits.answer_ms).await {
            Ok(names) => Ok(Told::answered(vec![
                match crate::finders::common::one_or_all(names) {
                    Some(name) => Observation::value("dns.reverse", name, at, &via),
                    None => Observation::nothing("dns.reverse", State::Empty, at, &via),
                },
            ])),
            Err(error) => Err(Fail::of(&error)),
        },
    };
    result.unwrap_or_else(|fail| fail.told(&what.field(), at, &via))
}

impl Trace {
    /// The field that says whether this question was answered.
    pub fn field(&self) -> Cow<'static, str> {
        let field = match self {
            Trace::Page { .. } => "http.status",
            Trace::Icon { .. } => "http.icon.mmh3",
            Trace::Certificate { .. } => "tls.version",
            Trace::Greeting { port } => greeting::field_of(*port),
            Trace::Video { .. } => "rtsp.status",
            Trace::OnvifClock { .. } => "onvif.clock",
            // Every question of the packs has its own fields, by its name.
            Trace::Web { question, .. } => return format!("ask.{}.status", question.0.id).into(),
            Trace::Description { .. } => "ssdp.model",
            Trace::WsDescription { .. } => "wsd.model",
            Trace::Ports(_) => "ports.tcp",
            Trace::Printer => "ipp.make_and_model",
            Trace::Telephone => "sip.user_agent",
            Trace::NetBios => "netbios.name",
            Trace::Smb => "smb.dialect",
            Trace::SnmpEngine => "snmp.engine_id",
            Trace::ReverseName => "dns.reverse",
        };
        field.into()
    }

    /// The word in settings, where each sort of question has a switch of its own. A question of the
    /// packs goes by its own name there.
    pub fn id(&self) -> &str {
        match self {
            Trace::Page { .. } => "page",
            Trace::Icon { .. } => "icon",
            Trace::Certificate { .. } => "certificate",
            Trace::Greeting { .. } => "greeting",
            Trace::Video { .. } => "video",
            Trace::OnvifClock { .. } => "onvif_clock",
            Trace::Web { question, .. } => &question.0.id,
            Trace::Description { .. } => "upnp_description",
            Trace::WsDescription { .. } => "ws_description",
            Trace::Ports(_) => "ports",
            Trace::Printer => "printer",
            Trace::Telephone => "telephone",
            Trace::NetBios => "netbios",
            Trace::Smb => "smb",
            Trace::SnmpEngine => "snmp_engine",
            Trace::ReverseName => "reverse_name",
        }
    }

    /// The port it goes to, where it is one.
    pub fn port(&self) -> Option<u16> {
        match self {
            Trace::Page { port, .. }
            | Trace::Icon { port, .. }
            | Trace::Certificate { port }
            | Trace::Greeting { port }
            | Trace::Video { port }
            | Trace::OnvifClock { port }
            | Trace::Web { port, .. }
            | Trace::Description { port, .. }
            | Trace::WsDescription { port, .. } => Some(*port),
            Trace::Printer => Some(paper::PORT),
            Trace::Telephone => Some(telephone::PORT),
            Trace::NetBios => Some(netbios::PORT),
            Trace::Smb => Some(windows::PORT),
            Trace::SnmpEngine => Some(engine::PORT),
            Trace::Ports(_) | Trace::ReverseName => None,
        }
    }

    fn via(&self, address: std::net::IpAddr) -> String {
        match self.port() {
            Some(port) => std::net::SocketAddr::new(address, port).to_string(),
            None => address.to_string(),
        }
    }
}

fn may_be_opened(port: u16) -> Result<(), Fail> {
    if manners::PRINTS_WHAT_ARRIVES.contains(&port) {
        return Err(Fail {
            state: State::NotAsked,
            end: End::Other,
            why: "printers print whatever arrives at this port".to_owned(),
        });
    }
    Ok(())
}

/// Opens a connection, unless the port is one that prints what arrives.
pub(crate) async fn open(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
) -> Result<Box<dyn Duplex>, Fail> {
    may_be_opened(port)?;
    dial.ready().await;
    match tokio::time::timeout(limits.connect(), dial.tcp(port)).await {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(error)) => Err(Fail::of(&error)),
        Err(_) => Err(Fail::silent("no connection in time")),
    }
}

/// One datagram, and the first of the answers that can be read.
async fn datagram(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    question: &[u8],
    read: impl Fn(&[u8]) -> Result<Vec<Observation>, Unread>,
) -> Result<Told, Fail> {
    let answers = dial
        .udp(port, question, limits.answer_ms)
        .await
        .map_err(|error| Fail::of(&error))?;
    let mut wrong = None;
    for answer in &answers {
        match read(answer) {
            Ok(seen) => return Ok(Told::answered(seen)),
            Err(why) => wrong = Some(why),
        }
    }
    Err(match wrong {
        Some(why) => Fail::broken(why.to_string()),
        None => Fail::silent("no answer in time"),
    })
}

/// A closed port answers as fast as the way there allows. Once one has, this many times as long is
/// enough for the others, and never less than [`KNOCK_MS`].
const KNOCK_SLACK: u32 = 4;
const KNOCK_MS: u64 = 400;
/// The next port need not wait longer than this for one that says nothing, once it is known how fast
/// the device answers.
const NEXT_KNOCK_MS: u64 = 100;
/// So many silent ports with no answer at all: a firewall, or nobody.
pub(crate) const SILENT_PORTS: usize = 6;

/// How a number of ports is knocked at.
pub(crate) struct Knocking {
    /// So many ports that say nothing, before any has answered, and the rest is left.
    pub silent: usize,
    /// Whether one that opens is enough.
    pub first_open: bool,
}

/// Knocks at these ports, two at a time.
///
/// A port that says nothing makes the next one wait for a moment only, though it is listened to for
/// longer. This is for Windows, which repeats the question to a closed port four times, half a second
/// apart, before it says that the port is closed: port after port would take a minute there, and
/// with less patience every closed port would pass for a silent one.
pub(crate) async fn knock(
    dial: &dyn Dial,
    limits: &Limits,
    ports: &[u16],
    how: Knocking,
    at: i64,
) -> Told {
    use futures::StreamExt;
    use std::sync::PoisonError;
    use tokio::sync::Semaphore;

    #[derive(Default)]
    struct Known {
        /// How long the quickest answer took.
        quick: Option<Duration>,
        silent: usize,
        open: bool,
    }
    let via = dial.address().to_string();
    let known = std::sync::Mutex::new(Known::default());
    let known = || known.lock().unwrap_or_else(PoisonError::into_inner);
    let known = &known;
    let places = &Semaphore::new(manners::AT_ONCE);
    // A place for each port that may be without an answer before there is the first one.
    let unanswered = &Semaphore::new(how.silent);
    let left = |why: &str| Fail {
        state: State::NotAsked,
        end: End::Silent,
        why: why.to_owned(),
    };
    let left = &left;
    // Ports given up before the whole time was over: another one had answered quicker. Windows would
    // have called some of them closed a little later, so nobody may say that no answer came.
    let hurried = std::sync::Mutex::new(Vec::new());
    let hurried = || hurried.lock().unwrap_or_else(PoisonError::into_inner);
    let hurried = &hurried;
    let attempt = |port: u16| async move {
        let mut place = places.acquire().await.ok();
        let Ok(waits) = unanswered.acquire().await else {
            return Err(left("the ports before it gave no answer at all"));
        };
        may_be_opened(port)?;
        dial.ready().await;
        if how.first_open && known().open {
            return Err(left("a port before it is open, and that is enough"));
        }
        let started = tokio::time::Instant::now();
        let mut opening = std::pin::pin!(dial.tcp(port));
        let result = loop {
            let whole = limits.connect();
            let (enough, pause) = match known().quick {
                Some(quick) => (
                    (quick * KNOCK_SLACK).max(Duration::from_millis(KNOCK_MS)),
                    (quick * KNOCK_SLACK).clamp(
                        Duration::from_millis(NEXT_KNOCK_MS),
                        Duration::from_millis(KNOCK_MS),
                    ),
                ),
                None => (whole, Duration::from_millis(KNOCK_MS)),
            };
            let until = started + enough.min(whole);
            let next = until.min(tokio::time::Instant::now() + pause);
            match tokio::time::timeout_at(next, &mut opening).await {
                Ok(Ok(stream)) => {
                    drop(stream);
                    break Ok(());
                }
                Ok(Err(error)) => break Err(Fail::of(&error)),
                Err(_) if next == until => {
                    if enough < whole {
                        hurried().push(port);
                    }
                    break Err(Fail::silent("no connection in time"));
                }
                Err(_) => drop(place.take()),
            }
        };
        let mut known = known();
        match &result {
            Err(fail) if fail.end == End::Silent => {
                known.silent += 1;
                waits.forget();
                if known.quick.is_none() && known.silent >= how.silent {
                    unanswered.close();
                }
            }
            Err(fail) if fail.state == State::NotAsked => {}
            _ => {
                let took = started.elapsed();
                if known.quick.is_none() {
                    unanswered.add_permits(ports.len());
                }
                known.quick = Some(known.quick.map_or(took, |quick| quick.min(took)));
                known.open |= result.is_ok();
            }
        }
        result
    };
    let found: Vec<(u16, Result<(), Fail>)> = futures::stream::iter(ports.iter().copied())
        .map(|port| async move { (port, attempt(port).await) })
        .buffered(ports.len().max(1))
        .collect()
        .await;
    let mut knocked = Knocked::default();
    for (port, result) in found {
        match result {
            Ok(()) => knocked.open.push(port),
            Err(fail) => match fail.state {
                State::Closed => knocked.closed.push(port),
                State::NotAsked => knocked.left.push(port),
                // A jump host tells of both with the same words.
                _ if fail.end != End::Silent || hurried().contains(&port) => {
                    knocked.hurried.push(port);
                }
                _ => knocked.silent.push(port),
            },
        }
    }
    let end = knocked.nobody_answered().then_some(End::Silent);
    Told {
        seen: knocked.seen(at, &via),
        then: Vec::new(),
        end,
        knocked,
    }
}

/// What knocking at ports brought.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Knocked {
    pub open: Vec<u16>,
    closed: Vec<u16>,
    silent: Vec<u16>,
    /// Silent for as long as was worth waiting, which is less than it takes to be sure.
    hurried: Vec<u16>,
    left: Vec<u16>,
}

impl Knocked {
    pub fn not_asked(ports: Vec<u16>) -> Knocked {
        Knocked {
            left: ports,
            ..Knocked::default()
        }
    }

    fn nobody_answered(&self) -> bool {
        self.open.is_empty() && self.closed.is_empty()
    }

    /// Takes in what was found at other ports of the same device.
    pub fn join(&mut self, more: Knocked) {
        self.open.extend(more.open);
        self.closed.extend(more.closed);
        self.silent.extend(more.silent);
        self.hurried.extend(more.hurried);
        self.left.extend(more.left);
    }

    /// "None of these is open" and "nothing came back at all" are two different things.
    pub fn seen(&self, at: i64, via: &str) -> Vec<Observation> {
        if *self == Knocked::default() {
            return Vec::new();
        }
        let note = [
            ("closed", &self.closed),
            ("no answer", &self.silent),
            ("closed or no answer", &self.hurried),
            ("not asked", &self.left),
        ]
        .into_iter()
        .filter(|(_, ports)| !ports.is_empty())
        .map(|(word, ports)| format!("{word}: {}", list(ports)))
        .collect::<Vec<_>>()
        .join("; ");
        // `ports.any` is where ports of every protocol are looked for that say "leave it alone".
        ["ports.tcp", "ports.any"]
            .into_iter()
            .map(|field| {
                let seen = if !self.open.is_empty() {
                    let open: Vec<Value> = self.open.iter().copied().map(Value::from).collect();
                    Observation::value(field, open, at, via)
                } else {
                    let state = if !self.closed.is_empty() {
                        State::Empty
                    } else if !self.silent.is_empty() {
                        State::Timeout
                    } else {
                        State::NotAsked
                    };
                    Observation::nothing(field, state, at, via)
                };
                if note.is_empty() {
                    seen
                } else {
                    seen.because(&note)
                }
            })
            .collect()
    }
}

fn list(ports: &[u16]) -> String {
    ports
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
pub(crate) mod tests;
