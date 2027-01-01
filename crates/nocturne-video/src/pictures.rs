//! From units to pictures, for H.264 and H.265 alike.
//!
//! This is where a stream becomes something a decoder can be given: the
//! parameter sets are taken out and made into a [`Description`], nothing
//! passes before the first picture that stands by itself, and a picture that
//! lost a packet takes with it all that lean on it.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::{BufMut, Bytes, BytesMut};

use crate::error::Error;
use crate::media::{Codec, Description, MAX_UNIT, too_large};
use crate::{bits, h264, h265};

/// The largest parameter set that is kept. Real ones have 20 to 200 bytes;
/// one with every scaling list of the largest profile stays under 2,000.
const MAX_SET: usize = 4 * 1024;

/// Picture sets that go into one description. The record of H.264 counts them
/// in a byte; cameras have one, or one a slice type.
const MAX_PICTURE_SETS: usize = 64;

/// Which of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Coding {
    H264,
    H265,
}

/// What a unit is to the picture it stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// A piece of the picture itself.
    Slice {
        /// Decoding can begin with it.
        key: bool,
        /// It leans on a picture shown after it (H.264 only).
        between: bool,
        /// It leans on no other picture.
        alone: bool,
        /// It leans on what came before the key picture it follows.
        leading: bool,
        /// It begins the picture.
        first: bool,
        /// The picture parameter set it names.
        set: Option<u32>,
    },
    /// A parameter set.
    Set,
    /// A message that says decoding can begin here.
    Entry,
    /// Part of the picture, for the decoder to understand.
    Keep,
    /// Nothing a decoder or a file needs.
    Leave,
}

/// A whole picture.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Picture {
    pub(crate) key: bool,
    pub(crate) gap_before: Option<u32>,
    pub(crate) description: Option<Arc<Description>>,
    pub(crate) body: Bytes,
}

/// Puts pictures together out of units.
pub(crate) struct Pictures {
    coding: Coding,
    /// Pictures a second as the stream's announcement says it, for sets that
    /// do not.
    fps: Option<f32>,
    sets: Sets,
    open: Open,
    /// Nothing passes before the next picture that stands by itself.
    waiting: bool,
    /// Packets missing since the last picture that passed.
    missing: Option<u32>,
    /// The last key picture came after a break, so what leans on the time
    /// before it leans on nothing.
    fresh: bool,
    /// That key picture only says that decoding can begin with it (H.264), and
    /// none that is shown after it has come yet.
    entered: bool,
    /// A picture came that leans on one shown after it.
    reordered: bool,
    description: Option<Arc<Description>>,
    dropped: u64,
}

/// The parameter sets by their numbers, which is how pictures name them.
#[derive(Default)]
struct Sets {
    video: BTreeMap<u32, Bytes>,
    sequence: BTreeMap<u32, Bytes>,
    picture: BTreeMap<u32, (u32, Bytes)>,
}

/// The picture being gathered.
#[derive(Default)]
struct Open {
    body: BytesMut,
    slices: u32,
    key: bool,
    entry: bool,
    leaning: bool,
    leading: bool,
    between: bool,
    broken: bool,
    set: Option<u32>,
    /// Sets that came with it and differ from the ones known before.
    changed: Vec<Bytes>,
}

impl Pictures {
    pub(crate) fn new(coding: Coding, fps: Option<f32>) -> Self {
        Self {
            coding,
            fps,
            sets: Sets::default(),
            open: Open::default(),
            waiting: true,
            missing: None,
            fresh: true,
            entered: false,
            reordered: false,
            description: None,
            dropped: 0,
        }
    }

    /// The description as far as the sets known now tell it: what the
    /// announcement of a stream says before its first picture.
    pub(crate) fn announced(&self) -> Option<Description> {
        let (&set, _) = self.sets.picture.first_key_value()?;
        self.describe(set)
    }

    /// Whoever holds the pictures knows already that they come in another order
    /// than they are shown.
    pub(crate) fn out_of_order(&mut self) {
        self.reordered = true;
    }

    /// Pictures that were left out since the start: broken ones, those that
    /// leaned on them, and what came before the first whole picture.
    pub(crate) fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Whether a picture has begun, so that its end means something.
    pub(crate) fn has_slices(&self) -> bool {
        self.open.slices > 0
    }

    /// Takes what a packet or a frame of a file holds: one unit, or several
    /// with start codes between them, which some cameras pack as one.
    pub(crate) fn unit(&mut self, run: &[u8]) {
        for range in bits::units(run) {
            self.one(&run[range]);
        }
    }

