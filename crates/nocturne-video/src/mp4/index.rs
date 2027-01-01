//! Where everything in a film file lies: read from the one index of a
//! finished file or gathered from the pieces of a growing one, and written as
//! the one index that finishes it.

use std::io::{Read, Seek};

use super::Error;
use super::boxes::{Found, Put, Take, boxed, full};
use super::entry::{self, Entry};
use super::pieces::{FILM_CLOCK, Head, Tables, film_head};

/// Pictures and units of sound in all tracks together: a day and a night at 50
/// pictures and 50 units of sound a second. Plain samples are not counted one
/// by one.
pub(super) const MAX_SAMPLES: usize = 10_000_000;
/// The index of such a film, and the head of one piece.
const MAX_INDEX: u64 = 256 * 1024 * 1024;
const MAX_PIECE_HEAD: u64 = 16 * 1024 * 1024;
/// Tracks that are looked at. Ours have two.
const MAX_TRACKS: usize = 16;

/// A picture or a unit of sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sample {
    pub(super) length: u32,
    pub(super) size: u32,
    /// Shown so much later than it is decoded.
    pub(super) shift: i32,
    pub(super) key: bool,
}

/// Samples that lie one behind the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Chunk {
    pub(super) offset: u64,
    /// When its first sample is decoded.
    pub(super) at: i64,
    /// Its samples: the first one's place in [`Track::samples`], and how many.
    pub(super) first: usize,
    pub(super) count: u32,
}

#[derive(Default)]
pub(super) struct Track {
    pub(super) number: u32,
    pub(super) pictures: bool,
    pub(super) scale: u32,
    pub(super) size: (u32, u32),
    /// What `stsd` holds.
    pub(super) entries: Vec<u8>,
    /// Plain sound: the length and size of every sample. `samples` is empty
    /// then.
    pub(super) alike: Option<(u32, u32)>,
    pub(super) samples: Vec<Sample>,
    pub(super) chunks: Vec<Chunk>,
    /// Moves the track: begins so much later in the film, and this much into
    /// itself (its edit list).
    pub(super) late: i64,
    /// What pieces say once for all their samples.
    usual: (u32, u32, u32),
}

#[derive(Default)]
pub(super) struct Index {
    pub(super) created: u32,
    pub(super) tracks: Vec<Track>,
    /// Where the last piece that is whole ends, and whether the file goes on
    /// behind it with something that is not the next piece.
    pub(super) pieces: Vec<(u64, u64)>,
}

/// The sign that is set on a picture that is none to begin with.
const LEANS: u32 = 0x1_0000;

impl Index {
    /// The index of any film file: its own, and its pieces if it has any.
    pub(super) fn read<F: Read + Seek>(file: &mut F, length: u64) -> Result<Self, Error> {
        let mut index = Self::default();
        let mut at = 0;
        // A box can have eight bytes: nobody waits for a billion of them.
        for _ in 0..MAX_SAMPLES {
            let Some(found) = Found::at(file, at, length)? else {
                break;
            };
            at = found.end;
            match &found.kind {
                b"moov" if index.tracks.is_empty() => {
                    let content = found.read(file, MAX_INDEX)?.ok_or(Error::Empty)?;
                    index.head(Take(&content)).ok_or(Error::Empty)?;
                }
                b"moof" => {
                    // A piece is a head and the data behind it.
                    let data = Found::at(file, at, length)?.filter(|data| data.kind == *b"mdat");
                    let content = found.read(file, MAX_PIECE_HEAD)?;
                    let (Some(data), Some(content)) = (data, content) else {
                        break;
                    };
                    let before: Vec<_> = index
                        .tracks
                        .iter()
                        .map(|track| (track.chunks.len(), track.samples.len()))
                        .collect();
                    let read = index.piece(Take(&content), &found, data.end);
                    if read.is_none() {
                        for (track, (chunks, samples)) in index.tracks.iter_mut().zip(before) {
                            track.chunks.truncate(chunks);
                            track.samples.truncate(samples);
                        }
                        break;
                    }
                    index.pieces.push((found.start, data.end));
                    at = data.end;
                }
                _ => {}
            }
        }
        if index.tracks.is_empty() {
            return Err(Error::Empty);
        }
        Ok(index)
    }

    fn samples(&self) -> usize {
        let tracks = self.tracks.iter();
        // Plain sound is counted in chunks, which cost as much.
        tracks
            .map(|track| match track.alike {
                Some(_) => track.chunks.len(),
                None => track.samples.len(),
            })
            .sum()
    }

