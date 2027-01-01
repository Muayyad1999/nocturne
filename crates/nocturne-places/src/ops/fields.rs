//! Fields as they were sent, onto a record: cleaned, looked up, and nothing
//! that somebody else keeps.

use nocturne_cabling::ident::{RefKind, same_name};
use nocturne_cabling::model::{Alias, Fields, Rec};
use nocturne_cabling::op::{Said, Set, Settable};
use nocturne_cabling::rules::{Code, clean_name, clean_note, listing, looks_like_a_secret};
use serde_json::Value;

use super::names::From;
use super::title::field_words;
use super::{Doing, Stop, stop};
use crate::settings::FieldKind;

/// Texts of several lines. Every other text is a name: one line, 200
/// characters.
const LONG: &[&str] = &[
    "notes", "rules", "hours", "breaker", "light", "text", "why", "holes", "open",
];
/// A list in a record is written by hand, and a thousand is no hand.
const MOST: usize = 1_000;
const DEEPEST: usize = 6;

impl Doing<'_> {
    /// The fields with every text cleaned and every name looked up.
    pub(super) fn fields<T: Settable>(&mut self, set: &Set, from: &From) -> Result<Set, Stop> {
        let mut set = set.clone();
        for (field, value) in &mut set.0 {
            clean(field, field, value, 0)?;
        }
        set.each_name::<T, Stop>(|path, said| {
            if said.as_str().trim().is_empty() {
                return Err(stop(
                    Code::WrongValue,
                    format!("Nothing is named for {}.", field_words(path)),
                ));
            }
            let of = match path {
                "parent" | "place" => self.place(&said, from)?,
                "at.on" => self.thing(&said, from)?,
                "sees" | "route" => self.one_of(&said, &[RefKind::Place, RefKind::Gear], from)?,
                _ => self.contact(&said)?,
            };
            Ok(of.to_string())
        })?;
        if let Some(Value::String(said)) = set.0.get_mut("use") {
            *said = self.a_use(said)?;
        }
        Ok(set)
    }

    /// One of the uses in the settings, by its name or as it is kept. Any
    /// other word would be one that no page shows and no rule knows.
    fn a_use(&self, said: &str) -> Result<String, Stop> {
        let uses = &self.moment.settings.uses;
        uses.iter()
            .find(|known| known.id == said || same_name(&known.name, said))
            .map(|known| known.id.clone())
            .ok_or_else(|| {
                let names: Vec<String> = uses.iter().map(|known| known.name.clone()).collect();
                stop(
                    Code::WrongValue,
                    format!(
                        "“{said}” is none of the uses in the settings: {}.",
                        listing(&names, 12)
                    ),
                )
            })
    }

    /// These fields on top of the record.
    pub(super) fn onto<T: Settable>(&self, set: &Set, record: &T) -> Result<T, Stop> {
        set.onto(record).map_err(|wrong| {
            stop(
                Code::WrongValue,
                format!(
                    "{} does not fit: {}.",
                    field_words_large(&wrong.field),
                    wrong.why
                ),
            )
        })
    }

    /// What every record has, after its fields were set: old names stay, own
    /// fields fit what the settings say of them, and what reads like a
    /// password is said.
    pub(super) fn tidy(
        &mut self,
        before: Option<&Rec>,
        rec: &mut Rec,
        set: &Set,
    ) -> Result<(), Stop> {
        let at = self.moment.at;
        // What it was called until now, and what it was called before that.
        let mut old: Vec<Alias> = Vec::new();
        let mut further: Vec<Alias> = Vec::new();
        for alias in std::mem::take(&mut rec.aliases) {
            let name = clean_name("another name", &alias.name)?;
            // Only what is still a name can be sent; since when an old one is
            // old is written here and nowhere else.
            let was_old = before
                .into_iter()
                .flat_map(|rec| &rec.aliases)
                .any(|was| was.until.is_some() && was.until == alias.until && was.name == name);
            further.push(Alias {
                name,
                until: alias.until.filter(|_| was_old),
            });
        }
        if let Some(before) = before {
            if !before.name.is_empty() && !same_name(&before.name, &rec.name) {
                old.push(Alias {
                    name: before.name.clone(),
                    until: Some(at),
                });
            }
            if let Some(code) = &before.code
                && rec.code.as_ref() != Some(code)
            {
                old.push(Alias {
                    name: code.clone(),
                    until: Some(at),
                });
            }
            old.extend(
                before
                    .aliases
                    .iter()
                    .filter(|alias| alias.until.is_some())
                    .cloned(),
            );
        }
        let mut aliases: Vec<Alias> = Vec::new();
        for alias in further.into_iter().chain(old) {
            let already = same_name(&alias.name, &rec.name)
                || aliases
                    .iter()
                    .any(|other| same_name(&other.name, &alias.name));
            if !already {
                aliases.push(alias);
            }
        }
        rec.aliases = aliases;

        self.own_fields(&rec.fields, set)?;
        if let Some(keep_off) = &rec.keep_off
            && keep_off.why.trim().is_empty()
        {
            return Err(stop(
                Code::NoName,
                "Say why it is not to be touched: that is what others read.",
            ));
        }
        self.secrets_in(set);
        Ok(())
    }

    /// Only fields that are defined, with a value of their kind. Asked of
    /// those that are written now: one whose definition is gone from the
    /// settings stays as it is, and is in nobody's way.
    pub(super) fn own_fields(&self, fields: &Fields, set: &Set) -> Result<(), Stop> {
        let Some(Value::Object(written)) = set.get("fields") else {
            return Ok(());
        };
        for (key, value) in fields.iter().filter(|(key, _)| written.contains_key(*key)) {
            let Some(field) = self
                .moment
                .settings
                .fields
                .iter()
                .find(|field| &field.key == key)
            else {
                return Err(stop(
                    Code::WrongValue,
                    format!("There is no field of your own with the key “{key}”."),
                ));
            };
            let fits = match field.kind {
                FieldKind::Text | FieldKind::Address | FieldKind::Person => value.is_string(),
                FieldKind::Number => value.is_number(),
                // Milliseconds since the epoch, like every other time.
                FieldKind::Date => value.is_i64(),
                FieldKind::Choice => value
                    .as_str()
                    .is_some_and(|text| field.choices.iter().any(|choice| choice == text)),
            };
            if !fits {
                let wants = match field.kind {
                    FieldKind::Text => "a text".into(),
                    FieldKind::Address => "an address".into(),
                    FieldKind::Person => "a name".into(),
                    FieldKind::Number => "a number".into(),
                    FieldKind::Date => "a date".into(),
                    FieldKind::Choice => format!("one of {}", field.choices.join(", ")),
                };
                return Err(stop(
                    Code::WrongValue,
                    format!("“{}” wants {wants}.", field.name),
                ));
            }
        }
        Ok(())
    }

    /// A password in a note is read by everybody who reads the note.
    pub(super) fn secrets_in(&mut self, set: &Set) {
        fn texts<'v>(value: &'v Value, all: &mut Vec<&'v str>) {
            match value {
                Value::String(text) => all.push(text),
                Value::Array(items) => items.iter().for_each(|item| texts(item, all)),
                Value::Object(fields) => fields.values().for_each(|value| texts(value, all)),
                _ => {}
            }
        }
        let found = set.0.iter().find_map(|(field, value)| {
            let mut all = Vec::new();
            texts(value, &mut all);
            all.into_iter()
                .find_map(looks_like_a_secret)
                .map(|what| (field.clone(), what))
        });
        if let Some((field, what)) = found {
            self.say(
                Code::LooksSecret,
                format!(
                    "{} reads like {what}. Everybody who sees this record reads it; keep it under \
                     Codes and passwords instead.",
                    field_words_large(&field)
                ),
            );
        }
    }
}

