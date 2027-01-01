//! Keeping device secrets out of the model's context.
//!
//! Device output and configuration pass through a [`Redactor`] before they are
//! shown to a model. Every secret is replaced by a stable placeholder such as
//! `<secret:3>`: the same value always maps to the same placeholder, so the
//! model can still reason about equality ("both switches use the same RADIUS
//! key") without ever seeing the value. When the model writes configuration
//! that contains a placeholder, [`Redactor::restore`] puts the real value back
//! just before the lines are sent to the device — so a model can move or
//! re-apply a line containing a secret it was never shown.
//!
//! Over-redaction is the safe failure mode: a non-secret word hidden behind a
//! placeholder costs nothing, a leaked credential cannot be taken back.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

use regex::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};
use serde::{Deserialize, Serialize};

mod printed;
mod rules;
mod shown;
mod spans;

/// Values so well known that telling the model "this is a default" leaks
/// nothing and lets it flag the weakness.
const NOTORIOUS: &[&str] = &[
    "public",
    "private",
    "cisco",
    "admin",
    "password",
    "pass",
    "1234",
    "12345",
    "123456",
    "default",
    "secret",
    "test",
    "community",
    "changeme",
    "letmein",
    "root",
    "guest",
    "manager",
    "monitor",
    "read",
    "write",
    "ubnt",
    "mikrotik",
    "class",
    "enable",
    "router",
    "switch",
];

static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<secret:(\d+)(?::weak)?>").expect("token pattern must compile"));

/// A field that holds a secret, by its name. Not every `…_key`: most are what
/// a record is found by.
static SECRET_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:password|passwd|passphrase|secret|psk|community(?:[ _-]?(?:name|string))?|(?:private|preshared|pre[ _-]shared|shared|auth|authentication|encryption)[ _-]?key)$",
    )
    .expect("the names compile")
});

#[derive(Default)]
struct Table {
    by_value: HashMap<String, u32>,
    by_id: HashMap<u32, String>,
    next: u32,
}

impl Table {
    fn token_for(&mut self, value: &str) -> String {
        let id = match self.by_value.get(value) {
            Some(id) => *id,
            None => {
                self.next += 1;
                self.by_value.insert(value.to_string(), self.next);
                self.by_id.insert(self.next, value.to_string());
                self.next
            }
        };
        if NOTORIOUS.contains(&value.to_ascii_lowercase().as_str()) {
            format!("<secret:{id}:weak>")
        } else {
            format!("<secret:{id}>")
        }
    }
}

/// The placeholder table, for carrying a conversation across restarts.
/// It contains the secrets themselves: store it only in the encrypted vault.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct RedactionTable {
    pub entries: Vec<(u32, String)>,
}

/// Result of putting secrets back into model-written text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub text: String,
    /// Placeholders that did not resolve (from another session, or invented by the model).
    pub unresolved: Vec<String>,
}

/// The rules of the device types, and all of them as one question.
///
/// What a tool answers comes as thousands of short texts, a row each, and
/// almost none has a secret in it. Sixty rules each reading every row took
/// longer than all the rest; asked together they read it once. In a long
/// text some of them always find something, and asking first saves nothing.
#[derive(Default)]
struct Extra {
    rules: Vec<Regex>,
    together: OnceLock<Option<RegexSet>>,
}

impl Extra {
    const SHORT: usize = 4_000;

    fn worth_asking(&self, text: &str) -> Vec<&Regex> {
        if text.len() > Self::SHORT || self.rules.is_empty() {
            return self.rules.iter().collect();
        }
        let together = self.together.get_or_init(|| {
            RegexSetBuilder::new(self.rules.iter().map(Regex::as_str))
                .multi_line(true)
                .crlf(true)
                .build()
                // Too many for one: then each is asked by itself.
                .ok()
        });
        match together {
            Some(together) => together
                .matches(text)
                .iter()
                .map(|rule| &self.rules[rule])
                .collect(),
            None => self.rules.iter().collect(),
        }
    }
}

/// How many lists of rules are kept compiled.
const LISTS_KEPT: usize = 32;

pub struct Redactor {
    extra: Arc<Extra>,
    table: Mutex<Table>,
}

impl Default for Redactor {
    fn default() -> Self {
        Redactor::new()
    }
}

impl Redactor {
    pub fn new() -> Redactor {
        Redactor {
            extra: Arc::default(),
            table: Mutex::new(Table::default()),
        }
    }

