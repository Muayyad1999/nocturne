//! How an operation names something.

use serde::{Deserialize, Serialize};

use crate::ident::Ref;

/// What somebody said to name a record: a [`Ref`], `tmp:x` for what an earlier
/// operation of the list makes, a name, an address, a code, `SW-B2 7`.
///
/// It means nothing until it was looked up ([`crate::ident::resolve`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Said(pub String);

impl Said {
    /// The `x` of `tmp:x`.
    pub fn tmp(&self) -> Option<&str> {
        self.0.strip_prefix("tmp:")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Said {
    fn from(text: &str) -> Said {
        Said(text.to_owned())
    }
}

impl From<String> for Said {
    fn from(text: String) -> Said {
        Said(text)
    }
}

impl From<&Ref> for Said {
    fn from(of: &Ref) -> Said {
        Said(of.to_string())
    }
}

impl From<Ref> for Said {
    fn from(of: Ref) -> Said {
        Said(of.to_string())
    }
}

/// One side of a connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Side {
    /// A port, a range of ports ("Panel A 1-24"), or a thing whose port is
    /// not known.
    Said(Said),
    /// Ports in the order they are to be taken.
    Many(Vec<Said>),
    /// Out of sight: "through the ceiling", and at which place.
    Text(OutOfSight),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutOfSight {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Said>,
    pub text: String,
}

impl From<&str> for Side {
    fn from(text: &str) -> Side {
        Side::Said(text.into())
    }
}

impl From<&Ref> for Side {
    fn from(of: &Ref) -> Side {
        Side::Said(of.into())
    }
}
