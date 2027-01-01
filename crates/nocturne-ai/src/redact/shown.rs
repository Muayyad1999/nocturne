//! What the commands that show something print, of every make but RouterOS
//! ([`super::printed`]): tables in which only the title of a column says that
//! the word below it is a community or a key.
//!
//! None of this was recorded from a device here: where each title is from,
//! and which were not looked up, stands beside its source in the corpus
//! (`tests/secrets/corpus.txt`).

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::printed::cell;
use super::rules::{Sure, is_one};
use super::spans::{already_masked, line_end};

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a built-in rule compiles")
}

/// A line of titles that has a column of secrets; the title of that column is
/// the group, and what may stand before the next column's the one behind it.
static TITLES: LazyLock<Regex> = LazyLock::new(|| {
    regex(concat!(
        r"(?m)^(?:",
        // IOS, `show crypto isakmp key`
        r"[^\r\n]*Hostname/Address[ \t]+(?P<key>Preshared Key)",
        // NX-OS, `show snmp community` and `show snmp host`
        r"|[ \t]*(?P<group>Community)[ \t]+(?P<group_to>Group / Access)[^\r\n]*",
        r"|[ \t]*Host[ \t]+Port[ \t]+Version[ \t]+Level[ \t]+Type[ \t]+(?P<host>SecName)",
        // ProCurve, `show snmp-server` and `show radius`
        r"|[ \t]*(?P<name>Community Name)[ \t]+(?P<name_to>MIB View)[^\r\n]*",
        r"|[ \t]*Server IP Addr[ \t][^\r\n]*[ \t](?P<server>Encryption Key)(?:[ \t]+(?P<server_to>OOBM)[^\r\n]*)?",
        r")[ \t]*\r?$",
    ))
});

/// A line under the titles that is no row: the rule of a table, or nothing.
static RULE: LazyLock<Regex> = LazyLock::new(|| regex(r"^[-=+| \t\r]*$"));

/// The prompt, and the next command.
static PROMPT: LazyLock<Regex> = LazyLock::new(|| regex(r"^[\w.:/@()-]+[#>](?:[ \t\r]|$|[a-z]+ )"));

/// Huawei and H3C name the group of a community, which is called as it is, and
/// IOS the index.
static GROUP_NAME: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?m)^[ \t]*Community name[ \t]*:[ \t]*(?P<name>\S+)[ \t]*\r?\n(?:[^\r\n]*\r?\n)?[ \t]*(?:Group name|Community Index)[ \t]*:[ \t]*(?P<secret>\S+)",
    )
});

/// A list of communities or keys in JSON, on one line or on one each.
static LIST: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#""(?i:[\w-]*(?:communities|passwords|passphrases|secrets|tokens|psks|(?:private|shared|auth|priv|api)_?keys))"[ \t]*:[ \t]*\[(?P<items>[^\[\]{}]*)"#,
    )
});
static ITEM: LazyLock<Regex> = LazyLock::new(|| regex(r#""(?P<secret>(?:[^"\\\r\n]|\\.)+)""#));

pub(super) fn may_be_in(text: &str) -> bool {
    TITLES.is_match(text)
}

pub(super) fn find(text: &str, found: &mut Vec<Range<usize>>) {
    let mut tables = TITLES.captures_iter(text).peekable();
    while let Some(caps) = tables.next() {
        let Some(whole) = caps.get(0) else { continue };
        // Up to the next one: a table that never ends is read once.
        let end = tables
            .peek()
            .and_then(|next| next.get(0))
            .map_or(text.len(), |next| next.start());
        let column = ["key", "group", "host", "name", "server"]
            .iter()
            .find_map(|name| Some((*name, caps.name(name)?)));
        let Some((name, title)) = column else {
            continue;
        };
        let place = |at: usize| text[whole.start()..at].chars().count();
        let to = caps
            .name(&format!("{name}_to"))
            .map(|next| place(next.start()));
        rows(
            &text[..end],
            whole.end(),
            place(title.start())..to.unwrap_or(usize::MAX),
            name,
            found,
        );
    }
    for caps in LIST.captures_iter(text) {
        let Some(items) = caps.name("items") else {
            continue;
        };
        for item in ITEM.captures_iter(items.as_str()) {
            // The communities of a route are called so as well.
            if let Some(value) = item.name("secret")
                && is_one(Sure::Word, "", value.as_str(), false, "")
            {
                let at = items.start();
                push(text, at + value.start()..at + value.end(), found);
            }
        }
    }
    for caps in GROUP_NAME.captures_iter(text) {
        let (Some(name), Some(group)) = (caps.name("name"), caps.name("secret")) else {
            continue;
        };
        if group.as_str() == name.as_str() || name.as_str().contains("<secret:") {
            push(text, group.range(), found);
        }
    }
}

fn rows(
    text: &str,
    titles: usize,
    column: Range<usize>,
    name: &str,
    found: &mut Vec<Range<usize>>,
) {
    let mut at = titles;
    let mut any = false;
    while at < text.len() {
        let start = at + 1;
        at = line_end(text, start);
        let row = &text[start..at];
        if RULE.is_match(row) {
            // Blank behind the last row, and the table is over.
            if any && row.trim().is_empty() {
                return;
            }
            continue;
        }
        if PROMPT.is_match(row) {
            return;
        }
        any = true;
        // The name of a person, which version 3 has in this place.
        let version = |word: &str| matches!(word, "v1" | "v2c" | "1" | "2c");
        if name == "host" && !row.split_whitespace().any(version) {
            continue;
        }
        let to = (column.end < usize::MAX).then_some(column.end);
        if let Some(cell) = cell(row, column.start, to) {
            push(text, start + cell.start..start + cell.end, found);
        }
    }
}

fn push(text: &str, span: Range<usize>, found: &mut Vec<Range<usize>>) {
    let value = &text[span.clone()];
    if !value.is_empty() && !already_masked(value) {
        found.push(span);
    }
}
