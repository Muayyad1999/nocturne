//! Surveys, and the bins a survey becomes (`docs/dev/spec-radio.md`,
//! "Surveys" and "Inputs").
//!
//! A survey of one end is turned into 5 MHz bins, `[k, k + 5)` MHz. Each bin
//! holds a quiet level `q`, a busy level `p`, a busy fraction `b` and a state
//! that says how much of that was measured:
//!
//! * `measured`: the busy fraction and both levels were measured;
//! * `level_assumed`: the busy fraction was measured and the level was not,
//!   so the level is the noise floor plus a default. It counts as `heard`,
//!   never as a measurement;
//! * `heard`: a transmitter was decoded there, this strong, and nothing is
//!   known of how often it sends, so its busy fraction is a default;
//! * `nothing_decoded`: the survey walked the bin and decoded nothing, which
//!   says nothing of what it cannot decode.
//!
//! A bin no survey covered is not in [`Bins`] at all: unknown, never quiet.
//!
//! Several surveys of one end become one set of bins by the worst bin, never
//! the newest and never the mean ([`combine`]).
//!
//! What the specification leaves open and this module decides, each on the
//! side that fails closed:
//!
//! * a `usage` row is the channel centred on its frequency, as wide as the
//!   row says or 20 MHz; a `spectrum` row's figures belong to the bin its
//!   frequency falls in, and several rows in one bin give it the worst of
//!   them;
//! * a decoded network wider than 20 MHz whose offset the survey did not give,
//!   or gave as one that puts it beside the channel it was decoded on, is
//!   heard on every bin any placement of it would occupy, at the level its own
//!   width spreads its signal to; one with no signal figure is heard at an
//!   assumed level, flagged as such;
//! * a busy fraction measured beside an assumed level takes part in the worst
//!   busy fraction, so that a quiet measurement taken at 03:00 cannot stand
//!   for a busy one taken at 21:00 because the 21:00 one printed no level;
//!   and the bin stays `level_assumed` whatever level another hour measured;
//! * a busy share under 0 %, or a spectrum row whose peak lies under its own
//!   average, contradicts itself and measures nothing;
//! * a width of 0, or wider than any radio's ([`MAX_WIDTH_MHZ`]), is no
//!   channel: a usage row with one measures nothing, a network with one is
//!   heard on its control channel alone, as one whose width was not given is,
//!   and a working channel with one spreads no floor;
//! * a frequency above every radio's ([`MAX_FREQUENCY_MHZ`]) is in no bin: a
//!   row or a network there measures nothing.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::channel::{BIN_MHZ, CONTROL_WIDTH_MHZ, Channel, MAX_FREQUENCY_MHZ, MAX_WIDTH_MHZ, Span};
use crate::level::{db, lin};

/// Which end of a link a survey looked from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Master,
    Slave,
}

/// What a survey measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measures {
    /// Transmitters the radio could decode, with their strength: blind to
    /// everything else, and no airtime.
    Networks,
    /// Per channel, the share of time busy and a noise floor.
    Usage,
    /// Power per frequency.
    Spectrum,
}

/// What a survey can be shown to have walked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coverage {
    /// `false`: what it walked cannot be shown (a scan list of `default` or a
    /// named list), and it rules no channel in.
    pub known: bool,
    /// The control frequencies it walked, each a 20 MHz channel.
    pub control_mhz: Vec<u32>,
}

/// One survey of one end: kept by the change engine in the target's result,
/// mirrored as a document by the radio feature.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Survey {
    pub id: String,
    pub link_id: Option<String>,
    pub device_id: String,
    pub interface: String,
    pub end: End,
    /// The change that ran it: raw output, approval and transcript are there.
    pub change_id: String,
    /// The profile's survey id.
    pub survey: String,
    pub measures: Measures,
    /// Milliseconds since the epoch.
    pub started_at: i64,
    pub finished_at: i64,
    /// Measured from the other end's peer uptime. `None`: could not be
    /// measured.
    pub outage_s: Option<u32>,
    pub covered: Coverage,
    pub rows: Vec<SurveyRow>,
    pub networks: Vec<SurveyNetwork>,
    /// Addresses left out because they are this link's own peer.
    pub removed: Vec<String>,
    pub ok: bool,
    pub error: Option<String>,
    /// The parser has not met output recorded from a real device.
    pub unverified: bool,
    /// The radio's own noise floor on its working channel, read with the
    /// survey: the quiet level of a `networks` survey. `None`: not reported.
    pub noise_floor_dbm: Option<i32>,
    /// The channel the radio was working on when that floor was read; its
    /// width says how many bins the floor is spread over.
    pub working: Option<Channel>,
}

