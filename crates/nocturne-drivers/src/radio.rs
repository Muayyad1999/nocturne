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
//!   "no radio" (`says_absent`). A stack that could not be listed, or none
//!   of whose rows could be understood, fails the whole read: a table without
//!   it would say that it is empty.
//! * **A command may be run once for each radio** (`per: row`), with the
//!   radio's `{interface}` in it. What it reads, and what any other step adds,
//!   goes to the rows of the step's own stack.
//! * **What goes into a command is checked, and so is what comes out.** A
//!   radio's name is free text on most platforms. It is put into a command
//!   only when the whole of it matches the pattern the stack declares, and the
//!   command is sent only when the line with the name in it is read-only
//!   ([`row_command`]).
//!
//! The section itself is in [`RadioSpec`]: what it may say in `schema`, what
//! it must satisfy to load in `check`, what its tables make of a radio that was
//! read in `rows`, and the rows its operations give in `operation`. Whoever
//! asks a radio something or changes it gets the lines from [`render`] and the
//! rows from [`read_operation`]; the revert a device runs by itself is in
//! [`guard`](crate::guard), for it is not only about radios.

mod check;
mod operation;
#[cfg(test)]
mod operation_tests;
mod read;
mod render;
mod rows;
mod schema;
#[cfg(test)]
pub(crate) mod section_tests;

use std::ops::Range;

use regex::Regex;

use crate::expr::Expressions;
use crate::model::Kind;
use crate::parse::is_log_echo;
use crate::policy::{Classification, CommandClass, Policy};
use crate::profile::{CollectStep, Per, Platform, Profile, field_list, first_line};

pub(crate) use check::{check_section, warnings};
pub use operation::{AllowedRow, DeviceInstant, GuardEntry, Heard, ScanEntry};
pub use read::{OperationRows, Rows, read_operation, refused};
pub(crate) use render::filled_in;
pub use render::{Values, render, values};
pub(crate) use rows::{capped, complete, listed, strip};
pub use schema::*;

/// The one value a `per: row` command takes, written `{interface}` in it.
const INTERFACE: &str = "interface";

