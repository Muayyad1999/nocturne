//! A film as it grows: a head, then a piece a second, each complete in itself
//! (ISO/IEC 14496-12, 8.8).

use std::time::Duration;

use bytes::Bytes;
use chrono::{DateTime, TimeDelta, Utc};

use super::Error;
use super::boxes::{Put, boxed, full};
use super::entry::{self, Sound};
use super::index::MAX_SAMPLES;
use crate::media::{Codec, Description, Kind, MAX_UNIT, Unit};
use crate::sound::{from_alaw, from_ulaw};

/// Ticks a second of every track of pictures: what cameras count in.
pub(super) const CLOCK: u32 = 90_000;
/// Ticks a second of the film itself.
pub(super) const FILM_CLOCK: u32 = 1000;
/// A piece is written after so long, or at the next whole picture.
const PIECE: i64 = CLOCK as i64;
/// What is held before a piece is written whatever its length: two pictures
/// of the largest kind.
const MAX_HELD: usize = 2 * MAX_UNIT;
/// Pictures that come out of order are held up to the next whole one, so many
/// at most: more than any camera sends between two whole ones.
const MAX_PICTURES: usize = 2000;
/// Sound that is off by less stays where it is: the clock of a camera's sound
/// and that of its pictures never agree to the millisecond.
const OFF_MS: i64 = 100;
/// A film with more pictures and units of sound ends at the next whole picture,
/// well before the most that an index is read with: what is beyond that would be
/// lost when the film is finished.
const MAX_TAKEN: usize = MAX_SAMPLES / 10 * 9;
/// The same of plain samples, which a file counts in 32 bits: a day at 48 kHz,
/// six at 8.
const MAX_PLAIN: i64 = 4_200_000_000;
/// So long the last picture stands where the stream has no other to tell.
const USUAL: i64 = PIECE / 25;

/// How a film begins.
#[derive(Clone, Copy, Debug)]
pub struct Start {
    /// The moment of its first picture, by our own clock.
    pub created: DateTime<Utc>,
    /// A longer stretch without a picture begins another film. In a shorter
    /// one the last picture stands until the next.
    pub longest_gap: Duration,
}

impl Start {
    /// A film of what is seen now: thirty seconds without a picture end it.
    pub fn new(created: DateTime<Utc>) -> Self {
        Self {
            created,
            longest_gap: Duration::from_secs(30),
        }
    }
}

/// What became of a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pushed {
    /// It is in the film, and these bytes are to be written: mostly none, and
    /// once a second a piece.
    Taken(Vec<u8>),
    /// It is not in the film: a film begins with a whole picture, and sound
    /// before that is left out; documents have no place in it.
    LeftOut,
    /// It does not fit into this film any more, because the coding or the size
    /// changed or because too much is missing. This film ends here; the same
    /// unit begins the next one.
    Another,
}

struct Picture {
    at: i64,
    key: bool,
    body: Bytes,
}

/// A run of sound without a hole.
struct Run {
    begins: i64,
    /// Length and size of each unit of AAC; empty for plain samples.
    units: Vec<(u32, u32)>,
    length: i64,
    data: Vec<u8>,
}

struct Track {
    how: Sound,
    description: Description,
    runs: Vec<Run>,
    /// Bytes in them.
    held: usize,
    /// Where the next piece of sound belongs.
    end: Option<i64>,
}

/// Makes the pieces of a film.
pub struct Pieces {
    start: Start,
    description: Description,
    sound: Option<Track>,
    /// Where the first picture stands in the stream.
    begins_us: Option<i64>,
    waiting: Vec<Picture>,
    held: usize,
    /// Pictures, units of sound and pieces of plain samples in the whole film,
    /// each of which the index has a line for.
    taken: usize,
    /// The time of the picture that came last, and how long it stands if none
    /// follows: as long as the one before it did, or the one before that, for
    /// one of them can have stood through a gap.
    last: i64,
    step: i64,
    before: i64,
    /// When the last picture was filmed, and its place in the stream.
    filmed: Option<(DateTime<Utc>, i64)>,
    /// Up to where pictures were written, in the order of decoding.
    written: i64,
    number: u32,
}

/// Flags of a sample (ISO/IEC 14496-12, 8.8.3.1): leans on nothing; leans on
/// others and is none to begin with.
const KEY: u32 = 0x0200_0000;
const OTHER: u32 = 0x0101_0000;

