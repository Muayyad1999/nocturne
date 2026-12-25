//! Fields as somebody sent them, and how they go onto a record.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Said;

/// Fields of a record. One that is not named stays as it is, `null` empties
/// it, an object is merged key by key, a list is replaced whole.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Set(pub Map<String, Value>);

/// A field whose value does not fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub field: String,
    pub why: String,
}

/// A record that operations can write fields of.
pub trait Settable: Serialize + DeserializeOwned {
    /// The fields anybody may set. What is missing here (`src`, `checked`,
    /// `rank`, the lines of a cable) is written by the operation itself.
    const FIELDS: &'static [&'static str];
    /// Where a value names another record. A key may be typed there like
    /// anywhere else: `access.holder`, and `access.call[]` for a list.
    const NAMES: &'static [&'static str];
}

impl Set {
    pub fn new() -> Set {
        Set::default()
    }

    /// For whoever makes operations in Rust: `Set::new().with("name", "B")`.
    #[must_use]
    pub fn with(mut self, field: &str, value: impl Into<Value>) -> Set {
        self.0.insert(field.to_owned(), value.into());
        self
    }

    /// The same, where there may be nothing to set.
    #[must_use]
    pub fn with_some(self, field: &str, value: Option<impl Into<Value>>) -> Set {
        match value {
            Some(value) => self.with(field, value),
            None => self,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, field: &str) -> Option<&Value> {
        self.0.get(field)
    }

    /// The text of a field: `None` where it is not named or is no text.
    pub fn text(&self, field: &str) -> Option<&str> {
        self.0.get(field).and_then(Value::as_str)
    }

    /// Refuse a field that is none of `T`'s, by name.
    pub fn check<T: Settable>(&self) -> Result<(), String> {
        match self
            .0
            .keys()
            .find(|field| !T::FIELDS.contains(&field.as_str()))
        {
            Some(field) => Err(format!(
                "`{field}` cannot be set; what can is {}",
                T::FIELDS.join(", ")
            )),
            None => Ok(()),
        }
    }

    /// Every record these fields name, with a way to put its `Ref` in place
    /// of what was typed. The first error ends it.
    pub fn each_name<T: Settable, E>(
        &mut self,
        mut found: impl FnMut(&str, Said) -> Result<String, E>,
    ) -> Result<(), E> {
        for path in T::NAMES {
            let (path, list) = match path.strip_suffix("[]") {
                Some(path) => (path, true),
                None => (*path, false),
            };
            let (field, inner) = match path.split_once('.') {
                Some((field, inner)) => (field, format!("/{}", inner.replace('.', "/"))),
                None => (path, String::new()),
            };
            let named = self
                .0
                .get_mut(field)
                .and_then(|value| value.pointer_mut(&inner));
            let Some(value) = named else {
                continue;
            };
            match value {
                Value::Array(items) if list => {
                    for item in items {
                        if let Value::String(text) = item {
                            *text = found(path, Said(text.clone()))?;
                        }
                    }
                }
                Value::String(text) if !list => *text = found(path, Said(text.clone()))?,
                _ => {}
            }
        }
        Ok(())
    }

    /// These fields on top of a record. The names in it must have been looked
    /// up before.
    pub fn onto<T: Settable>(&self, record: &T) -> Result<T, Wrong> {
        let Ok(Value::Object(before)) = serde_json::to_value(record) else {
            return Err(Wrong {
                field: String::new(),
                why: "the record cannot be written as it is".into(),
            });
        };
        let mut after = before.clone();
        for (field, value) in &self.0 {
            merge(&mut after, field, value);
        }
        serde_json::from_value(Value::Object(after)).map_err(|err| {
            // Which of the fields it was: the first that does not fit alone.
            let culprit = self.0.iter().find_map(|(field, value)| {
                let mut one = before.clone();
                merge(&mut one, field, value);
                serde_json::from_value::<T>(Value::Object(one))
                    .err()
                    .map(|err| (field.clone(), err.to_string()))
            });
            let (field, why) = culprit.unwrap_or((String::new(), err.to_string()));
            Wrong { field, why }
        })
    }
}

fn merge(into: &mut Map<String, Value>, field: &str, value: &Value) {
    match (into.get_mut(field), value) {
        (_, Value::Null) => {
            into.remove(field);
        }
        (Some(Value::Object(old)), Value::Object(new)) => {
            for (key, value) in new {
                merge(old, key, value);
            }
            // What was emptied key by key is empty, not an object of nothing.
            if old.is_empty() {
                into.remove(field);
            }
        }
        (_, Value::Object(new)) => {
            let mut object = Map::new();
            for (key, value) in new {
                merge(&mut object, key, value);
            }
            if !object.is_empty() {
                into.insert(field.to_owned(), Value::Object(object));
            }
        }
        _ => {
            into.insert(field.to_owned(), value.clone());
        }
    }
}

impl From<Map<String, Value>> for Set {
    fn from(fields: Map<String, Value>) -> Set {
        Set(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Cable, Contact, Gear, Place, Port};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn set(value: Value) -> Set {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn what_is_not_named_stays_and_null_empties() {
        let before: Cable = serde_json::from_value(json!({
            "kind": "cord", "number": "17", "lines": [],
            "look": {"colour": "blue", "length_mm": 3000}
        }))
        .unwrap();
        // A list with a column for the colour alone must not cost the length.
        let after = set(json!({"look": {"colour": "red"}}))
            .onto(&before)
            .unwrap();
        let look = after.look.unwrap();
        assert_eq!(
            (look.colour.as_deref(), look.length_mm),
            (Some("red"), Some(3000))
        );
        assert_eq!(after.number.as_deref(), Some("17"));

        let after = set(json!({"number": null, "look": {"colour": null, "length_mm": null}}))
            .onto(&before)
            .unwrap();
        assert_eq!((after.number, after.look), (None, None));
    }

    #[test]
    fn a_value_that_does_not_fit_names_its_field() {
        let wrong = set(json!({"name": "B", "kind": "castle"}))
            .onto(&Place::default())
            .unwrap_err();
        assert_eq!(wrong.field, "kind");
        assert!(
            wrong.why.contains("castle") && wrong.why.contains("building"),
            "{}",
            wrong.why
        );
        let wrong = set(json!({"frame": {"units": 24}}))
            .onto(&Place::default())
            .unwrap_err();
        assert_eq!(wrong.field, "frame");
    }

    #[test]
    fn a_name_inside_a_field_is_looked_up_like_any_other() {
        let mut fields = set(json!({
            "parent": "Building B", "owner": null,
            "access": {"holder": "Bob", "call": ["Ann", "Sara"], "key": "K-12"}
        }));
        let mut asked = Vec::new();
        fields
            .each_name::<Place, ()>(|path, said| {
                asked.push((path.to_owned(), said.0.clone()));
                Ok(format!("contact:{}", said.0.to_lowercase()))
            })
            .unwrap();
        asked.sort();
        assert_eq!(
            asked,
            [
                ("access.call".to_owned(), "Ann".to_owned()),
                ("access.call".into(), "Sara".into()),
                ("access.holder".into(), "Bob".into()),
                ("parent".into(), "Building B".into()),
            ]
        );
        assert_eq!(
            fields.0["access"]["call"],
            json!(["contact:ann", "contact:sara"])
        );
        assert_eq!(fields.0["access"]["key"], "K-12", "no name of a record");
    }

    /// A field somebody adds to a record and forgets here could be stored and
    /// never written, and nobody would notice.
    #[test]
    fn every_field_of_a_record_is_either_settable_or_the_engines_own() {
        fn of<T: Settable>(full: Value, own: &[&str]) {
            let read: T = serde_json::from_value(full.clone()).unwrap();
            let written = serde_json::to_value(&read).unwrap();
            assert_eq!(written, full, "nothing of the example is lost");
            for field in full.as_object().unwrap().keys() {
                let settable = T::FIELDS.contains(&field.as_str());
                let engine = own.contains(&field.as_str());
                assert!(settable != engine, "`{field}` is one or the other");
            }
            for field in T::FIELDS {
                assert!(full.get(*field).is_some(), "the example lacks `{field}`");
            }
        }
        let who = json!({"kind": "here", "id": "here", "name": "This computer"});
        let src = json!({"how": "typed", "by": who, "at": 1, "step": 2});
        let rec = json!({
            "code": "N-0001", "name": "X", "aliases": [{"name": "Y", "until": 3}], "notes": "n",
            "fields": {"door": "red"}, "lab_id": "l", "keep_off": {"why": "lift"}, "watch": true,
            "owner": "contact:a", "src": src, "checked": {"at": 1, "by": who},
            "secrets": [{"name": "Door code", "changed_at": 1, "by": who}]
        });
        let with = |more: Value| {
            let mut full = rec.as_object().unwrap().clone();
            full.extend(more.as_object().unwrap().clone());
            Value::Object(full)
        };
        of::<Place>(
            with(json!({
                "kind": "room", "parent": "place:a", "short": "s", "number": "1.02", "rank": 4,
                "closed": 5, "address": "Mill Lane 1", "room": "R", "geo": {"lat": 1.0, "lon": 2.0},
                "notices": [{"text": "mind the tile"}], "defaults": {"scheme": "s"},
                "frame": {"form": "wall", "units": 12, "from": "bottom", "inches": 19},
                "pattern": "p", "accepted": {"at": 1, "by": who}, "duct": {"inner_mm": 50},
                "access": {"key": "K"}
            })),
            &["src", "checked", "secrets", "rank"],
        );
        of::<Contact>(
            with(json!({"phone": "1", "private": true})),
            &["src", "checked", "secrets", "lab_id"],
        );
        of::<Gear>(
            with(json!({
                "kind": "switch", "place": "place:a", "nowhere": "cloud", "at": {"spot": "above"},
                "device_id": "d", "site": "Building B", "member": {"number": 1}, "macs": ["02:00:00:00:00:01"], "model": "m",
                "ports": "8p", "serial": "s", "asset": "a", "state": "spare", "belongs": "provider",
                "use": "u", "slide": "extend", "budget_w": 60.0, "needs_w": 5.0, "volts": 48.0,
                "rating": {"a": 16.0}, "weight_g": 900, "mount": {"height_m": 3.0, "azimuth": 1.0, "tilt": 2.0},
                "handoff": {"provider": "p", "circuit": "c", "phone": "1"}, "sees": ["place:a"],
                "away": {"why": "lent", "to": "contact:b", "since": 1}, "through": {"1": "2"},
                "hold": {"for": "f"}, "swapped": {"at": 1}, "dates": {"bought": 1}
            })),
            &[
                "src", "checked", "secrets", "lab_id", "state", "site", "swapped", "member",
            ],
        );
        of::<Port>(
            json!({
                "label": "l", "printed": "7", "use": "u", "sits": "Ann", "vlan": 10, "mark": "reserved",
                "for": "Ann", "until": 1, "why": "w", "sleeper": true, "one_building": true,
                "keep_off": {"why": "lift"}, "watch": true, "notes": "n", "fields": {"a": 1},
                "src": src, "checked": {"at": 1, "by": who}
            }),
            &["src", "checked"],
        );
        of::<Cable>(
            with(json!({
                "number": "1", "kind": "cord", "between": "not_known", "look": {"colour": "blue"},
                "metre_marks": [1.0, 2.0], "length_from": "marks", "loops_mm": 5, "bundle": "b",
                "route": ["place:a"], "until": {"on": 1, "owner": "o"}, "sticker": {"text": "t"},
                "strands": {"code": "TIA-598", "per_tube": 12}, "tests": [{"at": 1, "by": who, "pass": true}],
                "lines": []
            })),
            &["src", "checked", "secrets", "lab_id", "lines"],
        );
    }
}