    /// Add platform-specific rules (from device profiles). A rule should name
    /// its secret group `secret`; without one the whole match is hidden. In a
    /// rule `^` and `$` are the ends of a line, whatever ends it.
    pub fn with_rules<S: AsRef<str>>(patterns: &[S]) -> Result<Redactor, regex::Error> {
        let extra = patterns
            .iter()
            .map(|pattern| per_line(pattern.as_ref()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Redactor::of(extra))
    }

    /// As [`Redactor::with_rules`], for rules that come with device types: it
    /// has them all but those that cannot be compiled.
    ///
    /// There is no error to take the wrong way. Whoever falls back to the
    /// built-in rules because one pattern is broken shows in clear what every
    /// other pattern would have hidden. Each is compiled the way it is used
    /// here, because one that compiles by itself may be too large with the
    /// flags that make it read line by line. What was left out is in the log,
    /// once for each pattern.
    ///
    /// Compiled once for each list of patterns, however often it is asked for:
    /// that takes longer than most texts take to read, and the lists are the
    /// device types there are.
    pub fn with_usable<S: AsRef<str>>(patterns: &[S]) -> Redactor {
        static SAID: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
        static MADE: LazyLock<Mutex<HashMap<Vec<String>, Redactor>>> =
            LazyLock::new(Mutex::default);
        let list: Vec<String> = patterns
            .iter()
            .map(|one| one.as_ref().to_string())
            .collect();
        let made = || MADE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(redactor) = made().get(&list) {
            return redactor.anew();
        }
        let mut usable = Vec::with_capacity(patterns.len());
        for pattern in patterns.iter().map(AsRef::as_ref) {
            match per_line(pattern) {
                Ok(rule) => usable.push(rule),
                Err(err) => {
                    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
                    if said.insert(pattern.to_string()) {
                        tracing::warn!(
                            pattern, %err,
                            "a secret pattern of a device type cannot be used; what only it would find is shown in clear"
                        );
                    }
                }
            }
        }
        let redactor = Redactor::of(usable);
        let mut made = made();
        // Somebody who edits a device type makes a new list each time.
        if made.len() >= LISTS_KEPT {
            made.clear();
        }
        made.insert(list, redactor.anew());
        redactor
    }

    fn of(rules: Vec<Regex>) -> Redactor {
        Redactor {
            extra: Arc::new(Extra {
                rules,
                together: OnceLock::new(),
            }),
            table: Mutex::new(Table::default()),
        }
    }

    /// The same rules with an empty table: for the next answer, whose
    /// placeholders have nothing to do with those of the one before.
    ///
    /// The rules of every device type take longer to compile than most texts
    /// take to read, so whoever answers often keeps one and asks it for these.
    pub fn anew(&self) -> Redactor {
        Redactor {
            extra: self.extra.clone(),
            table: Mutex::new(Table::default()),
        }
    }

    /// Replace every secret in `text` with its placeholder.
    ///
    /// The rules all read the text as it came, and what they found is
    /// replaced once, in the order it stands. No rule ever meets the
    /// placeholder another one made, and how the rules are ordered changes
    /// nothing: where two find different parts of one value, all of it goes.
    pub fn redact(&self, text: &str) -> String {
        self.replace(text, false)
    }

    /// As [`Redactor::redact`], with as many lines as `text` has: where a
    /// secret ran over several (a private key), empty lines follow the one
    /// its placeholder stands on. A line's number then means the same line
    /// whether the secrets in the text are shown or not.
    pub fn redact_line_for_line(&self, text: &str) -> String {
        self.replace(text, true)
    }

    fn replace(&self, text: &str, line_for_line: bool) -> String {
        let found = spans::find(text, &self.extra.worth_asking(text));
        if found.is_empty() {
            return text.to_string();
        }
        let mut table = self.lock();
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        // Line ends a placeholder swallowed, given back at the next one.
        let mut owed = 0;
        for span in found {
            keep(&text[last..span.start], &mut owed, &mut out);
            let value = &text[span.clone()];
            out.push_str(&table.token_for(value));
            if line_for_line {
                owed += value.matches('\n').count();
            }
            last = span.end;
        }
        keep(&text[last..], &mut owed, &mut out);
        out.push_str(&"\n".repeat(owed));
        out
    }

    /// The value of a field, whose name may be all that says what it is:
    /// `{"community": "…"}`, as a parser makes it of a table. Read by itself
    /// the value is a word like any other.
    pub fn redact_field(&self, name: &str, value: &str) -> String {
        let shown = self.redact(value);
        if shown != value || value.trim().is_empty() || !SECRET_FIELD.is_match(name) {
            return shown;
        }
        let word = if name.to_ascii_lowercase().contains("community") {
            "community"
        } else {
            "password"
        };
        let quote = if value.contains(char::is_whitespace) {
            "\""
        } else {
            ""
        };
        // What is no secret in a configuration is none here: `yes`, `md5`,
        // the community `65000:100` of a route.
        let line = format!("{word}={quote}{value}{quote}");
        if spans::find(&line, &[]).is_empty() {
            return shown;
        }
        self.lock().token_for(value)
    }

    /// Can there be anything to hide in `text` at all? A quick no: most lines
    /// of a log and of a configuration hold none of the words a secret stands
    /// beside. Device types' own rules are not asked.
    pub fn is_worth_a_look(text: &str) -> bool {
        spans::is_worth_a_look(text)
    }

    /// Hide one known value (a vault credential, an API key) wherever it appears.
    pub fn redact_value(&self, text: &str, value: &str) -> String {
        if value.len() < 4 || !text.contains(value) {
            return text.to_string();
        }
        let token = self.lock().token_for(value);
        // Not inside a placeholder: `secret` may be somebody's password.
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for made in TOKEN.find_iter(text) {
            put_in_place(text, last..made.start(), value, &token, &mut out);
            out.push_str(made.as_str());
            last = made.end();
        }
        put_in_place(text, last..text.len(), value, &token, &mut out);
        out
    }

    /// Put real values back in place of placeholders.
    pub fn restore(&self, text: &str) -> Restored {
        let table = self.lock();
        let mut unresolved = Vec::new();
        let restored = TOKEN.replace_all(text, |caps: &regex::Captures<'_>| {
            let id = caps[1].parse::<u32>().ok();
            match id.and_then(|id| table.by_id.get(&id)) {
                Some(value) => value.clone(),
                None => {
                    unresolved.push(caps[0].to_string());
                    caps[0].to_string()
                }
            }
        });
        Restored {
            text: restored.into_owned(),
            unresolved,
        }
    }

