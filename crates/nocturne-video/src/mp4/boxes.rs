//! A box: its length with these eight bytes, its name in four letters, and
//! what is in it, other boxes among it (ISO/IEC 14496-12, 4.2).

use std::io::{self, Read, Seek, SeekFrom};

/// Appends a box; `fill` writes what is in it.
pub(super) fn boxed(out: &mut Vec<u8>, kind: [u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    let at = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&kind);
    fill(out);
    let length = (out.len() - at) as u32;
    out[at..at + 4].copy_from_slice(&length.to_be_bytes());
}

/// The same with a version and flags before its content.
pub(super) fn full(
    out: &mut Vec<u8>,
    kind: [u8; 4],
    version: u8,
    flags: u32,
    fill: impl FnOnce(&mut Vec<u8>),
) {
    boxed(out, kind, |out| {
        out.extend_from_slice(&(u32::from(version) << 24 | flags).to_be_bytes());
        fill(out);
    });
}

pub(super) trait Put {
    fn u16(&mut self, value: u16);
    fn u32(&mut self, value: u32);
    fn u64(&mut self, value: u64);
    fn zeros(&mut self, count: usize);
}

impl Put for Vec<u8> {
    fn u16(&mut self, value: u16) {
        self.extend_from_slice(&value.to_be_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.extend_from_slice(&value.to_be_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.extend_from_slice(&value.to_be_bytes());
    }

    fn zeros(&mut self, count: usize) {
        self.resize(self.len() + count, 0);
    }
}

/// Reads numbers off the front of a slice; `None` at its end.
#[derive(Clone, Copy)]
pub(super) struct Take<'a>(pub(super) &'a [u8]);

impl<'a> Take<'a> {
    pub(super) fn bytes(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    pub(super) fn u8(&mut self) -> Option<u8> {
        self.bytes(1).map(|byte| byte[0])
    }

    pub(super) fn u16(&mut self) -> Option<u16> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u16::from_be_bytes(*number))
    }

    pub(super) fn u32(&mut self) -> Option<u32> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u32::from_be_bytes(*number))
    }

    pub(super) fn u64(&mut self) -> Option<u64> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u64::from_be_bytes(*number))
    }

    /// 64 bits in version 1 of a box, 32 in version 0.
    pub(super) fn wide(&mut self, version: u8) -> Option<u64> {
        match version {
            0 => self.u32().map(u64::from),
            _ => self.u64(),
        }
    }

    /// Version and flags.
    pub(super) fn head(&mut self) -> Option<(u8, u32)> {
        let both = self.u32()?;
        Some(((both >> 24) as u8, both & 0xff_ffff))
    }

    /// The boxes in it, by name and content, up to the first that is none.
    pub(super) fn boxes(mut self) -> impl Iterator<Item = ([u8; 4], Take<'a>)> {
        std::iter::from_fn(move || {
            let length = self.u32()? as usize;
            let kind = *self.bytes(4)?.first_chunk()?;
            let content = self.bytes(length.checked_sub(8)?)?;
            Some((kind, Take(content)))
        })
    }

    pub(super) fn find(self, kind: [u8; 4]) -> Option<Take<'a>> {
        self.boxes()
            .find(|(name, _)| *name == kind)
            .map(|(_, content)| content)
    }
}

/// A box in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) kind: [u8; 4],
    pub(super) start: u64,
    /// Where its content begins.
    pub(super) content: u64,
    pub(super) end: u64,
}

impl Found {
    /// The box at `at`. `None` at the end, or where no whole box is.
    pub(super) fn at<F: Read + Seek>(file: &mut F, at: u64, end: u64) -> io::Result<Option<Self>> {
        if end.saturating_sub(at) < 8 {
            return Ok(None);
        }
        let mut head = [0; 16];
        let length = (end - at).min(16) as usize;
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head[..length])?;
        let mut take = Take(&head[..length]);
        let (Some(short), Some(kind)) = (take.u32(), take.bytes(4)) else {
            return Ok(None);
        };
        let kind = [kind[0], kind[1], kind[2], kind[3]];
        let (content, size) = match short {
            // To the end of the file.
            0 => (8, end - at),
            1 => match take.u64() {
                Some(long) => (16, long),
                None => return Ok(None),
            },
            short => (8, u64::from(short)),
        };
        // Nothing but letters, digits and the sign of copyright names a box:
        // what a disk kept of a power cut are zeros.
        let named = kind.iter().all(|&byte| byte >= b' ');
        let whole = size >= content && size <= end - at;
        Ok((named && whole).then(|| Self {
            kind,
            start: at,
            content: at + content,
            end: at + size,
        }))
    }

    /// What is in it, if that is no more than `most`.
    pub(super) fn read<F: Read + Seek>(
        &self,
        file: &mut F,
        most: u64,
    ) -> io::Result<Option<Vec<u8>>> {
        let length = self.end - self.content;
        if length > most {
            return Ok(None);
        }
        let mut content = vec![0; length as usize];
        file.seek(SeekFrom::Start(self.content))?;
        file.read_exact(&mut content)?;
        Ok(Some(content))
    }
}
