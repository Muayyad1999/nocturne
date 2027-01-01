//! `.dav`, the container many recorders keep their film in: frames one behind
//! the other, each with a head, a tail and the pictures or the sound as the
//! camera coded them. No maker publishes it; the layout is the one open
//! projects found (`docs/dev/features/video.md`, "`.dav`").
//!
//! [`Unpacker`] takes a file as it comes off the network; [`Film`] is a file on
//! a disk, in which one can go back and forth. Pictures that are none for many
//! frames on end are said to be unreadable, and what the reason mostly is.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::sync::Arc;

use bytes::{Buf, Bytes, BytesMut};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};

use crate::media::{Codec, Description, Kind, MAX_UNIT, Unit};
use crate::mp4::Error;
use crate::pictures::{Coding, Pictures};

const BEGIN: &[u8; 4] = b"DHAV";
const TAIL: &[u8; 4] = b"dhav";
/// Some files begin with this word and a head of 1,024 bytes.
const FILE: &[u8; 5] = b"DAHUA";
const HEAD: usize = 24;
const TAIL_SIZE: usize = 8;
/// The shortest frame: of a kind that carries nothing, whose head has 20
/// bytes.
const SHORTEST: usize = 20 + TAIL_SIZE;
/// The longest: a picture and its extension.
const LONGEST: usize = MAX_UNIT + 1024;
/// What may lie before the first frame: more is no file of this kind.
const MAX_BEFORE: u64 = 1024 * 1024;
/// A hole longer than this is not waited through: what comes behind it follows
/// at once, as in a film a recorder plays.
const HOLE_MS: i64 = 10_000;
/// So long the picture before a hole stands.
const USUAL_MS: i64 = 40;
/// How far the running count may lie from the date before it is no count of
/// milliseconds: the date has whole seconds.
const OFF_MS: i64 = 1500;
/// So many pictures at one and the same count, and it is taken for one that
/// stands still, as it does in the files of some recorders. Then the dates say
/// when a second begins, and the pictures a second where in it each lies.
const STILL: u32 = 3;
/// Frames of pictures without a single unit in them before the file is taken
/// for encrypted: a few broken ones happen.
const MAX_UNREADABLE: u32 = 25;
/// Beginnings of frames that are none before a file on a disk is given up: each
/// costs a walk to where its tail should be, and a file made of nothing else
/// would keep the disk busy for days.
const MAX_FALSE: u32 = 10_000;
/// Whole pictures whose place is remembered: a film of a day has some 90,000.
/// Of more, every second one is forgotten, and again when that is not enough.
const MAX_KEYS: usize = 1_000_000;

/// The head of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Head {
    kind: u8,
    /// Of the whole frame.
    length: usize,
    /// Seconds since 1970 as the recorder's own clock showed them.
    second: i64,
    /// A count of milliseconds that runs over.
    millis: u16,
    extension: usize,
}

impl Head {
    /// Out of the first 24 bytes, if they can be a head.
    fn read(bytes: &[u8]) -> Option<Self> {
        let head: &[u8; HEAD] = bytes.first_chunk()?;
        let word =
            |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (length, date) = (word(12) as usize, word(16));
        let second =
            NaiveDate::from_ymd_opt(2000 + (date >> 26) as i32, date >> 22 & 15, date >> 17 & 31)
                .and_then(|day| {
                    day.and_hms_opt(date >> 12 & 31, date >> 6 & 63, (date & 63).min(59))
                });
        (head.starts_with(BEGIN) && (SHORTEST..=LONGEST).contains(&length)).then(|| Self {
            kind: head[4],
            length,
            // A frame without a date is still a frame.
            second: second.map_or(0, |moment| moment.and_utc().timestamp()),
            millis: u16::from_le_bytes([head[20], head[21]]),
            extension: usize::from(head[22]),
        })
    }

    fn is_picture(&self) -> bool {
        matches!(self.kind, KEY | OTHER)
    }
}

const KEY: u8 = 0xfd;
const OTHER: u8 = 0xfc;
const SOUND: u8 = 0xf0;

