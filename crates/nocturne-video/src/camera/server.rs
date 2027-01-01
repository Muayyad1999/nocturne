//! The camera itself: answers what an RTSP viewer asks, over any pair of
//! pipes, sends what it films, plays what it recorded, and misbehaves on
//! command.
//!
//! It knows no maker. Which addresses it answers to, how it signs people in
//! and what it says to a question over HTTP is handed in, so that the lab can
//! make any device type of it out of data.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::future::{Future, pending};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[cfg(any(test, feature = "testing"))]
use base64::Engine as _;
#[cfg(any(test, feature = "testing"))]
use base64::engine::general_purpose::STANDARD;
use bytes::{Buf, BufMut, Bytes, BytesMut};
use chrono::{DateTime, NaiveDateTime, TimeDelta, Utc};
use nocturne_transport::digest::Algorithm;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use super::dav::{self, Holds};
use super::door::{Door, Guard, Verdict};
use super::film::{Film, Shot};
use super::jpeg;
use super::pack::Packer;
use super::picture::{Moment, Scene};
#[cfg(any(test, feature = "testing"))]
use super::{h264, h265};
use crate::rtp::{self, Packet};
use crate::rtsp::message::{First, Message};
use crate::rtsp::wire::{Piece, Wire};
use crate::sound::{from_alaw, from_ulaw, to_alaw};

/// How the pictures are written.
///
/// What ships sends JPEG. H.264 and H.265 exist for tests alone, behind the
/// feature `testing`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Coding {
    /// Every picture a JPEG file.
    #[default]
    Jpeg,
    /// H.264, and what the stream says about the order of its pictures.
    #[cfg(any(test, feature = "testing"))]
    H264(h264::Says),
    /// H.265.
    #[cfg(any(test, feature = "testing"))]
    H265,
}

/// One stream of the camera.
#[derive(Clone, Debug)]
pub struct Stream {
    /// What it looks at, and how large.
    pub scene: Scene,
    /// Pictures a second.
    pub fps: u32,
    /// Every so many pictures a whole one.
    pub every: u32,
    /// How they are written.
    pub coding: Coding,
    /// A tone of 440 Hz in G.711 beside them.
    pub sound: bool,
    /// A document about the pictures every second.
    pub metadata: bool,
    /// One can speak through it.
    pub talk: bool,
    /// This address plays a piece of what was recorded and not the present, as
    /// recorders do that have an address for every moment.
    pub film: Option<(DateTime<Utc>, DateTime<Utc>)>,
}

impl Stream {
    /// Pictures alone, 25 a second, every fiftieth whole.
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            fps: 25,
            every: 50,
            coding: Coding::default(),
            sound: false,
            metadata: false,
            talk: false,
            film: None,
        }
    }
}

/// The stream behind a path with its query, or none.
pub type Streams = Arc<dyn Fn(&str) -> Option<Stream> + Send + Sync>;

/// A question over HTTP.
#[derive(Clone)]
pub struct Request {
    /// `GET`, `POST` …
    pub method: String,
    /// The path with its query, as it was sent.
    pub path: String,
    /// The lines of its head, the names in small letters.
    pub lines: Vec<(String, Vec<u8>)>,
    /// What followed.
    pub body: Bytes,
    /// Who asks, as [`Camera::serve`] was told.
    pub from: String,
}

/// What is answered.
pub struct Answer {
    /// The whole answer with its head, byte for byte.
    pub bytes: Vec<u8>,
    /// And then.
    pub then: Then,
}

/// What happens to the connection after an answer.
pub enum Then {
    /// It stays for the next question.
    Stay,
    /// It is closed.
    Close,
    /// More follows as it happens (a stream of events), until the sender is
    /// dropped.
    More(mpsc::Receiver<Bytes>),
}

/// Answers a question over HTTP.
pub type Web = Arc<dyn Fn(Request) -> Pin<Box<dyn Future<Output = Answer> + Send>> + Send + Sync>;

/// Everything a camera is made of.
#[derive(Clone)]
pub struct Setup {
    /// What it streams, by address.
    pub streams: Streams,
    /// What answers its web requests; without it they get a 404.
    pub web: Option<Web>,
    /// Who may come in.
    pub guard: Guard,
    /// What its clock shows when it is switched on, in UTC.
    pub clock: DateTime<Utc>,
    /// How far east of UTC the time in its pictures is, in seconds.
    pub zone: i32,
    /// From when to when it recorded, in order and apart. Without any it plays
    /// no recordings.
    pub recorded: Vec<(DateTime<Utc>, DateTime<Utc>)>,
    /// How many viewers it serves at once.
    pub places: usize,
    /// How it calls its own software.
    pub server: String,
    /// What its numbers are made of: the same seed, the same numbers.
    pub seed: u64,
}

impl Setup {
    /// A camera with one stream at every address, open to everybody.
    pub fn new(stream: Stream, clock: DateTime<Utc>) -> Self {
        Self {
            streams: Arc::new(move |_| Some(stream.clone())),
            web: None,
            guard: Guard::default(),
            clock,
            zone: 0,
            recorded: Vec::new(),
            places: 10,
            server: "Nocturne lab camera".to_owned(),
            seed: 1,
        }
    }
}