impl Pieces {
    /// A film of these pictures, and of this sound where there is some. Fails
    /// where a film file cannot hold them.
    pub fn new(
        start: Start,
        pictures: &Description,
        sound: Option<&Description>,
    ) -> Result<Self, Error> {
        let not_kept = |d: &Description| Error::NotKept(d.name.clone());
        if !matches!(pictures.codec, Codec::H264 | Codec::H265 | Codec::Jpeg) {
            return Err(not_kept(pictures));
        }
        let sound = sound.map(|description| {
            let how = entry::sound(description).ok_or_else(|| not_kept(description))?;
            if description.rate == 0 || description.channels == 0 {
                return Err(not_kept(description));
            }
            Ok(Track {
                how,
                description: description.clone(),
                runs: Vec::new(),
                held: 0,
                end: None,
            })
        });
        Ok(Self {
            start,
            description: pictures.clone(),
            sound: sound.transpose()?,
            begins_us: None,
            waiting: Vec::new(),
            held: 0,
            taken: 0,
            last: 0,
            step: USUAL,
            before: i64::MAX,
            filmed: None,
            written: 0,
            number: 0,
        })
    }

    /// The beginning of the file, before any piece.
    pub fn head(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(1024);
        boxed(&mut out, *b"ftyp", |out| {
            out.extend_from_slice(b"isom");
            out.u32(0x200);
            out.extend_from_slice(b"isomiso2iso5iso6mp41");
        });
        // Becomes the head of one large box of data when the film is finished.
        boxed(&mut out, *b"free", |out| out.zeros(8));
        let created = since_1904(self.start.created);
        let mut tracks = vec![Head {
            number: 1,
            pictures: true,
            scale: CLOCK,
            size: (self.description.width, self.description.height),
            entry: Vec::new(),
        }];
        entry::pictures(&mut tracks[0].entry, &self.description);
        if let Some(sound) = &self.sound {
            let mut entry = Vec::new();
            entry::sounds(&mut entry, &sound.description, sound.how);
            tracks.push(Head {
                number: 2,
                pictures: false,
                scale: sound.description.rate,
                size: (0, 0),
                entry,
            });
        }
        boxed(&mut out, *b"moov", |out| {
            film_head(out, created, 0, tracks.len() as u32 + 1);
            for track in &tracks {
                track.write(out, created, None);
            }
            boxed(out, *b"mvex", |out| {
                for track in &tracks {
                    // Plain samples are all alike, and said to be once.
                    let plain = self.sound.as_ref().filter(|s| s.how == Sound::Plain);
                    let (length, size) = match plain {
                        Some(sound) if !track.pictures => {
                            (1, 2 * u32::from(sound.description.channels))
                        }
                        _ => (0, 0),
                    };
                    full(out, *b"trex", 0, 0, |out| {
                        for value in [track.number, 1, length, size, 0] {
                            out.u32(value);
                        }
                    });
                }
            });
        });
        out
    }

    /// Takes the next unit of the stream, pictures and sound alike.
    pub fn push(&mut self, unit: &Unit) -> Pushed {
        let another = |ours: &Description| {
            unit.description.as_ref().is_some_and(|theirs| {
                theirs.codec != ours.codec
                    || theirs.own_record != ours.own_record
                    || (theirs.width, theirs.height) != (ours.width, ours.height)
                    || (theirs.rate, theirs.channels) != (ours.rate, ours.channels)
            })
        };
        match unit.kind {
            Kind::Key | Kind::Picture => {
                let full = self.taken >= MAX_TAKEN
                    || self.sound.as_ref().is_some_and(|sound| {
                        sound.how == Sound::Plain && sound.end.unwrap_or(0) >= MAX_PLAIN
                    });
                if another(&self.description) || full && unit.kind == Kind::Key {
                    return Pushed::Another;
                }
                // The same sets, and by now it is known that its pictures come
                // in another order than they are shown.
                self.description.reordered |=
                    unit.description.as_ref().is_some_and(|new| new.reordered);
                self.picture(unit)
            }
            Kind::Sound => {
                let (Some(begins), Some(track)) = (self.begins_us, &mut self.sound) else {
                    return Pushed::LeftOut;
                };
                if another(&track.description) {
                    return Pushed::Another;
                }
                // While no picture comes nothing is written, and sound alone
                // must not fill the memory: a film of it is none.
                let at = unit.stream_us - begins;
                let alone = ticks(at, CLOCK) - self.last > longest(&self.start);
                if alone || track.held >= MAX_HELD {
                    return Pushed::LeftOut;
                }
                let pushed = track.take(at, &unit.body);
                self.taken += usize::from(pushed != Pushed::LeftOut && track.how == Sound::Aac);
                pushed
            }
            Kind::Metadata => Pushed::LeftOut,
        }
    }