    fn one(&mut self, unit: &[u8]) {
        let look = match self.coding {
            Coding::H264 => h264::look(unit),
            Coding::H265 => h265::look(unit),
        };
        match look {
            Look::Leave => return,
            Look::Set => return self.set(unit),
            Look::Entry => self.open.entry = true,
            Look::Keep => {}
            Look::Slice {
                key,
                between,
                alone,
                leading,
                first,
                set,
            } => {
                let open = &mut self.open;
                if open.slices == 0 {
                    // Its beginning is missing: it lies in a packet that never
                    // came, or was given out as a picture of its own.
                    open.broken |= !first;
                    open.set = set;
                }
                open.slices += 1;
                open.key |= key;
                open.leaning |= !alone;
                open.leading |= leading;
                open.between |= between;
                self.reordered |= between;
            }
        }
        let open = &mut self.open;
        if open.body.len() + unit.len() + 4 > MAX_UNIT {
            // Too much for one picture: whatever it is, it is not shown.
            open.broken = true;
            open.body.clear();
            return;
        }
        // The length fits: MAX_UNIT is far below 2^32.
        open.body.put_u32(unit.len() as u32);
        open.body.put_slice(unit);
    }

    /// Takes a parameter set, from the stream or from its announcement.
    pub(crate) fn set(&mut self, unit: &[u8]) {
        if unit.len() > MAX_SET {
            return;
        }
        let numbers = match self.coding {
            Coding::H264 => h264::set_numbers(unit),
            Coding::H265 => h265::set_numbers(unit),
        };
        let Some((number, above)) = numbers else {
            return;
        };
        let known = match self.coding {
            Coding::H264 if above.is_none() => self.sets.sequence.get(&number),
            Coding::H265 if above.is_none() => self.sets.video.get(&number),
            Coding::H265 if h265::kind_of(unit) == Some(h265::kind::SPS) => {
                self.sets.sequence.get(&number)
            }
            _ => self.sets.picture.get(&number).map(|(_, set)| set),
        };
        if known.is_some_and(|known| known == unit) {
            return;
        }
        let set = Bytes::copy_from_slice(unit);
        // Only a stream that means no good changes its sets that often between
        // two pictures.
        if self.open.changed.len() < MAX_PICTURE_SETS {
            self.open.changed.push(set.clone());
        }
        match (self.coding, above) {
            (Coding::H264, None) => {
                self.sets.sequence.insert(number, set);
            }
            (Coding::H265, None) => {
                self.sets.video.insert(number, set);
            }
            (Coding::H265, _) if h265::kind_of(unit) == Some(h265::kind::SPS) => {
                self.sets.sequence.insert(number, set);
            }
            (_, Some(above)) => {
                self.sets.picture.insert(number, (above, set));
            }
        }
    }

    /// So many packets are missing here; 0 where nobody knows how many.
    pub(crate) fn lost(&mut self, packets: u32) {
        // Before the first picture nothing is missing to anybody.
        if self.description.is_some() {
            self.missing = Some(self.missing.unwrap_or(0).saturating_add(packets));
        }
        // If a picture is open it lacks its middle or its end. If none is,
        // a whole one may be missing, and the next ones would lean on it.
        self.open.broken |= self.open.slices > 0;
        self.waiting = true;
    }

    /// The next picture comes from another place of the film.
    pub(crate) fn anew(&mut self) {
        self.open = Open::default();
        self.missing = None;
        self.waiting = true;
    }

    /// A piece came whose beginning did not: the picture it belongs to is
    /// broken, whatever else comes of it.
    pub(crate) fn headless(&mut self) {
        self.open.broken = true;
    }

    /// Whether the open picture began in its middle.
    pub(crate) fn began_late(&self) -> bool {
        self.open.slices == 1 && self.open.broken
    }

