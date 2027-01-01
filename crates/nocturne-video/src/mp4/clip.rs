//! A clip on a disk.

use std::fs::File;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::time::Duration;

use super::Error;
use super::boxes::Found;
use super::index::Index;
use super::pieces::{Pieces, Pushed, Start};
use crate::media::{Description, Unit};

/// What is written is brought to the disk itself this often: more a power cut
/// does not cost.
const SYNC_US: i64 = 5_000_000;

/// Something a film is written to and read from again.
pub trait Storage: Read + Write + Seek {
    /// Returns when everything written so far would survive a power cut.
    fn sync(&mut self) -> io::Result<()>;
    /// Ends the file here.
    fn cut(&mut self, length: u64) -> io::Result<()>;
}

impl Storage for File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_data()
    }

    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.set_len(length)
    }
}

impl Storage for Cursor<Vec<u8>> {
    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.get_mut().truncate(length as usize);
        Ok(())
    }
}

/// A clip that is being written. Every call writes and waits for the disk, so
/// it belongs on a thread that may wait.
pub struct Clip<F> {
    file: F,
    pieces: Pieces,
    written: u64,
    synced_us: i64,
}

/// What a finished clip holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Made {
    /// Pictures in it.
    pub pictures: u64,
    /// How long it plays.
    pub length: Duration,
    /// Its size.
    pub bytes: u64,
    /// Bytes at its end that were no whole piece and were cut off.
    pub lost: u64,
}

impl<F: Storage> Clip<F> {
    /// Begins a clip in an empty file that can be read and written.
    pub fn begin(
        mut file: F,
        start: Start,
        pictures: &Description,
        sound: Option<&Description>,
    ) -> Result<Self, Error> {
        let pieces = Pieces::new(start, pictures, sound)?;
        let head = pieces.head();
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&head)?;
        file.sync()?;
        Ok(Self {
            file,
            pieces,
            written: head.len() as u64,
            synced_us: 0,
        })
    }

    /// Takes the next unit. `false`: it does not fit into this clip any more;
    /// finish it and begin another with the same unit.
    pub fn push(&mut self, unit: &Unit) -> Result<bool, Error> {
        match self.pieces.push(unit) {
            Pushed::Taken(piece) => self.write(&piece, unit.stream_us)?,
            Pushed::LeftOut => {}
            Pushed::Another => return Ok(false),
        }
        Ok(true)
    }

    /// Bytes written so far.
    pub fn bytes(&self) -> u64 {
        self.written
    }

    fn write(&mut self, piece: &[u8], now_us: i64) -> Result<(), Error> {
        if piece.is_empty() {
            return Ok(());
        }
        self.file.write_all(piece)?;
        self.written += piece.len() as u64;
        // By the stream's clock, which needs none of ours: a film that is
        // fetched faster is also written faster, and brought home less often
        // than it could be.
        if (now_us - self.synced_us).abs() >= SYNC_US {
            self.synced_us = now_us;
            self.file.sync()?;
        }
        Ok(())
    }

    /// Writes what waits and the index. [`Error::Empty`] when no picture ever
    /// came: then the file holds nothing and can go.
    pub fn finish(mut self) -> Result<(F, Made), Error> {
        let rest = self.pieces.rest();
        self.file.write_all(&rest)?;
        self.file.sync()?;
        let made = finish(&mut self.file)?;
        Ok((self.file, made))
    }
}

/// Makes a plain MP4 of a clip in pieces: one whose writer is done, or one
/// that was cut off. What is no whole piece at the end goes. Called on a
/// finished clip it changes nothing. At every moment in between the file is a
/// good film.
pub fn finish<F: Storage>(file: &mut F) -> Result<Made, Error> {
    let length = file.seek(SeekFrom::End(0))?;
    let first = Found::at(file, 0, length)?.filter(|found| found.kind == *b"ftyp");
    let mark = first.map(|first| first.end).ok_or(Error::Empty)?;
    let free = Found::at(file, mark, length)?.ok_or(Error::Empty)?;
    let mut index = Index::read(file, length)?;
    if free.kind != *b"free" || free.end - free.start != 16 {
        // A finished one has its data there, and its index behind that.
        index.readable()?;
        return Ok(made(&index, length, 0));
    }
    while let Some(&(start, _)) = index.pieces.last() {
        if reads(file, &index, start)? {
            break;
        }
        // A disk that lost its power can have kept the length of a file and
        // nothing of what was in its end.
        index.drop_last();
    }
    let end = index
        .pieces
        .last()
        .map(|&(_, end)| end)
        .ok_or(Error::Empty)?;
    // A film without a picture, or whose head is spoilt, is left as it is.
    index.readable()?;
    file.cut(end)?;
    let moov = index.write();
    file.seek(SeekFrom::Start(end))?;
    file.write_all(&moov)?;
    file.sync()?;
    // From here on everything up to the new index is one box of data, the old
    // head and the heads of the pieces in it.
    let mut large = Vec::with_capacity(16);
    large.extend_from_slice(&1_u32.to_be_bytes());
    large.extend_from_slice(b"mdat");
    large.extend_from_slice(&(end - mark).to_be_bytes());
    file.seek(SeekFrom::Start(mark))?;
    file.write_all(&large)?;
    file.sync()?;
    Ok(made(&index, end + moov.len() as u64, length - end))
}

fn made(index: &Index, bytes: u64, lost: u64) -> Made {
    let pictures = index.tracks.iter().filter(|track| track.pictures);
    Made {
        pictures: pictures.map(|track| track.samples.len() as u64).sum(),
        length: Duration::from_micros(index.micros().max(0) as u64),
        bytes,
        lost,
    }
}

/// Whether the pictures of the last piece are there: each begins with a length
/// that fits into it, or as a JPEG does.
fn reads<F: Read + Seek>(file: &mut F, index: &Index, start: u64) -> io::Result<bool> {
    let pictures = index.tracks.iter().filter(|track| track.pictures);
    for track in pictures {
        let chunks = track.chunks.iter().rev();
        for chunk in chunks.take_while(|chunk| chunk.offset > start) {
            let mut offset = chunk.offset;
            for sample in &track.samples[chunk.first..][..chunk.count as usize] {
                let mut head = [0; 4];
                file.seek(SeekFrom::Start(offset))?;
                file.read_exact(&mut head[..4.min(sample.size as usize)])?;
                let length = u32::from_be_bytes(head);
                let jpeg = head.starts_with(&[0xff, 0xd8]);
                if !jpeg && (length == 0 || u64::from(length) + 4 > u64::from(sample.size)) {
                    return Ok(false);
                }
                offset += u64::from(sample.size);
            }
        }
    }
    Ok(true)
}
