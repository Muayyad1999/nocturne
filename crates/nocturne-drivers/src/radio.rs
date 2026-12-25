//! What is particular to a platform's radios: the `radio:` section of a
//! profile, and the reads that depend on it.
//!
//! A *stack* is one of the menus a platform keeps radios in, each with
//! commands and words of its own: RouterOS has `wireless`, `wifi` and `w60g`,
//! and a router may have any of them or none. Every step that reads `radio`
//! or `radio_peers` says which stack it reads, and three rules hang on that:
//!
//! * **A stack that is not there is empty, and nothing else is.** A step that
//!   lists a stack may declare the answers that mean the device has no such
//!   menu (`absent`). They name the menu, because a device gives the same
//!   answer to any wrong word, and a mistyped sub-command must not read as
//!   "no radio" ([`says_absent`]). A stack that could not be listed fails the
//!   whole read: a table without it would say that it is empty.
//! * **A command may be run once for each radio** (`per: row`), with the
//!   radio's `{interface}` in it.
//! * **What goes into a command is checked, and so is what comes out.** A
//!   radio's name is free text on most platforms. It is put into a command
//!   only when the whole of it matches the pattern the stack declares, and the
//!   command is sent only when the line with the name in it is read-only
//!   ([`row_command`]).

use std::ops::Range;

use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::expr::Expressions;
use crate::model::Kind;
use crate::policy::{Classification, CommandClass, Policy};
use crate::profile::{CollectStep, Per, Platform, Profile, field_list, first_line};

/// The one value a `per: row` command takes, written `{interface}` in it.
const INTERFACE: &str = "interface";

/// Names radios have on one platform or another. When a profile is loaded no
/// device is at hand, so a `per: row` command is judged with these in it. What
/// is sent is judged again, with the name the radio really has.
const SAMPLES: [&str; 6] = ["wlan1", "radio0", "Dot11Radio0", "ath0", "1", "0/0"];

/// The `radio:` section.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadioSpec {
    /// By name. A stack is called by the word its menu has on the device: that
    /// word is what tells "no such menu" from any other refusal.
    pub stacks: IndexMap<String, RadioStack>,
}

impl RadioSpec {
    pub fn is_empty(&self) -> bool {
        self.stacks.is_empty()
    }
}

/// One radio stack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadioStack {
    /// What may be put into a command: the name it has there (`interface`)
    /// and the pattern the whole of the value must match.
    pub values: IndexMap<String, String>,
}

impl CollectStep {
    /// The stack this step lists: whose radios, or whose peers, its rows are.
    /// `None` for a step that adds to rows that are there already, and for a
    /// step of any other kind.
    pub fn lists_stack(&self) -> Option<&str> {
        self.stack
            .as_deref()
            .filter(|_| self.merge_on.is_none() && self.per.is_none())
    }
}

/// The command a `per: row` step runs for one radio, or why none may be sent
/// for it.
pub fn row_command(
    platform: &Platform,
    step: &CollectStep,
    interface: &str,
) -> Result<String, String> {
    let stack = step.stack.as_deref().unwrap_or_default();
    let pattern = platform
        .profile
        .radio
        .stacks
        .get(stack)
        .and_then(|stack| stack.values.get(INTERFACE))
        .ok_or_else(|| format!("`radio.stacks.{stack}.values` has no pattern for `interface`"))?;
    if !admits(pattern, interface) {
        return Err(format!(
            "its name does not match `{pattern}`, and nothing else is put into a command"
        ));
    }
    let command = put(step.command.trim(), interface);
    // Judged by what is sent: a name can turn a read into another command (a
    // radio called `scan`, where `monitor scan` is the survey).
    let verdict = platform.policy.classify(&command);
    if verdict.class != CommandClass::ReadOnly {
        return Err(format!(
            "with its name in it the command is not a read: {}",
            verdict.reason
        ));
    }
    Ok(command)
}

/// Whether the device's answer to a listing says that it has no such stack.
/// `answer` is what it refused the command with, or an output nothing could be
/// read from. Such an answer is one line: a longer output that says it
/// somewhere (in a comment) says something else as well.
///
/// What a pattern of `absent` matched must itself name the stack: a pattern
/// that is looser than its author thought (`bad command name \w+`) would turn
/// every mistyped command into "no radio".
pub(crate) fn says_absent(step: &CollectStep, answer: &str) -> bool {
    let answer = answer.trim();
    let Some(stack) = step.lists_stack().filter(|_| !answer.contains('\n')) else {
        return false;
    };
    let named = find_word(answer, stack);
    step.absent
        .iter()
        .filter_map(|pattern| Regex::new(pattern).ok())
        .any(|pattern| {
            pattern.find_iter(answer).any(|found| {
                named
                    .iter()
                    .any(|word| found.start() <= word.start && word.end <= found.end())
            })
        })
}

