//! Deciding what a command does before it is sent.
//!
//! Every command that does not come straight from a human typing in a
//! terminal — the AI's, a playbook's, a scheduled job's — is classified first,
//! and whoever wrote it may be an attacker: a host name or a banner a device
//! printed can talk an assistant into a command.
//!
//! The rule is default-deny. A line is a read only when the platform's own
//! grammar can read *all* of it and every part is on a list: the command, what
//! follows each `|`, what stands in brackets. What cannot be read that way is
//! a change, whatever it may do. How a platform reads a line is data in its
//! profile ([`LineSpec`]), and what the profile does not say has its strictest
//! meaning; a POSIX shell (`shell: true`) is read by the shell's own rules.
//!
//! Two short lists are called out separately, and both are tested before the
//! read-only list, on every part of the line that could be run by itself:
//! commands that interrupt service while they run without changing any
//! configuration (disruptive), and commands that can take the device, its
//! configuration or its software away (dangerous).

mod cli;
mod shell;
mod spec;

use regex::Regex;
use serde::{Deserialize, Serialize};

pub use spec::{FilterSpec, LineSpec, Menus, Remark};

use crate::profile::PolicySpec;

/// What a command does, from harmless to worst. The order is what
/// [`Policy::classify`] goes by: a line is as bad as its worst part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandClass {
    /// Only displays state.
    ReadOnly,
    /// Changes device state or configuration.
    Change,
    /// Changes no configuration, but interrupts service while it runs: a
    /// radio survey takes the radio off the air. Not a read, so nothing that
    /// reads may send it; not configuration, so it does not belong in a
    /// change either.
    Disruptive,
    /// Can take the device, its configuration or its software away: reload,
    /// erase, format, factory reset…
    Dangerous,
}

/// What follows a disruptive command's name wherever it is refused
/// (`` `<command>` takes the radio off the air; … ``). The usual advice, to go
/// through a change, is wrong for a command no change can carry.
pub const DISRUPTIVE_REFUSAL: &str =
    "takes the radio off the air; it can only be run as a survey, from Monitoring → Radio links";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Classification {
    pub class: CommandClass,
    /// Why, in words a user can read.
    pub reason: String,
}

/// The longest line that can be a read. Devices cut a line off where their
/// input buffer ends (IOS XR's ends at 1024 characters), and what they run
/// then is not what was judged.
const LONGEST: usize = 1000;

/// A platform's command policy, compiled from its profile.
#[derive(Clone, Debug)]
pub struct Policy {
    rules: Rules,
    grammar: Grammar,
}

/// How this platform reads a line.
#[derive(Clone, Debug)]
enum Grammar {
    Cli(Box<cli::Cli>),
    Shell(shell::Shell),
}

/// The lists of a profile, compiled.
#[derive(Clone, Debug, Default)]
struct Rules {
    read_only: Vec<Regex>,
    /// Commands that look like a read and are none, and what is said of them.
    change: Vec<Refused>,
    /// What runs the command that follows it (`sudo `, `do `).
    runs: Vec<Regex>,
    disruptive: Vec<Regex>,
    dangerous: Vec<Regex>,
}

/// A command that looks like a read and is none.
#[derive(Clone, Debug)]
struct Refused {
    pattern: Regex,
    unless: Option<Regex>,
    into: Option<Regex>,
    says: String,
}

impl Refused {
    fn is_meant(&self, reading: &str) -> bool {
        self.pattern.is_match(reading)
            && !self
                .unless
                .as_ref()
                .is_some_and(|unless| unless.is_match(reading))
    }
}

/// A piece of a line that the device could run by itself.
struct Part {
    written: String,
    /// The same command in every spelling the lists are tried in.
    forms: Vec<String>,
}

impl Default for Policy {
    /// The policy that lets nothing through.
    fn default() -> Policy {
        Policy {
            rules: Rules::default(),
            grammar: Grammar::Cli(Box::default()),
        }
    }
}

/// What the lines before this one leave behind for it.
#[derive(Default)]
struct Before {
    /// The menu that a line of its own entered.
    menu: String,
    /// A command whose last line ended in the mark that it goes on.
    unfinished: String,
}

