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
//! | [`mod@timers`] | The deadlines of a radio change, their floor and their limit, and what set each one |

#![forbid(unsafe_code)]

pub mod channel;
pub mod level;
pub mod survey;
pub mod timers;

pub use channel::{
    BIN_MHZ, CONTROL_WIDTH_MHZ, Channel, ListRow, MAX_WIDTH_MHZ, Radar, Span, Spanned, rows_spanned,
};
pub use level::{db, hundredths, lin, meets};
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
