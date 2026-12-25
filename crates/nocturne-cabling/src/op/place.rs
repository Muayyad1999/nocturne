//! Places: made, changed, moved, made one, removed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::Place;

use super::{Family, Right, Said, Set, Settable, one_of};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum PlaceOp {
    #[serde(rename = "place.save")]
    Save(SavePlace),
    #[serde(rename = "place.move")]
    Move(MovePlace),
    #[serde(rename = "place.merge")]
    Merge(MergePlaces),
    #[serde(rename = "place.remove")]
    Remove(RemovePlace),
}

/// Make a place, or write fields of one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavePlace {
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Said>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmp: Option<String>,
    /// The `rev` the change was made from. If the row moved on, it is a
    /// `conflict` and nothing is overwritten.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    /// The sibling it goes in front of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Said>,
    #[serde(flatten)]
    pub set: Set,
}

/// Under another place, or among its siblings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovePlace {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    /// `null` is the top. Must be said: a move without a target is a mistake.
    #[serde(deserialize_with = "said_or_top")]
    pub to: Option<Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Said>,
}

fn said_or_top<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Said>, D::Error> {
    Option::<Said>::deserialize(deserializer)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhichOne {
    /// That of the place that stays.
    Keep,
    /// That of the place that goes.
    Drop,
}

/// Two places that are one: what is in `drop` goes to `keep`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergePlaces {
    pub keep: Said,
    pub drop: Said,
    /// Which of two secrets of one name is right, by that name: `{"Door
    /// code": "keep"}`. Asked for only where both have one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub secrets: BTreeMap<String, WhichOne>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Contents {
    /// Nothing is removed while something is in it.
    #[default]
    Refuse,
    /// The things in it go to *Without a place*, and the places below it with
    /// it.
    Lift,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemovePlace {
    #[serde(rename = "ref")]
    pub of: Said,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<i64>,
    #[serde(default, skip_serializing_if = "Contents::is_refuse")]
    pub contents: Contents,
}

impl Contents {
    fn is_refuse(&self) -> bool {
        *self == Contents::Refuse
    }
}

impl Settable for Place {
    const FIELDS: &'static [&'static str] = &[
        "name", "kind", "parent", "short", "number", "aliases", "notes", "fields", "code", "owner",
        "keep_off", "watch", "lab_id", "closed", "address", "room", "geo", "notices", "defaults",
        "frame", "pattern", "accepted", "duct", "access",
    ];
    const NAMES: &'static [&'static str] = &[
        "parent",
        "owner",
        "access.holder",
        "access.deputy",
        "access.call[]",
    ];
}

impl Family for PlaceOp {
    const WORDS: &'static [&'static str] =
        &["place.save", "place.move", "place.merge", "place.remove"];

    fn word(&self) -> &'static str {
        match self {
            PlaceOp::Save(_) => "place.save",
            PlaceOp::Move(_) => "place.move",
            PlaceOp::Merge(_) => "place.merge",
            PlaceOp::Remove(_) => "place.remove",
        }
    }

    fn right(&self) -> Right {
        match self {
            PlaceOp::Save(_) | PlaceOp::Move(_) => Right::Document,
            PlaceOp::Merge(_) | PlaceOp::Remove(_) => Right::Arrange,
        }
    }

    fn check(&self) -> Result<(), String> {
        match self {
            PlaceOp::Save(op) => {
                one_of(&op.of, &op.tmp)?;
                op.set.check::<Place>()
            }
            _ => Ok(()),
        }
    }
}
