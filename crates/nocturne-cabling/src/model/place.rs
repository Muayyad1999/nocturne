//! The tree: sites, buildings, floors, rooms, closets, masts, racks.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ident::Ref;

use super::{Look, PlaceKind, Rec, Who};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    #[serde(flatten)]
    pub rec: Rec,
    pub kind: PlaceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Ref>,
    /// What stands on a label where the name is too long.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    /// The official number of the room or building.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// Where it stands among its siblings. 0 for all of them, which means by
    /// name, until somebody puts them in an order.
    #[serde(skip_serializing_if = "super::zero")]
    pub rank: i64,
    /// Since when it is closed: out of the tree and the counts, still there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geo: Option<Geo>,
    /// What meets one at the door.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<Notice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defaults: Option<CordDefaults>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<Frame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted: Option<Accepted>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duct: Option<Duct>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Default for Place {
    fn default() -> Place {
        Place {
            rec: Rec::default(),
            kind: PlaceKind::Room,
            parent: None,
            short: None,
            number: None,
            rank: 0,
            closed: None,
            address: None,
            room: None,
            geo: None,
            notices: Vec::new(),
            defaults: None,
            frame: None,
            pattern: None,
            accepted: None,
            duct: None,
            access: None,
            rest: Map::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_m: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// What a new cord here is taken to be until somebody says otherwise.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CordDefaults {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cord: Option<Look>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<Look>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<String>,
}

/// Handed over and accepted, by whom, and what was left open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Accepted {
    pub at: i64,
    pub by: Who,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FireSeal {
    Closed,
    Open,
    NotKnown,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Duct {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inner_mm: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fire_seal: Option<FireSeal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sealed_at: Option<i64>,
}

/// How one gets in, and whom to call. Holds downward: a place without its own
/// shows those of the nearest place above it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deputy: Option<Ref>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub call: Vec<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breaker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<String>,
    /// There is a door code, in the vault. The record never holds it.
    pub has_code: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed_on: Option<i64>,
}

impl Access {
    pub fn is_blank(&self) -> bool {
        *self == Access::default()
    }

    /// Everybody this place names, holder first.
    pub fn people(&self) -> impl Iterator<Item = &Ref> {
        self.holder.iter().chain(&self.deputy).chain(&self.call)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameForm {
    Cabinet,
    FourPost,
    TwoPost,
    Wall,
    Bracket,
    Shelf,
    Plate,
    Din,
    Street,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CountedFrom {
    #[default]
    Bottom,
    Top,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Holes {
    #[serde(rename = "square")]
    Square,
    #[serde(rename = "m6")]
    M6,
    #[serde(rename = "m5")]
    M5,
    #[serde(rename = "10-32")]
    TenThirtyTwo,
    #[serde(rename = "12-24")]
    TwelveTwentyFour,
}

/// The rack itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub form: FrameForm,
    pub units: u32,
    /// The number of the first unit, where that is not 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<u32>,
    #[serde(default)]
    pub from: CountedFrom,
    /// 10, 19, 21 or 23.
    #[serde(default = "nineteen")]
    pub inches: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rails_mm: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_g: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Holes>,
}

fn nineteen() -> u32 {
    19
}