/// What a camera can be told to do wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It takes nobody's password.
    Refuses,
    /// It has no place for another viewer.
    Full,
    /// It says nothing more, and the connection stays.
    Silent,
    /// It closes the connection in the middle of a picture.
    Closes,
    /// Lines of its own software stand between its messages.
    Rubbish,
    /// Every answer comes twice.
    AnswersTwice,
    /// Every nonce is good for one request, and it does not say so.
    UsedUpNonce,
    /// `GET_PARAMETER` gets a 400 under the number of an older request, and
    /// only requests count as signs of life.
    RefusesKeepAlive,
    /// Every so-manieth packet is counted and never sent.
    Loses(u32),
    /// It begins in the middle of a group.
    StartsBetween,
    /// It never sends a picture that stands by itself.
    NeverWhole,
    /// It sends one every ten seconds.
    RarelyWhole,
    /// The moving grey of a recorder whose camera is gone.
    Filler,
    /// Its answers repeat what it was asked.
    RepeatsRequest,
    /// It names ports although it sends inside the connection.
    NamesPorts,
    /// It names ports and sends nothing inside the connection.
    SendsBeside,
    /// It sends its viewers to another device.
    SendsElsewhere,
    /// Something is larger than anything may be.
    TooLarge(Large),
}

/// What can be too large, one for each limit of the one who reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Large {
    /// The head of an answer, by one line of 20 KiB.
    Head,
    /// The head of an answer, by two hundred lines.
    Lines,
    /// The address it names for its tracks: 3 KiB.
    Address,
    /// The description of the stream: 100 KB.
    Description,
    /// Its tracks: two hundred.
    Tracks,
    /// Every second whole picture: 9 MiB.
    Picture,
    /// A picture that claims 20,000 × 20,000 points.
    Points,
    /// Something that is no RTSP at all, without end.
    Nonsense,
}

impl Large {
    /// Every one of them, for a test that goes through all.
    pub const ALL: [Self; 8] = [
        Self::Head,
        Self::Lines,
        Self::Address,
        Self::Description,
        Self::Tracks,
        Self::Picture,
        Self::Points,
        Self::Nonsense,
    ];
}

/// A camera. Clones are the same camera.
#[derive(Clone)]
pub struct Camera(Arc<Inner>);

struct Inner {
    setup: Setup,
    /// When it was switched on.
    on: Instant,
    state: Mutex<State>,
}

struct State {
    door: Door,
    faults: Vec<Fault>,
    /// What its clock shows beside the truth.
    off: TimeDelta,
    size: Option<(u32, u32)>,
    viewers: usize,
    /// Sessions and senders so far.
    numbers: u64,
    asked: VecDeque<String>,
    heard: VecDeque<i16>,
}

/// Requests that are remembered, and samples that were said: ten seconds.
const MAX_ASKED: usize = 1000;
const MAX_HEARD: usize = 80_000;
/// After so long without a sign of life a viewer is taken for gone. It is what
/// the camera says in its answers.
const TIMEOUT: Duration = Duration::from_secs(60);
/// Reports of the time.
const REPORTS: Duration = Duration::from_secs(5);
/// What a slow viewer may leave waiting before pictures are left out, and
/// before the next one of a film is fetched.
const MAX_WAITING: usize = 4 * 1024 * 1024;
const FILM_WAITING: usize = 256 * 1024;
/// Above this nothing more is read from a viewer, nor taken from the events he
/// wants: one who asks and asks and never reads would fill the memory.
const MAX_OUT: usize = 16 * 1024 * 1024;
const BACKCHANNEL: &str = "www.onvif.org/ver20/backchannel";

impl fmt::Debug for Camera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Camera({})", self.0.setup.server)
    }
}

impl Camera {
    /// Switches a camera on.
    pub fn new(setup: Setup) -> Self {
        let door = Door::new(setup.guard.clone(), setup.seed);
        Self(Arc::new(Inner {
            setup,
            on: Instant::now(),
            state: Mutex::new(State {
                door,
                faults: Vec::new(),
                off: TimeDelta::zero(),
                size: None,
                viewers: 0,
                numbers: 0,
                asked: VecDeque::new(),
                heard: VecDeque::new(),
            }),
        }))
    }

    /// From now on it does this wrong, and nothing else.
    pub fn misbehave(&self, faults: &[Fault]) {
        let mut state = self.0.state();
        state.faults = faults.to_vec();
        state.door.one_use = faults.contains(&Fault::UsedUpNonce);
        state.door.refuses = faults.contains(&Fault::Refuses);
    }

    /// Sets its clock beside the truth.
    pub fn set_clock_off(&self, by: TimeDelta) {
        self.0.state().off = by;
    }

    /// Changes the size of its pictures, also of those under way; `None` is
    /// the size of the stream again. A size that no picture can have is
    /// passed over.
    pub fn resize(&self, size: Option<(u32, u32)>) {
        self.0.state().size = size;
    }

    /// What its clock shows now, in UTC.
    pub fn clock(&self) -> DateTime<Utc> {
        self.0.clock()
    }

    /// The number of the newest picture at this address, as it is painted in
    /// it. `None` where there is no stream.
    pub fn newest(&self, path: &str) -> Option<u32> {
        let stream = (self.0.setup.streams)(path)?;
        Some(painted(self.0.live_number(stream.fps.max(1))))
    }

    /// What was asked so far: the verb and the address of every request.
    pub fn asked(&self) -> Vec<String> {
        self.0.state().asked.iter().cloned().collect()
    }

    /// How many watch.
    pub fn viewers(&self) -> usize {
        self.0.state().viewers
    }

    /// Wrong tries of an account, or from an address where that is what locks.
    pub fn wrong_tries(&self, whom: &str) -> u32 {
        self.0.state().door.tries(whom)
    }

    /// What was said into it.
    pub fn heard(&self) -> Vec<i16> {
        self.0.state().heard.iter().copied().collect()
    }

    /// Whether a web request may come in. It counts wrong tries together with
    /// those over RTSP.
    pub fn judge(&self, request: &Request) -> Verdict {
        let line = request
            .lines
            .iter()
            .find(|(name, _)| name == "authorization");
        self.0.state().door.judge(
            &request.method,
            &request.path,
            line.map(|(_, line)| &line[..]),
            &request.from,
        )
    }

