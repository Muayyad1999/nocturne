//! JPEG: the size of a file, and whole files out of packets.
//!
//! In a stream a picture travels without its head (RFC 2435): its size, its
//! kind and its quality are a few numbers in every packet, and whoever
//! receives it writes the head anew. Pictures too large for those numbers
//! bring theirs along in an extension of ONVIF's (Streaming Specification,
//! 5.1.4).

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;

use crate::error::Error;
use crate::media::{Codec, Description, Kind, MAX_UNIT};
use crate::rtp::Packet;
use crate::unpack::Frame;

/// The size of the picture in a JPEG file, across and down, read from its
/// head. `None` when there is none to be found: then it is no JPEG file, or
/// none that can be shown.
///
/// Whoever gives a file to a decoder asks this first and compares the product
/// with [`MAX_POINTS`](crate::MAX_POINTS): a file of a hundred bytes can claim
/// a picture of four gigabytes.
pub fn size(file: &[u8]) -> Option<(u32, u32)> {
    let mut size = None;
    for (marker, segment) in segments(file.strip_prefix(&[0xff, SOI])?) {
        if is_frame(marker) {
            size = frame_size(segment);
        }
        if marker == SOS {
            break;
        }
    }
    size
}

const SOI: u8 = 0xd8;
const EOI: u8 = 0xd9;
const DQT: u8 = 0xdb;
const DHT: u8 = 0xc4;
const DRI: u8 = 0xdd;
const SOS: u8 = 0xda;
const APP0: u8 = 0xe0;

/// Beginning of frame, of any of the ways a JPEG can be coded.
fn is_frame(marker: u8) -> bool {
    matches!(marker, 0xc0..=0xcf) && !matches!(marker, DHT | 0xc8 | 0xcc)
}

fn frame_size(segment: &[u8]) -> Option<(u32, u32)> {
    let side = |at: usize| Some(u32::from(be16(segment.get(at..at + 2)?)));
    let (down, across) = (side(1)?, side(3)?);
    (across > 0 && down > 0).then_some((across, down))
}

fn be16(two: &[u8]) -> u16 {
    u16::from_be_bytes([two[0], two[1]])
}

/// The marker segments of a head, each with what follows its length. Ends
/// after the first beginning of a scan, or where nothing makes sense any more.
fn segments(mut head: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut over = false;
    std::iter::from_fn(move || {
        while !over {
            // Any number of 0xFF may stand before a marker.
            let filled = head.iter().take_while(|&&byte| byte == 0xff).count();
            let marker = *head.get(filled)?;
            if filled == 0 || marker == 0 {
                return None;
            }
            head = &head[filled + 1..];
            // These stand alone.
            if matches!(marker, 0x01 | 0xd0..=EOI) {
                continue;
            }
            let length = usize::from(be16(head.get(..2)?));
            let segment = head.get(2..length)?;
            head = &head[length..];
            over = marker == SOS;
            return Some((marker, segment));
        }
        None
    })
}

/// What there is to say about a picture that is a file of its own.
pub(crate) fn describe((width, height): (u32, u32)) -> Description {
    Description {
        epoch: 1,
        codec: Codec::Jpeg,
        name: "jpeg".to_owned(),
        record: Bytes::new(),
        own_record: Bytes::new(),
        width,
        height,
        fps: None,
        rate: 0,
        channels: 0,
        reordered: false,
    }
}

/// Puts JPEG files together out of packets.
#[derive(Default)]
pub(crate) struct Unpacker {
    open: Option<Open>,
    /// Tables sent once for a quality between 128 and 254, which hold until
    /// others are sent for it.
    qualities: BTreeMap<u8, Vec<Table>>,
    /// The head of the picture before, for the parts a camera leaves out
    /// because they have not changed.
    before: Head,
    missing: Option<u32>,
    description: Option<Arc<Description>>,
    pub(crate) dropped: u64,
}

/// A table of quantisers as the file holds it: its number and width in one
/// byte, then 64 values.
type Table = Vec<u8>;

