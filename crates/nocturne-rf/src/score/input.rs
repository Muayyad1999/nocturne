//! Everything the score is computed from (`EngineInput`): the radio feature
//! stores it with each evaluation, so that an evaluation can be recomputed
//! from it, and the change engine recomputes a proposal's figures from the
//! proposal's own input.
//!
//! An input that never mentions the radios beside this one, the links it
//! could harm or a refusal is not one that says there are none: recomputed as
//! if it were, it would agree with any figure that rests on leaving them out.
//! It is refused, as the crate's documentation says of every stored type.

use serde::{Deserialize, Serialize};

use crate::channel::{Channel, ListRow};
use crate::need::{NeedInput, Sample};
use crate::rate::RateTable;
use crate::survey::{BinConstants, End, Survey};

/// One evaluation's input.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineInput {
    /// When the evaluation is made, milliseconds since the epoch. The engine
    /// reads no clock: rows 5 and 7 measure the surveys' ages from this, and a
    /// survey dated after it has an age nobody knows, which is never a fresh
    /// one.
    pub at: i64,
    pub link: LinkInput,
    /// The channels the radios say they may use, each with the radar
    /// detections recorded on it. The current channel is scored whether or
    /// not it is here; a channel given twice counts once, with its larger
    /// count.
    pub candidates: Vec<Candidate>,
    /// The operator's other links that share a site with this one: `harm`.
    pub others: Vec<OtherLink>,
    /// What the link achieved in its busy hours: one entry per busy hour of
    /// the evidence window, holding that hour's samples.
    pub achieved: Vec<Vec<Sample>>,
    /// Channels on which this link's own history shows it achieved its need:
    /// a tie-breaker.
    pub achieved_need_on: Vec<Channel>,
    /// The operator's exclusions, MHz, both ends included: a channel that
    /// lies on any part of one is not a target.
    pub exclude_mhz: Vec<(u32, u32)>,
    /// Licensed and coordinated spectrum, MHz, as `exclude_mhz`.
    pub licensed_mhz: Vec<(u32, u32)>,
    /// Channels this link was sent home from within the quarantine.
    pub quarantined: Vec<Channel>,
    /// What the caller assumed, by name ("the busy hours"): listed with the
    /// engine's own, and a proposal resting on any is a trial.
    pub assumed: Vec<String>,
    pub policy: Policy,
}

/// A link as the score sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkInput {
    pub id: String,
    /// The channel the link is on now.
    pub current: Channel,
    /// Spatial streams.
    pub nss: u32,
    /// The rate table of the radios' band; where the two radios' bands give
    /// different tables, the more limited of the two.
    pub rates: RateTable,
    pub need: NeedInput,
    pub master: EndInput,
    pub slave: EndInput,
}

impl LinkInput {
    pub fn end(&self, end: End) -> &EndInput {
        match end {
            End::Master => &self.master,
            End::Slave => &self.slave,
        }
    }
}

/// One end of a link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndInput {
    /// The signal this end receives from its peer, total over its chains: the
    /// median over the evidence window, dBm. `None`: not read, and then an end
    /// with a survey can score no channel. A blind end needs it only for a
    /// channel on which the operator's radios would add to its noise: their
    /// level can be held against its present figures only through the signal,
    /// and without one that channel cannot be scored.
    pub signal_dbm: Option<f64>,
    /// The surveys of this end in the evidence window. An end with at least
    /// one survey that did not fail is observed; any other end is blind.
    pub surveys: Vec<EvidenceSurvey>,
    /// Every address of the peer's radios: never an interferer in a survey of
    /// this end. Empty: not known, and then an end whose survey decoded a
    /// network can score no channel, because that network may be the peer
    /// (unless the survey was stored with the peer already out of it:
    /// `Survey::removed`).
    pub peer: Vec<String>,
    /// The operator's other radios at this end's site, one entry for each
    /// radio however many virtual interfaces it has. Never the link's own two,
    /// also where both its ends stand at one site: counted as an interferer,
    /// either would drown the channel in use, and any other could read as a
    /// gain. The engine cannot leave them out itself, because a second radio of
    /// the same device on the same channel does interfere, and `peer` holds
    /// its address too.
    pub own: Vec<OwnRadio>,
    /// A blind end's figures on the current channel now, which stand in for
    /// every candidate. `None`: not read.
    pub present: Option<Present>,
    /// Days in the evidence window holding passive observations of the
    /// current channel at this end in the link's busy hours (row 6).
    pub passive_busy_days: u32,
    /// What Nocturne could read of this end's radio. `None`: this end cannot
    /// be asked (it is not in the inventory, or cannot be read), and nothing
    /// of its list, country or power mode is known: a slave's makes the link
    /// master only; a master's makes every proposal a recommendation for
    /// whoever controls it, which Nocturne cannot write.
    pub radio: Option<RadioFacts>,
}

