//! What RouterOS prints, which is not what it exports.
//!
//! `/export` quotes a value and escapes the quotes in it. `print` puts quotes
//! round a value and leaves those in it as they are (`password="a"b"`),
//! breaks a long one over two lines and says so with nothing but the
//! indentation, writes `print terse` without any quotes, blanks and all, and
//! the short form as a table whose title alone says what stands below it. All
//! of it was seen on a RouterOS 7.16.2 and a 6.49.17; the answers are
//! `tests/secrets/routeros.txt`.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::TOKEN;
use super::rules::is_a_variable;
use super::spans::{already_masked, broken_off, line_end, line_start};

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a built-in rule compiles")
}

/// A property whose value is a secret, up to its `=`.
static PROPERTY: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?:password|passphrase|secret|psk|community|[a-z]-key|[a-z]-key-\d|\bcak|\b(?:raw-)?value)=",
    )
});

/// What ends like one and is none: what everybody may know, the name of a key
/// that lies elsewhere, and which of four keys is in use.
const NO_SECRET: &[&str] = &["public-key", "remote-key", "host-key", "transmit-key"];

/// How a line of `print` begins: with the number of the entry and its flags,
/// or with the indentation of an entry that goes on; then a property.
static LINE: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"^(?:[ \t]*\d+(?:[ \t]+[A-Z*]+)*[ \t]+|[ \t]{2,})(?P<first>[a-z.][a-z0-9.-]*=)")
});

/// The quote that closes a printed value: the line ends behind it, or the
/// next property begins.
static CLOSED: LazyLock<Regex> =
    LazyLock::new(|| regex(r#""(?:[,;)}\]]*[ \t\r]*$|,?[ \t]+(?P<next>[a-z.][a-z0-9.-]*)=)"#));

/// Where a value without quotes ends.
static NEXT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"[ \t]+(?P<next>[a-z.][a-z0-9.-]*)=|[ \t\r]*$"));
/// The same in the list `print as-value` makes.
static NEXT_OF_LIST: LazyLock<Regex> =
    LazyLock::new(|| regex(r";(?P<next>[a-z.][a-z0-9.-]*)=|[ \t\r]*$"));

/// An entry of `/snmp community`, whose name is the secret. What stands
/// behind the name is in no other menu in this order.
static COMMUNITY: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r#"\bname=(?P<secret>"[^\r\n]*?"|[^"\s][^\r\n]*?)\s+(?:disabled=\S+\s+)?addresses=\S*\s+(?:disabled=\S+\s+)?security=(?:none|authorized|private)\b"#,
    )
});

static COMMUNITY_OF_LIST: LazyLock<Regex> =
    LazyLock::new(|| regex(r";name=(?P<secret>[^\r\n]*?);read-access="));

/// A line of a menu that has one entry, and of `print value-list`: the names
/// end in one column, and behind them stand the values of every entry.
static VALUES: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?m)^[ \t]+(?P<name>[a-z][a-z0-9-]*):(?:[ \t]+(?P<values>[^\r\n]*))?\r?$")
});

/// The titles of a table's columns.
static TITLES: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?m)^[ \t]*#[ \t]+[A-Z][A-Z0-9.-]*(?:[ \t]+[A-Z][A-Z0-9.-]*)+[ \t]*\r?$")
});
static TITLE: LazyLock<Regex> = LazyLock::new(|| regex(r"[A-Z][A-Z0-9.-]*"));
static ROW: LazyLock<Regex> = LazyLock::new(|| regex(r"^[ \t]*(?:\d+[ \t]|;;;)|^[ \t]{2,}\S"));

/// Somebody's words about the entry, on a line above it and over all columns.
static REMARK: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[ \t]*(?:\d+[ \t]+(?:[A-Z*]+[ \t]+)*)?;;;"));

/// The secrets a column can hold, for a title the device had no room for
/// (`AUTHENTICATIO...`).
const COLUMNS: &[&str] = &[
    "PASSWORD",
    "SECRET",
    "PASSPHRASE",
    "AUTHENTICATION-KEY",
    "AUTHENTICATION-PASSWORD",
    "AUTH-KEY",
    "ENCRYPTION-KEY",
    "ENCRYPTION-PASSWORD",
    "IPSEC-SECRET",
    "PRE-SHARED-KEY",
    "PRESHARED-KEY",
    "PRIVATE-KEY",
    "TCP-MD5-KEY",
    "TRAP-COMMUNITY",
    "CAK",
    "KEY",
    "PIN",
    "PSK",
    "WPA-PRE-SHARED-KEY",
    "WPA2-PRE-SHARED-KEY",
];

