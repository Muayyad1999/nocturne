//! What was seen or heard of a thing, word for word.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How much of one field is looked at. A device chooses what it writes, and
/// nothing a rule looks for stands further back than this.
pub const FIELD_MAX: usize = 4 * 1024;

/// The same for a whole page or the description of a video stream, which are
/// long by nature. More is not read off the wire either.
pub const PAGE_MAX: usize = 64 * 1024;

/// How many entries of one list are looked at: a device that has every port
/// open is a device that answers for every port, not a richer description.
pub const LIST_MAX: usize = 1024;

/// How many observations of one thing are looked at. Discovery keeps 64; this
/// is only the point at which a caller's mistake stops costing time. The words
/// of persons are counted apart from it, so that no sighting pushes one out.
pub const SEEN_MAX: usize = 1024;

/// One thing seen or heard, with who said it, when and how.
///
/// It is never edited. The next one of the same field over the same way takes
/// its place, and whoever stores them keeps the one before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    /// The exact name of the field, `rtsp.sdp`. The packs list every one there
    /// is (`words` in `data/fields.yaml`); one they do not know says nothing.
    pub field: String,
    /// What was said, as it was said. `null` in every state but
    /// [`State::Value`].
    #[serde(default)]
    pub value: Value,
    /// When it was last seen so, in milliseconds since 1970, by the caller's
    /// clock: this crate has none.
    pub at: i64,
    /// When it was first seen so.
    pub first_at: i64,
    /// Over which way it came: `192.0.2.31:554`, `SW-B2 port 7`. For a word a
    /// person typed, who typed it.
    pub via: String,
    pub asked: Asked,
    /// Which credential it was asked with: its id, never the secret. What a
    /// device says to somebody signed in weighs more than what it tells
    /// everybody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    #[serde(default)]
    pub state: State,
    /// Why there is no value, or anything else worth keeping: "no SNMP login
    /// chosen for this network".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// How an observation came about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asked {
    /// Nocturne asked the thing itself.
    #[default]
    WeAsked,
    /// The thing announced it without being asked.
    ItAnnounced,
    /// Another device said it of this one: a switch, a recorder, a router.
    Told,
}

/// What came back. Nothing has nine names, and none of them may be turned
/// into another: "it has none", "it would not say" and "nobody asked" lead to
/// three different next steps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It said something: `value` holds it.
    #[default]
    Value,
    /// It was asked and there is none.
    Empty,
    /// It said no.
    Refused,
    /// It wants a login, and none was offered.
    NeedsLogin,
    /// Nobody listens there.
    Closed,
    /// No answer in time.
    Timeout,
    /// Nobody asked; `note` says why.
    NotAsked,
    /// It answered nonsense, which is kept for support.
    Broken,
    /// This model has no such thing.
    NotSupported,
}

impl Observation {
    /// Something seen at `at` over `via`.
    pub fn value(field: &str, value: impl Into<Value>, at: i64, via: &str) -> Self {
        Observation {
            field: field.to_owned(),
            value: value.into(),
            at,
            first_at: at,
            via: via.to_owned(),
            asked: Asked::WeAsked,
            login: None,
            state: State::Value,
            note: None,
        }
    }

    /// A field that has no value, and in which way it has none.
    pub fn nothing(field: &str, state: State, at: i64, via: &str) -> Self {
        Observation {
            state,
            ..Observation::value(field, Value::Null, at, via)
        }
    }

    /// The same, said after signing in with this credential.
    pub fn signed_in(self, credential_id: &str) -> Self {
        Observation {
            login: Some(credential_id.to_owned()),
            ..self
        }
    }

    /// The same, announced by the thing itself.
    pub fn announced(self) -> Self {
        Observation {
            asked: Asked::ItAnnounced,
            ..self
        }
    }

    /// The same, said by another device.
    pub fn told(self) -> Self {
        Observation {
            asked: Asked::Told,
            ..self
        }
    }

    /// The same with a word on why.
    pub fn because(self, note: &str) -> Self {
        Observation {
            note: Some(note.to_owned()),
            ..self
        }
    }

    /// The same without what no rule looks at: a device may say a megabyte
    /// where a name belongs, and nobody wants to keep it.
    pub fn cut(mut self) -> Self {
        let limit = limit_of(&self.field);
        let shorten = |value: &mut Value| {
            if let Value::String(text) = value {
                text.truncate(cut(text, limit).len());
            }
        };
        match &mut self.value {
            Value::Array(items) => {
                items.truncate(LIST_MAX);
                items.iter_mut().for_each(shorten);
            }
            one => shorten(one),
        }
        self
    }

    /// The source of the field: `rtsp` of `rtsp.sdp`.
    pub fn source(&self) -> &str {
        self.field.split('.').next().unwrap_or_default()
    }

    /// A field that says yes, in whatever form its source writes that.
    pub(crate) fn is_true(&self) -> bool {
        self.texts().iter().any(|text| text == "true")
    }

