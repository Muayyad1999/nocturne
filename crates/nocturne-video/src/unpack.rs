//! Whole pictures, sounds and documents out of packets.
//!
//! The standards say how each coding is cut into packets (RFC 6184 for H.264,
//! RFC 7798 for H.265; the others have a module of their own). What cameras
//! make of it is wider, and everything below that looks superfluous after
//! reading the standard is there because some camera needs it.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use bytes::{Bytes, BytesMut};

use crate::error::{Error, said};
use crate::media::{Description, Kind, MAX_UNIT};
use crate::pictures::{Coding, Pictures};
use crate::rtp::Packet;
use crate::sdp::{Format, Section};
use crate::{jpeg, metadata, sound};

/// What a track gives out, still with the timestamp of its packets.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Frame {
    pub(crate) kind: Kind,
    pub(crate) ticks: u32,
    pub(crate) gap_before: Option<u32>,
    pub(crate) description: Option<Arc<Description>>,
    pub(crate) body: Bytes,
}

/// Puts the packets of one track together.
pub(crate) enum Unpacker {
    Units(Box<Units>),
    Jpeg(Box<jpeg::Unpacker>),
    Sound(Box<sound::Unpacker>),
    Metadata(metadata::Unpacker),
}

impl Unpacker {
    /// For a coding a camera offers. `Err` with the sentence for a person when
    /// nothing here reads it.
    pub(crate) fn new(section: &Section, format: &Format) -> Result<Self, String> {
        use crate::sdp::Media;
        match (section.media, format.name.as_str()) {
            (Media::Audio, _) => {
                sound::Unpacker::new(format).map(|sound| Self::Sound(Box::new(sound)))
            }
            (Media::Video, "H264") => {
                if format.parameter("packetization-mode") == Some("2") {
                    return Err(INTERLEAVED.to_owned());
                }
                let mut units = Units::new(Coding::H264, section.fps);
                units.announced(format.parameter("sprop-parameter-sets"));
                Ok(Self::Units(Box::new(units)))
            }
            (Media::Video, "H265" | "HEVC") => {
                let ahead = format.parameter("sprop-max-don-diff");
                if ahead.is_some_and(|ahead| ahead != "0") {
                    return Err(INTERLEAVED.to_owned());
                }
                let mut units = Units::new(Coding::H265, section.fps);
                for name in ["sprop-vps", "sprop-sps", "sprop-pps"] {
                    units.announced(format.parameter(name));
                }
                Ok(Self::Units(Box::new(units)))
            }
            (Media::Video, "JPEG") => Ok(Self::Jpeg(Box::default())),
            (Media::Video, name) => {
                let name = match name {
                    "MP4V-ES" => "MPEG-4 of the time before H.264".to_owned(),
                    "MPV" => "MPEG-2".to_owned(),
                    name => said(name.as_bytes()),
                };
                Err(format!(
                    "the camera's pictures are {name}, which nothing here shows; H.264, H.265 or JPEG would do"
                ))
            }
            // Without a word behind it: the other forms are compressed.
            (_, "VND.ONVIF.METADATA") => Ok(Self::Metadata(metadata::Unpacker::default())),
            (_, name) => Err(format!(
                "{} is nothing this program reads",
                said(name.as_bytes())
            )),
        }
    }

    /// `missing` packets lie between this one and the last: `None` when it
    /// follows, `Some(0)` when nobody knows how many.
    pub(crate) fn packet(
        &mut self,
        packet: &Packet<'_>,
        missing: Option<u32>,
        out: &mut Vec<Frame>,
    ) -> Result<(), Error> {
        match self {
            Self::Units(units) => units.packet(packet, missing, out)?,
            Self::Jpeg(jpeg) => jpeg.packet(packet, missing, out)?,
            Self::Sound(sound) => sound.packet(packet, missing, out),
            Self::Metadata(metadata) => metadata.packet(packet, missing, out),
        }
        Ok(())
    }