/// How a setting is called whose value is a secret.
static NAMES_A_SECRET: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)pass|pw|secret|token|key|psk|<secret:"));

/// What stands in the column beside it, whose title may be as short
/// (`AUT...` for `md5`).
const KINDS: &[&str] = &[
    "none", "simple", "md5", "sha1", "sha256", "sha384", "sha512",
];

pub(super) fn may_be_in(text: &str) -> bool {
    // Every table of it that has a secret says so in one of these, and the
    // properties are words the rules look for anyway.
    text.contains('#') && TITLES.is_match(text)
        || COMMUNITY.is_match(text)
        || COMMUNITY_OF_LIST.is_match(text)
}

/// One value asked for by its name: the name stands in the command, and the
/// value alone on the next line.
static ASKED_FOR: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?m):put \[[^\r\n]*\bget\b[^\r\n]*[ \t=](?:[a-z0-9-]*(?:password|passphrase|secret|psk)|(?:private|preshared|pre-shared|auth|authentication|encryption|tcp-md5)-key)[ \t]*\][ \t]*\r*\n(?P<secret>[^\r\n]+)",
    )
});

pub(super) fn find(text: &str, found: &mut Vec<Range<usize>>) {
    properties(text, found);
    if text.contains(":put [") {
        for caps in ASKED_FOR.captures_iter(text) {
            if let Some(value) = caps.name("secret") {
                push(text, value.range(), found);
            }
        }
    }
    values(text, found);
    if text.contains("security=") {
        for caps in COMMUNITY
            .captures_iter(text)
            .chain(COMMUNITY_OF_LIST.captures_iter(text))
        {
            if let Some(name) = caps.name("secret") {
                let quotes = usize::from(name.as_str().starts_with('"'));
                push(text, name.start() + quotes..name.end() - quotes, found);
            }
        }
    }
    if text.contains('#') {
        for titles in TITLES.find_iter(text) {
            table(text, titles.range(), found);
        }
    }
}

/// How much of a line is read for the end of a value, and for the properties
/// before it. Every property of a line asks, and a line of a megabyte that a
/// device (or somebody who can make one say things) fills with the beginnings
/// of values took minutes.
const NEAR: usize = 4_000;

fn properties(text: &str, found: &mut Vec<Range<usize>>) {
    // The line of the last one: a list of every entry is one long line, and
    // looking for its ends anew for each property would take all day.
    let (mut start, mut end) = (0, 0);
    let mut of_an_option = false;
    // The end of a line of which the rest is hidden already.
    let mut settled = 0;
    for name in PROPERTY.find_iter(text) {
        let value = name.end();
        if name.start() < settled {
            continue;
        }
        if name.start() >= end {
            start = line_start(text, name.start());
            end = line_end(text, value);
            of_an_option = text[start..end].contains(" code=");
        }
        let named = &text[..value - 1];
        if NO_SECRET.iter().any(|public| named.ends_with(public)) {
            continue;
        }
        let line = &text[start..end];
        let list = line.trim_start().starts_with(".id=*");
        // Of a DHCP option the value is hidden, and of a container's setting
        // whose name asks for it.
        if named.ends_with("value")
            && !of_an_option
            && !is_called_a_secret(
                &text[boundary(text, name.start().saturating_sub(NEAR).max(start))..name.start()],
            )
        {
            continue;
        }
        let Some(first) = LINE
            .captures(line)
            .and_then(|caps| caps.name("first"))
            .map(|first| first.start())
            .or(list.then_some(0))
        else {
            continue;
        };
        let near = boundary(text, (value + NEAR).min(end));
        let quoted = text[value..end].starts_with('"');
        let value = value + usize::from(quoted);
        let before = &text[boundary(text, value.saturating_sub(NEAR).max(start))..value];
        let closes = match (quoted, list) {
            (true, _) => &CLOSED,
            (false, true) => &NEXT_OF_LIST,
            (false, false) => &NEXT,
        };
        let length = ends(closes, text.get(value..near).unwrap_or_default(), before);
        if near < end && length.is_none_or(|length| text[value + length..near].trim().is_empty()) {
            // No value is as long as this. All of the rest may be one, and
            // whatever else the line says is not worth a key.
            push(text, value..end, found);
            settled = end;
            continue;
        }
        if !quoted {
            let length = length.unwrap_or(end - value);
            // The line may be one of an export, which is indented the same.
            let length = length - broken_off(text, &(value..value + length));
            push(text, value..value + length, found);
            continue;
        }
        if let Some(length) = length {
            push(text, value..value + length, found);
            continue;
        }
        // The value was too long for a line, and goes on for as long as the
        // lines stand further in than the properties do. Where they stop
        // before it is closed, the text was cut out of a longer one.
        let mut at = end;
        while at < text.len() {
            let line = &text[at + 1..line_end(text, at + 1)];
            let words = line.trim_start_matches([' ', '\t']);
            if words.trim().is_empty() || line.len() - words.len() <= first {
                break;
            }
            if let Some(length) = ends(&CLOSED, line, "") {
                at += 1 + length;
                break;
            }
            at += 1 + line.len();
        }
        if at > end {
            push(text, value..at, found);
            settled = at;
        }
    }
}

