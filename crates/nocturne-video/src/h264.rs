//! H.264 (ITU-T H.264): what a parameter set says, the one sentence added to
//! it, and what a unit is.
//!
//! Nothing here decodes a picture. A *unit* is a NAL unit without its start
//! code; a *set* is a parameter set, `SPS` for the sequence and `PPS` for the
//! picture.

use crate::bits::{BitReader, BitWriter, with_emulation, without_emulation};
use crate::pictures::Look;

/// The unit types that matter here (table 7-1).
pub(crate) mod kind {
    pub(crate) const SLICE: u8 = 1;
    pub(crate) const KEY: u8 = 5;
    pub(crate) const SEI: u8 = 6;
    pub(crate) const SPS: u8 = 7;
    pub(crate) const PPS: u8 = 8;
    pub(crate) const DELIMITER: u8 = 9;
    pub(crate) const FILLER: u8 = 12;
}

/// Pictures wider or higher than this are a misread set, not a camera: the
/// standard's largest level (6.2) ends at 16,888.
const MAX_SIDE: u32 = 16_888;

/// Profiles whose set carries the colour format and the scaling lists
/// (7.3.2.1.1).
const HIGH: [u8; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

/// What a sequence parameter set says, as far as anything here needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sps {
    /// The number by which picture sets refer to it.
    pub id: u32,
    /// `profile_idc`: 66 Baseline, 77 Main, 100 High.
    pub profile: u8,
    /// The byte of constraint flags behind the profile.
    pub constraints: u8,
    /// `level_idc`: 30 is level 3.0.
    pub level: u8,
    /// `chroma_format_idc`; 1 is 4:2:0.
    pub chroma: u8,
    /// Bits a sample of brightness and of colour.
    pub depth: (u8, u8),
    /// Width of the shown picture, cropping taken off.
    pub width: u32,
    /// Height of the shown picture, cropping taken off.
    pub height: u32,
    /// Pictures a second, where the set says it.
    pub fps: Option<f32>,
    /// `max_num_ref_frames`.
    pub references: u32,
    /// How many pictures may have to wait for an earlier one that comes later
    /// (`max_num_reorder_frames`). `None`: the set does not say, and a careful
    /// decoder must assume the most its level allows.
    pub reordered: Option<u32>,
    end: End,
}

/// Where the added sentence has its place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// There is no usability information; the flag that says so is this bit.
    Without { flag: usize },
    /// There is, and this bit says whether it ends with a restriction.
    With { restriction: usize },
    /// There is, and it breaks off before its end.
    Broken,
}

impl Sps {
    /// Reads a set from its unit. `None` when it is not one or breaks off
    /// before the size of the picture.
    pub fn read(unit: &[u8]) -> Option<Self> {
        (unit.first()? & 0x1f == kind::SPS).then_some(())?;
        Self::parse(&without_emulation(unit))
    }

    /// `plain` is the unit without its emulation bytes.
    fn parse(plain: &[u8]) -> Option<Self> {
        let mut r = BitReader::new(plain);
        r.skip(8)?;
        let profile = r.bits(8)? as u8;
        let constraints = r.bits(8)? as u8;
        let level = r.bits(8)? as u8;
        let id = r.ue().filter(|&id| id < 32)?;
        let mut chroma = 1;
        let mut separate = false;
        let mut depth = (8, 8);
        if HIGH.contains(&profile) {
            chroma = r.ue().filter(|&format| format <= 3)? as u8;
            separate = chroma == 3 && r.flag()?;
            let bits = |more: u32| (more <= 6).then_some(8 + more as u8);
            depth = (bits(r.ue()?)?, bits(r.ue()?)?);
            r.skip(1)?;
            if r.flag()? {
                for list in 0..if chroma == 3 { 12 } else { 8 } {
                    if r.flag()? {
                        scaling_list(&mut r, if list < 6 { 16 } else { 64 })?;
                    }
                }
            }
        }
        r.ue()?; // log2_max_frame_num_minus4
        match r.ue()? {
            0 => {
                r.ue()?;
            }
            1 => {
                r.skip(1)?;
                r.se()?;
                r.se()?;
                for _ in 0..r.ue().filter(|&count| count <= 255)? {
                    r.se()?;
                }
            }
            _ => {}
        }
        let references = r.ue()?;
        r.skip(1)?;
        let across = r.ue()?.checked_add(1)?;
        let down = r.ue()?.checked_add(1)?;
        let whole = r.flag()?;
        if !whole {
            r.skip(1)?;
        }
        r.skip(1)?;
        let rows = down.checked_mul(if whole { 16 } else { 32 })?;
        let columns = across.checked_mul(16)?;
        if rows > MAX_SIDE + 16 || columns > MAX_SIDE + 16 {
            return None;
        }
        let mut cut = [0; 4];
        if r.flag()? {
            for side in &mut cut {
                *side = r.ue().filter(|&side| side <= MAX_SIDE)?;
            }
        }
        let (step_x, step_y) = match chroma {
            1 => (2, 2),
            2 => (2, 1),
            _ if separate => (1, 1),
            _ => (1, 1),
        };
        let width = columns.checked_sub((cut[0] + cut[1]) * step_x)?;
        let height = rows.checked_sub((cut[2] + cut[3]) * step_y * if whole { 1 } else { 2 })?;
        if width == 0 || height == 0 {
            return None;
        }
        let mut sps = Self {
            id,
            profile,
            constraints,
            level,
            chroma,
            depth,
            width,
            height,
            fps: None,
            references,
            reordered: None,
            end: End::Broken,
        };
        let flag = r.at();
        match r.flag() {
            Some(true) => {
                // What stands there is wanted, but the size is what counts:
                // sets whose last part is damaged are sent and decoded.
                let _ = sps.usability(&mut r);
            }
            Some(false) => sps.end = End::Without { flag },
            None => {}
        }
        Some(sps)
    }

