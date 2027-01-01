//! The rows an operation of the `radio:` section gives. An operation is read
//! by the change engine, when a plan needs it; none of these is a collected
//! kind, and nothing keeps one as a document.

use serde::{Deserialize, Serialize};

use crate::parse::Row;

/// A channel the device says it may use (`allowed`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedRow {
    pub control_mhz: u32,
    /// The channel widths it may be used at, in MHz.
    pub widths: Vec<u32>,
    /// `None`: the device printed no mark, which is not "no radar".
    pub radar: Option<bool>,
    pub max_power_dbm: Option<i32>,
    /// In the device's own words.
    pub restrictions: Vec<String>,
}

/// A channel the device says it will walk (`effective_scan_list`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanEntry {
    pub control_mhz: u32,
}

/// A transmitter that a survey decoded (`survey`, `measures: networks`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub address: String,
    pub ssid: Option<String>,
    pub name: Option<String>,
    pub control_mhz: u32,
    pub width_mhz: Option<u32>,
    pub offset_mhz: Option<i32>,
    pub signal_dbm: Option<i32>,
    pub noise_floor_dbm: Option<i32>,
}

/// An armed revert as the device lists it (`guard.check`, `guard.leftover`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardEntry {
    pub name: String,
    pub run_count: Option<u32>,
    pub next_run: Option<DeviceInstant>,
}

/// A moment on the device's own clock. It is compared with another of the same
/// device and with nothing else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInstant {
    /// As the device printed it.
    pub text: String,
    pub seconds: i64,
}

/// The fields of an operation's row, and those without which it is no row.
pub(crate) struct Shape {
    pub fields: Row,
    pub needs: &'static [&'static str],
}

fn shape<T: Default + Serialize>(needs: &'static [&'static str]) -> Shape {
    match serde_json::to_value(T::default()) {
        Ok(serde_json::Value::Object(fields)) => Shape { fields, needs },
        other => unreachable!("an operation's row is a map of fields, not {other:?}"),
    }
}

pub(crate) fn allowed() -> Shape {
    shape::<AllowedRow>(&["control_mhz"])
}

pub(crate) fn scan_entry() -> Shape {
    shape::<ScanEntry>(&["control_mhz"])
}

pub(crate) fn heard() -> Shape {
    shape::<Heard>(&["address", "control_mhz"])
}