    /// The picture is complete. Gives it out unless it is broken or leans on
    /// something that is.
    pub(crate) fn end(&mut self) -> Result<Option<Picture>, Error> {
        if self.open.slices == 0 {
            // Sets and messages alone belong to the picture that comes.
            if std::mem::take(&mut self.open.broken) {
                self.spoilt();
            }
            return Ok(None);
        }
        let open = std::mem::take(&mut self.open);
        let key = open.key || open.entry && !open.leaning;
        // What H.264 sends right behind such an entry and shows before it is
        // the end of the group before, and leans on that; H.265 says so itself.
        self.entered &= open.between;
        let leading = open.leading || self.entered;
        let leans_on_nothing = !key && (self.waiting || leading && self.fresh);
        if open.broken || leans_on_nothing {
            if open.broken {
                self.spoilt();
            } else {
                self.dropped += 1;
            }
            return Ok(None);
        }
        let mut description = None;
        let mut body = open.body;
        if key {
            let Some(new) = open.set.and_then(|set| self.describe(set)) else {
                // Without its sets nobody can show it.
                self.spoilt();
                return Ok(None);
            };
            if new.too_large() {
                return Err(Error::TooLarge {
                    width: new.width,
                    height: new.height,
                });
            }
            self.fresh = self.waiting;
            self.waiting = false;
            self.entered = !open.key;
            let same = self.description.as_ref().is_some_and(|old| {
                old.own_record == new.own_record
                    && old.record == new.record
                    && old.reordered == new.reordered
            });
            if !same {
                let new = Arc::new(new);
                self.description = Some(new.clone());
                description = Some(new);
            }
        } else if !open.changed.is_empty() {
            // Some cameras change a set between two key pictures. The decoder
            // must have it with this picture; the description follows with the
            // next key picture, because it begins a new decoder. How large it
            // makes the pictures is asked here all the same.
            let mut sizes = open.changed.iter().filter_map(|set| self.size(set));
            if let Some((width, height)) = sizes.find(|&(width, height)| too_large(width, height)) {
                return Err(Error::TooLarge { width, height });
            }
            let mut with_sets = BytesMut::with_capacity(body.len() + MAX_SET);
            for set in &open.changed {
                with_sets.put_u32(set.len() as u32);
                with_sets.put_slice(set);
            }
            with_sets.put_slice(&body);
            body = with_sets;
        }
        Ok(Some(Picture {
            key,
            gap_before: self.missing.take(),
            description,
            body: body.freeze(),
        }))
    }

    /// A picture is left out although it was wanted. Whatever leans on it goes
    /// with it, and the next one that comes says that something is missing,
    /// also where no packet was lost: a picture above the limit, or one whose
    /// sets never came.
    fn spoilt(&mut self) {
        self.dropped += 1;
        self.waiting = true;
        if self.description.is_some() {
            self.missing.get_or_insert(0);
        }
    }

    /// The size a sequence set gives its pictures; `None` for other sets.
    fn size(&self, set: &[u8]) -> Option<(u32, u32)> {
        match self.coding {
            Coding::H264 => h264::Sps::read(set).map(|sps| (sps.width, sps.height)),
            Coding::H265 => h265::Sps::read(set).map(|sps| (sps.width, sps.height)),
        }
    }

    /// The description of pictures that name the picture set `set`.
    fn describe(&self, set: u32) -> Option<Description> {
        let &(sequence, _) = self.sets.picture.get(&set)?;
        let sps = self.sets.sequence.get(&sequence)?;
        let pps: Vec<&[u8]> = self
            .sets
            .picture
            .values()
            .filter(|&&(above, _)| above == sequence)
            .map(|(_, set)| &set[..])
            .take(MAX_PICTURE_SETS)
            .collect();
        let epoch = self.description.as_ref().map_or(1, |old| old.epoch + 1);
        let description = match self.coding {
            Coding::H264 => {
                let read = h264::Sps::read(sps)?;
                let own_record = Bytes::from(h264::record(sps, &pps)?);
                let reordered = self.reordered || read.reordered.is_some_and(|count| count > 0);
                let clear = if reordered {
                    None
                } else {
                    h264::say_nothing_is_reordered(sps).and_then(|sps| h264::record(&sps, &pps))
                };
                Description {
                    epoch,
                    codec: Codec::H264,
                    name: read.codec(),
                    record: clear.map_or_else(|| own_record.clone(), Bytes::from),
                    own_record,
                    width: read.width,
                    height: read.height,
                    fps: read.fps.or(self.fps),
                    rate: 0,
                    channels: 0,
                    reordered,
                }
            }
            Coding::H265 => {
                let read = h265::Sps::read(sps)?;
                let vps = self.sets.video.get(&read.vps)?;
                let record = Bytes::from(h265::record(vps, sps, &pps)?);
                Description {
                    epoch,
                    codec: Codec::H265,
                    name: read.codec(),
                    own_record: record.clone(),
                    record,
                    width: read.width,
                    height: read.height,
                    fps: self.fps,
                    rate: 0,
                    channels: 0,
                    reordered: read.reordered > 0,
                }
            }
        };
        Some(description)
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