fn field_words_large(field: &str) -> String {
    let words = field_words(field);
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "A field".into(),
    }
}

/// Every text of a value: one line of 200 characters, or a note. An empty text
/// empties the field.
fn clean(field: &str, key: &str, value: &mut Value, depth: usize) -> Result<(), Stop> {
    let too_many = || {
        stop(
            Code::TooLong,
            format!("{} has more than {MOST} entries.", field_words_large(field)),
        )
    };
    if depth > DEEPEST {
        return Err(stop(
            Code::WrongValue,
            format!("{} does not fit.", field_words_large(field)),
        ));
    }
    match value {
        Value::String(text) => {
            let words = field_words(field);
            // The name itself must not be empty; that is said by whoever
            // needs one.
            if text.trim().is_empty() && key != "name" {
                *value = Value::Null;
                return Ok(());
            }
            *text = if LONG.contains(&key) {
                clean_note(&words, text)?
            } else {
                clean_name(&words, text)?
            };
        }
        Value::Array(items) => {
            if items.len() > MOST {
                return Err(too_many());
            }
            for item in items.iter_mut() {
                clean(field, key, item, depth + 1)?;
            }
            items.retain(|item| !item.is_null());
        }
        Value::Object(fields) => {
            if fields.len() > MOST {
                return Err(too_many());
            }
            for (key, value) in fields {
                clean(field, key, value, depth + 1)?;
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
    Ok(())
}

/// A field that names a record, as it is typed.
pub(super) fn said_in(set: &Set, field: &str) -> Option<Said> {
    set.text(field)
        .filter(|text| !text.trim().is_empty())
        .map(Said::from)
}