impl Policy {
    /// The policy a profile describes, or everything that is wrong with it,
    /// each with the key it stands under.
    pub fn new(spec: &PolicySpec) -> Result<Policy, Vec<String>> {
        let mut problems = Vec::new();
        // The options of a program are another thing in capitals (`ss -k` and
        // `ss -K`), the words of a network CLI are not.
        let exact = spec.shell;
        let mut list = |key: &str, patterns: &[String], exact: bool| -> Vec<Regex> {
            patterns
                .iter()
                .enumerate()
                .filter_map(|(index, pattern)| {
                    compile(pattern, exact)
                        .map_err(|err| problems.push(format!("{key}[{index}]: {err}")))
                        .ok()
                })
                .collect()
        };
        let read_only = list("read_only", &spec.read_only, exact);
        let disruptive = list("disruptive", &spec.disruptive, false);
        let dangerous = list("dangerous", &spec.dangerous, false);
        let runs = list("runs", &spec.runs, false);
        let mut change = Vec::new();
        for (index, remark) in spec.change.iter().enumerate() {
            let says = remark.says.trim();
            if says.is_empty() {
                problems.push(format!(
                    "change[{index}].says: must say what the command does, or what would be a read"
                ));
            }
            if remark.into.is_some() && !spec.shell {
                problems.push(format!(
                    "change[{index}].into: is for `shell: true`; say which filters there are in \
                     `line.filters`"
                ));
            }
            let mut parts = [
                ("match", Some(remark.pattern.as_str())),
                ("unless", remark.unless.as_deref()),
                ("into", remark.into.as_deref()),
            ]
            .map(|(key, text)| match compile(text?, exact) {
                Ok(pattern) => Some(pattern),
                Err(err) => {
                    problems.push(format!("change[{index}].{key}: {err}"));
                    None
                }
            });
            if let Some(pattern) = parts[0].take() {
                change.push(Refused {
                    pattern,
                    unless: parts[1].take(),
                    into: parts[2].take(),
                    says: says.to_string(),
                });
            }
        }
        let grammar = match spec.shell {
            true => shell::Shell::new(&spec.line).map(Grammar::Shell),
            false => cli::Cli::new(&spec.line).map(|cli| Grammar::Cli(Box::new(cli))),
        };
        match grammar {
            Ok(grammar) if problems.is_empty() => Ok(Policy {
                rules: Rules {
                    read_only,
                    change,
                    runs,
                    disruptive,
                    dangerous,
                },
                grammar,
            }),
            Ok(_) => Err(problems),
            Err(more) => {
                problems.extend(more);
                Err(problems)
            }
        }
    }

    /// What a command does. Several lines are as bad as the worst of them.
    pub fn classify(&self, command: &str) -> Classification {
        self.classify_after(command, &mut Before::default())
    }

    /// What each of these commands does when they are sent one after the other:
    /// `remove 0` says nothing by itself, and behind a `/user` it takes an
    /// account away.
    pub fn classify_lines<S: AsRef<str>>(&self, commands: &[S]) -> Vec<Classification> {
        let mut before = Before::default();
        commands
            .iter()
            .map(|command| self.classify_after(command.as_ref(), &mut before))
            .collect()
    }

    fn classify_after(&self, command: &str, before: &mut Before) -> Classification {
        let mut worst = Classification {
            class: CommandClass::ReadOnly,
            reason: "empty line".into(),
        };
        let mut first = true;
        for line in command.split(['\n', '\r']) {
            // Only what every device skips: a blank of another kind would be
            // sent, and stays to be judged.
            let line = line.trim_matches([' ', '\t']);
            if line.is_empty() {
                continue;
            }
            let mut verdict = self.judge(line);
            for whole in self.with_what_came_before(line, before) {
                let listed = self.judge(&whole);
                if listed.class > verdict.class.max(CommandClass::Change) {
                    verdict = listed;
                }
            }
            if first || verdict.class > worst.class {
                worst = verdict;
            }
            first = false;
        }
        worst
    }