    /// The usability information (annex E.1.1).
    fn usability(&mut self, r: &mut BitReader<'_>) -> Option<()> {
        if r.flag()? && r.bits(8)? == 255 {
            r.skip(32)?;
        }
        if r.flag()? {
            r.skip(1)?;
        }
        if r.flag()? {
            r.skip(4)?;
            if r.flag()? {
                r.skip(24)?;
            }
        }
        if r.flag()? {
            r.ue()?;
            r.ue()?;
        }
        if r.flag()? {
            let tick = r.bits(32)?;
            let scale = r.bits(32)?;
            r.skip(1)?;
            if tick > 0 {
                // Two fields a picture, also where there are none.
                let fps = f64::from(scale) / (2.0 * f64::from(tick));
                self.fps = (fps > 0.0 && fps <= 1000.0).then_some(fps as f32);
            }
        }
        let units = r.flag()?;
        if units {
            buffer_model(r)?;
        }
        let slices = r.flag()?;
        if slices {
            buffer_model(r)?;
        }
        if units || slices {
            r.skip(1)?;
        }
        r.skip(1)?;
        let restriction = r.at();
        if r.flag()? {
            r.skip(1)?;
            for _ in 0..4 {
                r.ue()?;
            }
            self.reordered = Some(r.ue()?);
        }
        self.end = End::With { restriction };
        Some(())
    }

    /// The name decoders are asked for: `avc1.64001E`.
    pub fn codec(&self) -> String {
        format!(
            "avc1.{:02X}{:02X}{:02X}",
            self.profile, self.constraints, self.level
        )
    }
}

fn scaling_list(r: &mut BitReader<'_>, size: u32) -> Option<()> {
    let (mut last, mut next) = (8_i64, 8_i64);
    for _ in 0..size {
        if next != 0 {
            next = (last + i64::from(r.se()?) + 256) % 256;
        }
        last = if next == 0 { last } else { next };
    }
    Some(())
}

/// The model of the decoder's buffer (annex E.1.2), only stepped over.
fn buffer_model(r: &mut BitReader<'_>) -> Option<()> {
    let count = r.ue().filter(|&count| count < 32)? + 1;
    r.skip(8)?;
    for _ in 0..count {
        r.ue()?;
        r.ue()?;
        r.skip(1)?;
    }
    r.skip(20)
}

/// The same set with one sentence more: *no picture comes out of order*.
///
/// A set that does not say how many pictures may be reordered obliges a
/// decoder to hold back as many as its level allows: with a common camera's
/// light stream six to eight pictures, half a second of delay that nothing
/// afterwards takes away. Cameras send no reordered pictures; they only fail
/// to say so. Everything up to the end of the usability information is copied
/// bit for bit, so nothing else changes (E.1.1, `bitstream_restriction_flag`).
///
/// `None` when there is nothing to add: the set says it itself, or it cannot
/// be read to its end. Whoever calls this must have seen that the stream has
/// no B slices.
pub fn say_nothing_is_reordered(unit: &[u8]) -> Option<Vec<u8>> {
    let plain = without_emulation(unit);
    let sps = Sps::read(unit)?;
    if sps.reordered.is_some() {
        return None;
    }
    let mut set = BitWriter::new();
    match sps.end {
        End::With { restriction } => set.copy(&plain, 0, restriction),
        End::Without { flag } => {
            set.copy(&plain, 0, flag);
            set.flag(true);
            // Of the eight things that may be said before it, none.
            set.bits(0, 8);
        }
        End::Broken => return None,
    }
    set.flag(true);
    // The values a decoder assumes when nothing is said, but for the last two.
    set.flag(true); // motion_vectors_over_pic_boundaries_flag
    set.ue(2); // max_bytes_per_pic_denom
    set.ue(1); // max_bits_per_mb_denom
    set.ue(16); // log2_max_mv_length_horizontal
    set.ue(16); // log2_max_mv_length_vertical
    set.ue(0); // max_num_reorder_frames
    set.ue(sps.references.max(1)); // max_dec_frame_buffering
    Some(with_emulation(&set.finish()))
}

