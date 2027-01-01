//! What a `radio:` section must satisfy to load: everything about it that can
//! be wrong without a device. A mistake found here is a sentence in an editor;
//! the same mistake found later is a plan that cannot be made, or a tower that
//! somebody drives to.

use std::collections::BTreeSet;

use indexmap::IndexMap;
use regex::Regex;
use regex_syntax::hir::{Class, Hir, HirKind};

use super::operation::{self, Shape};
use super::schema::*;
use super::{INTERFACE, SAMPLES, admits, find_word, literal, names_in, whole};
use crate::expr::Expressions;
use crate::guard;
use crate::instant::{DATE, TIME, TOKENS};
use crate::model::{Kind, RadioRole};
use crate::policy::{Classification, CommandClass, Policy};
use crate::profile::{self, Origin, Parser, Profile, field_list, first_line};
use crate::typed::Typing;

/// What a survey may measure: the kinds of rows the drivers have.
const MEASURES: [&str; 1] = ["networks"];

/// The operations a stack can have beside its surveys, whose ids may be none
/// of them. `guard` is the one that belongs to no stack.
const OPERATIONS: [&str; 7] = [
    "allowed",
    "effective_scan_list",
    "set_channel",
    "set_scan",
    "config_check",
    "single_peer",
    "guard",
];

/// What a plan refuses by. A stack whose channel or scan list is changed
/// requires every one of them, so that one nobody read stops the change.
const NEEDED_TO_WRITE: [&str; 9] = [
    "mode",
    "country",
    "regulatory_mode",
    "configured_frequency",
    "configured_width",
    "managed_by",
    "auto_channel",
    "virtual_of",
    "default_name",
];

/// The name of a guard, as the change engine writes it.
const GUARD_NAME: &str = "nocturne-guard-abcdefghijklmn27";
/// The same, and one of a change that arms two.
const GUARD_NAMES: [&str; 2] = [GUARD_NAME, "nocturne-guard-abcdefghijklmn27-1"];

/// How many commands a template is judged as, at most. Each name in it has a
/// handful of samples, and together they multiply.
const MOST_FILLED: usize = 216;

/// Words that take a radio off the air, or its link down, on one platform or
/// another. Several of them look like a look: `align monitor`, `snooper`.
const OFF_THE_AIR: [&str; 9] = [
    "scan",
    "snooper",
    "sniffer",
    "spectral",
    "freq-usage",
    "frequency-monitor",
    "align",
    "bandwidth-test",
    "flood-ping",
];

/// What is allowed and is likely a mistake. None of it keeps a profile from
/// loading, and each names its place.
pub(crate) fn warnings(profile: &Profile, policy: &Policy) -> Vec<String> {
    let mut warnings = Vec::new();
    for (name, stack) in &profile.radio.stacks {
        for (value, pattern) in &stack.values {
            if !samples(value).iter().any(|sample| admits(pattern, sample)) {
                warnings.push(format!(
                    "radio.stacks.{name}.values.{value}: `{pattern}` admits none of the values commands are tried with when a profile is loaded ({}), so a command with `{{{value}}}` in it was not judged; it is judged when it is sent",
                    samples(value).join(", ")
                ));
            }
        }
    }
    let collects = [Kind::Radio, Kind::RadioPeers].iter().any(|kind| {
        let steps = profile.collect.get(kind);
        steps.is_some_and(|steps| !steps.is_empty())
    });
    if !collects {
        return warnings;
    }
    if profile.policy.disruptive.is_empty() {
        warnings.push(
            "policy.disruptive: it is empty and the profile reads radios: nothing here says which commands take a radio off the air, so one that does is refused only as long as no `policy.read_only` pattern covers it"
                .into(),
        );
    }
    for word in OFF_THE_AIR {
        if let Some(command) = taken_for_a_read(profile, policy, word) {
            warnings.push(format!(
                "policy.read_only: `{command}` passes for a read, and `{word}` is a word of commands that take a radio off the air or its link down; put it under `policy.disruptive`, which is asked first"
            ));
        }
    }
    warnings
}

/// A command with this word that the policy takes for a read: the word in a
/// radio menu the profile reads, or in a pattern of `read_only` that names it.
fn taken_for_a_read(profile: &Profile, policy: &Policy, word: &str) -> Option<String> {
    let stacks = &profile.radio.stacks;
    let steps = [Kind::Radio, Kind::RadioPeers]
        .iter()
        .filter_map(|kind| profile.collect.get(kind))
        .flatten();
    let in_a_menu = steps
        .filter_map(|step| {
            let stack = step
                .stack
                .as_deref()
                .filter(|name| stacks.contains_key(*name))?;
            let menu = find_word(&step.command, stack).into_iter().next()?;
            Some(format!("{} {word}", step.command[..menu.end].trim()))
        })
        // `show radio scan` shows what a scan found.
        .filter(|command| !Policy::generic().is_read_only(command))
        .find(|command| policy.is_read_only(command));
    let names = |patterns: &[String]| {
        patterns
            .iter()
            .any(|pattern| !find_word(&literal(pattern), word).is_empty())
    };
    let by_name = || {
        let stricter = names(&profile.policy.disruptive) || names(&profile.policy.dangerous);
        (names(&profile.policy.read_only) && !stricter).then(|| format!("… {word}"))
    };
    in_a_menu.or_else(by_name)
}

/// Everything about the section that can be wrong without a device. `policy`
/// is `None` when the profile's own does not compile, which is said elsewhere.
pub(crate) fn check_section(
    problems: &mut Vec<String>,
    profile: &Profile,
    policy: Option<&Policy>,
    origin: Origin,
    expressions: &Expressions,
) {
    let spec = &profile.radio;
    if spec.simulated && origin == Origin::User {
        problems.push(
            "radio.simulated: only a built-in profile can say that its radios are the simulator's; leave it out"
                .into(),
        );
    }
    for (name, stack) in &spec.stacks {
        Stack {
            at: format!("radio.stacks.{name}"),
            stack,
            profile,
            policy,
            expressions,
            problems,
        }
        .check(name);
    }
    check_reach(problems, &spec.reach);
    if let Some(guard) = &spec.guard {
        Guard {
            guard,
            policy,
            typing: &profile.cli.typing,
            problems,
        }
        .check();
    }
}

