//! What a stack's tables say of a radio that was read: which end it is, the
//! channel its configured width stands for, its scan list taken apart.
//!
//! The device prints words; what the words mean is in the profile; and the
//! step between the two is here, once, so that the collector, the change
//! engine and the radio feature cannot come to different answers.

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;

use super::schema::{Layout, RadioStack};
use crate::model::RadioRole;
use crate::parse::{Row, field_name};
use crate::profile::{CollectStep, Platform};

/// Fields of a `radio` row that the stack fills, where it has what they are
/// filled from. A step that mapped one as well would be a second answer to one
/// question.
pub(super) fn filled_by_the_stack(stack: &RadioStack, field: &str) -> Option<&'static str> {
    match field {
        "role" if !stack.roles.is_empty() => Some("roles"),
        // Always: a rule that is not declared cannot be labelled unverified,
        // and a master taken for a single-peer one that serves many would be
        // moved away from the others.
        "single_peer" => Some("single_peer"),
        "radar_wait" if !stack.radar_wait_states.is_empty() => Some("radar_wait_states"),
        "scan_numbers" | "scan_opaque" if stack.scan_list.is_some() => Some("scan_list"),
        _ => None,
    }
}

/// Takes out of a parsed row what the stack fills. A `map` with such a field
/// does not load, but a step without a `map` passes on whatever the device
/// printed under that name, and no label covers that.
pub(crate) fn strip(platform: &Platform, step: &CollectStep, row: &mut Row) {
    if let Some(stack) = stack_of(platform, step.stack.as_deref()) {
        row.retain(|field, _| filled_by_the_stack(stack, field).is_none());
    }
}

fn stack_of<'p>(platform: &'p Platform, name: Option<&str>) -> Option<&'p RadioStack> {
    platform.profile.radio.stacks.get(name?)
}

/// Whether the cap on a radio's stations, as the listing printed it, is the
/// one that makes it a single-peer master. `None` when the listing did not
/// print it, or the stack knows no cap.
pub(crate) fn capped(platform: &Platform, step: &CollectStep, parsed: &Row) -> Option<bool> {
    let cap = stack_of(platform, step.lists_stack())?
        .single_peer
        .as_ref()?
        .cap
        .as_ref()?;
    let printed = parsed
        .get(&cap.property)
        .or_else(|| parsed.get(&field_name(&cap.property)))?;
    number(printed).map(|number| number == i64::from(cap.equals))
}

/// A radio that was just listed: which end it is, and whether it serves one
/// station only. Before any other step, whose `for` may ask.
pub(crate) fn listed(platform: &Platform, stack: &str, row: &mut Row, capped: Option<bool>) {
    let Some(stack) = stack_of(platform, Some(stack)) else {
        return;
    };
    set_role(stack, row);
    let (Some(rule), Some(RadioRole::Master)) = (&stack.single_peer, role(row)) else {
        return;
    };
    // While nobody has seen the rule hold, it cannot be told.
    if stack.operation_unverified("single_peer", RadioRole::Master) {
        return;
    }
    let by_mode = word(row, "mode").map(|mode| rule.modes.contains(&mode));
    let single = match (by_mode, capped) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        // "No" only where everything that could say "yes" was read.
        (Some(false), Some(false)) => Some(false),
        (Some(false), None) if rule.cap.is_none() => Some(false),
        _ => None,
    };
    if let Some(single) = single {
        row.insert("single_peer".into(), single.into());
    }
}

/// Every radio, once all steps have added what they read. Gives back what does
/// not agree, in words for a `partial` problem.
pub(crate) fn complete(
    platform: &Platform,
    rows: &mut [Row],
    stacks: &[Option<&str>],
) -> Vec<String> {
    let mut problems = Vec::new();
    // Once for each stack and not for each radio: how many there are is what
    // the device says.
    let plain: IndexMap<&str, Option<Regex>> = platform
        .profile
        .radio
        .stacks
        .iter()
        .filter_map(|(name, stack)| {
            let list = stack.scan_list.as_ref()?;
            Some((name.as_str(), list.number_pattern()))
        })
        .collect();
    for (row, name) in rows.iter_mut().zip(stacks) {
        let (Some(name), Some(stack)) = (*name, stack_of(platform, *name)) else {
            continue;
        };
        // A step after the listing may have read the mode.
        set_role(stack, row);
        if let Some(list) = &stack.scan_list
            && let Some(written) = word(row, "scan_list")
        {
            let list = list.read_with(plain.get(name).and_then(Option::as_ref), &written);
            let numbers: Vec<String> = list.numbers.iter().map(u32::to_string).collect();
            set(row, "scan_numbers", numbers.join(","));
            set(row, "scan_opaque", list.opaque.join(","));
        }
        if !stack.radar_wait_states.is_empty()
            && let Some(state) = word(row, "state")
        {
            row.insert(
                "radar_wait".into(),
                stack.radar_wait_states.contains(&state).into(),
            );
        }
        match role(row) {
            Some(RadioRole::Slave) => {
                // It has no channel of its own: its configured width is what
                // it will accept. The layout it is on is the master's, and is
                // known only from a live read somebody has checked.
                if platform.profile.radio_unverified(name, RadioRole::Slave) {
                    row.remove("width_mhz");
                    row.remove("offset_mhz");
                }
                row.insert("auto_channel".into(), false.into());
            }
            Some(RadioRole::Master) if !stack.layout.is_empty() => {
                if let Some(problem) = lay_out(name, stack, row) {
                    let radio = word(row, "interface").unwrap_or_default();
                    problems.push(format!("{radio:?}: {problem}"));
                }
            }
            _ => {}
        }
    }
    problems
}