/// The time of the film, out of two clocks that each tell half of it: a date
/// without milliseconds, and milliseconds without a beginning.
#[derive(Clone, Copy, Debug, Default)]
struct Line {
    last: Option<(i64, u16)>,
    /// The place of the last frame, in milliseconds since the first.
    place: i64,
    /// What has to be added to a place to have the moment: it lies between
    /// these two, and every frame narrows it.
    between: (i64, i64),
    still: Still,
}

/// Since when the count has not moved.
#[derive(Clone, Copy, Debug, Default)]
struct Still {
    /// A date, and the place at which its second began.
    second: i64,
    place: i64,
    /// Pictures since the count moved, and those of them in this second.
    pictures: u32,
    within: i64,
}

impl Line {
    /// The next frame: `true` when a hole lies before it. `stands` is how long
    /// a picture usually does; `None` for sound.
    fn step(&mut self, second: i64, millis: u16, stands: Option<i64>) -> bool {
        let by_date = second * 1000;
        let Some((last, count)) = self.last.replace((second, millis)) else {
            self.between = (by_date, by_date + 1000);
            self.still = Still {
                second,
                within: 1,
                ..Still::default()
            };
            return false;
        };
        let dates = (second - last) * 1000;
        // The count runs over every 65 seconds; the dates say how often.
        let moved = i64::from(millis.wrapping_sub(count));
        let counted = moved + (dates - moved + 32_768).div_euclid(65_536) * 65_536;
        let mut step = if (counted - dates).abs() <= OFF_MS {
            counted
        } else if (-HOLE_MS..0).contains(&dates) && moved <= HOLE_MS {
            // Somebody put the clock right by a few seconds. The count knows
            // nothing of that, and no picture is shown before the last.
            moved
        } else {
            dates
        };
        if moved == 0 && dates >= 0 {
            self.still.second = second;
            self.still.place += dates;
            if dates > 0 {
                self.still.within = 0;
            }
            if let Some(stands) = stands {
                self.still.pictures += 1;
                if self.still.pictures >= STILL {
                    let inside = (self.still.within * stands).min(999);
                    step = (self.still.place + inside - self.place).max(0);
                }
                self.still.within += 1;
            }
        }
        let hole = !(-HOLE_MS..=HOLE_MS).contains(&step);
        self.place += if hole { USUAL_MS } else { step };
        if moved != 0 || dates < 0 || hole {
            self.still = Still {
                second,
                place: self.place,
                pictures: if moved == 0 { self.still.pictures } else { 0 },
                within: 1,
            };
        }
        let here = (by_date - self.place, by_date - self.place + 1000);
        let (from, to) = (self.between.0.max(here.0), self.between.1.min(here.1));
        self.between = if hole || from >= to { here } else { (from, to) };
        hole
    }

    /// When the last frame was filmed, by the recorder's clock.
    fn moment(&self) -> i64 {
        self.place + self.between.0
    }
}

/// What the extension says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Says {
    picture: Option<(u8, u8)>,
    size: Option<(u32, u32)>,
    /// Channels, coding, number of the rate.
    sound: Option<(u8, u8, u8)>,
}

impl Says {
    fn read(mut extension: &[u8]) -> Self {
        let mut says = Self::default();
        while let Some(&kind) = extension.first() {
            let length = match kind {
                0x80 | 0x81 | 0x83..=0x85 | 0x8b | 0x94 | 0x96 | 0xa0 | 0xb2 | 0xb4 => 4,
                0x82 | 0x88 | 0x8c | 0x91..=0x93 | 0x95 | 0x9a | 0x9b | 0xb3 => 8,
                // Whatever follows, its length is not known.
                _ => break,
            };
            let Some((entry, rest)) = extension.split_at_checked(length) else {
                break;
            };
            extension = rest;
            let wide = |at: usize| u32::from(u16::from_le_bytes([entry[at], entry[at + 1]]));
            match kind {
                0x80 => says.size = Some((u32::from(entry[2]) * 8, u32::from(entry[3]) * 8)),
                0x81 => says.picture = Some((entry[2], entry[3])),
                0x82 => says.size = Some((wide(4), wide(6))),
                0x83 => says.sound = Some((entry[1], entry[2], entry[3])),
                0x8c => says.sound = Some((entry[2], entry[3], entry[4])),
                _ => {}
            }
        }
        says
    }
}

