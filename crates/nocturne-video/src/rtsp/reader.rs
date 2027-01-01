//! One track of a running stream: from its packets to units with their time.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use tokio::time::Instant;

use crate::clock::{Clock, Filmed, Lag};
use crate::error::Error;
use crate::media::{Description, Kind, Unit};
use crate::rtp::{self, Packet, Sequence, Step};
use crate::sdp::{Format, Section};
use crate::unpack::{Frame, Unpacker};

/// Packets of one type nobody announced, and none of the announced one, until
/// it is taken for what was meant: the description names a wrong number.
const MISNAMED: u32 = 50;

/// So long film of the place before a jump can still be under way. What carries
/// the old number after that comes from a recorder that does not count on, and
/// is the film that was asked for.
pub(super) const UNDER_WAY: Duration = Duration::from_secs(30);

/// How far sound may lie beside the picture before it is moved, and up to
/// where the two clocks are believed. Less than the first nobody sees; more
/// than the second is no delay but a wrong clock.
const BESIDE: std::ops::RangeInclusive<i64> = 40_000..=1_000_000;

/// Between two pictures of a film that do not follow each other, where nothing
/// tells how long the one before stands.
const USUAL_STEP: i64 = 40_000;

/// The time of the whole session, which all its tracks share.
#[derive(Clone, Copy, Debug)]
pub(super) struct Line {
    /// Now, or a film.
    pub(super) live: bool,
    /// When the first unit came, and the place of that moment.
    began: Option<(Instant, i64)>,
    /// Where the present stretch of a film begins: its moment and its place.
    /// A film has holes; what comes behind one follows at once.
    stretch: Option<(DateTime<Utc>, i64)>,
    /// The furthest place of any track.
    highest: i64,
}

/// How far another track of a film may lie before or behind the beginning of a
/// stretch and still belong to it.
const BEFORE: i64 = 2_000_000;
const BEHIND: i64 = 10_000_000;

impl Line {
    pub(super) fn new(live: bool) -> Self {
        Self {
            live,
            began: None,
            stretch: None,
            highest: 0,
        }
    }

    /// The same line goes on with another play, at another place of the film.
    pub(super) fn jump(&mut self, live: bool) {
        self.live = live;
        self.stretch = None;
        // A film can have run far ahead of the clock on the wall. What is seen
        // live after it goes on from there, or it would lie before everything
        // that was given out, and be left out until the clock has caught up.
        let now = Instant::now();
        if let Some((began, place)) = self.began {
            let here = place + (now - began).as_micros() as i64;
            self.began = Some((now, here.max(self.highest)));
        }
    }

    fn arrived(&mut self, at: Instant) -> i64 {
        let (began, place) = *self.began.get_or_insert((at, 0));
        place + (at - began).as_micros() as i64
    }

    /// Where a track goes on in a film. The first one to come behind a hole
    /// says where, the others find their place beside it.
    fn found(&mut self, filmed: Option<DateTime<Utc>>, step: i64) -> i64 {
        let next = if self.began_nothing() {
            0
        } else {
            self.highest + step
        };
        let Some(filmed) = filmed else { return next };
        if let Some((from, place)) = self.stretch
            && let Some(beside) = (filmed - from).num_microseconds()
            && (-BEFORE..=self.highest - place + BEHIND).contains(&beside)
        {
            return (place + beside).max(0);
        }
        self.stretch = Some((filmed, next));
        next
    }

    fn began_nothing(&self) -> bool {
        self.stretch.is_none() && self.highest == 0
    }
}

pub(super) struct Reader {
    /// `Track::number`.
    pub(super) track: u8,
    pub(super) pictures: bool,
    /// Where its packets come, and its reports.
    pub(super) channels: (u8, u8),
    section: Section,
    /// The payload type that is being read.
    kind: u8,
    unpacker: Unpacker,
    /// Pictures dropped by unpackers that are gone.
    dropped: u64,
    pub(super) sequence: Sequence,
    /// Who sends.
    source: u32,
    /// Packets of another type, one after the other.
    odd: (u8, u32),
    pub(super) odd_in_all: u64,
    clock: Clock,
    filmed: Filmed,
    lag: Lag,
    /// Sound was moved to where the picture is, since its clock last jumped.
    beside: bool,
    /// When the units under way were filmed, by their timestamps (film).
    moments: VecDeque<(u32, DateTime<Utc>)>,
    /// The number of the request before the present one, and when it was over:
    /// packets that it asked for are thrown away.
    over: Option<(u8, Instant)>,
    /// The timestamp of the last unit there is, and whether it was given out.
    last: Option<u32>,
    pub(super) finished: bool,
    /// The last report of the camera: the middle of its time, and when it came.
    report: Option<(u32, Instant)>,
    epoch: u32,
    given_us: i64,
    pub(super) description: Option<Arc<Description>>,
    frames: Vec<Frame>,
}