/// Names radios have on one platform or another. When a profile is loaded no
/// device is at hand, so a `per: row` command is judged with these in it. What
/// is sent is judged again, with the name the radio really has.
const SAMPLES: [&str; 6] = ["wlan1", "radio0", "Dot11Radio0", "ath0", "1", "0/0"];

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
    if !interface.is_ascii() {
        return Err(
            "its name has letters beyond ASCII, and a device that loses them on the command line would answer for another radio"
                .into(),
        );
    }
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
/// `answer` is what it refused the command with and all it said after that, or
/// an output nothing could be read from. Such an answer is one line, beside
/// log lines echoed into it: a longer output that says it somewhere (in a
/// comment) says something else as well.
///
/// What a pattern of `absent` matched must itself name the stack: a pattern
/// that is looser than its author thought (`bad command name \w+`) would turn
/// every mistyped command into "no radio".
pub(crate) fn says_absent(step: &CollectStep, answer: &str) -> bool {
    let mut lines = answer
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_log_echo(line));
    let (Some(stack), Some(answer), None) = (step.lists_stack(), lines.next(), lines.next()) else {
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
/// and not a part, and, whatever the pattern says of those, nothing in it is a
/// control character (a line break ends one command and begins the next) or
/// beyond ASCII. RouterOS 7 throws such letters away as they are typed, so the
/// name of one radio would become that of another.
fn admits(pattern: &str, value: &str) -> bool {
    !value.trim().is_empty()
        && value.is_ascii()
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
    if let Some(spec) = profile
        .radio
        .stacks
        .get(stack)
        .filter(|_| kind == Kind::Radio)
    {
        for field in step.map.keys() {
            if let Some(key) = rows::filled_by_the_stack(spec, field) {
                problem(
                    &format!("map.{field}"),
                    format!("leave it out: `radio.stacks.{stack}.{key}` says it for every radio"),
                );
            }
        }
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

    // It would be left out on every device, for want of a row to add to.
    if step.lists_stack().is_none() && !steps.iter().any(|step| step.lists_stack() == Some(stack)) {
        problem(
            if step.per.is_some() {
                "per"
            } else {
                "merge_on"
            },
            format!("no step lists `{stack}`, so there is no row for this one to add to"),
        );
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
    if let Some(spec) = profile.radio.stacks.get(stack) {
        for text in check::more_than_a_value(&step.command, &spec.values) {
            problem("command", text);
        }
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

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use async_trait::async_trait;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::collect::{Collector, ProblemCode, Recorded, Runner, Snapshot};
    use crate::model::Radio;
    use crate::profile::{Origin, Registry};
    use crate::session::{Channel, CliSession, Credentials, DriverError, SessionOptions};

    /// Two radio stacks in the words RouterOS uses. The profile and everything
    /// the devices below print were written for these tests; what a real radio
    /// prints is for a profile's captures to show.
    const STACKS: &str = r#"
id: stacks_os
name: Stacks OS
interface_names: verbatim
cli:
  errors: ['^\s*(?:bad command name|expected end of command|not enough permissions)\b']
config:
  secrets:
    - '\bpassphrase="(?P<secret>[^"]*)"'
    - '\b(?:passphrase|key)=(?P<secret>\S+)'
policy:
  read_only: ['^/interface \S+ (?:print|registration-table print|station print|monitor)\b']
  disruptive: ['\bscan\b']
radio:
  stacks:
    wireless: {values: {interface: '[A-Za-z0-9._-]+'}}
    w60g: {values: {interface: '[A-Za-z0-9._-]+'}}
collect:
  radio:
    - command: /interface wireless print detail proplist=name,frequency,disabled
      stack: wireless
      absent: ['^bad command name wireless\b']
      parser: kv
      map: {interface: name, role: "'master'", enabled: "'X' not in flags", frequency_mhz: frequency}
    - command: /interface wireless monitor {interface} once
      stack: wireless
      per: row
      merge_on: interface
      parser: colon
      map: {state: status, noise_floor_dbm: "noise_floor | replace('dBm', '')"}
    - command: /interface w60g print detail proplist=name,frequency,disabled
      stack: w60g
      absent: ['^bad command name w60g\b']
      optional: true
      parser: kv
      map: {interface: name, role: "'master'", enabled: "'X' not in flags", frequency_mhz: frequency}
    - command: /interface w60g monitor {interface} once
      stack: w60g
      per: row
      merge_on: interface
      parser: colon
      map: {state: status}
  radio_peers:
    - command: /interface wireless registration-table print detail
      stack: wireless
      absent: ['^bad command name wireless\b']
      parser: kv
      map: {interface: interface, peer_mac: mac_address}
    - command: /interface w60g station print detail
      stack: w60g
      absent: ['^bad command name w60g\b']
      parser: kv
      map: {interface: interface, peer_mac: mac_address}
"#;

    const WIRELESS: &str = "/interface wireless print detail proplist=name,frequency,disabled";
    const W60G: &str = "/interface w60g print detail proplist=name,frequency,disabled";
    const WIRELESS_PEERS: &str = "/interface wireless registration-table print detail";
    const WIRELESS_COUNTERS: &str = "/interface wireless registration-table print stats";
    const W60G_PEERS: &str = "/interface w60g station print detail";
    const NO_WIRELESS: &str = "bad command name wireless (line 1 column 12)";
    const NO_W60G: &str = "bad command name w60g (line 1 column 12)";

    fn load(yaml: &str) -> (Collector, Arc<Platform>) {
        let mut registry = Registry::empty();
        let platform = registry
            .add(yaml, Origin::Builtin)
            .unwrap_or_else(|err| panic!("{:#?}", err.problems));
        (Collector::new(registry.expressions()), platform)
    }

    /// The profile above with one thing changed.
    fn with(old: &str, new: &str) -> String {
        assert!(STACKS.contains(old), "the profile has no `{old}` to change");
        STACKS.replacen(old, new, 1)
    }

    fn refused(yaml: &str) -> Vec<String> {
        Registry::empty()
            .add(yaml, Origin::Builtin)
            .expect_err("the profile must not load")
            .problems
    }

    async fn collect(yaml: &str, device: &mut dyn Runner, kinds: &[Kind]) -> Snapshot {
        let (collector, platform) = load(yaml);
        collector.collect(device, &platform, kinds).await
    }

    /// The one problem a collection had.
    fn problem(snapshot: &Snapshot) -> (ProblemCode, &str) {
        assert_eq!(snapshot.problems.len(), 1, "{:#?}", snapshot.problems);
        let problem = &snapshot.problems[0];
        (problem.code, &problem.message)
    }

    fn radios(snapshot: &Snapshot) -> &[Radio] {
        let problems = &snapshot.problems;
        snapshot
            .radio
            .as_deref()
            .unwrap_or_else(|| panic!("the radios were not read: {problems:#?}"))
    }

    /// Answers like the recorded device, until a command it never answers.
    struct Hanging {
        device: Recorded,
        at: &'static str,
    }

    #[async_trait]
    impl Runner for Hanging {
        async fn run(&mut self, command: &str) -> Result<String, DriverError> {
            let answer = self.device.run(command).await;
            if command != self.at {
                return answer;
            }
            Err(DriverError::Timeout {
                waiting_for: format!("running `{command}`"),
                seconds: 30,
                last_output: String::new(),
            })
        }
    }

    #[test]
    fn an_absent_answer_must_name_the_stacks_menu_word_and_sit_on_the_listing_step() {
        load(STACKS);
        let listing = "absent: ['^bad command name wireless\\b']";
        // The word is the same word in capitals.
        load(&with(listing, "absent: ['BAD COMMAND NAME WIRELESS']"));
        for (pattern, says) in [
            // RouterOS answers a mistyped sub-command with the same words.
            (
                "bad command name",
                "write the word `wireless` in it, as the device does",
            ),
            // The words of another menu, and of a longer name.
            ("bad command name w60g", "write the word `wireless` in it"),
            (
                "bad command name wireless-old",
                "write the word `wireless` in it",
            ),
            // `\b` is no letter `b`, so this one holds the word `wireles`.
            (r"bad command name \bwireles\b", "write the word"),
            ("wireless(", "invalid regular expression"),
        ] {
            let problems = refused(&with(listing, &format!("absent: ['{pattern}']")));
            assert_eq!(problems.len(), 1, "{pattern}: {problems:#?}");
            assert!(
                problems[0].starts_with("collect.radio[0].absent[0]: ")
                    && problems[0].contains(says),
                "{pattern}: {problems:#?}"
            );
        }

        // A radio that was listed is there; no answer about it says otherwise.
        let problems = refused(&with(
            "      per: row\n",
            "      per: row\n      absent: ['bad command name wireless']\n",
        ));
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].starts_with(
                "collect.radio[1].absent: only a step that lists radios or peers can find"
            ),
            "{problems:#?}"
        );
        // A command that never says the menu's word is not refused for it.
        let problems = refused(&with(
            "- command: /interface wireless print detail",
            "- command: /interface wifi print detail",
        ));
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].starts_with(
                "collect.radio[0].absent: the command does not hold the word `wireless`"
            ),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_step_that_reads_radios_says_which_declared_stack_it_reads() {
        for (old, new, says) in [
            (
                "      stack: wireless\n",
                "",
                "collect.radio[0].stack: say which radio stack this step reads, one of `radio.stacks` (declared: `wireless`, `w60g`)",
            ),
            (
                "      stack: wireless\n      absent: ['^bad command name wireless\\b']\n",
                "      stack: wifi\n",
                "collect.radio[0].stack: `wifi` is not in `radio.stacks` (declared: `wireless`, `w60g`)",
            ),
            // Said twice, the two could differ.
            (
                "map: {interface: name,",
                "map: {stack: \"'wireless'\", interface: name,",
                "collect.radio[0].map.stack: leave it out",
            ),
            (
                "  radio_peers:\n",
                "  arp:\n    - {command: /interface wireless print, parser: kv, stack: wireless}\n  radio_peers:\n",
                "collect.arp[0].stack: only a step of `radio` or `radio_peers` has a radio stack, and this one reads arp",
            ),
            // Nor would any of the others do what it says there.
            (
                "  radio_peers:\n",
                "  arp:\n    - {command: /interface wireless print, parser: kv, absent: [wireless]}\n  radio_peers:\n",
                "collect.arp[0].absent: only a step of `radio` or `radio_peers`",
            ),
            (
                "  radio_peers:\n",
                "  arp:\n    - {command: /interface wireless print, parser: kv, for: interface}\n  radio_peers:\n",
                "collect.arp[0].for: only a step of `radio` or `radio_peers`",
            ),
        ] {
            let problems = refused(&with(old, new));
            assert!(
                problems.iter().any(|problem| problem.starts_with(says)),
                "{says}\nnot in {problems:#?}"
            );
        }
    }

    #[test]
    fn a_step_per_row_that_could_not_tell_its_radios_apart_is_refused() {
        let monitor = "/interface wireless monitor {interface} once";
        for (old, new, says) in [
            (
                monitor,
                "/interface wireless monitor wlan1 once",
                "collect.radio[1].command: a `per: row` step needs `{interface}`",
            ),
            (
                monitor,
                "/interface wireless monitor {interface} {seconds}",
                "collect.radio[1].command: `{seconds}` cannot be filled in",
            ),
            (
                "      merge_on: interface\n",
                "",
                "collect.radio[1].merge_on: a `per: row` step needs `merge_on: interface`",
            ),
            (
                "wireless: {values: {interface: '[A-Za-z0-9._-]+'}}",
                "wireless: {}",
                "collect.radio[1].command: `{interface}` needs the pattern a name must match",
            ),
            // Its only listing is another stack's: no row would ever be its.
            (
                "      stack: wireless\n      absent: ['^bad command name wireless\\b']\n",
                "      stack: w60g\n",
                "collect.radio[1].per: no step lists `wireless`",
            ),
            // The same of any step that adds to rows and never makes one.
            (
                "registration-table print detail\n      stack: wireless\n      absent: ['^bad command name wireless\\b']\n",
                "registration-table print detail\n      stack: wireless\n      merge_on: peer_mac\n",
                "collect.radio_peers[0].merge_on: no step lists `wireless`, so there is no row",
            ),
            (
                "      per: row\n",
                "",
                "collect.radio[1].command: `{interface}` is a radio's name only in a step with `per: row`",
            ),
            (
                "      absent: ['^bad command name wireless\\b']\n",
                "      for: enabled\n",
                "collect.radio[0].for: it chooses the radios a `per: row` step is run for",
            ),
            // A misspelled name is empty, so the step would quietly never run.
            (
                "      per: row\n",
                "      per: row\n      for: enable\n",
                "collect.radio[1].for: `enable` is not a field of radio rows",
            ),
            (
                "      per: row\n",
                "      per: row\n      for: enabled and\n",
                "collect.radio[1].for: ",
            ),
            (
                "/interface w60g station print detail\n",
                "/interface w60g station print {interface}\n      per: row\n      merge_on: interface\n",
                "collect.radio_peers[1].per: only `radio` has a row for each radio",
            ),
        ] {
            let problems = refused(&with(old, new));
            assert!(
                problems.iter().any(|problem| problem.starts_with(says)),
                "{says}\nnot in {problems:#?}"
            );
        }
        // What a condition may use: the row's fields, the whole row, the facts.
        load(&with(
            "      per: row\n",
            "      per: row\n      for: enabled and row.mode != 'off' and facts.model\n",
        ));
    }

    #[test]
    fn a_command_per_radio_is_judged_at_load_with_a_name_in_it() {
        // Read-only only when the name is a plain word: the template is not.
        let plain = with(
            r"read_only: ['^/interface \S+ (?:print|registration-table print|station print|monitor)\b']",
            r"read_only: ['^/interface \S+ (?:(?:registration-table |station )?print|monitor [\w-]+ once$)']",
        );
        load(&plain);
        // Nor need it be for every name that radios have somewhere.
        load(&with(
            r"station print|monitor)\b']",
            r"station print)\b', '^/interface \S+ monitor wlan\d+ once$']",
        ));

        let survey = refused(&with(
            "/interface wireless monitor {interface} once",
            "/interface wireless scan {interface} duration=5",
        ));
        assert_eq!(survey.len(), 1, "{survey:#?}");
        assert!(
            survey[0].starts_with("collect.radio[1].command: ")
                && survey[0].contains("takes the radio off the air"),
            "{survey:#?}"
        );
        let change = refused(&with(
            "/interface wireless monitor {interface} once",
            "/interface wireless reset-configuration {interface}",
        ));
        assert_eq!(change.len(), 1, "{change:#?}");
        assert!(
            change[0].starts_with(
                "collect.radio[1].command: collectors may only run read-only commands"
            ),
            "{change:#?}"
        );
    }

    #[test]
    fn a_radio_section_that_cannot_work_is_refused_where_it_stands() {
        let unnamed = refused(&with(
            "    w60g: {values: {interface: '[A-Za-z0-9._-]+'}}\n",
            "    w60g: {values: {interface: '[A-Za-z0-9._-]+'}}\n    60 GHz: {}\n",
        ));
        assert_eq!(unnamed.len(), 1, "{unnamed:#?}");
        assert!(
            unnamed[0].starts_with("radio.stacks.60 GHz: call a stack by the one word"),
            "{unnamed:#?}"
        );
        // Two halves that only fit together inside somebody else's brackets.
        let halves = refused(&with(
            "w60g: {values: {interface: '[A-Za-z0-9._-]+'}}",
            "w60g: {values: {interface: 'wlan)|(ath'}}",
        ));
        assert!(
            halves.iter().any(|problem| problem
                .starts_with("radio.stacks.w60g.values.interface: invalid regular expression")),
            "{halves:#?}"
        );
        let misspelled = refused(&with("wireless: {values:", "wireless: {value:"));
        assert!(
            misspelled[0].contains("unknown field `value`"),
            "{misspelled:#?}"
        );
    }

    /// The profile editor and `profile.get` pass profiles on as JSON.
    #[test]
    fn the_radio_keys_of_a_profile_read_back_as_they_were_written() {
        let yaml = with("      per: row\n", "      per: row\n      for: enabled\n");
        let (_, platform) = load(&yaml);
        let json = serde_json::to_value(&platform.profile).unwrap();
        assert_eq!(
            (
                &json["collect"]["radio"][1]["per"],
                &json["collect"]["radio"][1]["for"],
                &json["collect"]["radio"][0]["absent"][0],
                &json["radio"]["stacks"]["w60g"]["values"]["interface"],
            ),
            (
                &"row".into(),
                &"enabled".into(),
                &r"^bad command name wireless\b".into(),
                &"[A-Za-z0-9._-]+".into(),
            )
        );
        let back: Profile = serde_json::from_value(json).unwrap();
        assert_eq!(back, platform.profile);

        // A platform without radios is written as it always was.
        let json = serde_json::to_value(Profile::default()).unwrap();
        assert_eq!(json.get("radio"), None);
        let step = serde_json::to_value(CollectStep::default()).unwrap();
        for key in ["stack", "absent", "per", "for"] {
            assert_eq!(step.get(key), None, "{key}");
        }
    }

    #[test]
    fn a_name_is_put_into_a_command_only_when_the_pattern_matches_all_of_it() {
        for (pattern, name, admitted) in [
            ("wlan1", "wlan1", true),
            ("wlan1", "wlan10", false),
            ("wlan1|ath0", "ath0", true),
            ("wlan1|ath0", "wlan1 once; /system reboot", false),
            ("^wlan1$", "wlan1", true),
            // `$` also matches before a line break at the end of some engines.
            ("^wlan1$", "wlan1\n", false),
            // However generous the pattern: a line break sends two commands,
            // and with nothing in its place the command asks about them all.
            ("(?s).*", "wlan1\r/system reboot", false),
            ("(?s).*", "wlan1\n/system reboot", false),
            (".*", "", false),
            (".*", "  ", false),
            ("(?s).*", "tower A", true),
            // RouterOS 7 drops the letter as it is typed, and `wlan1` is
            // another radio. `\w` has every alphabet's letters in it.
            (r"\w+", "wlan1\u{0645}", false),
            (r"\w+", "wlan1", true),
        ] {
            assert_eq!(admits(pattern, name), admitted, "{pattern:?} for {name:?}");
        }
    }

    #[tokio::test]
    async fn a_router_with_no_radio_package_reads_as_empty_not_failed() {
        let mut device = Recorded::new()
            .refusing(WIRELESS, NO_WIRELESS)
            .refusing(W60G, NO_W60G)
            .refusing(WIRELESS_PEERS, NO_WIRELESS)
            // As an output: a platform's `cli.errors` need not know the line.
            .with(W60G_PEERS, &format!("{NO_W60G}\n"));
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio, Kind::RadioPeers]).await;

        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(
            (&snapshot.radio, &snapshot.radio_peers),
            (&Some(vec![]), &Some(vec![])),
            "that the device has none was read"
        );
        assert_eq!(
            device.commands_run(),
            [WIRELESS_PEERS, W60G_PEERS, WIRELESS, W60G],
            "and there is no radio to ask about"
        );
        for step in &snapshot.steps {
            assert!(
                step.ok && step.rows == 0 && step.error.is_none(),
                "{step:?}"
            );
        }

        // Tried on the pasted answer, the step says the same.
        let (collector, platform) = load(STACKS);
        let listing = &platform.profile.collect[&Kind::Radio][0];
        assert_eq!(
            collector.map_output(&platform, listing, NO_WIRELESS),
            Ok(vec![])
        );
    }

    /// The peers' counters, printed by a command of their own.
    fn with_counters() -> String {
        with(
            "    - command: /interface w60g station print detail\n",
            "    - command: /interface wireless registration-table print stats\n      stack: wireless\n      merge_on: peer_mac\n      parser: kv\n      map: {peer_mac: mac_address, signal_dbm: signal}\n    - command: /interface w60g station print detail\n",
        )
    }

    /// A router on the other end of a terminal: it repeats what is typed, and
    /// answers every command with the same words.
    struct Terminal {
        answer: String,
        sent: VecDeque<Vec<u8>>,
    }

    #[async_trait]
    impl Channel for Terminal {
        async fn send(&mut self, typed: &[u8]) -> Result<(), String> {
            let line = String::from_utf8_lossy(typed);
            let command = line.trim();
            let said = if command.is_empty() {
                "\r\nrouter> ".to_string()
            } else {
                let answer = self.answer.replace('\n', "\r\n");
                format!("{command}\r\n{answer}\r\nrouter> ")
            };
            self.sent.push_back(said.into_bytes());
            Ok(())
        }

        async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
            match self.sent.pop_front() {
                Some(said) => Ok(Some(said)),
                None => std::future::pending().await,
            }
        }
    }

    /// The driver finds a refusal on any line of an output, and somebody can
    /// have written its words into the comment of a radio.
    #[tokio::test(start_paused = true)]
    async fn a_comment_that_reads_like_the_refusal_does_not_make_the_radios_vanish() {
        let yaml = with("cli:\n", "cli:\n  prompt: '^router> ?$'\n  timeout_s: 2\n");
        for (answer, read) in [
            (NO_WIRELESS.to_string(), true),
            (
                format!("{NO_WIRELESS}\n17:20:06 echo: system,info device changed"),
                true,
            ),
            (
                format!("0 R ;;; spare\n{NO_WIRELESS}\n     name=\"wlan1\" frequency=5180"),
                false,
            ),
        ] {
            let (collector, platform) = load(&yaml);
            let terminal = Terminal {
                answer: answer.clone(),
                sent: VecDeque::from([b"router> ".to_vec()]),
            };
            let mut session = CliSession::start(
                Box::new(terminal),
                platform.clone(),
                &Credentials::default(),
                &SessionOptions::default(),
                None,
            )
            .await
            .unwrap();
            let listing = &platform.profile.collect[&Kind::Radio][0];
            let said = match session.run(&listing.command).await {
                Err(DriverError::Rejected { error, .. }) => error,
                other => panic!("the driver takes the line for a refusal: {other:?}"),
            };
            assert!(said.starts_with(NO_WIRELESS), "{said}");

            let mut device = Recorded::new()
                .refusing(WIRELESS, &said)
                .refusing(W60G, NO_W60G);
            let snapshot = collector
                .collect(&mut device, &platform, &[Kind::Radio])
                .await;
            assert_eq!(snapshot.radio, read.then(Vec::new), "{answer}");
            if !read {
                let (code, message) = problem(&snapshot);
                assert_eq!(code, ProblemCode::Failed);
                assert!(
                    message.ends_with(&format!("the device rejected the command: {NO_WIRELESS}")),
                    "one line says it: {message}"
                );
            }
        }
    }

    /// It would be refused, on every router without the package.
    #[tokio::test]
    async fn a_step_that_adds_to_a_stack_is_not_run_where_the_device_has_no_such_stack() {
        let mut device = Recorded::new()
            .refusing(WIRELESS_PEERS, NO_WIRELESS)
            .refusing(WIRELESS_COUNTERS, NO_WIRELESS)
            .with(
                W60G_PEERS,
                "0 interface=\"wlan60-1\" mac-address=02:00:00:00:00:01\n",
            );
        let snapshot = collect(&with_counters(), &mut device, &[Kind::RadioPeers]).await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(snapshot.radio_peers.as_ref().map(Vec::len), Some(1));
        assert_eq!(device.commands_run(), [WIRELESS_PEERS, W60G_PEERS]);
        let step = snapshot
            .steps
            .iter()
            .find(|step| step.command == WIRELESS_COUNTERS)
            .unwrap();
        assert!(
            step.ok && step.skipped && step.error.is_none(),
            "nothing to add is no failure: {step:?}"
        );
    }

    /// One client in reach of both radios, and heard very differently by them.
    #[tokio::test]
    async fn what_a_step_reads_of_one_stack_is_not_said_of_another() {
        let mut device = Recorded::new()
            .with(
                WIRELESS_PEERS,
                "0 interface=\"wlan1\" mac-address=02:00:00:00:00:01\n",
            )
            .with(
                W60G_PEERS,
                "0 interface=\"wlan60-1\" mac-address=02:00:00:00:00:01\n",
            )
            .with(
                WIRELESS_COUNTERS,
                "0 mac-address=02:00:00:00:00:01 signal=-61\n",
            );
        let snapshot = collect(&with_counters(), &mut device, &[Kind::RadioPeers]).await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(
            snapshot
                .radio_peers
                .iter()
                .flatten()
                .map(|peer| (peer.interface.as_str(), peer.signal_dbm))
                .collect::<Vec<_>>(),
            vec![("wlan1", Some(-61)), ("wlan60-1", None)]
        );
    }

    /// `raw` makes a row of any text, and `cli.errors` need not know the line.
    #[tokio::test]
    async fn an_absent_answer_is_one_whatever_the_parser_makes_of_it() {
        let yaml = with(
            "      absent: ['^bad command name wireless\\b']\n      parser: kv\n      map: {interface: name, role: \"'master'\", enabled: \"'X' not in flags\", frequency_mhz: frequency}\n",
            "      absent: ['no wireless card']\n      parser: raw\n      map: {interface: \"output | regex_search('^card (.+) is')\", role: \"'master' if 'is an AP' in output else none\"}\n",
        );
        for (output, radios) in [
            ("no wireless card\n", Some(0)),
            ("card wlan1 is an AP\n", Some(1)),
            // It found one, and only mentions the words.
            ("card wlan1 is an AP, no wireless card in slot 2\n", Some(1)),
            ("no such card\n", None),
        ] {
            let mut device = Recorded::new()
                .with(WIRELESS, output)
                .with(
                    "/interface wireless monitor wlan1 once",
                    "status: running-ap\n",
                )
                .refusing(W60G, NO_W60G);
            let snapshot = collect(&yaml, &mut device, &[Kind::Radio]).await;
            assert_eq!(
                snapshot.radio.as_ref().map(Vec::len),
                radios,
                "{output}: {:#?}",
                snapshot.problems
            );
            assert_eq!(snapshot.problems.is_empty(), radios.is_some(), "{output}");
        }
    }

    #[tokio::test]
    async fn no_other_answer_is_taken_for_a_missing_stack() {
        // Looser than its author thought: it holds the word, and matches
        // without it.
        let loose = with(
            r"absent: ['^bad command name wireless\b']",
            r"absent: ['bad command name (?:wireless|\S+)']",
        );
        for answer in [
            // The sub-command is mistyped, or the word is part of another.
            "bad command name prnt (line 1 column 21)",
            "bad command name wireless-old (line 1 column 12)",
            "expected end of command (line 1 column 34)",
            "not enough permissions (9)",
        ] {
            for yaml in [STACKS, &loose] {
                let mut device = Recorded::new()
                    .refusing(WIRELESS, answer)
                    .refusing(W60G, NO_W60G);
                let snapshot = collect(yaml, &mut device, &[Kind::Radio]).await;
                assert_eq!(snapshot.radio, None, "{answer}");
                let (code, message) = problem(&snapshot);
                assert!(
                    code == ProblemCode::Failed
                        && message.starts_with("the radio stack `wireless` could not be read")
                        && message.contains(answer),
                    "{message}"
                );
            }
        }
    }

    /// `cli.errors` cannot know every way a device says no.
    #[tokio::test]
    async fn a_listing_that_is_no_listing_does_not_read_as_no_radio() {
        for (output, says) in [
            (
                "/interface/wireless is not available in this mode\n",
                Some("/interface/wireless is not available in this mode"),
            ),
            // The answer the step knows, and a radio after it.
            (
                &format!("{NO_WIRELESS}\n0 R wlan1 5180\n"),
                Some("0 R wlan1 5180"),
            ),
            // It begins like an empty listing.
            (
                "Flags: X - disabled, R - running\nthe listing was cut short\n",
                Some("the listing was cut short"),
            ),
            ("Flags: X - disabled, R - running\n", None),
            (
                "Flags: X - disabled, \nR - running\n17:20:06 echo: system,info device changed\n",
                None,
            ),
            ("\n", None),
        ] {
            let mut device = Recorded::new()
                .with(WIRELESS, output)
                .refusing(W60G, NO_W60G);
            let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
            match says {
                None => {
                    assert_eq!(snapshot.problems, vec![], "{output}");
                    assert_eq!(snapshot.radio, Some(vec![]), "{output}");
                }
                Some(line) => {
                    assert_eq!(snapshot.radio, None, "{output}");
                    let (code, message) = problem(&snapshot);
                    assert!(
                        code == ProblemCode::Failed && message.contains(line),
                        "{message}"
                    );
                }
            }
        }
    }

    /// Every peer is there; the device calls their properties something else.
    #[tokio::test]
    async fn a_stack_whose_items_say_nothing_the_step_asks_for_is_not_an_empty_one() {
        for (other_stack, says) in [
            (
                "",
                "no row fits the model (1 row read), so nothing was stored",
            ),
            (
                "0 interface=\"wlan60-1\" mac-address=02:00:00:00:00:02\n",
                "no row of the radio stack `wireless` fits the model (1 row read), so nothing was stored",
            ),
        ] {
            let mut device = Recorded::new()
                .with(
                    WIRELESS_PEERS,
                    "0 radio=\"wlan1\" station=02:00:00:00:00:01\n",
                )
                .with(W60G_PEERS, other_stack);
            let snapshot = collect(STACKS, &mut device, &[Kind::RadioPeers]).await;
            assert_eq!(snapshot.radio_peers, None, "wlan1 has a peer");
            let (code, message) = problem(&snapshot);
            assert!(
                code == ProblemCode::Failed && message.starts_with(says),
                "{message}"
            );
        }
    }

    #[tokio::test]
    async fn a_timeout_on_an_optional_stack_is_a_failure_not_an_empty_table() {
        let (_, platform) = load(STACKS);
        assert!(platform.profile.collect[&Kind::Radio][2].optional);
        let mut device = Hanging {
            device: Recorded::new().with(WIRELESS, "0 R name=\"wlan1\" frequency=5180\n"),
            at: W60G,
        };
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        assert_eq!(
            snapshot.radio, None,
            "a table with wlan1 alone says that there is no 60 GHz radio"
        );
        let (code, message) = problem(&snapshot);
        assert_eq!(code, ProblemCode::Failed);
        assert!(
            message.starts_with("the radio stack `w60g` could not be read, so nothing was stored")
                && message.contains("no response for 30s"),
            "{message}"
        );
        assert_eq!(
            device.device.commands_run(),
            [WIRELESS, W60G],
            "nothing more is asked for a table that will not be stored"
        );
    }

    #[tokio::test]
    async fn every_stack_that_could_not_be_read_is_named() {
        let mut device = Recorded::new()
            .refusing(WIRELESS, "not enough permissions (9)")
            .refusing(W60G, "not enough permissions (9)");
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        let (code, message) = problem(&snapshot);
        assert_eq!(code, ProblemCode::Failed);
        assert!(
            message.starts_with("the radio stacks `wireless`, `w60g` could not be read"),
            "{message}"
        );
    }

    /// A device with radios of both stacks.
    fn both_stacks() -> Recorded {
        Recorded::new()
            .with(
                WIRELESS,
                "Flags: X - disabled, R - running\n 0  R name=\"wlan1\" frequency=5180\n 1  X name=\"wlan2\" frequency=5500\n",
            )
            .with(W60G, " 0  R name=\"wlan60-1\" frequency=58320\n")
            .with(
                "/interface wireless monitor wlan1 once",
                "       status: running-ap\n  noise-floor: -104dBm\n",
            )
            .with(
                "/interface wireless monitor wlan2 once",
                "       status: disabled\n  noise-floor: -99dBm\n",
            )
            .with(
                "/interface w60g monitor wlan60-1 once",
                "  status: connected\n  noise-floor: -70dBm\n",
            )
    }

    #[tokio::test]
    async fn a_step_per_row_runs_once_for_each_radio_of_its_stack_and_no_other() {
        let mut device = both_stacks();
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(
            radios(&snapshot)
                .iter()
                .map(|radio| (
                    radio.interface.as_str(),
                    radio.stack.as_str(),
                    radio.state.as_deref(),
                    radio.noise_floor_dbm,
                ))
                .collect::<Vec<_>>(),
            vec![
                ("wlan1", "wireless", Some("running-ap"), Some(-104)),
                ("wlan2", "wireless", Some("disabled"), Some(-99)),
                ("wlan60-1", "w60g", Some("connected"), None),
            ]
        );
        assert_eq!(
            device.commands_run(),
            [
                WIRELESS,
                W60G,
                "/interface wireless monitor wlan1 once",
                "/interface wireless monitor wlan2 once",
                "/interface w60g monitor wlan60-1 once",
            ]
        );
        assert_eq!(
            snapshot
                .steps
                .iter()
                .map(|step| (step.command.as_str(), step.ok, step.rows))
                .collect::<Vec<_>>(),
            device
                .commands_run()
                .iter()
                .zip([2, 1, 1, 1, 1])
                .map(|(command, rows)| (command.as_str(), true, rows))
                .collect::<Vec<_>>(),
            "one line in the report for each command sent"
        );
    }

    #[tokio::test]
    async fn a_step_per_row_is_run_only_for_the_radios_its_condition_picks() {
        let yaml = with("      per: row\n", "      per: row\n      for: enabled\n");
        let mut device = both_stacks();
        let snapshot = collect(&yaml, &mut device, &[Kind::Radio]).await;
        assert_eq!(snapshot.problems, vec![], "wlan2 was not meant to be asked");
        assert_eq!(
            radios(&snapshot)
                .iter()
                .map(|radio| (radio.interface.as_str(), radio.noise_floor_dbm))
                .collect::<Vec<_>>(),
            vec![("wlan1", Some(-104)), ("wlan2", None), ("wlan60-1", None)]
        );
        assert!(
            !device
                .commands_run()
                .contains(&"/interface wireless monitor wlan2 once".to_string())
        );
    }

    /// A condition nobody could work out picks nobody, and says so.
    #[tokio::test]
    async fn a_radio_the_condition_cannot_be_worked_out_for_is_named() {
        let yaml = with(
            "      per: row\n",
            "      per: row\n      for: frequency_mhz + 1 > 5000\n",
        );
        let mut device = both_stacks();
        let snapshot = collect(&yaml, &mut device, &[Kind::Radio]).await;
        assert_eq!(radios(&snapshot).len(), 3);
        let (code, message) = problem(&snapshot);
        assert!(
            code == ProblemCode::Partial
                && message.starts_with("2 radios were listed and not asked for more")
                && message.contains("\"wlan1\": for: "),
            "{message}"
        );
        assert!(
            !device
                .commands_run()
                .iter()
                .any(|command| command.contains("wireless monitor")),
            "{:?}",
            device.commands_run()
        );
    }

    #[tokio::test]
    async fn a_step_per_row_knows_what_the_one_before_it_read() {
        let yaml = with(
            "    - command: /interface w60g print detail",
            r"    - command: /interface wireless registration-table print count {interface}
      stack: wireless
      per: row
      for: state == 'running-ap'
      merge_on: interface
      parser: colon
      map: {peers: clients}
    - command: /interface w60g print detail",
        );
        let mut device = both_stacks().with(
            "/interface wireless registration-table print count wlan1",
            "clients: 3\n",
        );
        let snapshot = collect(&yaml, &mut device, &[Kind::Radio]).await;
        assert_eq!(snapshot.problems, vec![], "only wlan1 is running");
        assert_eq!(
            radios(&snapshot)
                .iter()
                .map(|radio| radio.peers)
                .collect::<Vec<_>>(),
            vec![Some(3), None, None]
        );
    }

    /// In the profile, wlan1 is asked for more before `w60g` is listed.
    #[tokio::test]
    async fn a_radio_that_does_not_answer_costs_no_other_stack_its_listing() {
        let mut device = Hanging {
            device: both_stacks(),
            at: "/interface wireless monitor wlan1 once",
        };
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        assert_eq!(
            radios(&snapshot)
                .iter()
                .map(|radio| (radio.interface.as_str(), radio.state.as_deref()))
                .collect::<Vec<_>>(),
            vec![("wlan1", None), ("wlan2", None), ("wlan60-1", None)]
        );
        let (code, message) = problem(&snapshot);
        assert!(
            code == ProblemCode::Partial
                && message.starts_with("3 steps failed, so what they would have added is missing: `/interface wireless monitor wlan1 once`: no response for 30s"),
            "{message}"
        );
    }

    /// The peers are read by one command, which would have come after it.
    #[tokio::test]
    async fn a_radio_that_does_not_answer_costs_no_other_kind_its_listing() {
        let mut device = Hanging {
            device: both_stacks()
                .with(
                    WIRELESS_PEERS,
                    "0 interface=\"wlan1\" mac-address=02:00:00:00:00:01\n",
                )
                .with(W60G_PEERS, ""),
            at: "/interface wireless monitor wlan1 once",
        };
        let kinds = [Kind::Radio, Kind::RadioPeers];
        let snapshot = collect(STACKS, &mut device, &kinds).await;
        assert_eq!(radios(&snapshot).len(), 3);
        assert_eq!(snapshot.radio_peers.as_ref().map(Vec::len), Some(1));
        let (code, message) = problem(&snapshot);
        assert!(
            code == ProblemCode::Partial && message.starts_with("3 steps failed"),
            "{message}"
        );
    }

    /// `cli.errors` cannot know every way a device says no, and a figure that
    /// is missing without a word reads as one the platform does not have.
    #[tokio::test]
    async fn a_radio_whose_command_gives_nothing_is_a_gap_that_is_named() {
        const MONITOR: &str = "/interface wireless monitor wlan1 once";
        for (answer, says) in [
            ("\n", "printed nothing"),
            (
                "\n  failure: no such item\n\n",
                "printed nothing the step reads; it begins `failure: no such item`",
            ),
            (
                "wlan1 is busy\ntry again later\n",
                "printed nothing the step reads; it begins `wlan1 is busy`",
            ),
        ] {
            let mut device = both_stacks().with(MONITOR, answer);
            let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
            assert_eq!(radios(&snapshot)[0].state, None);
            assert_eq!(radios(&snapshot)[1].state.as_deref(), Some("disabled"));
            let (code, message) = problem(&snapshot);
            assert_eq!(code, ProblemCode::Partial);
            assert_eq!(message, format!("1 step added nothing: `{MONITOR}` {says}"));
            // A step that may fail may find nothing.
            let optional = with("      per: row\n", "      per: row\n      optional: true\n");
            let mut device = both_stacks().with(MONITOR, answer);
            let snapshot = collect(&optional, &mut device, &[Kind::Radio]).await;
            assert_eq!(snapshot.problems, vec![], "{answer:?}");
        }
        // Passed on as it was parsed, a refusal is a row too, and still says
        // nothing of the radio.
        let whole = with(
            "      map: {state: status, noise_floor_dbm: \"noise_floor | replace('dBm', '')\"}\n",
            "",
        );
        let mut device = both_stacks().with(MONITOR, "failure: no such item\n");
        let snapshot = collect(&whole, &mut device, &[Kind::Radio]).await;
        let (code, message) = problem(&snapshot);
        assert_eq!(code, ProblemCode::Partial);
        assert!(
            message.contains(&format!("`{MONITOR}` printed nothing the step reads")),
            "{message}"
        );
        // What could not be worked out was there, and is a problem by itself.
        let broken = with("map: {state: status,", "map: {state: status + 1,");
        let mut device = both_stacks().with(MONITOR, "status: running-ap\n");
        let snapshot = collect(&broken, &mut device, &[Kind::Radio]).await;
        let (code, message) = problem(&snapshot);
        assert!(
            code == ProblemCode::Partial
                && message.starts_with("2 field values could not be computed"),
            "{message}"
        );
        // What `when` leaves out was read.
        let when = with(
            "      per: row\n",
            "      per: row\n      when: status != 'disabled'\n",
        );
        let snapshot = collect(&when, &mut both_stacks(), &[Kind::Radio]).await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(radios(&snapshot)[1].state, None);
    }

    /// How many commands it is sent is not for the device to say.
    #[tokio::test]
    async fn a_device_that_lists_radios_without_end_is_asked_about_so_many() {
        let listed = 1_200;
        let mut device = both_stacks().with(
            WIRELESS,
            &(0..listed)
                .map(|number| format!("{number} R name=\"wlan{number}\" frequency=5180\n"))
                .collect::<String>(),
        );
        for number in 0..listed {
            device = device.with(
                &format!("/interface wireless monitor wlan{number} once"),
                "status: running-ap\n",
            );
        }
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        assert_eq!(radios(&snapshot).len(), listed + 1, "every one is listed");
        let asked = radios(&snapshot)
            .iter()
            .filter(|radio| radio.stack == "wireless" && radio.state.is_some());
        assert_eq!(asked.count(), 1_000);
        // The listings, the thousand, and the radio of the other stack.
        assert_eq!(device.commands_run().len(), 2 + 1_000 + 1);
        let (code, message) = problem(&snapshot);
        assert_eq!(
            (code, message),
            (
                ProblemCode::Partial,
                "`/interface wireless monitor {interface} once` is run for no more than 1000 radios in one collection, and there are 1200: what it gives of the others is missing"
            )
        );
    }

    #[tokio::test]
    async fn a_radio_whose_name_is_not_a_plain_word_is_listed_and_not_monitored() {
        let mut device = both_stacks().with(
            WIRELESS,
            "0 R name=\"wlan1\" frequency=5180\n1 R name=\"tower A\" frequency=5500\n2 R name=\"b once; /system reboot\" frequency=5520\n3 R name=\"wlan1\u{0645}\" frequency=5540\n",
        );
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        assert_eq!(
            radios(&snapshot)
                .iter()
                .map(|radio| (
                    radio.interface.as_str(),
                    radio.frequency_mhz,
                    radio.noise_floor_dbm
                ))
                .collect::<Vec<_>>(),
            vec![
                ("wlan1", Some(5180), Some(-104)),
                ("tower A", Some(5500), None),
                ("b once; /system reboot", Some(5520), None),
                ("wlan1\u{0645}", Some(5540), None),
                ("wlan60-1", Some(58320), None),
            ]
        );
        assert_eq!(
            device.commands_run(),
            [
                WIRELESS,
                W60G,
                "/interface wireless monitor wlan1 once",
                "/interface w60g monitor wlan60-1 once",
            ]
        );
        let (code, message) = problem(&snapshot);
        assert_eq!(code, ProblemCode::Partial);
        assert!(
            message.starts_with("3 radios were listed and not asked for more")
                && message.contains("\"tower A\": its name does not match `[A-Za-z0-9._-]+`")
                && message.contains("\"b once; /system reboot\": its name does not match")
                && message.contains("\"wlan1\u{0645}\": its name has letters beyond ASCII"),
            "{message}"
        );
        let refused: Vec<_> = snapshot.steps.iter().filter(|step| !step.ok).collect();
        assert_eq!(refused.len(), 3, "{refused:#?}");
        for step in refused {
            assert_eq!(step.command, "/interface wireless monitor {interface} once");
        }
    }

    #[tokio::test]
    async fn a_rendered_command_is_classified_not_its_template() {
        // `scan` is a plain word, and `monitor scan` is this platform's survey.
        let mut device = both_stacks()
            .with(
                WIRELESS,
                "0 R name=\"wlan1\" frequency=5180\n1 R name=\"scan\" frequency=5500\n",
            )
            .with(
                "/interface wireless monitor scan once",
                "  status: off the air\n",
            );
        let snapshot = collect(STACKS, &mut device, &[Kind::Radio]).await;
        assert_eq!(
            device.commands_run(),
            [
                WIRELESS,
                W60G,
                "/interface wireless monitor wlan1 once",
                "/interface w60g monitor wlan60-1 once",
            ]
        );
        assert_eq!(radios(&snapshot)[1].state, None);
        let (code, message) = problem(&snapshot);
        assert!(
            code == ProblemCode::Partial
                && message.starts_with("1 radio was listed and not asked for more")
                && message.contains("\"scan\": with its name in it the command is not a read")
                && message.contains("takes the radio off the air"),
            "{message}"
        );
    }

    #[tokio::test]
    async fn a_refused_proplist_fails_the_read_and_does_not_fall_back() {
        // What a careless profile would try next: everything, secrets and all.
        const EVERYTHING: &str = "/interface wireless print detail";
        let yaml = with(
            "    - command: /interface wireless monitor",
            "    - command: /interface wireless print detail\n      stack: wireless\n      parser: kv\n      map: {interface: name, role: \"'master'\"}\n    - command: /interface wireless monitor",
        );
        let mut device = both_stacks()
            .refusing(WIRELESS, "expected end of command (line 1 column 34)")
            .with(
                EVERYTHING,
                "0 R name=\"wlan1\" passphrase=\"correct-horse-battery\"\n",
            );
        let snapshot = collect(&yaml, &mut device, &[Kind::Radio]).await;
        assert_eq!(snapshot.radio, None);
        assert_eq!(
            device.commands_run(),
            [WIRELESS, W60G],
            "the restricted listing is not repeated without its restriction"
        );
        let (code, message) = problem(&snapshot);
        assert!(
            code == ProblemCode::Failed
                && message.starts_with("the radio stack `wireless` could not be read")
                && message.contains("expected end of command"),
            "{message}"
        );
        let step = snapshot
            .steps
            .iter()
            .find(|step| step.command == EVERYTHING)
            .unwrap();
        assert_eq!(
            (step.ok, step.error.as_deref()),
            (
                false,
                Some("not run: the `wireless` stack could not be read")
            )
        );
    }

    /// Everything a read says about itself when the wireless listing gives
    /// this output, or is refused with this line.
    async fn said(yaml: &str, listing: Result<String, String>) -> String {
        let device = both_stacks();
        let mut device = match &listing {
            Ok(output) => device.with(WIRELESS, output),
            Err(refusal) => device.refusing(WIRELESS, refusal),
        };
        let snapshot = collect(yaml, &mut device, &[Kind::Radio]).await;
        assert!(!snapshot.problems.is_empty(), "{listing:?}");
        serde_json::to_string(&(&snapshot.problems, &snapshot.steps)).unwrap()
    }

    /// The listing's passphrase goes into a field of the model, and the row
    /// lacks its role: it is dropped, and quoted with what it has.
    fn dropping_the_row() -> String {
        with(
            "map: {interface: name, role: \"'master'\",",
            "map: {interface: name, mode: ssid, ssid: passphrase, role: role,",
        )
    }

    #[tokio::test]
    async fn a_secret_a_radio_listing_prints_reaches_no_step_error_or_problem() {
        let secret = "correct-horse-battery";
        let dropped = dropping_the_row();
        for (yaml, listing) in [
            // A listing in a form the parser does not read, and an answer that
            // is no listing: the step quotes the line.
            (
                STACKS,
                Ok(format!("0 R wlan1 5180 passphrase=\"{secret}\"\n")),
            ),
            (STACKS, Ok(format!("no property passphrase={secret}\n"))),
            // The device's refusal, which repeats what it stumbled on.
            (
                STACKS,
                Err(format!("expected end of command passphrase=\"{secret}\"")),
            ),
            (
                &dropped,
                Ok(format!("0 R name=\"wlan1\" passphrase=\"{secret}\"\n")),
            ),
        ] {
            let said = said(yaml, listing).await;
            assert!(
                !said.contains(secret) && said.contains("********"),
                "{said}"
            );
        }
    }

    #[tokio::test]
    async fn no_half_of_a_secret_is_left_where_a_message_is_cut() {
        let secret = "correct-horse-battery";
        let dropped = dropping_the_row();
        // The limit falls before, in and after the secret.
        let mut listings = Vec::new();
        for length in 225..275 {
            let long = "x".repeat(length);
            listings.push((
                dropped.as_str(),
                format!("0 R name=\"wlan1\" ssid=\"{long}\" passphrase=\"{secret}\"\n"),
            ));
        }
        for length in (1_700..1_950).step_by(5) {
            let long = "x".repeat(length);
            listings.push((STACKS, format!("no property {long} passphrase={secret}\n")));
        }
        for (yaml, listing) in listings {
            let said = said(yaml, Ok(listing)).await;
            assert!(!said.contains("corr"), "{said}");
        }
    }
}
