//! What comes out: units, and the descriptions a decoder or a file needs to
//! make sense of them.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use chrono::{DateTime, Utc};

/// The largest picture that is handed on, in points. The largest cameras of
/// today have 32 megapixels, the largest level of H.265 has 35.6; what
/// announces more is a mistake or an attack on whatever decodes it.
pub const MAX_POINTS: u64 = 64_000_000;

/// The longest side of a picture: where the largest level of both standards
/// (6.2) ends. A file has sixteen bits for it, and a strip of sixty million by
/// one is no picture.
const MAX_SIDE: u32 = 16_888;

/// The largest single unit. A 4K picture of raw samples, which nothing sends,
/// is 12 MB; a whole picture of a real 4K camera is about one.
pub const MAX_UNIT: usize = 8 * 1024 * 1024;

/// What a unit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A picture that stands by itself; decoding can begin with it.
    Key,
    /// A picture that needs the ones before it.
    Picture,
    /// A piece of sound.
    Sound,
    /// A document about what the camera sees, in XML (ONVIF).
    Metadata,
}

/// A whole picture, a piece of sound or a document.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    /// Which track of the stream it belongs to (`Track::number`).
    pub track: u8,
    /// What it is.
    pub kind: Kind,
    /// When it is due, on the stream's own clock: microseconds, 0 for the
    /// first unit. It does not run backwards, whatever the camera's clock
    /// does; only a stream whose pictures are [`Description::reordered`] gives
    /// a later picture before an earlier one.
    pub stream_us: i64,
    /// When it was filmed, by the camera's own clock, where the camera says
    /// it. That clock can be wrong.
    pub filmed: Option<DateTime<Utc>>,
    /// Something is missing before this unit: so many packets, 0 where the
    /// number is not known. Pictures that leaned on what is missing were left
    /// out, so this stands on a key picture.
    pub gap_before: Option<u32>,
    /// How far the arrival has fallen behind the stream's own clock since the
    /// connection began: what waits in queues between the camera and here.
    /// `None` where a film is played back and there is no "live" to be behind.
    pub behind: Option<Duration>,
    /// From this unit on another description holds. The first unit of every
    /// track has one.
    pub description: Option<Arc<Description>>,
    /// Pictures: units with a length of four bytes before each, without
    /// parameter sets, delimiters and filling; only a set that changed between
    /// two whole pictures stands in the picture it came with. A JPEG is the
    /// whole file. Sound: as [`Codec`] says. Metadata: the document.
    pub body: Bytes,
}

/// How pictures or sound are coded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    /// H.264, also called AVC.
    H264,
    /// H.265, also called HEVC.
    H265,
    /// Every picture a JPEG file.
    Jpeg,
    /// G.711 A-law, a byte a sample.
    Alaw,
    /// G.711 µ-law, a byte a sample.
    Ulaw,
    /// AAC, a raw access unit each.
    Aac,
    /// Opus, a packet each.
    Opus,
    /// Samples of 16 bits, signed, little endian. What arrives as G.726 or
    /// with the bytes the other way round is made into this.
    Pcm,
    /// The camera's own statements in XML.
    Xml,
}

/// What a decoder, a file or a page has to know before the first unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    /// Counts up with every new description of the track: another number,
    /// another decoder.
    pub epoch: u32,
    /// How it is coded.
    pub codec: Codec,
    /// The name decoders are asked for: `avc1.64001E`, `hvc1.1.6.L90.B0`,
    /// `jpeg`, `alaw`, `mp4a.40.2`, `pcm-s16`.
    pub name: String,
    /// What a decoder is set up with (`avcC`, `hvcC`, the AAC configuration);
    /// empty where it needs nothing. In H.264 it says that no picture has to
    /// be waited for, where the camera failed to say it and none has to be.
    pub record: Bytes,
    /// The same exactly as the camera sent it: a clip keeps the film
    /// untouched.
    pub own_record: Bytes,
    /// Points across; 0 for sound.
    pub width: u32,
    /// Points down; 0 for sound.
    pub height: u32,
    /// Pictures a second as the stream says it, not measured: from the set of
    /// H.264, else from the description the camera gave of the stream.
    pub fps: Option<f32>,
    /// Samples a second; 0 for pictures.
    pub rate: u32,
    /// Channels of sound; 0 for pictures.
    pub channels: u8,
    /// Pictures may come in another order than they are shown: the stream says
    /// so, or one did.
    pub reordered: bool,
}

impl Description {
    /// Whether the picture is larger than anything here hands on.
    pub(crate) fn too_large(&self) -> bool {
        too_large(self.width, self.height)
    }
}

/// Whether pictures of this size are larger than anything here hands on.
pub(crate) fn too_large(width: u32, height: u32) -> bool {
    u64::from(width) * u64::from(height) > MAX_POINTS || width.max(height) > MAX_SIDE
}

/// How two moments of one stream lie to each other, in the numbers of
/// `Unit::stream_us`.
pub(crate) fn micros(ticks: i64, clock: u32) -> i64 {
    // 128 bits: a stream that runs for a year at 192 kHz would overflow 64.
    i64::try_from(i128::from(ticks) * 1_000_000 / i128::from(clock.max(1))).unwrap_or(i64::MAX)
}
