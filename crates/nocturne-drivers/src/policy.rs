//! Deciding what a command does before it is sent.
//!
//! Every command that does not come straight from a human typing in a
//! terminal — the AI's, a playbook's, a scheduled job's — is classified first.
//! The rule is default-deny: a command is read-only only if it matches the
//! platform's read-only list and does nothing sneaky afterwards (writing to a
//! file through a pipe, chaining a second command, taking itself back with a
//! control key). Everything else is a change. Two short lists are called out
//! separately, and both are tested before the read-only list: commands that
//! interrupt service while they run without changing any configuration
//! (disruptive), and commands that can take the device, its configuration or
//! its software away (dangerous).

use regex::Regex;
use serde::{Deserialize, Serialize};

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

/// A platform's command policy, compiled from its profile.
#[derive(Clone, Debug)]
pub struct Policy {
    read_only: Vec<Regex>,
    disruptive: Vec<Regex>,
    dangerous: Vec<Regex>,
    /// The command line is a shell line (see [`Policy::shell`]).
    shell: bool,
}

/// Output modifiers that write somewhere instead of just filtering.
const WRITING_PIPES: &[&str] = &["redirect", "tee", "append", "save", "file", "copy", "email"];

/// Patterns are matched case-insensitively against the trimmed command.
fn compile<S: AsRef<str>>(patterns: &[S]) -> Result<Vec<Regex>, regex::Error> {
    patterns
        .iter()
        .map(|pattern| Regex::new(&format!("(?i){}", pattern.as_ref())))
        .collect()
}

impl Policy {
    /// Patterns are matched case-insensitively against the trimmed command.
    pub fn new<S: AsRef<str>>(read_only: &[S], dangerous: &[S]) -> Result<Policy, regex::Error> {
        Ok(Policy {
            read_only: compile(read_only)?,
            disruptive: Vec::new(),
            dangerous: compile(dangerous)?,
            shell: false,
        })
    }

    /// Commands that change no configuration but interrupt service while they
    /// run (`policy.disruptive`).
    ///
    /// They are tested before the read-only list, as the dangerous ones are,
    /// so a command on both lists is disruptive: a survey can look like a
    /// read (`/interface wireless align monitor wlan1` matches a broad
    /// `monitor` pattern) and must never be taken for one.
    pub fn disruptive<S: AsRef<str>>(mut self, patterns: &[S]) -> Result<Policy, regex::Error> {
        self.disruptive = compile(patterns)?;
        Ok(self)
    }

    /// Treat command lines as shell command lines (Linux and other platforms
    /// that drop into a POSIX shell).
    ///
    /// On a network CLI a pipe only filters output. In a shell everything
    /// after `|`, `&&`, `||` or `&` is another command, and substitutions and
    /// redirections run or write things too. With this set, every command on
    /// the line is classified by itself and the line is as risky as its
    /// riskiest part; a command that redirects or substitutes is never
    /// read-only.
    pub fn shell(mut self, shell: bool) -> Policy {
        self.shell = shell;
        self
    }

    /// A conservative policy for platforms without a profile-specific one.
    pub fn generic() -> Policy {
        Policy::new(GENERIC_READ_ONLY, GENERIC_DANGEROUS)
            .expect("generic policy patterns are valid")
    }

    /// The Cisco-style policy, tolerant of the abbreviations those CLIs accept.
    pub fn ios() -> Policy {
        Policy::new(IOS_READ_ONLY, IOS_DANGEROUS).expect("ios policy patterns are valid")
    }

    pub fn classify(&self, command: &str) -> Classification {
        let command = command.trim();
        if command.is_empty() {
            return Classification {
                class: CommandClass::ReadOnly,
                reason: "empty line".into(),
            };
        }
        // Several commands on one line are as risky as the riskiest of them.
        let mut worst = Classification {
            class: CommandClass::ReadOnly,
            reason: String::new(),
        };
        let parts = if self.shell {
            split_shell(command)
        } else {
            split_commands(command)
        };
        for part in parts {
            let verdict = self.classify_typed(part);
            if verdict.class > worst.class || worst.reason.is_empty() {
                worst = verdict;
            }
        }
        worst
    }

