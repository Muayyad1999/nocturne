//! A reader for exactly the streams the two writers beside it make, written
//! from the decoding side of the standards. It takes nothing on trust: a
//! field with another value than a legal stream of ours has is a panic. With
//! it the streams are proven on every machine; where ffmpeg is installed,
//! that is the second and independent judge.

use crate::bits::{BitReader, without_emulation};

/// A decoded picture, cropped as the stream says.
pub(crate) struct Shown {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) luma: Vec<u8>,
    /// Its place in the order of showing since the last key picture.
    pub(crate) order: u32,
    pub(crate) key: bool,
}

/// Blocks of 16 × 16, each its 384 samples.
#[derive(Clone, Default)]
struct Blocks {
    across: u32,
    down: u32,
    samples: Vec<Vec<u8>>,
}

impl Blocks {
    fn show(&self, (width, height): (u32, u32), order: u32, key: bool) -> Shown {
        assert!(self.samples.iter().all(|block| block.len() == 384));
        let luma = (0..height * width)
            .map(|at| {
                let (x, y) = (at % width, at / width);
                let block = &self.samples[(y / 16 * self.across + x / 16) as usize];
                block[(y % 16 * 16 + x % 16) as usize]
            })
            .collect();
        Shown {
            width,
            height,
            luma,
            order,
            key,
        }
    }
}

fn must(r: &mut BitReader<'_>, count: u32, value: u32, what: &str) {
    assert_eq!(r.bits(count), Some(value), "{what}");
}

fn must_ue(r: &mut BitReader<'_>, value: u32, what: &str) {
    assert_eq!(r.ue(), Some(value), "{what}");
}

/// Whether more than the one bit and the zeros that end a unit follows.
fn more(plain: &[u8], r: &BitReader<'_>) -> bool {
    let last = plain.iter().rposition(|&byte| byte != 0).unwrap();
    r.at() < last * 8 + 7 - plain[last].trailing_zeros() as usize
}

fn ends(plain: &[u8], r: &mut BitReader<'_>) {
    assert_eq!(r.flag(), Some(true), "the bit that ends a unit");
    while r.at() < plain.len() * 8 {
        assert_eq!(r.flag(), Some(false), "zeros behind it");
    }
}

fn aligned(r: &mut BitReader<'_>) {
    while !r.at().is_multiple_of(8) {
        assert_eq!(r.flag(), Some(false), "zero bits before raw samples");
    }
}

fn samples(plain: &[u8], r: &mut BitReader<'_>) -> Vec<u8> {
    let at = r.at() / 8;
    r.skip(384 * 8).expect("raw samples of a whole block");
    plain[at..at + 384].to_vec()
}

#[derive(Default)]
pub(crate) struct H264 {
    size: (u32, u32),
    /// Pictures come out of order, and the order is written in them.
    ordered: bool,
    picture: bool,
    held: Blocks,
    before: Option<Blocks>,
    frame: u32,
}

impl H264 {
    pub(crate) fn unit(&mut self, unit: &[u8]) -> Option<Shown> {
        let plain = without_emulation(unit);
        let mut r = BitReader::new(&plain);
        match r.bits(8).unwrap() {
            0x67 => self.sequence(&plain, r),
            0x68 => self.picture_set(&plain, r),
            0x65 => return Some(self.slice(&plain, r, 7)),
            0x41 => return Some(self.slice(&plain, r, 5)),
            0x01 => return Some(self.slice(&plain, r, 6)),
            other => panic!("a unit nobody wrote: {other:#x}"),
        }
        None
    }