    /// The present picture of a stream as a JPEG file.
    pub fn still(&self, path: &str) -> Option<Vec<u8>> {
        let stream = (self.0.setup.streams)(path)?;
        let number = self.0.live_number(stream.fps.max(1));
        let scene = self.0.scene(&stream);
        Some(jpeg::still(&scene, &self.0.moment(number, self.clock())))
    }

    /// What it recorded between two moments, as a recorder hands it out: a
    /// `.dav` file in its own local time. It begins with the whole picture at
    /// or before the first moment. `None` where there is no such stream or
    /// nothing was recorded.
    pub fn film_file(&self, path: &str, from: DateTime<Utc>, to: DateTime<Utc>) -> Option<Vec<u8>> {
        let inner = &self.0;
        let stream = (inner.setup.streams)(path)?;
        let (scene, fps) = (inner.scene(&stream), stream.fps.max(1));
        let recorded = &inner.setup.recorded;
        let film = Film::new(recorded, fps, stream.every, from, Some(to), false, None)?;
        let coding = match stream.coding {
            Coding::Jpeg => 3,
            #[cfg(any(test, feature = "testing"))]
            Coding::H264(_) => 8,
            #[cfg(any(test, feature = "testing"))]
            Coding::H265 => 12,
        };
        let size = (scene.width(), scene.height());
        let said = dav::of_picture(coding, fps, size);
        let mut writer = Writer::new(&stream, &scene);
        let mut out = Vec::new();
        for (shot, number) in film.zip(0..) {
            let moment = inner.moment(shot.number, shot.at);
            let units = match &mut writer {
                Writer::Jpeg => vec![jpeg::still(&scene, &moment).into()],
                #[cfg(any(test, feature = "testing"))]
                Writer::H264(writer) if shot.key => with_codes(writer.key(&moment)),
                #[cfg(any(test, feature = "testing"))]
                Writer::H264(writer) => with_codes(writer.next(&moment)),
                #[cfg(any(test, feature = "testing"))]
                Writer::H265(writer) if shot.key => with_codes(writer.key(&moment)),
                #[cfg(any(test, feature = "testing"))]
                Writer::H265(writer) => with_codes(writer.next(&moment)),
            };
            let holds = match shot.key || stream.coding == Coding::Jpeg {
                true => Holds::Key,
                false => Holds::Picture,
            };
            dav::frame(&mut out, holds, number, moment.clock, &said, &units);
            if stream.sound {
                let samples = |number: i64| number * 8000 / i64::from(fps);
                let tone: Bytes = (samples(shot.number)..samples(shot.number + 1))
                    .map(tone)
                    .collect();
                let said = &dav::OF_SOUND;
                dav::frame(&mut out, Holds::Sound, number, moment.clock, said, &[tone]);
            }
        }
        Some(out)
    }

    /// Serves one connection until either side closes it. `from` is who is at
    /// the other end.
    pub async fn serve<S: AsyncRead + AsyncWrite + Send>(&self, io: S, from: &str) {
        let (mut read, mut write) = tokio::io::split(io);
        let mut one = Connection::new(self.0.clone(), from);
        let mut space = vec![0; 16 * 1024];
        loop {
            if one.camera.has(Fault::Silent) {
                one.out.clear();
            }
            if one.over && one.out.is_empty() {
                let _ = write.shutdown().await;
                return;
            }
            let due = one.due();
            let writes = !one.out.is_empty();
            let room = one.out.len() < MAX_OUT;
            tokio::select! {
                got = read.read(&mut space), if room => match got {
                    Ok(length) if length > 0 => {
                        one.heard = Instant::now();
                        one.wire.push(&space[..length]);
                        if one.read().await.is_none() {
                            one.over = true;
                        }
                    }
                    _ => return,
                },
                wrote = write.write(&one.out), if writes => match wrote {
                    Ok(length) if length > 0 => {
                        one.out.advance(length);
                        if one.out.is_empty() && write.flush().await.is_err() {
                            return;
                        }
                    }
                    _ => return,
                },
                () = async {
                    match due {
                        Some(due) => sleep_until(due).await,
                        None => pending().await,
                    }
                } => one.on_time(),
                more = async {
                    match &mut one.events {
                        Some(events) => events.recv().await,
                        None => pending().await,
                    }
                }, if room => match more {
                    Some(bytes) => one.out.put_slice(&bytes),
                    None => {
                        one.events = None;
                        one.over = true;
                    }
                },
            }
        }
    }
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn has(&self, fault: Fault) -> bool {
        self.state().faults.contains(&fault)
    }

    fn large(&self, large: Large) -> bool {
        self.has(Fault::TooLarge(large))
    }

    fn clock(&self) -> DateTime<Utc> {
        let on = TimeDelta::from_std(self.on.elapsed()).unwrap_or_default();
        self.setup.clock + on + self.state().off
    }

    /// The number of the picture that is filmed now. It runs on whatever
    /// happens to the clock, and a recording of the same moment has the same.
    fn live_number(&self, fps: u32) -> i64 {
        let millis = self.on.elapsed().as_millis() as i64;
        (self.setup.clock.timestamp_millis() + millis) * i64::from(fps) / 1000
    }

    /// When a live picture is due.
    fn due(&self, number: i64, fps: u32) -> Instant {
        let fps = i64::from(fps);
        let millis =
            (number * 1000 + fps - 1).div_euclid(fps) - self.setup.clock.timestamp_millis();
        self.on + Duration::from_millis(u64::try_from(millis).unwrap_or(0))
    }

    fn scene(&self, stream: &Stream) -> Scene {
        let size = self.state().size;
        let size = size.and_then(|(width, height)| stream.scene.sized(width, height));
        let scene = size.unwrap_or_else(|| stream.scene.clone());
        if self.has(Fault::Filler) {
            return Scene::filler(scene.width(), scene.height()).unwrap_or(scene);
        }
        scene
    }