    /// The same for no.
    pub(crate) fn is_false(&self) -> bool {
        self.texts().iter().any(|text| text == "false")
    }

    /// The texts a rule looks at: one for a plain value, one an entry for a
    /// list, none when there is no value.
    pub(crate) fn texts(&self) -> Vec<Cow<'_, str>> {
        if self.state != State::Value {
            return Vec::new();
        }
        let limit = limit_of(&self.field);
        match &self.value {
            Value::Array(items) => items
                .iter()
                .take(LIST_MAX)
                .filter_map(|item| text_of(item, limit))
                .collect(),
            one => text_of(one, limit).into_iter().collect(),
        }
    }
}

/// How much of this field is looked at.
fn limit_of(field: &str) -> usize {
    if field.ends_with(".sdp") || field.ends_with(".body") {
        PAGE_MAX
    } else {
        FIELD_MAX
    }
}

/// A plain value as text, cut to `limit` bytes. `401` and `"401"` are the same
/// to a rule, because one source reads a number where another reads letters.
pub(crate) fn text_of(value: &Value, limit: usize) -> Option<Cow<'_, str>> {
    match value {
        Value::Null | Value::Array(_) | Value::Object(_) => None,
        Value::Bool(true) => Some(Cow::Borrowed("true")),
        Value::Bool(false) => Some(Cow::Borrowed("false")),
        Value::Number(number) => Some(Cow::Owned(match number.as_f64() {
            // `80.0` out of a JSON answer is port 80.
            Some(float)
                if !number.is_i64()
                    && !number.is_u64()
                    && float.fract() == 0.0
                    && float.abs() < 9.0e15 =>
            {
                format!("{float:.0}")
            }
            _ => number.to_string(),
        })),
        Value::String(text) => Some(Cow::Borrowed(cut(text, limit))),
    }
}

/// The first `limit` bytes of a text, at a letter's edge.
pub(crate) fn cut(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_wire_has_the_words_of_the_contract() {
        let seen = Observation::value("rtsp.status", 401, 1_000, "192.0.2.31:554")
            .signed_in("cred-1")
            .because("asked again after a restart");
        assert_eq!(
            serde_json::to_value(&seen).unwrap(),
            json!({
                "field": "rtsp.status", "value": 401, "at": 1_000, "first_at": 1_000,
                "via": "192.0.2.31:554", "asked": "we_asked", "login": "cred-1",
                "state": "value", "note": "asked again after a restart"
            })
        );
        let states: Vec<Value> = [
            State::Value,
            State::Empty,
            State::Refused,
            State::NeedsLogin,
            State::Closed,
            State::Timeout,
            State::NotAsked,
            State::Broken,
            State::NotSupported,
        ]
        .iter()
        .map(|state| serde_json::to_value(state).unwrap())
        .collect();
        assert_eq!(
            json!(states),
            json!([
                "value",
                "empty",
                "refused",
                "needs_login",
                "closed",
                "timeout",
                "not_asked",
                "broken",
                "not_supported"
            ])
        );
        assert_eq!(
            serde_json::to_value([Asked::WeAsked, Asked::ItAnnounced, Asked::Told]).unwrap(),
            json!(["we_asked", "it_announced", "told"])
        );
        let back: Observation =
            serde_json::from_value(serde_json::to_value(&seen).unwrap()).unwrap();
        assert_eq!(back, seen);
    }

    #[test]
    fn a_number_and_its_letters_are_the_same_text() {
        for (value, text) in [
            (json!(401), "401"),
            (json!("401"), "401"),
            (json!(401.0), "401"),
            (json!(-1_616_143_106), "-1616143106"),
            (json!(2.5), "2.5"),
            (json!(true), "true"),
        ] {
            assert_eq!(text_of(&value, 100).unwrap(), text);
        }
        assert_eq!(text_of(&json!({"a": 1}), 100), None);
        assert_eq!(text_of(&json!(null), 100), None);
    }

    #[test]
    fn a_value_is_cut_at_a_letters_edge_and_a_page_later_than_a_field() {
        let long = "ü".repeat(PAGE_MAX);
        let field = Observation::value("http.title", long.clone(), 0, "");
        assert_eq!(field.texts()[0].len(), FIELD_MAX);
        let odd = Observation::value("http.title", format!("a{long}"), 0, "");
        assert_eq!(odd.texts()[0].len(), FIELD_MAX - 1);
        let page = Observation::value("rtsp.sdp", long, 0, "");
        assert_eq!(page.texts()[0].len(), PAGE_MAX);
    }

    #[test]
    fn a_field_without_a_value_has_nothing_to_look_at_whatever_it_carries() {
        let mut broken = Observation::nothing("http.title", State::Broken, 0, "");
        broken.value = json!("WEB SERVICE");
        assert!(broken.texts().is_empty(), "nonsense is kept, not believed");
    }
}