    fn sequence(&mut self, plain: &[u8], mut r: BitReader<'_>) {
        let profile = r.bits(8).unwrap();
        assert!(matches!(profile, 66 | 77));
        r.skip(8).unwrap();
        assert!([30, 40, 50, 51].contains(&r.bits(8).unwrap()));
        must_ue(&mut r, 0, "the set's number");
        must_ue(&mut r, 0, "frame numbers of 4 bits");
        self.ordered = match r.ue().unwrap() {
            0 => {
                must_ue(&mut r, 4, "8 bits of order");
                assert_eq!(profile, 77, "Baseline cannot reorder");
                true
            }
            2 => false,
            other => panic!("order type {other}"),
        };
        let references = r.ue().unwrap();
        assert!(references >= 1);
        must(&mut r, 1, 0, "no gaps in frame numbers");
        self.held.across = r.ue().unwrap() + 1;
        self.held.down = r.ue().unwrap() + 1;
        must(&mut r, 2, 3, "whole frames, 8 × 8 inference");
        let mut size = (self.held.across * 16, self.held.down * 16);
        if r.flag().unwrap() {
            must_ue(&mut r, 0, "cut at the left");
            size.0 -= 2 * r.ue().unwrap();
            must_ue(&mut r, 0, "cut at the top");
            size.1 -= 2 * r.ue().unwrap();
        }
        self.size = size;
        if r.flag().unwrap() {
            must(&mut r, 4, 0, "no shape, scan, signal or chroma place");
            must(&mut r, 1, 1, "timing");
            must(&mut r, 32, 1, "a tick");
            assert!(r.bits(32).unwrap() > 0);
            must(&mut r, 1, 1, "fixed");
            must(&mut r, 3, 0, "no buffer model");
            if r.flag().unwrap() {
                must(&mut r, 1, 1, "vectors over the edge");
                for value in [0, 0, 16, 16] {
                    must_ue(&mut r, value, "limits");
                }
                let reordered = r.ue().unwrap();
                assert_eq!(reordered, u32::from(self.ordered));
                assert!(r.ue().unwrap() >= reordered.max(references));
            }
        }
        ends(plain, &mut r);
        self.before = None;
    }

    fn picture_set(&mut self, plain: &[u8], mut r: BitReader<'_>) {
        must_ue(&mut r, 0, "its number");
        must_ue(&mut r, 0, "the sequence set");
        must(&mut r, 2, 0, "no arithmetic coding, no order in the slice");
        for what in ["slice groups", "list 0", "list 1"] {
            must_ue(&mut r, 0, what);
        }
        must(&mut r, 3, 0, "no weights");
        for what in ["quantiser", "switching quantiser", "chroma offset"] {
            must_ue(&mut r, 0, what);
        }
        must(&mut r, 3, 0b100, "slices say how edges are smoothed");
        ends(plain, &mut r);
        self.picture = true;
    }

    fn slice(&mut self, plain: &[u8], mut r: BitReader<'_>, kind: u32) -> Shown {
        assert!(self.picture, "no sets before the first picture");
        must_ue(&mut r, 0, "the first block");
        must_ue(&mut r, kind, "the type of all slices");
        must_ue(&mut r, 0, "the picture set");
        let frame = r.bits(4).unwrap();
        match kind {
            7 => {
                assert_eq!(frame, 0);
                assert!(r.ue().unwrap() < 2);
                self.frame = 0;
            }
            _ => assert_eq!(frame, (self.frame + 1) % 16, "frame numbers count up"),
        }
        if kind == 5 {
            self.frame += 1;
        }
        let order = if self.ordered {
            r.bits(8).unwrap() / 2
        } else {
            self.frame
        };
        match kind {
            7 => must(&mut r, 2, 0, "keeps nothing for long"),
            5 => must(&mut r, 3, 0, "lists and marking as they are"),
            _ => must(&mut r, 4, 0b1000, "direct in space, lists as they are"),
        }
        must_ue(&mut r, 0, "quantiser");
        must_ue(&mut r, 1, "no smoothing");
        let total = (self.held.across * self.held.down) as usize;
        let mut blocks = Vec::with_capacity(total);
        while blocks.len() < total {
            if kind != 7 {
                let unchanged = r.ue().unwrap() as usize;
                if unchanged > 0 {
                    let before = self.before.as_ref().expect("something to lean on");
                    let at = blocks.len();
                    blocks.extend_from_slice(&before.samples[at..at + unchanged]);
                }
                if !more(plain, &r) {
                    break;
                }
            }
            let raw = match kind {
                7 => 25,
                5 => 30,
                _ => 48,
            };
            must_ue(&mut r, raw, "raw samples");
            aligned(&mut r);
            blocks.push(samples(plain, &mut r));
        }
        assert_eq!(blocks.len(), total, "every block");
        ends(plain, &mut r);
        self.held.samples = blocks;
        if kind != 6 {
            self.before = Some(self.held.clone());
        }
        self.held.show(self.size, order, kind == 7)
    }
}

