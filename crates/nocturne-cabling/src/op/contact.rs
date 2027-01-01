//! People to call.

use serde::{Deserialize, Serialize};

use crate::model::Contact;

use super::{Family, Right, Said, Set, Settable, one_of};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum ContactOp {
    #[serde(rename = "contact.save")]
    Save(SaveContact),
    #[serde(rename = "contact.remove")]
    Remove(RemoveContact),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveContact {
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Said>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(flatten)]
    pub set: Set,
}

/// Taken off every door it stands at; the preview names them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveContact {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
}

impl Settable for Contact {
    const FIELDS: &'static [&'static str] = &[
        "name", "phone", "private", "aliases", "notes", "fields", "code", "owner", "keep_off",
        "watch",
    ];
    const NAMES: &'static [&'static str] = &["owner"];
}

impl Family for ContactOp {
    const WORDS: &'static [&'static str] = &["contact.save", "contact.remove"];

    fn word(&self) -> &'static str {
        match self {
            ContactOp::Save(_) => "contact.save",
            ContactOp::Remove(_) => "contact.remove",
        }
    }

    fn right(&self) -> Right {
        Right::Document
    }

    fn check(&self) -> Result<(), String> {
        match self {
            ContactOp::Save(op) => {
                one_of(&op.of, &op.tmp)?;
                op.set.check::<Contact>()
            }
            ContactOp::Remove(_) => Ok(()),
        }
    }
}
