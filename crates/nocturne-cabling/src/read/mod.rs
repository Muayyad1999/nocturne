//! Text that becomes operations: a pasted list, one line, a table.
//!
//! Pure: a text and a small view of the records in ([`Records`]), rows and
//! operations ([`crate::op`]) out. The specification is "Text that becomes
//! operations" in `docs/dev/spec-physical.md`.
//!
//! A text becomes a [`grid`], of which `layout` says which row is what and
//! `columns` what is in each column; then every row becomes its operations,
//! and what nothing says becomes one question for all rows alike.

mod around;
mod asks;
mod behind;
pub mod bytes;
pub mod cell;
mod columns;
mod ends;
pub mod grid;
mod layout;
mod lexicon;
mod line;
#[cfg(test)]
mod lists;
mod others;
mod outline;
mod places;
mod profile;
mod reader;
mod role;
mod tally;
#[cfg(test)]
mod tests;
mod things;
mod types;
mod whole;

pub use around::{Around, Device, Records};
pub use behind::said_of_the_blank;
pub use bytes::{Decoded, OTHERS, decode};
pub use cell::Day;
pub use role::{About, Plain, Role, SECRET_NAME};
pub use tally::needed;
pub use types::*;
pub use whole::{Signature, read, rest_as_csv, signature};
