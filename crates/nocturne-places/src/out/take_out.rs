//! What is about people, taken out of an answer.
//!
//! It works on the answer as it leaves, whatever made it, by what stands in
//! it: a method that gains a field about somebody cannot forget to ask.

use nocturne_cabling::op::Right;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::settings::{FieldKind, PlacesSettings};

/// Something this caller may not see was taken out of an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LeftOut {
    pub what: &'static str,
    /// The right with which it is there.
    pub right: Right,
    pub count: usize,
}

/// Which of the fields are about somebody.
#[derive(Clone, Debug, Default)]
pub struct People {
    /// The keys of the own fields of kind `person`.
    fields: Vec<String>,
}

impl People {
    pub fn of(settings: &PlacesSettings) -> People {
        People {
            fields: settings
                .fields
                .iter()
                .filter(|field| field.kind == FieldKind::Person)
                .map(|field| field.key.clone())
                .collect(),
        }
    }
}

#[derive(Default)]
struct Counted {
    contacts: usize,
    sits: usize,
    fields: usize,
    photos: usize,
}

/// Take out contacts and whoever holds a key, *Who sits here*, own fields of
/// kind person and private photographs, and say so in `left_out`.
pub fn take_out(answer: &mut Value, people: &People) {
    let mut counted = Counted::default();
    walk(answer, people, &mut counted);
    let said: Vec<LeftOut> = [
        ("contacts", counted.contacts),
        ("sits", counted.sits),
        ("personal_fields", counted.fields),
        ("private_photos", counted.photos),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(what, count)| LeftOut {
        what,
        right: Right::Field,
        count,
    })
    .collect();
    if said.is_empty() {
        return;
    }
    if let Value::Object(answer) = answer {
        match answer.get_mut("left_out") {
            Some(Value::Array(there)) => there.extend(said.iter().map(|one| json!(one))),
            _ => {
                answer.insert("left_out".into(), json!(said));
            }
        }
    }
}

/// Whether an answer as a whole is about a person to call: then nothing is
/// left of it.
pub fn is_a_person(answer: &Value) -> bool {
    answer.is_object() && is_contact(answer)
}

/// `contact:<id>`, or a row or a mention of one.
fn is_contact(value: &Value) -> bool {
    match value {
        Value::String(text) => text.starts_with("contact:"),
        Value::Object(object) => object.get("ref").is_some_and(is_contact),
        _ => false,
    }
}

fn is_private_photo(value: &Value) -> bool {
    value.get("private").and_then(Value::as_bool) == Some(true)
        && value
            .get("ref")
            .and_then(Value::as_str)
            .is_some_and(|of| of.starts_with("photo:"))
}

fn walk(value: &mut Value, people: &People, counted: &mut Counted) {
    match value {
        Value::Array(items) => {
            items.retain(|item| {
                counted.contacts += usize::from(is_contact(item));
                counted.photos += usize::from(is_private_photo(item));
                !is_contact(item) && !is_private_photo(item)
            });
            for item in items {
                walk(item, people, counted);
            }
        }
        Value::Object(object) => {
            from_object(object, people, counted);
            for (_, value) in object.iter_mut() {
                walk(value, people, counted);
            }
        }
        _ => {}
    }
}

fn from_object(object: &mut Map<String, Value>, people: &People, counted: &mut Counted) {
    object.retain(|key, value| {
        // `call` and `contacts` hold nothing else, and are gone as a whole:
        // an empty list would say that there is nobody.
        let contact = is_contact(value)
            || (matches!(key.as_str(), "call" | "contacts")
                && value
                    .as_array()
                    .is_some_and(|items| items.iter().any(is_contact)));
        if contact {
            counted.contacts += value.as_array().map_or(1, Vec::len);
        }
        let sits = key == "sits" && value.is_string();
        counted.sits += usize::from(sits);
        !contact && !sits
    });
    if let Some(Value::Object(fields)) = object.get_mut("fields") {
        let before = fields.len();
        fields.retain(|key, _| !people.fields.contains(key));
        counted.fields += before - fields.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn what_is_about_people_is_gone_and_the_answer_says_so() {
        let people = People {
            fields: vec!["tenant".into()],
        };
        let mut answer = json!({
            "ref": "place:c", "name": "Closet 2",
            "record": {
                "ref": "place:c", "owner": "contact:a",
                "access": {"key": "K-12", "holder": "contact:a", "call": ["contact:a", "contact:b"], "card": "red"},
                "fields": {"tenant": "Ann Miller", "door": "red"}
            },
            "contacts": [{"ref": "contact:a", "role": "holder", "name": "Ann", "phone": "1"}],
            "changes": [
                {"ref": "port:g|f|7", "before": {"sits": "Ann", "label": "204"}, "after": {"label": "204"}},
                {"ref": "contact:a", "name": "Ann", "after": {"phone": "1"}}
            ],
            "photos": [{"ref": "photo:1", "private": true}, {"ref": "photo:2"}]
        });
        take_out(&mut answer, &people);
        let text = answer.to_string();
        assert!(
            !text.contains("Ann") && !text.contains("contact:"),
            "{text}"
        );
        assert_eq!(
            answer["record"]["access"],
            json!({"key": "K-12", "card": "red"})
        );
        assert_eq!(answer["record"]["fields"], json!({"door": "red"}));
        assert_eq!(
            answer["changes"],
            json!([{"ref": "port:g|f|7", "before": {"label": "204"}, "after": {"label": "204"}}])
        );
        assert_eq!(answer["photos"], json!([{"ref": "photo:2"}]));
        assert_eq!(
            answer.get("contacts"),
            None,
            "gone, and not an empty list that would say there is nobody"
        );
        assert_eq!(
            answer["left_out"],
            json!([
                {"what": "contacts", "right": "field", "count": 6},
                {"what": "sits", "right": "field", "count": 1},
                {"what": "personal_fields", "right": "field", "count": 1},
                {"what": "private_photos", "right": "field", "count": 1}
            ])
        );
    }

    #[test]
    fn an_answer_without_people_in_it_is_left_alone() {
        let mut answer =
            json!({"rows": [{"ref": "gear:x", "handoff": {"phone": "0800"}, "fields": ["sits"]}]});
        let before = answer.clone();
        take_out(&mut answer, &People::default());
        assert_eq!(answer, before);
    }
}
