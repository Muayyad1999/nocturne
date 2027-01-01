//! The cameras, for the assistant: one file a tool.
//!
//! It never opens a picture, steers, speaks, tries a login or writes
//! anything, and no tool here can: none of those methods is on the boundary's
//! list (`docs/dev/spec-cameras.md`, "Rights, visits and the assistant").

mod look_up;

pub use look_up::LOOK_UP_CAMERAS;
