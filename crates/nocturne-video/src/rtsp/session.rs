//! One viewer's talk with one camera: signing in, choosing tracks, playing,
//! staying, leaving.
//!
//! The connection belongs to the caller, who may have it from a socket, out of
//! TLS, through a jump host or out of the lab. Everything here happens while
//! somebody waits for [`Session::next`]; no task runs behind anybody's back.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::Arc;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use bytes::BufMut;
use chrono::{DateTime, Utc};
use nocturne_transport::digest::{Basic, Login, Refusal, SignIn};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;

use super::link::{Event, Link};
use super::message::{First, Message, Verb};
use super::reader::{Line, Reader, WHOLE, is_picture};
use super::talk::{self, Talk};
use super::wire::Piece;
use crate::address::{Address, Joined};
use crate::error::{Error, said};
use crate::media::{Description, Unit};
use crate::rtp::{self, Packet, Said};
use crate::sdp::{self, Announcement, Section};
use crate::unpack::Unpacker;

/// Everything [`open`] has to know.
#[derive(Clone, Debug)]
pub struct Ask {
    /// The stream. A login beside the host cannot stand in it.
    pub url: Address,
    /// The login, `None` where nobody gave one.
    pub login: Option<Login>,
    /// Whether the password may travel in readable form.
    pub basic: Basic,
    /// What is wanted of the stream.
    pub tracks: Tracks,
    /// Whether somebody wants to speak through the camera.
    pub talk: bool,
    /// What this device type needs.
    pub manners: Manners,
}

impl Ask {
    /// The pictures of a stream and nothing else, without a login.
    pub fn new(url: Address) -> Self {
        Self {
            url,
            login: None,
            basic: Basic::Never,
            tracks: Tracks::default(),
            talk: false,
            manners: Manners::default(),
        }
    }
}

/// What is wanted of a stream. What is not is not set up: the camera never
/// sends it, so nothing behind this can hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tracks {
    /// The pictures.
    pub video: bool,
    /// The sound.
    pub sound: bool,
    /// What the camera says about its pictures (ONVIF metadata).
    pub metadata: bool,
}

impl Default for Tracks {
    /// The pictures alone.
    fn default() -> Self {
        Self {
            video: true,
            sound: false,
            metadata: false,
        }
    }
}

/// How a viewer says that it is still there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeepAlive {
    /// `GET_PARAMETER` without a body, what most cameras expect.
    #[default]
    GetParameter,
    /// `OPTIONS`.
    Options,
}

impl KeepAlive {
    fn verb(self) -> Verb {
        match self {
            Self::GetParameter => Verb::GetParameter,
            Self::Options => Verb::Options,
        }
    }

    fn other(self) -> Self {
        match self {
            Self::GetParameter => Self::Options,
            Self::Options => Self::GetParameter,
        }
    }
}

/// What a device type needs, from its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manners {
    /// Who we say we are. Some devices answer nobody without a name.
    pub agent: String,
    /// The first way to stay; where it is refused the other one is used.
    pub keep_alive: KeepAlive,
    /// Every so many seconds; 0 leaves it to what the camera itself says. It
    /// is never less often than the camera asks for.
    pub every_s: u16,
    /// The device plays recordings the way ONVIF describes (`onvif-replay`).
    pub onvif_replay: bool,
}

impl Default for Manners {
    fn default() -> Self {
        Self {
            agent: format!("Nocturne/{}", env!("CARGO_PKG_VERSION")),
            keep_alive: KeepAlive::default(),
            every_s: 0,
            onvif_replay: false,
        }
    }
}

/// What to play, and how.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Play {
    /// From where.
    pub from: From,
    /// How fast, and with a minus backwards; `None` says nothing about it.
    pub scale: Option<f32>,
    /// `Some(false)`: a film as fast as the connection carries it, and whoever
    /// reads it keeps the time.
    pub rate_control: Option<bool>,
    /// Which pictures.
    pub frames: Frames,
    /// A jump throws away what is under way.
    pub at_once: bool,
}

/// Where playing begins.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum From {
    /// The present.
    #[default]
    Now,
    /// So many seconds behind the beginning of a film.
    Npt(f64),
    /// A moment by the recorder's clock, in UTC. Playing backwards the end
    /// lies before the start.
    Clock {
        /// The first moment.
        start: DateTime<Utc>,
        /// The last one, if there is one.
        end: Option<DateTime<Utc>>,
    },
}

/// Which pictures a recorder is asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Frames {
    /// Every one.
    #[default]
    All,
    /// Only those that stand by themselves.
    Whole,
    /// The same, with at least so many milliseconds of film between two.
    WholeEvery(u32),
}

/// What a track carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    /// Pictures.
    Video,
    /// Sound.
    Sound,
    /// Documents about what is in the picture.
    Metadata,
    /// Something nobody here knows.
    Other,
}

/// One track of a stream as the camera announced it.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Its number, by which its units name it ([`Unit::track`]).
    pub number: u8,
    /// What it carries.
    pub media: Media,
    /// Whether it is being read, and if not, why.
    pub state: TrackState,
    /// As far as it is known before the first unit.
    pub description: Option<Arc<Description>>,
}