#[derive(Default)]
pub(crate) struct H265 {
    size: (u32, u32),
    sets: u8,
    held: Blocks,
    before: Option<Blocks>,
    order: u32,
    pub(crate) announced: u32,
}

impl H265 {
    pub(crate) fn unit(&mut self, unit: &[u8]) -> Option<Shown> {
        let plain = without_emulation(unit);
        let mut r = BitReader::new(&plain);
        match r.bits(16).unwrap() {
            0x4001 => self.video(&plain, r),
            0x4201 => self.sequence(&plain, r),
            0x4401 => self.picture_set(&plain, r),
            0x2601 => return Some(self.slice(&plain, r, true)),
            0x0201 => return Some(self.slice(&plain, r, false)),
            other => panic!("a unit nobody wrote: {other:#x}"),
        }
        None
    }

    fn profile(r: &mut BitReader<'_>) {
        must(r, 8, 1, "Main profile, main tier");
        must(r, 32, 0x6000_0000, "compatible with Main and Main 10");
        must(r, 4, 0b1011, "progressive");
        must(r, 32, 0, "reserved");
        must(r, 12, 0, "reserved");
        assert!([93, 120, 150, 180].contains(&r.bits(8).unwrap()));
    }

    fn buffers(&mut self, r: &mut BitReader<'_>) {
        let held = r.ue().unwrap() + 1;
        self.announced = r.ue().unwrap();
        assert!(self.announced < held, "room for what is reordered");
        must_ue(r, 0, "no limit in time");
    }

    fn video(&mut self, plain: &[u8], mut r: BitReader<'_>) {
        must(&mut r, 4, 0, "its number");
        must(&mut r, 2, 3, "one base layer, inside");
        must(&mut r, 10, 1, "no layers above; they nest");
        must(&mut r, 16, 0xffff, "reserved");
        Self::profile(&mut r);
        must(&mut r, 1, 1, "buffers a layer");
        self.buffers(&mut r);
        must(&mut r, 6, 0, "one layer");
        must_ue(&mut r, 0, "one set of layers");
        must(&mut r, 2, 0, "no timing, no extension");
        ends(plain, &mut r);
        self.sets |= 1;
    }

    fn sequence(&mut self, plain: &[u8], mut r: BitReader<'_>) {
        must(&mut r, 8, 1, "the video set, no layers above, they nest");
        Self::profile(&mut r);
        must_ue(&mut r, 0, "its number");
        must_ue(&mut r, 1, "4:2:0");
        let mut size = (r.ue().unwrap(), r.ue().unwrap());
        assert_eq!((size.0 % 16, size.1 % 16), (0, 0), "whole blocks");
        self.held.across = size.0 / 16;
        self.held.down = size.1 / 16;
        if r.flag().unwrap() {
            must_ue(&mut r, 0, "cut at the left");
            size.0 -= 2 * r.ue().unwrap();
            must_ue(&mut r, 0, "cut at the top");
            size.1 -= 2 * r.ue().unwrap();
        }
        self.size = size;
        must_ue(&mut r, 0, "8 bits of brightness");
        must_ue(&mut r, 0, "8 bits of colour");
        must_ue(&mut r, 4, "8 bits of order");
        must(&mut r, 1, 1, "buffers a layer");
        self.buffers(&mut r);
        for (value, what) in [(1, "smallest block 16"), (0, "largest block 16")] {
            must_ue(&mut r, value, what);
        }
        for (value, what) in [(0, "transforms from 4"), (2, "to 16")] {
            must_ue(&mut r, value, what);
        }
        must_ue(&mut r, 0, "depth between");
        must_ue(&mut r, 0, "depth within");
        must(&mut r, 3, 0, "no lists, no halves, no offsets");
        must(&mut r, 1, 1, "raw blocks");
        must(&mut r, 8, 0x77, "of 8 bits");
        must_ue(&mut r, 1, "from 16");
        must_ue(&mut r, 0, "to 16");
        must(&mut r, 1, 1, "not smoothed");
        for value in [1, 1, 0, 0] {
            must_ue(&mut r, value, "leans on the picture before");
        }
        must(&mut r, 1, 1, "which is used");
        must(
            &mut r,
            3,
            0,
            "nothing for long, no vectors in time, no smoothing",
        );
        must(&mut r, 1, 1, "usability");
        must(&mut r, 8, 0, "nothing before the timing");
        must(&mut r, 1, 1, "timing");
        must(&mut r, 32, 1, "a tick");
        assert!(r.bits(32).unwrap() > 0);
        must(&mut r, 4, 0, "nothing after it");
        ends(plain, &mut r);
        self.sets |= 2;
        self.before = None;
    }

