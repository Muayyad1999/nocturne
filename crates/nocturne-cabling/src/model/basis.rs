//! Where a statement comes from, carried by every answer.

use serde::{Deserialize, Serialize};

use super::How;

/// The four marks of knowledge: an eye, a pen, a chain, a tilde.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mark", rename_all = "snake_case")]
pub enum Basis {
    /// A device said so. `current`: young enough to act on.
    Seen { at: i64, by: String, current: bool },
    /// A person wrote it.
    Written {
        at: i64,
        by: String,
        how: How,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<LookedAt>,
    },
    /// It is worked out from other statements.
    Follows { because: String },
    /// It is what is usual, and nobody said so.
    Assumed { because: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LookedAt {
    pub at: i64,
    pub by: String,
}

/// How good or bad something is, for its sign and its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Ok,
    Warn,
    Bad,
    /// Nobody asks it, so nothing is known to be wrong.
    Quiet,
    /// It is asked, and there is no answer to go by.
    Unknown,
}