    pub fn has_placeholders(text: &str) -> bool {
        TOKEN.is_match(text)
    }

    pub fn export(&self) -> RedactionTable {
        let table = self.lock();
        let mut entries: Vec<(u32, String)> = table
            .by_id
            .iter()
            .map(|(id, value)| (*id, value.clone()))
            .collect();
        entries.sort_by_key(|(id, _)| *id);
        RedactionTable { entries }
    }

    pub fn import(&self, saved: RedactionTable) {
        let mut table = self.lock();
        for (id, value) in saved.entries {
            table.next = table.next.max(id);
            table.by_value.insert(value.clone(), id);
            table.by_id.insert(id, value);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Table> {
        // A poisoned table is still a valid table; redaction must keep working.
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Does a private key begin on this line? For whoever shows a window onto a
/// longer text and has to know whether it was cut out of a key.
pub fn begins_key(line: &str) -> bool {
    spans::begins_key(line)
}

/// Does a private key end on this line?
pub fn ends_key(line: &str) -> bool {
    spans::ends_key(line)
}

/// `text` as it is, with the line ends that are `owed` behind its first.
fn keep(text: &str, owed: &mut usize, out: &mut String) {
    match text.find('\n') {
        Some(end) if *owed > 0 => {
            let (line, rest) = text.split_at(end + 1);
            out.push_str(line);
            let end = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
            out.push_str(&end.repeat(*owed));
            out.push_str(rest);
            *owed = 0;
        }
        _ => out.push_str(text),
    }
}

/// A device type's rule, compiled to read each line of a text.
///
/// Whoever writes one writes it for a line of configuration, and says where
/// the value ends with a `$`. To the regex engine that is the end of the
/// *text* unless it is told otherwise, so such a rule used to find a key on
/// the last line of a configuration and on none before it: in the middle of
/// one, `server-private … key 7 …` reached the model whole. The author of a
/// rule is not asked to know that. `\r\n` counts as a line's end too, because
/// that is what a session prints and what a file from Windows holds.
fn per_line(pattern: &str) -> Result<Regex, regex::Error> {
    RegexBuilder::new(pattern)
        .multi_line(true)
        .crlf(true)
        .build()
}

/// `part` of the text with `token` wherever `value` stands, except in the name
/// of a property.
///
/// `public` is the community of half the devices there are, and was hidden in
/// `public-key=` as well. Only there, and not wherever it is part of a longer
/// word: `-pletmein` is a program's way to be told a password.
fn put_in_place(text: &str, part: Range<usize>, value: &str, token: &str, out: &mut String) {
    let a_word = value.bytes().all(|byte| byte.is_ascii_lowercase());
    let mut last = part.start;
    for (at, _) in text[part.clone()].match_indices(value) {
        let (start, end) = (part.start + at, part.start + at + value.len());
        if a_word && in_a_name(text, start, end) {
            continue;
        }
        out.push_str(&text[last..start]);
        out.push_str(token);
        last = end;
    }
    out.push_str(&text[last..part.end]);
}

/// Whether the word stands between the hyphens of a name that is followed by
/// `=`, or that ends in `-key`.
fn in_a_name(text: &str, start: usize, end: usize) -> bool {
    let of_a_name = |ch: char| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-';
    let before = &text[..start];
    let begins = before.trim_end_matches(of_a_name).len();
    let after = &text[end..];
    let rest = after.trim_start_matches(of_a_name);
    let name = &text[begins..text.len() - rest.len()];
    name.split('-')
        .any(|piece| piece.len() == end - start && *piece == text[start..end])
        && (begins == start || before.ends_with('-'))
        && (after.starts_with('-') || after.starts_with('='))
        && name.contains('-')
        && !name.starts_with('-')
        && (rest.starts_with('=') || name.ends_with("-key"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_redactor_made_anew_has_the_rules_and_none_of_the_values() {
        let first = Redactor::with_rules(&["squeak (?P<secret>\\S+)"]).unwrap();
        let text = "squeak Wh1skers\nsnmp-server community S3cr3tOne RO\n";
        assert_eq!(
            first.redact(text),
            "squeak <secret:1>\nsnmp-server community <secret:2> RO\n"
        );
        let next = first.anew();
        assert!(next.export().entries.is_empty());
        assert_eq!(
            next.redact("snmp-server community S3cr3tOne RO\nsqueak Wh1skers\n"),
            "snmp-server community <secret:1> RO\nsqueak <secret:2>\n"
        );
        assert_eq!(first.export().entries.len(), 2);
    }

    /// A pattern can be right by itself and too large with the flags a rule
    /// is compiled with. The largest `.{n}` shows it: under `(?R)` a dot
    /// leaves out one character more, and takes more room.
    #[test]
    fn a_rule_that_cannot_be_used_costs_itself_and_no_other() {
        let too_large = |n: usize| format!("(?P<secret>.{{{n}}})");
        let (mut fits, mut not) = (1, 100_000);
        while not - fits > 1 {
            let n = (fits + not) / 2;
            match Regex::new(&too_large(n)) {
                Ok(_) => fits = n,
                Err(_) => not = n,
            }
        }
        let alone = too_large(fits);
        assert!(Regex::new(&alone).is_ok());
        assert!(per_line(&alone).is_err(), "{fits}");

        let patterns = [
            "squeak (?P<secret>\\S+)",
            "(",
            &alone,
            "purr (?P<secret>\\S+)",
        ];
        assert!(Redactor::with_rules(&patterns).is_err());
        // The second time they are not compiled again, and nothing of the
        // first answer is left in it.
        for _ in 0..2 {
            let redactor = Redactor::with_usable(&patterns);
            assert!(redactor.export().entries.is_empty());
            assert_eq!(
                redactor
                    .redact("squeak Wh1skers\npurr Tail-22\nsnmp-server community S3cr3tOne RO\n"),
                "squeak <secret:1>\npurr <secret:2>\nsnmp-server community <secret:3> RO\n"
            );
        }
        // Fewer rules are another list, not the same one.
        let fewer = Redactor::with_usable(&patterns[..1]);
        assert_eq!(fewer.redact("purr Tail-22\n"), "purr Tail-22\n");
    }

    /// A careless pattern in one device type must not shift the placeholders
    /// of another.
    ///
    /// The rules of every installed device type are applied to every
    /// configuration, so a pattern that captures a key *number* instead of a
    /// key puts a junk entry in the table. The table is numbered in the order
    /// entries are made, so that renumbers every placeholder after it — and
    /// `<secret:1>`, in a line the model writes, then restores a different
    /// secret from the one it meant. That is how a real NTP key reached a
    /// model: it was restored into an interface description, where no pattern
    /// matches it on the way back.
    #[test]
    fn a_key_number_is_not_mistaken_for_a_key_whatever_the_rule_says() {
        let config = "ntp authentication-key 1 md5 N0cturneNtpKey\n";
        // A rule exactly like the one that caused it: Junos's unquoted
        // `authentication-key`, applied — as rules are — to an IOS line.
        let careless =
            Redactor::with_rules(&["authentication-key (?P<secret>\\S+)".to_string()]).unwrap();
        let hidden = careless.redact(config);
        assert!(
            !hidden.contains("N0cturneNtpKey"),
            "the key itself is still masked by the built-in rules:\n{hidden}"
        );
        assert!(
            hidden.contains("authentication-key 1 "),
            "but the key *number* is left alone, so it takes no placeholder \
             and shifts nothing:\n{hidden}"
        );
        // And the first placeholder is the key, as it would be without the
        // careless rule at all.
        assert_eq!(
            Redactor::new().redact(config),
            hidden,
            "a careless rule should make no difference to the result"
        );
    }

    /// Three rules as the IOS family of device types has them: written for one
    /// line of a configuration, with `$` for the end of that line and no flag
    /// that says so.
    const WRITTEN_FOR_A_LINE: &[&str] = &[
        r"\bkey (?:\d+ )?(?P<secret>\S+)\s*$",
        r"md5 (?:\d+ )?(?P<secret>\S+)\s*$",
        r"pre-shared-key (?:\S+ )*?(?P<secret>\S+)\s*$",
    ];

    #[test]
    fn a_device_types_rule_reads_every_line_of_a_configuration_and_not_only_its_last() {
        let config = "\
aaa group server radius CAMPUS
 server-private 10.1.1.1 auth-port 1812 acct-port 1813 key 7 0822455D0A16
 deadtime 5
aaa server radius dynamic-author
 client 10.1.1.2 server-key 7 13061E010803
 port 3799
crypto keyring BRANCHES
 pre-shared-key address 10.0.0.1 key SharedSecret9
interface Vlan10
 ip address 10.1.1.254 255.255.255.0
";
        for config in [config.to_string(), config.replace('\n', "\r\n")] {
            let redactor = Redactor::with_rules(WRITTEN_FOR_A_LINE).unwrap();
            let hidden = redactor.redact(&config);
            // A type 7 value is not a hash: anybody turns it back in a second.
            for secret in ["0822455D0A16", "13061E010803", "SharedSecret9"] {
                assert!(!hidden.contains(secret), "`{secret}` is shown:\n{hidden}");
            }
            for kept in [
                " server-private 10.1.1.1 auth-port 1812 acct-port 1813 key 7 <secret:",
                " client 10.1.1.2 server-key 7 <secret:",
                " deadtime 5",
                " port 3799",
                "interface Vlan10",
                " ip address 10.1.1.254 255.255.255.0",
            ] {
                assert!(hidden.contains(kept), "`{kept}` is gone:\n{hidden}");
            }
            assert_eq!(
                redactor.restore(&hidden).text,
                config,
                "every line comes back as it was, its line end included"
            );
        }
    }

    #[test]
    fn a_rule_with_flags_of_its_own_reads_every_line_whatever_ends_it() {
        // A word no built-in rule knows, or they would find it by themselves.
        // The second rule says itself that it reads lines. A `$` straight
        // after the value still has to be told that a line can end in `\r\n`.
        for rule in [
            r"(?i)^\s*DOOR-WORD (?P<secret>\S+)$",
            r"(?im)^\s*DOOR-WORD (?P<secret>\S+)$",
            r"^\s*door-word (?P<secret>\S+)$",
        ] {
            for end in ["\n", "\r\n"] {
                let config = ["hostname AP1", " door-word openbymorning", "end", ""].join(end);
                let hidden = Redactor::with_rules(&[rule]).unwrap().redact(&config);
                assert_eq!(
                    hidden,
                    ["hostname AP1", " door-word <secret:1>", "end", ""].join(end),
                    "`{rule}`, lines ending in {end:?}"
                );
            }
        }
    }

    #[test]
    fn a_number_long_enough_to_be_a_secret_is_still_masked() {
        let redactor = Redactor::with_rules(&["key (?P<secret>\\S+)".to_string()]).unwrap();
        let hidden = redactor.redact("key 8675309421\n");
        assert!(!hidden.contains("8675309421"), "{hidden}");
    }

    /// Keys that sit behind their algorithm. A pattern that stops at the
    /// algorithm masks the word `md5` and leaves the key in the configuration.
    #[test]
    fn the_key_is_masked_and_not_the_algorithm_that_precedes_it() {
        let redactor = Redactor::new();
        let config = "\
ntp authentication-key 1 md5 N0cturne!Ntp 7
ntp authentication-key 2 sha1 S3condKey
interface Tunnel0
 ip ospf authentication-key 7 110A1016141D
 ip ospf message-digest-key 1 md5 D1gestKey
";
        let hidden = redactor.redact(config);
        for secret in ["N0cturne!Ntp", "S3condKey", "110A1016141D", "D1gestKey"] {
            assert!(
                !hidden.contains(secret),
                "`{secret}` survived redaction:\n{hidden}"
            );
        }
        // The algorithm is not a secret and must still be readable.
        assert!(
            hidden.contains("md5") && hidden.contains("sha1"),
            "{hidden}"
        );
        assert_eq!(
            redactor.restore(&hidden).text,
            config,
            "restoring must give the original back"
        );
    }

    use super::*;

    fn redact(text: &str) -> String {
        Redactor::new().redact(text)
    }

    #[test]
    fn hides_ios_secrets_but_keeps_structure() {
        let config = "\
hostname CORE-1
enable secret 9 $9$abcDEFghiJKL$mnopqrstuvwxyz0123456789ABCDEFGHIJ
username admin privilege 15 secret 5 $1$salt$hashhashhashhashhashha
username backup password 7 0822455D0A16
snmp-server community S3cr3tRO RO
snmp-server host 10.0.0.9 version 2c TrapComm
tacacs-server host 10.1.1.1 key 7 094F471A1A0A
line vty 0 4
 password 7 030752180500
 login
router bgp 65001
 neighbor 192.0.2.1 password BgpSecret!
interface Vlan10
 ip ospf message-digest-key 1 md5 OspfKey123
 standby 10 authentication md5 key-string HsrpKey
";
        let out = redact(config);
        for leaked in [
            "$9$abc",
            "$1$salt",
            "0822455D0A16",
            "S3cr3tRO",
            "TrapComm",
            "094F471A1A0A",
            "030752180500",
            "BgpSecret!",
            "OspfKey123",
            "HsrpKey",
        ] {
            assert!(!out.contains(leaked), "leaked {leaked} in:\n{out}");
        }
        assert!(out.contains("hostname CORE-1"));
        assert!(out.contains("snmp-server community <secret:"));
        assert!(out.contains(" RO\n"));
        assert!(out.contains("username admin privilege 15 secret 5 <secret:"));
        assert!(out.contains(" neighbor 192.0.2.1 password <secret:"));
        assert!(out.contains(" login\n"));
    }

    #[test]
    fn same_value_gets_same_placeholder_and_restores() {
        let redactor = Redactor::new();
        let a = redactor.redact("snmp-server community Shared123 RO");
        let b = redactor
            .redact("snmp-server community Shared123 RW\nsnmp-server community Other456 RO");
        let token = a.split_whitespace().nth(2).unwrap().to_string();
        assert!(b.starts_with(&format!("snmp-server community {token} RW")));
        assert!(!b.lines().nth(1).unwrap().contains(&token));

        let restored = redactor.restore(&format!(
            "snmp-server community {token} RO\nno snmp-server community <secret:99>"
        ));
        assert_eq!(
            restored.text,
            "snmp-server community Shared123 RO\nno snmp-server community <secret:99>"
        );
        assert_eq!(restored.unresolved, vec!["<secret:99>".to_string()]);
    }

    #[test]
    fn marks_notorious_defaults_as_weak() {
        let redactor = Redactor::new();
        let out = redactor.redact("snmp-server community public RO");
        assert_eq!(out, "snmp-server community <secret:1:weak> RO");
        assert_eq!(
            redactor.restore(&out).text,
            "snmp-server community public RO"
        );
    }

    #[test]
    fn hides_routeros_junos_fortios_huawei_and_xml_secrets() {
        let text = r#"
/ppp secret add name=user1 password="p@ss word" service=pppoe
/interface wireless security-profiles set default wpa2-pre-shared-key=WifiKey99
/snmp community add name=RosComm addresses=10.0.0.0/8
set system root-authentication encrypted-password "$6$abc$defghijklmnop"
set snmp community JunComm authorization read-only
    set psksecret ENC AbCdEfGh1234==
 local-user admin password irreversible-cipher $1c$xyz$0123456789
 snmp-agent community read cipher %^%#abcDEF123%^%#
<phash>$1$abcd$efghijklmnopqrstu</phash>
"#;
        let out = redact(text);
        for leaked in [
            "p@ss word",
            "WifiKey99",
            "RosComm",
            "$6$abc",
            "JunComm",
            "AbCdEfGh1234==",
            "$1c$xyz",
            "abcDEF123",
            "$1$abcd",
        ] {
            assert!(!out.contains(leaked), "leaked {leaked} in:\n{out}");
        }
        assert!(out.contains(r#"password="<secret:"#), "{out}");
        assert!(out.contains("service=pppoe"));
        assert!(out.contains("authorization read-only"));
    }

    #[test]
    fn hides_private_keys_and_tokens() {
        let text = "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nIBAAK\n-----END RSA PRIVATE KEY-----\nAuthorization: Bearer abc.def.ghi\nkey AKIAIOSFODNN7EXAMPLE";
        let out = redact(text);
        assert!(!out.contains("MIIEow"));
        assert!(!out.contains("abc.def.ghi"));
        assert!(!out.contains("AKIAIOSFODNN7EXAMPLE"));
    }

    #[test]
    fn leaves_ordinary_config_alone() {
        let config = "interface GigabitEthernet0/1\n description uplink to core\n switchport mode trunk\n spanning-tree portfast\nservice password-encryption\nip route 0.0.0.0 0.0.0.0 10.0.0.1\n";
        assert_eq!(redact(config), config);
    }

    #[test]
    fn does_not_double_redact_or_touch_device_masks() {
        let redactor = Redactor::new();
        let once = redactor.redact("enable secret 5 $1$salt$hashhashhashhashhashha");
        assert_eq!(redactor.redact(&once), once);
        assert_eq!(
            redact("username admin password ********"),
            "username admin password ********"
        );
    }

    #[test]
    fn extra_rules_and_known_values() {
        let redactor = Redactor::with_rules(&[r"(?m)^magic-token (?P<secret>\S+)"]).unwrap();
        assert_eq!(
            redactor.redact("magic-token Zeta9"),
            "magic-token <secret:1>"
        );
        assert_eq!(
            redactor.redact_value("login with Hunter2Pass now", "Hunter2Pass"),
            "login with <secret:2> now"
        );
    }

    #[test]
    fn table_round_trips_through_export() {
        let first = Redactor::new();
        let hidden =
            first.redact("snmp-server community Alpha1 RO\nsnmp-server community Beta22 RW");
        let second = Redactor::new();
        second.import(first.export());
        assert_eq!(
            second.restore(&hidden).text,
            "snmp-server community Alpha1 RO\nsnmp-server community Beta22 RW"
        );
        // New secrets continue numbering after the imported ones.
        assert_eq!(
            second.redact("snmp-server community Gamma3 RO"),
            "snmp-server community <secret:3> RO"
        );
    }
}

/// Redacting twice must be the same as redacting once.
///
/// Nothing in the application is supposed to redact text that has already
/// been redacted, but a feature that composes a result out of several reads
/// can easily end up doing it, and the failure is silent: a rule whose
/// pattern happens to straddle a `<secret:N>` placeholder would mask part of
/// the placeholder, or — if a skipped match left the write cursor behind —
/// drop the text after it. The assistant crate reported both symptoms
/// against an earlier version of this file, so they are pinned here.
#[cfg(test)]
mod idempotence {
    use super::*;

    #[test]
    fn a_known_value_that_is_a_word_of_a_placeholder_leaves_placeholders_whole() {
        let redactor = Redactor::new();
        let shown = redactor.redact("enable secret Tr0ub4dor");
        assert_eq!(shown, "enable secret <secret:1>");
        // Somebody's password is `secret`.
        let text = format!("{shown}, and the login is secret");
        let shown = redactor.redact_value(&text, "secret");
        assert_eq!(
            shown,
            "enable <secret:2:weak> <secret:1>, and the login is <secret:2:weak>"
        );
        assert_eq!(
            redactor.restore(&shown).text,
            "enable secret Tr0ub4dor, and the login is secret"
        );
    }

    #[test]
    fn a_known_value_is_left_alone_in_the_name_of_a_property_and_nowhere_else() {
        let redactor = Redactor::new();
        for (text, want) in [
            (
                "add name=public public-key=\"AbC=\"",
                "add name=<secret:1:weak> public-key=\"AbC=\"",
            ),
            ("set is-public=yes", "set is-public=yes"),
            ("the public-key of p1", "the public-key of p1"),
            // What may be a secret is hidden, glued to something or not.
            ("mysql -ppublic -h db", "mysql -p<secret:1:weak> -h db"),
            ("tool --public=1", "tool --<secret:1:weak>=1"),
            ("site-public, rw", "site-<secret:1:weak>, rw"),
            ("public=1", "<secret:1:weak>=1"),
        ] {
            assert_eq!(redactor.redact_value(text, "public"), want);
        }
        assert_eq!(
            redactor.redact_value("a-Zk4mTr0ub-key=1", "Zk4mTr0ub"),
            "a-<secret:2>-key=1"
        );
    }

    #[test]
    fn a_secret_quoted_inside_a_log_line_does_not_escape() {
        // Every one of these is a real shape: a device telling you what
        // somebody typed. The rules used to require the command to start the
        // line, so all of them went past in the clear — and a log line is
        // exactly the kind of text that reaches a model.
        let lines = [
            (
                "%PARSER-5-CFGLOG_LOGGEDCMD: User:admin logged command:enable secret 5 $1$Qs4w$Kp9",
                "$1$Qs4w$Kp9",
            ),
            (
                "Nov 13 22:04:01 SW1 %SYS-5-CONFIG_I: logged command:username ops privilege 15 password 0 Hunter2xy",
                "Hunter2xy",
            ),
            (
                "date=2026-11-13 devname=\"FG100\" msg=\"cfg attr set: set psksecret ENC 7Ab9Qz\"",
                "7Ab9Qz",
            ),
            (
                "admin typed: ip ftp password FtpSecret9 on CORE1",
                "FtpSecret9",
            ),
            (
                "/snmp community set name=PrivateString address=0.0.0.0/0",
                "PrivateString",
            ),
            (
                "12:00:01 cli: set community=WriteMe for the manager",
                "WriteMe",
            ),
        ];
        for (line, secret) in lines {
            let redactor = Redactor::new();
            let out = redactor.redact(line);
            assert!(!out.contains(secret), "`{secret}` survived in: {out}");
            assert!(out.contains("<secret:"), "nothing was masked in: {out}");
        }
    }

    #[test]
    fn ordinary_prose_about_passwords_is_left_alone() {
        // The price of not anchoring is false positives, so the rules that
        // are only a keyword and a value stay anchored. These must survive.
        let redactor = Redactor::new();
        for line in [
            "the password is wrong, check the credential",
            "ask the operator for the key before you start",
            "a community of practice meets on Tuesdays",
        ] {
            assert_eq!(redactor.redact(line), line, "prose was masked");
        }
    }

    #[test]
    fn placeholders_from_somewhere_else_pass_through_whole() {
        let redactor = Redactor::new();
        let text = "snmp-server community <secret:3> RO\n key <secret:4>\n";
        assert_eq!(redactor.redact(text), text);
    }

    #[test]
    fn a_second_pass_over_a_whole_configuration_is_a_no_op() {
        // One line per rule this crate carries, in the form a device emits.
        let configuration = "\
hostname CORE-SW1
enable secret 5 $1$mERr$Q8Fh2jKpL9vXcB3nD7wQe1
username admin privilege 15 password 7 070C285F4D06
username backup secret 9 $9$abc123DEF456ghi
snmp-server community PublicRead RO
snmp-server community PrivateWrite RW
snmp-server host 10.0.0.5 version 3 priv AuthPass123
ntp authentication-key 1 md5 NtpSharedKey 7
crypto isakmp key MyPreSharedKey address 203.0.113.9
tacacs-server key TacacsSecret99
radius-server key 7 110A1016141D
ip ftp password FtpPassword1
line vty 0 4
 password VtyLinePass
key chain EIGRP-KEYS
 key 1
  key-string RoutingKey42
interface Tunnel0
 ipsec profile PROF
 pre-shared-key TunnelPSK2026
wlan guest 2 guest-ssid
 security wpa psk set-key ascii0 WifiPassword9
username api password 0 PlainTextPass
set snmp community read-only WriteString
/interface wireguard peers add private-key=\"aGVsbG8gd29ybGQgdGhpcyBpcyBhIGtleQ==\"
/user add name=ops password=\"RouterOsPass\"
";
        let redactor = Redactor::new();
        let once = redactor.redact(configuration);
        let twice = redactor.redact(&once);
        assert_eq!(twice, once, "a second pass changed the text");

        // Every line survives, in order — nothing was dropped on the way.
        assert_eq!(
            once.lines().count(),
            configuration.lines().count(),
            "lines went missing:\n{once}"
        );
        assert!(once.contains("hostname CORE-SW1"));
        assert!(once.contains("line vty 0 4"));
        assert!(once.ends_with('\n'));

        // And it did its job: none of the secrets is still there.
        for secret in [
            "Q8Fh2jKpL9vXcB3nD7wQe1",
            "070C285F4D06",
            "PublicRead",
            "PrivateWrite",
            "AuthPass123",
            "NtpSharedKey",
            "MyPreSharedKey",
            "TacacsSecret99",
            "110A1016141D",
            "FtpPassword1",
            "VtyLinePass",
            "RoutingKey42",
            "TunnelPSK2026",
            "WifiPassword9",
            "PlainTextPass",
            "WriteString",
            "RouterOsPass",
        ] {
            assert!(
                !once.contains(secret),
                "`{secret}` was left in the clear:\n{once}"
            );
        }

        // Every placeholder is whole: `<secret:` followed by digits and `>`,
        // never nested and never with a rule's leftovers inside it.
        assert!(
            !twice.contains("<secret:<"),
            "a placeholder was nested: {twice}"
        );
        for (index, _) in twice.match_indices("<secret:") {
            let rest = &twice[index + "<secret:".len()..];
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            assert!(
                !digits.is_empty() && rest[digits.len()..].starts_with('>'),
                "a placeholder is malformed at {index}: {:?}",
                &twice[index..(index + 24).min(twice.len())]
            );
        }
    }
}
