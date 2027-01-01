//! What a film file says about the coding of a track: the sample entry, out
//! of a [`Description`] and back into one.

use bytes::Bytes;

use super::boxes::{Put, Take, boxed, full};
use crate::media::{Codec, Description};
use crate::pictures::{Coding, Pictures};

/// How the sound of a track stands in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sound {
    /// Samples of 16 bits, low byte first.
    Plain,
    /// Units of AAC.
    Aac,
}

/// How a file holds this sound; `None` where it cannot.
pub(super) fn sound(description: &Description) -> Option<Sound> {
    match description.codec {
        Codec::Alaw | Codec::Ulaw | Codec::Pcm => Some(Sound::Plain),
        Codec::Aac => Some(Sound::Aac),
        _ => None,
    }
}

/// Writes the entry of a track of pictures. `false` when a file cannot hold
/// them.
pub(super) fn pictures(out: &mut Vec<u8>, description: &Description) -> bool {
    let (kind, setup) = match description.codec {
        Codec::H264 => (*b"avc1", *b"avcC"),
        // Not `hev1`: some players refuse it.
        Codec::H265 => (*b"hvc1", *b"hvcC"),
        Codec::Jpeg => (*b"mp4v", *b"esds"),
        _ => return false,
    };
    boxed(out, kind, |out| {
        out.zeros(6);
        out.u16(1);
        out.zeros(16);
        out.u16(u16::try_from(description.width).unwrap_or(u16::MAX));
        out.u16(u16::try_from(description.height).unwrap_or(u16::MAX));
        // 72 dots an inch, both ways: nobody knows better.
        out.u32(0x0048_0000);
        out.u32(0x0048_0000);
        out.u32(0);
        out.u16(1);
        out.zeros(32);
        out.u16(24);
        out.u16(0xffff);
        if description.codec == Codec::Jpeg {
            full(out, setup, 0, 0, |out| stream(out, JPEG, 0x11, &[]));
        } else {
            boxed(out, setup, |out| {
                out.extend_from_slice(&description.own_record)
            });
        }
    });
    true
}

/// The same for sound.
pub(super) fn sounds(out: &mut Vec<u8>, description: &Description, how: Sound) {
    let kind = match how {
        Sound::Plain => *b"sowt",
        Sound::Aac => *b"mp4a",
    };
    boxed(out, kind, |out| {
        out.zeros(6);
        out.u16(1);
        out.zeros(8);
        out.u16(description.channels.into());
        out.u16(16);
        out.u32(0);
        // The field ends at 65,535; the scale of the track says it anyway.
        out.u32(u16::try_from(description.rate).map_or(0, |rate| u32::from(rate) << 16));
        if how == Sound::Aac {
            full(out, *b"esds", 0, 0, |out| {
                stream(out, AAC, 0x15, &description.own_record);
            });
        }
    });
}

/// Kinds of streams (ISO/IEC 14496-1, table 5).
const AAC: u8 = 0x40;
const JPEG: u8 = 0x6c;

/// The descriptors of MPEG-4 (ISO/IEC 14496-1, 7.2.6): a tag, a length and
/// what is in it, one in the other.
fn stream(out: &mut Vec<u8>, kind: u8, what: u8, setup: &[u8]) {
    // Shorter than 128 in all, so each length is one byte: the longest setup
    // that is taken has 64.
    let setup = &setup[..setup.len().min(64)];
    let inner = 13 + if setup.is_empty() { 0 } else { 2 + setup.len() };
    out.extend_from_slice(&[0x03, (3 + 2 + inner + 3) as u8, 0, 0, 0]);
    out.extend_from_slice(&[0x04, inner as u8, kind, what]);
    out.zeros(3 + 4 + 4);
    if !setup.is_empty() {
        out.extend_from_slice(&[0x05, setup.len() as u8]);
        out.extend_from_slice(setup);
    }
    out.extend_from_slice(&[0x06, 1, 2]);
}

/// What was read out of an entry.
pub(super) enum Entry {
    /// Units with their length in so many bytes before each.
    Units(Box<Pictures>, usize),
    Jpeg,
    /// Samples of 16 bits; `true`: the high byte first.
    Plain(Description, bool),
    /// Everything else of sound, a unit as it is.
    Whole(Description),
}

