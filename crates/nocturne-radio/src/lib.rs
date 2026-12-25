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
//! held by a test.

pub mod air;
pub mod calls;
mod history;
mod links;
pub mod mac;
pub mod model;
mod pairing;
pub mod settings;