fn check_reach(problems: &mut Vec<String>, reach: &Reach) {
    let lists = [
        ("wired", &reach.wired),
        ("bridges", &reach.bridges),
        ("vlans", &reach.vlans),
        ("bonds", &reach.bonds),
    ];
    let mut seen: IndexMap<&str, &str> = IndexMap::new();
    for (list, kinds) in lists {
        for kind in kinds {
            let problem = if kind.trim().is_empty() {
                "a kind of interface has a name"
            } else if let Some(other) = seen.insert(kind, list) {
                problems.push(format!(
                    "radio.reach.{list}: `{kind}` is in `{other}` already; an interface is judged in one way"
                ));
                continue;
            } else {
                continue;
            };
            problems.push(format!("radio.reach.{list}: {problem}"));
        }
    }
}

/// One stack being checked, with what it is checked against.
struct Stack<'a> {
    /// Where it stands in the profile.
    at: String,
    stack: &'a RadioStack,
    profile: &'a Profile,
    policy: Option<&'a Policy>,
    expressions: &'a Expressions,
    problems: &'a mut Vec<String>,
}

impl Stack<'_> {
    fn problem(&mut self, key: &str, text: impl std::fmt::Display) {
        self.problems.push(format!("{}.{key}: {text}", self.at));
    }

    fn check(mut self, name: &str) {
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        {
            self.problems.push(format!(
                "{}: call a stack by the one word its menu has on the device (letters, digits, `-` and `_`)",
                self.at
            ));
        }
        let stack = self.stack;
        for (value, pattern) in &stack.values {
            let key = format!("values.{value}");
            if let Err(err) = whole(pattern) {
                self.problem(&key, not_a_pattern(pattern, &err));
            }
            if value != "control_mhz" && !Kind::Radio.empty_row().contains_key(value) {
                self.problem(
                    &key,
                    "nothing gives this value: a command takes fields of the `radio` row, and `control_mhz`",
                );
            }
        }
        if let Some(since) = &stack.since {
            self.version("since", since);
        }
        self.config_lines();
        self.words();
        self.fields();
        self.operations();
        self.changes();
        self.labels();
    }

    fn version(&mut self, key: &str, since: &str) {
        let parts = since.split('.');
        if !parts
            .into_iter()
            .all(|part| !part.is_empty() && part.bytes().all(|digit| digit.is_ascii_digit()))
        {
            self.problem(
                key,
                format!("`{since}` is no version to compare with; write numbers and dots, such as \"6.35\""),
            );
        }
    }

    /// The patterns over the configuration, and the one that takes the radio's
    /// line apart.
    fn config_lines(&mut self) {
        let stack = self.stack;
        if let Some(menu) = &stack.menu {
            self.line_pattern("menu", menu);
        }
        if let Some(line) = &stack.line {
            if line.contains("{default_name}") {
                // A literal in the pattern, as it will be for a real radio.
                self.line_pattern("line", &line.replace("{default_name}", "wlan1"));
                self.declared("line", &["default_name"]);
            } else {
                self.problem(
                    "line",
                    "write `{default_name}` where the line names the radio; without it every radio of the stack would be found in the same line",
                );
            }
        }
        match &stack.line_parser {
            None => {}
            Some(Parser::Regex(pattern)) => match Regex::new(pattern) {
                Err(err) => self.problem("line_parser", not_a_pattern(pattern, &err)),
                Ok(regex) => {
                    let named: Vec<&str> = regex.capture_names().flatten().collect();
                    for group in ["key", "value"] {
                        if !named.contains(&group) {
                            self.problem(
                                "line_parser",
                                format!("the pattern has no group `{group}`; it takes one property of the radio's line, as `(?P<key>…)` and `(?P<value>…)`"),
                            );
                        }
                    }
                }
            },
            Some(_) => self.problem(
                "line_parser",
                "must be a `regex` with the groups `key` and `value`: it is applied to one line of the configuration, which no other parser reads",
            ),
        }
        for (index, pattern) in stack.never.iter().enumerate() {
            self.line_pattern(&format!("never[{index}]"), pattern);
        }
    }

    /// A pattern that is asked about single lines, and is not to match all of
    /// them.
    fn line_pattern(&mut self, key: &str, pattern: &str) {
        match Regex::new(pattern) {
            Err(err) => self.problem(key, not_a_pattern(pattern, &err)),
            Ok(regex) if regex.is_match("") => self.problem(
                key,
                format!("`{pattern}` matches an empty line, and so every line"),
            ),
            Ok(_) => {}
        }
    }

    /// The tables of the platform's words.
    fn words(&mut self) {
        let stack = self.stack;
        let mut lists: Vec<(&str, &[String])> = vec![
            ("roles.master", &stack.roles.master),
            ("roles.slave", &stack.roles.slave),
            ("unbounded_power", &stack.unbounded_power),
            ("radar_wait_states", &stack.radar_wait_states),
        ];
        if let Some(rule) = &stack.single_peer {
            lists.push(("single_peer.modes", &rule.modes));
        }
        if let Some(allowed) = &stack.allowed {
            lists.push(("allowed.indoor_only", &allowed.indoor_only));
        }
        for (key, words) in lists {
            if words.iter().any(|word| word.trim().is_empty()) {
                self.problem(key, "an empty word is never printed");
            }
        }
        for mode in &stack.roles.slave {
            if stack.roles.master.contains(mode) {
                self.problem(
                    "roles",
                    format!("`{mode}` cannot be a master's mode and a slave's"),
                );
            }
        }
        if let Some(rule) = &stack.single_peer {
            if rule.modes.is_empty() && rule.cap.is_none() {
                self.problem("single_peer", "give `modes`, a `cap`, or both");
            }
            for mode in &rule.modes {
                if stack.roles.of(mode) != RadioRole::Master {
                    self.problem(
                        "single_peer.modes",
                        format!(
                            "`{mode}` is not in `roles.master`, and only a master serves stations"
                        ),
                    );
                }
            }
            if let Some(cap) = &rule.cap {
                if crate::parse::field_name(&cap.property).is_empty() {
                    self.problem(
                        "single_peer.cap.property",
                        "name the property the listing prints",
                    );
                }
                if cap.equals == 0 {
                    self.problem(
                        "single_peer.cap.equals",
                        "a cap of 0 is no limit or no station at all; give what the device prints when it takes one station",
                    );
                }
            }
        }
        for (written, layout) in &stack.layout {
            // The control channel is one of the 20 MHz pieces of the whole, so
            // the offset goes in steps of 20 from one end to the other; or the
            // platform configures the centre itself, and there is none.
            let most = layout.width.saturating_sub(20) / 2;
            let offset = layout.offset.unsigned_abs();
            let a_piece = offset == 0 || (offset <= most && (most - offset) % 20 == 0);
            if written.trim().is_empty() {
                self.problem(
                    "layout",
                    "a width as the configuration writes it is not empty",
                );
            } else if layout.width == 0 || !a_piece {
                self.problem(
                    &format!("layout.{written}"),
                    format!(
                        "no channel {} MHz wide has its centre {} MHz from its control frequency",
                        layout.width, layout.offset
                    ),
                );
            }
        }
        if let Some(list) = &stack.scan_list {
            if list.split.is_empty() {
                self.problem("scan_list.split", "say what stands between two entries");
            }
            if let Err(err) = whole(&list.number) {
                self.problem("scan_list.number", not_a_pattern(&list.number, &err));
            } else if admits(&list.number, "default") || !admits(&list.number, "5180") {
                self.problem(
                    "scan_list.number",
                    format!(
                        "`{}` must match a frequency in MHz (`5180`) and no word (`default`)",
                        list.number
                    ),
                );
            }
        }
        if let Some(timing) = &stack.timing {
            for (key, seconds) in [
                ("timing.follow_estimate_s", timing.follow_estimate_s),
                ("timing.management_return_s", timing.management_return_s),
            ] {
                if seconds == 0 {
                    self.problem(key, "give the estimate in seconds");
                }
            }
        }
    }

    /// What is said about fields of the row: the lists of them, and the rules
    /// over them.
    fn fields(&mut self) {
        let stack = self.stack;
        let model = Kind::Radio.empty_row();
        for (key, fields) in [
            ("requires", &stack.requires),
            ("config_fields", &stack.config_fields),
        ] {
            for (index, field) in fields.iter().enumerate() {
                if !model.contains_key(field) {
                    self.problem(
                        key,
                        format!(
                            "`{field}` is not a field of `radio` rows ({})",
                            field_list(&model)
                        ),
                    );
                } else if fields[..index].contains(field) {
                    self.problem(key, format!("`{field}` is listed twice"));
                }
            }
        }
        for (index, rule) in stack.refuse.iter().enumerate() {
            let when = format!("refuse[{index}].when");
            if let Err(err) = self.expressions.check(&rule.when) {
                self.problem(&when, err);
                continue;
            }
            // What a device prints for nothing is handed to the rule as
            // nothing, so a rule that looks for the word is never right.
            let lower = rule.when.to_ascii_lowercase();
            if ["'none'", "\"none\""]
                .iter()
                .any(|word| lower.contains(word))
            {
                self.problem(
                    &when,
                    "a device's `none` is read as a \"no\" already: write `managed_by` for a radio that is managed, and `not managed_by` for one that is not",
                );
            }
            let tested = self.expressions.names(&rule.when);
            if tested.is_empty() {
                self.problem(
                    &when,
                    "the rule tests no field of the radio, so it says the same of every one",
                );
            }
            // A field nobody read is empty, and an empty one reads as "no": the
            // rule would let through the radio it is there to stop.
            for field in &tested {
                if !stack.requires.contains(field) {
                    self.problem(
                        &when,
                        format!("`{field}` is not in `requires`, so a radio of which it was not read would pass the rule"),
                    );
                }
            }
            let why = format!("refuse[{index}].why");
            if rule.why.trim().is_empty() {
                self.problem(&why, "say why, in words a person reads");
            }
            for field in names_in(&rule.why) {
                if !stack.requires.iter().any(|required| required == field) {
                    self.problem(
                        &why,
                        format!(
                            "`{{{field}}}` is not in `requires`, so it may have no value to show"
                        ),
                    );
                }
            }
        }
    }

    /// The reads an operation makes, and the surveys.
    fn operations(&mut self) {
        let stack = self.stack;
        if let Some(allowed) = &stack.allowed {
            self.read("allowed", &allowed.steps, &operation::allowed());
        }
        if let Some(read) = &stack.effective_scan_list {
            self.read("effective_scan_list", &read.steps, &operation::scan_entry());
        }
        for (index, survey) in stack.survey.iter().enumerate() {
            let at = format!("survey[{index}]");
            let a_word = !survey.id.is_empty()
                && survey
                    .id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'));
            if !a_word {
                self.problem(
                    &format!("{at}.id"),
                    "give the survey a name of letters, digits, `-` and `_`",
                );
            } else if OPERATIONS.contains(&survey.id.as_str())
                || stack.survey[..index]
                    .iter()
                    .any(|before| before.id == survey.id)
            {
                self.problem(
                    &format!("{at}.id"),
                    format!("another operation is called `{}` already", survey.id),
                );
            }
            if !MEASURES.contains(&survey.measures.as_str()) {
                self.problem(
                    &format!("{at}.measures"),
                    format!(
                        "there are no rows for a survey that measures `{}`; there are for {}",
                        survey.measures,
                        MEASURES.map(|kind| format!("`{kind}`")).join(", ")
                    ),
                );
            }
            if survey.max_s == 0 {
                self.problem(
                    &format!("{at}.max_s"),
                    "say how long it may take, in seconds: the radio is off the air until it ends",
                );
            }
            if let Some(since) = &survey.since {
                self.version(&format!("{at}.since"), since);
            }
            self.command(&at, &survey.command, CommandClass::Disruptive);
            self.names_its_radio(&format!("{at}.command"), &survey.command);
            self.parse(&at, &survey.parser, &survey.command, &survey.map);
            self.map(&at, &survey.map, &operation::heard(), true);
        }
    }

    /// The steps of a read that an operation makes.
    fn read(&mut self, operation: &str, steps: &[OperationStep], row: &Shape) {
        if steps.is_empty() {
            self.problem(
                &format!("{operation}.steps"),
                "say which command gives it; without one leave the operation out",
            );
        }
        for (index, step) in steps.iter().enumerate() {
            let at = format!("{operation}.steps[{index}]");
            self.command(&at, &step.command, CommandClass::ReadOnly);
            if index == 0 {
                self.names_its_radio(&format!("{at}.command"), &step.command);
            }
            self.parse(&at, &step.parser, &step.command, &step.map);
            self.map(&at, &step.map, row, index == 0);
            match &step.merge_on {
                Some(_) if index == 0 => self.problem(
                    &format!("{at}.merge_on"),
                    "there are no rows before the first step to merge into",
                ),
                None if index > 0 => self.problem(
                    &format!("{at}.merge_on"),
                    "say on which field its rows are merged into those of the steps before",
                ),
                Some(key) if !step.map.contains_key(key) => self.problem(
                    &format!("{at}.merge_on"),
                    format!("`{key}` is not one of this step's mapped fields"),
                ),
                _ => {}
            }
        }
    }

    fn parse(&mut self, at: &str, parser: &Parser, command: &str, map: &IndexMap<String, String>) {
        let at = format!("{}.{at}", self.at);
        profile::check_parser(self.problems, &at, parser, command.trim(), self.profile);
        // A list with a line missing is no list, so a parser must be able to
        // say that it did not understand one.
        let silent = match parser {
            Parser::Ntc(_) | Parser::Raw => true,
            Parser::Textfsm(template) => !template.contains("-> Error"),
            Parser::Regex(_) | Parser::Kv | Parser::Colon | Parser::Json(_) => false,
        };
        if silent {
            self.problems.push(format!(
                "{at}.parser: it would pass over a line it does not know, and a list with a line missing looks like a whole one; use `regex`, `kv`, `colon`, `json`, or a `textfsm` template that ends in `^. -> Error`"
            ));
        }
        for (field, expression) in map {
            if let Err(err) = self.expressions.check(expression) {
                self.problems.push(format!("{at}.map.{field}: {err}"));
            }
        }
    }

    /// Every field that is mapped is one of the row's, and what makes it a row
    /// is among them where the step makes rows.
    fn map(&mut self, at: &str, map: &IndexMap<String, String>, row: &Shape, makes_rows: bool) {
        for field in map.keys() {
            if !row.fields.contains_key(field) {
                self.problem(
                    &format!("{at}.map.{field}"),
                    format!(
                        "the rows of this operation have no field `{field}`; they have {}",
                        field_list(&row.fields)
                    ),
                );
            }
        }
        for field in row.needs.iter().filter(|_| makes_rows) {
            if !map.contains_key(*field) {
                self.problem(
                    &format!("{at}.map"),
                    format!("give `{field}`: a row without it says nothing"),
                );
            }
        }
    }

    /// The command of a read or of a survey: what is put into it is declared
    /// and is the radio's own, and it is of the class its use needs.
    fn command(&mut self, at: &str, command: &str, class: CommandClass) {
        let key = format!("{at}.command");
        let command = command.trim();
        if command.is_empty() {
            self.problem(&key, "must not be empty");
            return;
        }
        let names = names_in(command);
        self.declared(&key, &names);
        self.quoted(&key, command);
        self.typed(&key, command);
        for name in names {
            if name == "control_mhz" {
                self.problem(
                    &key,
                    "`{control_mhz}` is the channel a change moves to; a read and a survey are asked about the radio as it is",
                );
            }
        }
        let Some(verdict) = self.verdict(command) else {
            return;
        };
        if verdict.class == class {
            return;
        }
        let text = match (class, verdict.class) {
            (CommandClass::ReadOnly, CommandClass::Change) => format!(
                "it is sent as a read, and {}; add a `policy.read_only` pattern that covers it",
                verdict.reason
            ),
            (CommandClass::ReadOnly, _) => {
                format!("it is sent as a read, and {}", verdict.reason)
            }
            (_, CommandClass::Dangerous) => {
                format!("no survey is sent that is dangerous: {}", verdict.reason)
            }
            // A survey that passes for a read could be run by anything that
            // reads, unattended.
            _ => format!(
                "a survey takes the radio off the air, and the policy does not say so of `{command}`; add a `policy.disruptive` pattern that covers it"
            ),
        };
        self.problem(&key, text);
    }

    /// A line the console of this platform would not take as it stands is
    /// refused on every radio. What the values add is asked when it is sent.
    fn typed(&mut self, key: &str, line: &str) {
        let typing = &self.profile.cli.typing;
        if let Err(problem) = typing.check(line, false) {
            self.problem(key, problem.sentence("the console `cli.typing` describes"));
        }
    }

    /// The mildest verdict a command gets with values the stack admits, as in
    /// [`super::judge`]. `None` when none of the samples is admitted.
    fn verdict(&self, command: &str) -> Option<Classification> {
        let policy = self.policy?;
        filled(command, &self.stack.values)
            .iter()
            .map(|command| policy.classify(command))
            .min_by_key(|verdict| verdict.class)
    }

    /// Every value put into a command has a pattern it must match.
    fn declared(&mut self, key: &str, names: &[&str]) {
        for name in names.iter().collect::<BTreeSet<_>>() {
            if !self.stack.values.contains_key(*name) {
                let at = &self.at;
                let text = format!(
                    "`{{{name}}}` needs the pattern its value must match before it is put into a command: declare it in `{at}.values.{name}`"
                );
                self.problem(key, text);
            }
        }
    }

    fn quoted(&mut self, key: &str, command: &str) {
        for text in more_than_a_value(command, &self.stack.values) {
            self.problem(key, text);
        }
    }

    fn names_its_radio(&mut self, key: &str, command: &str) {
        let names = names_in(command);
        if !command.trim().is_empty()
            && !names.contains(&INTERFACE)
            && !names.contains(&"default_name")
        {
            self.problem(
                key,
                "it does not say which radio: write `{interface}` or `{default_name}` where the name goes",
            );
        }
    }

    /// The lines that change a radio, and what a change cannot do without.
    fn changes(&mut self) {
        let stack = self.stack;
        let Some(changes) = &stack.change else {
            return;
        };
        if stack.owner == Owner::Both {
            self.problem(
                "change",
                "with `owner: both` each end is configured with the frequency, and such a pair is only read",
            );
        }
        let operations = [
            ("set_channel", "control_mhz", &changes.set_channel),
            ("set_scan", "scan_list", &changes.set_scan),
        ];
        if operations.iter().all(|(_, _, change)| change.is_none()) {
            self.problem("change", "give `set_channel`, `set_scan`, or both");
        }
        for (operation, value, change) in operations {
            let Some(change) = change else { continue };
            let at = format!("change.{operation}");
            if change.keys.is_empty() || change.keys.iter().any(|key| key.trim().is_empty()) {
                self.problem(
                    &format!("{at}.keys"),
                    "name the properties of the radio's line that the operation alters: any other that differs afterwards is a fault",
                );
            }
            if !change
                .lines
                .iter()
                .any(|line| names_in(line).contains(&value))
            {
                self.problem(
                    &format!("{at}.lines"),
                    format!("none of them holds `{{{value}}}`, which is what the operation sets"),
                );
            }
            for (index, line) in change.lines.iter().enumerate() {
                self.change_line(&format!("{at}.lines[{index}]"), line, value);
            }
        }
        self.needed(changes);
    }

    fn change_line(&mut self, key: &str, line: &str, value: &str) {
        let line = line.trim();
        if line.is_empty() {
            self.problem(key, "must not be empty");
            return;
        }
        let names = names_in(line);
        self.declared(key, &names);
        self.quoted(key, line);
        self.typed(key, line);
        self.names_its_radio(key, line);
        for name in &names {
            if ![INTERFACE, "default_name", value].contains(name) {
                self.problem(
                    key,
                    format!("`{{{name}}}` is not this operation's to set; it takes `{{interface}}`, `{{default_name}}` and `{{{value}}}`"),
                );
            }
        }
        // A line that changes something is a change whatever the names in it
        // are, so a pattern that admits none of the samples is no excuse.
        let sent = filled(line, &self.stack.values)
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                fill(line, |name| {
                    samples(name).first().map(|first| first.to_string())
                })
            });
        if let Some(verdict) = self.policy.map(|policy| policy.classify(&sent))
            && verdict.class != CommandClass::Change
        {
            let text = match verdict.class {
                CommandClass::ReadOnly => format!(
                    "the policy takes `{sent}` for a read, so anything that reads could send it; `policy.read_only` must not cover it"
                ),
                _ => format!("no change may hold it: {}", verdict.reason),
            };
            self.problem(key, text);
        }
        if let Some(pattern) = self.stack.forbidden(&sent).map(str::to_string) {
            self.problem(key, format!("`{sent}` matches `{pattern}`, which the stack's own `never` keeps out of every line"));
        }
    }

    /// A change is planned, watched and undone by what the rest of the section
    /// says. Where a piece of that is missing the change would be refused on
    /// every radio, or made without the check that needed it.
    fn needed(&mut self, changes: &Changes) {
        let stack = self.stack;
        let channel = changes.set_channel.is_some();
        let scan = changes.set_scan.is_some();
        let follow_by_scan = scan || (channel && stack.follow == Some(Follow::Scan));
        let pieces = [
            ("menu", stack.menu.is_some(), true),
            ("line", stack.line.is_some(), true),
            ("line_parser", stack.line_parser.is_some(), true),
            ("never", !stack.never.is_empty(), true),
            ("timing", stack.timing.is_some(), true),
            ("follow", stack.follow.is_some(), true),
            ("roles.master", stack.roles.has(RadioRole::Master), channel),
            ("roles.slave", stack.roles.has(RadioRole::Slave), scan),
            ("layout", !stack.layout.is_empty(), channel),
            ("allowed", stack.allowed.is_some(), channel),
            ("scan_list", stack.scan_list.is_some(), follow_by_scan),
        ];
        let mut missing: Vec<String> = pieces
            .iter()
            .filter(|(_, given, needed)| *needed && !given)
            .map(|(piece, ..)| format!("`{piece}`"))
            .collect();
        if self.profile.radio.guard.is_none() {
            missing.push("`radio.guard`".into());
        }
        if !missing.is_empty() {
            self.problem(
                "change",
                format!(
                    "a radio is changed only where the profile also gives {}",
                    missing.join(", ")
                ),
            );
        }
        let unrequired: Vec<String> = NEEDED_TO_WRITE
            .iter()
            .filter(|field| !stack.requires.iter().any(|required| required == *field))
            .map(|field| format!("`{field}`"))
            .collect();
        if !unrequired.is_empty() {
            self.problem(
                "requires",
                format!(
                    "a change is refused by {} too, so a stack that is changed requires {}",
                    unrequired.join(", "),
                    if unrequired.len() == 1 { "it" } else { "them" }
                ),
            );
        }
        for (field, set) in [("configured_frequency", channel), ("scan_list", scan)] {
            if set && !stack.config_fields.iter().any(|given| given == field) {
                self.problem(
                    "config_fields",
                    format!("`{field}` is what the change sets, and it is not among the fields read back afterwards"),
                );
            }
        }
    }

    /// The labels name what the stack has, on ends it has.
    fn labels(&mut self) {
        let stack = self.stack;
        self.roles("unverified.reads", &stack.unverified.reads);
        for (operation, roles) in &stack.unverified.operations {
            let key = format!("unverified.operations.{operation}");
            if operation == "guard" {
                self.problem(
                    &key,
                    "the guard is no stack's: say it in `radio.guard.unverified`",
                );
                continue;
            }
            if !stack.has_operation(operation) {
                self.problem(&key, "this stack has no such operation to check");
            }
            if roles.is_empty() {
                self.problem(
                    &key,
                    "say on which roles it has not been checked, or leave it out",
                );
            }
            self.roles(&key, roles);
        }
    }

    fn roles(&mut self, key: &str, roles: &[RadioRole]) {
        for (index, role) in roles.iter().enumerate() {
            let role_name = role.as_str();
            if *role == RadioRole::Other {
                self.problem(key, "a radio is checked as a `master` or as a `slave`; the modes that are neither are covered by the two");
            } else if !self.stack.roles.has(*role) {
                self.problem(
                    key,
                    format!("the stack has no `roles.{role_name}`, so no radio of it would ever be taken for a {role_name}"),
                );
            } else if roles[..index].contains(role) {
                self.problem(key, format!("`{role_name}` is listed twice"));
            }
        }
    }
}