/// The parts of a head that can come from the picture before.
#[derive(Clone, Default)]
struct Head {
    quantisers: BTreeMap<u8, Table>,
    huffman: BTreeMap<u8, Vec<u8>>,
    frame: Option<(u8, Vec<u8>)>,
}

struct Open {
    ticks: u32,
    /// What the numbers in the first packet say.
    kind: u8,
    quality: u8,
    size: (u8, u8),
    restart: Option<u16>,
    tables: Vec<Table>,
    /// Marker segments that came in the extension; `None` without one.
    brought: Option<Vec<u8>>,
    scan: Vec<u8>,
    broken: bool,
}

impl Unpacker {
    pub(crate) fn packet(
        &mut self,
        packet: &Packet<'_>,
        missing: Option<u32>,
        out: &mut Vec<Frame>,
    ) -> Result<(), Error> {
        if let Some(missing) = missing {
            if self.description.is_some() {
                self.missing = Some(self.missing.unwrap_or(0).saturating_add(missing));
            }
            if let Some(open) = &mut self.open {
                open.broken = true;
            }
        }
        if self
            .open
            .as_ref()
            .is_some_and(|open| open.ticks != packet.timestamp)
        {
            self.end(out)?;
        }
        self.piece(packet);
        if packet.marker {
            self.end(out)?;
        }
        Ok(())
    }

    pub(crate) fn anew(&mut self) {
        self.open = None;
        self.missing = None;
    }

    fn piece(&mut self, packet: &Packet<'_>) {
        let brought = packet.jpeg_head();
        let head = packet.payload.get(..8);
        if self.open.is_none() {
            // Offset 0 begins a picture; an extension with the first id too.
            let begins = brought.is_some_and(|(first, _)| first)
                || head.is_some_and(|head| head[1..4] == [0; 3]);
            let fields = head.unwrap_or(&[0; 8]);
            self.open = Some(Open {
                ticks: packet.timestamp,
                kind: fields[4],
                quality: fields[5],
                size: (fields[6], fields[7]),
                restart: None,
                tables: Vec::new(),
                brought: brought.map(|_| Vec::new()),
                scan: Vec::new(),
                broken: !begins || head.is_none(),
            });
        }
        let Some(open) = &mut self.open else { return };
        if let (Some(all), Some((_, more))) = (&mut open.brought, brought) {
            // Once scan data has come, an extension can hold nothing but filling.
            if open.scan.is_empty() && all.len() + more.len() <= MAX_UNIT {
                all.extend_from_slice(more);
            }
        }
        let Some(head) = head else { return };
        let mut rest = &packet.payload[8..];
        if head[4] & 0xc0 == 0x40 {
            let Some((restart, after)) = rest.split_first_chunk::<4>() else {
                open.broken = true;
                return;
            };
            open.restart = Some(be16(restart));
            rest = after;
        }
        let offset = usize::from(head[1]) << 16 | usize::from(be16(&head[2..4]));
        if offset == 0 && head[5] >= 128 && open.scan.is_empty() {
            let Some((tables, after)) = tables(rest) else {
                open.broken = true;
                return;
            };
            open.tables = tables;
            rest = after;
        }
        if open.scan.len() + rest.len() > MAX_UNIT {
            open.broken = true;
            open.scan.clear();
            return;
        }
        open.scan.extend_from_slice(rest);
    }

    /// The picture is complete, or as complete as it gets.
    pub(crate) fn end(&mut self, out: &mut Vec<Frame>) -> Result<(), Error> {
        let Some(open) = self.open.take() else {
            return Ok(());
        };
        let whole = (!open.broken && !open.scan.is_empty())
            .then(|| self.file(&open))
            .flatten();
        let Some((file, (width, height))) = whole else {
            self.dropped += 1;
            // Said also where no packet was lost.
            if self.description.is_some() {
                self.missing.get_or_insert(0);
            }
            return Ok(());
        };
        let description = Description {
            epoch: self.description.as_ref().map_or(1, |old| old.epoch + 1),
            ..describe((width, height))
        };
        if description.too_large() {
            return Err(Error::TooLarge { width, height });
        }
        let same = self
            .description
            .as_ref()
            .is_some_and(|old| (old.width, old.height) == (width, height));
        let description = (!same).then(|| {
            let new = Arc::new(description);
            self.description = Some(new.clone());
            new
        });
        out.push(Frame {
            kind: Kind::Key,
            ticks: open.ticks,
            gap_before: self.missing.take(),
            description,
            body: Bytes::from(file),
        });
        Ok(())
    }