/// A master's channel, from its configured width. A width or an offset a step
/// has mapped is what the device says the channel is now: it is compared with
/// the configured one and never takes its place.
///
/// Where the two disagree, or the width is a form nobody has described,
/// whether the radio is keeping to one channel is not known. So a mapped
/// `auto_channel: false` is taken out, and the radio is refused like any other
/// of which that was not read.
fn lay_out(name: &str, stack: &RadioStack, row: &mut Row) -> Option<String> {
    let live = (row.remove("width_mhz"), row.remove("offset_mhz"));
    let written = word(row, "configured_width")?;
    let chooses = row.get("auto_channel").and_then(flag) == Some(true);
    let Some(layout) = stack.layout.get(&written) else {
        if chooses {
            return None;
        }
        row.remove("auto_channel");
        return Some(format!(
            "its configured width {written:?} is not in `radio.stacks.{name}.layout`, so the channel it stands for is not known"
        ));
    };
    row.insert("width_mhz".into(), layout.width.into());
    row.insert("offset_mhz".into(), layout.offset.into());
    let says = disagrees(&live, layout)?;
    if !chooses {
        row.remove("auto_channel");
    }
    Some(format!(
        "it says that its channel now is {says}, and its configured width {written:?} stands for {} MHz with its centre {:+} MHz from the control frequency; the row has the configured one",
        layout.width, layout.offset
    ))
}

/// What the device says of its channel, where that is not the layout.
fn disagrees((width, offset): &(Option<Value>, Option<Value>), layout: &Layout) -> Option<String> {
    let differs = |live: &Option<Value>, configured: i64| {
        // A text that is no number was printed all the same, and it is not
        // the configured one. (A blank is not here: the collector maps none.)
        live.as_ref()
            .filter(|live| number(live) != Some(configured))
            .map(text)
    };
    let width = differs(width, i64::from(layout.width));
    let offset = differs(offset, i64::from(layout.offset));
    match (width, offset) {
        (None, None) => None,
        (Some(width), None) => Some(format!("{width:?} (width)")),
        (None, Some(offset)) => Some(format!("{offset:?} (offset)")),
        (Some(width), Some(offset)) => Some(format!("{width:?} (width) and {offset:?} (offset)")),
    }
}

/// The role by the stack's table, once the mode is read. A radio whose mode
/// was not read keeps no role, and the model refuses it.
fn set_role(stack: &RadioStack, row: &mut Row) {
    if !stack.roles.is_empty()
        && let Some(mode) = word(row, "mode")
    {
        row.insert("role".into(), stack.roles.of(&mode).as_str().into());
    }
}

fn role(row: &Row) -> Option<RadioRole> {
    serde_json::from_value(Value::String(word(row, "role")?.to_ascii_lowercase())).ok()
}

/// A mapped field as the one word it is, or `None` when it is blank.
fn word(row: &Row, field: &str) -> Option<String> {
    Some(text(row.get(field)?)).filter(|text| !text.is_empty())
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        other => other.to_string(),
    }
}

fn number(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            let number = number.as_f64()?;
            (number.fract() == 0.0).then_some(number as i64)
        }),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// The same words for "yes" and "no" as the model reads.
fn flag(value: &Value) -> Option<bool> {
    crate::model::lenient::opt_bool(value).ok().flatten()
}

/// Leaves the field out when there is nothing to say.
fn set(row: &mut Row, field: &str, text: String) {
    if text.is_empty() {
        row.remove(field);
    } else {
        row.insert(field.into(), text.into());
    }
}
