//! H.264 without an encoder: whole pictures of raw blocks (`I_PCM`), and
//! pictures that say "as before" (`P_Skip`) but where something changed.
//!
//! Every sample arrives exactly as it was painted, and every bit stands in
//! the standard (ITU-T H.264, 7.3), so any decoder can be the judge.

use bytes::Bytes;

use super::picture::{Block, Moment, Painting, Scene};
use crate::bits::{BitWriter, with_emulation};

/// How the stream describes itself; the pictures stay the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Says {
    /// "No picture comes out of order", as a careful camera says it.
    #[default]
    InOrder,
    /// Nothing about the order, with the rest of the usability information.
    NoOrder,
    /// Nothing at all beyond the size.
    Nothing,
}

/// Writes one stream.
#[derive(Clone, Debug)]
pub struct Writer {
    scene: Scene,
    fps: u32,
    says: Says,
    /// Every second picture is shown before the one sent before it.
    between: bool,
    before: Option<Painting>,
    /// Pictures since the last key picture that others may lean on.
    references: u32,
    keys: u32,
    /// Where the last key picture stands in the order of showing.
    key_number: u32,
}

impl Writer {
    /// A stream of `scene` at `fps` pictures a second.
    pub fn new(scene: Scene, fps: u32) -> Self {
        Self {
            scene,
            fps,
            says: Says::default(),
            between: false,
            before: None,
            references: 0,
            keys: 0,
            key_number: 0,
        }
    }

    /// Changes how the stream describes itself.
    pub fn says(mut self, says: Says) -> Self {
        self.says = says;
        self
    }

    /// Makes it a stream whose pictures come out of order: call
    /// [`between`](Self::between) for the ones shown before their
    /// predecessor.
    pub fn reordered(mut self) -> Self {
        self.between = true;
        self
    }

    /// From the next picture on, which has to be a whole one, another size.
    pub fn film(&mut self, scene: Scene) {
        self.scene = scene;
        self.before = None;
    }

    /// The two parameter sets, for the announcement of the stream.
    pub fn sets(&self) -> [Bytes; 2] {
        [self.sequence_set(), picture_set()]
    }

    /// A picture that stands by itself: both sets and the picture.
    pub fn key(&mut self, moment: &Moment) -> Vec<Bytes> {
        self.references = 0;
        self.keys += 1;
        self.key_number = moment.number;
        let [sequence, picture] = self.sets();
        let painting = self.scene.paint(moment);
        let slice = self.slice(Slice::Key, moment.number, &painting, None);
        self.before = Some(painting);
        vec![sequence, picture, slice]
    }

    /// A picture that says what changed since the one before. A whole one
    /// where there is none before.
    pub fn next(&mut self, moment: &Moment) -> Vec<Bytes> {
        let Some(before) = self.before.take() else {
            return self.key(moment);
        };
        self.references += 1;
        let painting = self.scene.paint(moment);
        let slice = self.slice(Slice::Next, moment.number, &painting, Some(&before));
        self.before = Some(painting);
        vec![slice]
    }

    /// A picture shown before the one sent last, which nothing leans on.
    pub fn between(&mut self, moment: &Moment) -> Vec<Bytes> {
        self.references += 1;
        let painting = self.scene.paint(moment);
        let slice = self.slice(Slice::Between, moment.number, &painting, None);
        self.references -= 1;
        vec![slice]
    }