/// The number of a set and the number of the set it refers to: of a picture
/// set its sequence set, of a sequence set none.
pub(crate) fn set_numbers(unit: &[u8]) -> Option<(u32, Option<u32>)> {
    let plain = without_emulation(&unit[..unit.len().min(64)]);
    let mut r = BitReader::new(&plain);
    r.skip(8)?;
    match unit.first()? & 0x1f {
        kind::SPS => {
            r.skip(24)?;
            Some((r.ue().filter(|&id| id < 32)?, None))
        }
        kind::PPS => Some((
            r.ue().filter(|&id| id < 256)?,
            Some(r.ue().filter(|&id| id < 32)?),
        )),
        _ => None,
    }
}

/// What a unit is to the picture it stands in.
pub(crate) fn look(unit: &[u8]) -> Look {
    let Some(&head) = unit.first() else {
        return Look::Leave;
    };
    match head & 0x1f {
        what @ (kind::SLICE | kind::KEY) => {
            let plain = without_emulation(&unit[..unit.len().min(24)]);
            let mut r = BitReader::new(&plain);
            let read = (|| {
                r.skip(8)?;
                Some((r.ue()?, r.ue()?, r.ue()?))
            })();
            let (first, slice, set) = match read {
                Some((first, slice, set)) => (first == 0, Some(slice % 5), Some(set)),
                None => (false, None, None),
            };
            Look::Slice {
                key: what == kind::KEY,
                // 1 is B, 6 the same said for the whole picture.
                between: slice == Some(1),
                // 2 is I and 4 is SI, coded without another picture.
                alone: matches!(slice, Some(2 | 4)),
                leading: false,
                first,
                set,
            }
        }
        // Slices in partitions belong to a profile no camera uses; they go
        // through as what they are.
        2..=4 => Look::Slice {
            key: false,
            between: false,
            alone: false,
            leading: false,
            first: true,
            set: None,
        },
        kind::SEI if recovers(unit) => Look::Entry,
        kind::SEI => Look::Keep,
        kind::SPS | kind::PPS => Look::Set,
        // The delimiter and filling say nothing, and a file must not hold
        // them; 13 and 15 are sets of layers nothing here shows; 10 and 11
        // end a sequence and a stream, which the next key picture does too.
        kind::DELIMITER..=kind::FILLER | 13 | 15 | 0 | 24.. => Look::Leave,
        _ => Look::Keep,
    }
}

/// Whether a message says that decoding can begin with this very picture
/// (recovery point, D.1.8, with nothing to wait for).
fn recovers(unit: &[u8]) -> bool {
    let plain = without_emulation(&unit[..unit.len().min(256)]);
    let mut at = 1;
    let mut number = |at: &mut usize| {
        let mut value = 0_usize;
        loop {
            let byte = *plain.get(*at)?;
            *at += 1;
            value += usize::from(byte);
            if byte != 0xff {
                return Some(value);
            }
        }
    };
    while let (Some(message), Some(size)) = (number(&mut at), number(&mut at)) {
        if message == 6 {
            return plain
                .get(at..)
                .is_some_and(|rest| BitReader::new(rest).ue() == Some(0));
        }
        at += size;
    }
    false
}