/// The first entry of a track's list (`stsd`). `Err` with the name of what
/// nothing here reads.
pub(super) fn read(list: Take<'_>, rate: u32) -> Result<Entry, String> {
    let mut list = list;
    list.bytes(8);
    let Some((kind, entry)) = list.boxes().next() else {
        return Err("?".to_owned());
    };
    read_one(kind, entry, rate).ok_or_else(|| crate::error::said(&kind))
}

fn read_one(kind: [u8; 4], entry: Take<'_>, rate: u32) -> Option<Entry> {
    let mut pictures = entry;
    pictures.bytes(78);
    let inside = |kind| pictures.find(kind);
    match &kind {
        b"avc1" | b"avc3" => {
            let mut record = inside(*b"avcC")?;
            let mut pictures = Pictures::new(Coding::H264, None);
            record.bytes(4)?;
            let length = usize::from(record.u8()? & 3) + 1;
            for mask in [0x1f, 0xff] {
                for _ in 0..record.u8()? & mask {
                    let length = record.u16()?;
                    pictures.set(record.bytes(length.into())?);
                }
            }
            return Some(Entry::Units(Box::new(pictures), length));
        }
        b"hvc1" | b"hev1" => {
            let mut record = inside(*b"hvcC")?;
            let mut pictures = Pictures::new(Coding::H265, None);
            record.bytes(21)?;
            let length = usize::from(record.u8()? & 3) + 1;
            for _ in 0..record.u8()? {
                record.u8()?;
                for _ in 0..record.u16()? {
                    let length = record.u16()?;
                    pictures.set(record.bytes(length.into())?);
                }
            }
            return Some(Entry::Units(Box::new(pictures), length));
        }
        b"mp4v" => {
            let (kind, _) = setup(inside(*b"esds")?)?;
            return (kind == JPEG).then_some(Entry::Jpeg);
        }
        b"jpeg" | b"mjpa" => return Some(Entry::Jpeg),
        _ => {}
    }
    let mut sound = entry;
    sound.bytes(8)?;
    let version = sound.u16()?;
    sound.bytes(6)?;
    let channels = sound.u16()?;
    let bits = sound.u16()?;
    sound.bytes(8)?;
    let named = |codec, name: &str, record: &[u8]| Description {
        epoch: 1,
        codec,
        name: name.to_owned(),
        record: Bytes::copy_from_slice(record),
        own_record: Bytes::copy_from_slice(record),
        width: 0,
        height: 0,
        fps: None,
        rate,
        channels: channels.clamp(1, 8) as u8,
        reordered: false,
    };
    match &kind {
        b"sowt" | b"twos" if bits == 16 => Some(Entry::Plain(
            named(Codec::Pcm, "pcm-s16", &[]),
            kind == *b"twos",
        )),
        b"alaw" => Some(Entry::Whole(named(Codec::Alaw, "alaw", &[]))),
        b"ulaw" => Some(Entry::Whole(named(Codec::Ulaw, "ulaw", &[]))),
        b"mp4a" => {
            // QuickTime's later versions have more fields.
            sound.bytes(match version {
                0 => 0,
                1 => 16,
                _ => return None,
            })?;
            let (kind, setup) = setup(sound.find(*b"esds")?)?;
            let first = u32::from(*setup.first()?);
            let name = format!("mp4a.40.{}", first >> 3);
            (kind == AAC).then(|| Entry::Whole(named(Codec::Aac, &name, setup)))
        }
        _ => None,
    }
}

/// What kind of stream an `esds` names, and the setup in it.
fn setup(esds: Take<'_>) -> Option<(u8, &[u8])> {
    let mut at = esds;
    at.bytes(4)?;
    let mut tag = |wanted: u8, skip: usize| {
        (at.u8()? == wanted).then_some(())?;
        // Lengths of seven bits a byte, four bytes at most. They only say
        // where things end, and nothing here needs to know but for the last.
        let mut length = 0;
        for _ in 0..4 {
            let byte = at.u8()?;
            length = length << 7 | usize::from(byte & 0x7f);
            if byte & 0x80 == 0 {
                break;
            }
        }
        at.bytes(skip).map(|taken| (length, taken, at))
    };
    let (_, head, _) = tag(0x03, 3)?;
    if head[2] != 0 {
        return None;
    }
    let (length, stream, _) = tag(0x04, 13)?;
    let kind = stream[0];
    if length == 13 {
        return Some((kind, &[]));
    }
    let (length, _, mut rest) = tag(0x05, 0)?;
    Some((kind, rest.bytes(length)?))
}
