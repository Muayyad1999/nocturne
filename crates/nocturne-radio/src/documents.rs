//! The documents this feature keeps, and the one place where it touches the
//! store.
//!
//! The store is everybody's: a change is a document in it, with who approved
//! it. So what this feature may write is a closed list, as the methods it may
//! call are one (`calls.rs`), and `tests/boundaries.rs` holds it to both.

use nocturne_app::{App, AppResult};
use serde::Serialize;
use serde_json::Value;

/// A collection of this feature's own.
#[derive(Clone, Copy, Debug)]
pub enum Collection<'a> {
    Links,
    /// Pairs a person took apart. They are not made again by themselves.
    Removed,
    /// The moves of the link with this id.
    Moves(&'a str),
}

impl Collection<'_> {
    fn name(self) -> String {
        match self {
            Collection::Links => "radio.links".to_string(),
            Collection::Removed => "radio.links.removed".to_string(),
            Collection::Moves(link_id) => format!("radio.moves.{link_id}"),
        }
    }

    /// Insert or replace a document.
    pub fn put<T: Serialize>(self, app: &App, id: &str, document: &T) -> AppResult<()> {
        app.store().put(&self.name(), id, document)
    }

    /// Every document as it is stored. What to do about one that this build
    /// cannot read is for whoever asks.
    pub fn list(self, app: &App) -> AppResult<Vec<Value>> {
        app.store().list(&self.name())
    }

    pub fn delete(self, app: &App, id: &str) -> AppResult<bool> {
        app.store().delete(&self.name(), id)
    }

    pub fn count(self, app: &App) -> AppResult<u64> {
        app.store().count(&self.name())
    }
}