/// Rates by their number.
const RATES: [u32; 13] = [
    8000, 4000, 8000, 11_025, 16_000, 20_000, 22_050, 32_000, 44_100, 48_000, 96_000, 192_000,
    64_000,
];

enum Look {
    Units(Coding, Box<Pictures>),
    Jpeg,
}

/// Takes such a file apart as it comes.
pub struct Unpacker {
    held: BytesMut,
    /// How far the recorder's clock is ahead of UTC.
    zone: TimeDelta,
    line: Line,
    look: Option<Look>,
    pictures: Given,
    sound: Given,
    sound_says: Option<(u8, u8, u8)>,
    /// How long a picture stands, in milliseconds, as the file says it.
    stands: i64,
    ready: VecDeque<Unit>,
    /// Bytes before the first frame.
    before: u64,
    begun: bool,
    /// Something is missing before the next frame.
    astray: bool,
    /// The same before the next picture, where each stands by itself.
    gap: bool,
    unreadable: u32,
    ended: bool,
}

/// What was given out of one track.
#[derive(Default)]
struct Given {
    description: Option<Arc<Description>>,
    /// The number of the last description.
    epoch: u32,
    last_us: i64,
}

impl Given {
    fn unit(
        &mut self,
        kind: Kind,
        place_ms: i64,
        filmed: Option<DateTime<Utc>>,
        body: Bytes,
    ) -> Unit {
        self.last_us = self.last_us.max(place_ms * 1000);
        Unit {
            track: u8::from(kind == Kind::Sound),
            kind,
            stream_us: self.last_us,
            filmed,
            gap_before: None,
            behind: None,
            description: None,
            body,
        }
    }

    /// A description that is not the one before: the unit that brings it says
    /// so.
    fn described(&mut self, new: Description) -> Option<Arc<Description>> {
        let same = Description {
            epoch: self.epoch,
            ..new
        };
        if self.description.as_deref() == Some(&same) {
            return None;
        }
        self.epoch += 1;
        self.description = Some(Arc::new(Description {
            epoch: self.epoch,
            ..same
        }));
        self.description.clone()
    }

    /// The same track at another place of the film: it is described anew, and
    /// no number of a description comes twice.
    fn elsewhere(&self) -> Self {
        Self {
            epoch: self.epoch,
            ..Self::default()
        }
    }
}

impl Unpacker {
    /// `zone` is how far the recorder's clock is ahead of UTC: the file holds
    /// its local time and does not say which.
    pub fn new(zone: TimeDelta) -> Self {
        Self {
            held: BytesMut::new(),
            zone,
            line: Line::default(),
            look: None,
            pictures: Given::default(),
            sound: Given::default(),
            sound_says: None,
            stands: USUAL_MS,
            ready: VecDeque::new(),
            before: 0,
            begun: false,
            astray: false,
            gap: false,
            unreadable: 0,
            ended: false,
        }
    }

    /// The next bytes of the file, in pieces of any size.
    pub fn push(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
    }

    /// Nothing more comes: what is held and waits for its end will not get it.
    pub fn end(&mut self) {
        self.ended = true;
    }

