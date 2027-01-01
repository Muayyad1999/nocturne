//! Turning command output into rows.
//!
//! A profile picks one parser per command. TextFSM templates (the bundled
//! ntc-templates library, or a template written inline in the profile) cover
//! most table-style output; the parsers here cover the rest: RouterOS's
//! `key=value` listings, `key: value` property sheets, a plain regex with
//! named groups, and JSON for platforms that can emit it.
//!
//! Every parser yields rows of string-keyed JSON values, which is what the
//! mapping expressions in a profile are evaluated against.

use regex::Regex;
use serde_json::{Map, Value};

/// One parsed record.
pub type Row = Map<String, Value>;

/// Make a device's field name usable as an identifier in expressions:
/// `mac-address` → `mac_address`, `CPU Load` → `cpu_load`.
pub fn field_name(raw: &str) -> String {
    let mut name = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            name.push(ch.to_ascii_lowercase());
        } else if !name.ends_with('_') {
            name.push('_');
        }
    }
    let name = name.trim_matches('_').to_string();
    if name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_digit())
    {
        format!("_{name}")
    } else {
        name
    }
}

/// What a listing says, and what of it could not be placed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    pub rows: Vec<Row>,
    /// Each of the rows as the device printed it, without its comment and with
    /// its broken lines put together: what to quote when one makes no sense.
    pub items: Vec<String>,
    /// Lines, as the device printed them, that are no part of any row: an item
    /// in a form this parser does not know, or text outside of all items.
    pub unread: Vec<String>,
}

/// RouterOS `print detail` / `print terse` listings, as rows alone. See
/// [`read_kv`], which also says what it could not read.
pub fn parse_kv(output: &str) -> Vec<Row> {
    read_kv(output).rows
}

/// RouterOS `print detail` / `print terse` listings.
///
/// Each item is an index, its flag letters in a column each, and `key=value`
/// properties. Rows get `index`, `flags`, `comment` and `comments` (its lines,
/// one by one: RouterOS puts a warning of its own on the line before what
/// somebody wrote) in addition to the device's own properties (with `-` turned
/// into `_`).
///
/// The layout decides what a line is, not its words, because a comment or a
/// name can hold anything (recorded from RouterOS 6.49.17 and 7.16.2):
///
/// ```text
/// Flags: X - disabled, A - active, D - dynamic, …
///  2   S  ;;; backup default
///         ;;; a second line somebody typed
///         dst-address=0.0.0.0/0 gateway=10.40.0.99 distance=200
/// 106  C address=10.30.0.200 interface=vlan30-students
/// ```
///
/// * The index ends in the second column, or begins in the first one if it has
///   three digits; then what follows on this line moves to the right, and the
///   lines below it do not. RouterOS 7 lists what cannot be edited (dynamic
///   routes) without an index, which is an empty `index`.
/// * Flag letters may all be lower-case: an inactive static route is `s`.
/// * The comment and the properties begin in the same column. The console cuts
///   a comment longer than itself wherever its edge falls and goes on in the
///   first column. Properties it breaks at a blank, which stays at the end of
///   the line, or else behind a comma or wherever its edge is, and goes on in
///   their column. Where no blank was, none is put in.
/// * A blank line ends an item. None is ever printed inside a comment.
/// * A quoted value holds quotes as they are (`host-name="lab "A" pc"`): it
///   ends where a quote is followed by the next property or by nothing.
/// * Of a property that stands there twice the first counts: the texts other
///   machines chose (a host's name, a neighbour's description) come after the
///   router's own words. Only where the comment is the first property, as
///   `terse` has it, and bare, the last counts.
///
/// Log lines echoed into the session (`17:20:06 echo: system,error …`) and the
/// `Flags:` / `Columns:` legend are not part of any item.
pub fn read_kv(output: &str) -> Listing {
    let mut listing = Listing::default();
    let mut items: Vec<Item> = Vec::new();
    // A comment met before the item it belongs to (table-style listings).
    let mut pending_comment = String::new();
    // RouterOS ends every row of properties with a blank. Without one, this
    // text has lost the blanks at the ends of its lines on the way here.
    let exact = output.lines().any(|line| line.ends_with(' '));
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if let Some(item) = items.last_mut() {
                item.in_comment = false;
            }
            continue;
        }
        if is_log_echo(trimmed) {
            continue;
        }
        if let Some(item) = items.last_mut().filter(|item| item.in_comment) {
            item.comment_line(line, exact);
            continue;
        }
        if indent(line) <= 1 && is_legend(trimmed) {
            continue;
        }
        match Head::of(line, items.last()) {
            Head::Item(mut item) => {
                if !pending_comment.is_empty() && item.comments.is_empty() {
                    item.comments.push(std::mem::take(&mut pending_comment));
                }
                items.push(*item);
            }
            Head::Unknown => listing.unread.push(line.trim_end().to_string()),
            Head::None => match items.last_mut() {
                // A comment on a line of its own announces the next item.
                _ if trimmed.starts_with(COMMENT_MARK) => {
                    pending_comment = comment_text(trimmed).to_string();
                }
                // Left of where the item's properties begin there are none.
                Some(item) if !exact || indent(line) >= item.column => item.push(line, exact),
                _ => listing.unread.push(line.trim_end().to_string()),
            },
        }
    }

    for item in items {
        let Scanned { pairs, rest } = scan_pairs(&item.body);
        let words = [&item.index, &item.flags, item.body.trim_end()];
        let words = words.into_iter().filter(|word| !word.is_empty());
        let printed = words.collect::<Vec<_>>().join(" ");
        // No property at all: a number on a line of its own, or a comment
        // without the item it is about.
        if pairs.is_empty() {
            if !item.body.trim().is_empty() || !split_word(&item.head).1.is_empty() {
                listing.unread.push(item.head);
            }
            continue;
        }
        if let Some(rest) = rest {
            listing.unread.push(rest);
        }
        let last_counts = pairs[0].0 == "comment" && !pairs[0].2;
        let mut row = Row::new();
        row.insert("index".into(), Value::String(item.index));
        row.insert("flags".into(), Value::String(item.flags));
        for (key, value, _) in pairs {
            let name = field_name(&key);
            let value = Value::String(letters(&value));
            // `index` and `flags` are ours: no property is called so.
            if last_counts || !row.contains_key(&name) {
                row.insert(name, value);
            }
        }
        // Behind `;;;` RouterOS writes the text itself, letters and
        // backslashes as they are: there is nothing to turn back.
        let comments: Vec<&str> = item.comments.iter().map(|line| line.trim()).collect();
        let comment = comments.join(" ");
        if !comment.is_empty() && !row.contains_key("comment") {
            row.insert("comment".into(), Value::String(comment));
        }
        let lines = match row.get("comment") {
            Some(_) if comments.is_empty() => row.get("comment").cloned().into_iter().collect(),
            _ => comments.into_iter().map(Value::from).collect(),
        };
        row.insert("comments".into(), Value::Array(lines));
        listing.rows.push(row);
        listing.items.push(printed);
    }
    listing
}

