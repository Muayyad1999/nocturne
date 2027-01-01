//! What a device answered to an operation, as rows; and what of a radio keeps
//! anything from being planned for it.
//!
//! An answer is read whole or not at all. A list of channels in which one line
//! was not understood looks exactly like a list without that channel, and it is
//! from this list that a tower is moved to another one.

use serde_json::Value;

use super::operation::{self, AllowedRow, Heard, ScanEntry, Shape};
use super::render::{filled_in, no_such_operation, of_platform, plain};
use super::schema::{OperationStep, RadioStack};
use crate::collect;
use crate::expr::Expressions;
use crate::model::{Radio, RadioRole};
use crate::parse::{Row, is_log_echo};
use crate::profile::{Platform, Profile};

/// The rows of an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rows {
    Allowed(Vec<AllowedRow>),
    ScanList(Vec<ScanEntry>),
    Heard(Vec<Heard>),
}

/// An operation that was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationRows {
    pub rows: Rows,
    /// The operation has not been checked on a radio of this role: what reads
    /// it was written against invented text, and may have understood a part or
    /// too much. No plan may rest on it.
    pub unverified: bool,
}

/// What an operation says of a radio of this role: `texts` are the device's
/// answers to the commands [`render`](super::render()) gives for it, in their
/// order.
///
/// An error for an answer that is a refusal, that has a line nothing was made
/// of, or that gives no row. Only a survey may find nothing.
pub fn read_operation(
    platform: &Platform,
    stack: &str,
    operation: &str,
    role: RadioRole,
    texts: &[&str],
) -> Result<OperationRows, String> {
    read_rows(platform, stack, operation, texts)
        .map(|rows| OperationRows {
            rows,
            unverified: platform
                .profile
                .radio
                .stacks
                .get(stack)
                .is_none_or(|stack| stack.operation_unverified(operation, role)),
        })
        .map_err(|error| collect::without_secrets(platform, texts, &error))
}

fn read_rows(
    platform: &Platform,
    stack: &str,
    operation: &str,
    texts: &[&str],
) -> Result<Rows, String> {
    let name = stack;
    let stack = of_platform(platform, name)?;
    let read = |steps: &[OperationStep], row: Shape| read_steps(platform, steps, texts, &row);
    let survey = stack.survey.iter().find(|survey| survey.id == operation);
    let rows = match (operation, stack.steps(operation), survey) {
        ("allowed", Some(steps), _) => {
            Rows::Allowed(typed(read(steps, operation::allowed())?, allowed)?)
        }
        (_, Some(steps), _) => {
            Rows::ScanList(typed(read(steps, operation::scan_entry())?, scan_entry)?)
        }
        (_, None, Some(survey)) => {
            let step = OperationStep {
                command: survey.command.clone(),
                parser: survey.parser.clone(),
                map: survey.map.clone(),
                merge_on: None,
            };
            Rows::Heard(typed(read(&[step], operation::heard())?, heard)?)
        }
        _ => return Err(no_such_operation(name, operation)),
    };
    let rows = match rows {
        Rows::Allowed(rows) => Rows::Allowed(each_once(rows, |row| row.control_mhz)?),
        Rows::ScanList(rows) => Rows::ScanList(each_once(rows, |row| row.control_mhz)?),
        // One transmitter may be heard twice, on two networks or channels.
        heard => heard,
    };
    let empty = match &rows {
        Rows::Allowed(rows) => rows.is_empty(),
        Rows::ScanList(rows) => rows.is_empty(),
        Rows::Heard(_) => false,
    };
    if empty {
        return Err("the list could not be read: the device's answer has no channel in it".into());
    }
    Ok(rows)
}

fn read_steps(
    platform: &Platform,
    steps: &[OperationStep],
    texts: &[&str],
    row: &Shape,
) -> Result<Vec<Row>, String> {
    if steps.len() != texts.len() {
        return Err(format!(
            "the operation has {} commands, and {} answers were given",
            steps.len(),
            texts.len()
        ));
    }
    let mut rows = Vec::new();
    for (step, text) in steps.iter().zip(texts) {
        if let Some(error) = platform.find_error(text, false) {
            return Err(format!("the device answered {error:?}"));
        }
        let text: String = text
            .split_inclusive('\n')
            .filter(|line| !is_log_echo(line.trim()))
            .collect();
        let new = collect::whole_answer(platform, step, &text)
            .map_err(|error| format!("the answer could not be read whole: {error}"))?;
        match &step.merge_on {
            None => rows.extend(new),
            Some(key) if new.iter().any(|row| !row.contains_key(key)) => {
                return Err(format!(
                    "a row of the answer to `{}` has no `{key}`",
                    step.command
                ));
            }
            Some(key) => collect::merge_rows(&mut rows, new, key, &row.fields),
        }
    }
    Ok(rows)
}

fn typed<T>(rows: Vec<Row>, one: impl Fn(&Row) -> Result<T, String>) -> Result<Vec<T>, String> {
    rows.iter().map(one).collect()
}