    /// The next picture or piece of sound out of what was pushed, `None` until
    /// more comes. What is broken is passed over, and the next picture says
    /// that something is missing before it.
    pub fn next_unit(&mut self) -> Result<Option<Unit>, Error> {
        loop {
            if let Some(unit) = self.ready.pop_front() {
                return Ok(Some(unit));
            }
            if !self.held.starts_with(BEGIN) {
                if !self.search()? {
                    return Ok(None);
                }
                continue;
            }
            if self.held.len() < HEAD {
                if self.ended {
                    self.held.clear();
                }
                return Ok(None);
            }
            let Some(head) = Head::read(&self.held) else {
                self.pass_over(BEGIN.len())?;
                continue;
            };
            // The tail says that the frame is whole. Where it is cut off or
            // was written over, the next frame stands somewhere before it.
            let whole = self.held.get(..head.length);
            if whole.is_none() && !self.ended {
                self.held.reserve(head.length - self.held.len());
                return Ok(None);
            }
            if !whole.is_some_and(ends_well) {
                self.pass_over(BEGIN.len())?;
                continue;
            }
            self.begun = true;
            let frame = self.held.split_to(head.length);
            self.frame(&head, &frame)?;
        }
    }

    /// Goes on to where a frame could begin. `false` when more has to come.
    fn search(&mut self) -> Result<bool, Error> {
        if !self.begun && self.held.starts_with(FILE) {
            if self.held.len() < 1024 {
                return Ok(false);
            }
            self.held.advance(1024);
            return Ok(true);
        }
        let found = self
            .held
            .windows(BEGIN.len())
            .position(|four| four == BEGIN);
        // The last three bytes can be the beginning of the word.
        let passed = found.unwrap_or(self.held.len().saturating_sub(BEGIN.len() - 1));
        if passed > 0 {
            self.pass_over(passed)?;
        }
        Ok(found.is_some())
    }

    fn pass_over(&mut self, bytes: usize) -> Result<(), Error> {
        self.held.advance(bytes);
        self.astray = true;
        if !self.begun {
            self.before += bytes as u64;
            if self.before > MAX_BEFORE {
                return Err(Error::Empty);
            }
        }
        Ok(())
    }

    fn frame(&mut self, head: &Head, frame: &[u8]) -> Result<(), Error> {
        if !head.is_picture() && head.kind != SOUND {
            return Ok(());
        }
        // The shortest frame ends before a whole head does.
        let content = frame.get(HEAD..frame.len() - TAIL_SIZE);
        let content = content.and_then(|content| content.split_at_checked(head.extension));
        let says = content.map_or_else(Says::default, |(extension, _)| Says::read(extension));
        let hole = self.time(head, &says);
        let missing = std::mem::take(&mut self.astray) | hole;
        match &mut self.look {
            Some(Look::Units(_, pictures)) if missing => pictures.lost(0),
            // A picture that leans on none is shown, and says it all the same.
            Some(Look::Jpeg) => self.gap |= missing,
            _ => {}
        }
        let Some((_, body)) = content else {
            return Ok(());
        };
        if head.kind == SOUND {
            self.heard(says, body);
            return Ok(());
        }
        self.seen(says, body)
    }

    /// Counts a frame of pictures or sound: `true` when a hole lies before it.
    fn time(&mut self, head: &Head, says: &Says) -> bool {
        if let Some((_, fps @ 1..)) = says.picture {
            self.stands = 1000 / i64::from(fps);
        }
        let stands = head.is_picture().then_some(self.stands);
        self.line.step(head.second, head.millis, stands)
    }

    fn filmed(&self) -> Option<DateTime<Utc>> {
        let moment = DateTime::from_timestamp_millis(self.line.moment())?;
        self.line.last.filter(|(second, _)| *second != 0)?;
        moment.checked_sub_signed(self.zone)
    }