/// The `radio.guard` block being checked.
struct Guard<'a> {
    guard: &'a RadioGuard,
    policy: Option<&'a Policy>,
    typing: &'a Typing,
    problems: &'a mut Vec<String>,
}

impl Guard<'_> {
    fn problem(&mut self, key: &str, text: impl std::fmt::Display) {
        self.problems.push(format!("radio.guard.{key}: {text}"));
    }

    fn check(mut self) {
        let guard = self.guard;
        for (key, text) in [
            ("name", &guard.name),
            ("join", &guard.join),
            ("effect", &guard.effect),
        ] {
            if text.trim().is_empty() {
                self.problem(key, "must not be empty");
            }
        }
        self.body();
        self.escape();
        self.template("delay", &guard.delay, &["seconds"], &["seconds"]);
        self.lines("arm", &guard.arm, &["name", "delay", "body"]);
        self.lines("disarm", &guard.disarm, &["name"]);
        self.counting();

        self.read("clock.command", &guard.clock.command, &[]);
        self.read("check", &guard.check, &["name"]);
        // The whole log may be listed: the mark has the name in it.
        self.template(
            "mark_read.present",
            &guard.mark_read.present,
            &["name"],
            &["name"],
        );
        self.template(
            "mark_read.command",
            &guard.mark_read.command,
            &["name"],
            &[],
        );
        self.is_read_only("mark_read.command", &guard.mark_read.command);
        self.read("leftover.command", &guard.leftover.command, &[]);

        if guard.clock.fields.is_empty() {
            self.problem("clock.fields", "say where in the answer the time stands: a name of your own for each part, and a pattern whose first group is the part, such as `now: '(\\d+:\\d+:\\d+)'`");
        }
        for (field, pattern) in &guard.clock.fields {
            self.picks(&format!("clock.fields.{field}"), pattern);
        }
        let fields: Vec<&str> = guard.clock.fields.keys().map(String::as_str).collect();
        self.template("clock.instant", &guard.clock.instant, &fields, &fields);
        self.formats("clock.formats", &guard.clock.formats, &[DATE]);
        self.picks("armed.run_count", &guard.armed.run_count);
        self.picks("armed.next_run", &guard.armed.next_run);
        // The clock is read with it, and says the rest: RouterOS 6 prints
        // `05:22:26` for today, `jan/02 11:20:43` for another day, and the
        // year only when it is another one.
        self.formats(
            "armed.formats",
            &guard.armed.formats,
            &[DATE, &DATE[1..], &[]],
        );
        self.picks("leftover.name", &guard.leftover.name);
        // What these find is taken for a revert of Nocturne's: the first is
        // offered for removal, the second stops every change on the device.
        for (key, pattern) in [
            ("leftover.name", &guard.leftover.name),
            ("line", &guard.line),
        ] {
            if !literal(pattern).contains(guard::PREFIX) {
                self.problem(
                    key,
                    format!("write `{}` in it, which every guard's name begins with; without it somebody else's entry would be taken for one", guard::PREFIX),
                );
            }
        }
        if Regex::new(&guard.leftover.name).is_ok_and(|regex| regex.captures_len() > 1)
            && !GUARD_NAMES
                .iter()
                .all(|name| picks_whole(&guard.leftover.name, name))
        {
            self.problem(
                "leftover.name",
                format!("its first group must take a guard's whole name, such as `{}`: an entry is removed by what it picks, and by part of a name none is", GUARD_NAMES[1]),
            );
        }
        if guard.tolerance_s == 0 {
            self.problem(
                "tolerance_s",
                "two readings of a clock are never made at the same moment; allow some seconds",
            );
        }
        match Regex::new(&guard.line) {
            Err(err) => self.problem("line", not_a_pattern(&guard.line, &err)),
            Ok(regex) if regex.is_match("") => self.problem(
                "line",
                "it matches an empty line, and so would take every line of a configuration for a revert",
            ),
            Ok(_) => {}
        }
        for (index, role) in guard.unverified.iter().enumerate() {
            if *role == RadioRole::Other {
                self.problem(
                    "unverified",
                    "a revert is checked on a `master` or on a `slave`",
                );
            } else if guard.unverified[..index].contains(role) {
                self.problem("unverified", format!("`{}` is listed twice", role.as_str()));
            }
        }
    }

    /// Where the device counts from its start, the engine has to see when that
    /// was before it can say when an entry would run.
    fn counting(&mut self) {
        const A_YEAR: u32 = 365 * 86_400;
        let probe = self.guard.probe_s;
        match (self.guard.counts_from, probe) {
            (CountsFrom::DeviceStart, None) => self.problem(
                "probe_s",
                "with `counts_from: device_start` the engine looks when an entry with a very long delay would run, to work out when the device began to count; give that delay in seconds, longer than any device has been up, such as 157680000 (five years)",
            ),
            (CountsFrom::DeviceStart, Some(seconds)) if seconds < A_YEAR => self.problem(
                "probe_s",
                format!("a device that has been up for longer than {seconds} s would be taken for one that started later; give years, such as 157680000"),
            ),
            (CountsFrom::Arming, Some(_)) => self.problem(
                "probe_s",
                "nothing is looked up on a device that counts from the arming; leave it out, or write `counts_from: device_start`",
            ),
            _ => {}
        }
    }

    /// The entry goes first, so that it can run once only, whatever becomes of
    /// the lines after it; and the mark goes last, so that it says that they
    /// ran.
    fn body(&mut self) {
        let body = &self.guard.body;
        for (index, line) in body.iter().enumerate() {
            let key = format!("body[{index}]");
            if line.trim() == "{rollback}" {
                continue;
            }
            if line.trim().is_empty() {
                self.problem(&key, "must not be empty");
            }
            for name in names_in(line).into_iter().filter(|name| *name != "name") {
                let text = if name == "rollback" {
                    "`{rollback}` stands for whole lines and is an entry by itself".to_string()
                } else {
                    format!(
                        "`{{{name}}}` cannot be filled in: there are `{{name}}` and `{{rollback}}`"
                    )
                };
                self.problem(&key, text);
            }
            // The device runs it with nobody watching, and the line that arms
            // it holds it between quotes, where the policy may not look.
            if let Some(verdict) = self.judge(line)
                && verdict.class > CommandClass::Change
            {
                self.problem(&key, format!("no revert may hold it: {}", verdict.reason));
            }
        }
        let undone: Vec<usize> = (0..body.len())
            .filter(|index| body[*index].trim() == "{rollback}")
            .collect();
        let removes = |line: &String| {
            let mut disarm = self.guard.disarm.iter().map(|line| line.trim());
            names_in(line).contains(&"name") && disarm.any(|disarm| disarm == line.trim())
        };
        match undone[..] {
            [at] => {
                if !body[..at].iter().any(removes) {
                    self.problem(
                        "body",
                        "before `{rollback}` it must remove its own entry by `{name}`, with a line of `disarm`: a revert that stops at an error would otherwise run again for ever",
                    );
                }
                if !body[at + 1..]
                    .iter()
                    .any(|line| names_in(line).contains(&"name"))
                {
                    self.problem(
                        "body",
                        "after `{rollback}` it must leave a mark that holds `{name}`: nothing else says that the lines before it ran",
                    );
                }
            }
            _ => self.problem(
                "body",
                "give `{rollback}` once, as an entry by itself: the lines that undo the change",
            ),
        }
    }

    fn escape(&mut self) {
        let rules = &self.guard.escape;
        for (index, (from, _)) in rules.iter().enumerate() {
            if from.is_empty() {
                self.problem("escape", "there is nothing to replace in an empty text");
            } else if let Some(before) = rules[..index]
                .iter()
                .position(|(_, to)| to.contains(from.as_str()))
            {
                self.problem(
                    "escape",
                    format!(
                        "rule {} would be made again on what rule {} writes; put it before",
                        index + 1,
                        before + 1
                    ),
                );
            }
        }
        // `"` written as `\"` needs a rule for `\` too: a `\"` in the body would
        // become `\\"`, which is a `\` and the end of the quotes.
        let bare = rules.iter().find_map(|(from, to)| {
            let put = to
                .strip_suffix(from.as_str())
                .filter(|put| !put.is_empty())?;
            let said = from.is_empty() || rules.iter().any(|(other, _)| other == put);
            (!said).then_some((from, to, put))
        });
        if let Some((from, to, put)) = bare {
            self.problem(
                "escape",
                format!("`{from}` is written as `{to}`, and nothing says how a `{put}` that is in the text already is written; put a rule for it before this one, on most devices `['{put}', '{put}{put}']`"),
            );
        }
        let in_quotes = self.guard.arm.iter().any(|line| {
            line.match_indices("{body}")
                .any(|(at, _)| inside_quotes(&line[..at]))
        });
        if in_quotes && !rules.iter().any(|(from, _)| from == "\"") {
            self.problem(
                "escape",
                "`{body}` stands between double quotes, and nothing says how a `\"` in it is written",
            );
        }
    }

    /// A text in which only the names of `takes` are filled in, and every one
    /// of `needs` must be.
    fn template(&mut self, key: &str, text: &str, takes: &[&str], needs: &[&str]) {
        if text.trim().is_empty() {
            self.problem(key, "must not be empty");
            return;
        }
        let names = names_in(text);
        for name in names.iter().filter(|name| !takes.contains(name)) {
            let text = match takes {
                [] => format!("`{{{name}}}` cannot be filled in: this takes nothing"),
                takes => format!(
                    "`{{{name}}}` cannot be filled in: there {} {}",
                    if takes.len() == 1 { "is" } else { "are" },
                    in_braces(takes)
                ),
            };
            self.problem(key, text);
        }
        let missing: Vec<&str> = needs
            .iter()
            .filter(|name| !names.contains(*name))
            .copied()
            .collect();
        if !missing.is_empty() {
            self.problem(key, format!("it must hold {}", in_braces(&missing)));
        }
    }

    /// Lines that arm or disarm: together they hold every name, and each of
    /// them is a change and nothing worse.
    fn lines(&mut self, key: &str, lines: &[String], takes: &[&str]) {
        if lines.is_empty() {
            self.problem(key, "must not be empty");
            return;
        }
        self.template(key, &lines.join("\n"), takes, takes);
        for (index, line) in lines.iter().enumerate() {
            let key = format!("{key}[{index}]");
            if line.trim().is_empty() {
                self.problem(&key, "must not be empty");
                continue;
            }
            self.typed(&key, line);
            if let Some(verdict) = self.judge(line)
                && verdict.class != CommandClass::Change
            {
                let text = match verdict.class {
                    CommandClass::ReadOnly => "the policy takes it for a read, so anything that reads could send it; `policy.read_only` must not cover it".to_string(),
                    _ => format!("no change may hold it: {}", verdict.reason),
                };
                self.problem(&key, text);
            }
        }
    }

    /// One of the reads the guard makes while it is armed.
    fn read(&mut self, key: &str, command: &str, takes: &[&str]) {
        self.template(key, command, takes, takes);
        self.is_read_only(key, command);
    }

    fn is_read_only(&mut self, key: &str, command: &str) {
        if command.trim().is_empty() {
            return;
        }
        self.typed(key, command);
        if let Some(verdict) = self.judge(command)
            && verdict.class != CommandClass::ReadOnly
        {
            self.problem(key, format!("it is sent as a read, and {}", verdict.reason));
        }
    }

    /// The line as it is sent, without the lines that undo the change: what
    /// of it the console would not take, it would take on no device.
    fn typed(&mut self, key: &str, line: &str) {
        let guard = self.guard;
        let own: Vec<String> = guard
            .body
            .iter()
            .filter(|line| line.trim() != "{rollback}")
            .map(|line| filled_for_guard(line.trim(), ""))
            .collect();
        let sent = filled_for_guard(line.trim(), &guard::as_body(guard, &own));
        if let Err(problem) = self.typing.check(&sent, false) {
            self.problem(key, problem.sentence("the console `cli.typing` describes"));
        }
    }

    fn judge(&self, command: &str) -> Option<Classification> {
        let sent = filled_for_guard(command.trim(), "revert");
        self.policy.map(|policy| policy.classify(&sent))
    }

    /// A pattern whose first group is what it picks.
    fn picks(&mut self, key: &str, pattern: &str) {
        match Regex::new(pattern) {
            Err(err) => self.problem(key, not_a_pattern(pattern, &err)),
            Ok(regex) if regex.captures_len() < 2 => self.problem(
                key,
                format!("`{pattern}` has no group; put brackets around the part that is the value"),
            ),
            Ok(_) => {}
        }
    }

    fn formats(&mut self, key: &str, formats: &[String], dates: &[&[&str]]) {
        if formats.is_empty() {
            self.problem(key, "say how the device writes a date and a time");
        }
        for (index, format) in formats.iter().enumerate() {
            if let Err(reason) = check_format(format, dates) {
                self.problem(&format!("{key}[{index}]"), reason);
            }
        }
    }
}

