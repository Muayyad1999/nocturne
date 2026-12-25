//! What a store holds.

use serde::{Deserialize, Serialize};

use super::{Family, Right};

/// `stock.set` comes with D11.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StockOp {}

impl Family for StockOp {
    const WORDS: &'static [&'static str] = &[];

    fn word(&self) -> &'static str {
        match *self {}
    }

    fn right(&self) -> Right {
        match *self {}
    }
}
