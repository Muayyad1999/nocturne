//! A film file read back, picture by picture.

use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::sync::Arc;

use bytes::Bytes;
use chrono::{DateTime, TimeDelta, Utc};

use super::Error;
use super::boxes::Take;
use super::entry::Entry;
use super::index::{Index, Track};
use crate::media::{Codec, Description, Kind, MAX_UNIT, Unit};

/// A film file from elsewhere may be this large. It is never read whole; the
/// limit is for what a person waits for by mistake.
pub(crate) const MAX_FILE: u64 = 8 * 1024 * 1024 * 1024;

/// Plain samples given out as one piece of sound: a tenth of a second at 48
/// kHz, more at the rates of cameras.
const PLAIN: u32 = 4096;

/// Reads a film, ours or another's, finished or in pieces. Its units come as
/// those of a stream do, in the order of the film, and each knows when it is
/// shown.
pub struct Film<F> {
    file: F,
    created: Option<DateTime<Utc>>,
    length_us: i64,
    /// The pictures first.
    parts: Vec<Part>,
    /// The size of the file, and how many bytes were read since the last unit
    /// that could be given out.
    size: u64,
    passed: u64,
}

struct Part {
    track: Track,
    entry: Entry,
    /// The next sample: its chunk, its number in there, its place in the file
    /// and in time.
    chunk: usize,
    within: u32,
    offset: u64,
    at: i64,
    /// The next unit says how it is coded.
    anew: bool,
    /// A JPEG before the next one could not be read.
    spoilt: bool,
    description: Option<Arc<Description>>,
}

impl<F: Read + Seek> Film<F> {
    /// Opens a film. Of a file longer than eight gigabytes nothing is read.
    pub fn open(mut file: F) -> Result<Self, Error> {
        let length = file.seek(SeekFrom::End(0))?;
        if length > MAX_FILE {
            return Err(Error::NotRead(
                "the file is larger than the eight gigabytes that are read here".to_owned(),
            ));
        }
        let mut index = Index::read(&mut file, length)?;
        let length_us = index.micros();
        let mut parts = Vec::new();
        for (number, entry) in index.readable()? {
            parts.push(Part::new(std::mem::take(&mut index.tracks[number]), entry));
        }
        parts.sort_by_key(|part| !part.track.pictures);
        let created = (index.created != 0)
            .then(|| DateTime::from_timestamp(i64::from(index.created) - 2_082_844_800, 0))
            .flatten();
        Ok(Self {
            file,
            created,
            length_us,
            parts,
            size: length,
            passed: 0,
        })
    }

    /// When the film says it began. Another program's word for it: some write
    /// when the file was made.
    pub fn created(&self) -> Option<DateTime<Utc>> {
        self.created
    }

    /// How long it is.
    pub fn length(&self) -> TimeDelta {
        TimeDelta::microseconds(self.length_us)
    }

    /// Goes to the last whole picture at or before a moment of the film, in
    /// the numbers of [`Unit::stream_us`], or to the first one.
    pub fn go_to(&mut self, moment_us: i64) {
        let mut from = moment_us;
        // The pictures say where it goes on, and the sound follows.
        self.passed = 0;
        for part in &mut self.parts {
            from = part.go_to(from);
        }
    }

    /// The next picture or piece of sound, `None` at the end of the film.
    pub fn next_unit(&mut self) -> Result<Option<Unit>, Error> {
        loop {
            let due = |part: &Part| part.due().map(|at| part.track.micros(at));
            let parts = self.parts.iter().enumerate();
            let next = parts
                .filter_map(|(number, part)| Some((due(part)?, number)))
                .min();
            let Some((_, number)) = next else {
                return Ok(None);
            };
            let (unit, read) = self.parts[number].read(&mut self.file)?;
            if let Some(mut unit) = unit {
                self.passed = 0;
                unit.track = number as u8;
                unit.filmed = self
                    .created
                    .and_then(|at| at.checked_add_signed(TimeDelta::microseconds(unit.stream_us)));
                return Ok(Some(unit));
            }
            // An index can name the same bytes ten million times. Each of them
            // read once without a picture is enough.
            self.passed += read;
            if self.passed > self.size {
                return Err(Error::NotRead(
                    "the film is too badly damaged to be read".to_owned(),
                ));
            }
        }
    }
}