/// A line of the guard with a name and a delay in it.
fn filled_for_guard(line: &str, body: &str) -> String {
    fill(line, |name| {
        let value = match name {
            "name" => GUARD_NAME,
            "delay" => "100",
            "body" => body,
            _ => return None,
        };
        Some(value.to_string())
    })
}

/// A format is literal text and tokens of the small set. It gives each part of
/// the time of day once, and a date in one of the forms of `dates`: with a part
/// left out that nothing else says, two readings of one clock could not be told
/// apart.
fn check_format(format: &str, dates: &[&[&str]]) -> Result<(), String> {
    let mut given: Vec<&str> = Vec::new();
    let mut chars = format.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            continue;
        }
        let token = chars.next();
        let Some((_, part)) = TOKENS.iter().find(|(known, _)| Some(*known) == token) else {
            return Err(format!(
                "`%{}` is no token of a date format; there are {}",
                token.map(String::from).unwrap_or_default(),
                TOKENS.map(|(token, _)| format!("`%{token}`")).join(", ")
            ));
        };
        if !part.is_empty() {
            if given.contains(part) {
                return Err(format!("`{format}` gives {part} twice"));
            }
            given.push(part);
        }
    }
    let date: Vec<&str> = DATE
        .iter()
        .filter(|part| given.contains(part))
        .copied()
        .collect();
    let wanted = if dates.contains(&date.as_slice()) {
        &[]
    } else {
        DATE
    };
    let missing: Vec<&str> = wanted
        .iter()
        .chain(TIME)
        .filter(|part| !given.contains(part))
        .copied()
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("`{format}` does not give {}", missing.join(", ")))
    }
}