/// One row of a `usage` or `spectrum` survey.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SurveyRow {
    pub control_mhz: u32,
    pub width_mhz: Option<u32>,
    pub busy_pct: Option<f64>,
    pub noise_floor_dbm: Option<f64>,
    pub networks: Option<u32>,
    /// The strongest level the survey measured on the channel.
    pub max_signal_dbm: Option<f64>,
    pub avg_dbm: Option<f64>,
    pub peak_dbm: Option<f64>,
}

/// A transmitter a `networks` survey decoded. Its names were chosen by
/// strangers: data to show as text, never used to decide anything.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SurveyNetwork {
    pub address: String,
    pub ssid: Option<String>,
    pub name: Option<String>,
    pub control_mhz: u32,
    pub width_mhz: Option<u32>,
    pub offset_mhz: Option<i32>,
    pub signal_dbm: Option<i32>,
    pub noise_floor_dbm: Option<i32>,
    /// One of the operator's own radios, matched by MAC against collected
    /// `radio` rows.
    pub own: bool,
}

/// The addresses of a link's own peer, which no survey of the link counts
/// as an interferer: its `peer_mac`, and every address of the peer device's
/// radios that the inventory knows (virtual access points on a master's
/// radio among them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    addresses: BTreeSet<String>,
}

impl Peer {
    pub fn new<I, S>(addresses: I) -> Peer
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        Peer {
            addresses: addresses
                .into_iter()
                .map(|address| normalise(address.as_ref()))
                .filter(|address| !address.is_empty())
                .collect(),
        }
    }

    /// No address to know it by: nothing it sends can be told from an
    /// interferer.
    pub fn is_empty(&self) -> bool {
        self.addresses.is_empty()
    }

    /// Whether `address` is one of the peer's, whichever way a MAC is
    /// written (`AA:BB:..`, `aa-bb-..`, `aabb.cc..`).
    pub fn is_peer(&self, address: &str) -> bool {
        let address = normalise(address);
        !address.is_empty() && self.addresses.contains(&address)
    }
}

/// A MAC as twelve lowercase hex digits; anything else as written, trimmed
/// and in lowercase.
fn normalise(address: &str) -> String {
    let address = address.trim();
    let only_mac_characters = address
        .chars()
        .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '-' | '.'));
    let hex: String = address
        .chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if only_mac_characters && hex.len() == 12 {
        hex
    } else {
        address.to_ascii_lowercase()
    }
}

/// The defaults the binning uses: policy, held as settings by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BinConstants {
    /// The level of a bin with nothing in it, where the device reports no
    /// noise floor: `quiet_bin`.
    pub quiet_bin_dbm: f64,
    /// The busy fraction of a bin where a network was decoded:
    /// `assumed_busy`.
    pub assumed_busy: f64,
    /// How far above the noise floor a busy level nobody measured is put.
    pub assumed_level_db: f64,
}

/// How much of a bin's figures was measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinState {
    Measured,
    LevelAssumed,
    Heard,
    NothingDecoded,
}

impl BinState {
    /// The evidence the state counts as: `level_assumed` counts as `heard`.
    pub fn counts_as(self) -> BinState {
        match self {
            BinState::LevelAssumed => BinState::Heard,
            state => state,
        }
    }

    /// Measured over heard over nothing decoded. A busy fraction that was
    /// measured beside an assumed level ranks with the measured ones when
    /// surveys are combined, so that it takes part in the worst busy
    /// fraction; its state still says the level was assumed.
    fn rank(self) -> u8 {
        match self {
            BinState::Measured | BinState::LevelAssumed => 3,
            BinState::Heard => 2,
            BinState::NothingDecoded => 1,
        }
    }
}

/// One 5 MHz bin of one end.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bin {
    /// The quiet level, dBm.
    pub q_dbm: f64,
    /// The busy level, dBm.
    pub p_dbm: f64,
    /// The busy fraction, 0 to 1.
    pub b: f64,
    pub state: BinState,
    /// `q` is `quiet_bin`: the device reported no noise floor ("noise floor
    /// assumed").
    pub q_assumed: bool,
    /// `p` was put at the noise floor plus a default, not measured or heard.
    pub p_assumed: bool,
    /// A survey that measured this bin was taken inside the link's busy
    /// hours. Only a `measured` survey sets it.
    pub measured_in_busy_hours: bool,
}