    /// Writes the whole file, and says how large its picture is.
    fn file(&mut self, open: &Open) -> Option<(Vec<u8>, (u32, u32))> {
        let mut head = Head::default();
        // The numbers of the packets first …
        let tables = match open.quality {
            0 => None,
            1..=127 => Some(standard_tables(open.quality)),
            // 255 brings its tables with every picture.
            255 => Some(open.tables.clone()).filter(|tables| !tables.is_empty()),
            quality => {
                if !open.tables.is_empty() {
                    self.qualities.insert(quality, open.tables.clone());
                }
                self.qualities.get(&quality).cloned()
            }
        };
        if let Some(tables) = tables {
            for table in tables {
                head.quantisers.insert(table[0] & 15, table);
            }
        }
        let mut restart = open.restart.filter(|&every| every > 0);
        let mut scan_head = None;
        let mut jfif = None;
        let mut before = Head::default();
        // … then what the extension says, which takes precedence.
        if let Some(brought) = &open.brought {
            before = self.before.clone();
            for (marker, segment) in segments(brought) {
                match marker {
                    DQT => each_table(segment, |number, table| {
                        head.quantisers.insert(number, table.to_vec());
                    }),
                    DHT => each_huffman(segment, |number, table| {
                        head.huffman.insert(number, table.to_vec());
                    }),
                    DRI => restart = segment.get(..2).map(be16).filter(|&every| every > 0),
                    SOS => scan_head = Some(segment.to_vec()),
                    APP0 => jfif = Some(segment.to_vec()),
                    _ if is_frame(marker) => head.frame = Some((marker, segment.to_vec())),
                    _ => {}
                }
            }
        }
        for (number, table) in before.quantisers {
            head.quantisers.entry(number).or_insert(table);
        }
        for (number, table) in before.huffman.into_iter().chain(standard_huffman()) {
            head.huffman.entry(number).or_insert(table);
        }
        if head.frame.is_none() {
            head.frame = match open.size {
                (0, 0) => before.frame,
                (0, _) | (_, 0) => None,
                (across, down) => Some((0xc0, frame(open.kind, across, down)?)),
            };
        }
        let (marker, frame) = head.frame.clone()?;
        let size = frame_size(&frame)?;
        let scan_head = match scan_head {
            Some(head) => head,
            None => scan(&frame)?,
        };
        if head.quantisers.is_empty() {
            return None;
        }

        let mut file = vec![0xff, SOI];
        let mut put = |marker: u8, parts: &[&[u8]]| {
            let length = 2 + parts.iter().map(|part| part.len()).sum::<usize>();
            file.extend_from_slice(&[0xff, marker]);
            // Every part came out of a segment, or is one of ours: below 64 KiB.
            file.extend_from_slice(&(length as u16).to_be_bytes());
            parts.iter().for_each(|part| file.extend_from_slice(part));
        };
        put(APP0, &[jfif.as_deref().unwrap_or(JFIF)]);
        for table in head.quantisers.values() {
            put(DQT, &[table]);
        }
        put(marker, &[&frame]);
        for table in head.huffman.values() {
            put(DHT, &[table]);
        }
        if let Some(every) = restart {
            put(DRI, &[&every.to_be_bytes()]);
        }
        put(SOS, &[&scan_head]);
        file.extend_from_slice(&open.scan);
        // The end marker is not always sent. Bytes behind it mean nothing.
        if !file.ends_with(&[0xff, EOI]) {
            file.extend_from_slice(&[0xff, EOI]);
        }
        self.before = head;
        Some((file, size))
    }
}

