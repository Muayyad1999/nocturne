//! H.265 (ITU-T H.265): what a parameter set says, and what a unit is. As
//! with H.264, nothing is decoded.
//!
//! An H.265 set always states how many pictures may have to wait for a later
//! one, so nothing is missing in it and nothing is added.

use crate::bits::{BitReader, without_emulation};
use crate::pictures::Look;

/// The unit types that matter here (table 7-1).
pub(crate) mod kind {
    /// Leading pictures that need one from before the key picture (RASL).
    pub(crate) const LEADING: std::ops::RangeInclusive<u8> = 8..=9;
    /// Pictures decoding can begin with: BLA, IDR and CRA.
    pub(crate) const KEYS: std::ops::RangeInclusive<u8> = 16..=21;
    pub(crate) const LAST_SLICE: u8 = 31;
    pub(crate) const VPS: u8 = 32;
    pub(crate) const SPS: u8 = 33;
    pub(crate) const PPS: u8 = 34;
    pub(crate) const DELIMITER: u8 = 35;
    pub(crate) const FILLER: u8 = 38;
}

/// As for H.264: the standard's largest level (6.2) ends at 16,888.
const MAX_SIDE: u32 = 16_888;

/// The type of a unit, from the first of its two header bytes.
pub(crate) fn kind_of(unit: &[u8]) -> Option<u8> {
    unit.first().map(|head| head >> 1 & 0x3f)
}

/// What a sequence parameter set says, as far as anything here needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Sps {
    /// The number by which picture sets refer to it.
    pub id: u32,
    /// The video parameter set it refers to.
    pub vps: u32,
    /// Profile, tier, constraints and level as they stand in the set, twelve
    /// bytes: they go into the record unchanged.
    pub general: [u8; 12],
    /// `chroma_format_idc`; 1 is 4:2:0.
    pub chroma: u8,
    /// Bits a sample of brightness and of colour.
    pub depth: (u8, u8),
    /// Width of the shown picture, cropping taken off.
    pub width: u32,
    /// Height of the shown picture, cropping taken off.
    pub height: u32,
    /// Layers in time, and whether a decoder may climb them at any picture.
    pub layers: (u8, bool),
    /// The most pictures that may have to wait for a later one
    /// (`sps_max_num_reorder_pics` of the last layer).
    pub reordered: u32,
}

impl Sps {
    /// Reads a set from its unit. `None` when it is not one or breaks off.
    pub fn read(unit: &[u8]) -> Option<Self> {
        (kind_of(unit)? == kind::SPS).then_some(())?;
        Self::parse(&without_emulation(unit))
    }

    fn parse(plain: &[u8]) -> Option<Self> {
        let mut r = BitReader::new(plain);
        r.skip(16)?;
        let vps = r.bits(4)?;
        let above = r.bits(3)?;
        let nested = r.flag()?;
        let general = plain.get(3..15)?.try_into().ok()?;
        r.skip(96)?;
        layers_above(&mut r, above)?;
        let id = r.ue().filter(|&id| id < 16)?;
        let chroma = r.ue().filter(|&format| format <= 3)? as u8;
        if chroma == 3 {
            r.skip(1)?;
        }
        let columns = r.ue().filter(|side| (1..=MAX_SIDE + 64).contains(side))?;
        let rows = r.ue().filter(|side| (1..=MAX_SIDE + 64).contains(side))?;
        let mut cut = [0; 4];
        if r.flag()? {
            for side in &mut cut {
                *side = r.ue().filter(|&side| side <= MAX_SIDE)?;
            }
        }
        let (step_x, step_y) = match chroma {
            1 => (2, 2),
            2 => (2, 1),
            _ => (1, 1),
        };
        let width = columns.checked_sub((cut[0] + cut[1]) * step_x)?;
        let height = rows.checked_sub((cut[2] + cut[3]) * step_y)?;
        if width == 0 || height == 0 {
            return None;
        }
        let bits = |more: u32| (more <= 8).then_some(8 + more as u8);
        let depth = (bits(r.ue()?)?, bits(r.ue()?)?);
        r.ue()?; // log2_max_pic_order_cnt_lsb_minus4
        // Said once, or once a layer: the last holds for all of them.
        let layers = if r.flag()? { above + 1 } else { 1 };
        let mut reordered = 0;
        for _ in 0..layers {
            r.ue()?; // pictures held
            reordered = r.ue()?;
            r.ue()?; // the same said as a limit in time
        }
        Some(Self {
            id,
            vps,
            general,
            chroma,
            depth,
            width,
            height,
            layers: (above as u8 + 1, nested),
            reordered,
        })
    }

