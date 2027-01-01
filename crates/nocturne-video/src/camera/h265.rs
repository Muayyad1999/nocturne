//! H.265 without an encoder: the same pictures as in H.264, whole ones of raw
//! blocks (`pcm_flag`) and later ones that say "as before" (`cu_skip_flag`)
//! but where something changed.
//!
//! H.265 has no way around its arithmetic coder, so the few decisions a block
//! needs go through one here, written after clause 9.3 of ITU-T H.265.

use bytes::Bytes;

use super::picture::{Moment, Painting, Scene};
use crate::bits::{BitWriter, with_emulation};

/// Writes one stream.
#[derive(Clone, Debug)]
pub struct Writer {
    scene: Scene,
    fps: u32,
    /// Pictures the stream announces to send out of order, though it never
    /// does: some cameras do.
    announced: u32,
    before: Option<Painting>,
    since_key: u32,
}

impl Writer {
    /// A stream of `scene` at `fps` pictures a second.
    pub fn new(scene: Scene, fps: u32) -> Self {
        Self {
            scene,
            fps,
            announced: 0,
            before: None,
            since_key: 0,
        }
    }

    /// Lets the stream announce that up to `pictures` come out of order.
    pub fn announcing(mut self, pictures: u32) -> Self {
        self.announced = pictures;
        self
    }

    /// From the next picture on, which has to be a whole one, another size.
    pub fn film(&mut self, scene: Scene) {
        self.scene = scene;
        self.before = None;
    }

    /// The three parameter sets, for the announcement of the stream.
    pub fn sets(&self) -> [Bytes; 3] {
        [self.video_set(), self.sequence_set(), picture_set()]
    }

    /// A picture that stands by itself: the sets and the picture.
    pub fn key(&mut self, moment: &Moment) -> Vec<Bytes> {
        self.since_key = 0;
        let painting = self.scene.paint(moment);
        let mut units = self.sets().to_vec();
        units.push(self.slice(&painting, None));
        self.before = Some(painting);
        units
    }

    /// A picture that says what changed since the one before. A whole one
    /// where there is none before.
    pub fn next(&mut self, moment: &Moment) -> Vec<Bytes> {
        let Some(before) = self.before.take() else {
            return self.key(moment);
        };
        self.since_key += 1;
        let painting = self.scene.paint(moment);
        let slice = self.slice(&painting, Some(&before));
        self.before = Some(painting);
        vec![slice]
    }

    fn video_set(&self) -> Bytes {
        let mut w = BitWriter::new();
        w.bits(0x4001, 16);
        w.bits(0, 4);
        w.bits(3, 2);
        w.bits(0, 6);
        w.bits(0, 3);
        w.flag(true);
        w.bits(0xffff, 16);
        self.profile(&mut w);
        w.flag(true);
        w.ue(1 + self.announced);
        w.ue(self.announced);
        w.ue(0);
        w.bits(0, 6);
        w.ue(0);
        w.flag(false);
        w.flag(false);
        Bytes::from(with_emulation(&w.finish()))
    }

    /// Main profile, main tier.
    fn profile(&self, w: &mut BitWriter) {
        let (across, down) = self.scene.blocks();
        w.bits(1, 8);
        w.bits(0x6000_0000, 32);
        w.bits(0b1011, 4); // progressive, not interlaced, whole pictures only
        w.bits(0, 32);
        w.bits(0, 12);
        w.bits(level(across * down * 256), 8);
    }

    fn sequence_set(&self) -> Bytes {
        let (across, down) = self.scene.blocks();
        let mut w = BitWriter::new();
        w.bits(0x4201, 16);
        w.bits(0, 4);
        w.bits(0, 3);
        w.flag(true);
        self.profile(&mut w);
        w.ue(0);
        w.ue(1);
        w.ue(across * 16);
        w.ue(down * 16);
        let over = (
            (across * 16 - self.scene.width()) / 2,
            (down * 16 - self.scene.height()) / 2,
        );
        w.flag(over != (0, 0));
        if over != (0, 0) {
            w.ue(0);
            w.ue(over.0);
            w.ue(0);
            w.ue(over.1);
        }
        w.ue(0);
        w.ue(0);
        w.ue(4); // the place in the order in 8 bits
        w.flag(true);
        w.ue(1 + self.announced);
        w.ue(self.announced);
        w.ue(0);
        // The smallest block is 16 × 16 and so is the largest: whether one is
        // split never has to be said.
        w.ue(1);
        w.ue(0);
        w.ue(0);
        w.ue(2);
        w.ue(0);
        w.ue(0);
        w.bits(0, 3);
        w.flag(true); // raw blocks: 8 bits, 16 × 16 only, not smoothed
        w.bits(7, 4);
        w.bits(7, 4);
        w.ue(1);
        w.ue(0);
        w.flag(true);
        w.ue(1); // one way to lean on others: on the picture before
        w.ue(1);
        w.ue(0);
        w.ue(0);
        w.flag(true);
        w.bits(0, 3);
        w.flag(true); // usability: only the timing
        w.bits(0, 8);
        w.flag(true);
        w.bits(1, 32);
        w.bits(self.fps, 32);
        w.bits(0, 4);
        Bytes::from(with_emulation(&w.finish()))
    }