/// The setting whose `key=` stands last in `before`: is its value a secret?
fn is_called_a_secret(before: &str) -> bool {
    before
        .rmatch_indices("key=")
        .find(|(at, _)| before[..*at].ends_with([' ', '\t', ';']))
        .is_some_and(|(at, key)| {
            let name = before[at + key.len()..].trim_start_matches('"');
            let end = name.find([' ', '\t', ';', '"']).unwrap_or(name.len());
            NAMES_A_SECRET.is_match(&name[..end])
        })
}

/// The last place a character begins at, up to `at`.
fn boundary(text: &str, at: usize) -> usize {
    (0..=at)
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0)
}

/// Where the value at the beginning of `rest` ends. A property is printed once
/// in an entry, so what looks like one that stood in the line `before` is a
/// part of the value (`password=a name=b`).
fn ends(end: &Regex, rest: &str, before: &str) -> Option<usize> {
    let entry = &before[before.rfind(".id=").unwrap_or(0)..];
    end.captures_iter(rest)
        .find(|caps| {
            caps.name("next").is_none_or(|next| {
                let next = format!("{}=", next.as_str());
                next == ".id="
                    || !entry
                        .match_indices(&next)
                        .any(|(at, _)| entry[..at].ends_with([' ', '\t', ';']) || at == 0)
            })
        })
        .and_then(|caps| caps.get(0))
        .map(|end| end.start())
}

fn values(text: &str, found: &mut Vec<Range<usize>>) {
    let lines: Vec<_> = VALUES
        .captures_iter(text)
        .filter_map(|caps| {
            let whole = caps.get(0)?;
            let name = caps.name("name")?;
            let column = name.end() - whole.start();
            Some((whole.range(), column, name.as_str(), caps.name("values")))
        })
        .collect();
    let together =
        |a: usize, b: usize| lines[a].0.end + 1 == lines[b].0.start && lines[a].1 == lines[b].1;
    for (at, (_, _, name, values)) in lines.iter().enumerate() {
        let Some(values) = values else { continue };
        let secret = [
            "password",
            "passphrase",
            "secret",
            "psk",
            "community",
            "-key",
        ]
        .iter()
        .any(|word| name.ends_with(word))
            && !NO_SECRET.iter().any(|public| name.ends_with(public));
        // The settings of a container: the name of each stands above its value.
        if *name == "value" && at > 0 && lines[at - 1].2 == "key" && together(at - 1, at) {
            settings(text, lines[at - 1].3, *values, found);
            continue;
        }
        let follows = at + 1 < lines.len() && together(at, at + 1);
        let community = *name == "name" && follows && lines[at + 1].2 == "addresses";
        let in_a_list = follows || at > 0 && together(at - 1, at);
        if community || secret && in_a_list {
            let length = values.as_str().trim_end().len();
            push(text, values.start()..values.start() + length, found);
        }
    }
}

/// The cells of `values` that stand below the name of a secret.
fn settings(
    text: &str,
    names: Option<regex::Match<'_>>,
    values: regex::Match<'_>,
    found: &mut Vec<Range<usize>>,
) {
    static NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"\S+"));
    let Some(names) = names else { return };
    let mut names = NAME.find_iter(names.as_str()).peekable();
    let length = values.as_str().chars().count();
    while let Some(name) = names.next().filter(|name| name.start() < length) {
        let next = names.peek().map(|next| next.start());
        if NAMES_A_SECRET.is_match(name.as_str())
            && let Some(cell) = cell(values.as_str(), name.start(), next)
        {
            let at = values.start();
            push(text, at + cell.start..at + cell.end, found);
        }
    }
}