    /// One command of a line, as the device gets it: typed.
    ///
    /// To a device that lets its user edit the line, a control character is a
    /// key. Ctrl+U takes back everything before it, so `show version^Ureload`
    /// reads as a `show` and runs as a reload; Ctrl+L only draws the line
    /// again, so `re^Lload` runs as one too. A listed command on either side
    /// of a key, or in both sides as one, is therefore what the line is. And a
    /// line with a key in it is never a read: what the device makes of others
    /// (a backspace, an earlier line recalled) is not known.
    fn classify_typed(&self, command: &str) -> Classification {
        let judge = |typed: &str| {
            if self.shell {
                self.classify_shell(typed)
            } else {
                self.classify_one(typed)
            }
        };
        let Some(key) = command.chars().find(|ch| is_key_press(*ch)) else {
            return judge(command);
        };
        let without_keys = command.replace(is_key_press, "");
        command
            .split(is_key_press)
            .chain([without_keys.as_str()])
            .map(str::trim)
            .filter(|typed| !typed.is_empty())
            .map(judge)
            .filter(|verdict| verdict.class > CommandClass::Change)
            .max_by_key(|verdict| verdict.class)
            .unwrap_or_else(|| Classification {
                class: CommandClass::Change,
                reason: format!(
                    "`{}` holds a control character (U+{:04X}), which is a key press to the \
                     device, so what it runs is not what is written here",
                    with_keys_shown(command),
                    key as u32
                ),
            })
    }

    pub fn is_read_only(&self, command: &str) -> bool {
        self.classify(command).class == CommandClass::ReadOnly
    }

    /// Dangerous before disruptive, and both before the read-only list: a
    /// command takes the worst class any list gives it.
    ///
    /// A device takes any run of blanks for one, and patterns are written with
    /// one. So these two lists are tried that way as well: a second space must
    /// not take `radio monitor  scan` off its list and leave the read that
    /// `radio monitor` is. The read-only list gets no such help, since missing
    /// a read is the safe side.
    fn listed(&self, command: &str) -> Option<Classification> {
        let spaced_once = command
            .split([' ', '\t'])
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let on = |list: &[Regex]| {
            list.iter()
                .any(|pattern| pattern.is_match(command) || pattern.is_match(&spaced_once))
        };
        if on(&self.dangerous) {
            return Some(Classification {
                class: CommandClass::Dangerous,
                reason: format!(
                    "`{command}` can take the device, its configuration or its software away"
                ),
            });
        }
        if on(&self.disruptive) {
            return Some(Classification {
                class: CommandClass::Disruptive,
                reason: format!("`{command}` {DISRUPTIVE_REFUSAL}"),
            });
        }
        None
    }

    fn classify_one(&self, command: &str) -> Classification {
        let (head, pipes) = split_pipes(command);
        if let Some(listed) = self.listed(head) {
            return listed;
        }
        if !self.read_only.iter().any(|pattern| pattern.is_match(head)) {
            return Classification {
                class: CommandClass::Change,
                reason: format!("`{head}` is not on this platform's read-only list"),
            };
        }
        for pipe in pipes {
            let verb = pipe
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if WRITING_PIPES
                .iter()
                .any(|writer| writer.starts_with(&verb) && verb.len() >= 3.min(writer.len()))
            {
                return Classification {
                    class: CommandClass::Change,
                    reason: format!("the output is written somewhere by `| {pipe}`"),
                };
            }
        }
        if head.contains('>') && !head.contains("->") {
            return Classification {
                class: CommandClass::Change,
                reason: "the output is redirected to a file".into(),
            };
        }
        Classification {
            class: CommandClass::ReadOnly,
            reason: "read-only command".into(),
        }
    }

