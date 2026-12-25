//! People to call. Not accounts: a key holder need not know Nocturne.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Rec;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contact {
    #[serde(flatten)]
    pub rec: Rec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// A number for a few, never on a printout.
    #[serde(skip_serializing_if = "super::off")]
    pub private: bool,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}
