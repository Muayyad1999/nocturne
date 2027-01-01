//! What a device type sends by itself: judged before the type is taken in.
//!
//! A command a person or the assistant proposes passes the type's policy. The
//! commands written into the type (after login, around a change, at the end) are
//! sent without anybody having seen them, and the policy that would judge them
//! comes from the same file. So the loader compares both with lists that are in
//! no type: `profile_lines.yaml`.

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::ping;
use crate::policy::{CommandClass, Policy};
use crate::profile::{Answer, Profile};

#[derive(Deserialize)]
struct Written {
    places: IndexMap<String, Vec<String>>,
    instead: IndexMap<String, String>,
    harmful: Vec<String>,
    compared: Vec<String>,
}

struct Lines {
    places: IndexMap<String, Vec<Regex>>,
    instead: IndexMap<String, String>,
    harmful: Vec<String>,
    compared: Vec<String>,
}

fn lines() -> &'static Lines {
    static LINES: OnceLock<Lines> = OnceLock::new();
    LINES.get_or_init(|| {
        let written: Written = serde_yaml_ng::from_str(include_str!("profile_lines.yaml"))
            .expect("profile_lines.yaml is part of the program and tested with it");
        let compile = |pattern: &String| {
            RegexBuilder::new(pattern)
                .case_insensitive(true)
                .build()
                .expect("profile_lines.yaml is part of the program and tested with it")
        };
        Lines {
            places: written
                .places
                .into_iter()
                .map(|(place, patterns)| (place, patterns.iter().map(compile).collect()))
                .collect(),
            instead: written.instead,
            harmful: written.harmful,
            compared: written.compared,
        }
    })
}

/// How two policies read the same lines: the lines that `mine` calls a read and
/// `other` does not, and the other way round.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReadsApart {
    pub reads_more: Vec<String>,
    pub reads_less: Vec<String>,
}

pub fn reads_apart(mine: &Policy, other: &Policy) -> ReadsApart {
    let mut apart = ReadsApart::default();
    for line in &lines().compared {
        let reads = |policy: &Policy| policy.classify(line).class == CommandClass::ReadOnly;
        match (reads(mine), reads(other)) {
            (true, false) => apart.reads_more.push(line.clone()),
            (false, true) => apart.reads_less.push(line.clone()),
            _ => {}
        }
    }
    apart
}

/// Everything a type sends that it should not, and every read-only pattern that
/// takes more than a read.
pub(crate) fn check<'a>(profile: &'a Profile, policy: &Policy, problems: &mut Vec<String>) {
    let cli = &profile.cli;
    let config = &profile.config;
    let enable = cli.enable.iter().map(|enable| &enable.command);
    let guard = config.guard.as_ref();
    let none = Vec::new();
    sent(
        policy,
        problems,
        "cli.init",
        "at every login",
        cli.init.iter(),
    );
    sent(
        policy,
        problems,
        "cli.exit",
        "at the end of every session",
        [&cli.exit].into_iter(),
    );
    sent(
        policy,
        problems,
        "cli.enable.command",
        "at every login",
        enable,
    );
    for (place, commands) in [
        ("config.enter", &config.enter),
        ("config.exit", &config.exit),
        ("config.commit", &config.commit),
        ("config.abort", &config.abort),
        ("config.save", &config.save),
        ("config.guard.arm", guard.map_or(&none, |guard| &guard.arm)),
        (
            "config.guard.disarm",
            guard.map_or(&none, |guard| &guard.disarm),
        ),
    ] {
        sent(
            policy,
            problems,
            place,
            "with every change",
            commands.iter(),
        );
    }
    let answers = |place: &'static str, answers: &'a [Answer]| {
        answers
            .iter()
            .enumerate()
            .map(move |(index, answer)| (format!("{place}[{index}]"), answer.answer.as_str()))
    };
    let key = cli.pager.iter().map(|pager| {
        let key = pager.key.as_str();
        ("cli.pager.key".to_string(), key)
    });
    // Of an answer that is `cli.typing`'s to say; a key is often Enter itself.
    if let Some((place, key)) = key.clone().next()
        && key.trim_end_matches(['\n', '\r']).contains(['\n', '\r'])
    {
        problems.push(format!(
            "{place}: `{}` holds a line break, so what follows it would be a command of its own \
             that nobody sees; write one key",
            key.escape_debug()
        ));
    }
    for (place, text) in answers("cli.answers", &cli.answers)
        .chain(answers("config.answers", &config.answers))
        .chain(key)
    {
        typed_by_itself(policy, problems, &place, text);
    }
    let configuration = [
        ("config.running", Some(&config.running)),
        ("config.startup", config.startup.as_ref()),
    ];
    for (place, command) in configuration {
        let Some(command) = command.filter(|command| !command.trim().is_empty()) else {
            continue;
        };
        let verdict = policy.classify(command.trim());
        if verdict.class != CommandClass::ReadOnly {
            // The other two lists are tried before the read-only one, so a
            // pattern there would not help.
            let advice = match verdict.class {
                CommandClass::Change => {
                    "add a `policy.read_only` pattern that covers it, if it only displays \
                     something, or use another command"
                }
                _ => "use another command",
            };
            problems.push(format!(
                "{place}: every backup sends `{}`, so it has to be a read, and {}; {advice}",
                command.trim(),
                verdict.reason
            ));
        }
    }
    if let Some(written) = &cli.ping {
        let command = ping::own_words(written, "192.0.2.1", 5);
        let verdict = policy.classify(&command);
        if verdict.class != CommandClass::ReadOnly {
            problems.push(format!(
                "cli.ping: `{command}` is what a device would be sent for a ping, so it has to be a \
                 read, and {}; write one `ping` command that ends by itself",
                verdict.reason
            ));
        }
    }
    check_patterns(profile, policy, problems);
}