    fn moment(&self, number: i64, clock: DateTime<Utc>) -> Moment {
        let shown: NaiveDateTime = clock.naive_utc() + TimeDelta::seconds(self.setup.zone.into());
        Moment {
            number: painted(number),
            clock: shown,
        }
    }

    /// A number that was not given out before, always the same in the same
    /// order.
    fn number(&self) -> u32 {
        let mut state = self.state();
        state.numbers += 1;
        let made = Algorithm::Md5.hash(&[
            b"number",
            &self.setup.seed.to_be_bytes(),
            &state.numbers.to_be_bytes(),
        ]);
        u32::from_str_radix(&made[..8], 16).unwrap_or(1)
    }
}

/// A number as it fits into the picture: twenty bits.
fn painted(number: i64) -> u32 {
    (number & 0xf_ffff) as u32
}

/// A viewer's place, given back whichever way he goes.
struct Place(Arc<Inner>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.state().viewers -= 1;
    }
}

/// The tracks, by the number in their address.
const VIDEO: u8 = 0;
const SOUND: u8 = 1;
const METADATA: u8 = 2;
const TALK: u8 = 3;

struct Track {
    channels: (u8, u8),
    packer: Packer,
    /// The timestamp of its beginning.
    offset: u32,
}

struct Connection {
    camera: Arc<Inner>,
    from: String,
    wire: Wire,
    out: BytesMut,
    /// Close when everything is written.
    over: bool,
    heard: Instant,
    events: Option<mpsc::Receiver<Bytes>>,
    stream: Option<Stream>,
    session: Option<String>,
    place: Option<Place>,
    tracks: BTreeMap<u8, Track>,
    player: Option<Player>,
    /// Packets sent, for a camera that loses some.
    packets: u32,
}

/// What is being sent.
struct Player {
    way: Way,
    writer: Writer,
    scene: Scene,
    /// The next picture, and when it is due.
    due: Option<Instant>,
    paused: bool,
    /// Every picture so far, which is what the timestamps count.
    sent: i64,
    /// The number of the request, where the viewer asked for ONVIF's replay.
    replay: Option<u8>,
    /// As fast as the connection carries it.
    hurries: bool,
    reported: Option<Instant>,
    /// Pictures since the last whole one.
    since: u32,
}

enum Way {
    Live { next: i64 },
    Film(Film),
}

enum Writer {
    Jpeg,
    #[cfg(any(test, feature = "testing"))]
    H264(Box<h264::Writer>),
    #[cfg(any(test, feature = "testing"))]
    H265(Box<h265::Writer>),
}

impl Writer {
    #[cfg_attr(
        not(any(test, feature = "testing")),
        allow(unused_variables, reason = "a JPEG needs no writer that remembers")
    )]
    fn new(stream: &Stream, scene: &Scene) -> Self {
        match stream.coding {
            Coding::Jpeg => Self::Jpeg,
            #[cfg(any(test, feature = "testing"))]
            Coding::H264(says) => Self::H264(Box::new(
                h264::Writer::new(scene.clone(), stream.fps).says(says),
            )),
            #[cfg(any(test, feature = "testing"))]
            Coding::H265 => Self::H265(Box::new(h265::Writer::new(scene.clone(), stream.fps))),
        }
    }
}

impl Connection {
    fn new(camera: Arc<Inner>, from: &str) -> Self {
        Self {
            camera,
            from: from.to_owned(),
            wire: Wire::new(),
            out: BytesMut::new(),
            over: false,
            heard: Instant::now(),
            events: None,
            stream: None,
            session: None,
            place: None,
            tracks: BTreeMap::new(),
            player: None,
            packets: 0,
        }
    }

    /// Takes what has arrived. `None` when the connection is to be closed.
    async fn read(&mut self) -> Option<()> {
        while !self.over {
            match self.wire.next().ok()? {
                None => break,
                Some(Piece::Packet { channel, bytes }) => self.packet(channel, &bytes),
                Some(Piece::Message(message)) => self.message(*message).await,
            }
        }
        Some(())
    }

    fn packet(&mut self, channel: u8, bytes: &[u8]) {
        let Some(talk) = self.tracks.get(&TALK) else {
            return;
        };
        let Some(packet) = Packet::read(bytes).filter(|_| talk.channels.0 == channel) else {
            return;
        };
        let mut state = self.camera.state();
        for &byte in packet.payload {
            state.heard.push_back(match packet.kind {
                0 => from_ulaw(byte),
                _ => from_alaw(byte),
            });
            if state.heard.len() > MAX_HEARD {
                state.heard.pop_front();
            }
        }
    }

    async fn message(&mut self, message: Message) {
        let (method, address) = match &message.first {
            First::Request {
                method,
                address,
                web: false,
            } => (method.clone(), address.clone()),
            First::Request { .. } => return self.web(message).await,
            First::Answer { .. } => return,
        };
        let path = path_of(&address).to_owned();
        {
            let mut state = self.camera.state();
            state.asked.push_back(format!("{method} {path}"));
            if state.asked.len() > MAX_ASKED {
                state.asked.pop_front();
            }
        }
        let (code, lines, body) = self.answer(&method, &address, &path, &message);
        self.reply(&message, &address, code, &lines, &body);
        if method == "PLAY" && code == 200 {
            self.out_of_step();
        }
        if method == "TEARDOWN" && code == 200 {
            self.over = true;
        }
    }

    async fn web(&mut self, message: Message) {
        let (method, path) = match &message.first {
            First::Request {
                method, address, ..
            } => (method.clone(), address.clone()),
            First::Answer { .. } => return,
        };
        let request = Request {
            method,
            path,
            lines: message.all_lines().to_vec(),
            body: message.body.clone(),
            from: self.from.clone(),
        };
        let answer = match &self.camera.setup.web {
            Some(web) => web(request).await,
            None => Answer {
                bytes: b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec(),
                then: Then::Stay,
            },
        };
        self.out.put_slice(&answer.bytes);
        match answer.then {
            Then::Stay => {}
            Then::Close => self.over = true,
            Then::More(events) => self.events = Some(events),
        }
    }