    fn seen(&mut self, says: Says, body: &[u8]) -> Result<(), Error> {
        let coding = says.picture.map(|(coding, _)| coding);
        let fps = says
            .picture
            .map(|(_, fps)| f32::from(fps))
            .filter(|&fps| fps > 0.0);
        let wanted = match coding {
            Some(2 | 4 | 8) => Some(Coding::H264),
            Some(12) => Some(Coding::H265),
            Some(3) => None,
            // It does not say: the set a whole picture begins with does.
            _ => match &self.look {
                Some(Look::Units(coding, _)) => Some(*coding),
                Some(Look::Jpeg) => None,
                None if body.starts_with(&[0xff, 0xd8]) => None,
                None => {
                    let unit = crate::bits::units(body).next().map(|unit| body[unit.start]);
                    let coding = match unit {
                        Some(0x40 | 0x42) => Coding::H265,
                        _ => Coding::H264,
                    };
                    Some(coding)
                }
            },
        };
        let same = match (&self.look, wanted) {
            (Some(Look::Units(old, _)), Some(new)) => *old == new,
            (Some(Look::Jpeg), None) => true,
            _ => false,
        };
        if !same {
            self.look = Some(wanted.map_or(Look::Jpeg, |coding| {
                Look::Units(coding, Box::new(Pictures::new(coding, fps)))
            }));
        }
        let (place, filmed) = (self.line.place, self.filmed());
        let too_large = |why: crate::Error| Error::NotRead(why.to_string());
        let unit = match &mut self.look {
            Some(Look::Units(_, pictures)) => {
                // Every picture begins with a start code. What does not is
                // not what its head says.
                if body.starts_with(&[0, 0, 1]) || body.starts_with(&[0, 0, 0, 1]) {
                    pictures.unit(body);
                }
                if pictures.has_slices() {
                    self.unreadable = 0;
                } else {
                    pictures.lost(0);
                    return self.cannot_read();
                }
                let Some(picture) = pictures.end().map_err(too_large)? else {
                    return Ok(());
                };
                let kind = if picture.key {
                    Kind::Key
                } else {
                    Kind::Picture
                };
                let mut unit = self.pictures.unit(kind, place, filmed, picture.body);
                unit.gap_before = picture.gap_before;
                unit.description = picture
                    .description
                    .and_then(|new| self.pictures.described(Description::clone(&new)));
                unit
            }
            _ => {
                let Some(size) = crate::jpeg::size(body) else {
                    return self.cannot_read();
                };
                self.unreadable = 0;
                let description = crate::jpeg::describe(size);
                if description.too_large() {
                    let (width, height) = size;
                    return Err(too_large(crate::Error::TooLarge { width, height }));
                }
                let body = Bytes::copy_from_slice(body);
                let mut unit = self.pictures.unit(Kind::Key, place, filmed, body);
                unit.description = self.pictures.described(description);
                unit.gap_before = std::mem::take(&mut self.gap).then_some(0);
                unit
            }
        };
        self.ready.push_back(unit);
        Ok(())
    }

    fn cannot_read(&mut self) -> Result<(), Error> {
        self.unreadable += 1;
        if self.unreadable <= MAX_UNREADABLE {
            return Ok(());
        }
        Err(Error::NotRead(
            "the pictures in this film cannot be read; most likely the recorder has encrypted them"
                .to_owned(),
        ))
    }

    fn heard(&mut self, says: Says, body: &[u8]) {
        self.sound_says = says.sound.or(self.sound_says);
        let Some((channels, coding, rate)) = self.sound_says else {
            return;
        };
        let (codec, name) = match coding {
            0x0e => (Codec::Alaw, "alaw"),
            0x0a | 0x16 => (Codec::Ulaw, "ulaw"),
            0x0c | 0x10 => (Codec::Pcm, "pcm-s16"),
            0x1a => return self.heard_aac(body),
            // Sound nobody here plays costs nobody the pictures.
            _ => return,
        };
        let description = Description {
            epoch: 1,
            codec,
            name: name.to_owned(),
            record: Bytes::new(),
            own_record: Bytes::new(),
            width: 0,
            height: 0,
            fps: None,
            rate: RATES.get(usize::from(rate)).copied().unwrap_or(8000),
            channels: channels.clamp(1, 8),
            reordered: false,
        };
        self.give_sound(self.line.place, description, body);
    }

    fn give_sound(&mut self, place: i64, description: Description, body: &[u8]) {
        if body.is_empty() {
            return;
        }
        let (filmed, body) = (self.filmed(), Bytes::copy_from_slice(body));
        let mut unit = self.sound.unit(Kind::Sound, place, filmed, body);
        unit.description = self.sound.described(description);
        self.ready.push_back(unit);
    }