    /// The commands that a line completes: what the lines before it left
    /// unfinished, and the menu they entered.
    fn with_what_came_before(&self, line: &str, before: &mut Before) -> Vec<String> {
        let escape = match &self.grammar {
            Grammar::Cli(cli) => cli.escape(),
            Grammar::Shell(_) => Some('\\'),
        };
        let mut commands = Vec::new();
        let mut whole = std::mem::take(&mut before.unfinished);
        let goes_on = !whole.is_empty();
        whole.push_str(line);
        if let Some(begun) = escape.and_then(|escape| whole.strip_suffix(escape)) {
            before.unfinished = begun.to_string();
            return commands;
        }
        if let Grammar::Cli(cli) = &self.grammar {
            commands = cli.in_entered_menu(&whole, &mut before.menu);
        }
        if goes_on {
            commands.push(whole);
        }
        commands
    }

    pub fn is_read_only(&self, command: &str) -> bool {
        self.classify(command).class == CommandClass::ReadOnly
    }

    /// One line. When it is no read, every part of it that a device could run
    /// is tried on the two lists, so that its class is the true one.
    fn judge(&self, line: &str) -> Classification {
        let mut worst = match self.reads(line) {
            Ok(()) => {
                return Classification {
                    class: CommandClass::ReadOnly,
                    reason: "read-only command".into(),
                };
            }
            Err(refused) => refused,
        };
        // Either side of a key press can be all that runs, and so can both as
        // one: Ctrl+L only draws the line again, and `re^Lload` is a reload.
        let without_keys = line.replace(is_key_press, "");
        let whole = (without_keys.len() < line.len()).then_some(without_keys.as_str());
        let sides = line.split(is_key_press).chain(whole);
        for typed in sides {
            let parts = match &self.grammar {
                Grammar::Cli(cli) => cli.parts(typed),
                Grammar::Shell(shell) => shell.parts(typed),
            };
            for part in parts {
                if let Some(listed) = self.rules.listed(&part.written, &part.forms)
                    && listed.class > worst.class
                {
                    worst = listed;
                }
            }
        }
        worst
    }

    fn reads(&self, line: &str) -> Result<(), Classification> {
        // A control character is a key press to a device that lets its user
        // edit the line: Ctrl+U takes back everything before it, so
        // `show version^Ureload` reads as a `show` and runs as a reload. Even
        // when both sides only read, what the device makes of them together (a
        // backspace, a recalled line) is not known.
        if let Some(key) = line.chars().find(|ch| is_key_press(*ch)) {
            return Err(change(format!(
                "`{}` holds a control character (U+{:04X}), which is a key press to the device, \
                 so what it runs is not what is written here",
                shown(line),
                key as u32
            )));
        }
        // A terminal line of seven bits (the default of an IOS line) drops the
        // eighth of every byte, and a line editor takes it for the Alt key:
        // `č` arrives as a `D` and the Enter key.
        if let Some(other) = line.chars().find(|ch| !ch.is_ascii()) {
            return Err(change(format!(
                "`{}` holds a character that is not ASCII ({}), which a device can take for other \
                 characters or a key press; to search for it, write `.*` in its place",
                shown(line),
                match other.is_alphanumeric() {
                    true => format!("`{other}`"),
                    false => format!("U+{:04X}", other as u32),
                }
            )));
        }
        if line.len() > LONGEST {
            return Err(change(format!(
                "a line of {} characters is longer than some devices take, and they run what is \
                 left of it; a read has at most {LONGEST}",
                line.len()
            )));
        }
        match &self.grammar {
            Grammar::Cli(cli) => cli.read(&self.rules, line),
            Grammar::Shell(shell) => shell.read(&self.rules, line),
        }
    }
}

