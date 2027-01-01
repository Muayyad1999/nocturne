//! Radio-link arithmetic for point-to-point links: which channels exist and
//! what each one covers, what a survey heard, how a candidate channel scores
//! and how long each step of a channel change may take.
//!
//! An engine: it reads no device, no clock and nothing of the application,
//! and depends on `serde` alone. Every function is a pure function of plain
//! data, and gives the same bits on every machine ([`level`]). The
//! specification is `docs/dev/spec-radio.md` ("Surveys", "The score",
//! "Timers"); this crate is filled delivery by delivery as that document's
//! build plan says.
//!
//! | Module | What it does |
//! |---|---|
//! | [`level`] | [`lin`] and [`db`] from + - * / only; figures held against thresholds in whole hundredths |
//! | [`channel`] | [`Channel`], its [`Span`], and which rows of a device's own list a channel spans |
//! | [`survey`] | [`Survey`] and its rows; the link's own peer taken out; the bins and their states; surveys combined by the worst bin |
//! | [`rate`] | What a modulation needs and carries: a band's [`RateTable`] |
//! | [`mod@need`] | What a link needs in each direction, and what it achieves in its busy hours |
//! | [`score`] | Every channel scored, the three kinds of candidate, the ranking, and whether a move is worth a person's look: [`evaluate`] |
//! | [`mod@timers`] | The deadlines of a radio change, their floor and their limit, and what set each one |
//!
//! No list, flag or figure of a stored type has a default: a document without
//! one is refused by its name, and only an `Option` can be left out, which
//! says "not read". A survey that never mentions networks did not say that
//! it decoded none. A document an earlier version stored without a field that
//! was added since is refused in the same way: evaluate again, or show it as
//! recorded by an earlier version.

#![forbid(unsafe_code)]

pub mod channel;
pub mod level;
pub mod need;
pub mod rate;
pub mod score;
pub mod survey;
pub mod timers;

pub use channel::{
    BIN_MHZ, CONTROL_WIDTH_MHZ, Channel, ListRow, MAX_FREQUENCY_MHZ, MAX_WIDTH_MHZ, Radar, Span,
    Spanned, rows_spanned,
};
pub use level::{db, hundredths, lin, meets};
pub use need::{Airtime, AirtimeFrom, Need, NeedInput, NeedSource, Sample, achieved, need};
pub use rate::RateTable;
pub use score::{
    AllowedList, Candidate, Class, Coupling, Decision, EndFigures, EndInput, Ends, EngineInput,
    EvidenceSurvey, Finding, FindingKind, Leak, LinkInput, NotScored, OtherLink, Outcome, OwnRadio,
    Persistence, Policy, Present, RadioFacts, ScanList, Scored, Verdict, evaluate,
};
pub use survey::{
    Bin, BinConstants, BinState, Bins, Coverage, End, Measures, Peer, Survey, SurveyNetwork,
    SurveyRow, combine,
};
pub use timers::{
    Because, Deadline, Estimates, Figure, FollowBasis, FollowFigure, Leaving, ManagementBasis,
    TimerInput, TimerSettings, Timers, TooLong, WaitBasis, timers,
};

#[cfg(test)]
mod tests;