    fn answer(
        &mut self,
        method: &str,
        address: &str,
        path: &str,
        message: &Message,
    ) -> (u16, Vec<String>, Vec<u8>) {
        let code = |code: u16| (code, Vec::new(), Vec::new());
        if method == "GET_PARAMETER" && self.camera.has(Fault::RefusesKeepAlive) {
            return code(400);
        }
        // What it can is told to everybody.
        if method == "OPTIONS" {
            let public = "Public: OPTIONS, DESCRIBE, SETUP, PLAY, PAUSE, TEARDOWN, GET_PARAMETER";
            return (200, vec![public.to_owned()], Vec::new());
        }
        let verdict = self.camera.state().door.judge(
            method,
            address,
            message.line("authorization"),
            &self.from,
        );
        match verdict {
            Verdict::Welcome => {}
            Verdict::Refused(mut lines) => {
                if self.camera.has(Fault::RepeatsRequest) {
                    lines = vec![format!("Digest realm=\"no: {address}\", nonce=\"1\"")];
                }
                let lines = lines.iter().map(|line| format!("WWW-Authenticate: {line}"));
                return (401, lines.collect(), Vec::new());
            }
            Verdict::Locked(left) => {
                return (
                    403,
                    vec![format!("Retry-After: {}", left.as_secs())],
                    Vec::new(),
                );
            }
        }
        let asks = |what: &str| {
            message.lines("require").any(|line| {
                line.split(|&b| b == b',')
                    .any(|one| one.trim_ascii() == what.as_bytes())
            })
        };
        if asks("onvif-replay") && self.camera.setup.recorded.is_empty() {
            return code(551);
        }
        match method {
            "DESCRIBE" => {
                let Some(stream) = (self.camera.setup.streams)(path) else {
                    return code(404);
                };
                if asks(BACKCHANNEL) && !stream.talk {
                    return code(551);
                }
                if self.camera.has(Fault::SendsElsewhere) {
                    return (
                        302,
                        vec![format!("Location: rtsp://198.51.100.9{path}")],
                        Vec::new(),
                    );
                }
                let talk = asks(BACKCHANNEL);
                let body = self.description(&stream, talk);
                self.stream = Some(stream);
                let mut base = format!("Content-Base: {address}/");
                if self.camera.large(Large::Address) {
                    base.push_str(&"a".repeat(3000));
                }
                (
                    200,
                    vec!["Content-Type: application/sdp".to_owned(), base],
                    body,
                )
            }
            "SETUP" => self.set_up(path, message),
            _ if message.session().map(|(id, _)| id) != self.session.as_deref() => code(454),
            _ if self.session.is_none() => code(454),
            "PLAY" => self.play(message, asks("onvif-replay")),
            "PAUSE" => {
                if let Some(player) = &mut self.player {
                    player.paused = true;
                }
                code(200)
            }
            "GET_PARAMETER" => code(200),
            "TEARDOWN" => {
                self.player = None;
                self.place = None;
                code(200)
            }
            _ => code(501),
        }
    }

    fn description(&self, stream: &Stream, talk: bool) -> Vec<u8> {
        let mut text = "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=Lab\r\nc=IN IP4 0.0.0.0\r\nt=0 0\r\n\
                        a=control:*\r\n"
            .to_owned();
        let scene = self.camera.scene(stream);
        let writer = Writer::new(stream, &scene);
        let fps = stream.fps;
        text.push_str(&match &writer {
            Writer::Jpeg => "m=video 0 RTP/AVP 26\r\n".to_owned(),
            #[cfg(any(test, feature = "testing"))]
            Writer::H264(writer) => {
                let [sps, pps] = writer.sets().map(|set| STANDARD.encode(set));
                format!(
                    "m=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n\
                     a=fmtp:96 packetization-mode=1;sprop-parameter-sets={sps},{pps}\r\n"
                )
            }
            #[cfg(any(test, feature = "testing"))]
            Writer::H265(writer) => {
                let [vps, sps, pps] = writer.sets().map(|set| STANDARD.encode(set));
                format!(
                    "m=video 0 RTP/AVP 98\r\na=rtpmap:98 H265/90000\r\n\
                     a=fmtp:98 sprop-vps={vps};sprop-sps={sps};sprop-pps={pps}\r\n"
                )
            }
        });
        text.push_str(&format!(
            "a=framerate:{fps}\r\na=control:trackID={VIDEO}\r\n"
        ));
        if stream.sound {
            text.push_str(&format!(
                "m=audio 0 RTP/AVP 8\r\na=rtpmap:8 PCMA/8000\r\na=control:trackID={SOUND}\r\n"
            ));
        }
        if stream.metadata {
            text.push_str(&format!(
                "m=application 0 RTP/AVP 107\r\na=rtpmap:107 vnd.onvif.metadata/90000\r\n\
                 a=control:trackID={METADATA}\r\n"
            ));
        }
        if talk {
            text.push_str(&format!(
                "m=audio 0 RTP/AVP 8 0\r\na=rtpmap:8 PCMA/8000\r\na=rtpmap:0 PCMU/8000\r\n\
                 a=sendonly\r\na=control:trackID={TALK}\r\n"
            ));
        }
        if self.camera.large(Large::Tracks) {
            for number in 4..200 {
                text.push_str(&format!(
                    "m=video 0 RTP/AVP 26\r\na=control:trackID={number}\r\n"
                ));
            }
        }
        if self.camera.large(Large::Description) {
            while text.len() < 100_000 {
                text.push_str("i=a description without end\r\n");
            }
        }
        text.into_bytes()
    }

