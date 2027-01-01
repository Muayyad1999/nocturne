//! A name for a camera that came without one:
//! `{building} {looks_at} {number:2}` makes `Building B Gate 03`.
//!
//! Only where every part that is asked for is known. Half a name ("Building B
//! 03" for want of what it looks at) would be a name nobody chose.

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::{App, AppBuilder, settings};
use serde_json::{Value, json};

pub const SECTION: &str = "cameras";
const KEY: &str = "name_pattern";
const PARTS: [&str; 3] = ["building", "looks_at", "number"];

#[derive(Debug, Default)]
pub struct Parts {
    pub building: Option<String>,
    pub looks_at: Option<String>,
    pub number: Option<u32>,
}

enum Piece<'a> {
    Text(&'a str),
    Part { name: &'a str, digits: usize },
}

fn pieces(pattern: &str) -> Result<Vec<Piece<'_>>, String> {
    let mut pieces = Vec::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        if open > 0 {
            pieces.push(Piece::Text(&rest[..open]));
        }
        let Some(close) = rest[open..].find('}') else {
            return Err("a bracket is never closed".into());
        };
        let inner = &rest[open + 1..open + close];
        let (name, digits) = match inner.split_once(':') {
            Some((name, digits)) => (
                name,
                digits
                    .parse()
                    .ok()
                    .filter(|digits| (1..=6).contains(digits))
                    .ok_or_else(|| format!("`{digits}` is not a number of digits (1 to 6)"))?,
            ),
            None => (inner, 1),
        };
        if !PARTS.contains(&name) {
            return Err(format!(
                "`{{{name}}}` is not known here. There are {{building}}, {{looks_at}} and {{number}}"
            ));
        }
        pieces.push(Piece::Part { name, digits });
        rest = &rest[open + close + 1..];
    }
    if !rest.is_empty() {
        pieces.push(Piece::Text(rest));
    }
    Ok(pieces)
}

pub fn fill(pattern: &str, parts: &Parts) -> Option<String> {
    let mut name = String::new();
    let mut any = false;
    for piece in pieces(pattern).ok()? {
        match piece {
            Piece::Text(text) => name.push_str(text),
            Piece::Part { name: part, digits } => {
                any = true;
                match part {
                    "building" => name.push_str(parts.building.as_ref()?),
                    "looks_at" => name.push_str(parts.looks_at.as_ref()?),
                    _ => name.push_str(&format!("{:0digits$}", parts.number?)),
                }
            }
        }
    }
    any.then(|| name.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn of(app: &App) -> AppResult<String> {
    Ok(settings::get_value(app, SECTION)?[KEY]
        .as_str()
        .unwrap_or_default()
        .to_string())
}

fn check(patch: &Value) -> AppResult<()> {
    let Some(pattern) = patch.get(KEY) else {
        return Ok(());
    };
    let pattern = pattern
        .as_str()
        .ok_or_else(|| AppError::invalid("the pattern for names is a text"))?;
    if pattern.chars().count() > 200 {
        return Err(AppError::invalid(
            "the pattern for names is longer than 200 characters",
        ));
    }
    pieces(pattern)
        .map(|_| ())
        .map_err(|why| AppError::invalid(format!("the pattern for names: {why}")))
}

pub fn init(builder: &mut AppBuilder) {
    settings::declare(
        builder,
        SECTION,
        &json!({KEY: "{building} {looks_at} {number:2}"}),
    );
    settings::check_writes(builder, SECTION, check);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_made_only_when_all_of_it_is_known() {
        let parts = Parts {
            building: Some("Building B".into()),
            looks_at: Some("Gate".into()),
            number: Some(3),
        };
        let pattern = "{building} {looks_at} {number:2}";
        assert_eq!(fill(pattern, &parts).as_deref(), Some("Building B Gate 03"));
        assert_eq!(
            fill(
                pattern,
                &Parts {
                    looks_at: None,
                    ..parts
                }
            ),
            None
        );
        assert_eq!(fill("Camera", &Parts::default()), None, "one name for all");
        for wrong in ["{floor}", "{number:9}", "{building"] {
            assert!(check(&json!({KEY: wrong})).is_err(), "{wrong}");
        }
    }
}
