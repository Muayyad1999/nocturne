//! JPEG without an encoder: blocks of one brightness each, which is all a
//! painted picture has, are one number each in a JPEG file.
//!
//! Every sample arrives exactly as it was painted: the only quantiser that is
//! used is 8, and eight times the brightness is the number that stands for a
//! block of one brightness (ITU-T T.81, A.3.3).

use bytes::Bytes;

use super::picture::{Moment, Scene};
use crate::jpeg::{CHROMINANCE_DC, LUMINANCE_DC};

/// The two tables of quantisers, alike: 8 for the brightness of a block, 1 for
/// everything finer, which never occurs. In the order of a file.
pub(crate) const TABLES: [u8; 128] = {
    let mut tables = [1; 128];
    tables[0] = 8;
    tables[64] = 8;
    tables
};

/// The compressed part of a picture: what travels in a stream, while the head
/// is written anew by whoever receives it.
pub(crate) fn scan(scene: &Scene, moment: &Moment) -> Bytes {
    let painting = scene.paint(moment);
    let (across, down) = scene.blocks();
    let luminance = codes(&LUMINANCE_DC);
    let chrominance = codes(&CHROMINANCE_DC);
    let mut out = Scan::default();
    // Each is written as the step from the one before.
    let (mut light, mut blue, mut red) = (0, 0, 0);
    for y in 0..down {
        for x in 0..across {
            let block = painting.block(x, y);
            for value in block.luma {
                // "Nothing finer" is the code 1010 of table K.5 …
                out.block(&luminance, &mut light, value, (0b1010, 4));
            }
            // … and 00 of table K.6.
            out.block(&chrominance, &mut blue, block.chroma.0, (0, 2));
            out.block(&chrominance, &mut red, block.chroma.1, (0, 2));
        }
    }
    out.end()
}

/// The whole file: what a camera answers when it is asked for a still.
pub fn still(scene: &Scene, moment: &Moment) -> Vec<u8> {
    let mut file = vec![0xff, 0xd8];
    for number in 0..2_u8 {
        file.extend_from_slice(&[0xff, 0xdb, 0, 67, number]);
        file.extend_from_slice(&TABLES[usize::from(number) * 64..][..64]);
    }
    file.extend_from_slice(&[0xff, 0xc0]);
    let frame = frame(scene.width(), scene.height());
    file.extend_from_slice(&(frame.len() as u16 + 2).to_be_bytes());
    file.extend_from_slice(&frame);
    for (number, table) in crate::jpeg::standard_huffman() {
        file.extend_from_slice(&[0xff, 0xc4]);
        file.extend_from_slice(&(table.len() as u16 + 2).to_be_bytes());
        debug_assert_eq!(table[0], number);
        file.extend_from_slice(&table);
    }
    file.extend_from_slice(&[0xff, 0xda, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
    file.extend_from_slice(&scan(scene, moment));
    file.extend_from_slice(&[0xff, 0xd9]);
    file
}

/// The beginning of the frame, without its marker and length: sizes, and three
/// components with colour at half of both sides.
pub(crate) fn frame(width: u32, height: u32) -> Vec<u8> {
    let mut frame = vec![8];
    frame.extend_from_slice(&(height as u16).to_be_bytes());
    frame.extend_from_slice(&(width as u16).to_be_bytes());
    frame.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    frame
}

/// The codes of a table, by symbol: counted up within a length, doubled from
/// one length to the next (T.81, C.2). The symbols here are 0, 1, 2 …
fn codes(lengths: &[u8; 16]) -> Vec<(u32, u32)> {
    let (mut code, mut all) = (0, Vec::new());
    for (&count, length) in lengths.iter().zip(1..) {
        for _ in 0..count {
            all.push((code, length));
            code += 1;
        }
        code <<= 1;
    }
    all
}

#[derive(Default)]
struct Scan {
    out: Vec<u8>,
    held: u32,
    count: u32,
}

impl Scan {
    fn block(
        &mut self,
        codes: &[(u32, u32)],
        before: &mut i32,
        value: u8,
        nothing_finer: (u32, u32),
    ) {
        let value = i32::from(value) - 128;
        let step = value - std::mem::replace(before, value);
        // How many bits the step needs, then those bits; a negative one is
        // written as one less (T.81, F.1.2.1).
        let size = 32 - step.unsigned_abs().leading_zeros();
        let (code, length) = codes[size as usize];
        self.bits(code, length);
        let bits = if step < 0 { step - 1 } else { step };
        self.bits(bits as u32 & ((1 << size) - 1), size);
        self.bits(nothing_finer.0, nothing_finer.1);
    }

    fn bits(&mut self, bits: u32, count: u32) {
        self.held = self.held << count | bits;
        self.count += count;
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.held >> self.count) as u8;
            self.out.push(byte);
            if byte == 0xff {
                // So that no picture data looks like a marker.
                self.out.push(0);
            }
        }
    }

    fn end(mut self) -> Bytes {
        self.bits(0x7f, 7);
        self.out.into()
    }
}