    fn head(&mut self, film: Take<'_>) -> Option<()> {
        let mut head = film.find(*b"mvhd")?;
        let (version, _) = head.head()?;
        self.created = u32::try_from(head.wide(version)?).unwrap_or(0);
        head.wide(version)?;
        let film_scale = head.u32()?.max(1);
        for (kind, content) in film.boxes() {
            // A track nobody here understands costs nobody the others.
            if kind == *b"trak"
                && self.tracks.len() < MAX_TRACKS
                && let Some(track) = Track::read(content, film_scale, MAX_SAMPLES - self.samples())
            {
                self.tracks.push(track);
            }
        }
        for (kind, mut usual) in film.find(*b"mvex").into_iter().flat_map(Take::boxes) {
            if kind != *b"trex" {
                continue;
            }
            usual.head()?;
            let (number, _) = (usual.u32()?, usual.u32()?);
            let values = (usual.u32()?, usual.u32()?, usual.u32()?);
            if let Some(track) = self.tracks.iter_mut().find(|track| track.number == number) {
                track.usual = values;
                let plain = !track.pictures && values.0 > 0 && values.1 > 0;
                if plain && track.samples.is_empty() && track.chunks.is_empty() {
                    track.alike = Some((values.0, values.1));
                }
            }
        }
        Some(())
    }

    fn piece(&mut self, content: Take<'_>, head: &Found, end: u64) -> Option<()> {
        for (kind, part) in content.boxes() {
            if kind != *b"traf" {
                continue;
            }
            let mut said = part.find(*b"tfhd")?;
            let (_, flags) = said.head()?;
            let number = said.u32()?;
            let room = MAX_SAMPLES.checked_sub(self.samples())?;
            let Some(track) = self.tracks.iter_mut().find(|track| track.number == number) else {
                continue;
            };
            let base = if flags & 1 != 0 {
                said.u64()?
            } else {
                head.start
            };
            if flags & 2 != 0 {
                said.u32()?;
            }
            let mut usual = track.usual;
            for (flag, value) in [
                (8, &mut usual.0),
                (0x10, &mut usual.1),
                (0x20, &mut usual.2),
            ] {
                if flags & flag != 0 {
                    *value = said.u32()?;
                }
            }
            let mut at = match part.find(*b"tfdt") {
                Some(mut time) => {
                    let (version, _) = time.head()?;
                    i64::try_from(time.wide(version)?).ok()?
                }
                None => track.end(),
            };
            let mut offset = base;
            let before = track.samples.len();
            for (kind, run) in part.boxes() {
                if kind == *b"trun" {
                    if track.chunks.len() >= MAX_SAMPLES {
                        return None;
                    }
                    // Sixteen bytes can claim ten million samples, and the next
                    // sixteen as many again.
                    let room = room.saturating_sub(track.samples.len() - before);
                    (at, offset) = track.run(run, usual, at, offset, base, end, room)?;
                }
            }
        }
        Some(())
    }

    /// The first track of pictures and the first of sound that can be read.
    /// They are the film; without pictures there is none.
    pub(super) fn readable(&self) -> Result<Vec<(usize, Entry)>, Error> {
        let (mut film, mut why): (Vec<(usize, Entry)>, _) = (Vec::new(), None);
        for (number, track) in self.tracks.iter().enumerate() {
            let same = |&(other, _): &(usize, Entry)| self.tracks[other].pictures == track.pictures;
            if track.chunks.is_empty() || film.iter().any(same) {
                continue;
            }
            match entry::read(Take(&track.entries), track.scale) {
                Ok(entry) => film.push((number, entry)),
                Err(name) if track.pictures => why = why.or(Some(name)),
                Err(_) => {}
            }
        }
        if film.iter().any(|&(number, _)| self.tracks[number].pictures) {
            return Ok(film);
        }
        Err(why.map_or(Error::Empty, |name| {
            Error::NotRead(format!(
                "the pictures in this film are coded as {name}, which nothing here reads"
            ))
        }))
    }

    /// Forgets the last piece.
    pub(super) fn drop_last(&mut self) {
        let Some((start, _)) = self.pieces.pop() else {
            return;
        };
        for track in &mut self.tracks {
            while track
                .chunks
                .last()
                .is_some_and(|chunk| chunk.offset > start)
            {
                track.chunks.pop();
            }
            if track.alike.is_none() {
                let end = track
                    .chunks
                    .last()
                    .map_or(0, |c| c.first + c.count as usize);
                track.samples.truncate(end);
            }
        }
    }

