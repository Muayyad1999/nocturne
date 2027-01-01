//! Reasons in plain words.
//!
//! A reason has two halves: what was seen, in the words the packs have for the
//! field, and what follows from it when that is not the same: "its video
//! server asks with the words “Login to Gate 3”: Dahua's firmware often does
//! the same". What a device wrote stands in quotation marks and is cut, so
//! that it can neither pass for our own words nor push them off the screen.

use serde_json::Value;

use crate::claims::{Claim, How};
use crate::finder::SEARCH;
use crate::identity::{Family, Question, Reason, Strength};
use crate::kind::Kind;
use crate::observation::{FIELD_MAX, Observation, State, text_of};
use crate::packs::Packs;
use crate::spelling::{quote, tidy};

/// How much of what a device wrote stands in a sentence.
const QUOTED: usize = 80;

/// Why a claim speaks for its answers. `outweighed`: something newer says
/// otherwise.
pub(crate) fn reason(packs: &Packs, claim: &Claim<'_>, outweighed: bool) -> Reason {
    let mut says = fact(packs, claim.seen, &claim.shown);
    if let Some(meaning) = meaning(packs, claim) {
        says.push_str(": ");
        says.push_str(&meaning);
    }
    if claim.unchecked {
        says.push_str("; not checked: it does not say that this one is connected");
    }
    if outweighed {
        says.push_str("; something seen since then says otherwise");
    }
    Reason {
        family: claim.family,
        strength: Some(claim.strength),
        rule: claim.rule().map(|rule| rule.id.clone()),
        field: claim.seen.field.clone(),
        value: value(claim),
        at: claim.seen.at,
        via: claim.seen.via.clone(),
        says,
    }
}

/// What was seen, without anything that follows from it.
pub(crate) fn seen(packs: &Packs, seen: &Observation) -> String {
    let shown: Vec<String> = seen.texts().iter().map(|text| text.to_string()).collect();
    fact(packs, seen, &shown)
}

/// An answer that says nothing.
pub(crate) fn idle(packs: &Packs, seen: &Observation) -> Reason {
    let shown: Vec<String> = seen
        .texts()
        .iter()
        .map(|text| quote(text, QUOTED))
        .collect();
    without_claim(
        packs,
        seen,
        format!("{}: that says nothing", fact(packs, seen, &shown)),
    )
}

/// A field that has no value, and why.
pub(crate) fn silence(packs: &Packs, seen: &Observation) -> Reason {
    let what = match seen.state {
        State::Value => "it answered",
        State::Empty => "asked, and it has none",
        State::Refused if seen.login.is_some() => "it refused this login",
        State::Refused => "it said no",
        State::NeedsLogin => "it wants a login, and none was offered",
        State::Closed => "nobody listens there",
        State::Timeout => "no answer in time",
        State::NotAsked => "not asked",
        State::Broken => "it answered something that makes no sense",
        State::NotSupported => "this one has no such thing",
    };
    let mut says = format!("{}: {what}", called(packs, seen));
    if let Some(note) = &seen.note {
        says.push_str(&format!(" ({})", quote(note, QUOTED * 2)));
    }
    without_claim(packs, seen, says)
}

fn without_claim(packs: &Packs, seen: &Observation, says: String) -> Reason {
    Reason {
        family: packs
            .parts()
            .from
            .get(seen.source())
            .map_or(Family::Name, |source| source.family),
        strength: None,
        rule: None,
        field: seen.field.clone(),
        value: kept(&seen.value),
        at: seen.at,
        via: seen.via.clone(),
        says,
    }
}

/// A value nothing follows from. The observation holds it whole; here it stands
/// under every question, so a page of nonsense would stand there six times, and
/// with letters that turn a line round.
fn kept(value: &Value) -> Value {
    const ENTRIES: usize = 16;
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => Value::from(tidy(text)),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| text_of(item, FIELD_MAX))
            .take(ENTRIES)
            .map(|text| tidy(&text))
            .collect(),
        Value::Object(_) => Value::from(tidy(&value.to_string())),
    }
}

/// What a person calls the source of a field: "its page", "ONVIF".
pub(crate) fn called<'a>(packs: &'a Packs, seen: &'a Observation) -> &'a str {
    packs
        .parts()
        .from
        .get(seen.source())
        .map_or(seen.source(), |source| &source.called)
}

/// The value of a reason: what was seen, or the parts of it that count.
fn value(claim: &Claim<'_>) -> Value {
    match (&claim.seen.value, claim.shown.as_slice()) {
        // As it came, when it is a plain value: `401` stays a number.
        (Value::Number(_) | Value::Bool(_), _) => claim.seen.value.clone(),
        (_, [one]) => Value::from(one.as_str()),
        (_, several) => Value::from(several.to_vec()),
    }
}