/// Version 1.1, square points.
const JFIF: &[u8] = b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";

/// The tables behind the head of a first packet (3.1.8), as a file holds
/// them, and what follows.
fn tables(rest: &[u8]) -> Option<(Vec<Table>, &[u8])> {
    let (&[_, precision, high, low], rest) = rest.split_first_chunk::<4>()?;
    let length = usize::from(u16::from_be_bytes([high, low]));
    let mut data = rest.get(..length)?;
    let mut tables = Vec::new();
    // Two are used, four can be named.
    for number in 0..4 {
        if data.is_empty() {
            break;
        }
        let wide = precision >> number & 1;
        let size = if wide == 1 { 128 } else { 64 };
        let mut table = vec![wide << 4 | number];
        table.extend_from_slice(data.get(..size)?);
        data = &data[size..];
        tables.push(table);
    }
    Some((tables, &rest[length..]))
}

fn each_table(mut segment: &[u8], mut found: impl FnMut(u8, &[u8])) {
    while let Some(&head) = segment.first() {
        let size = if head >> 4 == 0 { 65 } else { 129 };
        let Some(table) = segment.get(..size) else {
            return;
        };
        found(head & 15, table);
        segment = &segment[size..];
    }
}

fn each_huffman(mut segment: &[u8], mut found: impl FnMut(u8, &[u8])) {
    while segment.len() >= 17 {
        let symbols: usize = segment[1..17].iter().map(|&count| usize::from(count)).sum();
        let Some(table) = segment.get(..17 + symbols) else {
            return;
        };
        found(segment[0], table);
        segment = &segment[17 + symbols..];
    }
}

/// The beginning of the frame for the two kinds of RFC 2435 (4.1): colour at
/// half the width, or at half of both sides.
fn frame(kind: u8, across: u8, down: u8) -> Option<Vec<u8>> {
    let sampling = match kind & 0x3f {
        0 => 0x21,
        1 => 0x22,
        _ => return None,
    };
    let [down_high, down_low] = (u16::from(down) * 8).to_be_bytes();
    let [across_high, across_low] = (u16::from(across) * 8).to_be_bytes();
    Some(vec![
        8,
        down_high,
        down_low,
        across_high,
        across_low,
        3,
        1,
        sampling,
        0,
        2,
        0x11,
        1,
        3,
        0x11,
        1,
    ])
}

/// The beginning of the scan that fits a frame: the first component with the
/// tables 0, the others with 1.
fn scan(frame: &[u8]) -> Option<Vec<u8>> {
    let count = *frame.get(5)?;
    let mut scan = vec![count];
    for component in 0..usize::from(count) {
        scan.push(*frame.get(6 + 3 * component)?);
        scan.push(if component == 0 { 0x00 } else { 0x11 });
    }
    scan.extend_from_slice(&[0, 63, 0]);
    Some(scan)
}

/// The two tables of a quality from 1 to 99 (4.2 and appendix A).
fn standard_tables(quality: u8) -> Vec<Table> {
    let quality = u32::from(quality.clamp(1, 99));
    let scale = if quality < 50 {
        5000 / quality
    } else {
        200 - quality * 2
    };
    [&LUMINANCE, &CHROMINANCE]
        .into_iter()
        .zip(0..)
        .map(|(values, number)| {
            let mut table = vec![number];
            // A file holds them in zigzag order; the appendix prints them,
            // like the standard's annex K, line by line.
            table.extend(ZIGZAG.iter().map(|&at| {
                let value = (u32::from(values[usize::from(at)]) * scale + 50) / 100;
                value.clamp(1, 255) as u8
            }));
            table
        })
        .collect()
}

/// ITU-T T.81, table K.1.
const LUMINANCE: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// Table K.2.
const CHROMINANCE: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