    /// AAC with a head of seven or nine bytes before each unit (ISO/IEC
    /// 13818-7, 6.2).
    fn heard_aac(&mut self, mut body: &[u8]) {
        let mut place = self.line.place;
        while let &[0xff, second, third, fourth, fifth, sixth, _, ..] = body
            && second & 0xf6 == 0xf0
        {
            let long = if second & 1 == 1 { 7 } else { 9 };
            let size =
                usize::from(fourth & 3) << 11 | usize::from(fifth) << 3 | usize::from(sixth >> 5);
            let Some((unit, rest)) = body.split_at_checked(size).filter(|_| size > long) else {
                return;
            };
            body = rest;
            let (kind, rate) = (third >> 6, third >> 2 & 15);
            let channels = (third & 1) << 2 | fourth >> 6;
            // The same said as a file says it (ISO/IEC 14496-3, 1.6.2.1).
            let setup = [(kind + 1) << 3 | rate >> 1, rate << 7 | channels << 3];
            let Ok(description) = crate::sound::aac(&setup) else {
                return;
            };
            let rate = description.rate;
            self.give_sound(place, description, &unit[long..]);
            place += i64::from(1024 * 1000 / rate);
        }
    }
}

fn ends_well(frame: &[u8]) -> bool {
    let (_, tail) = frame.split_at(frame.len() - TAIL_SIZE);
    tail.starts_with(TAIL) && tail[4..] == (frame.len() as u32).to_le_bytes()
}

/// Such a file on a disk.
pub struct Film<F> {
    file: BufReader<F>,
    unpacker: Unpacker,
    /// Where each whole picture lies, and how the line stood before it.
    keys: Vec<(u64, Line, i64)>,
    first: Option<DateTime<Utc>>,
    last: Option<DateTime<Utc>>,
    length_ms: i64,
}

/// What is read at once.
const READ: usize = 64 * 1024;

impl<F: Read + Seek> Film<F> {
    /// Opens a file and looks at the head of every frame in it, which takes a
    /// second or two for an hour of film. `zone` as in [`Unpacker::new`]. Of a
    /// file longer than eight gigabytes nothing is read.
    pub fn open(mut file: F, zone: TimeDelta) -> Result<Self, Error> {
        let length = file.seek(SeekFrom::End(0))?;
        if length > crate::mp4::MAX_FILE {
            return Err(Error::NotRead(
                "the file is larger than the eight gigabytes that are read here".to_owned(),
            ));
        }
        file.seek(SeekFrom::Start(0))?;
        let mut film = Self {
            file: BufReader::with_capacity(READ, file),
            unpacker: Unpacker::new(zone),
            keys: Vec::new(),
            first: None,
            last: None,
            length_ms: 0,
        };
        film.look_through(length)?;
        film.go_to(0)?;
        Ok(film)
    }