    /// The name decoders are asked for: `hvc1.1.6.L90.B0` (ISO/IEC 14496-15,
    /// annex E.3).
    pub fn codec(&self) -> String {
        let [head, rest @ ..] = self.general;
        let space = ["", "A", "B", "C"][usize::from(head >> 6)];
        let tier = if head & 0x20 == 0 { 'L' } else { 'H' };
        let compatible = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]);
        let mut name = format!(
            "hvc1.{space}{}.{:X}.{tier}{}",
            head & 0x1f,
            compatible.reverse_bits(),
            rest[10]
        );
        let constraints = &rest[4..10];
        let said = constraints
            .iter()
            .rposition(|&byte| byte != 0)
            .map_or(0, |last| last + 1);
        for byte in &constraints[..said] {
            name.push_str(&format!(".{byte:X}"));
        }
        name
    }
}

/// Profile and level of the layers below the highest (7.3.3), stepped over.
fn layers_above(r: &mut BitReader<'_>, above: u32) -> Option<()> {
    let mut said = Vec::new();
    for _ in 0..above {
        said.push((r.flag()?, r.flag()?));
    }
    if above > 0 {
        r.skip(2 * (8 - above as usize))?;
    }
    for (profile, level) in said {
        r.skip(if profile { 88 } else { 0 } + if level { 8 } else { 0 })?;
    }
    Some(())
}

/// The number of a set and the number of the set it refers to.
pub(crate) fn set_numbers(unit: &[u8]) -> Option<(u32, Option<u32>)> {
    match kind_of(unit)? {
        kind::VPS => Some((u32::from(unit.get(2)? >> 4), None)),
        kind::SPS => Sps::read(unit).map(|sps| (sps.id, Some(sps.vps))),
        kind::PPS => {
            let plain = without_emulation(&unit[..unit.len().min(64)]);
            let mut r = BitReader::new(&plain);
            r.skip(16)?;
            Some((
                r.ue().filter(|&id| id < 64)?,
                Some(r.ue().filter(|&id| id < 16)?),
            ))
        }
        _ => None,
    }
}

/// What a unit is to the picture it stands in.
pub(crate) fn look(unit: &[u8]) -> Look {
    let Some(what) = kind_of(unit).filter(|_| unit.len() > 2) else {
        return Look::Leave;
    };
    match what {
        0..=kind::LAST_SLICE => {
            let key = kind::KEYS.contains(&what);
            let plain = without_emulation(&unit[..unit.len().min(16)]);
            let mut r = BitReader::new(&plain);
            let first = r.skip(16).and_then(|()| r.flag()).unwrap_or(false);
            // Behind the flag that begins a picture stands, in key pictures,
            // whether the ones before are thrown away.
            let set = if what >= 16 { r.skip(1) } else { Some(()) }.and_then(|()| r.ue());
            Look::Slice {
                key,
                // Slices of both directions are ordinary here, also in
                // streams that keep the order: they prove nothing.
                between: false,
                alone: key,
                leading: kind::LEADING.contains(&what),
                first,
                set,
            }
        }
        kind::VPS..=kind::PPS => Look::Set,
        // The delimiter, the ends of sequence and stream, and filling.
        kind::DELIMITER..=kind::FILLER => Look::Leave,
        // 39 and 40 are messages. What lies above 47 is not a unit of a file.
        48.. => Look::Leave,
        _ => Look::Keep,
    }
}

/// The record a decoder and a file are given (`hvcC`, ISO/IEC 14496-15,
/// 8.3.3.1).
pub(crate) fn record(vps: &[u8], sps: &[u8], pps: &[&[u8]]) -> Option<Vec<u8>> {
    let read = Sps::read(sps)?;
    let mut record = vec![1];
    record.extend_from_slice(&read.general);
    record.extend_from_slice(&[
        0xf0,
        0,
        0xfc,
        0xfc | read.chroma,
        0xf8 | (read.depth.0 - 8),
        0xf8 | (read.depth.1 - 8),
        0,
        0,
        // Layers, whether they nest, and four bytes for a length.
        read.layers.0 << 3 | u8::from(read.layers.1) << 2 | 3,
        3,
    ]);
    for (what, sets) in [
        (kind::VPS, &[vps][..]),
        (kind::SPS, &[sps]),
        (kind::PPS, pps),
    ] {
        // The first bit says that all sets of the kind are in this record.
        record.push(0x80 | what);
        record.extend_from_slice(&u16::try_from(sets.len()).ok()?.to_be_bytes());
        for set in sets {
            record.extend_from_slice(&u16::try_from(set.len()).ok()?.to_be_bytes());
            record.extend_from_slice(set);
        }
    }
    Some(record)
}