    fn picture(&mut self, unit: &Unit) -> Pushed {
        let key = unit.kind == Kind::Key;
        let begins = match self.begins_us {
            Some(begins) => begins,
            None if key => *self.begins_us.insert(unit.stream_us),
            None => return Pushed::LeftOut,
        };
        let mut at = ticks(unit.stream_us - begins, CLOCK);
        // A recorder leaves the holes of its film out, and only the moments of
        // filming say that one was there. Of what is seen now they say
        // nothing: a camera's clock can be set at any time.
        let hole = match (self.filmed, unit.filmed) {
            (Some((was, then)), Some(filmed)) if unit.behind.is_none() => {
                let beside = TimeDelta::microseconds(unit.stream_us - then);
                filmed - was - beside
            }
            _ => TimeDelta::zero(),
        };
        let too_long = hole
            .abs()
            .to_std()
            .is_ok_and(|hole| hole > self.start.longest_gap);
        if at - self.last > longest(&self.start) || too_long {
            return Pushed::Another;
        }
        if let Some(filmed) = unit.filmed {
            self.filmed = Some((filmed, unit.stream_us));
        }
        // A stream that says it is in order has no two pictures at one time.
        let ordered = !self.description.reordered;
        if ordered && self.number + self.waiting.len() as u32 > 0 {
            at = at.max(self.last + 1);
            let step = at - self.last;
            self.step = step.min(self.before);
            self.before = step;
        }
        let mut piece = Vec::new();
        if let Some(first) = self.waiting.first() {
            let long = ordered && at - first.at >= PIECE;
            let much = self.held >= MAX_HELD || self.waiting.len() >= MAX_PICTURES;
            if key || long || much {
                piece = self.piece(at);
            }
        }
        self.last = self.last.max(at);
        self.held += unit.body.len();
        self.taken += 1;
        self.waiting.push(Picture {
            at,
            key,
            body: unit.body.clone(),
        });
        Pushed::Taken(piece)
    }

    /// Whatever waits, as the last piece. Afterwards the film is complete.
    pub fn rest(&mut self) -> Vec<u8> {
        let sound = self
            .sound
            .as_ref()
            .is_some_and(|sound| !sound.runs.is_empty());
        if self.waiting.is_empty() && !sound {
            return Vec::new();
        }
        self.piece(self.last + self.step)
    }

    /// One piece of everything that waits; its last picture stands until
    /// `next`.
    fn piece(&mut self, next: i64) -> Vec<u8> {
        let pictures = std::mem::take(&mut self.waiting);
        self.held = 0;
        // Pictures are decoded in the order they came and shown in that of
        // their times. So the times, sorted, are when each is decoded, and
        // the difference stands beside it (8.6.1.3). Strictly one after the
        // other, whatever a broken stream says.
        let mut decoded: Vec<i64> = pictures.iter().map(|picture| picture.at).collect();
        decoded.sort_unstable();
        let begins = self.written;
        let mut earliest = begins;
        for at in &mut decoded {
            *at = (*at).max(earliest);
            earliest = *at + 1;
        }
        let end = next.max(earliest);
        let shifted = pictures.iter().zip(&decoded).any(|(p, &at)| p.at != at);
        self.written = if pictures.is_empty() { begins } else { end };

        let runs = self.sound.as_mut().map_or_else(Vec::new, |s| {
            s.held = 0;
            std::mem::take(&mut s.runs)
        });
        self.taken += runs.len();
        self.number += 1;
        let mut out = Vec::new();
        // Where the offsets stand that are known only when the head is
        // written, and what comes there.
        let mut offsets: Vec<(usize, usize)> = Vec::new();
        let mut data = 0;
        boxed(&mut out, *b"moof", |out| {
            full(out, *b"mfhd", 0, 0, |out| out.u32(self.number));
            if let Some(&first) = decoded.first() {
                let ends = decoded.iter().skip(1).copied().chain([end]);
                part(out, 1, first, |out| {
                    let (version, flags) = if shifted { (1, 0xf01) } else { (0, 0x701) };
                    full(out, *b"trun", version, flags, |out| {
                        out.u32(pictures.len() as u32);
                        offsets.push((out.len(), data));
                        out.u32(0);
                        for ((picture, at), end) in pictures.iter().zip(&decoded).zip(ends) {
                            out.u32((end - at) as u32);
                            out.u32(picture.body.len() as u32);
                            out.u32(if picture.key { KEY } else { OTHER });
                            if shifted {
                                out.u32((picture.at - at) as i32 as u32);
                            }
                            data += picture.body.len();
                        }
                    });
                });
            }
            for run in &runs {
                part(out, 2, run.begins, |out| {
                    let flags = if run.units.is_empty() { 0x001 } else { 0x301 };
                    full(out, *b"trun", 0, flags, |out| {
                        match run.units.len() {
                            0 => out.u32(run.length as u32),
                            units => out.u32(units as u32),
                        }
                        offsets.push((out.len(), data));
                        out.u32(0);
                        for (length, size) in &run.units {
                            out.u32(*length);
                            out.u32(*size);
                        }
                        data += run.data.len();
                    });
                });
            }
        });
        let head = out.len();
        for (at, offset) in offsets {
            out[at..at + 4].copy_from_slice(&((head + 8 + offset) as u32).to_be_bytes());
        }
        out.reserve(8 + data);
        boxed(&mut out, *b"mdat", |out| {
            for picture in &pictures {
                out.extend_from_slice(&picture.body);
            }
            for run in &runs {
                out.extend_from_slice(&run.data);
            }
        });
        out
    }
}

