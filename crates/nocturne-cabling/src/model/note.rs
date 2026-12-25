//! What a person decided about a finding, and what they left for Review.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ident::Ref;

use super::Src;

/// What is done with a finding or a proposal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decide {
    /// What is written is right, and it stays.
    Keep,
    /// Not now; it comes back.
    Ignore,
    /// The proposal is wrong.
    NotThat,
}

/// Kept under the finding's key, so the same finding stays settled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    #[serde(rename = "do")]
    pub does: Decide,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    #[serde(default)]
    pub src: Src,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// "This is not right", said by somebody who cannot put it right themselves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remark {
    pub of: Ref,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<Ref>,
    #[serde(default)]
    pub src: Src,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}