/// What the values put into a command could bring along, by their patterns. No
/// value can be more than a value where it stands: a name with a space in it
/// would bring another property into the line, one with a `;` another command,
/// and one with a `"` would end the quotes around it.
pub(super) fn more_than_a_value(command: &str, values: &IndexMap<String, String>) -> Vec<String> {
    let mut problems = Vec::new();
    for name in names_in(command).into_iter().collect::<BTreeSet<_>>() {
        let Some(pattern) = values.get(name) else {
            continue;
        };
        // One that does not compile has been said of `values`.
        let Ok(value) = regex_syntax::parse(pattern) else {
            continue;
        };
        let place = format!("{{{name}}}");
        let in_quotes = command
            .match_indices(&place)
            .all(|(at, _)| inside_quotes(&command[..at]));
        let active = if in_quotes { IN_QUOTES } else { BARE };
        // A comma is what a list is made of. In a radio's name it makes two
        // of one, and the line would be about both, quoted or not.
        if matches!(name, INTERFACE | "default_name") && may_hold(&value, ',') {
            problems.push(format!(
                "`{place}` may hold ',' by its pattern `{pattern}`, and `a,b` names two radios; keep it out of the pattern"
            ));
        }
        if let Some(found) = active.chars().find(|ch| may_hold(&value, *ch)) {
            let advice = if in_quotes {
                "which means something between double quotes too; write the characters a value has, such as `[A-Za-z0-9 ._-]+`"
            } else {
                "which means something outside double quotes; write the characters a value has, such as `[A-Za-z0-9._-]+`, or put `\"` around it in the command where a space is all that is wrong"
            };
            problems.push(format!(
                "`{place}` may hold {found:?} by its pattern `{pattern}`, {advice}"
            ));
        }
    }
    problems
}

