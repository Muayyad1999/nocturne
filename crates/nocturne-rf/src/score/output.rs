//! What the score answers. The radio feature's `Evaluation` carries these
//! figures with the input they were computed from; the names are the
//! specification's (`Scored`, `Finding`, `held_by`, ...).

use serde::{Deserialize, Serialize};

use crate::channel::{Channel, Radar};
use crate::need::Need;

/// One figure for each end of the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Ends<T> {
    pub master: T,
    pub slave: T,
}

/// How far the evidence for a candidate at one end goes, over the bins that
/// count for it: `Measured` only where every one of them was measured;
/// otherwise `Heard` where a network was decoded on any of them, because the
/// figure then stands on that network; and `NothingDecoded` only where nothing
/// was, because that is all "not ruled out" may say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    /// Measured, by a survey taken in the link's busy hours.
    Measured,
    /// Measured, but only outside the busy hours: a trial.
    MeasuredOffPeak,
    /// What a channel would give if every network the scan decoded were
    /// transmitting all the time and nothing else were there.
    Heard,
    /// Not ruled out: the scan decoded nothing there, and is silent about
    /// what it cannot decode.
    NothingDecoded,
    /// An end with no survey, assumed no better on any channel than it is
    /// now.
    NoBetterThanNow,
}

impl Class {
    /// The words a figure is printed with.
    pub fn words(self) -> &'static str {
        match self {
            Class::Measured => "measured",
            Class::MeasuredOffPeak => "measured outside the busy hours",
            Class::Heard => "as if every network heard were always transmitting",
            Class::NothingDecoded => "not ruled out",
            Class::NoBetterThanNow => "assumed no better than now",
        }
    }
}

/// The figures of the direction one end receives.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndFigures {
    /// The signal it would receive there, dBm (`S`). `None` at a blind end,
    /// whose present figures stand in.
    pub signal_dbm: Option<f64>,
    pub quiet_snr_db: f64,
    pub busy_snr_db: f64,
    /// The busy fraction, 0 to 1.
    pub busy: f64,
    /// The expected rate of the direction received at this end, bit/s.
    pub rate_bps: f64,
}

/// A scored channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    pub channel: Channel,
    /// Its radar status, from the lists that could be read.
    pub radar: Radar,
    /// The downlink, received at the slave.
    pub down_bps: f64,
    /// The uplink, received at the master.
    pub up_bps: f64,
    /// The share of its need the worse direction would get.
    pub q: f64,
    /// What a move there would take from the operator's other links.
    pub harm: f64,
    /// `q * k_dfs - harm`.
    pub a: f64,
    /// What it would cost as a radar channel: 1 on a clear channel.
    pub k_dfs: f64,
    /// Radar detections recorded on it in the last 30 days.
    pub detections: u32,
    /// `a` less the baseline; `None` for the current channel, and where the
    /// current channel cannot be scored.
    pub gain: Option<f64>,
    /// What a move there has to gain; for a radar channel, which is never
    /// moved to, what it would have had to.
    pub required: f64,
    pub evidence: Ends<Class>,
    pub ends: Ends<EndFigures>,
    /// Why it is not a possible target. Empty: it is one. The current channel
    /// is the baseline and carries none.
    pub not_a_target: Vec<String>,
    /// Master only: nothing of the slave's list, country or power mode can be
    /// read (`radio_slave_unseen`). Always a trial.
    pub slave_unseen: bool,
    /// Nothing of the master's list, radar marks, country or power mode can
    /// be read, so no channel is a target of a change Nocturne makes; one
    /// that nothing else rules out is ranked as a recommendation to whoever
    /// controls the master. Always a trial.
    pub master_unseen: bool,
    /// What an assumption stood in for in its figures.
    pub assumed: Vec<String>,
    /// Its place among the possible targets and the current channel, from 1;
    /// where the master cannot be asked, among the channels only that keeps
    /// from being possible targets. `None`: not ranked.
    pub rank: Option<u32>,
    /// The other possible targets it ties with on channels where nothing was
    /// decoded: "equal as far as the scan can tell", shown instead of a rank.
    pub scan_cannot_tell: Vec<Channel>,
}

/// A channel that cannot be scored, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotScored {
    pub channel: Channel,
    pub reason: String,
}

/// What the evaluation comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Stay,
    /// A move worth a person's look; `held_by` says how far its evidence goes,
    /// and nothing moves without that person's approval. Where the master
    /// cannot be asked it is a recommendation for whoever controls the
    /// master, which Nocturne cannot write (`master_cannot_be_asked`).
    Proposal,
}

/// The cases where the right answer is a sentence and not a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// The worse direction is received at the end that cannot be surveyed.
    BlindBottleneck,
    /// The surveys predict the current channel (`q`) more than
    /// `explained_within` worse than the link does on it.
    SurveysOverstate,
    /// The best-scoring channel is a radar channel, and none that is offered
    /// is as good.
    BestIsRadar,
    /// The best-scoring channel is narrower than the link's, and none that is
    /// offered is as good.
    NarrowerWouldServe,
    /// The best channel that only the slave's list keeps from being offered,
    /// where none that is offered is as good; master only, what a person must
    /// state.
    SlaveCannotFollow,
    /// A survey's coverage is one frequency, or not known.
    SurveyCoveredOneChannel,
    /// The master cannot be asked, so a proposal is a recommendation for
    /// whoever controls it: "set it on the master: Nocturne cannot write it".
    MasterCannotBeAsked,
}

/// A finding, with its sentence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    pub text: String,
}

/// What the score answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// `None`: the need could not be formed (`why` says why).
    pub need: Option<Need>,
    /// What the link achieves on its current channel in its busy hours
    /// (`Qach`). `None`: the stack reports no rates.
    pub achieved: Option<f64>,
    /// The baseline. `None`: the current channel cannot be scored, and is in
    /// `not_scored`.
    pub current: Option<Scored>,
    /// Every other scored channel: possible targets first, ranked; then the
    /// rest, highest `a` first.
    pub candidates: Vec<Scored>,
    pub not_scored: Vec<NotScored>,
    pub decision: Decision,
    /// Why, in one sentence. A proposal for a link whose need is not known
    /// says so here.
    pub why: String,
    /// The highest-ranked possible target other than the current channel;
    /// where the master cannot be asked, the highest-ranked channel that only
    /// that keeps from being one, recommended to whoever controls the master.
    pub best: Option<Channel>,
    /// The better of what the surveys predict for the current channel and
    /// what the link does there.
    pub base: Option<f64>,
    pub gain: Option<f64>,
    pub required: Option<f64>,
    /// A proposal that rests on an assumption, on one end, or on evidence
    /// that was not measured in the busy hours at both ends.
    pub trial: bool,
    /// Each row of "when to move" that did not hold, for a proposal.
    pub held_by: Vec<String>,
    pub findings: Vec<Finding>,
    /// Every measurement an assumption stood in for, in the need and in the
    /// figures of the current channel and of `best`, with the caller's own.
    pub assumed: Vec<String>,
    /// Either end has no survey.
    pub one_sided: bool,
}
