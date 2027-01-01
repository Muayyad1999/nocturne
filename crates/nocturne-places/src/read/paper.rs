//! The text itself, and what a person said about it.

use std::collections::BTreeMap;

use nocturne_app::{AppError, AppResult};
use nocturne_cabling::ident::RefKind;
use nocturne_cabling::read::{Choices, Corrected, Decoded, decode};
use serde::Deserialize;
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::ops::{one_named, refused};
use crate::picture::View;

/// More than a list of ten thousand rows comes to. What is longer is no list.
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// A text as it came, with everything that was said about it since.
///
/// It may have passwords in it: it stays in memory, is printed nowhere and is
/// wiped when it goes.
#[derive(Clone)]
pub struct Paper {
    /// What the file was called.
    pub name: Option<String>,
    pub text: Zeroizing<String>,
    /// How the bytes of a file were understood, and whether that is a guess.
    pub encoding: Option<(&'static str, bool)>,
    /// The bytes, as long as another encoding may be asked for.
    bytes: Option<Zeroizing<Vec<u8>>>,
    pub choices: Choices,
}

impl Paper {
    /// How long it is, with what it was decoded from.
    pub fn bytes(&self) -> usize {
        self.text.len() + self.bytes.as_ref().map_or(0, |bytes| bytes.len())
    }
}

impl std::fmt::Debug for Paper {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Paper")
            .field("bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}

/// What is sent with `places.read`, but for what is about the answer only.
#[derive(Default)]
pub struct Said {
    pub id: Option<String>,
    text: Option<Zeroizing<String>>,
    file: Option<File>,
    encoding: Option<String>,
    /// Everything the engine is told, as it was sent: only what is there is
    /// changed.
    choices: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    name: Option<String>,
    base64: String,
}

impl Said {
    /// Of the parameters what is ours; the rest is for the engine, which
    /// refuses what it does not know.
    pub fn of(mut params: Map<String, Value>) -> AppResult<Said> {
        let mut take = |name: &str| params.remove(name).filter(|value| !value.is_null());
        // Never with the value: it may be the list.
        let wrong = |name: &str| AppError::invalid(format!("`{name}` is not what it has to be"));
        let text = |name: &str, value: Option<Value>| match value {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(wrong(name)),
        };
        let id = text("id", take("id"))?;
        let list = text("text", take("text"))?.map(Zeroizing::new);
        let encoding = text("encoding", take("encoding"))?;
        let file = take("file")
            .map(|file| serde_json::from_value(file).map_err(|_| wrong("file")))
            .transpose()?;
        Ok(Said {
            id,
            text: list,
            file,
            encoding,
            choices: params,
        })
    }

    /// Whether it brings a list, or only says something about one.
    pub fn has_list(&self) -> bool {
        self.text.is_some() || self.file.is_some()
    }

    /// The place of the list may be said by its name, as anywhere else.
    pub fn find_the_place(&mut self, view: &View<'_>) -> AppResult<()> {
        if let Some(Value::String(said)) = self.choices.get_mut("in") {
            *said = one_named(view, said, &[RefKind::Place])
                .map_err(|problem| refused(&problem))?
                .to_string();
        }
        Ok(())
    }

    /// The paper it makes: a new one, or `before` with something else said.
    pub fn paper(self, before: Option<&Paper>) -> AppResult<Paper> {
        let too_long = || {
            AppError::invalid(format!(
                "This is longer than a list may be ({} MB). Cut it in two.",
                MAX_BYTES / 1024 / 1024
            ))
        };
        let mut paper = match (self.text, self.file, before) {
            (Some(_), Some(_), _) => {
                return Err(AppError::invalid("send either `text` or a `file`"));
            }
            (Some(text), None, _) => {
                if text.len() > MAX_BYTES {
                    return Err(too_long());
                }
                Paper {
                    name: None,
                    text,
                    encoding: None,
                    bytes: None,
                    choices: Choices::default(),
                }
            }
            (None, Some(file), _) => {
                if file.base64.len() / 4 * 3 > MAX_BYTES + 3 {
                    return Err(too_long());
                }
                use base64::Engine as _;
                let text = Zeroizing::new(file.base64);
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(text.as_bytes())
                    .map_err(|_| AppError::invalid("`file.base64` is not base64"))?;
                let mut paper = Paper {
                    name: file
                        .name
                        .map(|name| short(&name))
                        .filter(|name| !name.is_empty()),
                    text: Zeroizing::default(),
                    encoding: None,
                    bytes: Some(Zeroizing::new(bytes)),
                    choices: Choices::default(),
                };
                paper.decode(None)?;
                paper
            }
            (None, None, Some(before)) => before.clone(),
            (None, None, None) => {
                return Err(AppError::invalid(
                    "send a `text`, a `file` or the `id` of one",
                ));
            }
        };
        if let Some(encoding) = &self.encoding {
            paper.decode(Some(encoding))?;
        }
        paper.choices = said(&paper.choices, self.choices)?;
        Ok(paper)
    }
}

impl Paper {
    fn decode(&mut self, wanted: Option<&str>) -> AppResult<()> {
        let Some(bytes) = &self.bytes else {
            return Err(AppError::invalid(
                "An `encoding` is for a file; a text has none",
            ));
        };
        let Decoded {
            text,
            encoding,
            doubtful,
        } = decode(bytes, wanted).map_err(AppError::invalid)?;
        self.text = Zeroizing::new(text);
        self.encoding = Some((encoding, doubtful));
        Ok(())
    }
}

/// The last part of a path, if a program sends one, without what a file name
/// has to hide.
fn short(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    name.chars()
        .filter(|ch| !ch.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// What was said before, and what is said now: an object is changed key by
/// key, anything else is put in the place of what was there, and `null` takes
/// back. So the page sends what a person changed and nothing else.
fn said(before: &Choices, now: Map<String, Value>) -> AppResult<Choices> {
    if now.is_empty() {
        return Ok(before.clone());
    }
    let Value::Object(mut all) = serde_json::to_value(before)? else {
        return Ok(before.clone());
    };
    for (key, value) in now {
        match (all.get_mut(&key), value) {
            (_, Value::Null) => {
                all.remove(&key);
            }
            (Some(Value::Object(there)), Value::Object(more)) if key != "take" => {
                for (key, value) in more {
                    if value.is_null() {
                        there.remove(&key);
                    } else {
                        there.insert(key, value);
                    }
                }
            }
            // A cell at a time, and without a text as it was.
            (Some(Value::Array(there)), Value::Array(more)) if key == "cells" => {
                for cell in more {
                    there.retain(|other| {
                        (&other["n"], &other["column"]) != (&cell["n"], &cell["column"])
                    });
                    if !cell["text"].is_null() {
                        there.push(cell);
                    }
                }
            }
            (_, value) => {
                all.insert(key, value);
            }
        }
    }
    // These two hold words of the list, which an error repeats to nobody.
    let is_clear = |key: &str, holds: fn(&Value) -> bool| match all.get(key) {
        Some(value) if !holds(value) => Err(AppError::invalid(format!(
            "`{key}` is not what it has to be"
        ))),
        _ => Ok(()),
    };
    is_clear("cells", |cells| {
        Vec::<Corrected>::deserialize(cells).is_ok()
    })?;
    is_clear("answers", |all| {
        BTreeMap::<String, String>::deserialize(all).is_ok()
    })?;
    Choices::deserialize(Value::Object(all)).map_err(|err| {
        AppError::invalid(format!("what was said about the list is not clear: {err}"))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn only_what_is_said_changes_and_null_takes_it_back() {
        let first = said(
            &Choices::default(),
            map(json!({
                "as": "things",
                "columns": {"0": "name", "1": "notes"},
                "answers": {"kind": "kind:camera"},
                "cells": [{"n": 2, "column": 0, "text": "A"}, {"n": 3, "column": 0, "text": "B"}],
                "leave": [4, 5],
                "take": {"columns": [1]},
            })),
        )
        .unwrap();
        let then = said(
            &first,
            map(json!({
                "columns": {"1": null, "2": "serial"},
                "cells": [{"n": 2, "column": 0, "text": null}, {"n": 3, "column": 0, "text": "C"}],
                "leave": [6],
                "take": {"rows": [2]},
                "as": null,
            })),
        )
        .unwrap();
        let then = serde_json::to_value(then).unwrap();
        assert!(then.get("as").is_none());
        assert_eq!(then["columns"], json!({"0": "name", "2": "serial"}));
        assert_eq!(then["answers"], json!({"kind": "kind:camera"}));
        assert_eq!(then["cells"], json!([{"n": 3, "column": 0, "text": "C"}]));
        assert_eq!(then["leave"], json!([6]));
        assert_eq!(
            then["take"],
            json!({"all": false, "columns": [], "rows": [2]}),
            "what is taken is said as a whole"
        );
    }

    #[test]
    fn a_word_that_is_none_is_refused_without_repeating_a_secret() {
        let err = said(
            &Choices::default(),
            map(json!({"columns": {"1": "hunter2"}})),
        )
        .unwrap_err();
        assert!(!err.message.contains("hunter2"), "{err}");
        let err = said(&Choices::default(), map(json!({"colunms": {}}))).unwrap_err();
        assert!(err.message.contains("colunms"), "{err}");
    }

    #[test]
    fn a_paper_is_printed_without_its_text() {
        let said = Said::of(map(json!({"text": "CAM-1;hunter2"}))).unwrap();
        let paper = said.paper(None).unwrap();
        assert!(!format!("{paper:?}").contains("hunter2"));
    }
}
