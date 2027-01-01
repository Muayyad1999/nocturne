//! Channels, the stretch of spectrum each one spans, and which rows of a
//! device's own list a channel lies on.
//!
//! A channel is a control frequency, a width, and where the control channel
//! sits in it (`docs/dev/spec-radio.md`, "Words" and "Typed targets"). Its
//! centre is the control frequency plus the offset, and it spans
//! `[centre - width/2, centre + width/2)`: half-open, so two channels side by
//! side share no spectrum. Edges are held in kHz, which keeps the edges of a
//! 5 MHz channel (half a megahertz off the grid) exact.
//!
//! A row of a device's list names a control frequency, which is a 20 MHz
//! channel of its own. A channel's span covers a row when the two overlap at
//! all: the radar and power rules hold for every piece of spectrum the
//! channel transmits on, and the control row alone is not enough ("a 40 MHz
//! channel moved to the top of a block puts its other half on rows nobody
//! read"). A span that only touches a row at its edge does not cover it.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The width of the channel a control frequency names, and of each row of a
/// device's list: "the 20 MHz primary channel a platform configures".
pub const CONTROL_WIDTH_MHZ: u32 = 20;

/// The width of a survey bin: bin `k` is `[k, k + 5)` MHz.
pub const BIN_MHZ: u32 = 5;

/// The widest channel any radio standard defines: 802.11ay bonds four
/// 2.16 GHz channels. A width a device reports beyond it describes no
/// channel, and a survey does not lay it over the bins: one row misread that
/// way would be heard on every channel of the band.
pub const MAX_WIDTH_MHZ: u32 = 8_640;

/// Above every band a radio link uses: the highest, the D band, ends at
/// 174.8 GHz. Spectrum past it is in no bin, whatever a device printed. With
/// no such end, two scans of three thousand wide networks, each network at a
/// frequency of its own somewhere under `u32::MAX`, took two gigabytes of
/// bins.
pub const MAX_FREQUENCY_MHZ: u32 = 200_000;

/// A channel: written `5795/40`, centre and width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Channel {
    /// The 20 MHz primary channel the platform configures, in MHz.
    pub control_mhz: u32,
    /// The width of the whole channel, in MHz.
    pub width_mhz: u32,
    /// The centre of the channel less the control frequency, in MHz.
    pub offset_mhz: i32,
}

impl Channel {
    pub fn new(control_mhz: u32, width_mhz: u32, offset_mhz: i32) -> Channel {
        Channel {
            control_mhz,
            width_mhz,
            offset_mhz,
        }
    }

    /// Why no radio can be on it; `None` where one can. It has no width, or
    /// one wider than any radio's; or its control channel does not sit in it
    /// (where it is the narrower of the two, it does not sit in its control
    /// channel). Width and offset are what a device printed, and for a network
    /// what a stranger's beacon says of itself.
    pub fn fault(&self) -> Option<String> {
        if !(1..=MAX_WIDTH_MHZ).contains(&self.width_mhz) {
            return Some(format!("{} MHz wide", self.width_mhz));
        }
        // Half of what one is wider than the other, on each side of centre.
        let room = self.width_mhz.abs_diff(CONTROL_WIDTH_MHZ);
        if self.offset_mhz.unsigned_abs() > room / 2 {
            return Some(format!(
                "{} MHz is no control channel of {}",
                self.control_mhz,
                self.span()
            ));
        }
        None
    }

    /// The centre frequency, in MHz.
    pub fn centre_mhz(&self) -> i64 {
        i64::from(self.control_mhz) + i64::from(self.offset_mhz)
    }

    /// `[centre - width/2, centre + width/2)`.
    pub fn span(&self) -> Span {
        let centre = self.centre_mhz() * 1000;
        let half = i64::from(self.width_mhz) * 500;
        Span {
            lo_khz: centre - half,
            hi_khz: centre + half,
        }
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.centre_mhz(), self.width_mhz)
    }
}

/// A half-open stretch of spectrum, `[lo, hi)`, in kHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub lo_khz: i64,
    pub hi_khz: i64,
}

impl Span {
    pub fn is_empty(&self) -> bool {
        self.hi_khz <= self.lo_khz
    }

    /// Whether the two share any spectrum. Spans that meet at an edge do
    /// not, and an empty span shares nothing with anything.
    pub fn overlaps(&self, other: &Span) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.lo_khz < other.hi_khz
            && other.lo_khz < self.hi_khz
    }

    /// The survey bins this span lies on, lowest first: every `k` (a multiple
    /// of 5 MHz) whose bin `[k, k + 5)` it overlaps. A span on the 5 MHz grid
    /// lies on exactly the bins inside it. Spectrum below zero or past
    /// [`MAX_FREQUENCY_MHZ`] names none.
    pub fn bins(&self) -> Vec<u32> {
        let mut bins = Vec::new();
        if self.is_empty() {
            return bins;
        }
        let step = i64::from(BIN_MHZ) * 1000;
        let mut lo = self.lo_khz.max(0).div_euclid(step) * step;
        let hi = self.hi_khz.min(i64::from(MAX_FREQUENCY_MHZ) * 1000);
        while lo < hi {
            bins.extend(u32::try_from(lo / 1000));
            lo += step;
        }
        bins
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{} MHz", Mhz(self.lo_khz), Mhz(self.hi_khz))
    }
}