impl Part {
    fn new(track: Track, mut entry: Entry) -> Self {
        if let Entry::Units(pictures, _) = &mut entry
            && track.samples.iter().any(|sample| sample.shift != 0)
        {
            pictures.out_of_order();
        }
        let mut part = Self {
            track,
            entry,
            chunk: 0,
            within: 0,
            offset: 0,
            at: 0,
            anew: true,
            spoilt: false,
            description: None,
        };
        part.at_chunk(0);
        part
    }

    fn at_chunk(&mut self, number: usize) {
        self.chunk = number;
        self.within = 0;
        if let Some(chunk) = self.track.chunks.get(number) {
            (self.offset, self.at) = (chunk.offset, chunk.at);
        }
    }

    /// When the next sample is decoded.
    fn due(&self) -> Option<i64> {
        self.track.chunks.get(self.chunk).map(|_| self.at)
    }

    /// Passes over so many samples of the present chunk.
    fn step(&mut self, count: u32, length: i64, size: u64) {
        self.within += count;
        self.at = self.at.saturating_add(length);
        self.offset = self.offset.saturating_add(size);
        let chunk = self.track.chunks.get(self.chunk);
        if chunk.is_none_or(|chunk| self.within >= chunk.count) {
            self.at_chunk(self.chunk + 1);
        }
    }

    /// Gives back where it begins, in the time of the film.
    fn go_to(&mut self, moment_us: i64) -> i64 {
        self.anew = true;
        self.spoilt = false;
        if let Entry::Units(pictures, _) = &mut self.entry {
            pictures.anew();
        }
        let chunks = &self.track.chunks;
        let before = |at: i64| self.track.micros(at) <= moment_us;
        let mut number = chunks
            .partition_point(|chunk| before(chunk.at))
            .saturating_sub(1);
        if self.track.alike.is_some() {
            self.at_chunk(number);
            // Inside a chunk plain samples are found by counting.
            while self
                .due()
                .is_some_and(|at| self.track.micros(at) < moment_us)
            {
                let chunk = self.chunk;
                let Some((count, length, size)) = self.plain() else {
                    break;
                };
                if self.track.micros(self.at.saturating_add(length)) > moment_us {
                    break;
                }
                self.step(count, length, size);
                if self.chunk != chunk {
                    break;
                }
            }
            return moment_us;
        }
        loop {
            self.at_chunk(number);
            let mut found = None;
            while self.chunk == number
                && let Some(chunk) = self.track.chunks.get(number)
            {
                let sample = self.track.samples[chunk.first + self.within as usize];
                let at = self
                    .track
                    .micros(self.at.saturating_add(sample.shift.into()));
                let first = number == 0 && found.is_none();
                if sample.key && (at <= moment_us || first) {
                    found = Some((self.within, self.offset, self.at, at));
                }
                self.step(1, sample.length.into(), sample.size.into());
            }
            if let Some((within, offset, at, shown)) = found {
                (self.chunk, self.within) = (number, within);
                (self.offset, self.at) = (offset, at);
                return shown;
            }
            if number == 0 {
                self.at_chunk(0);
                return moment_us;
            }
            number -= 1;
        }
    }

    /// The next piece of plain samples: how many, how long, how large.
    fn plain(&self) -> Option<(u32, i64, u64)> {
        let (length, size) = self.track.alike?;
        let chunk = self.track.chunks.get(self.chunk)?;
        // Units of AAC can all have one size too, as silence has; but each is
        // one, and does not go together with the next.
        let most = match &self.entry {
            Entry::Whole(sound) if sound.codec == Codec::Aac => 1,
            _ => PLAIN,
        };
        let count = (chunk.count - self.within).min(most);
        let all = u64::from(size) * u64::from(count);
        Some((count, i64::from(length) * i64::from(count), all))
    }

