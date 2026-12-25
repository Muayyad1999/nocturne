//! What was decided about a finding, and what somebody left for Review.

use serde::{Deserialize, Serialize};

use crate::ident::Ref;
use crate::model::Decide;

use super::{Family, Right, Said};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum SettleOp {
    #[serde(rename = "decide")]
    Decide(DecideOn),
}

/// The finding or proposal with that key is settled.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideOn {
    pub key: String,
    #[serde(rename = "do")]
    pub does: Decide,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum RemarkOp {
    #[serde(rename = "remark.add")]
    Add(AddRemark),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddRemark {
    pub of: Said,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub photos: Vec<Ref>,
}

impl Family for SettleOp {
    const WORDS: &'static [&'static str] = &["decide"];

    fn word(&self) -> &'static str {
        "decide"
    }

    fn right(&self) -> Right {
        Right::Document
    }

    fn check(&self) -> Result<(), String> {
        let SettleOp::Decide(op) = self;
        // The key is stored as the id of the decision's row.
        if Ref::parse(&format!("decision:{}", op.key)).is_none() {
            return Err("`key` is the finding's own key".into());
        }
        Ok(())
    }
}

impl Family for RemarkOp {
    const WORDS: &'static [&'static str] = &["remark.add"];

    fn word(&self) -> &'static str {
        "remark.add"
    }

    fn right(&self) -> Right {
        Right::Field
    }
}