/// Letters outside ASCII that RouterOS wrote as the bytes of their UTF-8, in a
/// property: `jisr-\D8\AC\D8\B3\D8\B1` → `jisr-جسر`.
///
/// A backslash itself it writes as it is, so `C:\temp`, `\\server` and a byte
/// that spells no letter (`caf\E9`) stay as they are printed. A name somebody
/// typed with a backslash and the numbers of a letter behind it cannot be told
/// from that letter.
pub fn letters(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let escape = |at: usize| -> Option<u8> {
        let [b'\\', high, low] = *bytes.get(at..at + 3)? else {
            return None;
        };
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        };
        Some(digit(high)? * 16 + digit(low)?)
    };
    let mut read = String::with_capacity(text.len());
    let mut at = 0;
    let mut kept = 0;
    while at < bytes.len() {
        let mut letter = Vec::with_capacity(4);
        while letter.len() < 4 {
            let Some(byte) = escape(at + 3 * letter.len()).filter(|byte| *byte >= 0x80) else {
                break;
            };
            letter.push(byte);
            if std::str::from_utf8(&letter).is_ok() {
                break;
            }
        }
        match std::str::from_utf8(&letter) {
            Ok(spelled) if !spelled.is_empty() => {
                read.push_str(&text[kept..at]);
                read.push_str(spelled);
                at += 3 * letter.len();
                kept = at;
            }
            _ => at += 1,
        }
    }
    read.push_str(&text[kept..]);
    read
}

/// The first line of a listing that is no part of any row [`read_kv`] reads: a
/// row of a table, which is what RouterOS prints where `detail` is left out or
/// not honoured.
///
/// For a listing that gave no rows. Such a listing is not an empty one: the
/// device has items and this parser cannot read them, and passing that off
/// as "nothing there" would be an answer nobody gave.
pub fn kv_unread_item(output: &str) -> Option<String> {
    let listing = read_kv(output);
    let mut lines = listing.unread.iter().map(|line| line.trim().to_string());
    lines.find(|line| {
        let (index, rest) = split_word(line);
        !index.is_empty() && index.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty()
    })
}

/// The first line of an output that has no part in a listing: neither blank,
/// nor its legend, nor a log line echoed into it.
///
/// For a listing that gave no rows, where an empty listing means something and
/// an answer nobody knows must not be taken for one.
pub fn kv_other_text(output: &str) -> Option<&str> {
    output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !is_legend(line) && !is_log_echo(line))
}

/// One listed item while its lines are being gathered.
struct Item {
    index: String,
    flags: String,
    /// Its first line, to name it by if nothing can be read from it.
    head: String,
    /// Where its comment and its properties begin on the lines after the first.
    column: usize,
    /// The `key=value` text, joined over wrapped lines.
    body: String,
    /// The lines of its comment.
    comments: Vec<String>,
    /// It has shown a comment and no property yet.
    in_comment: bool,
    /// How many bytes its last line had.
    width: usize,
}

/// The narrowest console there is has 80 columns, and RouterOS breaks a line at
/// the last one but one. A shorter line did not end at the edge.
pub(crate) const NARROWEST_CUT: usize = 79;

/// What RouterOS puts in front of a comment.
pub(crate) const COMMENT_MARK: &str = ";;;";

impl Item {
    /// A line after the first one, while the item has shown only its comment.
    fn comment_line(&mut self, line: &str, exact: bool) {
        let text = line.trim_start();
        let begins = indent(line) == self.column;
        if begins && starts_with_pair(text) {
            self.in_comment = false;
            self.push(line, exact);
            return;
        }
        if begins && text.starts_with(COMMENT_MARK) {
            self.comments.push(comment_text(text).to_string());
        } else if let Some(comment) = self.comments.last_mut() {
            // Before RouterOS 6.49 what somebody typed on several lines was
            // printed on several lines, without a sign.
            if self.width < NARROWEST_CUT {
                comment.truncate(comment.trim_end().len());
                comment.push(' ');
                comment.push_str(text);
            } else {
                comment.push_str(line);
            }
        }
        self.width = line.len();
    }

    /// Another line of properties.
    fn push(&mut self, line: &str, exact: bool) {
        let cut = self.body.ends_with([' ', ',']) || (exact && self.width >= NARROWEST_CUT);
        if !self.body.is_empty() && !cut {
            self.body.push(' ');
        }
        self.body.push_str(line.trim_start());
        self.width = line.len();
    }
}

/// What a line is that may be the first of an item.
enum Head {
    Item(Box<Item>),
    /// It is numbered like an item and goes on like none.
    Unknown,
    /// It belongs to what came before it.
    None,
}

