//! Turns what a profile says into what is sent. There is no other place that
//! does: the change engine, the survey and the profile harness all call this,
//! so a line that was tested is the line that is sent.

use std::collections::BTreeSet;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;

use super::schema::{Change, RadioStack};
use super::{admits, names_in};
use crate::guard::sendable;
use crate::model::Radio;
use crate::parse;
use crate::policy::CommandClass;
use crate::profile::{Parser, Platform};

/// What is put into the commands of an operation, by the name it has there.
pub type Values = IndexMap<String, String>;

/// What the commands about one radio may hold: the fields of its row that were
/// read, as text. Its scan list is not among them. What a radio is set to is
/// for a change to say, and with the present list here a change that forgot it
/// would set the radio to what it has.
pub fn values(radio: &Radio) -> Values {
    let row = serde_json::to_value(radio).unwrap_or_default();
    row.as_object()
        .into_iter()
        .flatten()
        .filter(|(field, _)| *field != "scan_list")
        .filter_map(|(field, value)| Some((field.clone(), plain(value)?)))
        .collect()
}

/// A field as it stands in a sentence or a command.
pub(super) fn plain(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(yes) => Some(yes.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// The lines of an operation for one radio, in the order they are sent: the
/// commands of `allowed` and `effective_scan_list`, the one of a survey, and
/// the lines of `set_channel` (with `control_mhz`) and `set_scan` (with
/// `scan_list`).
///
/// A value goes in only when the whole of it matches the pattern the stack
/// declares for it, and a line comes out only when it is still what its use
/// needs with the values in it: a read, a survey, or a change that touches
/// nothing of the stack's `never` and no more. One line that is refused
/// refuses them all.
pub fn render(
    platform: &Platform,
    stack: &str,
    operation: &str,
    values: &Values,
) -> Result<Vec<String>, String> {
    let name = stack;
    let stack = of_platform(platform, name)?;
    let (templates, class) =
        commands(stack, operation).ok_or_else(|| no_such_operation(name, operation))?;
    templates
        .into_iter()
        .map(|template| {
            let line = put_in(name, stack, template.trim(), values)?;
            if let Some(pattern) = stack.forbidden(&line) {
                return Err(format!(
                    "`{line}` matches `{pattern}`, which nothing that is sent to a radio may"
                ));
            }
            sendable(platform, &line, class)
        })
        .collect()
}

pub(super) fn of_platform<'p>(
    platform: &'p Platform,
    name: &str,
) -> Result<&'p RadioStack, String> {
    platform.profile.radio.stacks.get(name).ok_or_else(|| {
        format!(
            "the device type `{}` has no radio stack `{name}`",
            platform.id()
        )
    })
}

pub(super) fn no_such_operation(stack: &str, operation: &str) -> String {
    format!("the radio stack `{stack}` has no operation `{operation}`")
}

/// What an operation sends, and what that must be.
fn commands<'s>(stack: &'s RadioStack, operation: &str) -> Option<(Vec<&'s str>, CommandClass)> {
    let change = |change: &'s Option<Change>| {
        let lines = change.as_ref()?.lines.iter().map(String::as_str).collect();
        Some((lines, CommandClass::Change))
    };
    match operation {
        "set_channel" => change(&stack.change.as_ref()?.set_channel),
        "set_scan" => change(&stack.change.as_ref()?.set_scan),
        "allowed" | "effective_scan_list" => {
            let steps = stack.steps(operation)?;
            let commands = steps.iter().map(|step| step.command.as_str()).collect();
            Some((commands, CommandClass::ReadOnly))
        }
        id => {
            let survey = stack.survey.iter().find(|survey| survey.id == id)?;
            Some((vec![survey.command.as_str()], CommandClass::Disruptive))
        }
    }
}

fn put_in(
    name: &str,
    stack: &RadioStack,
    template: &str,
    values: &Values,
) -> Result<String, String> {
    for value in names_in(template).into_iter().collect::<BTreeSet<_>>() {
        let pattern = stack
            .values
            .get(value)
            .ok_or_else(|| format!("`radio.stacks.{name}.values` has no pattern for `{value}`"))?;
        let given = values
            .get(value)
            .ok_or_else(|| format!("nothing says what `{{{value}}}` is in `{template}`"))?;
        if !admits(pattern, given) {
            return Err(format!(
                "the {value} is {given:?}, which does not match `{pattern}`, and nothing else is put into a command"
            ));
        }
    }
    filled_in(template, |value| values.get(value).cloned())
}

/// A template with its names filled in, all of them and each in one go: what
/// was put in is not looked at again, so a value that looks like a name stays
/// what it is.
pub(crate) fn filled_in(
    template: &str,
    value: impl Fn(&str) -> Option<String>,
) -> Result<String, String> {
    let mut text = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('{') {
        text.push_str(before);
        let name = after
            .split_once('}')
            .filter(|(name, _)| names_in(&format!("{{{name}}}")) == [*name]);
        match name {
            Some((name, after)) => {
                let value = value(name)
                    .ok_or_else(|| format!("nothing says what `{{{name}}}` is in `{template}`"))?;
                text.push_str(&value);
                rest = after;
            }
            // A brace that holds no name is the command's own.
            None => {
                text.push('{');
                rest = after;
            }
        }
    }
    text.push_str(rest);
    Ok(text)
}

impl RadioStack {
    /// What matches the one line of the configuration that is this radio's.
    /// The name goes in as what it is: a dot in it is a dot.
    pub fn line_of(&self, default_name: &str) -> Result<Regex, String> {
        let line = self
            .line
            .as_deref()
            .ok_or("the radio stack does not say which line of the configuration is a radio's")?;
        if default_name.trim().is_empty() {
            return Err("the radio's default name was not read, so its line in the configuration cannot be told".into());
        }
        // Not `filled_in`: to a pattern `{4}` is a count.
        let pattern = line.replace("{default_name}", &regex::escape(default_name));
        Regex::new(&pattern).map_err(|err| format!("`line` is no pattern: {err}"))
    }

    /// The properties of a radio's line and their values, in its order. One
    /// that stands there twice is given twice.
    pub fn properties(&self, line: &str) -> Result<Vec<(String, String)>, String> {
        let Some(Parser::Regex(pattern)) = &self.line_parser else {
            return Err("the radio stack does not say how its line is taken apart".into());
        };
        let pattern = Regex::new(pattern).map_err(|err| format!("`line_parser`: {err}"))?;
        let text = |row: &parse::Row, group: &str| row.get(group).and_then(plain);
        Ok(parse::parse_regex(&pattern, line)
            .iter()
            .filter_map(|row| {
                let key = text(row, "key").filter(|key| !key.is_empty())?;
                Some((key, text(row, "value").unwrap_or_default()))
            })
            .collect())
    }
}