/// One end's bins, keyed by `k` in MHz: the bin `[k, k + 5)`. A bin that is
/// absent is unknown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Bins(BTreeMap<u32, Bin>);

impl Bins {
    pub fn new() -> Bins {
        Bins::default()
    }

    pub fn get(&self, k: u32) -> Option<&Bin> {
        self.0.get(&k)
    }

    /// The state of bin `k`; `None`: no survey covered it.
    pub fn state(&self, k: u32) -> Option<BinState> {
        self.0.get(&k).map(|bin| bin.state)
    }

    pub fn iter(&self) -> impl Iterator<Item = (u32, &Bin)> {
        self.0.iter().map(|(k, bin)| (*k, bin))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Puts `bin` at `k`, combined by the worst with what is there.
    pub fn add(&mut self, k: u32, bin: Bin) {
        self.0
            .entry(k)
            .and_modify(|there| *there = worst(*there, bin))
            .or_insert(bin);
    }
}

impl FromIterator<(u32, Bin)> for Bins {
    fn from_iter<T: IntoIterator<Item = (u32, Bin)>>(iter: T) -> Bins {
        let mut bins = Bins::new();
        for (k, bin) in iter {
            bins.add(k, bin);
        }
        bins
    }
}

/// Several surveys of one end as one set of bins, by the worst bin: per bin,
/// among the surveys that cover it, where any measured its busy fraction the
/// largest `b`, `p` and `q` among those, `level_assumed` if any of them
/// printed no level; otherwise the strongest network heard; otherwise nothing
/// decoded. The order the surveys come in does not matter.
pub fn combine<'a>(surveys: impl IntoIterator<Item = &'a Bins>) -> Bins {
    let mut out = Bins::new();
    for bins in surveys {
        for (k, bin) in bins.iter() {
            out.add(k, *bin);
        }
    }
    out
}

/// The worse of two bins of one end.
fn worst(a: Bin, b: Bin) -> Bin {
    let (ra, rb) = (a.state.rank(), b.state.rank());
    match ra.cmp(&rb) {
        Ordering::Greater => over(a, b),
        Ordering::Less => over(b, a),
        Ordering::Equal => {
            let (q_dbm, q_assumed) = larger((a.q_dbm, a.q_assumed), (b.q_dbm, b.q_assumed));
            let (p_dbm, p_assumed) = larger((a.p_dbm, a.p_assumed), (b.p_dbm, b.p_assumed));
            match ra {
                // Where either was busy at an hour whose level nobody
                // measured, the bin stays an assumption: a level measured at
                // another hour does not say how strong it was then.
                3 => Bin {
                    q_dbm,
                    p_dbm,
                    b: a.b.max(b.b),
                    state: if a.state == BinState::LevelAssumed || b.state == BinState::LevelAssumed
                    {
                        BinState::LevelAssumed
                    } else {
                        BinState::Measured
                    },
                    q_assumed,
                    p_assumed,
                    measured_in_busy_hours: a.measured_in_busy_hours || b.measured_in_busy_hours,
                },
                2 => Bin {
                    q_dbm,
                    p_dbm,
                    b: a.b.max(b.b),
                    state: BinState::Heard,
                    q_assumed,
                    p_assumed,
                    measured_in_busy_hours: false,
                },
                _ => Bin {
                    q_dbm,
                    p_dbm: q_dbm,
                    b: 0.0,
                    state: BinState::NothingDecoded,
                    q_assumed,
                    p_assumed: false,
                    measured_in_busy_hours: false,
                },
            }
        }
    }
}

/// `strong` over a bin of a lower rank. Where anything measured the bin,
/// what was only heard or decoded nothing is not counted; a network heard
/// keeps the higher quiet level of the two.
fn over(strong: Bin, weak: Bin) -> Bin {
    if strong.state.rank() == 3 {
        return strong;
    }
    let (q_dbm, q_assumed) = larger(
        (strong.q_dbm, strong.q_assumed),
        (weak.q_dbm, weak.q_assumed),
    );
    Bin {
        q_dbm,
        q_assumed,
        ..strong
    }
}

/// The larger level with its flag; on a tie, assumed only if both are.
fn larger(a: (f64, bool), b: (f64, bool)) -> (f64, bool) {
    if a.0 > b.0 {
        a
    } else if b.0 > a.0 {
        b
    } else {
        (a.0, a.1 && b.1)
    }
}

