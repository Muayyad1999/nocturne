//! What somebody wrote about one port. A port nobody wrote about has no row.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{Checked, Fields, KeepOff, Src};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortMark {
    Reserved,
    Broken,
    /// Something is in it that nobody has named.
    Occupied,
    /// Somebody looked: nothing is in it.
    Empty,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Port {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What is printed on the front, where that is not the number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub printed: Option<String>,
    #[serde(rename = "use", skip_serializing_if = "Option::is_none")]
    pub use_for: Option<String>,
    /// Who sits here. About a person: see the door out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sits: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<PortMark>,
    /// For what it is reserved.
    #[serde(rename = "for", skip_serializing_if = "Option::is_none")]
    pub reserved_for: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Used rarely, so its silence says nothing.
    #[serde(skip_serializing_if = "super::off")]
    pub sleeper: bool,
    /// Fibre that stays inside the building.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub one_building: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_off: Option<KeepOff>,
    #[serde(skip_serializing_if = "super::off")]
    pub watch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub fields: Fields,
    pub src: Src,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<Checked>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Port {
    /// Whether anything is written here at all. A port whose last word was
    /// taken away is a port nobody wrote about.
    pub fn is_blank(&self) -> bool {
        let written = Port {
            src: Src::default(),
            checked: None,
            ..self.clone()
        };
        written == Port::default()
    }
}
