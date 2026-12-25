//! Cables: plugged in, described, moved, taken out.

use serde::{Deserialize, Serialize};

use crate::model::Cable;
use crate::range::Order;

use super::said::Side;
use super::{Family, Right, Said, Set, Settable};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum CableOp {
    #[serde(rename = "cable.connect")]
    Connect(Connect),
    #[serde(rename = "cable.save")]
    Save(SaveCable),
    #[serde(rename = "cable.move_end")]
    MoveEnd(MoveEnd),
    #[serde(rename = "cable.remove")]
    Remove(RemoveCable),
}

/// What to do about a socket that has a cable already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnTaken {
    /// Say so, and what could be done.
    #[default]
    Refuse,
    /// It is that cord, re-plugged: its other end goes where this one starts.
    Move,
    /// Both sockets have one, and the two were exchanged.
    Swap,
}

impl OnTaken {
    fn is_refuse(&self) -> bool {
        *self == OnTaken::Refuse
    }
}

/// From `a` to `b`: one cable, or one for each port of two ranges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connect {
    pub a: Side,
    pub b: Side,
    #[serde(default, skip_serializing_if = "Order::is_straight")]
    pub order: Order,
    /// What is known about it: `{kind, number, look, …}`.
    #[serde(default, skip_serializing_if = "Set::is_empty")]
    pub cable: Set,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmp: Option<String>,
    #[serde(default, skip_serializing_if = "OnTaken::is_refuse")]
    pub on_taken: OnTaken,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaveCable {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(flatten)]
    pub set: Set,
}

/// One end of a line, as the record keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    A,
    B,
}

impl Which {
    pub const fn letter(self) -> char {
        match self {
            Which::A => 'a',
            Which::B => 'b',
        }
    }

    pub const fn other(self) -> Which {
        match self {
            Which::A => Which::B,
            Which::B => Which::A,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveEnd {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    /// Which line of it, where it has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub end: Which,
    pub to: Side,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveCable {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    /// Every cord on the way from end to end, through its panels. What is
    /// fixed in the wall stays.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_run: bool,
}

impl Settable for Cable {
    const FIELDS: &'static [&'static str] = &[
        "name",
        "number",
        "kind",
        "between",
        "look",
        "metre_marks",
        "length_from",
        "loops_mm",
        "bundle",
        "route",
        "until",
        "sticker",
        "strands",
        "tests",
        "aliases",
        "notes",
        "fields",
        "code",
        "owner",
        "keep_off",
        "watch",
    ];
    const NAMES: &'static [&'static str] = &["owner", "route[]"];
}

impl Family for CableOp {
    const WORDS: &'static [&'static str] = &[
        "cable.connect",
        "cable.save",
        "cable.move_end",
        "cable.remove",
    ];

    fn word(&self) -> &'static str {
        match self {
            CableOp::Connect(_) => "cable.connect",
            CableOp::Save(_) => "cable.save",
            CableOp::MoveEnd(_) => "cable.move_end",
            CableOp::Remove(_) => "cable.remove",
        }
    }

    fn right(&self) -> Right {
        Right::Document
    }

    fn check(&self) -> Result<(), String> {
        match self {
            CableOp::Connect(op) => op.cable.check::<Cable>(),
            CableOp::Save(op) => op.set.check::<Cable>(),
            CableOp::MoveEnd(_) | CableOp::Remove(_) => Ok(()),
        }
    }
}