impl Survey {
    /// Takes the link's own peer out of the networks, and records each
    /// address taken out in `removed`. Left in, a slave's scan of its own
    /// channel hears its master at the link's signal and every other
    /// channel looks like a gain.
    pub fn take_out_peer(&mut self, peer: &Peer) {
        let networks = std::mem::take(&mut self.networks);
        for network in networks {
            if peer.is_peer(&network.address) {
                if !self.removed.contains(&network.address) {
                    self.removed.push(network.address);
                }
            } else {
                self.networks.push(network);
            }
        }
    }

    /// The survey as bins. The peer's networks are left out here too, so no
    /// stored survey can be binned with the link's own peer in it.
    /// `in_busy_hours`: the survey's own start time fell inside the link's
    /// busy hours, as the evaluation stores them. A survey that failed
    /// measured nothing: no bins.
    pub fn bins(&self, peer: &Peer, constants: &BinConstants, in_busy_hours: bool) -> Bins {
        if !self.ok {
            return Bins::new();
        }
        match self.measures {
            Measures::Usage => self.usage_bins(constants, in_busy_hours),
            Measures::Spectrum => self.spectrum_bins(in_busy_hours),
            Measures::Networks => self.network_bins(peer, constants),
        }
    }

    /// q: the noise floor spread per bin; p: the strongest level spread per
    /// bin; b: the busy share. A busy share of 0 is quiet (`p = q`); a busy
    /// share above 0 with no level is `level_assumed`.
    fn usage_bins(&self, constants: &BinConstants, in_busy_hours: bool) -> Bins {
        let mut bins = Bins::new();
        for row in &self.rows {
            // A row with no busy share measured nothing a bin can hold, nor
            // did one busy less than never: read as 0 it would be a quiet,
            // measured channel.
            let Some(busy_pct) = finite(row.busy_pct).filter(|busy| *busy >= 0.0) else {
                continue;
            };
            let b = (busy_pct / 100.0).clamp(0.0, 1.0);
            let width = row.width_mhz.unwrap_or(CONTROL_WIDTH_MHZ);
            if width > MAX_WIDTH_MHZ {
                continue;
            }
            let keys = Channel::new(row.control_mhz, width, 0).span().bins();
            if keys.is_empty() {
                continue;
            }
            let spread = db(keys.len() as f64);
            let (q_dbm, q_assumed) = match finite(row.noise_floor_dbm) {
                Some(floor) => (floor - spread, false),
                None => (constants.quiet_bin_dbm, true),
            };
            let (p_dbm, state) = if b <= 0.0 {
                (q_dbm, BinState::Measured)
            } else if let Some(level) = finite(row.max_signal_dbm) {
                (level - spread, BinState::Measured)
            } else {
                (q_dbm + constants.assumed_level_db, BinState::LevelAssumed)
            };
            let bin = Bin {
                q_dbm,
                p_dbm,
                b,
                state,
                q_assumed,
                p_assumed: state == BinState::LevelAssumed,
                measured_in_busy_hours: in_busy_hours && state == BinState::Measured,
            };
            for k in keys {
                bins.add(k, bin);
            }
        }
        bins
    }

    /// q: the lowest average seen on the band; p: the peak; b: how far the
    /// average stands above q against how far the peak does, in power.
    fn spectrum_bins(&self, in_busy_hours: bool) -> Bins {
        let rows: Vec<(u32, f64, f64)> = self
            .rows
            .iter()
            .filter(|row| row.control_mhz < MAX_FREQUENCY_MHZ)
            .filter_map(|row| {
                let k = row.control_mhz - row.control_mhz % BIN_MHZ;
                let (avg, peak) = (finite(row.avg_dbm)?, finite(row.peak_dbm)?);
                // A peak under its own average contradicts itself, and where
                // it is also at the band's floor the busy fraction below
                // would come out 0: a busy bin read as quiet.
                (peak >= avg).then_some((k, avg, peak))
            })
            .collect();
        let Some(q_dbm) = rows.iter().map(|row| row.1).reduce(f64::min) else {
            return Bins::new();
        };
        let quiet = lin(q_dbm);
        let mut bins = Bins::new();
        for (k, avg, peak) in rows {
            let above = lin(peak) - quiet;
            let b = if above > 0.0 {
                ((lin(avg) - quiet) / above).clamp(0.0, 1.0)
            } else {
                0.0
            };
            bins.add(
                k,
                Bin {
                    q_dbm,
                    p_dbm: peak,
                    b,
                    state: BinState::Measured,
                    q_assumed: false,
                    p_assumed: false,
                    measured_in_busy_hours: in_busy_hours,
                },
            );
        }
        bins
    }