/// A survey of one end, as the evidence holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceSurvey {
    pub survey: Survey,
    /// Its start fell inside the link's busy hours, by the machine's local
    /// clock: the engine has neither.
    pub in_busy_hours: bool,
    /// How far that clock stood from UTC at its start, seconds east. Row 5
    /// counts days, and a day is the machine's own.
    pub utc_offset_s: i32,
    /// What the evaluation made when this survey was stored concluded.
    /// `None`: this evaluation is that one.
    pub verdict: Option<Verdict>,
}

/// What an evaluation concluded, as row 5 counts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// The gain qualified that day.
    pub qualified: bool,
    pub best: Option<Channel>,
}

/// One of the operator's radios at an end's site.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnRadio {
    /// How the evaluation names it ("TOWER-A/wlan2").
    pub name: String,
    /// Its addresses. A network a survey of this end heard from one of them is
    /// this radio: left out of the bins, and counted here instead.
    pub addresses: Vec<String>,
    /// The channel it is on.
    pub channel: Channel,
    /// The level it produces in this end's receiver on the same channel, dBm,
    /// where a survey once measured it. A survey in this evidence that hears
    /// it measures it as well, and the stronger counts; with neither, the
    /// policy's `own_coupled_dbm` stands in, as an assumption.
    pub coupled_dbm: Option<f64>,
    /// A person declared that it transmits in this link's synchronised
    /// phase: it is not counted.
    pub synchronised: bool,
}

/// A blind end's figures on the current channel.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Present {
    pub quiet_snr_db: f64,
    pub busy_snr_db: f64,
    /// The busy fraction, 0 to 1.
    pub busy: f64,
    /// The width they were measured at.
    pub width_mhz: u32,
}

/// What Nocturne read of a radio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RadioFacts {
    /// The device's own list of the channels it may use. `None`: it could
    /// not be read.
    pub allowed: Option<AllowedList>,
    /// Whether the radio lowers its own power where its list says it must.
    /// `None`: its power mode was not read, and is taken as one that does
    /// not: unknown is not "no".
    pub bounds_power: Option<bool>,
    pub country: Option<String>,
    /// The sentence of every refusal of the profile that holds for this
    /// radio.
    pub refused: Vec<String>,
    /// A slave's list of places to look. `None`: not read, or a master.
    pub scan: Option<ScanList>,
    /// The device's restriction words that mean "not outdoors" (the
    /// profile's `indoor_only`).
    pub indoor_only: Vec<String>,
    /// The radio says it is installed indoors.
    pub installed_indoors: bool,
}

/// A device's own list of allowed channels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AllowedList {
    pub rows: Vec<ListRow>,
    /// The read has met output recorded from a real device. Until it has,
    /// the list is treated exactly as one that could not be read.
    pub checked: bool,
}

/// A slave's list of places to look.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanList {
    /// The plain frequencies in the configured list, MHz.
    pub plain_mhz: Vec<u32>,
    /// The list the device says it walks, where that read is checked.
    pub effective_mhz: Option<Vec<u32>>,
}

/// A channel the radios may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub channel: Channel,
    /// Radar detections recorded on it at either site in the last 30 days.
    pub detections: u32,
}

/// Another of the operator's links that shares a site with this one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OtherLink {
    /// That link, on its own current channel. Its own lists do not hold this
    /// link's radios: `couplings` does.
    pub link: LinkInput,
    /// This link's radios as that link's receivers hear them; each moves with
    /// this link.
    pub couplings: Vec<Coupling>,
}

/// One of this link's radios, as heard at an end of another link.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Coupling {
    /// The end of the other link it is heard at.
    pub end: End,
    pub name: String,
    /// Its addresses, as the other link's surveys would hear it.
    pub addresses: Vec<String>,
    /// As `OwnRadio::coupled_dbm`.
    pub coupled_dbm: Option<f64>,
    pub synchronised: bool,
}

/// The policy the score is computed with: the `radio` settings, and the
/// leak, which is profile data. Every number here is shown to the operator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    pub headroom: f64,
    pub mac_efficiency: f64,
    /// Rule 7: a channel whose quiet or busy signal-to-noise is under the
    /// lowest modulation's plus this is not a target.
    pub fade_margin_db: f64,
    /// The level an operator's radio at the same site produces where no
    /// survey measured it.
    pub own_coupled_dbm: f64,
    pub min_gain: f64,
    pub min_ratio: f64,
    /// Row 1.
    pub sufficient: f64,
    /// Row 4.
    pub explained_within: f64,
    /// Rows 5 and 7.
    pub persistence: Persistence,
    /// Row 7.
    pub survey_max_age_h: u32,
    /// Row 6: days with passive observations of the current channel in the
    /// busy hours, at each end.
    pub coverage_days: u32,
    /// `quiet_bin_dbm`, `assumed_busy` and `assumed_level_db`.
    #[serde(flatten)]
    pub bins: BinConstants,
    /// How much of a transmitter's power leaks to a channel this far away,
    /// nearest first; nothing leaks from the last `under_mhz` on.
    pub leak: Vec<Leak>,
}

/// Row 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Persistence {
    pub days: u32,
    pub window_days: u32,
}

/// `leak(gap) = db` for a gap under `under_mhz` (and over the step before).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leak {
    pub under_mhz: u32,
    pub db: f64,
}