    fn slice(&self, painting: &Painting, before: Option<&Painting>) -> Bytes {
        let mut w = BitWriter::new();
        // An IDR picture without leading ones (19), or an ordinary one (1).
        w.bits(if before.is_none() { 0x2601 } else { 0x0201 }, 16);
        w.flag(true);
        if before.is_none() {
            w.flag(false);
        }
        w.ue(0);
        w.ue(if before.is_none() { 2 } else { 1 });
        if before.is_some() {
            w.bits(self.since_key % 256, 8);
            w.flag(true);
            w.flag(false);
            w.ue(4); // one candidate to copy motion from, so which is not said
        }
        w.ue(0);
        // The one and the zeros that end the header. Whether edges between
        // slices are smoothed is not said: the picture set forbids it.
        w.flag(true);
        w.zeros_to_byte();

        let (across, down) = self.scene.blocks();
        let mut coder = Coder::new(w, before.is_none());
        // Whether the block above each column was unchanged, and the one before.
        let mut above = vec![false; across as usize];
        for y in 0..down {
            let mut left = false;
            for x in 0..across {
                let block = painting.block(x, y);
                let same = before.is_some_and(|before| before.block(x, y) == block);
                if before.is_some() {
                    let above = &mut above[x as usize];
                    coder.bin(usize::from(left) + usize::from(*above), same);
                    (left, *above) = (same, same);
                }
                if !same {
                    if before.is_some() {
                        coder.bin(Coder::MODE, true);
                    }
                    coder.bin(Coder::PARTS, true);
                    coder.last(true); // raw samples follow
                    coder.raw(&block.samples());
                }
                coder.last(x == across - 1 && y == down - 1);
            }
        }
        Bytes::from(with_emulation(&coder.finish()))
    }
}

fn picture_set() -> Bytes {
    let mut w = BitWriter::new();
    w.bits(0x4401, 16);
    w.ue(0);
    w.ue(0);
    w.bits(0, 7);
    w.ue(0);
    w.ue(0);
    w.ue(0);
    w.bits(0, 3);
    w.ue(0);
    w.ue(0);
    w.bits(0, 7);
    w.flag(true); // how edges are smoothed is said here: not at all
    w.flag(false);
    w.flag(true);
    w.bits(0, 2);
    w.ue(0);
    w.bits(0, 2);
    Bytes::from(with_emulation(&w.finish()))
}

/// The lowest level whose limit on points (table A.8) a picture keeps.
fn level(points: u32) -> u32 {
    match points {
        0..=983_040 => 93,
        983_041..=2_228_224 => 120,
        2_228_225..=8_912_896 => 150,
        _ => 180,
    }
}

/// The arithmetic coder of clause 9.3, seen from the writing side
/// (9.3.4.4 describes it for information).
struct Coder {
    w: BitWriter,
    low: u32,
    range: u32,
    first: bool,
    outstanding: u32,
    /// State and more probable value of the five decisions.
    contexts: [(usize, bool); 5],
}

impl Coder {
    /// "Unchanged" has the contexts 0 to 2, by how many neighbours are.
    const MODE: usize = 3;
    const PARTS: usize = 4;

    fn new(w: BitWriter, key: bool) -> Self {
        // Tables 9-8 to 9-37: the values a decision begins with, for a whole
        // picture and for one that leans on others.
        let starts = [197, 185, 201, 149, if key { 184 } else { 154 }];
        Self {
            w,
            low: 0,
            range: 510,
            first: true,
            outstanding: 0,
            contexts: starts.map(start),
        }
    }

    fn put(&mut self, bit: bool) {
        if self.first {
            self.first = false;
        } else {
            self.w.flag(bit);
        }
        for _ in 0..std::mem::take(&mut self.outstanding) {
            self.w.flag(!bit);
        }
    }

    fn renormalise(&mut self) {
        while self.range < 256 {
            if self.low < 256 {
                self.put(false);
            } else if self.low >= 512 {
                self.low -= 512;
                self.put(true);
            } else {
                self.low -= 256;
                self.outstanding += 1;
            }
            self.range <<= 1;
            self.low <<= 1;
        }
    }