/// Figure A.6: where the values stand that a file lists one after the other.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// The four Huffman tables of annex K.3, which every stream of RFC 2435 uses.
pub(crate) fn standard_huffman() -> [(u8, Vec<u8>); 4] {
    let table = |number: u8, lengths: &[u8; 16], symbols: &[u8]| {
        let mut table = vec![number];
        table.extend_from_slice(lengths);
        table.extend_from_slice(symbols);
        (number, table)
    };
    let steady: Vec<u8> = (0..12).collect();
    [
        table(0x00, &LUMINANCE_DC, &steady),
        table(0x10, &LUMINANCE_AC.0, &LUMINANCE_AC.1),
        table(0x01, &CHROMINANCE_DC, &steady),
        table(0x11, &CHROMINANCE_AC.0, &CHROMINANCE_AC.1),
    ]
}

/// How many codes there are of each length from 1 to 16, for the average of a
/// block (tables K.3 and K.4). The symbols are 0 to 11 in both.
pub(crate) const LUMINANCE_DC: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
pub(crate) const CHROMINANCE_DC: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];

/// The same for everything else in a block (tables K.5 and K.6), with the
/// symbols.
const LUMINANCE_AC: ([u8; 16], [u8; 162]) = (
    [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
    [
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61,
        0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52,
        0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25,
        0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45,
        0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64,
        0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83,
        0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99,
        0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6,
        0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3,
        0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8,
        0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
);
const CHROMINANCE_AC: ([u8; 16], [u8; 162]) = (
    [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77],
    [
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61,
        0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33,
        0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18,
        0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44,
        0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63,
        0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a,
        0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97,
        0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4,
        0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca,
        0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7,
        0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
);

#[cfg(test)]
mod tests {
    use super::*;

    /// The segments with this marker in the file made of one packet.
    fn with(marker: u8, kind: u8, more: &[u8]) -> Vec<Vec<u8>> {
        let payload = [&[0, 0, 0, 0, kind, 50, 40, 24], more, b"scan"].concat();
        let bytes = crate::testkit::packet(26, 0, 0, &payload);
        let (mut unpacker, mut out) = (Unpacker::default(), Vec::new());
        unpacker
            .packet(&Packet::read(&bytes).unwrap(), None, &mut out)
            .unwrap();
        let file = &out[0].body;
        assert!(file.ends_with(b"scan\xff\xd9"), "{file:?}");
        assert_eq!(size(file), Some((320, 192)));
        segments(&file[2..])
            .filter(|(found, _)| *found == marker)
            .map(|(_, segment)| segment.to_vec())
            .collect()
    }

    /// The second says that its tables come with it, and brings none.
    #[test]
    fn a_picture_that_cannot_be_put_together_is_said_to_be_missing() {
        let (mut unpacker, mut out) = (Unpacker::default(), Vec::new());
        for (number, quality) in [(0, 50), (1, 255), (2, 50), (3, 50)] {
            let payload = [&[0, 0, 0, 0, 1, quality, 40, 24][..], &[0; 4], b"scan"].concat();
            let bytes = crate::testkit::packet(26, number, number.into(), &payload);
            let packet = Packet::read(&bytes).unwrap();
            unpacker.packet(&packet, None, &mut out).unwrap();
        }
        let gaps: Vec<_> = out.iter().map(|f| (f.ticks, f.gap_before)).collect();
        assert_eq!(gaps, [(0, None), (2, Some(0)), (3, None)]);
        assert_eq!(unpacker.dropped, 1);
    }

    /// RFC 2435, 3.1.7: the kinds from 64 on say after how many blocks the
    /// decoder begins anew. It reads noise behind the first such mark if the
    /// file does not say it too.
    #[test]
    fn where_a_picture_begins_anew_stands_in_its_file() {
        let none: [Vec<u8>; 0] = [];
        assert_eq!(with(DRI, 1, &[]), none);
        assert_eq!(with(DRI, 65, &[0, 20, 0xff, 0xff]), [[0, 20]]);
        // "Never" is what no such segment says.
        assert_eq!(with(DRI, 65, &[0, 0, 0xff, 0xff]), none);
    }
}
