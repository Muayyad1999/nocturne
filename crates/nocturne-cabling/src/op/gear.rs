//! Things: made, changed, put somewhere, taken out of service, removed.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Gear, Nowhere};

use super::{Family, Right, Said, Set, Settable, one_of};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum GearOp {
    #[serde(rename = "gear.save")]
    Save(SaveGear),
    #[serde(rename = "gear.put")]
    Put(PutGear),
    #[serde(rename = "gear.retire")]
    Retire(RetireGear),
    #[serde(rename = "gear.remove")]
    Remove(RemoveGear),
}

/// Make a thing, or write fields of one. An inventory device needs no making:
/// it is `gear:dev:<id>`, or its name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveGear {
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Said>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(flatten)]
    pub set: Set,
}

/// To a place, or to none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutGear {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Said>,
    /// Where exactly: units, beside the rack, on another thing, in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nowhere: Option<Nowhere>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cables {
    TakeOut,
    Leave,
}

/// Out of service. It stays findable; what becomes of its cables is asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetireGear {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cables: Option<Cables>,
}

/// It was a mistake to write it down. Refused while something hangs on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveGear {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
}

impl Settable for Gear {
    const FIELDS: &'static [&'static str] = &[
        "name",
        "kind",
        "place",
        "at",
        "nowhere",
        "model",
        "ports",
        "serial",
        "asset",
        "macs",
        "device_id",
        "aliases",
        "notes",
        "fields",
        "code",
        "owner",
        "keep_off",
        "watch",
        "belongs",
        "use",
        "slide",
        "budget_w",
        "needs_w",
        "volts",
        "rating",
        "weight_g",
        "mount",
        "handoff",
        "sees",
        "away",
        "through",
        "hold",
        "dates",
    ];
    const NAMES: &'static [&'static str] = &["place", "owner", "at.on", "sees[]"];
}

impl Family for GearOp {
    const WORDS: &'static [&'static str] = &["gear.save", "gear.put", "gear.retire", "gear.remove"];

    fn word(&self) -> &'static str {
        match self {
            GearOp::Save(_) => "gear.save",
            GearOp::Put(_) => "gear.put",
            GearOp::Retire(_) => "gear.retire",
            GearOp::Remove(_) => "gear.remove",
        }
    }

    fn right(&self) -> Right {
        match self {
            GearOp::Save(_) | GearOp::Put(_) | GearOp::Retire(_) => Right::Document,
            GearOp::Remove(_) => Right::Arrange,
        }
    }

    fn check(&self) -> Result<(), String> {
        match self {
            GearOp::Save(op) => {
                one_of(&op.of, &op.tmp)?;
                op.set.check::<Gear>()
            }
            GearOp::Put(op) => match (&op.place, op.nowhere) {
                (Some(_), Some(_)) => {
                    Err("it is at a place, or it has none: give `place` or `nowhere`".into())
                }
                (None, None) => {
                    Err("say where: `place`, or `nowhere` for what has no place".into())
                }
                (None, Some(_)) if op.at.is_some() => Err("`at` says where at a `place`".into()),
                _ => Ok(()),
            },
            GearOp::Retire(_) | GearOp::Remove(_) => Ok(()),
        }
    }
}
