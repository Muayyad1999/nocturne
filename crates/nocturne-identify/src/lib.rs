//! What a thing on the network is: its kind, who made it, whose firmware runs
//! in it, its model and serial number, a name to propose, how sure all of that
//! is, and why in plain words.
//!
//! An engine: observations and packs go in, an [`Identity`] comes out. It has
//! no clock (the caller says what time it is), opens no socket and knows
//! nothing of the application. The order in which observations arrive changes
//! nothing. What it knows about makers is data ([`packs`]): no line of Rust
//! names one.
//!
//! ```
//! use nocturne_identify::{Observation, Packs, Word};
//!
//! let packs = Packs::built_in();
//! let now = 1_766_600_000_000;
//! let seen = [
//!     Observation::value("mac.registry", "Zhejiang Dahua Technology", now, "SW-B2 port 7"),
//!     Observation::value("onvif.scope.hardware", "DH-IPC-HFW2431S-S-S2", now, "192.0.2.31:80"),
//! ];
//! let identity = packs.identify(&seen, now);
//! assert_eq!(identity.kind.value.as_deref(), Some("camera"));
//! assert_eq!(identity.kind.word, Word::Sure);
//! ```
//!
//! | Module | What it does |
//! |---|---|
//! | [`packs`] | makers, rules, finders and whole devices from YAML; a person's own laid over them, with its mistakes told line by line |
//! | [`certainty`] | the words of certainty, and how an answer gets its word |
//! | [`join`] | when two sightings are one thing, and by which key |
//! | [`device_type`] | which device type is chosen for a thing, and which are only offered |
//! | [`finder`] | the bytes of a maker's own search, and what an answer says |
//! | [`kind`] | the one closed list of what a thing can be |
//!
//! The specification is `docs/dev/spec-identify.md`; how the crate is laid out
//! and why stands in `NOTES.md` beside this folder.

#![forbid(unsafe_code)]

pub mod certainty;
mod claims;
pub mod device_type;
pub mod finder;
mod identity;
pub mod join;
pub mod kind;
mod name;
mod next;
mod observation;
pub mod packs;
mod rule;
mod say;
mod spelling;

pub use identity::{
    By, Do, Family, Identity, NotAsked, PlaceTold, Question, Reason, Said, Step, Strength, Word,
};
pub use kind::{Group, Kind};
pub use observation::{Asked, FIELD_MAX, LIST_MAX, Observation, PAGE_MAX, SEEN_MAX, State};
pub use packs::{Maker, Packs, Shelf};
pub use rule::Rule;

/// What this is, worked out from everything seen of it: [`Packs::identify`] as
/// a function.
pub fn identify(packs: &Packs, seen: &[Observation], now: i64) -> Identity {
    packs.identify(seen, now)
}