    fn bin(&mut self, context: usize, bit: bool) {
        let (state, probable) = &mut self.contexts[context];
        let less = u32::from(LESS_PROBABLE[*state][(self.range >> 6 & 3) as usize]);
        self.range -= less;
        if bit == *probable {
            *state = (*state + 1).min(62);
        } else {
            self.low += self.range;
            self.range = less;
            if *state == 0 {
                *probable = !*probable;
            }
            *state = usize::from(AFTER_LESS_PROBABLE[*state]);
        }
        self.renormalise();
    }

    /// The decision that ends something: a slice, or the coder before raw
    /// samples.
    fn last(&mut self, bit: bool) {
        self.range -= 2;
        if bit {
            self.low += self.range;
            self.range = 2;
            self.renormalise();
            self.put(self.low >> 9 & 1 == 1);
            // The last bit is the one that ends a unit, or the last before
            // the raw samples' zero bits.
            self.w.bits(self.low >> 7 & 3 | 1, 2);
        } else {
            self.renormalise();
        }
    }

    fn raw(&mut self, samples: &[u8]) {
        self.w.zeros_to_byte();
        self.w.bytes(samples);
        // The coder begins anew behind them; what it learned stays.
        self.low = 0;
        self.range = 510;
        self.first = true;
        self.outstanding = 0;
    }

    fn finish(self) -> Vec<u8> {
        self.w.into_bytes()
    }
}

/// The state a decision begins in, from its table's value (9.3.2.2), at the
/// quantiser 26 that the picture set names.
fn start(value: i32) -> (usize, bool) {
    let slope = (value >> 4) * 5 - 45;
    let offset = ((value & 15) << 3) - 16;
    let state = (((slope * 26) >> 4) + offset).clamp(1, 126);
    if state > 63 {
        (state as usize - 64, true)
    } else {
        (63 - state as usize, false)
    }
}

/// Table 9-46: the width of the less probable value, by state and range.
pub(super) const LESS_PROBABLE: [[u8; 4]; 64] = [
    [128, 176, 208, 240],
    [128, 167, 197, 227],
    [128, 158, 187, 216],
    [123, 150, 178, 205],
    [116, 142, 169, 195],
    [111, 135, 160, 185],
    [105, 128, 152, 175],
    [100, 122, 144, 166],
    [95, 116, 137, 158],
    [90, 110, 130, 150],
    [85, 104, 123, 142],
    [81, 99, 117, 135],
    [77, 94, 111, 128],
    [73, 89, 105, 122],
    [69, 85, 100, 116],
    [66, 80, 95, 110],
    [62, 76, 90, 104],
    [59, 72, 86, 99],
    [56, 69, 81, 94],
    [53, 65, 77, 89],
    [51, 62, 73, 85],
    [48, 59, 69, 80],
    [46, 56, 66, 76],
    [43, 53, 63, 72],
    [41, 50, 59, 69],
    [39, 48, 56, 65],
    [37, 45, 54, 62],
    [35, 43, 51, 59],
    [33, 41, 48, 56],
    [32, 39, 46, 53],
    [30, 37, 43, 50],
    [29, 35, 41, 48],
    [27, 33, 39, 45],
    [26, 31, 37, 43],
    [24, 30, 35, 41],
    [23, 28, 33, 39],
    [22, 27, 32, 37],
    [21, 26, 30, 35],
    [20, 24, 29, 33],
    [19, 23, 27, 31],
    [18, 22, 26, 30],
    [17, 21, 25, 28],
    [16, 20, 23, 27],
    [15, 19, 22, 25],
    [14, 18, 21, 24],
    [14, 17, 20, 23],
    [13, 16, 19, 22],
    [12, 15, 18, 21],
    [12, 14, 17, 20],
    [11, 14, 16, 19],
    [11, 13, 15, 18],
    [10, 12, 15, 17],
    [10, 12, 14, 16],
    [9, 11, 13, 15],
    [9, 11, 12, 14],
    [8, 10, 12, 14],
    [8, 9, 11, 13],
    [7, 9, 11, 12],
    [7, 9, 10, 12],
    [7, 8, 10, 11],
    [6, 8, 9, 11],
    [6, 7, 9, 10],
    [6, 7, 8, 9],
    [2, 2, 2, 2],
];

/// Table 9-47: the state after the less probable value came.
pub(super) const AFTER_LESS_PROBABLE: [u8; 64] = [
    0, 0, 1, 2, 2, 4, 4, 5, 6, 7, 8, 9, 9, 11, 11, 12, 13, 13, 15, 15, 16, 16, 18, 18, 19, 19, 21,
    21, 22, 22, 23, 24, 24, 25, 26, 26, 27, 27, 28, 29, 29, 30, 30, 30, 31, 32, 32, 33, 33, 33, 34,
    34, 35, 35, 35, 36, 36, 36, 37, 37, 37, 38, 38, 63,
];
