//! What the methods of this feature answer.
//!
//! These types are the contract the interface and the assistant are written
//! against (`docs/dev/spec-radio.md`, "RPC, events and settings";
//! `docs/dev/features/radio.md` lists what this delivery adds to it). A
//! field that is not known is `null`, never a default that could be read as
//! an answer.

use nocturne_drivers::model::{Radio, RadioPeer, RadioRole};
use nocturne_rf::Channel;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Two radios that serve each other and nobody else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RadioLink {
    pub id: String,
    /// What a person called it, or the names of its two ends.
    pub name: String,
    /// `ends[0]` is the master, `ends[1]` the slave.
    pub ends: [LinkEnd; 2],
    pub pairing: Pairing,
    /// What Nocturne can do with it: worked out from the two ends each time
    /// it is answered, never set by hand.
    pub control: Control,
    /// A person's statement that these radios transmit in one synchronised
    /// phase with the others of the group.
    pub sync_group: Option<String>,
    pub policy: LinkPolicy,
    pub state: LinkState,
    /// Why nothing is happening, in sentences. Empty unless `state` is
    /// `held`.
    pub held_by: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkEnd {
    /// `master` or `slave`: its place in the link, whatever its radio reads
    /// as now (a radio that reads otherwise holds the link).
    pub role: RadioRole,
    /// `None`: no device is known to have this radio.
    pub device_id: Option<String>,
    pub interface: Option<String>,
    pub mac: Option<String>,
    /// The name the other end reports for it, or the one a person gave with
    /// a bare address.
    pub seen_as: Option<String>,
    pub manageable: Manageable,
    /// The device's `site`; `None` when it is empty, which is not a place
    /// two devices share.
    pub site: Option<String>,
    /// The radio stack its rows were read from.
    pub stack: Option<String>,
    /// The software version its `facts` report.
    pub software: Option<String>,
}

/// What Nocturne can do with one end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Manageable {
    /// In the inventory, of a device type that has radios, with a command
    /// line, and not known to be down.
    Yes,
    /// In the inventory, and its radio cannot be changed from here: there is
    /// no command line, or its device type has no radios.
    ReadOnly,
    /// In the inventory, and it does not answer.
    Unreachable,
    NotInInventory,
}

/// Which ends of a link Nocturne can write to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Both,
    MasterOnly,
    SlaveOnly,
    #[serde(rename = "none")]
    Neither,
}

/// How the two ends were found to belong together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pairing {
    pub source: Source,
    pub confidence: Confidence,
    /// The facts the pairing rests on, in sentences.
    pub evidence: Vec<String>,
    /// When the master was last seen with more than one registered peer.
    pub seen_many_at: Option<i64>,
    /// When the pairing was made, or last changed.
    pub at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Auto,
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Both ends have named each other.
    Confirmed,
    /// The master names the other end; nothing read from that end says so.
    OneSided,
    /// A person said so.
    Manual,
}

/// Where a link stands. This build produces `observing` and `held`; the
/// others come with the recommendation and probation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    #[default]
    Observing,
    Proposal,
    Executing,
    Probation,
    Settled,
    Held,
}

/// A person's tuning of one link. It can only narrow what would be
/// recommended; nothing in it is a permission.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkPolicy {
    /// What the link must carry from the master to the slave.
    pub committed_down_bps: Option<u64>,
    /// What the link must carry from the slave to the master.
    pub committed_up_bps: Option<u64>,
    /// Spectrum this link is never to be recommended, both edges included.
    pub exclude_mhz: Vec<(u32, u32)>,
    /// Whether the link is evaluated at all.
    pub evaluate: bool,
}

impl Default for LinkPolicy {
    fn default() -> LinkPolicy {
        LinkPolicy {
            committed_down_bps: None,
            committed_up_bps: None,
            exclude_mhz: Vec::new(),
            evaluate: true,
        }
    }
}

// ------------------------------------------------------------------ the list

/// One row of `radio.links`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkSummary {
    pub id: String,
    pub name: String,
    pub control: Control,
    pub state: LinkState,
    pub held_by: Vec<String>,
    pub master: EndBrief,
    pub slave: EndBrief,
    /// The channel as last read; `None` when its frequency, its width or the
    /// place of the control channel in it was not read.
    pub channel: Option<Channel>,
    /// The control frequency as last read, also where the rest of the
    /// channel is not known (a slave has no width of its own).
    pub frequency_mhz: Option<u32>,
    /// Seen from one end only: nothing read from the other end has said that
    /// the two belong together.
    pub one_sided: bool,
    pub in_probation: bool,
    /// The latest evaluation; none in this build.
    pub last_evaluation: Option<Value>,
    /// The latest row of the link's history; `None` while its channel has
    /// never been read.
    pub last_move: Option<Move>,
    /// What is wrong with the link beside what holds it, in sentences: no
    /// peer registered, an end that does not answer, a read that failed.
    pub problems: Vec<String>,
    /// A read this row was made from has not been checked against a real
    /// device of its type.
    pub unverified: bool,
    /// The link is in a lab: its ends are simulated radios.
    pub lab: bool,
}