/// Whether a track is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrackState {
    /// Its units come.
    Running,
    /// It is there and nobody asked for it.
    NotAsked,
    /// It was asked for and cannot be read; the sentence says why.
    Unreadable(String),
}

/// What was counted since the connection began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Bytes that arrived.
    pub received: u64,
    /// Packets the camera numbered and never sent: it, or the way, is too
    /// slow.
    pub packets_lost: u64,
    /// Pictures left out because they, or one they lean on, were broken.
    pub pictures_dropped: u64,
    /// Bytes that were no part of the protocol.
    pub garbled: u64,
    /// Packets nobody here knows what to do with.
    pub odd_packets: u64,
}

/// For an answer, or for the next byte of it. Cameras that wake from saving
/// power take some three seconds.
const ANSWER: Duration = Duration::from_secs(10);
/// For an answer that may lie behind film that is still under way.
const ANSWER_BEHIND_FILM: Duration = Duration::from_secs(30);
/// Without a byte for so long, a playing stream has ended and nobody said so.
/// The slowest cameras send a picture in five seconds, and a report of the
/// time in between.
const QUIET: Duration = Duration::from_secs(15);
/// What a camera allows that does not say (RFC 2326, 12.37).
const TIMEOUT: u32 = 60;
/// Our reports go out this often (RFC 3550, 6.2).
const REPORTS: Duration = Duration::from_secs(5);
/// The last picture of a film was announced and its last packet does not say
/// that it is the last: so long it is waited for.
const ENDING: Duration = Duration::from_secs(1);
/// A goodbye is not waited for any longer.
const GOODBYE: Duration = Duration::from_secs(1);
/// Units that wait while an answer is waited for. What comes beyond is left
/// out and counts as missing: two whole pictures of the largest kind.
const MAX_HELD: usize = 16 * 1024 * 1024;
/// What a unit costs beside its body: a camera can send sounds of one byte by
/// the million.
const UNIT: usize = 256;
/// What may wait to be written, before more of it is left out: a camera that
/// takes nothing is not told anything.
const MAX_OUT: usize = 64 * 1024;
/// Away for longer than this, whoever reads was busy with something else, and
/// what it did not read says nothing about the camera.
const AWAY: Duration = Duration::from_secs(1);

const BACKCHANNEL: &str = "www.onvif.org/ver20/backchannel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The tracks are set up, or a film is over.
    Ready,
    Playing,
    Paused,
    /// After an error, or a goodbye.
    Over,
}

/// A stream that is open. Dropping it says goodbye as far as that is possible
/// without waiting; [`close`](Self::close) waits for the camera's answer, so
/// that its place is free again for certain.
pub struct Session {
    link: Link,
    door: SignIn,
    manners: Manners,
    talks: bool,
    /// What was asked for, and what stands for all of its tracks.
    asked: Address,
    whole: Address,
    session: Option<String>,
    number: u32,
    /// Our own name among the senders (SSRC).
    viewer: u32,
    tracks: Vec<Track>,
    readers: Vec<Reader>,
    talk: Option<Talk>,
    /// The camera answered as if it sent beside the connection.
    beside: bool,
    line: Line,
    ready: VecDeque<Unit>,
    /// Bytes in `ready`.
    held: usize,
    /// What arrives belongs to what was played before.
    old: bool,
    /// The camera refused to play from another place, and still sends what it
    /// was asked for before that.
    still: bool,
    state: State,
    /// Why it is over, told once everything before it was handed on.
    fate: Option<Error>,
    /// The lowest byte of the number of the last `PLAY`, by which a recorder
    /// marks what it sends.
    played: Option<u8>,
    played_at: Instant,
    /// Since when a picture is waited for.
    waiting: Instant,
    polled: Instant,
    alive: Alive,
    strangers: u64,
}

/// Saying that we are still there.
struct Alive {
    every: Duration,
    next: Instant,
    reports: Instant,
    way: Option<KeepAlive>,
    other: Option<KeepAlive>,
    /// The number of the last one, until it is answered.
    asked: Option<u32>,
}

/// Opens a stream over a connection to the camera: asks what there is, signs
/// in, and sets up the tracks that are wanted. Nothing plays yet.
///
/// A login is sent once. What a camera says to it is final until a person
/// decides otherwise.
pub async fn open<S>(io: S, ask: Ask) -> Result<Session, Error>
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let now = Instant::now();
    let mut session = Session {
        link: Link::new(Box::pin(io)),
        door: SignIn::new(ask.login, ask.basic),
        alive: Alive {
            every: Duration::from_secs(u64::from(TIMEOUT / 2)),
            next: now,
            reports: now,
            way: Some(ask.manners.keep_alive),
            other: Some(ask.manners.keep_alive.other()),
            asked: None,
        },
        manners: Manners {
            agent: one_line(&ask.manners.agent),
            ..ask.manners
        },
        talks: ask.talk,
        whole: ask.url.clone(),
        asked: ask.url,
        session: None,
        number: 0,
        viewer: any_number(),
        tracks: Vec::new(),
        readers: Vec::new(),
        talk: None,
        beside: false,
        line: Line::new(true),
        ready: VecDeque::new(),
        held: 0,
        old: false,
        still: false,
        state: State::Ready,
        fate: None,
        played: None,
        played_at: now,
        waiting: now,
        polled: now,
        strangers: 0,
    };
    session.what_it_can().await?;
    let announced = session.describe().await?;
    session.set_up(&announced, ask.tracks).await?;
    Ok(session)
}