impl Rules {
    /// The dangerous or disruptive command that one of these spellings is, or
    /// that it runs.
    ///
    /// Dangerous before disruptive, and both before the read-only list: a
    /// command takes the worst class any list gives it.
    fn listed(&self, written: &str, forms: &[String]) -> Option<Classification> {
        let mut forms = forms.to_vec();
        // What follows a `sudo` is a command, and can begin with a `nohup`.
        // Bounded, because a pattern may match nothing and never come to an
        // end.
        let mut from = 0;
        for _ in 0..4 {
            let until = forms.len();
            for index in from..until {
                for pattern in &self.runs {
                    if let Some(found) = pattern.find(&forms[index])
                        && found.start() == 0
                    {
                        // A quotation after it may be a whole command line.
                        let rest = forms[index][found.end()..].replace(cli::QUOTED_BLANK, " ");
                        let rest = rest.trim();
                        if !rest.is_empty() {
                            forms.push(rest.to_string());
                            // `sudo /sbin/reboot`: the folder is not the name.
                            let (word, given) = rest.split_once(' ').unwrap_or((rest, ""));
                            if let Some((_, name)) = word.rsplit_once('/') {
                                forms.push(format!("{name} {given}").trim_end().to_string());
                            }
                        }
                    }
                }
            }
            from = until;
        }
        let on = |list: &[Regex]| {
            list.iter()
                .any(|pattern| forms.iter().any(|form| pattern.is_match(form)))
        };
        if on(&self.dangerous) {
            return Some(Classification {
                class: CommandClass::Dangerous,
                reason: format!(
                    "`{}` can take the device, its configuration or its software away",
                    shown(written)
                ),
            });
        }
        if on(&self.disruptive) {
            return Some(Classification {
                class: CommandClass::Disruptive,
                reason: format!("`{}` {DISRUPTIVE_REFUSAL}", shown(written)),
            });
        }
        None
    }

    /// What the profile says of a command that looks like a read and is none.
    fn remark(&self, written: &str, readings: &[String]) -> Option<Classification> {
        self.change
            .iter()
            .filter(|refused| refused.into.is_none())
            .find(|refused| readings.iter().any(|reading| refused.is_meant(reading)))
            .map(|refused| change(format!("`{}` {}", shown(written), refused.says)))
    }

    /// What the profile says of a command whose output goes on into another.
    fn remark_on_pipe(&self, written: &str, from: &str, into: &str) -> Option<Classification> {
        self.change
            .iter()
            .find(|refused| {
                let next = refused.into.as_ref();
                next.is_some_and(|next| next.is_match(into)) && refused.is_meant(from)
            })
            .map(|refused| change(format!("`{}` {}", shown(written), refused.says)))
    }

    /// Whether one command, in any of its equal readings, is on the read-only
    /// list and nothing is said against it.
    fn read(&self, written: &str, readings: &[String]) -> Result<(), Classification> {
        if let Some(remark) = self.remark(written, readings) {
            return Err(remark);
        }
        if self
            .read_only
            .iter()
            .any(|pattern| readings.iter().any(|reading| pattern.is_match(reading)))
        {
            return Ok(());
        }
        Err(not_listed(written))
    }
}

fn change(reason: String) -> Classification {
    Classification {
        class: CommandClass::Change,
        reason,
    }
}

fn not_listed(written: &str) -> Classification {
    change(format!(
        "`{}` is not on this platform's read-only list",
        shown(written)
    ))
}

fn compile(pattern: &str, exact: bool) -> Result<Regex, String> {
    Regex::new(&format!("{}(?:{pattern})", if exact { "" } else { "(?i)" })).map_err(|err| {
        // The last line says what is wrong; the ones before it draw it.
        let text = err.to_string();
        let what = text.lines().last().unwrap_or_default();
        format!(
            "`{pattern}` is an invalid regular expression: {}",
            what.trim().trim_start_matches("error: ")
        )
    })
}

/// The command with every run of blanks as one.
///
/// A device takes any run of blanks for one, and patterns are written with
/// one: a second space must not take `radio monitor  scan` off its list and
/// leave the read that `radio monitor` is.
fn spaced_once(command: &str) -> String {
    command
        .split([' ', '\t'])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a device acts on this character instead of taking it as text. A tab
/// is left out: it completes the word before it, and takes back nothing.
fn is_key_press(ch: char) -> bool {
    ch.is_control() && ch != '\t'
}

/// The command with its control characters as a terminal shows them (`^U`),
/// since a person cannot see the characters themselves.
fn shown(command: &str) -> String {
    let mut shown = String::with_capacity(command.len());
    for ch in command.chars() {
        if ch.is_ascii() && is_key_press(ch) {
            shown.push('^');
            shown.push(char::from(ch as u8 ^ 0x40));
        } else {
            shown.push(ch);
        }
    }
    shown
}

#[cfg(test)]
mod tests;