/// What ends a value, or begins something else, outside double quotes on one
/// command line or another.
const BARE: &str = " \t;\"'\\$[](){}|&<>`#=?*!~";
/// The same between double quotes.
const IN_QUOTES: &str = "\"\\$`?";

/// Whether what follows `before` stands between double quotes.
fn inside_quotes(before: &str) -> bool {
    let mut inside = false;
    let mut escaped = false;
    for ch in before.chars() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => inside = !inside,
            _ => {}
        }
    }
    inside
}

/// Whether a value that matches the pattern may have `ch` in it: whether any
/// part of the pattern takes that character. Trying values would not do, for a
/// pattern can ask for something before it that nobody thinks of trying.
fn may_hold(pattern: &Hir, ch: char) -> bool {
    match pattern.kind() {
        HirKind::Empty | HirKind::Look(_) => false,
        HirKind::Literal(text) => std::str::from_utf8(&text.0).is_ok_and(|text| text.contains(ch)),
        HirKind::Class(Class::Unicode(class)) => class
            .iter()
            .any(|range| (range.start()..=range.end()).contains(&ch)),
        HirKind::Class(Class::Bytes(class)) => class
            .iter()
            .any(|range| (char::from(range.start())..=char::from(range.end())).contains(&ch)),
        HirKind::Repetition(repeated) => may_hold(&repeated.sub, ch),
        HirKind::Capture(group) => may_hold(&group.sub, ch),
        HirKind::Concat(parts) | HirKind::Alternation(parts) => {
            parts.iter().any(|part| may_hold(part, ch))
        }
    }
}