    fn picture_set(&mut self, plain: &[u8], mut r: BitReader<'_>) {
        must_ue(&mut r, 0, "its number");
        must_ue(&mut r, 0, "the sequence set");
        must(&mut r, 7, 0, "nothing depends, nothing extra");
        for what in ["list 0", "list 1", "quantiser"] {
            must_ue(&mut r, 0, what);
        }
        must(&mut r, 3, 0, "plain prediction");
        must_ue(&mut r, 0, "blue offset");
        must_ue(&mut r, 0, "red offset");
        must(&mut r, 7, 0, "no weights, no tiles");
        must(&mut r, 5, 0b10100, "edges are not smoothed");
        must_ue(&mut r, 0, "merging");
        must(&mut r, 2, 0, "no extension");
        ends(plain, &mut r);
        self.sets |= 4;
    }

    fn slice(&mut self, plain: &[u8], mut r: BitReader<'_>, key: bool) -> Shown {
        assert_eq!(self.sets, 7, "no sets before the first picture");
        must(&mut r, 1, 1, "begins the picture");
        if key {
            must(&mut r, 1, 0, "throws nothing away");
        }
        must_ue(&mut r, 0, "the picture set");
        must_ue(&mut r, if key { 2 } else { 1 }, "the type");
        if key {
            self.order = 0;
        } else {
            self.order += 1;
            must(&mut r, 8, self.order % 256, "its place in the order");
            must(&mut r, 2, 0b10, "leans as the sequence set says");
            must_ue(&mut r, 4, "one candidate");
        }
        must_ue(&mut r, 0, "quantiser");
        assert_eq!(r.flag(), Some(true), "the bit that ends the header");
        aligned(&mut r);

        let (across, down) = (self.held.across, self.held.down);
        let total = (across * down) as usize;
        let mut decoder = Decoder::new(plain, r, key);
        let mut blocks: Vec<Vec<u8>> = Vec::with_capacity(total);
        let mut skipped = Vec::with_capacity(total);
        for at in 0..total {
            let x = at % across as usize;
            let left = x > 0 && skipped[at - 1];
            let above = at >= across as usize && skipped[at - across as usize];
            let same = !key && decoder.bin(usize::from(left) + usize::from(above));
            skipped.push(same);
            if same {
                blocks.push(self.before.as_ref().expect("one before").samples[at].clone());
            } else {
                assert!(key || decoder.bin(3), "stands by itself");
                assert!(decoder.bin(4), "in one part");
                assert!(decoder.last(), "raw samples");
                blocks.push(decoder.raw());
            }
            assert_eq!(decoder.last(), at + 1 == total, "the end of the slice");
        }
        while decoder.r.at() < plain.len() * 8 {
            assert_eq!(decoder.r.flag(), Some(false));
        }
        self.held.samples = blocks;
        self.before = Some(self.held.clone());
        self.held.show(self.size, self.order, key)
    }
}

/// The arithmetic decoder of clause 9.3.4.3, with tables taken from the
/// standard a second time as formulas where it has them.
struct Decoder<'a> {
    plain: &'a [u8],
    r: BitReader<'a>,
    range: u32,
    offset: u32,
    contexts: [(usize, bool); 5],
}

impl<'a> Decoder<'a> {
    fn new(plain: &'a [u8], mut r: BitReader<'a>, key: bool) -> Self {
        let offset = r.bits(9).unwrap();
        let starts = [197, 185, 201, 149, if key { 184 } else { 154 }];
        Self {
            plain,
            r,
            range: 510,
            offset,
            contexts: starts.map(|value: i32| {
                let state = ((((value / 16) * 5 - 45) * 26).div_euclid(16) + value % 16 * 8 - 16)
                    .clamp(1, 126);
                (
                    (if state > 63 { state - 64 } else { 63 - state }) as usize,
                    state > 63,
                )
            }),
        }
    }

