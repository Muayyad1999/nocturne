//! What somebody wants a property to be, and the numbers in between.

use std::net::IpAddr;

use serde_json::Value;

use super::{Fields, Found, Way};
use crate::ask::{Unasked, decimal};

/// The wanted fields, taken out one by one with the check each needs.
pub(super) struct Want<'f> {
    pub(super) way: &'static Way,
    fields: &'f Fields,
}

impl<'f> Want<'f> {
    pub(super) fn new(way: &'static Way, fields: &'f Fields) -> Result<Want<'f>, Unasked> {
        let want = Want { way, fields };
        for name in fields.keys() {
            if !way.fields.iter().any(|(known, _)| known == name) {
                return Err(want.refuse(name, "the open standard has no place for this"));
            }
        }
        Ok(want)
    }

    pub(super) fn refuse(&self, field: &str, why: impl Into<String>) -> Unasked {
        Unasked::refused(format!("{} {field}", self.way.property), why)
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &'f str> + use<'f> {
        self.fields.keys().map(String::as_str)
    }

    pub(super) fn get(&self, field: &str) -> Option<&'f Value> {
        self.fields.get(field)
    }

    pub(super) fn has(&self, field: &str) -> bool {
        self.fields.contains_key(field)
    }

    /// `true` when it is wanted to be none.
    pub(super) fn is_null(&self, field: &str) -> bool {
        self.get(field).is_some_and(Value::is_null)
    }

    pub(super) fn flag(&self, field: &str) -> Result<Option<bool>, Unasked> {
        match self.get(field) {
            None => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(self.refuse(field, "must be yes or no")),
        }
    }

    pub(super) fn text(&self, field: &str) -> Result<Option<&'f str>, Unasked> {
        match self.get(field) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(self.refuse(field, "must be a text")),
        }
    }

    pub(super) fn word<W: AsRef<str>>(
        &self,
        field: &str,
        words: &[W],
    ) -> Result<Option<&'f str>, Unasked> {
        match self.text(field)? {
            Some(word) if !words.iter().any(|known| known.as_ref() == word) => {
                let words: Vec<&str> = words.iter().map(W::as_ref).collect();
                Err(self.refuse(field, format!("\"{word}\" is none of {}", words.join(", "))))
            }
            word => Ok(word),
        }
    }

    pub(super) fn number(&self, field: &str, from: f64, to: f64) -> Result<Option<f64>, Unasked> {
        match self.get(field) {
            None => Ok(None),
            Some(value) => match value.as_f64() {
                Some(number) if (from..=to).contains(&number) => Ok(Some(number)),
                _ => Err(self.refuse(field, format!("must be a number from {from} to {to}"))),
            },
        }
    }

    pub(super) fn whole(&self, field: &str, from: i64, to: i64) -> Result<Option<i64>, Unasked> {
        match self.get(field) {
            None => Ok(None),
            Some(value) => match value.as_i64() {
                Some(number) if (from..=to).contains(&number) => Ok(Some(number)),
                _ => Err(self.refuse(field, format!("must be a whole number from {from} to {to}"))),
            },
        }
    }

    /// Refuses the fields the device did not tell: what was not in the answer
    /// is never written.
    pub(super) fn only_told(&self, found: &Found) -> Result<(), Unasked> {
        match self.names().find(|name| !found.values.contains_key(*name)) {
            Some(name) => Err(self.refuse(
                name,
                "this device does not tell it, so it cannot be changed this way",
            )),
            None => Ok(()),
        }
    }
}

/// Whether two texts stand for one address: IPv6 has many spellings of each.
pub(super) fn same_address(found: &Value, wanted: &Value) -> bool {
    let address = |value: &Value| value.as_str()?.parse::<IpAddr>().ok();
    found == wanted || (address(found).is_some() && address(found) == address(wanted))
}

pub(super) fn choices<T: Into<Value>>(words: impl IntoIterator<Item = T>) -> Value {
    let words: Vec<Value> = words.into_iter().map(Into::into).collect();
    serde_json::json!({ "choices": words })
}

pub(super) fn span(min: f64, max: f64) -> Value {
    serde_json::json!({ "min": number(min), "max": number(max) })
}

/// A whole number without a `.0` where it is one, and no more digits than
/// anything here has a meaning for.
pub(super) fn number(value: f64) -> Value {
    let rounded = (value * 1e4).round() / 1e4;
    if rounded.fract() == 0.0 && rounded.abs() < 9e15 {
        Value::from(rounded as i64)
    } else {
        Value::from(rounded)
    }
}

/// Our 0 to 100 for a number of the device between two others.
pub(super) fn percent(value: f64, min: f64, max: f64) -> Option<i64> {
    (max > min && value.is_finite())
        .then(|| (((value - min) / (max - min)).clamp(0.0, 1.0) * 100.0).round() as i64)
}

/// The device's number for our 0 to 100, in the form the device wrote it
/// before: one that has whole numbers there may not read others.
pub(super) fn from_percent(percent: f64, min: f64, max: f64, before: &str) -> String {
    let value = min + percent / 100.0 * (max - min);
    if before.contains('.') || max - min < 2.0 {
        decimal(value)
    } else {
        decimal(value.round())
    }
}
