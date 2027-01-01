//! Point-to-point radio links.
//!
//! Specification: `docs/dev/spec-radio.md`; what this crate does today and
//! where it adds to that contract: `docs/dev/features/radio.md` (conventions:
//! `docs/dev/features/README.md`).
//!
//! It finds the two radios that serve each other and nobody else, keeps the
//! evidence that they belong together, says how each end is reached and what
//! Nocturne can do with it, and records every channel the link has been on.
//!
//! It never opens a session to a device and never sends a line to one. It
//! reads through `collect.*` and `monitor.radio`, and everything it asks of
//! the rest of Nocturne goes through [`calls`], a closed list of method names
//! held by a test. What it writes goes through `documents`, a closed list of
//! its own collections held by the same one.

pub mod calls;
pub mod model;

mod air;
mod api;
mod coverage;
mod detail;
mod documents;
mod edit;
mod ends;
mod history;
mod ladder;
mod links;
mod list;
mod mac;
mod order;
mod pairing;
mod reach;
mod refresh;
mod settings;
mod state;
mod text;

use nocturne_app::AppBuilder;

/// Register the feature on an application.
pub fn init(builder: &mut AppBuilder) {
    settings::declare(builder);
    builder.state(state::RadioState::default());
    builder.state(reach::Reaches::default());
    api::init(builder);
    builder.on_start(state::start);
}