/// A number nobody can foresee: two viewers of one camera must not share one.
fn any_number() -> u32 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new().hash_one(0_u8) as u32 | 1
}

fn one_line(text: &str) -> String {
    text.chars().filter(|sign| !sign.is_control()).collect()
}

impl Session {
    /// What the camera calls the area it guards, where it asked for a login:
    /// by this it is recognised the next time. Often its serial number.
    pub fn realm(&self) -> Option<String> {
        self.door.realm()
    }

    /// What the camera announced, in its order.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// What was counted so far.
    pub fn counts(&self) -> Counts {
        let sum = |count: fn(&Reader) -> u64| self.readers.iter().map(count).sum::<u64>();
        Counts {
            received: self.link.received,
            packets_lost: sum(|reader| u64::from(reader.sequence.lost)),
            pictures_dropped: sum(Reader::dropped),
            garbled: self.link.wire.lost,
            odd_packets: self.strangers + sum(|reader| reader.odd_in_all),
        }
    }

    /// `OPTIONS`: what the camera does. It costs no login, and a camera that
    /// does not answer it properly can still have a stream.
    async fn what_it_can(&mut self) -> Result<(), Error> {
        let at = self.asked.clone();
        let answer = self.ask(Verb::Options, &at, &[]).await?;
        let public = answer.text("public").unwrap_or_default();
        let lists = |verb: Verb| {
            public
                .split(',')
                .any(|known| known.trim().eq_ignore_ascii_case(verb.name()))
        };
        let alive = &mut self.alive;
        if let (Some(way), Some(other)) = (alive.way, alive.other)
            && !lists(way.verb())
            && lists(other.verb())
        {
            (alive.way, alive.other) = (Some(other), None);
        }
        Ok(())
    }

    /// `DESCRIBE`: what is in the stream.
    async fn describe(&mut self) -> Result<Announcement, Error> {
        let mut lines = vec![("Accept", "application/sdp".to_owned())];
        if self.talks {
            lines.push(("Require", BACKCHANNEL.to_owned()));
        }
        let mut followed = false;
        let answer = loop {
            let at = self.asked.clone();
            let answer = self.ask(Verb::Describe, &at, &lines).await?;
            match answer.code() {
                Some(300..=399) if !followed => {
                    followed = true;
                    self.asked = self.redirected(&answer)?;
                }
                Some(551) if self.talks => return Err(no_talk()),
                code => {
                    self.judge(Verb::Describe, code)?;
                    break answer;
                }
            }
        };
        let base = ["content-base", "content-location"]
            .into_iter()
            .filter_map(|name| answer.text(name))
            .find(|base| !base.is_empty());
        // Of a base with another device in it only the path counts, for the
        // rest is asked on this very connection: cameras behind a translated
        // address write their inner one.
        let base = base.and_then(|base| self.asked.based(base));
        self.whole = base.map_or_else(|| self.asked.clone(), |base| base.address);
        Announcement::read(&answer.body)
            .ok_or_else(|| Error::NotOffered("the camera names nothing in this stream".to_owned()))
    }

    /// Another address of the same device is followed, once. Another device is
    /// not: the login would go along.
    fn redirected(&self, answer: &Message) -> Result<Address, Error> {
        let there = answer
            .text("location")
            .and_then(|there| Address::take_apart(there).ok())
            .map(|(there, _)| there)
            .ok_or(Error::NotFound)?;
        if there.place().eq_ignore_ascii_case(&self.asked.place())
            && there.tls() == self.asked.tls()
        {
            return Ok(there);
        }
        Err(Error::Elsewhere {
            ours: self.asked.place(),
            named: there.place(),
        })
    }