impl Track {
    fn take(&mut self, at_us: i64, body: &Bytes) -> Pushed {
        let rate = self.description.rate;
        let at = ticks(at_us, rate);
        let samples = match self.description.codec {
            Codec::Alaw => plain(body.iter().map(|&byte| from_alaw(byte))),
            Codec::Ulaw => plain(body.iter().map(|&byte| from_ulaw(byte))),
            _ => body.to_vec(),
        };
        let frame = 2 * usize::from(self.description.channels);
        let (mut data, mut length) = match self.how {
            Sound::Plain => {
                let whole = samples.len() / frame;
                (&samples[..whole * frame], whole as i64)
            }
            Sound::Aac => (&samples[..], 1024),
        };
        if data.is_empty() {
            return Pushed::LeftOut;
        }
        let near = i64::from(rate) * OFF_MS / 1000;
        let end = self.end.unwrap_or(0).max(0);
        // The first piece counts from where it is, later ones follow the one
        // before unless something is missing.
        let goes_on = self.end.is_some() && (at - end).abs() <= near;
        let mut begins = if goes_on { end } else { at };
        if begins < end {
            // It lies over what is there, or before the first picture.
            let over = end - begins;
            if over >= length || self.how == Sound::Aac {
                return Pushed::LeftOut;
            }
            data = &data[over as usize * frame..];
            length -= over;
            begins = end;
        }
        if !goes_on || self.runs.is_empty() {
            self.runs.push(Run {
                begins,
                units: Vec::new(),
                length: 0,
                data: Vec::new(),
            });
        }
        if let Some(run) = self.runs.last_mut() {
            run.length += length;
            run.data.extend_from_slice(data);
            self.held += data.len();
            if self.how == Sound::Aac {
                run.units.push((length as u32, data.len() as u32));
            }
        }
        self.end = Some(begins + length);
        Pushed::Taken(Vec::new())
    }
}

/// The longest stretch without a picture that one film holds: a sample says how
/// long it stands in 32 bits.
fn longest(start: &Start) -> i64 {
    let micros = i64::try_from(start.longest_gap.as_micros()).unwrap_or(i64::MAX);
    ticks(micros, CLOCK).min(u32::MAX.into())
}

fn plain(samples: impl Iterator<Item = i16>) -> Vec<u8> {
    samples.flat_map(i16::to_le_bytes).collect()
}

fn part(out: &mut Vec<u8>, track: u32, begins: i64, run: impl FnOnce(&mut Vec<u8>)) {
    boxed(out, *b"traf", |out| {
        // Offsets count from the beginning of this piece.
        full(out, *b"tfhd", 0, 0x02_0000, |out| out.u32(track));
        full(out, *b"tfdt", 1, 0, |out| out.u64(begins as u64));
        run(out);
    });
}

fn ticks(micros: i64, clock: u32) -> i64 {
    // To the nearest, so that what came out of ticks goes back into the same.
    let exact = i128::from(micros) * i128::from(clock);
    i64::try_from((exact + 500_000).div_euclid(1_000_000)).unwrap_or(i64::MAX / 2)
}

/// Seconds since 1904, as the boxes count them; 32 bits reach up to 2040.
pub(super) fn since_1904(moment: DateTime<Utc>) -> u32 {
    u32::try_from(moment.timestamp() + 2_082_844_800).unwrap_or(0)
}