    fn set_up(&mut self, path: &str, message: &Message) -> (u16, Vec<String>, Vec<u8>) {
        let code = |code: u16| (code, Vec::new(), Vec::new());
        let track = path
            .rsplit_once("trackID=")
            .and_then(|(_, number)| number.parse().ok());
        let (Some(track), Some(stream)) = (track, &self.stream) else {
            return code(404);
        };
        let kind = match (track, stream.coding) {
            (VIDEO, Coding::Jpeg) => 26,
            #[cfg(any(test, feature = "testing"))]
            (VIDEO, Coding::H264(_)) => 96,
            #[cfg(any(test, feature = "testing"))]
            (VIDEO, Coding::H265) => 98,
            (SOUND, _) if stream.sound => 8,
            (METADATA, _) if stream.metadata => 107,
            (TALK, _) if stream.talk => 8,
            _ => return code(404),
        };
        let Some(channels) = message.transport().and_then(|way| way.channels) else {
            return code(461);
        };
        if self.place.is_none() {
            let full = self.camera.has(Fault::Full);
            let mut state = self.camera.state();
            if full || state.viewers >= self.camera.setup.places {
                return code(453);
            }
            state.viewers += 1;
            drop(state);
            self.place = Some(Place(self.camera.clone()));
        }
        if message
            .session()
            .is_some_and(|(id, _)| Some(id) != self.session.as_deref())
        {
            return code(454);
        }
        let camera = self.camera.clone();
        let session = self
            .session
            .get_or_insert_with(|| format!("{:08}", camera.number()));
        let source = camera.number();
        self.tracks.insert(
            track,
            Track {
                channels,
                packer: Packer::new(kind, source, camera.number() as u16),
                offset: camera.number(),
            },
        );
        self.wire.expect(channels.0);
        self.wire.expect(channels.1);
        let way = if camera.has(Fault::NamesPorts) || camera.has(Fault::SendsBeside) {
            "RTP/AVP;unicast;client_port=5000-5001;server_port=6000-6001".to_owned()
        } else {
            let (packets, reports) = channels;
            format!("RTP/AVP/TCP;unicast;interleaved={packets}-{reports};ssrc={source:08X}")
        };
        let timeout = TIMEOUT.as_secs();
        let lines = vec![
            format!("Transport: {way}"),
            format!("Session: {session};timeout={timeout}"),
        ];
        (200, lines, Vec::new())
    }

    fn play(&mut self, message: &Message, replay: bool) -> (u16, Vec<String>, Vec<u8>) {
        let Some(stream) = self.stream.clone() else {
            return (454, Vec::new(), Vec::new());
        };
        let fps = stream.fps.max(1);
        let scene = self.camera.scene(&stream);
        let moment = message.text("range").and_then(moments);
        let scale: f64 = message
            .text("scale")
            .and_then(|scale| scale.parse().ok())
            .filter(|scale: &f64| scale.is_finite() && *scale != 0.0)
            .unwrap_or(1.0);
        let whole = match message.text("frames").map(|frames| frames.split_once('/')) {
            Some(Some((_, millis))) => millis.parse().ok(),
            Some(None) if message.text("frames") == Some("intra") => Some(0),
            _ => None,
        };
        let recorded = &self.camera.setup.recorded;
        let film = match (moment.filter(|_| replay), stream.film) {
            (Some((start, end)), _) => Some((start, end)),
            (None, Some((start, end))) => Some((start, Some(end))),
            _ => None,
        };
        let now = Instant::now();
        let (way, due) = match film {
            Some((start, end)) => {
                let film = Film::new(recorded, fps, stream.every, start, end, scale < 0.0, whole);
                let Some(film) = film else {
                    return (457, Vec::new(), Vec::new());
                };
                (Way::Film(film), now)
            }
            None => {
                let next = self.camera.live_number(fps);
                (Way::Live { next }, now)
            }
        };
        let hurries = film.is_some() && message.text("rate-control") == Some("no");
        let asked = message.number().unwrap_or(0) as u8;
        let sent = self.player.as_ref().map_or(0, |player| player.sent);
        self.player = Some(Player {
            way,
            writer: Writer::new(&stream, &scene),
            scene,
            due: Some(due),
            paused: false,
            sent,
            replay: replay.then_some(asked),
            hurries,
            reported: None,
            since: 0,
        });
        let session = self.session.clone().unwrap_or_default();
        (200, vec![format!("Session: {session}")], Vec::new())
    }

    /// What a camera with a fault sends behind the answer to `PLAY`.
    fn out_of_step(&mut self) {
        if self.camera.large(Large::Nonsense) {
            self.player = None;
            for _ in 0..200 {
                self.out.put_slice(&[0x11; 10_000]);
            }
        }
        if self.camera.has(Fault::SendsBeside) {
            self.player = None;
        }
    }