    fn look_through(&mut self, length: u64) -> Result<(), Error> {
        let mut at = 0;
        let mut begun = false;
        let (mut none, mut keys, mut every) = (0, 0_u64, 1);
        // Time is counted by the same hand that counts it while playing.
        let counter = &mut self.unpacker;
        while let Some(found) = find(&mut self.file, at, length)? {
            if !begun && found > MAX_BEFORE {
                break;
            }
            if none > MAX_FALSE {
                return Err(Error::NotRead(
                    "the file is too badly damaged to be read".to_owned(),
                ));
            }
            let mut bytes = [0; HEAD];
            self.file.read_exact(&mut bytes)?;
            let Some(head) = Head::read(&bytes).filter(|head| found + head.length as u64 <= length)
            else {
                none += 1;
                at = found + BEGIN.len() as u64;
                self.file.seek(SeekFrom::Start(at))?;
                continue;
            };
            let mut tail = [0; TAIL_SIZE];
            let mut between = head.length as i64 - (HEAD + TAIL_SIZE) as i64;
            let mut extension = [0; 255];
            let extension = &mut extension[..head.extension];
            if between >= extension.len() as i64 {
                self.file.read_exact(extension)?;
                between -= extension.len() as i64;
            }
            self.file.seek_relative(between)?;
            self.file.read_exact(&mut tail)?;
            if !tail.starts_with(TAIL) || tail[4..] != (head.length as u32).to_le_bytes() {
                none += 1;
                at = found + BEGIN.len() as u64;
                self.file.seek(SeekFrom::Start(at))?;
                continue;
            }
            begun = true;
            at = found + head.length as u64;
            if !head.is_picture() && head.kind != SOUND {
                continue;
            }
            let before = counter.line;
            counter.time(&head, &Says::read(extension));
            if head.kind == KEY {
                if keys.is_multiple_of(every) {
                    self.keys.push((found, before, counter.line.place));
                }
                keys += 1;
                if self.keys.len() >= MAX_KEYS {
                    let mut number = 0;
                    self.keys.retain(|_| {
                        number += 1;
                        number % 2 == 1
                    });
                    every *= 2;
                }
            }
            self.first = self.first.or(counter.filmed());
            self.last = counter.filmed().or(self.last);
            self.length_ms = self.length_ms.max(counter.line.place + USUAL_MS);
        }
        if self.keys.is_empty() {
            return Err(Error::Empty);
        }
        Ok(())
    }

    /// From when to when it was filmed, by the recorder's clock.
    pub fn filmed(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        self.first.zip(self.last)
    }

    /// How long it is, without the holes in it.
    pub fn length(&self) -> TimeDelta {
        TimeDelta::milliseconds(self.length_ms)
    }

    /// Goes to the last whole picture at or before a moment of the film, in
    /// the numbers of [`Unit::stream_us`], or to the first one.
    pub fn go_to(&mut self, moment_us: i64) -> Result<(), Error> {
        let after = self
            .keys
            .partition_point(|(_, _, place)| place * 1000 <= moment_us);
        let (at, line, _) = self.keys[after.saturating_sub(1)];
        self.file.seek(SeekFrom::Start(at))?;
        // Everything is said anew to whoever plays from here.
        self.unpacker = Unpacker {
            line,
            stands: self.unpacker.stands,
            begun: true,
            pictures: self.unpacker.pictures.elsewhere(),
            sound: self.unpacker.sound.elsewhere(),
            ..Unpacker::new(self.unpacker.zone)
        };
        Ok(())
    }

    /// The next picture or piece of sound, `None` at the end of the film.
    pub fn next_unit(&mut self) -> Result<Option<Unit>, Error> {
        loop {
            if let Some(unit) = self.unpacker.next_unit()? {
                return Ok(Some(unit));
            }
            let more = self.file.fill_buf()?;
            if more.is_empty() {
                if std::mem::replace(&mut self.unpacker.ended, true) {
                    return Ok(None);
                }
                continue;
            }
            let length = more.len();
            self.unpacker.push(more);
            self.file.consume(length);
        }
    }
}

/// The next place where a frame could begin, and the file standing there.
fn find<F: Read + Seek>(
    file: &mut BufReader<F>,
    mut at: u64,
    length: u64,
) -> io::Result<Option<u64>> {
    loop {
        if at + (HEAD + TAIL_SIZE) as u64 > length {
            return Ok(None);
        }
        let held = file.fill_buf()?;
        if held.len() < BEGIN.len() {
            // Only at the edge of the buffer.
            file.seek(SeekFrom::Start(at))?;
            if file.fill_buf()?.len() < BEGIN.len() {
                return Ok(None);
            }
            continue;
        }
        let found = held.windows(BEGIN.len()).position(|four| four == BEGIN);
        let passed = found.unwrap_or(held.len() - (BEGIN.len() - 1));
        file.consume(passed);
        at += passed as u64;
        if found.is_some() {
            return Ok(Some(at));
        }
    }
}

#[cfg(test)]
#[path = "dav_tests.rs"]
mod tests;
