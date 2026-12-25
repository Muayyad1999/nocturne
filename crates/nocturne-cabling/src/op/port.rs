//! What is written about ports.

use serde::{Deserialize, Serialize};

use crate::model::Port;

use super::said::Side;
use super::{Family, Right, Set, Settable};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum PortOp {
    #[serde(rename = "port.write")]
    Write(WritePorts),
}

/// The same words on one port or on a range of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WritePorts {
    pub ports: Side,
    pub set: Set,
    /// For a single port: the `rev` the change was made from, 0 where nobody
    /// had written anything yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
}

impl Settable for Port {
    const FIELDS: &'static [&'static str] = &[
        "label",
        "printed",
        "use",
        "sits",
        "vlan",
        "mark",
        "for",
        "until",
        "why",
        "sleeper",
        "one_building",
        "keep_off",
        "watch",
        "notes",
        "fields",
    ];
    const NAMES: &'static [&'static str] = &[];
}

impl Family for PortOp {
    const WORDS: &'static [&'static str] = &["port.write"];

    fn word(&self) -> &'static str {
        "port.write"
    }

    fn right(&self) -> Right {
        Right::Document
    }

    fn check(&self) -> Result<(), String> {
        let PortOp::Write(op) = self;
        if matches!(op.ports, Side::Text(_)) {
            return Err("`ports` names ports: \"SW-B2 7\", \"Panel A 1-24\"".into());
        }
        op.set.check::<Port>()
    }
}
