//! Radio-link arithmetic for point-to-point links: which channels exist and
//! what each one covers, what a survey heard, how a candidate channel scores
//! and how long each step of a channel change may take.
//!
//! An engine: it reads no device and knows nothing of the application. The
//! specification is `docs/dev/spec-radio.md` ("The score"); this crate is
//! created empty so that no manifest ever names a crate that is not there,
//! and is filled delivery by delivery as that document's build plan says.