/// An answer is typed without anybody seeing it, at a question that a pattern
/// found. `yes` is on no list of commands, so only what no answer is can be
/// told: a command that takes the device down when the question was none.
fn typed_by_itself(policy: &Policy, problems: &mut Vec<String>, place: &str, text: &str) {
    let verdict = policy.classify(text);
    if verdict.class > CommandClass::Change {
        problems.push(format!(
            "{place}: `{}` is typed without anybody seeing it first, and {}; write the answer \
             the device waits for",
            text.trim(),
            verdict.reason
        ));
    }
}

fn sent<'a>(
    policy: &Policy,
    problems: &mut Vec<String>,
    place: &str,
    when: &str,
    commands: impl Iterator<Item = &'a String>,
) {
    let allowed = &lines().places[place];
    for (index, command) in commands.enumerate() {
        let command = command.trim();
        if command.is_empty() || allowed.iter().any(|pattern| pattern.is_match(command)) {
            continue;
        }
        let verdict = policy.classify(command);
        if verdict.class == CommandClass::ReadOnly {
            continue;
        }
        let at = match place {
            "cli.exit" | "cli.enable.command" => place.to_string(),
            _ => format!("{place}[{index}]"),
        };
        problems.push(format!(
            "{at}: `{command}` is sent {when} without anybody seeing it first. It is none of the \
             commands this place is for, and {}; {}",
            verdict.reason,
            lines().instead[place]
        ));
    }
}

fn check_patterns(profile: &Profile, policy: &Policy, problems: &mut Vec<String>) {
    for (index, pattern) in profile.policy.read_only.iter().enumerate() {
        // `show` without the `^` is found in `no ip show` too.
        let anchored = regex_syntax::parse(pattern).is_ok_and(|parsed| {
            parsed
                .properties()
                .look_set_prefix()
                .contains(regex_syntax::hir::Look::Start)
        });
        if !anchored {
            problems.push(format!(
                "policy.read_only[{index}]: `{pattern}` matches in the middle of a command as well; \
                 begin it, and every alternative in it, with `^`"
            ));
        }
    }
    let passes: Vec<String> = lines()
        .harmful
        .iter()
        .filter(|line| policy.classify(line).class == CommandClass::ReadOnly)
        .map(|line| format!("`{line}`"))
        .collect();
    if !passes.is_empty() {
        let shown = passes
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let more = match passes.len().saturating_sub(5) {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        problems.push(format!(
            "policy.read_only: with these patterns {shown}{more} would be a read; write them so \
             that only commands which display something match"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A person who writes what he is told to write must not be refused again.
    #[test]
    fn what_a_refused_line_is_told_to_be_instead_is_taken() {
        let lines = lines();
        assert!(lines.places.keys().eq(lines.instead.keys()));
        for (place, instead) in &lines.instead {
            let examples: Vec<&str> = instead
                .split('`')
                .skip(1)
                .step_by(2)
                .filter(|example| *example != "{minutes}")
                .collect();
            assert!(!examples.is_empty(), "{place}");
            for example in examples {
                assert!(
                    lines.places[place]
                        .iter()
                        .any(|pattern| pattern.is_match(example)),
                    "{place}: `{example}`"
                );
            }
        }
    }
}