/// Moments that are kept for units under way. One packet can hold a few pieces
/// of sound, and pictures are under way one at a time.
const MAX_MOMENTS: usize = 64;

impl Reader {
    pub(super) fn new(
        track: u8,
        channels: (u8, u8),
        section: &Section,
        format: &Format,
        unpacker: Unpacker,
    ) -> Self {
        Self {
            track,
            pictures: matches!(unpacker, Unpacker::Units(_) | Unpacker::Jpeg(_)),
            channels,
            section: section.clone(),
            kind: format.number,
            description: unpacker.description(),
            unpacker,
            dropped: 0,
            sequence: Sequence::default(),
            source: 0,
            odd: (0, 0),
            odd_in_all: 0,
            clock: Clock::new(format.clock),
            filmed: Filmed::default(),
            lag: Lag::default(),
            beside: false,
            moments: VecDeque::new(),
            over: None,
            last: None,
            finished: false,
            report: None,
            epoch: 0,
            given_us: i64::MIN,
            frames: Vec::new(),
        }
    }

    /// Whether the camera announced this payload type for this track.
    pub(super) fn knows(&self, kind: u8) -> bool {
        self.kind == kind || self.section.formats.iter().any(|f| f.number == kind)
    }

    pub(super) fn dropped(&self) -> u64 {
        self.dropped + self.unpacker.dropped()
    }

    /// Another place of the film, or live again. `over` is the number of the
    /// request that asked for what still comes.
    pub(super) fn jump(&mut self, over: u8) {
        self.unpacker.anew();
        self.over = Some((over, Instant::now()));
        self.finished = false;
        self.last = None;
        self.moments.clear();
        self.clock = Clock::new(self.clock.rate());
        self.filmed.forget();
        self.lag = Lag::default();
        self.beside = false;
        // The next number may be any.
        self.sequence.anew();
    }

    pub(super) fn packet(
        &mut self,
        packet: &Packet<'_>,
        arrived: Instant,
        line: &mut Line,
        out: &mut VecDeque<Unit>,
    ) -> Result<(), Error> {
        if packet.kind != self.kind && !self.another(packet.kind) {
            return Ok(());
        }
        self.odd.1 = 0;
        if let Some(replay) = packet.replay() {
            if self
                .over
                .is_some_and(|(over, since)| over == replay.asked_by && arrived < since + UNDER_WAY)
            {
                return Ok(());
            }
            self.over = None;
            if let Some(filmed) = replay.filmed
                && self
                    .moments
                    .back()
                    .is_none_or(|last| last.0 != packet.timestamp)
            {
                if self.moments.len() == MAX_MOMENTS {
                    self.moments.pop_front();
                }
                self.moments.push_back((packet.timestamp, filmed));
            }
            if replay.last {
                self.last = Some(packet.timestamp);
            }
        }
        let missing = match self.sequence.step(packet.sequence) {
            Step::Follows => None,
            Step::Missing(packets) => Some(packets),
            Step::Anew => Some(0),
            Step::Again => return Ok(()),
        };
        self.source = packet.source;
        let mut frames = std::mem::take(&mut self.frames);
        let read = self.unpacker.packet(packet, missing, &mut frames);
        self.give(&mut frames, arrived, line, out);
        self.frames = frames;
        read
    }

    /// Nothing more comes: what is complete goes out.
    pub(super) fn end(&mut self, arrived: Instant, line: &mut Line, out: &mut VecDeque<Unit>) {
        let mut frames = Vec::new();
        // Whatever is wrong with the last picture is of no use to anybody now.
        let _ = self.unpacker.end(&mut frames);
        self.give(&mut frames, arrived, line, out);
        self.finished = true;
    }

    /// Whether the last unit was announced and its end has not come.
    pub(super) fn ending(&self) -> bool {
        self.last.is_some()
    }

    fn give(
        &mut self,
        frames: &mut Vec<Frame>,
        arrived: Instant,
        line: &mut Line,
        out: &mut VecDeque<Unit>,
    ) {
        for frame in frames.drain(..) {
            let ticks = frame.ticks;
            if let Some(unit) = self.unit(frame, arrived, line) {
                out.push_back(unit);
            }
            self.finished |= self.last == Some(ticks);
        }
    }

