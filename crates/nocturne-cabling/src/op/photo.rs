//! Photographs.

use serde::{Deserialize, Serialize};

use super::{Family, Right};

/// `photo.save` and `photo.remove` come with D7.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PhotoOp {}

impl Family for PhotoOp {
    const WORDS: &'static [&'static str] = &[];

    fn word(&self) -> &'static str {
        match *self {}
    }

    fn right(&self) -> Right {
        match *self {}
    }
}