/// Whether the first group of a pattern can be the whole of `name`, whatever the
/// pattern wants around it.
fn picks_whole(pattern: &str, name: &str) -> bool {
    regex_syntax::parse(pattern)
        .ok()
        .and_then(|pattern| first_group(&pattern).map(ToString::to_string))
        .is_some_and(|group| whole(&group).is_ok_and(|group| group.is_match(name)))
}

fn first_group(pattern: &Hir) -> Option<&Hir> {
    match pattern.kind() {
        HirKind::Capture(group) if group.index == 1 => Some(&group.sub),
        HirKind::Capture(group) => first_group(&group.sub),
        HirKind::Repetition(repeated) => first_group(&repeated.sub),
        HirKind::Concat(parts) | HirKind::Alternation(parts) => parts.iter().find_map(first_group),
        _ => None,
    }
}

/// Values a command is judged with when the profile is loaded and no device is
/// at hand.
fn samples(name: &str) -> &'static [&'static str] {
    match name {
        "control_mhz" => &["5180", "2412", "58320"],
        "scan_list" => &["default,5560", "5560", "default"],
        "country" => &["latvia", "US", "zz", "united states", "no_country_set"],
        _ => &SAMPLES,
    }
}

/// A command with every combination of samples its values admit, or the first
/// [`MOST_FILLED`] of them: nothing when one of them admits none.
fn filled(command: &str, values: &IndexMap<String, String>) -> Vec<String> {
    let names: BTreeSet<&str> = names_in(command).into_iter().collect();
    let mut commands = vec![command.to_string()];
    for name in names {
        let Some(pattern) = values.get(name) else {
            return Vec::new();
        };
        let admitted = samples(name)
            .iter()
            .filter(|sample| admits(pattern, sample));
        commands = admitted
            .flat_map(|sample| {
                let place = format!("{{{name}}}");
                commands
                    .iter()
                    .map(move |command| command.replace(&place, sample))
            })
            .take(MOST_FILLED)
            .collect();
    }
    commands
}

/// A template with the names that have a value filled in, and the others left.
fn fill(template: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let mut text = template.to_string();
    for name in names_in(template) {
        if let Some(value) = value(name) {
            text = text.replace(&format!("{{{name}}}"), &value);
        }
    }
    text
}

fn in_braces(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("`{{{name}}}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn not_a_pattern(pattern: &str, err: &regex::Error) -> String {
    format!(
        "invalid regular expression `{pattern}` ({})",
        first_line(&err.to_string())
    )
}