    /// `SETUP` for every track that is wanted and can be read.
    async fn set_up(&mut self, announced: &Announcement, wanted: Tracks) -> Result<(), Error> {
        let base = self.whole.clone();
        let mut chosen: Vec<(u8, Reader, &Section)> = Vec::new();
        for (section, number) in announced.sections.iter().zip(0..) {
            if section.talk {
                continue;
            }
            let (media, asked) = match section.media {
                sdp::Media::Video => (Media::Video, wanted.video),
                sdp::Media::Audio => (Media::Sound, wanted.sound),
                sdp::Media::Application => (Media::Metadata, wanted.metadata),
                sdp::Media::Other => (Media::Other, false),
            };
            let taken = chosen
                .iter()
                .any(|(_, _, other)| other.media == section.media);
            let mut track = Track {
                number,
                media,
                state: TrackState::NotAsked,
                description: None,
            };
            if asked && !taken {
                track.state = match first_readable(section) {
                    Ok((format, unpacker)) => {
                        let reader = Reader::new(number, (0, 1), section, format, unpacker);
                        track.description.clone_from(&reader.description);
                        chosen.push((number, reader, section));
                        TrackState::Running
                    }
                    Err(why) => TrackState::Unreadable(why),
                };
            }
            self.tracks.push(track);
        }
        if let Some(track) = self.tracks.iter().find(|track| {
            let size = track.description.as_ref();
            size.is_some_and(|size| size.too_large())
        }) {
            let size = track.description.as_deref();
            return Err(Error::TooLarge {
                width: size.map_or(0, |size| size.width),
                height: size.map_or(0, |size| size.height),
            });
        }
        // Pictures that were asked for and are not there are the end; sound
        // that is not there is a word in the list of tracks.
        if wanted.video && !chosen.iter().any(|(_, reader, _)| reader.pictures) {
            let why = self.tracks.iter().find_map(|track| match &track.state {
                TrackState::Unreadable(why) if track.media == Media::Video => Some(why.clone()),
                _ => None,
            });
            let why = why.unwrap_or_else(|| "there are no pictures in this stream".to_owned());
            return Err(Error::NotOffered(why));
        }
        let ours = announced.sections.iter().find(|section| section.talk);
        let ours = match ours {
            Some(section) if self.talks => {
                Some((section, talk::format(section).map_err(Error::NotOffered)?))
            }
            None if self.talks => return Err(no_talk()),
            _ => None,
        };
        if chosen.is_empty() && ours.is_none() {
            return Err(Error::NotOffered(
                "nothing of what was asked for is in this stream".to_owned(),
            ));
        }
        let mut channel = 0;
        for (_, mut reader, section) in chosen {
            reader.channels = self.set_up_one(&base, section, channel, false).await?;
            channel += 2;
            self.link.wire.expect(reader.channels.0);
            self.link.wire.expect(reader.channels.1);
            self.readers.push(reader);
        }
        if let Some((section, format)) = ours {
            let channels = self.set_up_one(&base, section, channel, true).await?;
            self.link.wire.expect(channels.1);
            self.talk = Talk::new(format, channels.0, self.viewer);
        }
        if let Some(control) = &announced.control
            && let Some(whole) = base.named(control, Joined::Behind)
        {
            self.whole = whole.address;
        }
        Ok(())
    }

    async fn set_up_one(
        &mut self,
        base: &Address,
        section: &Section,
        channel: u8,
        talk: bool,
    ) -> Result<(u8, u8), Error> {
        let control = section.control.as_deref().unwrap_or_default();
        let transport = format!("RTP/AVP/TCP;unicast;interleaved={channel}-{}", channel + 1);
        let mut lines = vec![("Transport", transport)];
        if talk {
            lines.push(("Require", BACKCHANNEL.to_owned()));
        } else if self.manners.onvif_replay {
            lines.push(("Require", "onvif-replay".to_owned()));
        }
        let mut code = None;
        let mut tried: Option<Address> = None;
        for joined in [Joined::Behind, Joined::Replacing] {
            let Some(named) = base.named(control, joined) else {
                return Err(Error::NotFound);
            };
            if tried.as_ref() == Some(&named.address) {
                break;
            }
            let answer = self.ask(Verb::Setup, &named.address, &lines).await?;
            tried = Some(named.address);
            code = answer.code();
            // Two ways to read how the name of a track goes with the address
            // of the stream: after "no such stream" the other one is tried.
            if code == Some(404) {
                continue;
            }
            if code == Some(551) {
                return Err(if talk { no_talk() } else { no_replay() });
            }
            self.judge(Verb::Setup, code)?;
            let said = answer.transport().unwrap_or_default();
            self.beside |= said.beside && said.channels.is_none();
            return Ok(said.channels.unwrap_or((channel, channel + 1)));
        }
        self.judge(Verb::Setup, code)?;
        Err(Error::NotFound)
    }

