//! What the test camera films: a picture that says which one it is, from
//! which camera, and what that camera's clock shows, so that a test can read
//! all of it off whatever was painted at the far end.
//!
//! ```text
//! ■□■■□□□□□□□□□□□□□□□□   the picture's number, 20 cells, the lowest bit first
//! ····□···············   a white block that walks, for the eye
//! ■□□□□□□□□□□□□□□□□□□□   the camera's number
//! ■□■■□□■□□■■□□■□□□□□□   its clock, seconds since 1970 as that clock shows
//! ■□□□□□□□□□□□□□□□□□□□   them: 40 bits in two rows
//! LAB 12 GATE 3           the same for people
//! 2026-12-25 14:07:32
//! grey steps
//! ```
//!
//! Everything is made of tiles of 8 × 8 points in one brightness each, colour
//! only in blocks of 16 × 16. That is what lets the three writers beside this
//! file put it into a legal stream without compressing anything.

use chrono::{DateTime, NaiveDateTime};

/// Cells in a row of bits.
const CELLS: u32 = 20;
/// Black and white as video has them (ITU-R BT.601: 16 to 235).
const BLACK: u8 = 16;
const WHITE: u8 = 235;
/// The rows of blocks that hold bits, and the one with the walking block.
const NUMBER_ROW: u32 = 0;
const WALK_ROW: u32 = 1;
const CAMERA_ROW: u32 = 2;
const CLOCK_ROW: u32 = 3;
/// Where the text begins, in tiles.
const TEXT_TOP: u32 = 10;
/// A letter is 3 dots wide and 5 high; one dot stands between two letters and
/// one above and below a line.
const LETTER: (u32, u32) = (3, 5);

/// What a camera looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    camera: u32,
    name: String,
    width: u32,
    height: u32,
    filler: bool,
}

/// One picture of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    /// The picture's number, below 2^20.
    pub number: u32,
    /// What the camera's own clock shows, in whatever zone it thinks.
    pub clock: NaiveDateTime,
}

/// What was read off a painted picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Painted {
    /// The picture's number.
    pub number: u32,
    /// The camera's number.
    pub camera: u32,
    /// What the camera's clock showed.
    pub clock: NaiveDateTime,
    /// The word LAB stands in it.
    pub lab: bool,
}

impl Scene {
    /// `None` when the picture is too small to say all this (320 × 192), has
    /// an odd side, or the camera's number needs more than 20 bits.
    pub fn new(camera: u32, name: &str, width: u32, height: u32) -> Option<Self> {
        let fits = width >= CELLS * 16
            && height >= 192
            && width <= 8192
            && height <= 8192
            && width.is_multiple_of(2)
            && height.is_multiple_of(2)
            && camera < 1 << CELLS;
        fits.then(|| Self {
            camera,
            name: name.to_uppercase(),
            width,
            height,
            filler: false,
        })
    }

    /// The moving grey picture a recorder sends for a camera that is gone. It
    /// says nothing, and [`read`] reads nothing from it.
    pub fn filler(width: u32, height: u32) -> Option<Self> {
        Self::new(0, "", width, height).map(|scene| Self {
            filler: true,
            ..scene
        })
    }

    /// The same camera with pictures of another size.
    pub fn sized(&self, width: u32, height: u32) -> Option<Self> {
        Self::new(self.camera, &self.name, width, height).map(|scene| Self {
            filler: self.filler,
            ..scene
        })
    }

    /// Points across.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Points down.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Blocks of 16 × 16 across and down; the last ones stand out over the
    /// edge where a side is no multiple of 16.
    pub(crate) fn blocks(&self) -> (u32, u32) {
        (self.width.div_ceil(16), self.height.div_ceil(16))
    }

    /// Paints one picture.
    pub(crate) fn paint(&self, moment: &Moment) -> Painting {
        let (across, down) = self.blocks();
        let lines = [
            format!("LAB {} {}", self.camera, self.name),
            moment.clock.format("%Y-%m-%d %H:%M:%S").to_string(),
        ]
        .map(|line| line.chars().map(glyph).collect::<Vec<u16>>());
        let clock = moment.clock.and_utc().timestamp().unsigned_abs();
        let tiles = (0..4 * across * down)
            .map(|at| {
                let (x, y) = (at % (2 * across), at / (2 * across));
                let walks = x / 2 == moment.number % across;
                if self.filler {
                    return if walks && y / 2 == down / 2 { 140 } else { 110 };
                }
                let bits = match y / 2 {
                    NUMBER_ROW => u64::from(moment.number),
                    CAMERA_ROW => u64::from(self.camera),
                    CLOCK_ROW => clock,
                    y if y == CLOCK_ROW + 1 => clock >> CELLS,
                    WALK_ROW => return if walks { WHITE } else { 60 },
                    _ => return self.below(&lines, x, y),
                };
                let cell = x / 2 / (across / CELLS);
                if cell < CELLS && bits >> cell & 1 == 1 {
                    WHITE
                } else {
                    BLACK
                }
            })
            .collect();
        Painting {
            across,
            tiles,
            grey: self.filler,
        }
    }

