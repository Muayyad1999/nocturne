//! Whether the rules do what their examples say.
//!
//! A rule somebody writes for one device can be taken in by a hundred others,
//! and nobody notices for months. So a pack brings the values it was made for
//! and values that only look like them, and it is taken into use only when all
//! come out as written, together with every whole device known before.

use std::collections::HashMap;

use serde_yaml_ng::Value;

use super::sheet::{Node, Sheet};
use super::{Case, Expect, Packs, Refused, clean};
use crate::claims::{Claim, of_rule};
use crate::identity::{Identity, Question, Strength, Word};
use crate::observation::Observation;
use crate::rule::Rule;
use crate::say::list;

/// Tries everything in a whole set of packs. `has_licence` tells whether the
/// text of the licence of a source lies beside them.
pub(super) fn all(
    packs: &Packs,
    sheets: &[Sheet],
    name: &str,
    has_licence: impl Fn(&str) -> bool,
) -> Result<(), Refused> {
    let mut cases = packs.parts.cases.iter();
    let trees = super::trees(name, sheets)?;
    for (sheet, tree) in sheets.iter().zip(&trees) {
        let top = Node::top(sheet, tree);
        if let Some(sources) = top.get("sources") {
            for (id, node) in sources.pairs("`sources`") {
                if node.get("licence").is_some() && !has_licence(&id) {
                    node.wrong(format!(
                        "its licence asks that its text goes with what was taken, and `licences/{id}.txt` is missing"
                    ));
                }
            }
        }
        names_of(packs, &top);
        models_of(packs, &top);
        rules_of(packs, &top);
        each(&top, "cases", |node| {
            if let Some(case) = cases.next() {
                whole_device(packs, case, node);
            }
        });
    }
    clean(name, sheets)
}

/// Tries a pack that was laid over `before`: its own examples and devices,
/// the examples of `before` its rules might be taken in by, and every whole
/// device that was known before.
pub(super) fn own(
    packs: &Packs,
    before: &Packs,
    sheet: &Sheet,
    tree: &Value,
    already: usize,
) -> Result<(), Refused> {
    let top = Node::top(sheet, tree);
    names_of(packs, &top);
    models_of(packs, &top);
    rules_of(packs, &top);
    let by_name = nodes_of_rules(&top);
    for rule in &packs.parts.rules[already..] {
        let conflict = before
            .parts
            .rules
            .iter()
            .filter(|known| known.see == rule.see && !known.first_only)
            .flat_map(|known| known.matches.iter().map(move |example| (known, example)))
            .find_map(|(known, example)| {
                let seen = Observation::value(&rule.see, example.value.clone(), 0, "");
                let ours = builders(&of_rule(packs, rule, &seen)?);
                let theirs = builders(&of_rule(packs, known, &seen)?);
                is_other(&ours, &theirs).then_some((known, seen, theirs))
            });
        if let (Some((known, seen, theirs)), Some(entry)) = (conflict, by_name.get(&rule.id)) {
            entry_of(&top, *entry, |node| {
                node.wrong(format!(
                    "it matches {} as well, for which the rule `{}` names {}",
                    seen.value,
                    known.id,
                    list(&theirs, "or"),
                ));
            });
        }
    }
    let mut fresh = packs.parts.cases[before.parts.cases.len()..].iter();
    each(&top, "cases", |node| {
        if let Some(case) = fresh.next() {
            whole_device(packs, case, node);
        }
    });
    for case in &before.parts.cases {
        let identity = packs.identify(&case.seen(), 0);
        let Some(wrong) = differs(case, &identity).into_iter().next() else {
            continue;
        };
        let says = format!("with this pack {case}, which is known, {wrong}");
        // The rule of this pack that had a word in it, if there is one.
        let ours = reasons(&identity)
            .into_iter()
            .find(|rule| by_name.contains_key(rule));
        match ours.and_then(|rule| by_name.get(&rule)) {
            Some(entry) => entry_of(&top, *entry, |node| node.wrong(says)),
            None => top.wrong(says),
        }
    }
    clean(&sheet.file, std::slice::from_ref(sheet))
}

fn each(top: &Node<'_>, key: &str, mut look: impl FnMut(&Node<'_>)) {
    if let Some(list) = top.get(key) {
        for node in list.entries(key) {
            look(&node);
        }
    }
}