    /// Plays, or jumps to another place of the film. Where the camera refuses,
    /// nothing plays, and another place can be asked for.
    ///
    /// Wait for it to the end: whoever leaves in the middle has to play again,
    /// for until an answer came what arrives is taken for the film before.
    pub async fn play(&mut self, play: Play) -> Result<(), Error> {
        if self.state == State::Over {
            return Err(self.fate.take().unwrap_or(Error::Closed));
        }
        let mut lines = Vec::new();
        if self.manners.onvif_replay {
            lines.push(("Require", "onvif-replay".to_owned()));
        }
        if self.talk.is_some() {
            lines.push(("Require", BACKCHANNEL.to_owned()));
        }
        lines.push(("Range", range(play.from)));
        if let Some(scale) = play.scale.filter(|scale| scale.is_finite()) {
            lines.push(("Scale", format!("{scale:.3}")));
        }
        if let Some(control) = play.rate_control {
            let control = if control { "yes" } else { "no" };
            lines.push(("Rate-Control", control.to_owned()));
        }
        match play.frames {
            Frames::All => {}
            Frames::Whole => lines.push(("Frames", "intra".to_owned())),
            Frames::WholeEvery(ms) => lines.push(("Frames", format!("intra/{ms}"))),
        }
        if play.at_once {
            lines.push(("Immediate", "yes".to_owned()));
        }
        let live = play.from == From::Now;
        let before = self.played;
        let flows = self.state == State::Playing || self.still;
        if let Some(before) = before {
            for reader in &mut self.readers {
                reader.jump(before);
            }
            self.line.jump(live);
            self.ready.clear();
            self.held = 0;
            self.old = flows;
        } else {
            self.line = Line::new(live);
        }
        // A recorder marks its film with the lowest byte of this number. Were it
        // the same as last time, what is asked for now would be thrown away as
        // what was asked for before; signing it anew takes one number more.
        if let Some(before) = before
            && [1, 2].contains(&before.wrapping_sub(self.number as u8))
        {
            self.number += 2;
        }
        // Pictures can come before the answer does.
        self.state = State::Playing;
        self.played = Some(0);
        self.clocks();
        let at = self.whole.clone();
        let answer = self.ask(Verb::Play, &at, &lines).await;
        self.old = false;
        let result = answer.and_then(|answer| match answer.code() {
            Some(551) => Err(no_replay()),
            Some(457) => Err(Error::NotOffered(
                "the camera does not play from this moment".to_owned(),
            )),
            code => self.judge(Verb::Play, code),
        });
        if let Err(error) = result {
            if self.state != State::Over {
                self.state = State::Ready;
            }
            (self.played, self.still) = (before, flows);
            return Err(error);
        }
        self.still = false;
        self.played = Some(self.number as u8);
        self.clocks();
        Ok(())
    }

    /// From now on a picture is waited for.
    fn clocks(&mut self) {
        let now = Instant::now();
        (self.played_at, self.waiting, self.polled) = (now, now, now);
        self.alive.next = now + self.alive.every;
        self.alive.reports = now + REPORTS;
    }

    /// Holds a film where it is. Go on waiting for [`next`](Self::next) all
    /// the same: it keeps the place at the camera.
    pub async fn pause(&mut self) -> Result<(), Error> {
        if self.state != State::Playing {
            return Ok(());
        }
        let at = self.whole.clone();
        let answer = self.ask(Verb::Pause, &at, &[]).await?;
        self.judge(Verb::Pause, answer.code())?;
        self.state = State::Paused;
        Ok(())
    }

    /// The next unit. `None` at the end of a film, after which another
    /// [`play`](Self::play) can follow, and for ever after an error. Behind the
    /// end nothing says any more that somebody is there, so a recorder that is
    /// asked again after a minute may have given the place away
    /// ([`Error::Closed`]).
    ///
    /// Nothing is lost when the one who waits goes away and comes back, so it
    /// can stand in a `select!`.
    pub async fn next(&mut self) -> Option<Result<Unit, Error>> {
        let now = Instant::now();
        if now > self.polled + AWAY {
            self.waiting = now;
        }
        poll_fn(|cx| self.poll_next(cx)).await
    }

    fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Unit, Error>>> {
        loop {
            self.polled = Instant::now();
            if let Some(unit) = self.ready.pop_front() {
                self.held = self.held.saturating_sub(unit.body.len() + UNIT);
                return Poll::Ready(Some(Ok(unit)));
            }
            if let Some(error) = self.fate.take() {
                return Poll::Ready(Some(Err(error)));
            }
            if matches!(self.state, State::Over | State::Ready) {
                return Poll::Ready(None);
            }
            let playing = self.state == State::Playing;
            if playing && !self.readers.is_empty() && self.readers.iter().all(|r| r.finished) {
                if self.line.live {
                    // The camera says goodbye to somebody who wanted to stay.
                    self.end(Error::Closed);
                } else {
                    self.state = State::Ready;
                }
                continue;
            }
            let patience = (playing && !self.readers.is_empty()).then_some((QUIET, self.played_at));
            match ready!(self.step(cx, patience)) {
                Ok(Some(answer)) => self.stray(&answer),
                Ok(None) => {}
                Err(error) => self.end(error),
            }
        }
    }

    /// It is over. A picture that is still open stays unsaid: nobody can tell
    /// whether the rest of it was under way, and the last picture of a dead
    /// stream is the one a person looks at longest.
    fn end(&mut self, error: Error) {
        let nothing_came = !self.readers.iter().any(|reader| reader.sequence.begun());
        self.fate = Some(match error {
            Error::Silent if self.beside && nothing_came => Error::NotOffered(
                "the camera sends its pictures beside the connection only, over UDP".to_owned(),
            ),
            error => error,
        });
        self.state = State::Over;
    }

    /// Speaks: samples of 16 bits, 8,000 a second. They go out at their own
    /// pace while somebody waits for [`next`](Self::next).
    pub fn say(&mut self, samples: &[i16]) -> Result<(), Error> {
        match &mut self.talk {
            Some(talk) if self.state == State::Playing => {
                talk.say(samples);
                Ok(())
            }
            Some(_) => Err(Error::Closed),
            None => Err(no_talk()),
        }
    }