    /// One simple shell command: no pipes or control operators left in it.
    fn classify_shell(&self, command: &str) -> Classification {
        // Before the substitutions: a redirection makes a read a change, and
        // a listed command is worse than a change.
        if let Some(listed) = self.listed(command) {
            return listed;
        }
        if let Some(found) = SHELL_ACTIVE.iter().find(|token| command.contains(**token)) {
            return Classification {
                class: CommandClass::Change,
                reason: format!(
                    "`{command}` uses `{found}`, which can run another command or write a file"
                ),
            };
        }
        if !self
            .read_only
            .iter()
            .any(|pattern| pattern.is_match(command))
        {
            return Classification {
                class: CommandClass::Change,
                reason: format!("`{command}` is not on this platform's read-only list"),
            };
        }
        Classification {
            class: CommandClass::ReadOnly,
            reason: "read-only command".into(),
        }
    }
}

/// Whether a device acts on this character instead of taking it as text. A tab
/// is left out: it completes the word before it, and takes back nothing.
fn is_key_press(ch: char) -> bool {
    ch.is_control() && ch != '\t'
}

/// The command with its control characters as a terminal shows them (`^U`),
/// since a person cannot see the characters themselves.
fn with_keys_shown(command: &str) -> String {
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

/// Shell syntax that runs a command or writes somewhere, wherever it appears
/// (double quotes do not stop a substitution, so quoting is not considered).
const SHELL_ACTIVE: &[&str] = &["`", "$(", "${", "<(", ">(", ">", "<"];

/// Split a shell line into its simple commands: on `;`, newlines, `|`, `||`,
/// `&&` and `&` outside quotes.
fn split_shell(command: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (index, ch) in command.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            // A backslash escapes the next character everywhere but in single quotes.
            (None | Some('"'), '\\') => escaped = true,
            (None, '"' | '\'') => quote = Some(ch),
            (None, ';' | '\n' | '\r' | '|' | '&') => {
                parts.push(&command[start..index]);
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&command[start..]);
    parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// Split on `;` and newlines outside quotes.
fn split_commands(command: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quote: Option<char> = None;
    for (index, ch) in command.char_indices() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            (None, '"' | '\'') => quote = Some(ch),
            (None, ';' | '\n' | '\r') => {
                parts.push(&command[start..index]);
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&command[start..]);
    parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// `show run | include vlan | count` → (`show run`, [`include vlan`, `count`]).
fn split_pipes(command: &str) -> (&str, Vec<&str>) {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut quote: Option<char> = None;
    for (index, ch) in command.char_indices() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            (None, '"' | '\'') => quote = Some(ch),
            (None, '|') => {
                parts.push(command[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(command[start..].trim());
    let head = parts.remove(0);
    (head, parts)
}

const GENERIC_READ_ONLY: &[&str] = &[
    r"^(show|display|get|print|list|ping|traceroute|tracert|dir|more|cat|ls|pwd|whoami|uptime|uname|df|free)\b",
    r"^terminal (length|width|pager)\b",
    r"^(screen-length|set cli screen-length|set cli screen-width)\b",
];

const GENERIC_DANGEROUS: &[&str] = &[
    r"^(reload|reboot|restart|shutdown|halt|poweroff|format|erase|delete|rm|mkfs|dd)\b",
    r"^write erase\b",
    r"^request system (reboot|halt|power-off|zeroize)\b",
    r"^/?system (reboot|shutdown|reset-configuration)\b",
    r"^(factory-reset|reset saved-configuration|execute factoryreset)\b",
];

// IOS-style CLIs accept any unambiguous abbreviation, so the patterns do too.
const IOS_READ_ONLY: &[&str] = &[
    r"^sh(o(w)?)?\s+\S",
    r"^pi(n(g)?)?\s+\S",
    r"^tr(a(c(e(r(o(u(t(e)?)?)?)?)?)?)?)?\s+\S",
    r"^dir\b",
    r"^more\s+\S",
    r"^ter(m(i(n(a(l)?)?)?)?)?\s+(len(g(t(h)?)?)?|wid(t(h)?)?|no mon(i(t(o(r)?)?)?)?|mon(i(t(o(r)?)?)?)?)\b",
    r"^(en(a(b(l(e)?)?)?)?|disa(b(l(e)?)?)?|exit|end|logout)$",
    r"^verify\s+\S",
];

const IOS_DANGEROUS: &[&str] = &[
    r"^rel(o(a(d)?)?)?\b",
    r"^er(a(s(e)?)?)?\b",
    r"^wr(i(t(e)?)?)?\s+e(r(a(s(e)?)?)?)?\b",
    r"^for(m(a(t)?)?)?\b",
    r"^del(e(t(e)?)?)?\b",
    r"^sq(u(e(e(z(e)?)?)?)?)?\b",
    r"^(rmdir|mkdir)\b",
    r"^conf(i(g(u(r(e)?)?)?)?)?\s+rep(l(a(c(e)?)?)?)?\b",
    r"^boot\s+system\b",
    // What a port gives to the phone behind it is configuration.
    r"^(no\s+)?power(\s*$|\s+(cycle|off|on|down|reset|enable)\b)",
    r"^(test|hw-module|redundancy force-switchover|install|request platform software)\b",
    r"^cl(e(a(r)?)?)?\s+(line|ip bgp|ip ospf|crypto|vtp)\b",
    // Copying *onto* the device (a file over the config, an image onto flash).
    // Saving (`copy running-config startup-config`) is an ordinary change.
    r"^copy\s+(tftp|ftp|scp|sftp|https?|rcp|usb\S*|flash|bootflash|disk\d|slot\d|nvram)\S*\s+\S",
    r"^archive\s+download-sw\b",
    r"^(tclsh|guestshell|bash|run bash|shell|start shell|app-hosting)\b",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn class(command: &str) -> CommandClass {
        Policy::ios().classify(command).class
    }

    #[test]
    fn show_commands_and_their_abbreviations_are_read_only() {
        for command in [
            "show running-config",
            "sh ip int br",
            "sho ver",
            "show interfaces status | include connected",
            "show run | section router ospf",
            "ping 10.0.0.1",
            "traceroute 8.8.8.8",
            "terminal length 0",
            "dir flash:",
            "  show vlan brief  ",
        ] {
            assert_eq!(class(command), CommandClass::ReadOnly, "{command}");
        }
    }

    #[test]
    fn anything_unknown_is_a_change() {
        for command in [
            "configure terminal",
            "conf t",
            "write memory",
            "wr",
            "copy running-config startup-config",
            "copy run start",
            "copy running-config tftp://10.0.0.5/backup.cfg",
            "clear counters",
            "interface Gi0/1",
            "shutdown",
            "vlan 30",
            "debug ip packet",
            "show",
        ] {
            assert_eq!(class(command), CommandClass::Change, "{command}");
        }
    }

    #[test]
    fn destructive_commands_are_flagged_even_abbreviated() {
        for command in [
            "reload",
            "rel in 5",
            "erase startup-config",
            "er st",
            "write erase",
            "wr e",
            "format flash:",
            "delete /force flash:config.text",
            "del vlan.dat",
            "configure replace flash:backup.cfg",
            "copy tftp://10.0.0.5/x.cfg startup-config",
            "copy flash:old.cfg running-config",
            "copy scp://user@10.0.0.5/ios.bin flash:",
            "tclsh",
            "clear line 2",
        ] {
            assert_eq!(class(command), CommandClass::Dangerous, "{command}");
        }
    }

    #[test]
    fn pipes_that_write_and_chained_commands_are_not_read_only() {
        assert_eq!(
            class("show running-config | redirect tftp://10.0.0.5/leak.cfg"),
            CommandClass::Change
        );
        assert_eq!(
            class("show tech-support | tee flash:tech.txt"),
            CommandClass::Change
        );
        assert_eq!(class("show tech | append flash:x"), CommandClass::Change);
        assert_eq!(class("show version ; reload"), CommandClass::Dangerous);
        assert_eq!(
            class("show version\nconfigure terminal"),
            CommandClass::Change
        );
        // A pipe or semicolon inside a quoted regex is just text.
        assert_eq!(
            class("show logging | include \"err|crit;\""),
            CommandClass::ReadOnly
        );
    }

    #[test]
    fn generic_policy_covers_other_vendors_basics() {
        let policy = Policy::generic();
        assert!(policy.is_read_only("display current-configuration"));
        assert!(policy.is_read_only("get system status"));
        assert!(policy.is_read_only("show configuration | display set"));
        assert_eq!(
            policy.classify("request system reboot").class,
            CommandClass::Dangerous
        );
        assert_eq!(
            policy.classify("/system reset-configuration").class,
            CommandClass::Dangerous
        );
        assert_eq!(
            policy.classify("commit confirmed 5").class,
            CommandClass::Change
        );
        assert_eq!(
            policy
                .classify("show configuration | save /var/tmp/x")
                .class,
            CommandClass::Change
        );
    }

    #[test]
    fn shell_lines_are_judged_command_by_command() {
        let policy = Policy::new(
            &[
                r"^uname(\s+-[a-z]+)*$",
                r"^cat\s+/proc/[\w/]+$",
                r"^grep\s+[\w .'|-]+$",
            ],
            &[r"^rm\b", r"^reboot\b"],
        )
        .unwrap()
        .shell(true);
        for command in [
            "uname -a",
            "cat /proc/meminfo",
            "cat /proc/meminfo | grep MemTotal",
            "uname -a; cat /proc/uptime",
            "uname -a && cat /proc/uptime",
            "cat /proc/meminfo | grep 'Mem|Swap'",
        ] {
            assert_eq!(
                policy.classify(command).class,
                CommandClass::ReadOnly,
                "{command}"
            );
        }
        for command in [
            // What follows a pipe or a control operator is a command of its own.
            "cat /proc/meminfo | sh",
            "uname -a && touch /tmp/x",
            "uname -a || touch /tmp/x",
            "uname -a & touch /tmp/x",
            // Substitutions run commands, redirections write files, even inside double quotes.
            "uname -a $(touch /tmp/x)",
            "uname `touch /tmp/x`",
            "grep \"$(touch /tmp/x)\"",
            "cat /proc/meminfo > /tmp/x",
            "cat /proc/meminfo 2>/dev/null",
            "cat < /proc/meminfo",
            "FOO=1 uname -a",
        ] {
            assert_eq!(
                policy.classify(command).class,
                CommandClass::Change,
                "{command}"
            );
        }
        for command in [
            "uname -a; rm -rf /tmp/x",
            "cat /proc/meminfo | rm -rf /tmp/x",
            "uname -a && reboot",
        ] {
            assert_eq!(
                policy.classify(command).class,
                CommandClass::Dangerous,
                "{command}"
            );
        }
        let verdict = policy.classify("cat /proc/meminfo | sh");
        assert!(verdict.reason.contains("`sh`"), "{}", verdict.reason);
        // The same line on a network CLI: the pipe is an output filter.
        let cli = Policy::new(&[r"^cat\b"], &[r"^rm\b"]).unwrap();
        assert_eq!(
            cli.classify("cat /proc/meminfo | sh").class,
            CommandClass::ReadOnly
        );
    }

    #[test]
    fn disruptive_sorts_between_change_and_dangerous() {
        use CommandClass::{Change, Dangerous, Disruptive, ReadOnly};
        assert!(ReadOnly < Change && Change < Disruptive && Disruptive < Dangerous);
        assert_eq!(serde_json::to_value(Disruptive).unwrap(), "disruptive");

        // A line is as bad as its worst part, so the order is what decides a
        // line that mixes them, whichever part comes first.
        let policy = Policy::new(&[r"^show\b"], &[r"^reload\b"])
            .unwrap()
            .disruptive(&[r"^survey\b"])
            .unwrap();
        for (line, class) in [
            ("show version ; survey wlan1", Disruptive),
            ("configure terminal ; survey wlan1", Disruptive),
            ("survey wlan1 ; configure terminal", Disruptive),
            ("survey wlan1 ; reload", Dangerous),
            ("reload ; survey wlan1", Dangerous),
            ("show version ; configure terminal", Change),
        ] {
            assert_eq!(policy.classify(line).class, class, "{line}");
        }

        // One command on the disruptive and the dangerous list is dangerous,
        // the worse of the two, on a network CLI and in a shell alike.
        let both = Policy::new(&[r"^show\b"], &[r"^survey\s+all\b"])
            .unwrap()
            .disruptive(&[r"^survey\b"])
            .unwrap();
        let verdict = both.classify("survey all");
        assert_eq!(verdict.class, Dangerous, "{verdict:?}");
        assert_eq!(
            verdict.reason,
            "`survey all` can take the device, its configuration or its software away"
        );
        assert_eq!(both.classify("survey wlan1").class, Disruptive);
        assert_eq!(both.shell(true).classify("survey all").class, Dangerous);
    }

    #[test]
    fn a_command_on_both_lists_is_disruptive_not_read_only() {
        use crate::profile::{Origin, Registry};
        // The read-only patterns are as broad as RouterOS's are: `monitor`
        // reads, and so, by the pattern, does `align monitor`, which takes
        // the card into alignment mode.
        const PROFILE: &str = r#"
id: radio_os
name: Radio OS
policy:
  read_only:
    - '^/?[\w\-]+(?:\s+[\w\-]+)*\s+monitor\s+[\w\-,.]+(?:\s+once)?\s*$'
    - '^/?[\w\-]+(?:\s+[\w\-]+)*\s+print(?:\s+detail)?\s*$'
  disruptive:
    - '^/?interface\s+wireless\s+(?:scan|align)\b'
"#;
        let mut registry = Registry::empty();
        let platform = registry.add(PROFILE, Origin::User).unwrap();
        let policy = platform.policy();
        assert!(policy.is_read_only("/interface wireless monitor wlan1 once"));
        assert!(policy.is_read_only("/interface wireless print detail"));
        let survey = "/interface wireless align monitor wlan1";
        let verdict = policy.classify(survey);
        assert_eq!(verdict.class, CommandClass::Disruptive, "{verdict:?}");
        // The words a person reads wherever it is refused, as the
        // specification gives them.
        assert_eq!(
            verdict.reason,
            "`/interface wireless align monitor wlan1` takes the radio off the air; it can only be run as a survey, from Monitoring → Radio links"
        );
        assert_eq!(verdict.reason, format!("`{survey}` {DISRUPTIVE_REFUSAL}"));
        assert!(!policy.is_read_only(survey));

        // Behind an output filter on a network CLI, the command is still what
        // decides.
        let cli = Policy::new(&[r"^show\b"], &[r"^reload\b"])
            .unwrap()
            .disruptive(&[r"^show radio scan\b"])
            .unwrap();
        assert_eq!(
            cli.classify("show radio scan wlan1 | include 5180").class,
            CommandClass::Disruptive
        );
        assert_eq!(
            cli.classify("show radio status wlan1 | include 5180").class,
            CommandClass::ReadOnly
        );

        // The same where the command line is a shell, where a redirection
        // would otherwise decide first.
        let shell = Policy::new(&[r"^radioctl\s+(?:status|survey)\b"], &[r"^reboot\b"])
            .unwrap()
            .disruptive(&[r"^radioctl\s+survey\b"])
            .unwrap()
            .shell(true);
        for (line, class) in [
            ("radioctl status wlan0", CommandClass::ReadOnly),
            ("radioctl survey wlan0", CommandClass::Disruptive),
            ("radioctl survey wlan0 > /tmp/x", CommandClass::Disruptive),
            (
                "radioctl status wlan0 && radioctl survey wlan0",
                CommandClass::Disruptive,
            ),
            (
                "radioctl status wlan0 | radioctl survey wlan0",
                CommandClass::Disruptive,
            ),
        ] {
            assert_eq!(shell.classify(line).class, class, "{line}");
        }
    }

    #[test]
    fn a_line_with_a_key_press_in_it_is_what_it_lets_run_and_never_a_read() {
        use CommandClass::{Change, Dangerous, ReadOnly};
        for (line, class) in [
            // Ctrl+U and Ctrl+C take the `show` back, and the rest is run.
            ("show version\u{15}reload", Dangerous),
            ("show version\u{3}configure terminal", Change),
            // Ctrl+L draws the line again and leaves it as it is. Neither
            // half is a word of any list, or short for one.
            ("re\u{c}load", Dangerous),
            // A line break in quotes is the Enter key all the same.
            ("show \"version\nreload\"", Dangerous),
            // What a backspace, by either of its codes, a recalled line or a
            // key above ASCII makes of it is anybody's guess.
            ("show version\u{8}\u{8}", Change),
            ("show version\u{7f}", Change),
            ("show version\u{1b}[A", Change),
            ("show version\u{85}show clock", Change),
            ("\u{3}", Change),
            // It never makes a line better than it is without the key.
            ("reload\u{15}show version", Dangerous),
            // A tab completes a word and takes nothing back.
            ("show\tversion", ReadOnly),
        ] {
            assert_eq!(Policy::ios().classify(line).class, class, "{line:?}");
        }
        // Where neither side is on a list the key is what there is to say, and
        // not that `[A` is no known command; it is shown, since a person
        // cannot see it.
        for (line, shown, key) in [
            (
                "show version\u{15}show clock",
                "show version^Ushow clock",
                "15",
            ),
            ("show version\u{1b}[A", "show version^[[A", "1B"),
            ("show version\u{7f}", "show version^?", "7F"),
        ] {
            assert_eq!(
                Policy::ios().classify(line).reason,
                format!(
                    "`{shown}` holds a control character (U+00{key}), which is a key press to \
                     the device, so what it runs is not what is written here"
                )
            );
        }
        // One side on a list has that list's words, for that side alone.
        assert_eq!(
            Policy::ios().classify("show version\u{15}reload").reason,
            "`reload` can take the device, its configuration or its software away"
        );
        // In a shell the same keys edit the line.
        let shell = Policy::new(&[r"^uname\b"], &[r"^reboot\b"])
            .unwrap()
            .shell(true);
        for (line, class) in [
            ("uname -a", ReadOnly),
            ("uname -a\u{15}reboot", Dangerous),
            ("uname -a\u{15}uname -r", Change),
        ] {
            assert_eq!(shell.classify(line).class, class, "{line:?}");
        }
    }

    #[test]
    fn a_second_blank_does_not_take_a_command_off_its_list() {
        use CommandClass::{Change, Dangerous, Disruptive, ReadOnly};
        // The radio of docs/profiles.md, whose survey begins like a read.
        let radio = Policy::new(&[r"^radio (?:print|monitor)\b"], &[r"^factory reset\b"])
            .unwrap()
            .disruptive(&[r"^radio monitor scan\b"])
            .unwrap();
        for policy in [radio.clone(), radio.shell(true)] {
            for (line, class) in [
                ("radio monitor wlan1", ReadOnly),
                ("radio monitor scan wlan1", Disruptive),
                ("radio monitor  scan wlan1", Disruptive),
                ("radio monitor \t scan wlan1", Disruptive),
                ("radio   monitor scan wlan1", Disruptive),
                ("factory  reset", Dangerous),
                // The help is for the lists where a miss does harm.
                ("radio  monitor wlan1", Change),
            ] {
                assert_eq!(policy.classify(line).class, class, "{line:?}");
            }
            // It is quoted as it was written.
            assert_eq!(
                policy.classify("radio monitor  scan wlan1").reason,
                format!("`radio monitor  scan wlan1` {DISRUPTIVE_REFUSAL}")
            );
        }
    }

    #[test]
    fn reasons_name_the_offending_part() {
        let verdict = Policy::ios().classify("show clock ; write erase");
        assert_eq!(verdict.class, CommandClass::Dangerous);
        assert!(verdict.reason.contains("write erase"));
    }
}