/// kHz written as MHz, with only the decimals it needs.
struct Mhz(i64);

impl fmt::Display for Mhz {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let khz = self.0.unsigned_abs();
        let (whole, frac) = (khz / 1000, khz % 1000);
        if frac == 0 {
            write!(f, "{sign}{whole}")
        } else {
            let frac = format!("{frac:03}");
            write!(f, "{sign}{whole}.{}", frac.trim_end_matches('0'))
        }
    }
}

/// Whether a channel is one on which the device must listen for radar.
/// Only the device says which; a channel it did not mark is `Unknown`, and
/// unknown is treated as radar everywhere a decision is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Radar {
    Radar,
    NotRadar,
    Unknown,
}

/// A row of a device's own list of allowed channels: the drivers'
/// `radio::AllowedRow`, as the engine takes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListRow {
    /// The control frequency the row names, in MHz.
    pub control_mhz: u32,
    /// The widths the device allows with this control frequency.
    pub widths: Vec<u32>,
    /// `Some(true)` marked radar, `Some(false)` marked not radar, `None`: the
    /// device printed no mark.
    pub radar: Option<bool>,
    /// The power the device permits on this row, in dBm. `None`: no figure.
    pub max_power_dbm: Option<i32>,
    /// The device's own restriction words for the row.
    pub restrictions: Vec<String>,
}

impl ListRow {
    /// The 20 MHz channel the row names: `[control - 10, control + 10)`.
    pub fn span(&self) -> Span {
        Channel::new(self.control_mhz, CONTROL_WIDTH_MHZ, 0).span()
    }
}

/// What a device's own list says of the spectrum a channel spans.
#[derive(Clone, Debug, PartialEq)]
pub struct Spanned<'a> {
    /// The channel's span.
    pub span: Span,
    /// Every row the span covers, in the list's order.
    pub rows: Vec<&'a ListRow>,
    /// The stretches of the span that no row of the list covers.
    pub unlisted: Vec<Span>,
}

impl Spanned<'_> {
    /// `Radar` when any covered row is marked radar; otherwise `Unknown` when
    /// any covered row carries no mark, or a stretch of the span is in no row
    /// at all; `NotRadar` only when rows cover the whole span and every one
    /// is marked not radar.
    pub fn radar(&self) -> Radar {
        if self.rows.iter().any(|row| row.radar == Some(true)) {
            return Radar::Radar;
        }
        let all_marked_clear = self.rows.iter().all(|row| row.radar == Some(false));
        if self.rows.is_empty() || !self.unlisted.is_empty() || !all_marked_clear {
            return Radar::Unknown;
        }
        Radar::NotRadar
    }

    /// The lowest power figure among the covered rows: the score's
    /// `row(o, x)`. `None` (the permitted power is not known) when a covered
    /// row has no figure, or a stretch of the span is in no row.
    pub fn power_dbm(&self) -> Option<i32> {
        if self.rows.is_empty() || !self.unlisted.is_empty() {
            return None;
        }
        let mut lowest: Option<i32> = None;
        for row in &self.rows {
            let figure = row.max_power_dbm?;
            lowest = Some(lowest.map_or(figure, |low| low.min(figure)));
        }
        lowest
    }

    /// Whether every stretch of the span lies on some row of the list.
    pub fn fully_listed(&self) -> bool {
        !self.rows.is_empty() && self.unlisted.is_empty()
    }
}

/// Which rows of a device's own list `channel` spans: the one function the
/// planner's radar and power refusals and the score's power term read.
pub fn rows_spanned<'a>(channel: &Channel, rows: &'a [ListRow]) -> Spanned<'a> {
    let span = channel.span();
    let covered: Vec<&ListRow> = rows
        .iter()
        .filter(|row| row.span().overlaps(&span))
        .collect();
    let unlisted = uncovered(span, covered.iter().map(|row| row.span()));
    Spanned {
        span,
        rows: covered,
        unlisted,
    }
}

/// The stretches of `span` that none of `pieces` covers.
fn uncovered(span: Span, pieces: impl Iterator<Item = Span>) -> Vec<Span> {
    let mut pieces: Vec<Span> = pieces.collect();
    pieces.sort_by_key(|piece| (piece.lo_khz, piece.hi_khz));
    let mut gaps = Vec::new();
    let mut from = span.lo_khz;
    for piece in pieces {
        if piece.lo_khz > from {
            gaps.push(Span {
                lo_khz: from,
                hi_khz: piece.lo_khz.min(span.hi_khz),
            });
        }
        from = from.max(piece.hi_khz);
        if from >= span.hi_khz {
            break;
        }
    }
    if from < span.hi_khz {
        gaps.push(Span {
            lo_khz: from,
            hi_khz: span.hi_khz,
        });
    }
    gaps.retain(|gap| !gap.is_empty());
    gaps
}
