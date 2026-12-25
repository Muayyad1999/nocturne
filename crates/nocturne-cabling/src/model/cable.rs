//! Cables: from one socket to another, and everything between.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ident::Ref;

use super::{Rec, Who};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CableKind {
    #[default]
    Cord,
    /// In the wall, from a panel to a jack.
    Fixed,
    Trunk,
    Breakout,
    Dac,
    Power,
    Console,
    Stack,
    Radio,
}

/// One end of one line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum End {
    Port {
        port: Ref,
    },
    /// It goes there, and nobody knows into which port.
    Gear {
        gear: Ref,
    },
    /// It goes out of sight: "through the ceiling".
    Text {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<Ref>,
        text: String,
    },
}

impl End {
    pub fn port(&self) -> Option<&Ref> {
        match self {
            End::Port { port } => Some(port),
            _ => None,
        }
    }

    /// The thing it ends at, whether or not the port is known.
    pub fn gear(&self) -> Option<Ref> {
        match self {
            End::Port { port } => port.gear_of_port(),
            End::Gear { gear } => Some(gear.clone()),
            End::Text { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineState {
    Broken,
    Spare,
}

/// One line of a cable: a cord has one, a trunk of 48 strands has 48.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    pub n: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a: Option<End>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<End>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<LineState>,
}

/// What it looks like, for whoever has to find it in a bundle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    /// `cat6a`, `om4`, `os2` …
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub of_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LengthFrom {
    Typed,
    /// The difference of the two metre marks printed on it.
    Marks,
    Estimate,
}

/// A cord that is there for a while: until when, and whose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UntilBack {
    pub on: i64,
    pub owner: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sticker {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Strands {
    /// The order of colours, `TIA-598` for one.
    pub code: String,
    pub per_tube: u32,
}

/// A measurement of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CableTest {
    pub at: i64,
    pub by: Who,
    pub pass: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mm: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss_db: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cable {
    #[serde(flatten)]
    pub rec: Rec,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    pub kind: CableKind,
    /// `not_known`: taken over from what two devices say of each other, and
    /// nobody has said yet that it is one cord.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub between: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metre_marks: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length_from: Option<LengthFrom>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loops_mm: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub route: Vec<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<UntilBack>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker: Option<Sticker>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strands: Option<Strands>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<CableTest>,
    pub lines: Vec<Line>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl Cable {
    /// Every end that is written, with its line and its letter.
    pub fn ends(&self) -> impl Iterator<Item = (u32, char, &End)> {
        self.lines.iter().flat_map(|line| {
            [('a', &line.a), ('b', &line.b)]
                .into_iter()
                .filter_map(move |(letter, end)| end.as_ref().map(|end| (line.n, letter, end)))
        })
    }

    /// The end across from `letter` on line `n`.
    pub fn across(&self, n: u32, letter: char) -> Option<&End> {
        let line = self.lines.iter().find(|line| line.n == n)?;
        if letter == 'a' {
            line.b.as_ref()
        } else {
            line.a.as_ref()
        }
    }

    /// Every thing it touches, once each, in the order of its ends.
    pub fn things(&self) -> Vec<Ref> {
        let mut things: Vec<Ref> = Vec::new();
        for (_, _, end) in self.ends() {
            if let Some(gear) = end.gear()
                && !things.contains(&gear)
            {
                things.push(gear);
            }
        }
        things
    }
}