/// How the policy judges a step's command when the profile is loaded: the
/// command as it is written or, where it takes a radio's name, the mildest
/// verdict it gets with a name the stack admits. `None` when none of the
/// samples is admitted, which says nothing about the command.
pub(crate) fn judge(
    policy: &Policy,
    profile: &Profile,
    step: &CollectStep,
) -> Option<Classification> {
    let command = step.command.trim();
    if step.per.is_none() {
        return Some(policy.classify(command));
    }
    let pattern = profile
        .radio
        .stacks
        .get(step.stack.as_deref()?)?
        .values
        .get(INTERFACE)?;
    SAMPLES
        .iter()
        .filter(|sample| admits(pattern, sample))
        .map(|sample| policy.classify(&put(command, sample)))
        .min_by_key(|verdict| verdict.class)
}

/// The command with the interface in its place.
fn put(command: &str, interface: &str) -> String {
    command.replace(&format!("{{{INTERFACE}}}"), interface)
}

/// Whether a value may be put into a command: the pattern matches all of it,
/// and not a part, and no control character is in it, whatever the pattern
/// says of those: a line break ends one command and begins the next.
fn admits(pattern: &str, value: &str) -> bool {
    !value.trim().is_empty()
        && !value.chars().any(char::is_control)
        && whole(pattern).is_ok_and(|pattern| pattern.is_match(value))
}

/// The pattern, to match a whole value and nothing less, with or without
/// anchors of its own.
fn whole(pattern: &str) -> Result<Regex, regex::Error> {
    // By itself first: `a)|(b` is no pattern, and would be one in the brackets.
    Regex::new(pattern)?;
    Regex::new(&format!(r"\A(?:{pattern})\z"))
}

/// Where `word` stands in `text` as a word of its own, whatever its case. In
/// `wireless-print` there is no word `wireless`: devices join the words of one
/// name with `-` and `_`.
fn find_word(text: &str, word: &str) -> Vec<Range<usize>> {
    let part_of_word = |ch: char| ch.is_alphanumeric() || matches!(ch, '-' | '_');
    // ASCII only, so that every place in the copy is the same place in `text`.
    let (text, word) = (text.to_ascii_lowercase(), word.to_ascii_lowercase());
    text.match_indices(&word)
        .map(|(start, found)| start..start + found.len())
        .filter(|at| {
            !text[..at.start].ends_with(part_of_word) && !text[at.end..].starts_with(part_of_word)
        })
        .collect()
}

/// A pattern as the text it is made of: an escape that stands for a kind of
/// character or for a place (`\b`, `\s`) becomes a gap, an escaped character
/// itself. `\bwireless\b` holds the word `wireless`, not `bwireless`.
fn literal(pattern: &str) -> String {
    let mut text = String::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(ch) = chars.next() {
        text.push(match ch {
            '\\' => chars
                .next()
                .filter(|escaped| !escaped.is_alphanumeric())
                .unwrap_or(' '),
            other => other,
        });
    }
    text
}

/// Everything about the `radio:` section that can be wrong without a device.
pub(crate) fn check_section(problems: &mut Vec<String>, spec: &RadioSpec) {
    for (name, stack) in &spec.stacks {
        let at = format!("radio.stacks.{name}");
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        {
            problems.push(format!(
                "{at}: call a stack by the one word its menu has on the device (letters, digits, `-` and `_`)"
            ));
        }
        for (value, pattern) in &stack.values {
            if let Err(err) = whole(pattern) {
                problems.push(format!(
                    "{at}.values.{value}: invalid regular expression `{pattern}` ({})",
                    first_line(&err.to_string())
                ));
            }
        }
    }
}