/// What the index says about one track.
pub(super) struct Head {
    pub(super) number: u32,
    pub(super) pictures: bool,
    pub(super) scale: u32,
    pub(super) size: (u32, u32),
    /// The sample entry, a whole box.
    pub(super) entry: Vec<u8>,
}

/// The tables of a finished track.
pub(super) struct Tables {
    /// Its length in the film's own time and in the track's.
    pub(super) film: u64,
    pub(super) own: u64,
    /// How much later than the film it begins, in the film's time.
    pub(super) late: u64,
    /// `stts` and everything behind it.
    pub(super) written: Vec<u8>,
}

const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

pub(super) fn film_head(out: &mut Vec<u8>, created: u32, length: u64, next: u32) {
    full(out, *b"mvhd", 0, 0, |out| {
        out.u32(created);
        out.u32(created);
        out.u32(FILM_CLOCK);
        out.u32(short(length));
        out.u32(0x1_0000);
        out.u16(0x100);
        out.zeros(10);
        MATRIX.iter().for_each(|&value| out.u32(value));
        out.zeros(24);
        out.u32(next);
    });
}

/// A length in a field of 32 bits: 49 days in milliseconds.
fn short(length: u64) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

impl Head {
    /// The whole track, with its tables or without any: then the pieces hold
    /// them.
    pub(super) fn write(&self, out: &mut Vec<u8>, created: u32, tables: Option<&Tables>) {
        boxed(out, *b"trak", |out| {
            full(out, *b"tkhd", 0, 3, |out| {
                out.u32(created);
                out.u32(created);
                out.u32(self.number);
                out.u32(0);
                out.u32(short(tables.map_or(0, |tables| tables.late + tables.film)));
                out.zeros(8);
                out.u32(0);
                out.u16(if self.pictures { 0 } else { 0x100 });
                out.u16(0);
                MATRIX.iter().for_each(|&value| out.u32(value));
                out.u32(self.size.0.min(0xffff) << 16);
                out.u32(self.size.1.min(0xffff) << 16);
            });
            if let Some(tables) = tables.filter(|tables| tables.late > 0) {
                boxed(out, *b"edts", |out| {
                    full(out, *b"elst", 0, 0, |out| {
                        out.u32(2);
                        // Nothing for so long, then the track from its start.
                        for (length, from) in [(tables.late, u32::MAX), (tables.film, 0)] {
                            out.u32(short(length));
                            out.u32(from);
                            out.u32(0x1_0000);
                        }
                    });
                });
            }
            boxed(out, *b"mdia", |out| {
                let own = tables.map_or(0, |tables| tables.own);
                let version = u8::from(own > u64::from(u32::MAX));
                full(out, *b"mdhd", version, 0, |out| {
                    if version == 1 {
                        out.u64(created.into());
                        out.u64(created.into());
                        out.u32(self.scale);
                        out.u64(own);
                    } else {
                        out.u32(created);
                        out.u32(created);
                        out.u32(self.scale);
                        out.u32(own as u32);
                    }
                    // "und": the language is not known.
                    out.u16(0x55c4);
                    out.u16(0);
                });
                let (kind, name): (_, &[u8]) = match self.pictures {
                    true => (b"vide", b"Pictures\0"),
                    false => (b"soun", b"Sound\0"),
                };
                full(out, *b"hdlr", 0, 0, |out| {
                    out.u32(0);
                    out.extend_from_slice(kind);
                    out.zeros(12);
                    out.extend_from_slice(name);
                });
                boxed(out, *b"minf", |out| {
                    if self.pictures {
                        full(out, *b"vmhd", 0, 1, |out| out.zeros(8));
                    } else {
                        full(out, *b"smhd", 0, 0, |out| out.zeros(4));
                    }
                    boxed(out, *b"dinf", |out| {
                        full(out, *b"dref", 0, 0, |out| {
                            out.u32(1);
                            full(out, *b"url ", 0, 1, |_| {});
                        });
                    });
                    boxed(out, *b"stbl", |out| {
                        full(out, *b"stsd", 0, 0, |out| {
                            out.u32(1);
                            out.extend_from_slice(&self.entry);
                        });
                        match tables {
                            Some(tables) => out.extend_from_slice(&tables.written),
                            None => {
                                full(out, *b"stts", 0, 0, |out| out.u32(0));
                                full(out, *b"stsc", 0, 0, |out| out.u32(0));
                                full(out, *b"stsz", 0, 0, |out| out.zeros(8));
                                full(out, *b"stco", 0, 0, |out| out.u32(0));
                            }
                        }
                    });
                });
            });
        });
    }
}
