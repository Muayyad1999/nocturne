//! Things: what stands or hangs at a place.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ident::Ref;

use super::{GearKind, Rec, Src};

/// "It has no place" is an answer too. Such things are listed apart and are
/// not counted as missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Nowhere {
    Virtual,
    Cloud,
    Moves,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GearState {
    #[default]
    InPlace,
    Spare,
    Retired,
}

/// Whose it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtherOwner {
    #[default]
    Us,
    Provider,
    Building,
    Customer,
}

impl OtherOwner {
    pub fn is_us(&self) -> bool {
        *self == OtherOwner::Us
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    #[default]
    Front,
    Rear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Half {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Depth {
    Half,
}

/// Beside the rack, on which side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beside {
    Left,
    Right,
}

/// Where exactly it is at its place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum At {
    /// In a rack, in half units from the bottom: unit 1 is 0, its upper half 1.
    Units {
        u: u32,
        h: u32,
        #[serde(default)]
        face: Face,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        half: Option<Half>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        third: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        depth: Option<Depth>,
    },
    Beside {
        beside: Beside,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        u: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        h: Option<u32>,
    },
    /// On another thing: a converter on its shelf.
    On { on: Ref, order: u32 },
    /// In words: "above the door".
    Spot { spot: String },
}

/// One member of a stack.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub number: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slide {
    Default,
    Extend,
    Isolate,
}

/// What a strip, a feed or a battery is made for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rating {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phases: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    pub height_m: f64,
    pub azimuth: f64,
    pub tilt: f64,
}

/// Where a provider hands over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Handoff {
    pub provider: String,
    pub circuit: String,
    pub phone: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bps: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AwayWhy {
    Lent,
    Repair,
}

/// Not here for now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Away {
    pub why: AwayWhy,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    pub since: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// For what an outline is kept free.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hold {
    #[serde(rename = "for")]
    pub reserved_for: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// Its box was changed: what was written before is "from the old box".
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swapped {
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dates {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bought: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warranty: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support_ends: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery_fitted: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery_due: Option<i64>,
}

fn in_place(state: &GearState) -> bool {
    *state == GearState::InPlace
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Gear {
    #[serde(flatten)]
    pub rec: Rec,
    /// What a person wrote; `unknown` is "nobody wrote it".
    pub kind: GearKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nowhere: Option<Nowhere>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<At>,
    /// The inventory device it is, for a thing made by hand before the device
    /// was there. `gear:dev:<id>` needs none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    /// The Site of the inventory, as this record wrote it there. While it
    /// still reads so it follows the place; once a person typed another it is
    /// theirs, and this goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<Member>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub macs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// `8p+2c`: how many ports of what sort.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ports: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(skip_serializing_if = "in_place")]
    pub state: GearState,
    #[serde(skip_serializing_if = "OtherOwner::is_us")]
    pub belongs: OtherOwner,
    #[serde(rename = "use", skip_serializing_if = "Option::is_none")]
    pub use_for: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<Slide>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_w: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_w: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volts: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<Rating>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight_g: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount: Option<Mount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff: Option<Handoff>,
    /// What a camera looks at.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sees: Vec<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub away: Option<Away>,
    /// Front n leads to this rear, where that is not rear n.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub through: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swapped: Option<Swapped>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dates: Option<Dates>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Gear {
    /// Whether anything is written about it at all. The inventory has its
    /// devices without any record here.
    pub fn is_blank(&self) -> bool {
        let written = Gear {
            rec: Rec {
                src: Src::default(),
                ..self.rec.clone()
            },
            ..self.clone()
        };
        written == Gear::default()
    }
}
