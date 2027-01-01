//! Somebody stood there and looked.

use serde::{Deserialize, Serialize};

use super::{Family, Right};

/// `stamp` comes with D8.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StampOp {}

impl Family for StampOp {
    const WORDS: &'static [&'static str] = &[];

    fn word(&self) -> &'static str {
        match *self {}
    }

    fn right(&self) -> Right {
        match *self {}
    }
}