    /// Says goodbye and waits a moment for the answer, so that the place is
    /// free when the next one comes.
    pub async fn close(mut self) {
        if self.session.is_some() && !self.link.ended() {
            self.old = true;
            let lines = self.goodbye();
            let at = self.whole.clone();
            let _ = tokio::time::timeout(GOODBYE, self.ask(Verb::Teardown, &at, &lines)).await;
        }
        self.session = None;
    }

    fn goodbye(&self) -> Vec<(&'static str, String)> {
        let talk = self.talk.is_some();
        talk.then(|| ("Require", BACKCHANNEL.to_owned()))
            .into_iter()
            .collect()
    }

    /// Sends a request and waits for its answer, whatever else comes in
    /// between. Signs it when it is asked to, and sends it a second time only
    /// for that.
    async fn ask(
        &mut self,
        verb: Verb,
        at: &Address,
        lines: &[(&str, String)],
    ) -> Result<Box<Message>, Error> {
        let uri = at.sent();
        let begun = Instant::now();
        let mut anew = false;
        let long = match self.state {
            State::Playing => ANSWER_BEHIND_FILM,
            _ => ANSWER,
        };
        loop {
            let number = self.write(verb, &uri, lines)?;
            let answer = poll_fn(|cx| {
                loop {
                    if Instant::now() >= begun + long {
                        return Poll::Ready(Err(Error::Silent));
                    }
                    let answer = match ready!(self.step(cx, Some((ANSWER, begun)))) {
                        Ok(Some(answer)) => answer,
                        Ok(None) => continue,
                        Err(error) => return Poll::Ready(Err(error)),
                    };
                    // An answer without a number can only be meant for the one
                    // question there is.
                    if answer.number().is_none_or(|answered| answered == number) {
                        return Poll::Ready(Ok(answer));
                    }
                    self.stray(&answer);
                }
            })
            .await
            .inspect_err(|_| self.state = State::Over)?;
            if let Some((id, timeout)) = answer.session() {
                // It may be another than before: the newest counts.
                self.session = Some(id.to_owned());
                self.stay(timeout.unwrap_or(TIMEOUT));
            }
            match answer.code() {
                Some(401) => {
                    let asked = answer.lines("www-authenticate");
                    self.door.refused(asked).map_err(|why| {
                        self.state = State::Over;
                        self.refusal(&why)
                    })?;
                    anew = true;
                }
                code => {
                    // OPTIONS is answered to everybody: that says nothing
                    // about the login, unless it was asked for it. And who was
                    // asked, and then hears that there is no such stream, was
                    // let in.
                    let let_in = match code {
                        Some(200..=299) => anew || verb != Verb::Options,
                        Some(404 | 453 | 461 | 551) => anew,
                        _ => false,
                    };
                    if let_in {
                        self.door.accepted();
                    }
                    return Ok(answer);
                }
            }
        }
    }

    fn refusal(&self, why: &Refusal) -> Error {
        // A camera chooses its realm, and could choose what it was asked by.
        let own = |realm: &String| {
            // Before and after it is cleaned: signs nobody sees can stand
            // between the letters of a password.
            let clean = said(realm.as_bytes());
            let repeats = self.asked.repeated_in(realm) || self.asked.repeated_in(&clean);
            (!repeats).then_some(clean)
        };
        match why {
            Refusal::NoLogin { realm } | Refusal::Refused { realm } => {
                Error::Refused { realm: own(realm) }
            }
            Refusal::OnlyBasic { realm } => Error::OnlyBasic { realm: own(realm) },
            Refusal::OtherRealm { realm } => Error::OtherRealm { realm: own(realm) },
            Refusal::Unknown { .. } => Error::NotOffered(
                "the camera offers no way to sign in that is known here".to_owned(),
            ),
            Refusal::Unsendable => Error::NotOffered(why.to_string()),
        }
    }

    /// What an answer's code means to a person. The camera's own words are not
    /// repeated: they can hold the address it was asked by.
    fn judge(&self, verb: Verb, code: Option<u16>) -> Result<(), Error> {
        Err(match code {
            Some(200..=299) => return Ok(()),
            Some(403) => Error::NotAllowed,
            Some(404 | 410) => Error::NotFound,
            Some(453 | 503) => Error::Full,
            Some(454) => Error::Closed,
            Some(461) => Error::NotOffered(
                "the camera does not send its pictures inside the connection".to_owned(),
            ),
            Some(code) => {
                Error::NotOffered(format!("the camera answers {} with {code}", verb.name()))
            }
            None => Error::Closed,
        })
    }

    /// Writes a request and gives back its number.
    fn write(&mut self, verb: Verb, uri: &str, lines: &[(&str, String)]) -> Result<u32, Error> {
        let signed = self
            .door
            .sign(verb.name(), uri)
            .map_err(|why| self.refusal(&why))?;
        self.number += 1;
        let number = self.number;
        let out = &mut self.link.out;
        out.put_slice(format!("{} {uri} RTSP/1.0\r\nCSeq: {number}\r\n", verb.name()).as_bytes());
        if let Some(signed) = signed {
            out.put_slice(b"Authorization: ");
            out.put_slice(signed.as_bytes());
            out.put_slice(b"\r\n");
        }
        if let Some(session) = &self.session {
            out.put_slice(format!("Session: {session}\r\n").as_bytes());
        }
        out.put_slice(format!("User-Agent: {}\r\n", self.manners.agent).as_bytes());
        for (name, value) in lines {
            out.put_slice(format!("{name}: {value}\r\n").as_bytes());
        }
        out.put_slice(b"\r\n");
        Ok(number)
    }