impl Head {
    /// `7 DRS ;;; comment`, `0 R name="ether1" …`, or without an index
    /// `   DAc   dst-address=…`.
    fn of(line: &str, before: Option<&Item>) -> Head {
        let at = indent(line);
        let text = line.trim_start();
        let (first, rest) = split_word(text);
        let numbered = at <= 1 && first.chars().all(|c| c.is_ascii_digit());
        let (index, rest) = if numbered { (first, rest) } else { ("", text) };
        let (flags, rest) = split_flags(rest);
        let begins = rest.starts_with(COMMENT_MARK) || starts_with_pair(rest);
        if numbered {
            if !begins && !rest.is_empty() {
                return Head::Unknown;
            }
        } else {
            // Without an index, only flags in the column before the properties
            // tell an item from a wrapped line; and a word is no flags.
            let flagged = flags
                .chars()
                .any(|c| c.is_ascii_uppercase() || matches!(c, '*' | '+'));
            if !flagged || !begins || before.is_some_and(|item| at >= item.column) {
                return Head::None;
            }
        }
        let shift = index.len().saturating_sub(2);
        let comment = rest.starts_with(COMMENT_MARK);
        Head::Item(Box::new(Item {
            index: index.to_string(),
            flags,
            head: line.trim_end().to_string(),
            column: (line.len() - rest.len()).saturating_sub(shift),
            body: if comment { "" } else { rest }.to_string(),
            comments: comment
                .then(|| comment_text(rest).to_string())
                .into_iter()
                .collect(),
            in_comment: comment,
            width: line.len(),
        }))
    }
}

/// How many blanks a line begins with.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// What is behind the `;;;` in front of a comment. A comment may begin with
/// one of its own.
fn comment_text(text: &str) -> &str {
    let text = text.strip_prefix(COMMENT_MARK).unwrap_or(text);
    text.strip_prefix(' ').unwrap_or(text)
}

fn split_word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    match text.split_once(char::is_whitespace) {
        Some((word, rest)) => (word, rest.trim_start()),
        None => (text, ""),
    }
}

/// Split leading flag letters (`R`, `XS`, `D S`, `DAc`, `As +`, `s`) from the
/// rest of the line: words of letters, in front of a comment or a property.
fn split_flags(text: &str) -> (String, &str) {
    let mut flags = String::new();
    let mut rest = text.trim_start();
    loop {
        let (word, after) = split_word(rest);
        let is_flags = !word.is_empty()
            && word.len() <= 8
            && word
                .chars()
                .all(|c| c.is_ascii_alphabetic() || matches!(c, '*' | '+'));
        if !is_flags {
            return (flags, rest);
        }
        flags.push_str(word);
        rest = after;
    }
}

/// Whether the text begins with a `key=` token.
fn starts_with_pair(text: &str) -> bool {
    let (word, _) = split_word(text);
    word.split_once('=').is_some_and(|(key, _)| is_key(key))
}

fn is_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// `Flags: X - disabled, …`, `Columns: …`, a table header, or a wrapped
/// piece of the flag legend (`C - connect, S - static`).
fn is_legend(line: &str) -> bool {
    if line.starts_with("Flags:") || line.starts_with("Columns:") || line.starts_with('#') {
        return true;
    }
    let mut chars = line.chars();
    matches!(
        (chars.next(), chars.next(), chars.next(), chars.next()),
        (Some(letter), Some(' '), Some('-'), Some(' ')) if letter.is_ascii_alphabetic() || matches!(letter, '*' | '+')
    )
}

/// A log line echoed into the session: `17:20:06 echo: system,error,critical …`.
pub(crate) fn is_log_echo(line: &str) -> bool {
    let Some((before, _)) = line.split_once(" echo: ") else {
        return false;
    };
    // The time of day, optionally after a date (`jan/02 17:20:06`).
    before.split_whitespace().count() <= 2
        && before.split_whitespace().next_back().is_some_and(|time| {
            time.len() == 8
                && time.chars().enumerate().all(|(at, c)| {
                    if at == 2 || at == 5 {
                        c == ':'
                    } else {
                        c.is_ascii_digit()
                    }
                })
        })
}

/// The properties of an item: name, value, and whether the value was quoted.
struct Scanned {
    pairs: Vec<(String, String, bool)>,
    /// Text between or in front of them that is no property.
    rest: Option<String>,
}

/// Scan `key=value` pairs. A value runs until the next ` key=`, so that one
/// with blanks in it survives; a quoted one until the quote in front of that,
/// because RouterOS does not mark the quotes inside.
fn scan_pairs(text: &str) -> Scanned {
    let mut pairs = Vec::new();
    let mut rest = None;
    // What stands in front of the first property, if it is not one.
    let first = if starts_with_pair(text) {
        Some(text.len() - text.trim_start().len())
    } else {
        next_key_start(text, 0)
    };
    let skipped = text[..first.unwrap_or(text.len())].trim();
    if !skipped.is_empty() {
        rest = Some(skipped.to_string());
    }
    let Some(mut position) = first else {
        return Scanned { pairs, rest };
    };
    while let Some(equals) = text[position..].find('=').map(|offset| position + offset) {
        let key = text[position..equals].trim().to_string();
        let value_start = equals + 1;
        let end = if text[value_start..].starts_with('"') {
            closing_quote(text, value_start + 1)
        } else {
            None
        };
        match end {
            Some(quote) => {
                // Older releases marked the quotes inside.
                let value = text[value_start + 1..quote].replace("\\\"", "\"");
                pairs.push((key, value, true));
                position = quote + 1;
            }
            None => {
                let end = next_key_start(text, value_start).unwrap_or(text.len());
                let value = text[value_start..end].trim();
                pairs.push((key, value.to_string(), false));
                position = end;
            }
        }
    }
    Scanned { pairs, rest }
}