    fn reply(
        &mut self,
        message: &Message,
        address: &str,
        code: u16,
        lines: &[String],
        body: &[u8],
    ) {
        let reason = match code {
            200 => "OK",
            302 => "Moved Temporarily",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            453 => "Not Enough Bandwidth",
            454 => "Session Not Found",
            457 => "Invalid Range",
            461 => "Unsupported Transport",
            551 => "Option Not Supported",
            _ => "Not Implemented",
        };
        let mut number = message.number().unwrap_or(0);
        if code == 400 {
            number = number.saturating_sub(1);
        }
        let mut answer = format!(
            "RTSP/1.0 {code} {reason}\r\nCSeq: {number}\r\nServer: {}\r\n",
            self.camera.setup.server
        );
        for line in lines {
            answer.push_str(line);
            answer.push_str("\r\n");
        }
        if self.camera.large(Large::Head) {
            answer.push_str(&format!("X-Long: {}\r\n", "a".repeat(20 * 1024)));
        }
        if self.camera.large(Large::Lines) {
            answer.push_str(&"X-Many: 1\r\n".repeat(200));
        }
        let mut body = body.to_vec();
        if self.camera.has(Fault::RepeatsRequest) && code != 200 {
            let login = message.line("authorization").unwrap_or_default();
            body = [address.as_bytes(), b" ", login].concat();
            answer = answer.replacen(reason, &format!("{reason}: {address}"), 1);
        }
        if !body.is_empty() {
            answer.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        answer.push_str("\r\n");
        let times = if self.camera.has(Fault::AnswersTwice) {
            2
        } else {
            1
        };
        for _ in 0..times {
            self.out.put_slice(answer.as_bytes());
            self.out.put_slice(&body);
        }
        if self.camera.has(Fault::Rubbish) {
            self.out.put_slice(b"OnRtpSend: error 32\n");
        }
    }

    /// When the next picture is to go, or the viewer is given up.
    fn due(&self) -> Option<Instant> {
        // Whoever takes the events of a web page has nothing more to say.
        if self.events.is_some() {
            return None;
        }
        let gone = self.heard + TIMEOUT;
        let playing = self.player.as_ref().filter(|player| !player.paused);
        // A film that hurries waits for room, which a write makes.
        let next = playing
            .filter(|player| !player.hurries || self.out.len() < FILM_WAITING)
            .and_then(|player| player.due);
        Some(next.map_or(gone, |next| next.min(gone)))
    }

    fn on_time(&mut self) {
        if self.heard.elapsed() >= TIMEOUT {
            self.out.clear();
            self.over = true;
            return;
        }
        let (Some(mut player), Some(stream)) = (self.player.take(), self.stream.clone()) else {
            return;
        };
        self.one_picture(&mut player, &stream);
        self.player = Some(player);
    }

    fn one_picture(&mut self, player: &mut Player, stream: &Stream) {
        let camera = self.camera.clone();
        let fps = stream.fps.max(1);
        let shot = match &mut player.way {
            Way::Live { next } => {
                // One who could not be served in time gets the present.
                let number = (*next).max(camera.live_number(fps));
                *next = number + 1;
                player.due = Some(camera.due(*next, fps));
                Some(Shot {
                    number,
                    key: number % i64::from(stream.every.max(1)) == 0,
                    at: camera.clock(),
                    after_gap: false,
                    before_gap: false,
                    last: false,
                })
            }
            Way::Film(film) => {
                let step = Duration::from_secs(1) / fps;
                let now = Instant::now();
                player.due = Some(if player.hurries { now } else { now + step });
                film.next()
            }
        };
        let Some(shot) = shot else {
            // The film is over, and nobody said so in a picture.
            player.due = None;
            for track in self.tracks.values() {
                let bye = [&[0x81, 203, 0, 1][..], &track.packer.source.to_be_bytes()].concat();
                interleave(&mut self.out, track.channels.1, &bye);
            }
            return;
        };
        if shot.last && player.replay.is_some() {
            player.due = None;
        }
        let live = matches!(player.way, Way::Live { .. });
        let beside = player.replay.map(|asked| {
            let flags = u8::from(shot.key) << 7
                | u8::from(shot.before_gap) << 6
                | u8::from(shot.after_gap) << 5
                | u8::from(shot.last) << 4;
            let mut words = [0; 12];
            words[..8].copy_from_slice(&rtp::ntp(shot.at).to_be_bytes());
            words[8] = flags;
            words[9] = asked;
            words
        });
        let sent = player.sent;
        player.sent += 1;
        let ticks = |rate: i64| (sent * rate / i64::from(fps)) as u32;

        let report = player.reported.is_none_or(|last| last.elapsed() >= REPORTS);
        if report {
            player.reported = Some(Instant::now());
            // In ONVIF's replay the moment stands in every picture, and the
            // reports hold zeros.
            let at = if player.replay.is_some() {
                0
            } else {
                rtp::ntp(shot.at)
            };
            for (number, track) in self.tracks.iter().filter(|(number, _)| **number != TALK) {
                let rate = if *number == SOUND { 8000 } else { 90_000 };
                let mut report = vec![0x80, 200, 0, 6];
                report.extend_from_slice(&track.packer.source.to_be_bytes());
                report.extend_from_slice(&at.to_be_bytes());
                report.extend_from_slice(&track.offset.wrapping_add(ticks(rate)).to_be_bytes());
                report.extend_from_slice(&[0; 8]);
                interleave(&mut self.out, track.channels.1, &report);
            }
        }

        let mut packets = Vec::new();
        if let Some(track) = self.tracks.get_mut(&VIDEO) {
            track.packer.beside = beside;
            let at = track.offset.wrapping_add(ticks(90_000));
            let moment = camera.moment(shot.number, shot.at);
            let picture = picture(&camera, player, stream, &shot, &moment, track, at);
            packets.extend(picture.into_iter().map(|packet| (track.channels.0, packet)));
        }
        if let Some(track) = self.tracks.get_mut(&SOUND) {
            track.packer.beside = beside;
            let (from, to) = (ticks(8000), (sent + 1) * 8000 / i64::from(fps));
            let tone: Vec<u8> = (i64::from(from)..to).map(tone).collect();
            let at = track.offset.wrapping_add(from);
            packets.push((track.channels.0, track.packer.whole(sent == 0, at, &tone)));
        }
        if let Some(track) = self.tracks.get_mut(&METADATA)
            && sent % i64::from(fps) == 0
        {
            track.packer.beside = beside;
            let at = track.offset.wrapping_add(ticks(90_000));
            let document = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><tt:MetadataStream \
                 xmlns:tt=\"http://www.onvif.org/ver10/schema\"><tt:VideoAnalytics>\
                 <tt:Frame UtcTime=\"{}\"/></tt:VideoAnalytics></tt:MetadataStream>",
                shot.at.format("%Y-%m-%dT%H:%M:%S%.3fZ")
            );
            packets.push((
                track.channels.0,
                track.packer.whole(true, at, document.as_bytes()),
            ));
        }
        // A camera whose viewer is too slow throws pictures away.
        if live && self.out.len() > MAX_WAITING {
            return;
        }
        let loses = camera.state().faults.iter().find_map(|fault| match fault {
            Fault::Loses(every) => Some((*every).max(1)),
            _ => None,
        });
        if camera.has(Fault::Rubbish) {
            self.out.put_slice(b"OnRtpSend: error 32\n");
        }
        for (channel, packet) in packets {
            self.packets += 1;
            if loses.is_some_and(|every| self.packets.is_multiple_of(every)) {
                continue;
            }
            interleave(&mut self.out, channel, &packet);
        }
        if camera.has(Fault::Closes) {
            // Whatever is written by then, the last packet is not whole.
            let half = self.out.len().saturating_sub(50);
            self.out.truncate(half);
            self.over = true;
        }
    }
}