    fn stay(&mut self, timeout: u32) {
        let half = u64::from(timeout / 2).max(1);
        let ours = u64::from(self.manners.every_s);
        let every = if ours == 0 { half } else { half.min(ours) };
        self.alive.every = Duration::from_secs(every);
    }

    /// One thing that happens on the connection. An answer is given back:
    /// whoever asked knows what it means.
    fn step(
        &mut self,
        cx: &mut Context<'_>,
        patience: Option<(Duration, Instant)>,
    ) -> Poll<Result<Option<Box<Message>>, Error>> {
        let due = self.due();
        Poll::Ready(match ready!(self.link.poll(cx, due, patience))? {
            Event::Piece(Piece::Packet { channel, bytes }) => {
                self.packet(channel, &bytes).map(|()| None)
            }
            Event::Piece(Piece::Message(message)) => {
                if let First::Request { method, .. } = &message.first {
                    self.asked_by_the_camera(method, message.number());
                    Ok(None)
                } else {
                    Ok(Some(message))
                }
            }
            Event::Due => self.on_time().map(|()| None),
            Event::Ended => Err(Error::Closed),
        })
    }

    /// The next moment at which something has to be done without the camera.
    fn due(&self) -> Option<Instant> {
        if !matches!(self.state, State::Playing | State::Paused) {
            return None;
        }
        let talk = self.talk.as_ref().and_then(Talk::due);
        [self.alive.next, self.alive.reports]
            .into_iter()
            .chain(talk)
            .chain(self.ends_at())
            .chain(self.whole_by())
            .min()
    }

    fn ends_at(&self) -> Option<Instant> {
        let mut readers = self.readers.iter();
        let ending = readers.any(|reader| reader.ending() && !reader.finished);
        ending.then(|| self.link.read_at + ENDING)
    }

    /// Until when a picture has to come.
    fn whole_by(&self) -> Option<Instant> {
        let waits = self.state == State::Playing
            && self.line.live
            && self.readers.iter().any(|reader| reader.pictures);
        waits.then(|| self.waiting + WHOLE)
    }

    fn on_time(&mut self) -> Result<(), Error> {
        let now = Instant::now();
        let room = self.link.out.len() < MAX_OUT;
        if let Some(talk) = &mut self.talk
            && talk.due().is_some_and(|due| due <= now)
        {
            talk.send(now, &mut self.link.out, room);
        }
        if self.alive.reports <= now {
            self.alive.reports = now + REPORTS;
            for reader in self.readers.iter().filter(|_| room) {
                if let Some(arrived) = reader.arrived(self.viewer, now) {
                    let report = arrived.report();
                    self.link.out.put_slice(&[b'$', reader.channels.1]);
                    self.link.out.put_u16(report.len() as u16);
                    self.link.out.put_slice(&report);
                }
            }
        }
        if self.alive.next <= now {
            self.alive.next = now + self.alive.every;
            if room {
                self.still_here();
            }
        }
        if self.ends_at().is_some_and(|at| at <= now) {
            for reader in &mut self.readers {
                if reader.ending() && !reader.finished {
                    reader.end(self.link.read_at, &mut self.line, &mut self.ready);
                }
            }
        }
        if self.whole_by().is_some_and(|by| by <= now) {
            return Err(Error::NotOffered(
                "the camera sends no picture that could be shown by itself".to_owned(),
            ));
        }
        Ok(())
    }

    /// Says that somebody still watches.
    fn still_here(&mut self) {
        let Some(way) = self.alive.way else { return };
        let uri = self.whole.sent();
        // A login that cannot be signed with any more keeps the stream it has.
        if let Ok(number) = self.write(way.verb(), &uri, &[]) {
            self.alive.asked = Some(number);
        } else {
            self.alive.way = None;
        }
    }

    /// An answer nobody waits for: to a sign of life, or a second one to
    /// something that was answered long ago.
    fn stray(&mut self, answer: &Message) {
        let (Some(asked), Some(code)) = (self.alive.asked, answer.code()) else {
            return;
        };
        let to_this = answer.number() == Some(asked);
        match code {
            // Only the door knows whether the nonce was used up or the password
            // is another by now. With that one it is not tried again in any
            // other way either: the camera counts, and locks.
            401 if to_this || answer.number().is_none() => {
                self.alive.asked = None;
                let asked = answer.lines("www-authenticate");
                if self.door.refused(asked).is_ok() {
                    self.still_here();
                } else {
                    self.alive.way = None;
                }
            }
            // Some refuse it under the number of an older request.
            400.. if answer.number().is_none_or(|number| number <= asked) => {
                self.alive.asked = None;
                self.alive.way = self.alive.other.take();
                self.alive.next = Instant::now();
            }
            _ if to_this => {
                self.alive.asked = None;
                self.door.accepted();
            }
            _ => {}
        }
    }

