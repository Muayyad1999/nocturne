//! Text that becomes operations: a pasted list, one line, a table.
//!
//! Pure: a text and a small view of the records in ([`crate::ident::Names`]),
//! rows and operations ([`crate::op`]) out. The piece `read` of delivery D1
//! fills this folder (`docs/dev/spec-physical.md`, "Text that becomes
//! operations").

pub mod bytes;
pub mod cell;
pub mod grid;
mod lexicon;
mod role;

pub use role::{About, Plain, Role, SECRET_NAME};