/// Where each rule of a sheet stands in its list.
fn nodes_of_rules(top: &Node<'_>) -> HashMap<String, usize> {
    let mut places = HashMap::new();
    let mut at = 0;
    each(top, "rules", |node| {
        if let Some(id) = node.get("id").and_then(|id| super::sheet::plain(id.value)) {
            places.insert(id, at);
        }
        at += 1;
    });
    places
}

fn entry_of(top: &Node<'_>, at: usize, look: impl FnOnce(&Node<'_>)) {
    if let Some(list) = top.get("rules")
        && let Some(node) = list.entries("rules").get(at)
    {
        look(node);
    }
}

/// One name stands for one maker. Of two that claim it the first is taken, so
/// the second would never be heard of again, and nobody would know why.
fn names_of(packs: &Packs, top: &Node<'_>) {
    each(top, "makers", |node| {
        let Some(id) = node.get("id").and_then(|id| super::sheet::plain(id.value)) else {
            return;
        };
        for key in ["name", "says", "mac", "numbers"] {
            let Some(list) = node.get(key) else {
                continue;
            };
            for entry in list.one_or_more(key) {
                let Some(text) = super::sheet::plain(entry.value) else {
                    continue;
                };
                let found = match key {
                    "mac" => packs.index.registered(&text),
                    "numbers" => text
                        .parse()
                        .ok()
                        .and_then(|number| packs.index.enterprise(number)),
                    _ => packs.index.spelled(&text),
                };
                if let Some(other) = found.map(|at| &packs.parts.makers[at])
                    && other.id != id
                {
                    entry.wrong(format!(
                        "`{text}` already stands for the maker `{}`",
                        other.id
                    ));
                }
            }
        }
    });
}

/// Tries every model a pattern is meant for. Of several patterns that fit the
/// first says the kind, so a wide one in front of a narrow one takes its
/// models away, and that is told as well.
fn models_of(packs: &Packs, top: &Node<'_>) {
    each(top, "makers", |node| {
        let id = node.get("id").and_then(|id| super::sheet::plain(id.value));
        let Some(maker) = id.and_then(|id| packs.maker(&id)) else {
            return;
        };
        // What a pack adds to a maker stands before what was there.
        each(node, "models", |entry| {
            let Some(list) = entry.get("match") else {
                return;
            };
            let Some(at) = entry
                .get("re")
                .and_then(|re| super::sheet::plain(re.value))
                .and_then(|re| {
                    maker
                        .models
                        .iter()
                        .position(|names| names.pattern.text == re)
                })
            else {
                return;
            };
            let names = &maker.models[at];
            for (entry, model) in list.entries("`match`").iter().zip(&names.matches) {
                if !names.pattern.is_match(model) {
                    entry.wrong(format!("the pattern should match “{model}” and does not"));
                    continue;
                }
                let first = maker
                    .models
                    .iter()
                    .find(|other| !other.kind.is_empty() && other.pattern.is_match(model));
                if let Some(first) = first
                    && !names.kind.is_empty()
                    && first.kind != names.kind
                {
                    entry.wrong(format!(
                        "“{model}” fits `{}` before, which says another kind",
                        first.pattern.text
                    ));
                }
            }
        });
    });
}

fn rules_of(packs: &Packs, top: &Node<'_>) {
    let by_id: HashMap<&str, &Rule> = packs
        .parts
        .rules
        .iter()
        .map(|rule| (rule.id.as_str(), rule.as_ref()))
        .collect();
    each(top, "rules", |node| {
        let id = node.get("id").and_then(|id| super::sheet::plain(id.value));
        if let Some(rule) = id.and_then(|id| by_id.get(id.as_str()).copied()) {
            examples(packs, rule, node);
        }
    });
}

