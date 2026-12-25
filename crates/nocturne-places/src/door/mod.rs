//! The one door in: every write, whoever asks for it, is a list of operations
//! through here.
//!
//! So there is one preview, one history, one Undo, one line in the audit trail
//! and one event. The contract is "One door for every write" in
//! `docs/dev/spec-physical.md`.

pub mod shelf;
mod types;

use nocturne_app::{App, AppBuilder, AppError, AppResult};
use nocturne_cabling::op::MAX_OPS;

pub use types::{
    Applied, AppliedOp, ApplyParams, Counts, Item, MovedRow, Request, SiteFill, Status, day,
};

use crate::out::Caller;

/// Everything the door keeps while the application runs.
#[derive(Default)]
pub struct Door {
    /// What was read from a text and waits to be written.
    pub shelf: shelf::Shelf,
    /// One step at a time.
    writing: tokio::sync::Mutex<()>,
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Door::default());
}

/// Check a list of operations, and unless it is only to be shown, write it as
/// one step.
pub async fn apply(app: &App, _caller: &Caller, _request: Request) -> AppResult<Applied> {
    let door = app.state::<Door>();
    let _writing = door.writing.lock().await;
    Err(AppError::unavailable("The door is not open yet"))
}

fn too_many(count: usize) -> AppError {
    AppError::invalid(format!(
        "{count} operations are more than the {MAX_OPS} one step may have; send them in several"
    ))
}