    /// Nothing more comes: what is complete goes out.
    pub(crate) fn end(&mut self, out: &mut Vec<Frame>) -> Result<(), Error> {
        match self {
            Self::Units(units) => units.end(out),
            Self::Jpeg(jpeg) => jpeg.end(out),
            Self::Sound(_) | Self::Metadata(_) => Ok(()),
        }
    }

    /// What comes now belongs to another place of the film. What is open is
    /// thrown away, and nothing counts as missing.
    pub(crate) fn anew(&mut self) {
        match self {
            Self::Units(units) => {
                units.fragment = None;
                units.ticks = None;
                units.given = false;
                units.pictures.anew();
            }
            Self::Jpeg(jpeg) => jpeg.anew(),
            Self::Sound(sound) => sound.anew(),
            Self::Metadata(metadata) => metadata.anew(),
        }
    }

    /// What is known before the first packet.
    pub(crate) fn description(&self) -> Option<Arc<Description>> {
        match self {
            Self::Units(units) => units.pictures.announced().map(Arc::new),
            Self::Sound(sound) => Some(sound.description().clone()),
            Self::Jpeg(_) | Self::Metadata(_) => None,
        }
    }

    /// Pictures and documents that were left out.
    pub(crate) fn dropped(&self) -> u64 {
        match self {
            Self::Units(units) => units.pictures.dropped(),
            Self::Jpeg(jpeg) => jpeg.dropped,
            Self::Sound(_) => 0,
            Self::Metadata(metadata) => metadata.dropped,
        }
    }
}

const INTERLEAVED: &str =
    "the camera sends the pieces of its pictures out of order, a form nothing here reads";

/// Units of H.264 or H.265 out of packets.
pub(crate) struct Units {
    coding: Coding,
    pictures: Pictures,
    /// A unit that came in several packets, as far as it has come.
    fragment: Option<BytesMut>,
    /// The timestamp of the picture being gathered.
    ticks: Option<u32>,
    /// That picture was given out at its marker already.
    given: bool,
    /// This camera sets the marker in the middle of its pictures too.
    marker_lies: bool,
}

/// What stands in a packet, by the type in its first byte.
mod packed {
    /// H.264: one unit, several units, a piece of one (RFC 6184, table 1).
    pub(super) const H264_SEVERAL: u8 = 24;
    pub(super) const H264_PIECE: u8 = 28;
    /// The same for H.265 (RFC 7798, 4.4).
    pub(super) const H265_SEVERAL: u8 = 48;
    pub(super) const H265_PIECE: u8 = 49;
    pub(super) const H265_EXTENDED: u8 = 50;
}

impl Units {
    pub(crate) fn new(coding: Coding, fps: Option<f32>) -> Self {
        Self {
            coding,
            pictures: Pictures::new(coding, fps),
            fragment: None,
            ticks: None,
            given: false,
            marker_lies: false,
        }
    }

    /// Parameter sets out of the stream's description: Base64, separated by
    /// commas. What is no Base64 is passed over, for the sets come in the
    /// stream too.
    fn announced(&mut self, sets: Option<&str>) {
        const LENIENT: GeneralPurpose = GeneralPurpose::new(
            &base64::alphabet::STANDARD,
            GeneralPurposeConfig::new()
                .with_decode_padding_mode(DecodePaddingMode::Indifferent)
                .with_decode_allow_trailing_bits(true),
        );
        for set in sets.unwrap_or_default().split(',') {
            let set = set.trim();
            if let Ok(run) = STANDARD.decode(set).or_else(|_| LENIENT.decode(set)) {
                for range in crate::bits::units(&run) {
                    self.pictures.set(&run[range]);
                }
            }
        }
    }

