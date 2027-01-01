//! Text that becomes operations: a pasted list, one line, a table.
//!
//! Pure: a text and a small view of the records in ([`crate::ident::Names`]),
//! rows and operations ([`crate::op`]) out. The piece `read` of delivery D1
//! fills this folder (`docs/dev/spec-physical.md`, "Text that becomes
//! operations").

mod around;
mod asks;
pub mod bytes;
pub mod cell;
mod columns;
pub mod grid;
mod layout;
mod lexicon;
mod line;
mod outline;
mod profile;
mod role;
mod types;

pub use around::{Around, Device, Records};
pub use role::{About, Plain, Role, SECRET_NAME};
pub use types::{
    Answer, Because, Choices, Corrected, Field, FieldKind, Free, FromElsewhere, Held, Holder, Keep,
    Named, NewPlace, NewSecrets, NewThings, Pair, Question, ReadCell, ReadColumn, ReadRow, Reading,
    RowStatus, Shared, Take, WillMake,
};