    /// The part under the rows of bits, tile by tile: text, then grey steps.
    fn below(&self, lines: &[Vec<u16>; 2], x: u32, y: u32) -> u8 {
        let dot = dot(self.width);
        let line_height = (LETTER.1 + 2) * dot;
        let Some(line) = lines.get(((y - TEXT_TOP) / line_height) as usize) else {
            return 40 + ((x / 2 + y / 2) % 8 * 20) as u8;
        };
        let row = (y - TEXT_TOP) % line_height / dot;
        let (letter, column) = (x / dot / (LETTER.0 + 1), x / dot % (LETTER.0 + 1));
        let lit = (1..=LETTER.1).contains(&row)
            && column < LETTER.0
            && line
                .get(letter as usize)
                .is_some_and(|&glyph| lit(glyph, column, row - 1));
        if lit { WHITE } else { BLACK }
    }
}

/// Tiles a dot of a letter is wide: the text grows with the picture, so that
/// it can be read on a small tile of a wall.
fn dot(width: u32) -> u32 {
    (width / 640).max(1)
}

/// One painted picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Painting {
    /// Blocks across.
    across: u32,
    /// The brightness of every tile, line by line.
    tiles: Vec<u8>,
    grey: bool,
}

impl Painting {
    /// The block at (`x`, `y`): all there is to know about it.
    pub(crate) fn block(&self, x: u32, y: u32) -> Block {
        let at = (4 * y * self.across + 2 * x) as usize;
        let below = at + 2 * self.across as usize;
        Block {
            luma: [
                self.tiles[at],
                self.tiles[at + 1],
                self.tiles[below],
                self.tiles[below + 1],
            ],
            chroma: if self.grey {
                (128, 128)
            } else {
                (128 + (x * 5 % 40) as u8, 128 - (y * 5 % 40) as u8)
            },
        }
    }
}

/// A block of 16 × 16 points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    /// Upper left, upper right, lower left, lower right.
    pub(crate) luma: [u8; 4],
    /// Blue and red.
    pub(crate) chroma: (u8, u8),
}

impl Block {
    /// Its samples as both standards store them raw: 256 of brightness, 64
    /// and 64 of colour.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn samples(&self) -> [u8; 384] {
        let mut samples = [0; 384];
        for (tile, half) in samples[..256].chunks_mut(8).enumerate() {
            half.fill(self.luma[tile / 16 * 2 + tile % 2]);
        }
        samples[256..320].fill(self.chroma.0);
        samples[320..].fill(self.chroma.1);
        samples
    }
}

/// Reads a painted picture from its brightness, one byte a point and `stride`
/// bytes a line. `None` where the cells are not black and white: a filler, a
/// picture painted half, or no picture of ours.
pub fn read(luma: &[u8], stride: usize, width: u32, height: u32) -> Option<Painted> {
    let scene = Scene::new(0, "", width, height)?;
    let point = |x: u32, y: u32| luma.get(y as usize * stride + x as usize).copied();
    let cell = scene.blocks().0 / CELLS;
    let row = |row: u32| {
        (0..CELLS).try_fold(0_u32, |bits, bit| {
            // The middle of the cell: scaling and compression blur its edges.
            match point((2 * bit + 1) * cell * 8, row * 16 + 8)? {
                0..=70 => Some(bits),
                180..=255 => Some(bits | 1 << bit),
                _ => None,
            }
        })
    };
    let clock = i64::from(row(CLOCK_ROW)?) | i64::from(row(CLOCK_ROW + 1)?) << CELLS;
    let dot = dot(width);
    let lab = "LAB".chars().zip(0..).all(|(c, letter)| {
        (0..LETTER.0 * LETTER.1).all(|at| {
            let (column, row) = (at % LETTER.0, at / LETTER.0);
            let x = (letter * (LETTER.0 + 1) + column) * dot * 8 + dot * 4;
            let y = (TEXT_TOP + (row + 1) * dot) * 8 + dot * 4;
            point(x, y).is_some_and(|value| (value >= 128) == lit(glyph(c), column, row))
        })
    });
    Some(Painted {
        number: row(NUMBER_ROW)?,
        camera: row(CAMERA_ROW)?,
        clock: DateTime::from_timestamp(clock, 0)?.naive_utc(),
        lab,
    })
}

/// Whether a dot of a letter is lit.
fn lit(glyph: u16, column: u32, row: u32) -> bool {
    glyph >> (14 - (row * LETTER.0 + column)) & 1 == 1
}