/// The packets of one picture.
fn picture(
    camera: &Inner,
    player: &mut Player,
    stream: &Stream,
    shot: &Shot,
    moment: &Moment,
    track: &mut Track,
    at: u32,
) -> Vec<Vec<u8>> {
    let scene = camera.scene(stream);
    let another = scene != player.scene;
    player.scene = scene;
    let first = player.since == 0 && player.reported.is_some() && player.sent == 1;
    let between = camera.has(Fault::StartsBetween);
    let never = camera.has(Fault::NeverWhole);
    let key = if camera.has(Fault::RarelyWhole) {
        player.since >= 10 * stream.fps || player.since == 0
    } else {
        shot.key || player.since == 0
    } || another;
    player.since = if key { 1 } else { player.since + 1 };
    let size = (player.scene.width(), player.scene.height());
    let group = shot.number.div_euclid(i64::from(stream.every.max(1)));
    let huge = shot.key && group % 2 == 0 && camera.large(Large::Picture);
    let mut packets = match &mut player.writer {
        Writer::Jpeg => {
            let mut scan = jpeg::scan(&player.scene, moment).to_vec();
            if huge {
                scan.resize(9 << 20, 0x55);
            }
            let size = if camera.large(Large::Points) {
                (20_000, 20_000)
            } else {
                size
            };
            track.packer.jpeg(size, &scan, at)
        }
        #[cfg(any(test, feature = "testing"))]
        Writer::H264(writer) => {
            if another {
                writer.film(player.scene.clone());
            }
            let mut units = if key {
                writer.key(moment)
            } else {
                writer.next(moment)
            };
            if key
                && camera.large(Large::Points)
                && let Some(vast) = player.scene.sized(8192, 8192)
            {
                units[0] = h264::Writer::new(vast, stream.fps).sets()[0].clone();
            }
            if huge {
                enlarge(&mut units);
            }
            track.packer.h264(&units, at)
        }
        #[cfg(any(test, feature = "testing"))]
        Writer::H265(writer) => {
            if another {
                writer.film(player.scene.clone());
            }
            let mut units = if key {
                writer.key(moment)
            } else {
                writer.next(moment)
            };
            if key
                && camera.large(Large::Points)
                && let Some(vast) = player.scene.sized(8192, 8192)
            {
                units[1] = h265::Writer::new(vast, stream.fps).sets()[1].clone();
            }
            if huge {
                enlarge(&mut units);
            }
            track.packer.h265(&units, at)
        }
    };
    if never || between && first {
        // Every JPEG stands by itself; without its first packet it does not.
        if matches!(player.writer, Writer::Jpeg) {
            packets.remove(0);
        } else if key {
            packets.clear();
        }
    }
    packets
}

/// Units as a file holds them: a start code before each.
#[cfg(any(test, feature = "testing"))]
fn with_codes(units: Vec<Bytes>) -> Vec<Bytes> {
    let code = Bytes::from_static(&[0, 0, 0, 1]);
    units
        .into_iter()
        .flat_map(|unit| [code.clone(), unit])
        .collect()
}

#[cfg(any(test, feature = "testing"))]
fn enlarge(units: &mut [Bytes]) {
    if let Some(last) = units.last_mut() {
        let mut long = last.to_vec();
        long.resize(9 << 20, 0x55);
        *last = long.into();
    }
}

fn interleave(out: &mut BytesMut, channel: u8, packet: &[u8]) {
    out.put_slice(&[b'$', channel]);
    out.put_u16(packet.len() as u16);
    out.put_slice(packet);
}

/// 440 Hz at a quarter of full loudness.
fn tone(sample: i64) -> u8 {
    let turn = (sample % 8000) as f64 * 440.0 / 8000.0 * std::f64::consts::TAU;
    to_alaw((turn.sin() * 8000.0) as i16)
}

/// The path and query of an address.
fn path_of(address: &str) -> &str {
    let after = address
        .split_once("://")
        .map_or(address, |(_, after)| after);
    after.find('/').map_or("/", |slash| &after[slash..])
}

/// `clock=20261225T093000.000Z-20261225T094000Z`.
fn moments(range: &str) -> Option<(DateTime<Utc>, Option<DateTime<Utc>>)> {
    let range = range.strip_prefix("clock=")?;
    let read = |text: &str| {
        NaiveDateTime::parse_from_str(text.trim_end_matches('Z'), "%Y%m%dT%H%M%S%.f")
            .ok()
            .map(|moment| moment.and_utc())
    };
    let (start, end) = range.split_once('-')?;
    Some((read(start)?, read(end)))
}