    fn unit(&mut self, frame: Frame, arrived: Instant, line: &mut Line) -> Option<Unit> {
        if let Some(description) = &frame.description {
            // Counted here, because a camera that changes its coding brings
            // another unpacker, which begins to count anew.
            self.epoch += 1;
            self.description = Some(Arc::new(Description {
                epoch: self.epoch,
                ..Description::clone(description)
            }));
        }
        let description = frame.description.and(self.description.clone());
        let reordered = self.description.as_ref().is_some_and(|d| d.reordered);
        let at = line.arrived(arrived);
        while self.moments.len() > 1 && self.moments[0].0 != frame.ticks {
            self.moments.pop_front();
        }
        let moment = self
            .moments
            .front()
            .filter(|(ticks, _)| *ticks == frame.ticks);
        let moment = moment.map(|(_, moment)| *moment);

        let mut jumped = false;
        let mut place = self.clock.place(frame.ticks, reordered, |reached| {
            jumped = reached.is_some();
            if !line.live {
                return line.found(moment, USUAL_STEP).max(reached.unwrap_or(0));
            }
            // How much time passed while the camera set its clock is what our
            // own says.
            let behind = self.lag.now();
            // Another coding has a clock of its own, which knows nothing of
            // how far the one before it came.
            reached.map_or(at.max(self.given_us), |reached| (at - behind).max(reached))
        });
        if jumped {
            self.filmed.forget();
            self.beside = false;
        }
        if place < self.given_us && !reordered {
            if line.live {
                // It was moved back to where the picture is: what lies before
                // the sound that was given out is left out, once.
                return None;
            }
            place = self.given_us;
        }
        self.given_us = place;
        line.highest = line.highest.max(place);
        Some(Unit {
            track: self.track,
            kind: frame.kind,
            stream_us: place,
            filmed: moment.or_else(|| self.filmed.at(place)),
            gap_before: frame.gap_before,
            behind: line.live.then(|| self.lag.behind(at, place)),
            description,
            body: frame.body,
        })
    }

    /// A payload type that is not the one being read. True when it is from now
    /// on.
    fn another(&mut self, kind: u8) -> bool {
        self.odd = (
            kind,
            if self.odd.0 == kind {
                self.odd.1 + 1
            } else {
                1
            },
        );
        let format = self
            .section
            .formats
            .iter()
            .find(|format| format.number == kind);
        if let Some(format) = format
            && let Ok(unpacker) = Unpacker::new(&self.section, format)
        {
            // The camera changed over to another of the codings it offered.
            self.dropped += self.unpacker.dropped();
            self.unpacker = unpacker;
            self.clock = Clock::new(format.clock);
            self.filmed.forget();
            self.kind = kind;
            return true;
        }
        if self.odd.1 >= MISNAMED {
            self.kind = kind;
            return true;
        }
        self.odd_in_all += 1;
        false
    }

    /// The camera says what time it is.
    pub(super) fn reported(
        &mut self,
        timestamp: u32,
        at: Option<DateTime<Utc>>,
        ntp: u64,
        now: Instant,
    ) {
        self.filmed.report(&self.clock, timestamp, at);
        self.report = Some(((ntp >> 16) as u32, now));
    }

    /// When what stands at a place was filmed, as far as this track knows.
    pub(super) fn moment(&self) -> Option<(i64, DateTime<Utc>)> {
        Some((self.given_us, self.filmed.at(self.given_us)?))
    }

    /// Moves the sound to where the picture is. They come by two ways through
    /// the camera, and which was quicker at the beginning says nothing about
    /// which belongs to which.
    pub(super) fn beside(&mut self, picture: (i64, DateTime<Utc>)) {
        let Some((place, moment)) = self.moment().filter(|_| !self.beside) else {
            return;
        };
        let expected = picture.1 + TimeDelta::microseconds(place - picture.0);
        let Some(off) = (moment - expected).num_microseconds() else {
            return;
        };
        self.beside = true;
        if BESIDE.contains(&off.abs()) {
            self.clock.shift(off);
            self.filmed.shift(off);
        }
    }

    /// What we tell the camera about this track.
    pub(super) fn arrived(&self, viewer: u32, now: Instant) -> Option<rtp::Arrived> {
        // Before the first packet there is nobody to report about.
        if !self.sequence.begun() {
            return None;
        }
        let (last_report, since) = self.report.map_or((0, 0), |(ntp, came)| {
            (ntp, ((now - came).as_micros() * 65_536 / 1_000_000) as u32)
        });
        Some(rtp::Arrived {
            source: self.source,
            viewer,
            highest: self.sequence.highest(),
            lost: self.sequence.lost,
            last_report,
            since,
        })
    }

    /// Under which name its packets come.
    pub(super) fn source(&self) -> u32 {
        self.source
    }

    pub(super) fn sound(&self) -> bool {
        matches!(self.unpacker, Unpacker::Sound(_))
    }
}

/// So long nobody waits for the first picture that stands by itself, or for
/// the next after a loss. Cameras that save send one in ten seconds, some in
/// thirty; and to a new connection nearly every camera sends one at once.
pub(super) const WHOLE: Duration = Duration::from_secs(60);

/// Whether a unit ends the waiting for a picture.
pub(super) fn is_picture(kind: Kind) -> bool {
    matches!(kind, Kind::Key | Kind::Picture)
}