    /// Some recorders ask whether their viewer is still there.
    fn asked_by_the_camera(&mut self, method: &str, number: Option<u32>) {
        if self.link.out.len() >= MAX_OUT {
            return;
        }
        let first = match method {
            "OPTIONS" | "GET_PARAMETER" => "200 OK",
            _ => "501 Not Implemented",
        };
        let number = number.unwrap_or(0);
        let answer = format!("RTSP/1.0 {first}\r\nCSeq: {number}\r\n\r\n");
        self.link.out.put_slice(answer.as_bytes());
    }

    fn packet(&mut self, channel: u8, bytes: &[u8]) -> Result<(), Error> {
        if self.old {
            return Ok(());
        }
        let now = self.link.read_at;
        if rtp::is_report(bytes) {
            self.reported(channel, bytes, now);
            return Ok(());
        }
        let Some(packet) = Packet::read(bytes) else {
            self.strangers += 1;
            return Ok(());
        };
        let on_it = |reader: &Reader| reader.channels.0 == channel;
        let several = self.readers.iter().filter(|reader| on_it(reader)).count() > 1;
        // Some put all their tracks on one channel; then the kind of the
        // packet tells them apart.
        let reader = self
            .readers
            .iter_mut()
            .find(|reader| on_it(reader) && (!several || reader.knows(packet.kind)));
        let Some(reader) = reader else {
            self.strangers += 1;
            return Ok(());
        };
        if self.held > MAX_HELD {
            return Ok(());
        }
        let before = self.ready.len();
        let read = reader.packet(&packet, now, &mut self.line, &mut self.ready);
        for unit in self.ready.iter().skip(before) {
            self.held += unit.body.len() + UNIT;
            if is_picture(unit.kind) {
                self.waiting = now;
            }
        }
        read
    }

    fn reported(&mut self, channel: u8, bytes: &[u8], now: Instant) {
        for said in rtp::reports(bytes) {
            let on_it =
                |reader: &Reader| reader.channels.0 == channel || reader.channels.1 == channel;
            match said {
                Said::Clock {
                    source,
                    at,
                    ntp,
                    timestamp,
                } => {
                    // The name of the sender only tells tracks on one channel
                    // apart; many cameras write another one into their reports.
                    let readers = || self.readers.iter().enumerate();
                    let named = readers().find(|(_, r)| on_it(r) && r.source() == source);
                    let found = named.or_else(|| readers().find(|(_, r)| on_it(r)));
                    if let Some(at_index) = found.map(|(index, _)| index) {
                        self.readers[at_index].reported(timestamp, at, ntp, now);
                    }
                }
                Said::Bye => {
                    for reader in &mut self.readers {
                        if on_it(reader) && !reader.finished {
                            reader.end(now, &mut self.line, &mut self.ready);
                        }
                    }
                }
            }
        }
        // Both are known by the camera's clock: the sound goes to where the
        // picture is.
        let mut readers = self.readers.iter();
        let picture = readers
            .find(|reader| reader.pictures)
            .and_then(Reader::moment);
        if let Some(picture) = picture.filter(|_| self.line.live) {
            for reader in self.readers.iter_mut().filter(|reader| reader.sound()) {
                reader.beside(picture);
            }
        }
    }
}

impl Drop for Session {
    /// A camera that hears no goodbye keeps the place taken for a minute, and
    /// some send the old stream into the next connection.
    fn drop(&mut self) {
        if self.session.is_some() && !self.link.ended() {
            let uri = self.whole.sent();
            let lines = self.goodbye();
            if self.write(Verb::Teardown, &uri, &lines).is_ok() {
                self.link.write_now();
            }
        }
    }
}

fn first_readable(section: &Section) -> Result<(&sdp::Format, Unpacker), String> {
    let mut why = None;
    for format in &section.formats {
        match Unpacker::new(section, format) {
            Ok(unpacker) => return Ok((format, unpacker)),
            Err(reason) => why = why.or(Some(reason)),
        }
    }
    Err(why.unwrap_or_else(|| "the camera does not say how this track is coded".to_owned()))
}

fn no_talk() -> Error {
    Error::NotOffered("nobody can speak through this camera in this way".to_owned())
}

fn no_replay() -> Error {
    Error::NotOffered("this device does not play recordings in the way ONVIF describes".to_owned())
}

fn range(from: From) -> String {
    let moment = |at: DateTime<Utc>| at.format("%Y%m%dT%H%M%S%.3fZ").to_string();
    match from {
        // What the clients write that cameras are tested with; `now` is not
        // understood by all.
        From::Now => "npt=0.000-".to_owned(),
        From::Npt(seconds) if seconds.is_finite() => format!("npt={:.3}-", seconds.max(0.0)),
        From::Npt(_) => "npt=0.000-".to_owned(),
        From::Clock { start, end } => {
            let end = end.map(moment).unwrap_or_default();
            format!("clock={}-{end}", moment(start))
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