    /// How long the film is, in seconds of its tracks.
    pub(super) fn micros(&self) -> i64 {
        let tracks = self.tracks.iter();
        tracks
            .map(|track| track.micros(track.end()))
            .max()
            .unwrap_or(0)
    }

    /// The one index of the whole film.
    pub(super) fn write(&self) -> Vec<u8> {
        let tracks: Vec<(&Track, Tables)> = self
            .tracks
            .iter()
            .filter(|track| !track.chunks.is_empty())
            .map(|track| (track, track.tables()))
            .collect();
        let length = tracks
            .iter()
            .map(|(_, t)| t.late + t.film)
            .max()
            .unwrap_or(0);
        let next = tracks.iter().map(|(t, _)| t.number).max().unwrap_or(0) + 1;
        let mut out = Vec::new();
        boxed(&mut out, *b"moov", |out| {
            film_head(out, self.created, length, next);
            for (track, tables) in &tracks {
                let mut entries = Take(&track.entries);
                entries.bytes(8);
                let head = Head {
                    number: track.number,
                    pictures: track.pictures,
                    scale: track.scale,
                    size: track.size,
                    entry: entries.0.to_vec(),
                };
                head.write(out, self.created, Some(tables));
            }
        });
        out
    }
}

impl Track {
    fn read(track: Take<'_>, film_scale: u32, room: usize) -> Option<Self> {
        let mut head = track.find(*b"tkhd")?;
        let (version, _) = head.head()?;
        head.wide(version)?;
        head.wide(version)?;
        let number = head.u32()?;
        head.u32()?;
        head.wide(version)?;
        head.bytes(8 + 8 + 36)?;
        let size = (head.u32()? >> 16, head.u32()? >> 16);
        let media = track.find(*b"mdia")?;
        let mut kind = media.find(*b"hdlr")?;
        kind.bytes(8)?;
        let pictures = match kind.bytes(4)? {
            b"vide" => true,
            b"soun" => false,
            _ => return None,
        };
        let mut own = media.find(*b"mdhd")?;
        let (version, _) = own.head()?;
        own.wide(version)?;
        own.wide(version)?;
        let scale = own.u32().filter(|&scale| scale > 0)?;
        let tables = media.find(*b"minf")?.find(*b"stbl")?;
        let mut read = Self {
            number,
            pictures,
            scale,
            size,
            entries: tables.find(*b"stsd")?.0.to_vec(),
            late: late(track, film_scale, scale).unwrap_or(0),
            ..Self::default()
        };
        read.tables_of(tables, room)?;
        Some(read)
    }

    /// The tables of a finished track (8.6 and 8.7).
    fn tables_of(&mut self, tables: Take<'_>, room: usize) -> Option<()> {
        let table = |kind| {
            let mut table: Take<'_> = tables.find(kind)?;
            table.head()?;
            Some(table)
        };
        let mut sizes = table(*b"stsz")?;
        let (all_alike, count) = (sizes.u32()?, sizes.u32()?);
        if count == 0 {
            return Some(());
        }
        let mut lengths = table(*b"stts")?;
        let runs = lengths.u32()?;
        let one_length = (runs == 1).then(|| Take(&lengths.0[4.min(lengths.0.len())..]).u32());
        if let (false, true, Some(Some(length))) = (self.pictures, all_alike > 0, one_length) {
            self.alike = Some((length, all_alike));
        } else {
            let count = count as usize;
            if count > room || all_alike == 0 && sizes.0.len() < 4 * count {
                return None;
            }
            self.samples = vec![Sample::default(); count];
            for sample in &mut self.samples {
                sample.size = if all_alike > 0 {
                    all_alike
                } else {
                    sizes.u32()?
                };
            }
            let mut samples = self.samples.iter_mut();
            for _ in 0..runs {
                let (run, length) = (lengths.u32()?, lengths.u32()?);
                for sample in samples.by_ref().take(run as usize) {
                    sample.length = length;
                }
            }
            if let Some(mut shifts) = table(*b"ctts") {
                let mut samples = self.samples.iter_mut();
                for _ in 0..shifts.u32()? {
                    let (run, shift) = (shifts.u32()?, shifts.u32()? as i32);
                    for sample in samples.by_ref().take(run as usize) {
                        sample.shift = shift;
                    }
                }
            }
            match table(*b"stss") {
                Some(mut keys) => {
                    for _ in 0..keys.u32()? {
                        let number = keys.u32()? as usize;
                        if let Some(sample) = self.samples.get_mut(number.wrapping_sub(1)) {
                            sample.key = true;
                        }
                    }
                }
                None => self.samples.iter_mut().for_each(|sample| sample.key = true),
            }
        }
        let (mut offsets, wide) = match table(*b"co64") {
            Some(offsets) => (offsets, 1),
            None => (table(*b"stco")?, 0),
        };
        let mut groups = table(*b"stsc")?;
        let chunks = offsets.u32()?;
        groups.u32()?;
        // Each line of this table holds from its chunk up to the next line's.
        let (mut per_chunk, mut next) = (0, groups.u32().zip(groups.u32()));
        let (mut first, mut at) = (0_usize, 0_i64);
        for number in 1..=chunks {
            let offset = offsets.wide(wide)?;
            if let Some((_, count)) = next.filter(|(from, _)| *from <= number) {
                per_chunk = count;
                groups.u32()?;
                next = groups.u32().zip(groups.u32());
            }
            let left = count.saturating_sub(u32::try_from(first).unwrap_or(u32::MAX));
            let count = per_chunk.min(left);
            if count == 0 {
                break;
            }
            if self.chunks.len() >= room {
                return None;
            }
            self.chunks.push(Chunk {
                offset,
                at,
                first,
                count,
            });
            at = at.saturating_add(self.length(first, count));
            first += count as usize;
        }
        Some(())
    }