    /// q: the radio's own noise floor on its working channel, spread per bin,
    /// or `quiet_bin` where it reports none. Where a network was decoded:
    /// `heard`, at its signal spread per bin, busy `assumed_busy`. Every
    /// other covered bin: `nothing_decoded`. Nothing else is known.
    fn network_bins(&self, peer: &Peer, constants: &BinConstants) -> Bins {
        let (q_dbm, q_assumed) = self.floor_per_bin(constants);
        let mut bins = Bins::new();
        if self.covered.known {
            for &control in &self.covered.control_mhz {
                for k in Channel::new(control, CONTROL_WIDTH_MHZ, 0).span().bins() {
                    bins.add(
                        k,
                        Bin {
                            q_dbm,
                            p_dbm: q_dbm,
                            b: 0.0,
                            state: BinState::NothingDecoded,
                            q_assumed,
                            p_assumed: false,
                            measured_in_busy_hours: false,
                        },
                    );
                }
            }
        }
        for network in &self.networks {
            if peer.is_peer(&network.address) {
                continue;
            }
            let (span, own_bins) = heard_on(network);
            if own_bins == 0 {
                continue;
            }
            let (p_dbm, p_assumed) = match network.signal_dbm {
                Some(signal) => (f64::from(signal) - db(own_bins as f64), false),
                None => (q_dbm + constants.assumed_level_db, true),
            };
            let heard = Bin {
                q_dbm,
                p_dbm,
                b: constants.assumed_busy.clamp(0.0, 1.0),
                state: BinState::Heard,
                q_assumed,
                p_assumed,
                measured_in_busy_hours: false,
            };
            for k in span.bins() {
                bins.add(k, heard);
            }
        }
        bins
    }

    fn floor_per_bin(&self, constants: &BinConstants) -> (f64, bool) {
        let bins = self
            .working
            .filter(|working| working.width_mhz <= MAX_WIDTH_MHZ)
            .map_or(0, |working| working.span().bins().len());
        match self.noise_floor_dbm {
            Some(floor) if bins > 0 => (f64::from(floor) - db(bins as f64), false),
            _ => (constants.quiet_bin_dbm, true),
        }
    }
}

/// The stretch of spectrum a decoded network may lie on, and how many bins
/// its own width is. With its offset, or 20 MHz or narrower, that is one place;
/// wider with no offset, every place its control channel could hold within it;
/// with no width that is one, the 20 MHz of its control channel. Whatever it
/// says of itself, that includes the channel it was decoded on.
///
/// Those places are 20 MHz apart at most and each is wider than that, so they
/// are one stretch, and are given as one: the widest network has 432 of them,
/// and two scans that listed a thousand such networks each took a minute and a
/// half to score when they were laid over the bins place by place.
pub(crate) fn heard_on(network: &SurveyNetwork) -> (Span, usize) {
    let at = |width, offset| Channel::new(network.control_mhz, width, offset);
    let one = |channel: Channel| (channel.span(), channel.span().bins().len());
    // Not given, none at all, or wider than any radio's: such a width places
    // it nowhere, and no offset does without one. It was decoded on its
    // control channel, and is heard there: left out, the channel somebody is
    // on would read as one where nothing was decoded.
    let Some(width) = network
        .width_mhz
        .filter(|width| (1..=MAX_WIDTH_MHZ).contains(width))
    else {
        return one(at(CONTROL_WIDTH_MHZ, 0));
    };
    // An offset that puts it beside its own control channel says no more of
    // where it lies than none does.
    let given = network.offset_mhz.map(|offset| at(width, offset));
    if let Some(channel) = given.filter(|channel| channel.fault().is_none()) {
        return one(channel);
    }
    if width <= CONTROL_WIDTH_MHZ {
        return one(at(width, 0));
    }
    // The highest place has the control channel at its bottom, and the lowest
    // at its top.
    let control = at(CONTROL_WIDTH_MHZ, 0).span();
    let own = i64::from(width) * 1000;
    let highest = Span {
        lo_khz: control.lo_khz,
        hi_khz: control.lo_khz + own,
    };
    let span = Span {
        lo_khz: control.hi_khz - own,
        ..highest
    };
    (span, highest.bins().len())
}

fn finite(x: Option<f64>) -> Option<f64> {
    x.filter(|x| x.is_finite())
}