    fn packet(
        &mut self,
        packet: &Packet<'_>,
        missing: Option<u32>,
        out: &mut Vec<Frame>,
    ) -> Result<(), Error> {
        if let Some(missing) = missing {
            self.lost(missing);
        }
        if self.ticks != Some(packet.timestamp) {
            // The marker did not come, or lies, or its packet was lost.
            self.end(out)?;
            self.ticks = Some(packet.timestamp);
            self.given = false;
        }
        self.payload(packet.payload)?;
        if self.given && self.pictures.began_late() {
            // The rest of a picture that was given out at its marker. That one
            // was half a picture, and the only one: from now on the next
            // timestamp ends a picture.
            self.marker_lies = true;
        }
        // The marker also stands on parameter sets that are sent ahead, and in
        // the middle of a unit it means nothing.
        let whole = self.fragment.is_none() && self.pictures.has_slices();
        if packet.marker && whole && !self.marker_lies {
            self.give(out)?;
            self.given = true;
        }
        Ok(())
    }

    fn lost(&mut self, missing: u32) {
        if self.fragment.take().is_some() {
            self.pictures.headless();
        }
        self.pictures.lost(missing);
    }

    fn payload(&mut self, payload: &[u8]) -> Result<(), Error> {
        let Some(&head) = payload.first() else {
            return Ok(());
        };
        let (what, long) = match self.coding {
            Coding::H264 => (head & 0x1f, 1),
            Coding::H265 => (head >> 1 & 0x3f, 2),
        };
        match (self.coding, what) {
            (Coding::H264, packed::H264_PIECE) => {
                if let &[head, what, ref piece @ ..] = payload {
                    self.piece(what, &[head & 0xe0 | what & 0x1f], piece);
                }
            }
            (Coding::H265, packed::H265_PIECE) => {
                if let &[head, layer, what, ref piece @ ..] = payload {
                    self.piece(what, &[head & 0x81 | (what & 0x3f) << 1, layer], piece);
                }
            }
            (Coding::H264, packed::H264_SEVERAL) | (Coding::H265, packed::H265_SEVERAL) => {
                self.joined();
                let mut rest = &payload[long.min(payload.len())..];
                while let Some((size, after)) = rest.split_first_chunk::<2>() {
                    let size = usize::from(u16::from_be_bytes(*size));
                    let Some((unit, after)) = after.split_at_checked(size) else {
                        // The rest of the packet is not what it says.
                        self.lost(0);
                        break;
                    };
                    self.pictures.unit(unit);
                    rest = after;
                }
            }
            (Coding::H264, 25..=27 | 29) | (Coding::H265, packed::H265_EXTENDED) => {
                return Err(Error::NotOffered(INTERLEAVED.to_owned()));
            }
            _ => {
                self.joined();
                self.pictures.unit(payload);
            }
        }
        Ok(())
    }

    /// A piece of a unit. `what` says whether it is the first or the last one,
    /// `head` is the head of the whole unit.
    fn piece(&mut self, what: u8, head: &[u8], piece: &[u8]) {
        if what & 0x80 != 0 {
            self.joined();
            let mut fragment = BytesMut::with_capacity(4 * piece.len());
            fragment.extend_from_slice(head);
            self.fragment = Some(fragment);
        }
        // Without its beginning a piece is worth nothing: the first packet of
        // all can be one, or the one after a loss.
        let Some(fragment) = &mut self.fragment else {
            self.pictures.headless();
            return;
        };
        fragment.extend_from_slice(piece);
        if fragment.len() > MAX_UNIT {
            self.lost(0);
        } else if what & 0x40 != 0 {
            self.joined();
        }
    }

    /// The unit that came in pieces is complete. Some cameras never say so:
    /// then whatever follows it does.
    fn joined(&mut self) {
        if let Some(unit) = self.fragment.take() {
            self.pictures.unit(&unit);
        }
    }

    fn give(&mut self, out: &mut Vec<Frame>) -> Result<(), Error> {
        if let Some(picture) = self.pictures.end()? {
            out.push(Frame {
                kind: if picture.key {
                    Kind::Key
                } else {
                    Kind::Picture
                },
                ticks: self.ticks.unwrap_or_default(),
                gap_before: picture.gap_before,
                description: picture.description,
                body: picture.body,
            });
        }
        Ok(())
    }

    pub(crate) fn end(&mut self, out: &mut Vec<Frame>) -> Result<(), Error> {
        self.joined();
        self.give(out)
    }
}

#[cfg(test)]
#[path = "unpack_tests.rs"]
mod tests;
