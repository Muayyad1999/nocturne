//! What these tests prove: that the arithmetic of this crate is what
//! `docs/dev/spec-radio.md` states ("Surveys", "The score", the timers of
//! `plan.rs`), on figures small enough to check by hand, and that `lin` and
//! `db` give the same bits on every machine. They do not prove that the
//! model fits a link: only moves that were predicted and then measured do
//! that.
//!
//! No device output is used here, recorded or otherwise: every row of a
//! device's list, every survey and every figure below is written by hand
//! (synthetic), because this engine reads no device.

mod bits;
mod candidates;
mod channel;
mod decide;
mod examples;
mod fixtures;
mod level;
mod need;
mod survey;
mod timers;
mod wire;

use crate::{BinConstants, Estimates, TimerSettings};

/// The binning defaults the specification gives: `quiet_bin` -101 dBm,
/// `assumed_busy` 1.0, a busy level nobody measured put 10 dB over the floor.
fn spec_bin_constants() -> BinConstants {
    BinConstants {
        quiet_bin_dbm: -101.0,
        assumed_busy: 1.0,
        assumed_level_db: 10.0,
    }
}

/// The `changes.radio` settings of a real link, as the specification sets
/// them.
fn real_link_settings() -> TimerSettings {
    TimerSettings {
        stable_s: 60,
        verify_budget_s: 120,
        confirm_margin_s: 30,
        max_deadline_s: 1800,
        unknown_wait_s: 600,
    }
}

/// The estimates of the specification's example `wireless` stack.
fn profile_estimates() -> Estimates {
    Estimates {
        follow_estimate_s: 180,
        management_return_s: 120,
    }
}

/// 2026-11-21 02:40 UTC, and a week later, in milliseconds since the epoch.
const NOV_21: i64 = 1_795_228_800_000;
const NOV_28: i64 = 1_795_833_600_000;