/// The cells under every title that names a secret.
fn table(text: &str, titles: Range<usize>, found: &mut Vec<Range<usize>>) {
    let head = &text[titles.clone()];
    let all: Vec<(usize, &str)> = TITLE
        .find_iter(head)
        .map(|title| (title.start(), title.as_str()))
        .collect();
    let has = |name: &str| all.iter().any(|(_, title)| *title == name);
    let communities = has("NAME") && has("ADDRESSES") && has("SECURITY");
    let options = has("CODE") && has("VALUE");
    // A container's environment: the KEY is a name, and says what the VALUE is.
    let settings = has("KEY") && has("VALUE");
    let secret: Vec<(usize, Option<usize>, bool)> = all
        .iter()
        .enumerate()
        .filter_map(|(at, (from, title))| {
            let cut = title.trim_end_matches('.');
            let is = if cut.len() < title.len() {
                cut.len() > 2 && COLUMNS.iter().any(|name| name.starts_with(cut))
            } else {
                (COLUMNS.contains(title) && !(settings && *title == "KEY"))
                    || (settings && *title == "VALUE")
                    || (communities && *title == "NAME")
                    || (options && title.ends_with("VALUE"))
            };
            let to = all.get(at + 1).map(|(next, _)| *next);
            is.then_some((*from, to, cut.len() < title.len()))
        })
        .collect();
    if secret.is_empty() {
        return;
    }
    let name = all
        .iter()
        .position(|(_, title)| settings && *title == "KEY")
        .map(|at| (all[at].0, all.get(at + 1).map(|(next, _)| *next)));
    let mut at = titles.end;
    while at < text.len() {
        let start = at + 1;
        at = line_end(text, start);
        let row = &text[start..at];
        if !ROW.is_match(row) {
            break;
        }
        if REMARK.is_match(row) {
            continue;
        }
        if let Some((from, to)) = name
            && !cell(row, from, to).is_some_and(|name| NAMES_A_SECRET.is_match(&row[name]))
        {
            continue;
        }
        let length = row.chars().count();
        for (from, to, cut) in &secret {
            // A title behind the end of the row has nothing under it, and
            // there may be a great many.
            if *from >= length {
                break;
            }
            let Some(cell) = cell(row, *from, *to) else {
                continue;
            };
            let value = row[cell.clone()].trim_matches('"');
            if !(*cut && KINDS.contains(&value)) {
                push(text, start + cell.start..start + cell.end, found);
            }
        }
    }
}

/// What stands in a row between two columns, and what sticks out of it there.
pub(super) fn cell(row: &str, from: usize, to: Option<usize>) -> Option<Range<usize>> {
    // Columns are counted in characters.
    let places: Vec<(usize, char)> = row.char_indices().collect();
    let blank = |at: usize| places.get(at).is_none_or(|(_, ch)| ch.is_whitespace());
    let mut from = from.min(places.len());
    while from > 0 && !blank(from) && !blank(from - 1) {
        from -= 1;
    }
    let mut to = to.unwrap_or(places.len()).min(places.len());
    while to > 0 && !blank(to - 1) && !blank(to) {
        to += 1;
    }
    while from < to && blank(from) {
        from += 1;
    }
    while to > from && blank(to - 1) {
        to -= 1;
    }
    let byte = |at: usize| places.get(at).map_or(row.len(), |(byte, _)| *byte);
    (from < to).then(|| byte(from)..byte(to))
}

fn push(text: &str, span: Range<usize>, found: &mut Vec<Range<usize>>) {
    // Somebody read a part of it by itself and hid that: the value goes on
    // before it and behind it.
    let mut at = span.start;
    for token in TOKEN.find_iter(&text[span.clone()]) {
        push_piece(text, at..span.start + token.start(), found);
        at = span.start + token.end();
    }
    push_piece(text, at..span.end, found);
}

fn push_piece(text: &str, span: Range<usize>, found: &mut Vec<Range<usize>>) {
    let value = &text[span.clone()];
    let start = span.start + (value.len() - value.trim_start().len());
    let value = value.trim_start();
    // `authentication-password= encryption-password=`, and the settings that
    // only say whether there is a key.
    if value.trim_matches('"').is_empty() || matches!(value, "yes" | "no" | "none" | "auto") {
        return;
    }
    if !already_masked(value) && !is_a_variable(value.trim_matches('"')) {
        found.push(start..span.end);
    }
}