    /// How long so many samples last.
    fn length(&self, first: usize, count: u32) -> i64 {
        match self.alike {
            Some((length, _)) => i64::from(length).saturating_mul(count.into()),
            None => self.samples[first..][..count as usize]
                .iter()
                .map(|sample| i64::from(sample.length))
                .sum(),
        }
    }

    /// One run of a piece (`trun`, 8.8.8). Gives back where the next one
    /// begins.
    #[allow(
        clippy::too_many_arguments,
        reason = "all of it stands around the run in the file"
    )]
    fn run(
        &mut self,
        mut run: Take<'_>,
        usual: (u32, u32, u32),
        at: i64,
        mut offset: u64,
        base: u64,
        end: u64,
        room: usize,
    ) -> Option<(i64, u64)> {
        let (_, flags) = run.head()?;
        let count = run.u32()?;
        if flags & 1 != 0 {
            offset = base.checked_add_signed(i64::from(run.u32()? as i32))?;
        }
        let first_flags = (flags & 4 != 0).then(|| run.u32());
        let each = flags & 0xf00;
        let first = self.samples.len();
        let alike = self.alike == Some((usual.0, usual.1)) && each == 0;
        let size = if alike {
            u64::from(usual.1) * u64::from(count)
        } else {
            // Samples that were counted together cannot be told apart
            // afterwards. No program begins with one way and goes on with the
            // other.
            if self.alike.is_some() && !self.chunks.is_empty() {
                return None;
            }
            self.alike = None;
            let fields = (each.count_ones() * 4) as usize;
            if count as usize > room || run.0.len() < count as usize * fields {
                return None;
            }
            let mut size = 0;
            for number in 0..count {
                let mut field = |flag, usual| match each & flag {
                    0 => Some(usual),
                    _ => run.u32(),
                };
                let mut sample = Sample {
                    length: field(0x100, usual.0)?,
                    size: field(0x200, usual.1)?,
                    ..Sample::default()
                };
                let mut said = field(0x400, usual.2)?;
                if let (0, Some(first)) = (number, first_flags) {
                    said = first?;
                }
                sample.key = said & LEANS == 0;
                sample.shift = field(0x800, 0)? as i32;
                size += u64::from(sample.size);
                self.samples.push(sample);
            }
            size
        };
        // The data of a piece lies in it, or it is none of ours.
        let behind = offset.checked_add(size).filter(|&behind| behind <= end)?;
        if count > 0 {
            self.chunks.push(Chunk {
                offset,
                at,
                first,
                count,
            });
        }
        let at = at.checked_add(self.length(first, count))?;
        Some((at, behind))
    }

    /// Where the last chunk ends, in the track's time.
    pub(super) fn end(&self) -> i64 {
        self.chunks.last().map_or(0, |chunk| {
            chunk
                .at
                .saturating_add(self.length(chunk.first, chunk.count))
        })
    }

    /// A moment of the track in the film's time.
    pub(super) fn micros(&self, at: i64) -> i64 {
        crate::media::micros(at.saturating_add(self.late), self.scale)
    }

    fn tables(&self) -> Tables {
        let begins = self.chunks.first().map_or(0, |chunk| chunk.at);
        // What a player is told of time is how long each sample stands. So
        // the last one before a hole stands until the other side of it.
        let mut lengths = Runs::default();
        let mut shifts = Runs::default();
        for (number, chunk) in self.chunks.iter().enumerate() {
            let next = self.chunks.get(number + 1).map(|next| next.at);
            let hole = next.map_or(0, |next| {
                let length = self.length(chunk.first, chunk.count);
                let hole = (next - chunk.at).saturating_sub(length).max(0);
                u32::try_from(hole).unwrap_or(u32::MAX)
            });
            match self.alike {
                Some((length, _)) => {
                    lengths.add(chunk.count - 1, length);
                    lengths.add(1, length.saturating_add(hole));
                }
                None => {
                    let samples = &self.samples[chunk.first..][..chunk.count as usize];
                    for (place, sample) in samples.iter().enumerate() {
                        let hole = if place + 1 == samples.len() { hole } else { 0 };
                        lengths.add(1, sample.length.saturating_add(hole));
                        shifts.add(1, sample.shift as u32);
                    }
                }
            }
        }
        let own = (self.end() - begins).max(0) as u64;
        let film = |ticks: u64| {
            let film = u128::from(ticks) * u128::from(FILM_CLOCK) / u128::from(self.scale);
            // Two of them are added up.
            u64::try_from(film).unwrap_or(u64::MAX).min(u64::MAX / 4)
        };
        let mut written = Vec::new();
        let out = &mut written;
        full(out, *b"stts", 0, 0, |out| lengths.write(out));
        if self.samples.iter().any(|sample| sample.shift != 0) {
            full(out, *b"ctts", 1, 0, |out| shifts.write(out));
        }
        // Without this table every sample is one to begin with.
        if self.samples.iter().any(|sample| !sample.key) {
            full(out, *b"stss", 0, 0, |out| {
                let keys = self
                    .samples
                    .iter()
                    .zip(1_u32..)
                    .filter(|(sample, _)| sample.key);
                out.u32(keys.clone().count() as u32);
                keys.for_each(|(_, number)| out.u32(number));
            });
        }
        full(out, *b"stsc", 0, 0, |out| {
            let mut lines = Vec::new();
            for (chunk, number) in self.chunks.iter().zip(1_u32..) {
                if lines.last().is_none_or(|&(_, count)| count != chunk.count) {
                    lines.push((number, chunk.count));
                }
            }
            out.u32(lines.len() as u32);
            for (from, count) in lines {
                out.u32(from);
                out.u32(count);
                out.u32(1);
            }
        });
        full(out, *b"stsz", 0, 0, |out| match self.alike {
            Some((_, size)) => {
                out.u32(size);
                let counts = self.chunks.iter().map(|chunk| chunk.count);
                out.u32(counts.fold(0, u32::saturating_add));
            }
            None => {
                out.u32(0);
                out.u32(self.samples.len() as u32);
                self.samples.iter().for_each(|sample| out.u32(sample.size));
            }
        });
        full(out, *b"co64", 0, 0, |out| {
            out.u32(self.chunks.len() as u32);
            self.chunks.iter().for_each(|chunk| out.u64(chunk.offset));
        });
        Tables {
            film: film(own),
            own,
            late: film(begins.max(0) as u64),
            written,
        }
    }
}