    fn sequence_set(&self) -> Bytes {
        let (across, down) = self.scene.blocks();
        let mut w = BitWriter::new();
        w.bits(0x67, 8);
        // Constrained Baseline; Main where pictures come out of order.
        if self.between {
            w.bits(77, 8);
            w.bits(0x40, 8);
        } else {
            w.bits(66, 8);
            w.bits(0xe0, 8);
        }
        w.bits(level(across * down), 8);
        w.ue(0);
        w.ue(0); // frame numbers of 4 bits
        if self.between {
            w.ue(0); // the order is written in every picture …
            w.ue(4); // … in 8 bits
        } else {
            w.ue(2); // the order of sending is the order of showing
        }
        w.ue(if self.between { 2 } else { 1 });
        w.flag(false);
        w.ue(across - 1);
        w.ue(down - 1);
        w.flag(true);
        w.flag(true);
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
        w.flag(self.says != Says::Nothing);
        if self.says != Says::Nothing {
            w.bits(0, 4);
            w.flag(true); // timing: a tick, ticks a second in fields, fixed
            w.bits(1, 32);
            w.bits(2 * self.fps, 32);
            w.flag(true);
            w.bits(0, 3);
            w.flag(self.says == Says::InOrder);
            if self.says == Says::InOrder {
                w.flag(true);
                w.ue(0);
                w.ue(0);
                w.ue(16);
                w.ue(16);
                w.ue(u32::from(self.between));
                w.ue(if self.between { 2 } else { 1 });
            }
        }
        Bytes::from(with_emulation(&w.finish()))
    }

    fn slice(
        &self,
        kind: Slice,
        number: u32,
        painting: &Painting,
        before: Option<&Painting>,
    ) -> Bytes {
        let mut w = BitWriter::new();
        let (head, slice_type) = match kind {
            Slice::Key => (0x65, 7),
            Slice::Next => (0x41, 5),
            Slice::Between => (0x01, 6),
        };
        w.bits(head, 8);
        w.ue(0);
        w.ue(slice_type);
        w.ue(0);
        w.bits(self.references % 16, 4);
        if kind == Slice::Key {
            w.ue(self.keys % 2);
        }
        if self.between {
            // Two for a picture, because a field could have the other.
            w.bits(2 * (number - self.key_number) % 256, 8);
        }
        match kind {
            Slice::Key => w.bits(0, 2),
            Slice::Next => w.bits(0, 3),
            // Blocks are never predicted from both sides here, but the way it
            // would be done has to be said.
            Slice::Between => w.bits(0b1000, 4),
        }
        w.ue(0); // the quantiser of the set, plus nothing
        w.ue(1); // no smoothing over the edges of blocks
        let (across, down) = self.scene.blocks();
        let mut unchanged = 0;
        for y in 0..down {
            for x in 0..across {
                let block = painting.block(x, y);
                if before.is_some_and(|before| before.block(x, y) == block) {
                    unchanged += 1;
                    continue;
                }
                if kind != Slice::Key {
                    w.ue(unchanged);
                    unchanged = 0;
                }
                // Raw samples: number 25 of the types of a whole picture,
                // which count from 5 in P pictures and from 23 in B pictures.
                w.ue(match kind {
                    Slice::Key => 25,
                    Slice::Next => 30,
                    Slice::Between => 48,
                });
                raw(&mut w, &block);
            }
        }
        if unchanged > 0 {
            w.ue(unchanged);
        }
        Bytes::from(with_emulation(&w.finish()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slice {
    Key,
    Next,
    Between,
}

fn raw(w: &mut BitWriter, block: &Block) {
    w.zeros_to_byte();
    w.bytes(&block.samples());
}

fn picture_set() -> Bytes {
    let mut w = BitWriter::new();
    w.bits(0x68, 8);
    w.ue(0);
    w.ue(0);
    w.flag(false); // no arithmetic coding
    w.flag(false);
    w.ue(0);
    w.ue(0); // one picture to lean on
    w.ue(0);
    w.flag(false);
    w.bits(0, 2);
    w.ue(0);
    w.ue(0);
    w.ue(0);
    w.flag(true); // slices say whether edges are smoothed
    w.flag(false);
    w.flag(false);
    Bytes::from(w.finish())
}

/// The lowest level whose limit on blocks a picture (table A-1) is kept.
fn level(blocks: u32) -> u32 {
    match blocks {
        0..=1620 => 30,
        1621..=8192 => 40,
        8193..=22_080 => 50,
        _ => 51,
    }
}