/// What was seen, as a sentence about the thing.
fn fact(packs: &Packs, seen: &Observation, shown: &[String]) -> String {
    let marked: Vec<String> = shown
        .iter()
        .map(|text| match packs.finder(text) {
            // Our own word for a search, and not the one it has in the packs.
            Some(finder) if seen.field == SEARCH => finder.name.clone(),
            _ => mark(text),
        })
        .collect();
    let said = list(&marked, "and");
    let via = quote(&seen.via, QUOTED);
    if let Some(words) = packs.parts().words.get(&seen.field) {
        // Not one after the other: a device could have written `{via}`.
        let mut text = String::new();
        let mut rest = words.as_str();
        while let Some(at) = rest.find('{') {
            text.push_str(&rest[..at]);
            rest = &rest[at..];
            let (put, long) = if rest.starts_with("{v}") {
                (said.as_str(), 3)
            } else if rest.starts_with("{via}") {
                (via.as_str(), 5)
            } else {
                ("{", 1)
            };
            text.push_str(put);
            rest = &rest[long..];
        }
        text.push_str(rest);
        if seen.value == Value::Bool(false) {
            text.push_str(" (no)");
        }
        return text;
    }
    // The fields of a maker's question are named after it.
    let question = seen
        .field
        .strip_prefix("ask.")
        .and_then(|rest| rest.split('.').next())
        .and_then(|id| packs.question(id));
    match question {
        Some(question) => format!(
            "asked for an address that only {}'s firmware has, it answers {said}",
            packs.name_of(Question::Builder, &question.maker)
        ),
        None => format!("{} is {said}", seen.field),
    }
}

/// Numbers stand as they are, everything else in quotation marks.
fn mark(text: &str) -> String {
    let is_number = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if is_number {
        quote(text, QUOTED)
    } else {
        // Our own quotation marks inside it would end the quotation early, and
        // what stands behind them would read as ours.
        format!("“{}”", quote(text, QUOTED).replace(['“', '”'], "\""))
    }
}

/// What follows from it, where the fact alone does not say so.
fn meaning(packs: &Packs, claim: &Claim<'_>) -> Option<String> {
    let kinds = || -> Vec<Kind> {
        claim
            .answers
            .iter()
            .filter_map(|answer| Kind::from_id(answer))
            .collect()
    };
    let many = |kinds: &[Kind]| {
        let names: Vec<&str> = kinds.iter().map(|kind| kind.plural()).collect();
        list(&names, "and")
    };
    let makers = || {
        let names: Vec<&str> = claim
            .answers
            .iter()
            .map(|answer| packs.name_of(claim.question, answer))
            .collect();
        list(&names, "or")
    };
    Some(match (&claim.how, claim.question) {
        (How::Says | How::NamesMaker | How::Belongs, _) => return None,
        (How::Mostly(maker), _) => {
            format!("{} makes above all {}", maker.name, many(&maker.mostly))
        }
        (How::OwnBrand, _) => format!("{} sells only what it builds itself", makers()),
        (How::ModelNames(Some(maker)), Question::Kind) => {
            format!("{} names {} so", maker.name, many(&kinds()))
        }
        (How::ModelNames(Some(maker)), _) => format!("only {} names its models so", maker.name),
        (How::ModelNames(None), _) => format!("{} are named so", many(&kinds())),
        (How::Rule(_), Question::Kind) => match claim.strength {
            Strength::A | Strength::B => {
                let names: Vec<String> = kinds().iter().map(|kind| kind.a()).collect();
                format!("that is {}", list(&names, "or"))
            }
            Strength::C | Strength::D => format!("a trace that only {} leave", many(&kinds())),
            Strength::E => format!("many {} show the same", many(&kinds())),
        },
        (How::Rule(_), Question::Builder) => match claim.strength {
            Strength::A | Strength::B => format!("that is the firmware of {}", makers()),
            Strength::C | Strength::D => {
                format!("a trace that only the firmware of {} leaves", makers())
            }
            Strength::E => format!("the firmware of {} often shows the same", makers()),
        },
        (How::Rule(_), Question::Brand) => match claim.strength {
            Strength::A | Strength::B => return None,
            Strength::C | Strength::D => format!("a trace that only things of {} leave", makers()),
            Strength::E => format!("things of {} often show the same", makers()),
        },
        (How::Rule(_), _) => return None,
    })
}

/// "a, b and c".
pub(crate) fn list(words: &[impl AsRef<str>], last: &str) -> String {
    let mut text = String::new();
    for (at, word) in words.iter().enumerate() {
        if at > 0 {
            if at + 1 == words.len() {
                text.push(' ');
                text.push_str(last);
                text.push(' ');
            } else {
                text.push_str(", ");
            }
        }
        text.push_str(word.as_ref());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_as_a_person_says_it() {
        assert_eq!(list(&["a"], "or"), "a");
        assert_eq!(list(&["a", "b"], "or"), "a or b");
        assert_eq!(list(&["a", "b", "c"], "and"), "a, b and c");
        assert_eq!(list(&[""; 0], "and"), "");
    }
}