/// The quote that ends a quoted value: the first with the next property behind
/// it, or nothing.
fn closing_quote(text: &str, from: usize) -> Option<usize> {
    text[from..]
        .match_indices('"')
        .map(|(offset, _)| from + offset)
        .find(|quote| {
            let after = &text[quote + 1..];
            after.trim().is_empty()
                || (after.starts_with(char::is_whitespace) && starts_with_pair(after))
        })
}

/// Byte offset where the next ` key=` begins at or after `from`.
fn next_key_start(text: &str, from: usize) -> Option<usize> {
    let mut search = from;
    while let Some(equals) = text[search..].find('=').map(|offset| search + offset) {
        let before = &text[from..equals];
        if let Some(space) = before.rfind(char::is_whitespace)
            && is_key(&before[space + 1..])
        {
            return Some(from + space);
        }
        search = equals + 1;
    }
    None
}

/// A property sheet of `key: value` lines (RouterOS `/system resource print`,
/// many `show … detail` outputs) → one row.
pub fn parse_colon(output: &str) -> Vec<Row> {
    let mut row = Row::new();
    for line in output.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let name = field_name(key);
        if name.is_empty() || key.trim().contains("  ") {
            continue;
        }
        row.entry(name)
            .or_insert_with(|| Value::String(value.trim().to_string()));
    }
    if row.is_empty() {
        Vec::new()
    } else {
        vec![row]
    }
}

/// Every match of `pattern` becomes a row of its named groups.
pub fn parse_regex(pattern: &Regex, output: &str) -> Vec<Row> {
    let names: Vec<&str> = pattern.capture_names().flatten().collect();
    pattern
        .captures_iter(output)
        .map(|caps| {
            names
                .iter()
                .map(|name| {
                    let value = caps
                        .name(name)
                        .map(|found| found.as_str().trim())
                        .unwrap_or_default();
                    ((*name).to_string(), Value::String(value.to_string()))
                })
                .collect()
        })
        .collect()
}

/// JSON output. `path` selects the rows: dot-separated keys, `*` for "every
/// element / every value"; empty means the document itself.
pub fn parse_json(output: &str, path: &str) -> Result<Vec<Row>, String> {
    // Devices like to print a banner or the echoed command before the JSON.
    let start = output
        .find(['{', '['])
        .ok_or("the output contains no JSON")?;
    let document: Value = serde_json::from_str(output[start..].trim())
        .map_err(|err| format!("invalid JSON: {err}"))?;
    let mut selected = vec![document];
    for segment in path.split('.').filter(|segment| !segment.is_empty()) {
        let mut next = Vec::new();
        for value in selected {
            match (segment, value) {
                ("*", Value::Array(items)) => next.extend(items),
                ("*", Value::Object(map)) => {
                    next.extend(map.into_iter().map(|(key, mut value)| {
                        // Keep the map key, which is usually the interesting name.
                        if let Value::Object(inner) = &mut value {
                            inner.entry("_key").or_insert(Value::String(key));
                        }
                        value
                    }))
                }
                (key, Value::Object(mut map)) => next.extend(map.remove(key)),
                (key, Value::Array(items)) => {
                    next.extend(items.into_iter().filter_map(|item| match item {
                        Value::Object(mut map) => map.remove(key),
                        _ => None,
                    }));
                }
                _ => {}
            }
        }
        selected = next;
    }
    let mut rows = Vec::new();
    for value in selected {
        match value {
            Value::Object(map) => rows.push(map),
            Value::Array(items) => rows.extend(items.into_iter().filter_map(|item| match item {
                Value::Object(map) => Some(map),
                _ => None,
            })),
            _ => {}
        }
    }
    Ok(rows)
}

/// The bundled ntc-templates template(s) a step's parser stands for.
///
/// `name` is `auto` (resolve `command` through the ntc index for `platform`,
/// the way ntc-templates does) or the name of one template. The error says
/// what to change in the profile.
pub fn ntc_templates(
    platform: Option<&str>,
    command: &str,
    name: &str,
) -> Result<Vec<&'static str>, String> {
    use nocturne_textfsm::ntc;

    let name = name.trim();
    let names: Vec<&'static str> = if name == "auto" {
        let Some(platform) = platform.filter(|platform| !platform.is_empty()) else {
            return Err(
                "`auto` needs the profile's `ntc_platform` (the platform's name in the ntc-templates index, e.g. `cisco_ios`)"
                    .into(),
            );
        };
        match ntc::find_all(platform, command) {
            Some(names) => names.to_vec(),
            None if ntc::platforms().iter().any(|known| known == platform) => {
                return Err(format!(
                    "ntc-templates has no template for `{command}` on `{platform}`; name one with `{{ntc: <template>}}` or use another parser"
                ));
            }
            None => {
                return Err(format!(
                    "ntc-templates does not know the platform `{platform}` (set by `ntc_platform`); the nearest is `{}`",
                    nearest(platform, ntc::platforms().iter().map(String::as_str))
                ));
            }
        }
    } else {
        let name = name.strip_suffix(".textfsm").unwrap_or(name);
        match ntc::template_names().find(|known| *known == name) {
            Some(known) => vec![known],
            None => {
                return Err(format!(
                    "there is no bundled ntc-templates template called `{name}`; the nearest is `{}`",
                    nearest(name, ntc::template_names())
                ));
            }
        }
    };
    for name in &names {
        match ntc::template(name) {
            Ok(Some(_)) => {}
            Ok(None) => return Err(format!("the template `{name}` is missing from the bundle")),
            Err(err) => return Err(format!("the template `{name}` does not compile: {err}")),
        }
    }
    Ok(names)
}