/// The record a decoder and a file are given (`avcC`, ISO/IEC 14496-15,
/// 5.3.3.1): one sequence set and the picture sets that refer to it.
pub(crate) fn record(sps: &[u8], pps: &[&[u8]]) -> Option<Vec<u8>> {
    let read = Sps::read(sps)?;
    let mut record = vec![1, read.profile, read.constraints, read.level, 0xff, 0xe1];
    let mut put = |record: &mut Vec<u8>, unit: &[u8]| -> Option<()> {
        record.extend_from_slice(&u16::try_from(unit.len()).ok()?.to_be_bytes());
        record.extend_from_slice(unit);
        Some(())
    };
    put(&mut record, sps)?;
    record.push(u8::try_from(pps.len()).ok()?);
    for set in pps {
        put(&mut record, set)?;
    }
    if matches!(read.profile, 100 | 110 | 122 | 144) {
        record.extend_from_slice(&[
            0xfc | read.chroma,
            0xf8 | (read.depth.0 - 8),
            0xf8 | (read.depth.1 - 8),
            0,
        ]);
    }
    Some(record)
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64;

    use super::*;
    use crate::testkit::hex;

    /// From a real camera's light stream: the answer recorded in the tests of
    /// the retina project (MIT or Apache-2.0).
    const RECORDED: &str = "Z2QAHqwsaoLA9puCgIKgAAADACAAAAMD0IAA";

    #[test]
    fn a_real_parameter_set_stops_telling_decoders_to_wait() {
        let before = hex("6764001eac2c6a82c0f69b828082a0000003002000000303d08000");
        assert_eq!(BASE64.decode(RECORDED).unwrap(), before);
        let read = Sps::read(&before).unwrap();
        assert_eq!((read.width, read.height, read.fps), (704, 480, Some(15.0)));
        assert_eq!(read.codec(), "avc1.64001E");
        assert_eq!(read.reordered, None, "the camera does not say it");

        let after = say_nothing_is_reordered(&before).unwrap();
        assert_eq!(
            after,
            hex("6764001eac2c6a82c0f69b828082a0000003002000000303d1b41108d4")
        );
        assert_eq!(Sps::read(&after).unwrap().reordered, Some(0));

        // The same of a set without any usability information.
        let before = hex("674d001ee5405017fca8");
        assert_eq!(Sps::read(&before).unwrap().reordered, None);
        let after = say_nothing_is_reordered(&before).unwrap();
        assert_eq!(after, hex("674d001ee5405017fcb00da08846a0"));
        assert_eq!(Sps::read(&after).unwrap().reordered, Some(0));

        // Said once is enough.
        assert_eq!(say_nothing_is_reordered(&after), None);
    }

    /// Reads both sets field by field with the reader above, which does not
    /// share a line with the writer that changed them, and then compares the
    /// bits themselves.
    #[test]
    fn the_changed_parameter_set_differs_in_nothing_else() {
        for before in [
            hex("6764001eac2c6a82c0f69b828082a0000003002000000303d08000"),
            hex("674d001ee5405017fca8"),
            // Constrained Baseline, 640×480, order type 2, and High with four
            // references and cropping, 1920×1080: no word on reordering in
            // either. Written by a script after the syntax table.
            hex("6742c01eda0280f640"),
            hex("67640028acca501e0089f950"),
        ] {
            let was = Sps::read(&before).unwrap();
            let changed = say_nothing_is_reordered(&before).unwrap();
            let is = Sps::read(&changed).unwrap();
            let same = Sps {
                reordered: was.reordered,
                end: was.end,
                ..is.clone()
            };
            assert_eq!(same, was);
            let (old, new) = (without_emulation(&before), without_emulation(&changed));
            let kept = match was.end {
                End::With { restriction } => restriction,
                End::Without { flag } => flag,
                End::Broken => unreachable!(),
            };
            let (mut a, mut b) = (BitReader::new(&old), BitReader::new(&new));
            for bit in 0..kept {
                assert_eq!(a.flag(), b.flag(), "bit {bit}");
            }
        }
    }

    #[test]
    fn a_set_that_breaks_off_still_tells_the_size() {
        let whole = hex("6764001eac2c6a82c0f69b828082a0000003002000000303d08000");
        let cut = Sps::read(&whole[..14]).unwrap();
        assert_eq!((cut.width, cut.height), (704, 480));
        assert_eq!(cut.end, End::Broken);
        // Nothing is written behind something nobody understood.
        assert_eq!(say_nothing_is_reordered(&whole[..14]), None);
        assert_eq!(Sps::read(&whole[..8]), None);
    }

    #[test]
    fn a_unit_is_known_by_its_first_bits() {
        let slice = |head: u8, kind: u32| {
            let mut w = BitWriter::new();
            w.bits(u32::from(head), 8);
            w.ue(0);
            w.ue(kind);
            w.ue(3);
            look(&w.finish())
        };
        let expect = |key, between, alone| Look::Slice {
            key,
            between,
            alone,
            leading: false,
            first: true,
            set: Some(3),
        };
        assert_eq!(slice(0x65, 7), expect(true, false, true));
        assert_eq!(slice(0x41, 5), expect(false, false, false));
        assert_eq!(slice(0x01, 1), expect(false, true, false));
        assert_eq!(slice(0x01, 6), expect(false, true, false));
        assert_eq!(look(&[0x09, 0xf0]), Look::Leave);
        assert_eq!(look(&[0x67, 1, 2, 3]), Look::Set);
        assert_eq!(look(&[]), Look::Leave);
        // User data, then a recovery point with nothing to wait for; the same
        // that has to wait for three pictures; and only user data.
        assert_eq!(look(&[0x06, 5, 1, 9, 6, 1, 0xc4, 0x80]), Look::Entry);
        assert_eq!(look(&[0x06, 6, 1, 0x24, 0x80]), Look::Keep);
        assert_eq!(look(&[0x06, 5, 1, 9, 0x80]), Look::Keep);
        assert_eq!(look(&[0x06, 0xff]), Look::Keep);
    }
}