/// Equal values one after the other, as the tables hold them.
#[derive(Default)]
struct Runs(Vec<(u32, u32)>);

impl Runs {
    fn add(&mut self, count: u32, value: u32) {
        match self.0.last_mut() {
            _ if count == 0 => {}
            Some(last) if last.1 == value && last.0.checked_add(count).is_some() => {
                last.0 += count;
            }
            _ => self.0.push((count, value)),
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.u32(self.0.len() as u32);
        for &(count, value) in &self.0 {
            out.u32(count);
            out.u32(value);
        }
    }
}

/// How much later than the film a track begins (`elst`, 8.6.6): what stands
/// empty before it, less what is cut off its own beginning. Anything cleverer
/// in such a list belongs to films that were cut.
fn late(track: Take<'_>, film_scale: u32, scale: u32) -> Option<i64> {
    let mut list = track.find(*b"edts")?.find(*b"elst")?;
    let (version, _) = list.head()?;
    let mut late = 0;
    for _ in 0..list.u32()?.min(2) {
        let length = list.wide(version)?;
        let from = match version {
            0 => i64::from(list.u32()? as i32),
            _ => list.u64()? as i64,
        };
        list.u32()?;
        if from >= 0 {
            return Some(late - from);
        }
        late = i64::try_from(length.checked_mul(scale.into())? / u64::from(film_scale)).ok()?;
    }
    Some(late)
}
