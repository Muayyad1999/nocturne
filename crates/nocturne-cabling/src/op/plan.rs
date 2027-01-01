//! Floor plans and what is pinned to them.

use serde::{Deserialize, Serialize};

use super::{Family, Right};

/// `plan.save` and `pin.set` come with D7.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PlanOp {}

impl Family for PlanOp {
    const WORDS: &'static [&'static str] = &[];

    fn word(&self) -> &'static str {
        match *self {}
    }

    fn right(&self) -> Right {
        match *self {}
    }
}