    /// Reads the next sample, and says how many bytes that took. `None` where
    /// it is none that can be given out.
    fn read<F: Read + Seek>(&mut self, file: &mut F) -> Result<(Option<Unit>, u64), Error> {
        let ((at, offset), size) = if let Some((count, length, size)) = self.plain() {
            let at = (self.at, self.offset);
            self.step(count, length, size);
            (at, size)
        } else {
            let Some(chunk) = self.track.chunks.get(self.chunk) else {
                return Ok((None, 0));
            };
            let sample = self.track.samples[chunk.first + self.within as usize];
            let at = (self.at.saturating_add(sample.shift.into()), self.offset);
            self.step(1, sample.length.into(), sample.size.into());
            (at, sample.size.into())
        };
        if size == 0 || size > MAX_UNIT as u64 {
            if let Entry::Units(pictures, _) = &mut self.entry {
                pictures.lost(0);
            }
            return Ok((None, 0));
        }
        let bytes = size;
        let mut body = vec![0; size as usize];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut body).map_err(|why| match why.kind() {
            // The index stands before the film, and the end of that is gone.
            ErrorKind::UnexpectedEof => {
                Error::NotRead("the file breaks off here, before the end of the film".to_owned())
            }
            _ => Error::Io(why),
        })?;
        let body = Bytes::from(body);
        let unit = |kind, body| Unit {
            track: 0,
            kind,
            stream_us: self.track.micros(at),
            filmed: None,
            gap_before: None,
            behind: None,
            description: None,
            body,
        };
        let mut gap = false;
        let (mut unit, description) = match &mut self.entry {
            Entry::Units(pictures, length) => {
                let mut rest = Take(&body);
                while let Some(head) = rest.bytes(*length) {
                    let length = head.iter().fold(0, |all, &b| all << 8 | usize::from(b));
                    // A unit that is longer than its picture is none.
                    let Some(run) = rest.bytes(length) else {
                        pictures.lost(0);
                        break;
                    };
                    pictures.unit(run);
                }
                let picture = pictures
                    .end()
                    .map_err(|why| Error::NotRead(why.to_string()))?;
                let Some(picture) = picture else {
                    return Ok((None, bytes));
                };
                let kind = if picture.key {
                    Kind::Key
                } else {
                    Kind::Picture
                };
                let mut unit = unit(kind, picture.body);
                unit.gap_before = picture.gap_before;
                (
                    unit,
                    picture.description.map(|new| Description::clone(&new)),
                )
            }
            Entry::Jpeg => {
                // The size the track claims is no word about what a decoder
                // would be given.
                let Some(measured) = crate::jpeg::size(&body) else {
                    self.spoilt = self.description.is_some();
                    return Ok((None, bytes));
                };
                gap = std::mem::take(&mut self.spoilt);
                let old = self.description.as_ref();
                let same = old.is_some_and(|old| (old.width, old.height) == measured);
                let description = crate::jpeg::describe(measured);
                if description.too_large() {
                    let why = crate::Error::TooLarge {
                        width: measured.0,
                        height: measured.1,
                    };
                    return Err(Error::NotRead(why.to_string()));
                }
                (unit(Kind::Key, body), (!same).then_some(description))
            }
            Entry::Plain(description, high_first) => {
                let body = if *high_first {
                    body.chunks_exact(2)
                        .flat_map(|pair| [pair[1], pair[0]])
                        .collect()
                } else {
                    body
                };
                let new = self.description.is_none().then(|| description.clone());
                (unit(Kind::Sound, body), new)
            }
            Entry::Whole(description) => {
                let new = self.description.is_none().then(|| description.clone());
                (unit(Kind::Sound, body), new)
            }
        };
        if gap {
            unit.gap_before = Some(0);
        }
        if let Some(mut new) = description {
            new.epoch = self.description.as_ref().map_or(1, |old| old.epoch + 1);
            self.description = Some(Arc::new(new));
            self.anew = true;
        }
        if std::mem::take(&mut self.anew) {
            unit.description = self.description.clone();
        }
        Ok((Some(unit), bytes))
    }
}
