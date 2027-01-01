//! The records: what a person wrote, as it is kept and as it is answered.
//!
//! The contract is "Records" in `docs/dev/spec-physical.md`. A record is a
//! [`Row`]: its [`Ref`](crate::ident::Ref), the number of the step that wrote
//! it last (`rev`) and its [`Body`]. Only a name is ever required; every other
//! field may be missing, which reads "not known" and never as an empty value.
//!
//! Times are milliseconds since the epoch, lengths millimetres, weights
//! grams. A body keeps fields it does not know (`rest`), so an older build
//! does not lose what a newer one wrote.

mod basis;
mod body;
mod cable;
mod contact;
mod gear;
mod kinds;
mod note;
mod place;
mod port;
mod rec;

pub use basis::{Basis, LookedAt, Tone};
pub use body::{Body, Row};
pub use cable::{
    Cable, CableKind, CableTest, End, LengthFrom, Line, LineState, Look, Sticker, Strands,
    UntilBack,
};
pub use contact::Contact;
pub use gear::{
    At, Away, AwayWhy, Beside, Dates, Depth, Face, Gear, GearState, Half, Handoff, Hold, Member,
    Mount, Nowhere, OtherOwner, Rating, Slide, Swapped,
};
pub use kinds::{Does, GearKind, Passes, PlaceKind};
pub use note::{Decide, Decision, Remark};
pub use place::{
    Accepted, Access, CordDefaults, CountedFrom, Duct, FireSeal, Frame, FrameForm, Geo, Holes,
    Notice, Place,
};
pub use port::{Port, PortMark};
pub use rec::{Alias, Checked, Fields, How, KeepOff, Rec, Secret, Src, Who, WhoKind};

/// The longest a name may be, in characters.
pub const MAX_NAME: usize = 200;
/// The longest a note may be, in bytes.
pub const MAX_NOTE: usize = 64 * 1024;
/// The longest the name of a secret may be, in characters.
pub const MAX_SECRET_NAME: usize = 40;
/// How many secrets one place or thing may have.
pub const MAX_SECRETS: usize = 20;
/// What a secret is called when nobody says otherwise.
pub const DOOR_CODE: &str = "Door code";
/// How deep the tree of places may grow.
pub const MAX_LEVELS: usize = 20;
/// How many lines one cable may have.
pub const MAX_LINES: usize = 1_000;
/// How many units a rack may have.
pub const MAX_UNITS: u32 = 100;

/// A flag that is only written when it is on.
pub(crate) fn off(flag: &bool) -> bool {
    !*flag
}

pub(crate) fn zero(number: &i64) -> bool {
    *number == 0
}
