//! Asking a whole network who is there: the sockets, and nothing of any maker.
//!
//! [`ask`] sends a [`Packet`] to everybody on the cards it is given, or to one address after the
//! other, and is the stream of what comes back. What the bytes say is read by whoever built the
//! packet: a maker's search by [`nocturne_identify::finder::Finder::read`], the searches
//! every maker's devices answer by [`common`].
//!
//! Three things hold for every search:
//!
//! * **A port is open only while it runs.** When the stream ends, or is dropped, every socket of it
//!   is closed. There is no listener in the background.
//! * **What does not work is said and the rest goes on** ([`Search::report`]): a port the maker's
//!   own tool holds, a card that cannot send.
//! * **An answer is a claim.** It is taken from the addresses that were asked and nobody else, in a
//!   bounded number, and nothing that stands in it is ever called.

pub mod card;
pub mod common;

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::Stream;
use nocturne_identify::finder::{ANSWER_MAX, Hear, Packet, To};
use serde::Serialize;
use tokio::io::ReadBuf;
use tokio::net::UdpSocket;
use tokio::time::{Instant, Sleep};

pub use card::{Card, cards, cards_in};

use crate::manners::{self, ANSWERS_A_SECOND, ANSWERS_OF_ONE, NotAsked, QUESTIONS_A_SECOND};
use crate::{ProbeError, util};

/// Answers that are remembered so that the same one is given once. A device answers a repeated
/// question again, word for word.
const REMEMBERED: usize = 8_192;
/// A socket that fails this often in a row without giving anything is broken, not busy.
const FAILURES: u32 = 32;

/// Who is asked.
#[derive(Clone, Debug)]
pub enum Targets {
    /// Everybody on the networks of these cards, through each card once.
    Everybody { cards: Vec<Card> },
    /// One address after the other, at most `a_second` of them (and never more than
    /// [`QUESTIONS_A_SECOND`]). For searches that allow it, and the only way beyond a router.
    Each {
        addresses: Vec<IpAddr>,
        a_second: u32,
    },
}

/// One datagram that came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub bytes: Vec<u8>,
    pub from: SocketAddr,
    /// The card it came in by.
    pub card: Card,
    /// Milliseconds since 1970.
    pub at: i64,
}

/// What did not work. The search went on without it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Trouble {
    /// Another program has this UDP port for itself, so devices that answer to everybody instead of
    /// to us are not heard.
    PortHeld { port: u16 },
    /// This port could not be opened for another reason.
    NotHeard { port: u16, why: String },
    /// Nothing could be sent through this card.
    CardSilent { card: String, why: String },
    /// This address was left out, or nothing could be sent to it.
    LeftOut { address: IpAddr, why: String },
    /// There is no network card that is up.
    NoCard,
    /// This search cannot be asked this way: it goes to everybody only, or to single addresses
    /// only.
    NotThisWay,
}

impl std::fmt::Display for Trouble {
    /// For a person who wonders why so little was found.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::PortHeld { port } => write!(
                f,
                "another program holds UDP port {port}, so devices that answer to everybody are not \
                 heard; close that program and search again"
            ),
            Trouble::NotHeard { port, why } => {
                write!(f, "nothing can be heard on UDP port {port}: {why}")
            }
            Trouble::CardSilent { card, why } if card.is_empty() => {
                write!(f, "nothing could be sent: {why}")
            }
            Trouble::CardSilent { card, why } => {
                write!(
                    f,
                    "nothing could be sent through the network card {card}: {why}"
                )
            }
            Trouble::LeftOut { address, why } => write!(f, "{address} was not asked: {why}"),
            Trouble::NoCard => f.write_str("no network card of this computer is up"),
            Trouble::NotThisWay => f.write_str(
                "this search goes to everybody or to single addresses only, and was asked for the \
                 other way",
            ),
        }
    }
}

/// How a search went, so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub troubles: Vec<Trouble>,
    /// Datagrams sent.
    pub sent: u64,
    /// Answers given out.
    pub heard: u64,
    /// Answers that repeated an earlier one.
    pub again: u64,
    /// Answers of somebody who was not asked, or beyond what one address or one second may bring.
    pub dropped: u64,
    /// The cards our own question came back through. A card that is missing here although the
    /// search listened lets nothing in: a firewall stands in between.
    pub heard_itself: Vec<String>,
}

