//! Another box in a thing's place, two records that are one thing, a panel
//! into a link.

use serde::{Deserialize, Serialize};

use super::{Family, Right};

/// `gear.replace`, `gear.merge` and `cable.insert` come with D4 and D5.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SwapOp {}

impl Family for SwapOp {
    const WORDS: &'static [&'static str] = &[];

    fn word(&self) -> &'static str {
        match *self {}
    }

    fn right(&self) -> Right {
        match *self {}
    }
}