/// The candidate closest to `wanted` by edit distance, for "did you mean".
fn nearest<'a>(wanted: &str, candidates: impl Iterator<Item = &'a str>) -> &'a str {
    candidates
        .min_by_key(|candidate| edit_distance(wanted, candidate))
        .unwrap_or_default()
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let substitution = previous + usize::from(ca != *cb);
            previous = row[j + 1];
            row[j + 1] = substitution.min(previous + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// Run bundled ntc-templates over the output (see [`ntc_templates`] for `name`).
pub fn parse_ntc(
    platform: Option<&str>,
    command: &str,
    name: &str,
    output: &str,
) -> Result<Vec<Row>, String> {
    use nocturne_textfsm::ntc;

    let names = ntc_templates(platform, command, name)?;
    let records = if name.trim() == "auto" {
        // Through the index, so that commands covered by several templates are merged as upstream does.
        ntc::parse(platform.unwrap_or_default(), command, output)
            .map_err(|err| format!("{}: {err}", names.join(" + ")))?
            .unwrap_or_default()
    } else {
        let mut records = Vec::new();
        for name in &names {
            let template = ntc::template(name)
                .map_err(|err| format!("{name}: {err}"))?
                .ok_or_else(|| format!("the template `{name}` is missing from the bundle"))?;
            records.extend(
                template
                    .run(output)
                    .map_err(|err| format!("{name}: {err}"))?,
            );
        }
        records
    };
    Ok(records.into_iter().map(textfsm_row).collect())
}

/// Run a TextFSM template written in the profile.
pub fn parse_textfsm(template: &str, output: &str) -> Result<Vec<Row>, String> {
    let template = nocturne_textfsm::Template::parse(template).map_err(|err| err.to_string())?;
    let records = template.run(output).map_err(|err| err.to_string())?;
    Ok(records.into_iter().map(textfsm_row).collect())
}

fn textfsm_row(record: nocturne_textfsm::Record) -> Row {
    record
        .into_iter()
        .map(|(name, value)| {
            let value = match value {
                nocturne_textfsm::Value::Text(text) => Value::String(text),
                nocturne_textfsm::Value::List(items) => {
                    Value::Array(items.into_iter().map(Value::String).collect())
                }
            };
            (name, value)
        })
        .collect()
}

/// The whole output as a single row with one field, `output`.
pub fn parse_raw(output: &str) -> Vec<Row> {
    let mut row = Row::new();
    row.insert("output".into(), Value::String(output.to_string()));
    vec![row]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn routeros_detail_listing_with_wrapped_lines_flags_and_comments() {
        let output = r#"Flags: D - dynamic, X - disabled, R - running, S - slave
 0  R  ;;; uplink to ISP
       name="ether1" default-name="ether1" mtu=1500 l2mtu=1598
       mac-address=4C:5E:0C:AA:BB:01 arp=enabled

 1   S name="ether2" default-name="ether2" mtu=1500
       mac-address=4C:5E:0C:AA:BB:02

 2 XS  name="ether 5 \"spare\"" mtu=1500
"#;
        let rows = parse_kv(output);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["index"], "0");
        assert_eq!(rows[0]["flags"], "R");
        assert_eq!(rows[0]["comment"], "uplink to ISP");
        assert_eq!(rows[0]["name"], "ether1");
        assert_eq!(rows[0]["default_name"], "ether1");
        assert_eq!(rows[0]["mac_address"], "4C:5E:0C:AA:BB:01");
        assert_eq!(rows[0]["arp"], "enabled");
        assert_eq!(rows[1]["flags"], "S");
        assert_eq!(rows[2]["flags"], "XS");
        assert_eq!(rows[2]["name"], "ether 5 \"spare\"");
    }

    #[test]
    fn a_listing_printed_as_a_table_is_told_from_an_empty_one() {
        // Written by hand, in the shape RouterOS gives a listing without
        // `detail`: a header and one row per item. Nothing recorded.
        let table = "Flags: X - disabled, I - invalid \n #   NAME    PARENT  PACKET-MARK  BYTES  PACKETS  DROPPED\n 0   wan-up  ether1  all          1000   10       1\n 1 X old     global  legacy       0      0        0\n";
        assert_eq!(parse_kv(table), Vec::<Row>::new());
        assert_eq!(
            kv_unread_item(table).as_deref(),
            Some("0   wan-up  ether1  all          1000   10       1")
        );
        // RouterOS 7 names the columns first.
        let v7 =
            "Columns: NAME, PARENT, BYTES\n#  NAME    PARENT  BYTES\n0  wan-up  ether1  1000\n";
        assert_eq!(
            kv_unread_item(v7).as_deref(),
            Some("0  wan-up  ether1  1000")
        );

        // An empty listing, and one in the form the parser reads, have none.
        for readable in [
            "",
            "Flags: X - disabled, I - invalid \n",
            " 0   name=\"wan-up\" parent=ether1 bytes=1000\n",
            " 0 X ;;; kept for later\n     name=\"old\" parent=global\n",
            // A number on a line of its own is not an item either.
            "0\n 12 \n",
            "17:20:06 echo: system,error,critical login failure for user admin\n",
        ] {
            assert_eq!(kv_unread_item(readable), None, "{readable:?}");
        }
    }

    #[test]
    fn routeros_terse_listing_keeps_spaces_in_bare_values() {
        let output = " 0 D address=10.0.20.1/24 network=10.0.20.0 interface=vlan20 actual-interface=vlan20\n 1   address=192.168.88.1/24 comment=default LAN address network=192.168.88.0 interface=bridge\n";
        let rows = parse_kv(output);
        assert_eq!(rows[0]["flags"], "D");
        assert_eq!(rows[0]["address"], "10.0.20.1/24");
        assert_eq!(rows[0]["actual_interface"], "vlan20");
        assert_eq!(rows[1]["flags"], "");
        assert_eq!(rows[1]["comment"], "default LAN address");
        assert_eq!(rows[1]["network"], "192.168.88.0");
        assert_eq!(rows[1]["interface"], "bridge");
    }

    #[test]
    fn routeros_v7_items_without_an_index_and_lower_case_flags() {
        // Taken from the ntc-templates capture of `ip route print terse`: RouterOS 6 and 7
        // lines side by side, with a log line echoed into the session.
        let output = " 0 A S  dst-address=0.0.0.0/0 gateway=23.90.232.243 gateway-status=23.90.232.243 reachable via  pppoe-out1 distance=10 scope=30 target-scope=10 \n 1  Db  dst-address=0.0.0.0/0 gateway=23.90.232.243 distance=20 scope=40 target-scope=10 bgp-origin=incomplete received-from=23.90.232.243-peer \n17:20:06 echo: system,error,critical login failure for user admin from 65.160.140.13 via ssh\n 2  DS  dst-address=0.0.0.0/0 gateway=pppoe-out1 gateway-status=pppoe-out1 reachable distance=100 scope=30 target-scope=10 \nDAc dst-address=192.168.1.0/24 routing-table=main gateway=bridge-lan immediate-gw=bridge-lan distance=0 scope=10 suppress-hw-offload=no local-address=192.168.1.254%bridge-lan\nDAv dst-address=0.0.0.0/0 routing-table=main pref-src= gateway=pppoe-out1 immediate-gw=pppoe-out1 distance=100 scope=30 target-scope=10 vrf-interface=pppoe-out1 suppress-hw-offload=no\n";
        let rows = parse_kv(output);
        assert_eq!(rows.len(), 5, "{rows:#?}");
        assert_eq!(rows[0]["flags"], "AS");
        assert_eq!(
            rows[0]["gateway_status"],
            "23.90.232.243 reachable via  pppoe-out1"
        );
        assert_eq!(rows[1]["flags"], "Db");
        assert_eq!(
            rows[1]["received_from"], "23.90.232.243-peer",
            "the echoed log line is not part of the item"
        );
        assert_eq!(
            (&rows[2]["index"], &rows[2]["flags"]),
            (&json!("2"), &json!("DS"))
        );
        assert_eq!(
            (&rows[3]["index"], &rows[3]["flags"]),
            (&json!(""), &json!("DAc"))
        );
        assert_eq!(rows[3]["dst_address"], "192.168.1.0/24");
        assert_eq!(rows[3]["local_address"], "192.168.1.254%bridge-lan");
        assert_eq!(rows[4]["flags"], "DAv");
        assert_eq!(rows[4]["pref_src"], "");
        assert_eq!(rows[4]["gateway"], "pppoe-out1");

        // The same in `print detail` layout, with the legend wrapped by a narrow terminal.
        let detail = "Flags: D - dynamic; X - disabled, I - inactive, A - active; \nc - connect, s - static, r - rip, b - bgp, o - ospf, d - dhcp; + - ecmp \n   DAd   dst-address=0.0.0.0/0 routing-table=main gateway=192.168.88.1 \n         immediate-gw=192.168.88.1%ether1 distance=1 scope=30 target-scope=10 \n\n   DAc+  dst-address=192.168.88.0/24 routing-table=main gateway=bridge \n         immediate-gw=bridge local-address=192.168.88.2%bridge distance=0 \n\n 0  As   dst-address=10.0.0.0/8 routing-table=main gateway=192.168.88.254 \n         immediate-gw=192.168.88.254%bridge distance=1 scope=30 \n";
        let rows = parse_kv(detail);
        assert_eq!(rows.len(), 3, "{rows:#?}");
        assert_eq!(rows[0]["flags"], "DAd");
        assert_eq!(rows[0]["immediate_gw"], "192.168.88.1%ether1");
        assert_eq!(rows[1]["flags"], "DAc+");
        assert_eq!(rows[1]["distance"], "0");
        assert_eq!(
            (&rows[2]["index"], &rows[2]["flags"]),
            (&json!("0"), &json!("As"))
        );
    }

    #[test]
    fn routeros_comments_may_span_lines() {
        // From the ntc-templates capture of `interface print detail`.
        let output = " 6 D S name=\"lte1\" type=\"lte\" mtu=1500\n\n 7 DRS ;;; very very long\nmultiline description \n       name=\"pptp-out1\" type=\"pptp-out\" mtu=1450 actual-mtu=1450\n \n 8  RS ;;; Free Wi-Fi HTTPS\n       name=\"pptp-to-AH1100-HS\" type=\"pptp-out\" mtu=1596 \n";
        let rows = parse_kv(output);
        assert_eq!(rows.len(), 3, "{rows:#?}");
        assert_eq!(rows[0]["flags"], "DS");
        assert_eq!(rows[1]["comment"], "very very long multiline description");
        assert_eq!(rows[1]["name"], "pptp-out1");
        assert_eq!(rows[1]["actual_mtu"], "1450");
        assert_eq!(rows[2]["comment"], "Free Wi-Fi HTTPS");
        assert_eq!(rows[2]["name"], "pptp-to-AH1100-HS");

        // A comment line that happens to start with a number or capitals is still a comment.
        let tricky = " 0 R ;;; uplink\n3 switches behind this port\nTO BE REPLACED\n     name=\"ether1\" mtu=1500\n 1 X name=\"ether2\" mtu=1500\n";
        let rows = parse_kv(tricky);
        assert_eq!(rows.len(), 2, "{rows:#?}");
        assert_eq!(
            rows[0]["comment"],
            "uplink 3 switches behind this port TO BE REPLACED"
        );
        assert_eq!(rows[1]["name"], "ether2");
    }

    #[test]
    fn property_sheets_become_one_row() {
        let output = "                   uptime: 2w3d4h5m6s\n                  version: 7.15.3 (stable)\n               build-time: 2024-07-24 10:39:01\n              free-memory: 1010.0MiB\n                 cpu-load: 5%\n             architecture-name: arm\n";
        let rows = parse_colon(output);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["uptime"], "2w3d4h5m6s");
        assert_eq!(rows[0]["version"], "7.15.3 (stable)");
        assert_eq!(rows[0]["build_time"], "2024-07-24 10:39:01");
        assert_eq!(rows[0]["cpu_load"], "5%");
        assert!(parse_colon("no properties here").is_empty());
    }

    #[test]
    fn regex_rows_use_named_groups() {
        let pattern =
            Regex::new(r"(?m)^(?P<VLAN>\d+)\s+(?P<NAME>\S+)\s+(?P<STATUS>active|suspended)")
                .unwrap();
        let rows = parse_regex(
            &pattern,
            "1    default   active\n30   Voice     active\nxx\n",
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(
            Value::Object(rows[1].clone()),
            json!({"VLAN": "30", "NAME": "Voice", "STATUS": "active"})
        );
    }

    #[test]
    fn json_paths_select_rows() {
        let output = "show interface | json\n{\"interfaces\": {\"Ethernet1\": {\"mtu\": 1500}, \"Ethernet2\": {\"mtu\": 9214}}, \"list\": [{\"a\": 1}, {\"a\": 2}]}";
        let by_name = parse_json(output, "interfaces.*").unwrap();
        assert_eq!(by_name.len(), 2);
        assert_eq!(by_name[0]["_key"], "Ethernet1");
        assert_eq!(by_name[1]["mtu"], 9214);
        assert_eq!(parse_json(output, "list").unwrap().len(), 2);
        assert_eq!(parse_json(output, "").unwrap().len(), 1);
        assert!(parse_json("no json", "").is_err());
        assert!(parse_json("{broken", "").is_err());
    }

    #[test]
    fn ntc_templates_resolve_or_explain() {
        assert_eq!(
            ntc_templates(Some("cisco_ios"), "show version", "auto").unwrap(),
            vec!["cisco_ios_show_version"]
        );
        assert_eq!(
            ntc_templates(None, "anything", "cisco_ios_show_vlan.textfsm").unwrap(),
            vec!["cisco_ios_show_vlan"]
        );
        let no_platform = ntc_templates(None, "show version", "auto").unwrap_err();
        assert!(no_platform.contains("ntc_platform"), "{no_platform}");
        let unknown_platform =
            ntc_templates(Some("cicso_ios"), "show version", "auto").unwrap_err();
        assert!(
            unknown_platform.contains("nearest is `cisco_ios`"),
            "{unknown_platform}"
        );
        let no_template = ntc_templates(Some("cisco_ios"), "show nonsense", "auto").unwrap_err();
        assert!(
            no_template.contains("no template for `show nonsense` on `cisco_ios`"),
            "{no_template}"
        );
        let typo = ntc_templates(None, "", "cisco_ios_show_interface").unwrap_err();
        assert!(
            typo.contains("nearest is `cisco_ios_show_interfaces`"),
            "{typo}"
        );

        let rows = parse_ntc(
            Some("cisco_ios"),
            "sh ip int br",
            "auto",
            "Interface              IP-Address      OK? Method Status                Protocol\nVlan1                  10.0.0.2        YES NVRAM  up                    up\n",
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["INTERFACE"], "Vlan1");
        assert_eq!(rows[0]["IP_ADDRESS"], "10.0.0.2");

        let inline = "Value NAME (\\S+)\nValue List TAGS (\\w+)\n\nStart\n  ^tag ${TAGS}\n  ^${NAME} done -> Record\n";
        let rows = parse_textfsm(inline, "tag a\ntag b\nfirst done\n").unwrap();
        assert_eq!(
            Value::Object(rows[0].clone()),
            json!({"NAME": "first", "TAGS": ["a", "b"]})
        );
        assert!(
            parse_textfsm("Value X (\\S+)\n", "")
                .unwrap_err()
                .contains("line")
        );
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }

    #[test]
    fn field_names_are_identifier_safe() {
        assert_eq!(field_name("mac-address"), "mac_address");
        assert_eq!(field_name("  CPU Load (%) "), "cpu_load");
        assert_eq!(field_name("2ghz-channel"), "_2ghz_channel");
    }

    #[test]
    fn junk_does_not_panic() {
        for junk in [
            "",
            "=",
            "= = =",
            "a=\"unterminated",
            "0",
            "0 ",
            "  ;;; only comment",
            "\u{0}\u{1f}=x",
            "1 R name=\"a\\",
        ] {
            let _ = parse_kv(junk);
            let _ = parse_colon(junk);
        }
    }

    /// One item as RouterOS prints it with `detail` on a console this wide. The
    /// layout is the one recorded from 6.49.17 and 7.16.2; see [`read_kv`].
    fn printed(
        index: usize,
        flags: &str,
        comment: &str,
        pairs: &[(&str, String)],
        width: usize,
    ) -> String {
        let column = 7;
        let mut out = format!("{index:>2} {flags:<3} ");
        if index > 99 {
            assert_eq!(out.len(), column + 1, "what has no blank in front moves");
        }
        let words = |line: &mut String, out: &mut String, text: &str| {
            for word in text.split_inclusive(' ') {
                if line.len() + word.trim_end().len() >= width && line.trim() != "" {
                    out.push_str(line);
                    out.push('\n');
                    *line = " ".repeat(column);
                }
                line.push_str(word);
            }
        };
        let mut line = std::mem::take(&mut out);
        if !comment.is_empty() {
            line.push_str(";;; ");
            // Cut at the edge, whatever stands there, and on in the first column.
            for letter in comment.chars() {
                if line.len() + letter.len_utf8() > width {
                    out.push_str(&line);
                    out.push('\n');
                    line.clear();
                }
                line.push(letter);
            }
            out.push_str(&line);
            out.push('\n');
            line = " ".repeat(column);
        }
        for (key, value) in pairs {
            words(&mut line, &mut out, &format!("{key}={value} "));
        }
        out.push_str(&line);
        out.push_str("\n\n");
        out
    }

    #[test]
    fn every_item_printed_is_read_whatever_its_names_and_comments_hold() {
        let names = [
            "ether1",
            "a b",
            "b\u{fc}ro",
            "\u{62c}\u{633}\u{631} 7",
            "C:\\temp",
            "lab \"A\" pc",
            "12 X",
            "R",
            "",
            "x;;;y",
            "100%",
            "D - dynamic",
            "\u{1f4e1}",
        ];
        let comments = [
            "",
            "",
            "uplink",
            "0 R name of it",
            "Flags: X - disabled",
            ";;; twice",
            "a=b and c=d",
            "\u{645}\u{643}\u{62a}\u{628} \u{627}\u{644}\u{645}\u{62f}\u{64a}\u{631}",
            "a very long remark somebody typed about this port, which goes on and on, far past the edge of any console there is, 3 R and DRS included",
        ];
        let flags = ["", "R", "X", "RS", "DRS", "XI"];
        // Numbers that look picked by chance and are the same each time.
        let mut seed: usize = 7;
        let mut pick = |of: usize| {
            seed = (seed.wrapping_mul(1_103_515_245).wrapping_add(12_345)) & 0x7fff_ffff;
            (seed >> 12) % of
        };
        for count in [0, 1, 2, 9, 11, 99, 100, 101, 130] {
            let width = [80, 97, 131, 200][pick(4)];
            let mut output =
                "Flags: D - dynamic, X - disabled, R - running, S - slave \n".to_string();
            let mut wanted = Vec::new();
            for index in 0..count {
                let item = (
                    names[pick(names.len())],
                    comments[pick(comments.len())],
                    flags[pick(flags.len())],
                );
                // The way each of the two writes letters in a property.
                let bytes: String = item
                    .0
                    .bytes()
                    .map(|byte| match byte {
                        0x80.. => format!("\\{byte:02X}"),
                        _ => char::from(byte).to_string(),
                    })
                    .collect();
                let pairs = [
                    ("name", format!("\"{bytes}\"")),
                    ("mtu", "1500".to_string()),
                    ("mac-address", "02:AA:00:00:00:01".to_string()),
                    ("type", "\"vlan\"".to_string()),
                ];
                output.push_str(&printed(index, item.2, item.1, &pairs, width));
                wanted.push(item);
            }
            let listing = read_kv(&output);
            assert_eq!(listing.unread, Vec::<String>::new(), "{output}");
            assert_eq!(listing.rows.len(), count, "{output}");
            for (index, (row, (name, comment, flags))) in
                listing.rows.iter().zip(&wanted).enumerate()
            {
                assert_eq!(row["index"], index.to_string());
                assert_eq!(row["name"], *name, "{output}");
                assert_eq!(row["flags"], *flags);
                assert_eq!(
                    row.get("comment").map_or("", |c| c.as_str().unwrap()),
                    *comment
                );
                assert_eq!(row["mac_address"], "02:AA:00:00:00:01");
            }
        }
    }

    #[test]
    fn letters_are_put_together_from_their_bytes_and_other_backslashes_stay() {
        // The names as 7.16.2 printed them (CHR, 1 January 2027).
        assert_eq!(
            letters("jisr-\\D8\\AC\\D8\\B3\\D8\\B1"),
            "jisr-\u{62c}\u{633}\u{631}"
        );
        assert_eq!(letters("b\\C3\\BCro"), "b\u{fc}ro");
        assert_eq!(letters("\\F0\\9F\\93\\A1 mast"), "\u{1f4e1} mast");
        for plain in [
            "C:\\temp",
            "\\\\server\\AB",
            "caf\\E9",
            "\\D8",
            "\\D8\\41",
            "a\\",
            "\\C3\\",
            "\\c3\\bc",
            "b\u{fc}ro",
        ] {
            assert_eq!(letters(plain), plain);
        }
    }

    #[test]
    fn a_word_the_console_cut_in_two_is_put_together_without_a_blank() {
        // Cut at the edge inside a word: the line ends without a blank.
        let long = "x".repeat(70);
        let first = format!(" 0   ;;; note\n     name=\"{long}");
        let output = format!("{first}yyyyy\n     zzz\" mtu=1500 \n     actual-mtu=1500 \n\n");
        let rows = parse_kv(&output);
        assert_eq!(rows[0]["name"], format!("{long}yyyyyzzz"));
        assert_eq!(rows[0]["actual_mtu"], "1500");
    }

    #[test]
    fn what_is_no_part_of_an_item_is_named_and_not_dropped() {
        let listing = read_kv(
            " 0 R name=\"ether1\" mtu=1500 \n\n 1 R a line in a form nobody knows\n\n 2   name=\"ether2\" \n",
        );
        assert_eq!(listing.rows.len(), 2);
        assert_eq!(listing.unread, [" 1 R a line in a form nobody knows"]);
    }

    #[test]
    fn of_a_property_that_stands_twice_the_routers_own_counts() {
        // A host may call itself `x address=9.9.9.9`.
        let rows = parse_kv(
            " 0   address=10.0.0.5 mac-address=02:AA:00:00:00:05 host-name=\"x address=9.9.9.9\" \n",
        );
        assert_eq!(rows[0]["address"], "10.0.0.5");
        assert_eq!(rows[0]["host_name"], "x address=9.9.9.9");
        let rows = parse_kv(" 0   address=10.0.0.5 host-name=\"y\" address=9.9.9.9\" \n");
        assert_eq!(rows[0]["address"], "10.0.0.5");
    }
}
