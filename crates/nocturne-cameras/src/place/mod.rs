//! Where a camera is. **Nobody tells it, and nothing here is kept**: the port
//! comes from the switches' tables, the building from what a person wrote on
//! the switch.
//!
//! Asked in this order: `places.where`; without Places `locate.hosts` of
//! topology, by MAC address before IP address, with the switch's *Site* as the
//! building. [`near`] finds the port among all that list an address, [`rules`]
//! decides what may be said at all, [`line`] makes the one short line.
//!
//! The one thing that is remembered is the port a camera was *last* seen on
//! ([`crate::db::LastSeen`]): a switch forgets a silent camera in minutes, and
//! that camera is the one somebody is sent to look for.

pub mod ask;
mod ends;
pub mod line;
mod near;
pub mod places;
pub mod rules;
pub mod switches;

use std::collections::HashMap;

use nocturne_app::error::AppResult;
use nocturne_app::{App, AppBuilder};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use ask::throw_away;

use crate::db::World;

/// The words of Places, and `through` and `asking`, which are ours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    Port,
    Shared,
    BoxPort,
    Box,
    OneOf,
    Behind,
    Recorder,
    Air,
    Wifi,
    Conflict,
    BehindSwitch,
    Placed,
    Last,
    Never,
    NotRead,
    NoMac,
    Through,
    /// It is being looked for at this moment, for the first time.
    #[default]
    Asking,
    /// What only Places says, of things that are seldom a camera.
    Which,
    Itself,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Building {
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    pub name: String,
    /// False where it is assumed, or follows from something that is.
    pub sure: bool,
    /// Whose word it is: `switch`, `box`, `recorder`, `written` or `places`.
    pub from: String,
}

/// A switch or a box, and the port on it where that is known.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Port {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
}

/// What a button calls, or where it leads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Does {
    Call { method: String, params: Value },
    Go { go: String },
}

/// A button: what it says and what it does. Nothing happens before the press.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub label: String,
    pub does: Does,
    /// What it is called in a list, where it stands beside the line itself and
    /// not behind a press on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beside: Option<String>,
}

impl Offer {
    pub fn call(label: impl Into<String>, method: &str, params: Value) -> Offer {
        Offer {
            label: label.into(),
            does: Does::Call {
                method: method.into(),
                params,
            },
            beside: None,
        }
    }

    pub fn go(label: impl Into<String>, path: impl Into<String>) -> Offer {
        Offer {
            label: label.into(),
            does: Does::Go { go: path.into() },
            beside: None,
        }
    }

    pub fn beside(self, short: &str) -> Offer {
        Offer {
            beside: Some(short.into()),
            ..self
        }
    }
}

/// What stands beside the name of a camera, everywhere.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Where {
    pub line: String,
    /// The same below a heading that names the building and the switch or box
    /// it hangs on: what the heading does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    pub word: Word,
    /// Its own port, with a proof.
    pub exact: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub building: Option<Building>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    /// The switch that can be read, and its port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch: Option<Port>,
    /// The box between that port and the camera.
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    pub on_box: Option<Port>,
    /// How many others are on the same port.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub others: Option<usize>,
    /// When the table was read, or the word written, that says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// What speaks against it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doubt: Option<String>,
    /// The building somebody wrote on the camera, where the network says
    /// another one. Both are said; nobody here decides who is right.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Offer>,
}

/// The same with its reasons, for the page of one camera.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    #[serde(flatten)]
    pub shown: Where,
    /// A whole sentence.
    pub text: String,
    /// Step by step, each with the age of the table it comes from.
    pub how: Vec<String>,
}

/// A switch whose tables were not read, and since when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotRead {
    pub device_id: String,
    pub name: String,
    pub why: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// How much was looked at: what stands beside every claim over several
/// devices.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    /// Switches whose table of addresses is known.
    pub read: usize,
    pub of: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub oldest_at: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_read: Vec<NotRead>,
    /// The tables are being read anew; a correction comes as an event.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asking: bool,
    /// Nobody in this build can say where anything hangs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
}

/// The answer for every camera of the inventory.
pub struct Places {
    pub of: HashMap<String, Place>,
    pub reading: Reading,
}

impl Places {
    pub fn get(&self, device_id: &str) -> Place {
        self.of.get(device_id).cloned().unwrap_or_default()
    }
}

/// Where every camera is.
///
/// All of them and not the page alone: the line on top counts them, a filter
/// asks for a building, and the tables are read once either way.
pub async fn of_all(app: &App, world: &World) -> AppResult<Places> {
    if let Some(places) = places::ask(app, world).await? {
        return Ok(places);
    }
    let (tables, asking) = ask::tables(app, world).await?;
    Ok(rules::places(world, &tables, asking))
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(ask::Asked::default());
    switches::init(builder);
}