/// The letters: five rows of three dots, the first row in the highest bits.
fn glyph(letter: char) -> u16 {
    match letter {
        ' ' => 0,
        '0' => 0b111_101_101_101_111,
        '1' => 0b010_110_010_010_111,
        '2' => 0b111_001_111_100_111,
        '3' => 0b111_001_011_001_111,
        '4' => 0b101_101_111_001_001,
        '5' => 0b111_100_111_001_111,
        '6' => 0b111_100_111_101_111,
        '7' => 0b111_001_010_010_010,
        '8' => 0b111_101_111_101_111,
        '9' => 0b111_101_111_001_111,
        'A' => 0b010_101_111_101_101,
        'B' => 0b110_101_110_101_110,
        'C' => 0b011_100_100_100_011,
        'D' => 0b110_101_101_101_110,
        'E' => 0b111_100_110_100_111,
        'F' => 0b111_100_110_100_100,
        'G' => 0b011_100_101_101_011,
        'H' => 0b101_101_111_101_101,
        'I' => 0b111_010_010_010_111,
        'J' => 0b001_001_001_101_010,
        'K' => 0b101_101_110_101_101,
        'L' => 0b100_100_100_100_111,
        'M' => 0b101_111_111_101_101,
        'N' => 0b110_101_101_101_101,
        'O' => 0b010_101_101_101_010,
        'P' => 0b110_101_110_100_100,
        'Q' => 0b010_101_101_110_011,
        'R' => 0b110_101_110_110_101,
        'S' => 0b011_100_010_001_110,
        'T' => 0b111_010_010_010_010,
        'U' => 0b101_101_101_101_011,
        'V' => 0b101_101_101_101_010,
        'W' => 0b101_101_111_111_101,
        'X' => 0b101_101_010_101_101,
        'Y' => 0b101_101_010_010_010,
        'Z' => 0b111_001_010_100_111,
        '-' => 0b000_000_111_000_000,
        ':' => 0b000_010_000_010_000,
        '.' => 0b000_000_000_000_010,
        '/' => 0b001_001_010_100_100,
        '_' => 0b000_000_000_000_111,
        _ => 0b111_001_011_000_010,
    }
}

/// The brightness of a whole picture, for tests that compare.
#[cfg(test)]
pub(crate) fn luma(scene: &Scene, moment: &Moment) -> Vec<u8> {
    let painting = scene.paint(moment);
    let mut luma = Vec::with_capacity((scene.width * scene.height) as usize);
    for y in 0..scene.height {
        let line = (y / 8 * 2 * painting.across) as usize;
        for tile in 0..scene.width.div_ceil(8) {
            let left = (scene.width - tile * 8).min(8) as usize;
            luma.extend(std::iter::repeat_n(
                painting.tiles[line + tile as usize],
                left,
            ));
        }
    }
    luma
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn moment(number: u32) -> Moment {
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        Moment {
            number,
            clock: day.and_hms_opt(14, 7, 32).unwrap(),
        }
    }

    #[test]
    fn a_painted_picture_says_which_one_it_is_in_every_size() {
        for (width, height) in [(320, 192), (352, 288), (640, 360), (704, 576), (1920, 1080)] {
            let scene = Scene::new(12, "Gate 3", width, height).unwrap();
            for number in [0, 1, 77, (1 << 20) - 1] {
                let luma = luma(&scene, &moment(number));
                assert_eq!(
                    read(&luma, width as usize, width, height),
                    Some(Painted {
                        number,
                        camera: 12,
                        clock: moment(0).clock,
                        lab: true,
                    }),
                    "{width}×{height}, picture {number}"
                );
            }
        }
    }

    #[test]
    fn a_filler_and_half_a_picture_say_nothing() {
        let filler = Scene::filler(640, 360).unwrap();
        assert_eq!(read(&luma(&filler, &moment(5)), 640, 640, 360), None);
        assert_ne!(
            luma(&filler, &moment(5)),
            luma(&filler, &moment(6)),
            "it moves"
        );
        let scene = Scene::new(12, "Gate 3", 640, 360).unwrap();
        let whole = luma(&scene, &moment(5));
        assert_eq!(read(&whole[..640 * 40], 640, 640, 360), None);
        // Another word than LAB: the picture is read and says it is no lab.
        let mut other = whole.clone();
        for line in 0..56 {
            other[640 * (80 + line)..][..96].fill(16);
        }
        assert!(!read(&other, 640, 640, 360).unwrap().lab);
        assert_eq!(Scene::new(1, "", 300, 240), None, "too narrow for 20 cells");
        assert_eq!(Scene::new(1 << 20, "", 640, 360), None);
    }
}