fn examples(packs: &Packs, rule: &Rule, node: &Node<'_>) {
    if let Some(matches) = node.get("match") {
        for (entry, example) in matches.entries("`match`").iter().zip(&rule.matches) {
            let seen = Observation::value(&rule.see, example.value.clone(), 0, "");
            let Some(claims) = of_rule(packs, rule, &seen) else {
                entry.wrong(format!("the rule should match {} and does not", seen.value));
                continue;
            };
            for (question, wanted) in &example.gives {
                let mut given: Vec<String> = claims
                    .iter()
                    .filter(|claim| claim.question == *question)
                    .flat_map(|claim| {
                        claim
                            .answers
                            .iter()
                            .map(|answer| answer.clone().into_owned())
                    })
                    .collect();
                given.sort();
                given.dedup();
                let mut wanted = wanted.clone();
                wanted.sort();
                if given != wanted {
                    entry.wrong(format!(
                        "from {} should come {} {}, and comes {}",
                        seen.value,
                        question.id(),
                        list(&wanted, "or"),
                        if given.is_empty() {
                            "nothing".to_owned()
                        } else {
                            list(&given, "or")
                        },
                    ));
                }
            }
            if let Some((other, theirs)) = names_another_builder(packs, rule, &seen, &claims) {
                entry.wrong(format!(
                    "the rule `{other}` matches this example as well and names another builder, {}",
                    list(&theirs, "or"),
                ));
            }
        }
    }
    if let Some(rejects) = node.get("reject") {
        for (entry, value) in rejects.entries("`reject`").iter().zip(&rule.rejects) {
            let seen = Observation::value(&rule.see, value.clone(), 0, "");
            if of_rule(packs, rule, &seen).is_some() {
                entry.wrong(format!("the rule should not match {value} and does"));
            }
        }
    }
}

/// Another rule of strength A to C that matches the same value and names a
/// different builder. One of the two is wrong, and nobody but the author can
/// say which.
fn names_another_builder(
    packs: &Packs,
    rule: &Rule,
    seen: &Observation,
    claims: &[Claim<'_>],
) -> Option<(String, Vec<String>)> {
    let ours = builders(claims);
    if ours.is_empty() || rule.first_only {
        return None;
    }
    seen.texts().iter().find_map(|text| {
        packs
            .matching(&seen.field, text)
            .iter()
            .filter(|found| found.rule.id != rule.id && !found.rule.first_only)
            .find_map(|found| {
                let theirs = builders(&of_rule(packs, found.rule, seen)?);
                is_other(&ours, &theirs).then(|| (found.rule.id.clone(), theirs))
            })
    })
}

fn builders(claims: &[Claim<'_>]) -> Vec<String> {
    let mut builders: Vec<String> = claims
        .iter()
        .filter(|claim| claim.question == Question::Builder && claim.strength <= Strength::C)
        .flat_map(|claim| {
            claim
                .answers
                .iter()
                .map(|answer| answer.clone().into_owned())
        })
        .collect();
    builders.sort();
    builders.dedup();
    builders
}

fn is_other(ours: &[String], theirs: &[String]) -> bool {
    !ours.is_empty() && !theirs.is_empty() && !ours.iter().any(|name| theirs.contains(name))
}

fn whole_device(packs: &Packs, case: &Case, node: &Node<'_>) {
    let identity = packs.identify(&case.seen(), 0);
    for wrong in differs(case, &identity) {
        node.wrong(format!("{case} {wrong}"));
    }
}

/// What comes out otherwise than it should.
fn differs(case: &Case, identity: &Identity) -> Vec<String> {
    let mut wrong = Vec::new();
    for (question, wanted) in &case.expect {
        let given = match identity.said(*question) {
            Some(said) => Expect {
                word: said.word,
                values: said.values().to_vec(),
            },
            None => {
                let text = match question {
                    Question::Label => identity.label.clone(),
                    _ => identity.place_told.as_ref().map(|told| told.text.clone()),
                };
                Expect {
                    word: Word::Unknown,
                    values: text.into_iter().collect(),
                }
            }
        };
        if given != *wanted {
            wrong.push(format!(
                "should come out as {} {}, and comes out as {}",
                question.id(),
                in_words(wanted),
                in_words(&given)
            ));
        }
    }
    if let Some(careful) = case.careful
        && careful != identity.careful
    {
        wrong.push(format!(
            "should {}be left alone, and is{} to be",
            if careful { "" } else { "not " },
            if careful { " not" } else { "" },
        ));
    }
    wrong
}

fn in_words(expect: &Expect) -> String {
    match (expect.word, expect.values.as_slice()) {
        (word, []) => word.id().to_owned(),
        (Word::Unknown, values) => format!("“{}”", list(values, "or")),
        (word, values) => format!("{}, {}", list(values, "or"), word.id()),
    }
}

/// The rules that had a word in an identity.
fn reasons(identity: &Identity) -> Vec<String> {
    Question::ALL
        .iter()
        .filter_map(|question| identity.said(*question))
        .flat_map(|said| said.why.iter().chain(&said.against))
        .filter_map(|reason| reason.rule.clone())
        .collect()
}