/// A running search: the stream of what is heard. It asks nothing before it is polled, and when it
/// ends or is dropped no port of it is open any more.
pub struct Search {
    running: Option<Box<Running>>,
    report: Arc<Mutex<Report>>,
}

impl Search {
    /// How it went, at any time, also after its end.
    pub fn report(&self) -> Report {
        self.report
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Stream for Search {
    type Item = Heard;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Heard>> {
        let this = &mut *self;
        let Some(running) = &mut this.running else {
            return Poll::Ready(None);
        };
        let next = std::task::ready!(running.poll(cx, &this.report));
        if next.is_none() {
            // Now and not when the caller lets go of the stream: the ports close with the search.
            this.running = None;
        }
        Poll::Ready(next)
    }
}

/// Sends this packet to these targets and hears what comes back, for as long as the packet says.
///
/// Must be called inside a tokio runtime. What could not be opened stands in the report at once.
pub fn ask(packet: Packet, targets: Targets) -> Search {
    let mut report = Report::default();
    let running = open(packet, targets, &mut report);
    Search {
        running: Some(Box::new(running)),
        report: Arc::new(Mutex::new(report)),
    }
}

/// Hears what devices say by themselves, without asking anything: for a search whose question is
/// switched off and whose devices speak up anyway ([`Hear::always`]).
pub fn listen(hear: Hear, cards: Vec<Card>, hear_ms: u64) -> Search {
    let packet = Packet {
        to: Vec::new(),
        port: hear.udp,
        group: hear.join,
        bytes: Vec::new(),
        again_ms: Vec::new(),
        hear_ms,
        hear: Some(hear),
    };
    ask(packet, Targets::Everybody { cards })
}

/// Whether what is sent to everybody on this card comes back to this computer. `false` means that
/// something in between, mostly its own firewall, lets nothing in.
pub async fn hears_itself(card: &Card) -> Result<bool, ProbeError> {
    // The group of the searches for cameras, on a port nobody uses: only we hear it.
    const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
    let own = card
        .v4()
        .ok_or_else(|| ProbeError::unsupported("only IPv4 cards are asked through"))?;
    let asking = card::to_everybody(own)?;
    let hear = Hear {
        udp: 0,
        join: Some(GROUP.into()),
        always: false,
    };
    let (hearing, _) = card::listener(&hear, card, own)?;
    let port = hearing.local_addr()?.port();
    let word = format!("{} {:016x}", manners::NAME, util::random_u64());
    asking.send_to(word.as_bytes(), (GROUP, port)).await?;
    let mut buffer = [0u8; 256];
    let heard = async {
        loop {
            match hearing.recv_from(&mut buffer).await {
                Ok((length, _)) if buffer[..length] == *word.as_bytes() => return,
                Ok(_) => {}
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    };
    Ok(tokio::time::timeout(Duration::from_millis(500), heard)
        .await
        .is_ok())
}

// ------------------------------------------------------------------ the engine

struct Running {
    sockets: Vec<Ear>,
    /// Which question goes out next, in order of time.
    sends: VecDeque<Due>,
    bytes: Vec<u8>,
    whose: Whose,
    /// The own addresses, whose question comes back.
    cards: Vec<Card>,
    /// How long is heard after the last address was asked for the first time.
    hear: Duration,
    /// The time between the first poll and the last first question.
    asking: Duration,
    started: Option<Instant>,
    wake: Pin<Box<Sleep>>,
    /// Which socket is looked at first, so that a flood on one does not starve the others.
    turn: usize,
    given: HashSet<u64>,
    of_one: HashMap<IpAddr, u32>,
    /// Single addresses nothing could be sent to, so that each is said once.
    unsent: HashSet<IpAddr>,
    second: (Option<Instant>, u32),
    buffer: Vec<u8>,
}

struct Ear {
    socket: UdpSocket,
    /// The card it hears, when it hears only one.
    card: Option<Card>,
    failures: u32,
}

#[derive(Clone, Copy)]
struct Due {
    after: Duration,
    ear: usize,
    to: SocketAddr,
}

/// Whose answers are taken.
enum Whose {
    /// Of the networks of the cards, and of addresses no router carries.
    Segment,
    Only(HashSet<IpAddr>),
}

fn open(packet: Packet, targets: Targets, report: &mut Report) -> Running {
    let mut running = Running {
        sockets: Vec::new(),
        sends: VecDeque::new(),
        hear: Duration::from_millis(packet.hear_ms),
        asking: Duration::ZERO,
        whose: Whose::Segment,
        cards: Vec::new(),
        started: None,
        wake: Box::pin(tokio::time::sleep(Duration::ZERO)),
        turn: 0,
        given: HashSet::new(),
        of_one: HashMap::new(),
        unsent: HashSet::new(),
        second: (None, 0),
        buffer: vec![0; ANSWER_MAX + 1],
        bytes: Vec::new(),
    };
    match targets {
        Targets::Everybody { cards } => running.everybody(&packet, cards, report),
        Targets::Each {
            addresses,
            a_second,
        } => running.each(&packet, addresses, a_second, report),
    }
    // In order of time, and for one time in the order the cards and addresses were given.
    running
        .sends
        .make_contiguous()
        .sort_by_key(|send| send.after);
    if running.sockets.is_empty() {
        running.hear = Duration::ZERO;
    }
    running.bytes = packet.bytes;
    running
}

impl Running {
    fn everybody(&mut self, packet: &Packet, cards: Vec<Card>, report: &mut Report) {
        let only_single = !packet.to.is_empty()
            && !packet
                .to
                .iter()
                .any(|to| matches!(to, To::Group | To::Broadcast));
        if only_single {
            report.troubles.push(Trouble::NotThisWay);
            return;
        }
        let cards: Vec<(Card, Ipv4Addr)> = cards
            .into_iter()
            .filter_map(|card| card.v4().map(|own| (card, own)))
            .collect();
        if cards.is_empty() {
            report.troubles.push(Trouble::NoCard);
            return;
        }
        let mut to: Vec<Ipv4Addr> = Vec::new();
        for way in &packet.to {
            match way {
                To::Group => {
                    if let Some(IpAddr::V4(group)) = packet.group {
                        to.push(group);
                    }
                }
                // Not the broadcast address of the card's own network: a camera with its factory
                // address is in another one and hears only this.
                To::Broadcast => to.push(Ipv4Addr::BROADCAST),
                To::OneAddress => {}
            }
        }
        if let Some(hear) = &packet.hear {
            self.hear_all(hear, &cards, report);
        }
        if !to.is_empty() {
            for (card, own) in &cards {
                match card::to_everybody(*own) {
                    Ok(socket) => {
                        let ear = self.sockets.len();
                        self.sockets.push(Ear::new(socket, Some(card.clone())));
                        for after in times(&packet.again_ms) {
                            self.sends.extend(to.iter().map(|group| Due {
                                after,
                                ear,
                                to: (*group, packet.port).into(),
                            }));
                        }
                    }
                    Err(error) => report.troubles.push(Trouble::CardSilent {
                        card: card.name.clone(),
                        why: error.to_string(),
                    }),
                }
            }
        }
        self.cards = cards.into_iter().map(|(card, _)| card).collect();
    }

    fn hear_all(&mut self, hear: &Hear, cards: &[(Card, Ipv4Addr)], report: &mut Report) {
        let mut heard = HashSet::new();
        let mut wrong = None;
        for (card, own) in cards {
            // Two addresses on one card: what goes to everybody there would be heard twice.
            if !cfg!(windows) && heard.contains(&card.name) {
                continue;
            }
            match card::listener(hear, card, *own) {
                Ok((socket, alone)) => {
                    self.sockets
                        .push(Ear::new(socket, alone.then(|| card.clone())));
                    heard.insert(card.name.clone());
                }
                Err(error) => wrong = Some(error),
            }
        }
        let Some(error) = wrong else { return };
        report.troubles.push(match error.kind() {
            // Windows says "permission denied" when the other one wants the port for itself. None
            // of the searches uses a port that needs rights.
            io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied => {
                Trouble::PortHeld { port: hear.udp }
            }
            _ => Trouble::NotHeard {
                port: hear.udp,
                why: error.to_string(),
            },
        });
    }

    fn each(
        &mut self,
        packet: &Packet,
        addresses: Vec<IpAddr>,
        a_second: u32,
        report: &mut Report,
    ) {
        if !packet.to.contains(&To::OneAddress) {
            report.troubles.push(Trouble::NotThisWay);
            return;
        }
        let own = card::own_networks();
        let mut once = HashSet::new();
        let (asked, left) = manners::askable(
            addresses
                .into_iter()
                .filter(|address| once.insert(*address)),
            &[],
            &own,
        );
        report
            .troubles
            .extend(
                left.into_iter()
                    .map(|(address, why): (_, NotAsked)| Trouble::LeftOut {
                        address,
                        why: why.to_string(),
                    }),
            );
        let mut ears = [None, None];
        for v6 in [false, true] {
            if !asked.iter().any(|address| address.is_ipv6() == v6) {
                continue;
            }
            match card::to_each(v6) {
                Ok(socket) => {
                    ears[usize::from(v6)] = Some(self.sockets.len());
                    self.sockets.push(Ear::new(socket, None));
                }
                Err(error) => report.troubles.push(Trouble::CardSilent {
                    card: String::new(),
                    why: error.to_string(),
                }),
            }
        }
        // The repeats count as well: what goes out in a second is the sum.
        let repeats = u32::try_from(packet.again_ms.len())
            .unwrap_or(u32::MAX)
            .saturating_add(1);
        let gap = Duration::from_secs(1) / a_second.clamp(1, QUESTIONS_A_SECOND) * repeats;
        let mut nth = 0;
        for address in &asked {
            let Some(ear) = ears[usize::from(address.is_ipv6())] else {
                continue;
            };
            let first = gap * nth;
            nth += 1;
            self.sends
                .extend(times(&packet.again_ms).into_iter().map(|after| Due {
                    after: first + after,
                    ear,
                    to: (*address, packet.port).into(),
                }));
            self.asking = first;
        }
        self.cards = card::plain_cards();
        self.whose = Whose::Only(asked.into_iter().collect());
    }

    fn poll(&mut self, cx: &mut Context<'_>, report: &Mutex<Report>) -> Poll<Option<Heard>> {
        let started = *self.started.get_or_insert_with(Instant::now);
        loop {
            let mut report = report.lock().unwrap_or_else(PoisonError::into_inner);
            let blocked = self.send_what_is_due(cx, started, &mut report);
            if let Poll::Ready(Some(heard)) = self.receive(cx, &mut report) {
                return Poll::Ready(Some(heard));
            }
            drop(report);

            let end = started + self.asking + self.hear;
            let now = Instant::now();
            if now >= end {
                return Poll::Ready(None);
            }
            let next = match self.sends.front() {
                Some(send) if !blocked => (started + send.after).min(end),
                _ => end,
            };
            self.wake.as_mut().reset(next);
            if self.wake.as_mut().poll(cx).is_pending() {
                return Poll::Pending;
            }
        }
    }

    /// Sends what is due. `true` when a socket takes no more for now; it wakes us when it does.
    fn send_what_is_due(
        &mut self,
        cx: &mut Context<'_>,
        started: Instant,
        report: &mut Report,
    ) -> bool {
        while let Some(send) = self.sends.front().copied() {
            if Instant::now() < started + send.after {
                return false;
            }
            let Some(ear) = self.sockets.get(send.ear) else {
                self.sends.pop_front();
                continue;
            };
            match ear.socket.poll_send_to(cx, &self.bytes, send.to) {
                Poll::Pending => return true,
                Poll::Ready(Ok(_)) => report.sent += 1,
                // A port that was closed the last time: this is the answer to an earlier question,
                // and the next goes out all the same.
                Poll::Ready(Err(error))
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset
                    ) => {}
                Poll::Ready(Err(error)) => {
                    let why = error.to_string();
                    match &ear.card {
                        Some(card) => {
                            let card = card.name.clone();
                            if !report.troubles.iter().any(
                                |known| matches!(known, Trouble::CardSilent { card: of, .. } if *of == card),
                            ) {
                                report.troubles.push(Trouble::CardSilent { card, why });
                            }
                        }
                        // One of many addresses, such as one no route leads to. Silence would read
                        // as "asked, and nobody there".
                        None => {
                            let address = send.to.ip();
                            if self.unsent.insert(address) {
                                report.troubles.push(Trouble::LeftOut { address, why });
                            }
                        }
                    }
                }
            }
            self.sends.pop_front();
        }
        false
    }

    /// The next answer worth giving out. `Pending` when no socket has anything more; each of them
    /// wakes us then.
    fn receive(&mut self, cx: &mut Context<'_>, report: &mut Report) -> Poll<Option<Heard>> {
        let count = self.sockets.len();
        for step in 0..count {
            let index = (self.turn + step) % count;
            loop {
                let ear = &mut self.sockets[index];
                if ear.failures >= FAILURES {
                    break;
                }
                let mut buffer = ReadBuf::new(&mut self.buffer);
                let from = match ear.socket.poll_recv_from(cx, &mut buffer) {
                    Poll::Pending => break,
                    Poll::Ready(Ok(from)) => from,
                    Poll::Ready(Err(error)) => {
                        // Windows tells on the next reading that an earlier question met a closed
                        // port: one for each such address, and no fault of the socket.
                        if error.kind() != io::ErrorKind::ConnectionReset {
                            ear.failures += 1;
                            if ear.failures == FAILURES {
                                let port = ear.socket.local_addr().map_or(0, |own| own.port());
                                report.troubles.push(Trouble::NotHeard {
                                    port,
                                    why: error.to_string(),
                                });
                            }
                        }
                        continue;
                    }
                };
                ear.failures = 0;
                let length = buffer.filled().len();
                if let Some(heard) = self.take(index, length, from, report) {
                    self.turn = (index + 1) % count;
                    return Poll::Ready(Some(heard));
                }
            }
        }
        Poll::Pending
    }

    /// Whether this datagram is given out, and as what.
    fn take(
        &mut self,
        ear: usize,
        length: usize,
        from: SocketAddr,
        report: &mut Report,
    ) -> Option<Heard> {
        let bytes = &self.buffer[..length];
        let address = match from.ip() {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
            v4 => v4,
        };
        let own = self.cards.iter().find(|card| card.address == address);
        if let Some(own) = own
            && !self.bytes.is_empty()
            && *bytes == *self.bytes
        {
            if !report.heard_itself.contains(&own.name) {
                report.heard_itself.push(own.name.clone());
            }
            return None;
        }
        let near = card::card_of(&self.cards, address);
        let asked = match &self.whose {
            // A camera fresh from its box answers from its factory address, which is in no network
            // of ours; what comes from the public internet was not asked.
            Whose::Segment => near.is_some() || !manners::is_public(address),
            Whose::Only(asked) => asked.contains(&address),
        };
        if !asked || length == 0 || length > ANSWER_MAX {
            report.dropped += 1;
            return None;
        }
        let mut hash = DefaultHasher::new();
        (from.ip(), bytes).hash(&mut hash);
        if self.given.contains(&hash.finish()) {
            report.again += 1;
            return None;
        }
        let now = Instant::now();
        if self
            .second
            .0
            .is_none_or(|since| now.duration_since(since) >= Duration::from_secs(1))
        {
            self.second = (Some(now), 0);
        }
        // The second first: whoever makes up a new address for every datagram fills no table.
        let full = self.second.1 >= ANSWERS_A_SECOND;
        if full || *self.of_one.entry(address).or_default() >= ANSWERS_OF_ONE {
            report.dropped += 1;
            return None;
        }
        self.second.1 += 1;
        *self.of_one.entry(address).or_default() += 1;
        if self.given.len() < REMEMBERED {
            self.given.insert(hash.finish());
        }
        report.heard += 1;
        let card = self.sockets[ear]
            .card
            .as_ref()
            .or(near)
            .cloned()
            .unwrap_or_else(|| card::towards(&self.cards, address));
        Some(Heard {
            bytes: bytes.to_vec(),
            from,
            card,
            at: util::now_ms(),
        })
    }
}

impl Ear {
    fn new(socket: UdpSocket, card: Option<Card>) -> Ear {
        Ear {
            socket,
            card,
            failures: 0,
        }
    }
}

/// When a question goes out: at once, and again after each of these.
fn times(again_ms: &[u64]) -> Vec<Duration> {
    std::iter::once(0)
        .chain(again_ms.iter().copied())
        .map(Duration::from_millis)
        .collect()
}

#[cfg(test)]
mod tests;