/// One end in a row of `radio.links`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndBrief {
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub interface: Option<String>,
    pub mac: Option<String>,
    /// As in [`LinkEnd::seen_as`].
    pub seen_as: Option<String>,
    pub manageable: Manageable,
    pub reach: ReachValue,
    /// What this end receives from the other.
    pub signal_dbm: Option<i32>,
    pub snr_db: Option<i32>,
    /// The device's own quality figure for what it sends, only where 100 is
    /// good.
    pub quality_pct: Option<f32>,
    /// When these figures were read, or, where there are none, when this
    /// end was.
    pub read_at: Option<i64>,
}

/// The answer of `radio.links`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinksPage {
    pub rows: Vec<LinkSummary>,
    /// What to pass as `cursor` for the rows after these; `None` after the
    /// last.
    pub next_cursor: Option<String>,
    /// Masters that serve several peers, which this feature does not manage.
    pub not_point_to_point: Vec<Sector>,
    /// Every other radio that is no end of a link, with the reason.
    pub unpaired: Vec<Unpaired>,
    pub coverage: Coverage,
    /// What could not be asked, and what is therefore not known, in
    /// sentences.
    pub gaps: Vec<String>,
}

/// A master with more than one registered peer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sector {
    pub device_id: String,
    pub device_name: String,
    pub interface: String,
    pub peers: u32,
}

/// A radio that is no end of a link, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unpaired {
    pub device_id: String,
    pub device_name: String,
    pub interface: String,
    pub role: RadioRole,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Coverage {
    pub devices: Vec<DeviceCoverage>,
}

/// What the presence or absence of a device's radios means.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceCoverage {
    pub device_id: String,
    pub state: ReadState,
    /// When the read that `state` describes was made.
    pub at: Option<i64>,
    pub unverified: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadState {
    /// The last read worked and the device has a radio.
    Ok,
    /// Nothing can be asked: the device's type reads no radios, or there is
    /// no command line to ask it on.
    Unsupported,
    /// The last read worked and the device has no radio.
    NoRadio,
    /// The last read did not work; `error` says why.
    Failed,
    /// Not read while a radio change holds the device.
    Held,
    /// It can be read and has not been yet.
    Never,
}

// ------------------------------------------------------------------ one link

/// The answer of `radio.link.get`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkDetail {
    pub link: RadioLink,
    pub ends: [EndStatus; 2],
    pub reach: [Reach; 2],
    /// The latest evaluation; none in this build.
    pub evaluation: Option<Value>,
    /// The change engine's own records about the two radios, as it answers
    /// them.
    pub proofs: Vec<Value>,
    pub ladder: Vec<Rung>,
    /// What could not be asked, and what is therefore not known, in
    /// sentences.
    pub gaps: Vec<String>,
}

/// One end as last read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndStatus {
    pub end: LinkEnd,
    pub radio: Option<Radio>,
    /// This end's own row about the other end; `None` when the other end is
    /// not registered here, or was not read.
    pub peer: Option<RadioPeer>,
    /// When `radio` was read.
    pub read_at: Option<i64>,
    /// When the peers were read: the two reads fail independently.
    pub peers_read_at: Option<i64>,
    /// Why the latest attempt to read this end did not work.
    pub read_error: Option<String>,
    /// Figures its stack or protocol does not have, which is not the same as
    /// figures that were not read.
    pub not_available: Vec<String>,
    pub unverified: bool,
}

/// One rung of the ladder from observing a link to moving it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rung {
    pub rung: u8,
    pub done: bool,
    /// What it still needs, or why it cannot be told.
    pub missing: Option<String>,
}

/// How a device is reached, as the change engine works it out
/// (`changes.reach`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reach {
    pub reach: ReachValue,
    /// The link the way crosses.
    #[serde(default)]
    pub via: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    /// What the answer could not see.
    #[serde(default)]
    pub not_seen: Vec<String>,
    /// The latest test of this reach by a channel change.
    #[serde(default)]
    pub last_test: Option<ReachTest>,
    pub as_of: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReachValue {
    Direct,
    ThroughLink,
    BehindLink,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReachTest {
    pub change_id: String,
    pub at: i64,
    pub passed: bool,
    #[serde(default)]
    pub seen: String,
}

// ------------------------------------------------------------------- history

/// One step in the history of a link's channel. The first row says where the
/// link was first seen and has no `from`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Move {
    /// When it was seen, which is never before it happened.
    pub at: i64,
    /// `None` when the whole channel was not read; `from_mhz` then still
    /// says what was.
    pub from: Option<Channel>,
    pub to: Option<Channel>,
    pub from_mhz: Option<u32>,
    pub to_mhz: u32,
    pub by: MovedBy,
    /// The change of Nocturne's that explains it.
    pub change_id: Option<String>,
    /// What `by` was decided from.
    pub note: Option<String>,
    pub predicted_gain: Option<f64>,
    pub realised_gain: Option<f64>,
    pub outcome: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovedBy {
    /// A change a person approved in Nocturne.
    Person,
    /// The radio itself: its configuration did not change.
    Device,
    /// Somebody or something other than Nocturne changed its configuration.
    Outside,
    #[default]
    Unknown,
}

/// The answer of `radio.history`, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub rows: Vec<Move>,
    pub next_cursor: Option<String>,
}