/// A channel that is listed twice, and not alike, is not known: whoever looked
/// it up would get one of the two.
fn each_once<T: PartialEq>(rows: Vec<T>, channel: impl Fn(&T) -> u32) -> Result<Vec<T>, String> {
    let mut once: Vec<T> = Vec::with_capacity(rows.len());
    for row in rows {
        match once.iter().find(|known| channel(known) == channel(&row)) {
            None => once.push(row),
            Some(known) if *known == row => {}
            Some(_) => {
                return Err(format!(
                    "the device lists {} MHz twice, and not alike",
                    channel(&row)
                ));
            }
        }
    }
    Ok(once)
}

fn allowed(row: &Row) -> Result<AllowedRow, String> {
    Ok(AllowedRow {
        control_mhz: frequency(row)?,
        widths: items(row, "widths")
            .into_iter()
            .map(|width| number("widths", width))
            .collect::<Result<_, _>>()?,
        radar: match row.get("radar") {
            None | Some(Value::Null) => None,
            Some(Value::Bool(radar)) => Some(*radar),
            Some(other) => {
                return Err(format!(
                    "`radar` is {other}, which is neither true nor false"
                ));
            }
        },
        max_power_dbm: optional(row, "max_power_dbm")?,
        restrictions: items(row, "restrictions")
            .into_iter()
            .filter_map(plain)
            .map(|word| word.trim().to_string())
            .collect(),
    })
}

fn scan_entry(row: &Row) -> Result<ScanEntry, String> {
    let control_mhz = frequency(row)?;
    Ok(ScanEntry { control_mhz })
}

fn heard(row: &Row) -> Result<Heard, String> {
    Ok(Heard {
        address: words(row, "address").ok_or("a transmitter without its address")?,
        ssid: words(row, "ssid"),
        name: words(row, "name"),
        control_mhz: frequency(row)?,
        width_mhz: optional(row, "width_mhz")?,
        offset_mhz: optional(row, "offset_mhz")?,
        signal_dbm: optional(row, "signal_dbm")?,
        noise_floor_dbm: optional(row, "noise_floor_dbm")?,
    })
}

fn words(row: &Row, field: &str) -> Option<String> {
    row.get(field)
        .and_then(plain)
        .filter(|text| !text.trim().is_empty())
}

/// A list, or the one thing where the device gives one.
fn items<'r>(row: &'r Row, field: &str) -> Vec<&'r Value> {
    match row.get(field) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.iter().collect(),
        Some(one) => vec![one],
    }
}

fn frequency(row: &Row) -> Result<u32, String> {
    optional(row, "control_mhz")?
        .filter(|mhz| *mhz > 0)
        .ok_or_else(|| "a channel without its frequency".to_string())
}

/// What is there and is no number is not taken for something left out.
fn optional<T: TryFrom<i64>>(row: &Row, field: &str) -> Result<Option<T>, String> {
    match row.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => number(field, value).map(Some),
    }
}

fn number<T: TryFrom<i64>>(field: &str, value: &Value) -> Result<T, String> {
    let given = match value {
        Value::String(text) => text.trim().parse().ok(),
        // `5180.0`, as an expression may make it.
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|given| given.fract() == 0.0 && given.abs() < 1e9)
                .map(|given| given as i64)
        }),
        _ => None,
    };
    given
        .and_then(|given| T::try_from(given).ok())
        .ok_or_else(|| format!("`{field}` is {value}, which is no number it can be"))
}

/// Why nothing is planned for this radio, a sentence for each reason: every
/// field the stack requires and the read did not give, and every rule of its
/// `refuse` list that holds. Empty when nothing stands in the way.
///
/// A rule over a field that was not read is not asked; it would take the
/// absence for a "no", and the missing field is a reason by itself. A device
/// that prints `none` says "no" by it.
pub fn refused(profile: &Profile, stack: &str, radio: &Radio) -> Vec<String> {
    let Some(spec) = profile.radio.stacks.get(stack) else {
        return vec![format!(
            "the device type `{}` has no radio stack `{stack}`",
            profile.id
        )];
    };
    let mut reasons = spec.not_read(radio);
    let row = serde_json::to_value(radio).unwrap_or_default();
    let asked = Value::Object(
        row.as_object()
            .into_iter()
            .flatten()
            .map(|(field, value)| (field.clone(), with_none_as_no(value)))
            .collect(),
    );
    let expressions = Expressions::new();
    for rule in &spec.refuse {
        let unread = expressions
            .names(&rule.when)
            .iter()
            .any(|field| row.get(field).is_none_or(Value::is_null));
        if unread {
            continue;
        }
        let reason = match expressions.truthy(&rule.when, &asked) {
            Ok(false) => continue,
            Ok(true) => filled_in(&rule.why, |field| row.get(field).and_then(plain))
                .unwrap_or_else(|_| rule.why.clone()),
            Err(error) => format!("whether `{}` holds could not be told: {error}", rule.when),
        };
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    reasons
}

fn with_none_as_no(value: &Value) -> Value {
    match value {
        Value::String(text) if text.trim().eq_ignore_ascii_case("none") => "".into(),
        other => other.clone(),
    }
}

impl RadioStack {
    /// The commands of a read that an operation makes.
    pub(super) fn steps(&self, operation: &str) -> Option<&[OperationStep]> {
        match operation {
            "allowed" => self.allowed.as_ref().map(|read| &read.steps[..]),
            "effective_scan_list" => self
                .effective_scan_list
                .as_ref()
                .map(|read| &read.steps[..]),
            _ => None,
        }
    }
}