    fn renormalise(&mut self) {
        while self.range < 256 {
            self.range *= 2;
            self.offset = self.offset * 2 + self.r.bits(1).expect("the slice goes on");
        }
    }

    fn bin(&mut self, context: usize) -> bool {
        let (state, probable) = self.contexts[context];
        let less = u32::from(super::h265::LESS_PROBABLE[state][(self.range / 64 % 4) as usize]);
        self.range -= less;
        let bit = if self.offset < self.range {
            self.contexts[context].0 = (state + 1).min(62);
            probable
        } else {
            self.offset -= self.range;
            self.range = less;
            self.contexts[context] = (
                usize::from(super::h265::AFTER_LESS_PROBABLE[state]),
                probable ^ (state == 0),
            );
            !probable
        };
        self.renormalise();
        bit
    }

    fn last(&mut self) -> bool {
        self.range -= 2;
        if self.offset < self.range {
            self.renormalise();
            return false;
        }
        // The last bit it has read ends the coded part, and is one.
        let mut back = BitReader::new(self.plain);
        back.skip(self.r.at() - 1).unwrap();
        assert_eq!(back.flag(), Some(true));
        true
    }

    fn raw(&mut self) -> Vec<u8> {
        aligned(&mut self.r);
        let samples = samples(self.plain, &mut self.r);
        self.range = 510;
        self.offset = self.r.bits(9).unwrap();
        samples
    }
}

/// Reads a JPEG file whose blocks have one brightness each (T.81, with the
/// usual tables of codes), as `camera::jpeg` writes them.
pub(crate) fn jpeg(file: &[u8]) -> Shown {
    let (width, height) = crate::jpeg::size(file).expect("a JPEG file");
    let at = file.windows(2).position(|two| two == [0xff, 0xda]).unwrap();
    let length = usize::from(u16::from_be_bytes([file[at + 2], file[at + 3]]));
    let scan = file[at + 2 + length..].strip_suffix(&[0xff, 0xd9]).unwrap();
    let mut plain = Vec::with_capacity(scan.len());
    let mut bytes = scan.iter();
    while let Some(&byte) = bytes.next() {
        plain.push(byte);
        if byte == 0xff {
            assert_eq!(bytes.next(), Some(&0), "a marker inside the picture");
        }
    }
    let tables = crate::jpeg::standard_huffman();
    let lengths = |class: u8| {
        let (_, table) = tables.iter().find(|(number, _)| *number == class).unwrap();
        <[u8; 16]>::try_from(&table[1..17]).unwrap()
    };
    let (light, colour) = (lengths(0x00), lengths(0x01));
    let mut r = BitReader::new(&plain);
    let (across, down) = (width.div_ceil(16), height.div_ceil(16));
    let mut tiles = vec![0_u8; (4 * across * down) as usize];
    let mut before = [0_i32; 3];
    for block in 0..across * down {
        for part in 0..6 {
            let (table, component, nothing_finer) = match part {
                0..4 => (&light, 0, (0b1010, 4)),
                part => (&colour, part as usize - 3, (0, 2)),
            };
            // The symbols are 0, 1, 2 …: how many bits the step has.
            let (mut code, mut first, mut symbol) = (0, 0, 0);
            let size = table.iter().find_map(|&count| {
                let count = u32::from(count);
                code = code << 1 | r.bits(1).unwrap();
                let found = (code - first < count).then_some(symbol + code - first);
                symbol += count;
                first = (first + count) << 1;
                found
            });
            let size = size.expect("a code of the table");
            let bits = r.bits(size).unwrap() as i32;
            let positive = size > 0 && bits >> (size - 1) & 1 == 1;
            before[component] += if positive || size == 0 {
                bits
            } else {
                bits + 1 - (1 << size)
            };
            must(&mut r, nothing_finer.1, nothing_finer.0, "nothing finer");
            if part < 4 {
                let (x, y) = (block % across * 2 + part % 2, block / across * 2 + part / 2);
                tiles[(y * 2 * across + x) as usize] = (before[0] + 128) as u8;
            }
        }
    }
    let tile = |at: u32| tiles[(at / width / 8 * 2 * across + at % width / 8) as usize];
    Shown {
        width,
        height,
        luma: (0..width * height).map(tile).collect(),
        order: 0,
        key: true,
    }
}