/// What can be wrong with the keys of a step that have to do with radio
/// stacks: `stack`, `absent`, `per` and `for`. `steps` are all the steps of
/// its kind.
pub(crate) fn check_step(
    problems: &mut Vec<String>,
    at: &str,
    kind: Kind,
    step: &CollectStep,
    steps: &[CollectStep],
    profile: &Profile,
    expressions: &Expressions,
) {
    let mut problem = |key: &str, text: String| problems.push(format!("{at}.{key}: {text}"));

    if !matches!(kind, Kind::Radio | Kind::RadioPeers) {
        for (key, given) in [
            ("stack", step.stack.is_some()),
            ("absent", !step.absent.is_empty()),
            ("per", step.per.is_some()),
            ("for", step.only_for.is_some()),
        ] {
            if given {
                problem(
                    key,
                    format!(
                        "only a step of `radio` or `radio_peers` has a radio stack, and this one reads {kind}"
                    ),
                );
            }
        }
        return;
    }

    let declared = || match profile.radio.stacks.keys().collect::<Vec<_>>().as_slice() {
        [] => "none is declared".to_string(),
        names => format!(
            "declared: {}",
            names
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    let Some(stack) = step.stack.as_deref() else {
        problem(
            "stack",
            format!(
                "say which radio stack this step reads, one of `radio.stacks` ({})",
                declared()
            ),
        );
        return;
    };
    if !profile.radio.stacks.contains_key(stack) {
        problem(
            "stack",
            format!("`{stack}` is not in `radio.stacks` ({})", declared()),
        );
    }
    if step.map.contains_key("stack") {
        problem(
            "map.stack",
            "leave it out: the step's own `stack` says it for every row".into(),
        );
    }

    if !step.absent.is_empty() && step.lists_stack().is_none() {
        problem(
            "absent",
            "only a step that lists radios or peers can find that the device has no such stack; this one asks about radios that were listed".into(),
        );
    } else if !step.absent.is_empty() && find_word(&step.command, stack).is_empty() {
        problem(
            "absent",
            format!(
                "the command does not hold the word `{stack}`, so no refusal of it says that there is no such menu"
            ),
        );
    }
    for (number, pattern) in step.absent.iter().enumerate() {
        let key = format!("absent[{number}]");
        if let Err(err) = Regex::new(pattern) {
            problem(
                &key,
                format!(
                    "invalid regular expression `{pattern}` ({})",
                    first_line(&err.to_string())
                ),
            );
        } else if find_word(&literal(pattern), stack).is_empty() {
            problem(
                &key,
                format!(
                    "`{pattern}` does not name the menu: write the word `{stack}` in it, as the device does, or a mistyped command would read as \"no radio\""
                ),
            );
        }
    }

    if step.per != Some(Per::Row) {
        if step.only_for.is_some() {
            problem(
                "for",
                "it chooses the radios a `per: row` step is run for, and this step is run once"
                    .into(),
            );
        }
        if names_in(&step.command).contains(&INTERFACE) {
            problem(
                "command",
                "`{interface}` is a radio's name only in a step with `per: row`; here it would be sent as it stands".into(),
            );
        }
        return;
    }
    if kind != Kind::Radio {
        problem(
            "per",
            "only `radio` has a row for each radio; a row here is a peer".into(),
        );
    }
    if step.merge_on.as_deref() != Some(INTERFACE) {
        problem(
            "merge_on",
            "a `per: row` step needs `merge_on: interface`: what it reads belongs to the radio it was run for".into(),
        );
    }
    let taken: Vec<&str> = names_in(&step.command);
    if !taken.contains(&INTERFACE) {
        problem(
            "command",
            "a `per: row` step needs `{interface}` where the radio's name goes; without it every radio would be given the same answer".into(),
        );
    }
    for name in taken.iter().filter(|name| **name != INTERFACE) {
        problem(
            "command",
            format!(
                "`{{{name}}}` cannot be filled in: `{{interface}}` is the only value a row gives a command"
            ),
        );
    }
    if profile
        .radio
        .stacks
        .get(stack)
        .is_some_and(|stack| !stack.values.contains_key(INTERFACE))
    {
        problem(
            "command",
            format!(
                "`{{interface}}` needs the pattern a name must match before it is put into a command: declare it in `radio.stacks.{stack}.values.interface`"
            ),
        );
    }
    if !steps.iter().any(|step| step.lists_stack() == Some(stack)) {
        problem(
            "per",
            format!("no step lists the radios of `{stack}`, so there is no row to run it for"),
        );
    }
    if let Some(condition) = &step.only_for {
        let model = kind.empty_row();
        if let Err(err) = expressions.check(condition) {
            problem("for", err);
        }
        // A name that is misspelled is empty, not an error, so the step would
        // quietly never run.
        for name in expressions.names(condition) {
            if !model.contains_key(&name) && name != "row" && name != "facts" {
                problem(
                    "for",
                    format!(
                        "`{name}` is not a field of {kind} rows ({})",
                        field_list(&model)
                    ),
                );
            }
        }
    }
}

/// The names a command has in braces: `monitor {interface} once` → `interface`.
fn names_in(command: &str) -> Vec<&str> {
    command
        .split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .filter(|name| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        })
        .collect()
}
