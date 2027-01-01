//! Values: how RouterOS writes them, when two of them are the same, and the one
//! way Nocturne writes them.
//!
//! RouterOS keeps bytes, not letters: Winbox stores a comment in the code page
//! of the computer it runs on, and an export prints each such byte as `\D9`.
//! Inside this module tree a value is therefore a *byte string*: a `String` in
//! which every character stands for one byte. ASCII looks as it always does,
//! nothing is lost, and [`shown`] makes it readable again.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::menus::Menu;

/// What a property is set to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Value {
    /// A byte string, without the quotes and escapes it was written with.
    Is(String),
    /// `!property`: explicitly nothing.
    Unset,
    /// The property alone, which is how a yes is printed in some menus
    /// (`/routing table add fib name=t1`).
    Flag,
}

impl Value {
    pub fn text(&self) -> &str {
        match self {
            Value::Is(text) => text,
            Value::Unset | Value::Flag => "",
        }
    }
}

/// The bytes of what a person or a file wrote.
pub fn bytes(text: &str) -> String {
    text.bytes().map(char::from).collect()
}

/// A byte string for a person to read: letters where the bytes are UTF-8, and
/// RouterOS's own `\D9` where they are not.
pub fn shown(value: &str) -> String {
    let raw: Vec<u8> = value.chars().map(|c| c as u8).collect();
    match String::from_utf8(raw) {
        Ok(text) => text,
        Err(_) => value
            .chars()
            .map(|c| match c {
                c if c.is_ascii() => c.to_string(),
                c => format!("\\{:02X}", c as u32),
            })
            .collect(),
    }
}

/// Read one written value. `Err` says why it is not a plain one.
pub fn unquote(raw: &str) -> Result<String, String> {
    let quoted = raw.starts_with('"');
    let inner = if quoted {
        match raw
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
        {
            Some(inner) if raw.len() >= 2 => inner,
            _ => {
                return Err("a quotation mark is not closed, or something stands behind it".into());
            }
        }
    } else {
        raw
    };
    let mut out = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let Some(next) = chars.next() else {
                    return Err("a backslash stands at the end".into());
                };
                match next {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'a' => out.push('\x07'),
                    'b' => out.push('\x08'),
                    'f' => out.push('\x0c'),
                    'v' => out.push('\x0b'),
                    '_' => out.push(' '),
                    '"' | '\\' | '$' | '?' => out.push(next),
                    hex if hex.is_ascii_hexdigit() => {
                        let low = chars
                            .next()
                            .filter(char::is_ascii_hexdigit)
                            .and_then(|low| low.to_digit(16));
                        match (hex.to_digit(16), low) {
                            (Some(high), Some(low)) => {
                                out.push(char::from((high * 16 + low) as u8));
                            }
                            _ => return Err(format!("`\\{hex}` is half of a byte")),
                        }
                    }
                    other => return Err(format!("`\\{other}` is no escape RouterOS has")),
                }
            }
            '"' => return Err("a quotation mark stands in the middle".into()),
            '$' => return Err("it holds a variable, which only the router can fill in".into()),
            '(' | '[' | '{' if !quoted => {
                return Err("it is an expression, which only the router can work out".into());
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

/// Letters that mean nothing else when they stand without quotes, in an export
/// and on the command line alike.
fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "-_.:/,+@%*!<>&|^~".contains(c)
}

/// Write a value the way both versions take it, in a script and typed by hand.
///
/// A `?` is help on RouterOS 6 even between quotation marks, and letters beyond
/// ASCII typed in a session are thrown away: both are written as bytes, which
/// both versions read (routers 7.16.2 and 6.49.17).
pub fn quote(value: &str) -> String {
    // `<`, `>`, `&`, `|`, `^`, `~` and `*` are operators where an expression is
    // expected, and a leading `!` negates, which is wanted of `!udp` only.
    let bare = !value.is_empty()
        && value.chars().all(plain)
        && !value.contains(['<', '>', '&', '|', '^', '~', '%', '@'])
        && !value.ends_with(['!', ',']);
    if bare {
        value.to_string()
    } else {
        string(value)
    }
}

/// The same, always between quotation marks: what `find` has to compare with.
pub fn string(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '?' => out.push_str("\\3F"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c => {
                let _ = write!(out, "\\{:02X}", (c as u32) & 0xff);
            }
        }
    }
    out.push('"');
    out
}

/// A reference to something that is gone, as version 7 prints it (`*19`).
pub fn dangling(value: &str) -> bool {
    value.len() > 1 && value.starts_with('*') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Thousandths of a second, when the value is a time in any of the ways
/// RouterOS takes one.
pub fn millis(value: &str) -> Option<u64> {
    if value.contains(':') {
        // 1d02:03:04, 02:03:04
        let (days, clock) = match value.split_once('d') {
            Some((days, clock)) => (days.parse::<u64>().ok()?, clock),
            None => (0, value),
        };
        let mut parts = clock.split(':');
        let (h, m, s) = (parts.next()?, parts.next()?, parts.next().unwrap_or("0"));
        if parts.next().is_some() {
            return None;
        }
        let (h, m) = (h.parse::<u64>().ok()?, m.parse::<u64>().ok()?);
        let s: f64 = s.parse().ok()?;
        // Nothing keeps a person from typing a number no clock has.
        let whole = [(days, 86_400_000), (h, 3_600_000), (m, 60_000)]
            .iter()
            .try_fold(0u64, |sum, (many, each)| {
                sum.checked_add(many.checked_mul(*each)?)
            })?;
        return whole.checked_add((s * 1000.0).round() as u64);
    }
    let mut total = 0f64;
    let mut rest = value;
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let number: f64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let (unit, factor) = [
            ("ms", 1.0),
            ("us", 0.001),
            ("w", 604_800_000.0),
            ("d", 86_400_000.0),
            ("h", 3_600_000.0),
            ("m", 60_000.0),
            ("s", 1000.0),
        ]
        .into_iter()
        .find(|(unit, _)| rest.starts_with(unit))
        // A number alone is seconds.
        .unwrap_or(("", 1000.0));
        if unit.is_empty() && !rest.is_empty() {
            return None;
        }
        total += number * factor;
        rest = &rest[unit.len()..];
    }
    Some(total.round() as u64)
}

/// `10M` and `10000000` are one rate.
fn rate(value: &str) -> String {
    value
        .split('/')
        .map(|part| {
            let (number, factor) = match part.chars().last() {
                Some('k') => (&part[..part.len() - 1], 1_000),
                Some('M') => (&part[..part.len() - 1], 1_000_000),
                Some('G') => (&part[..part.len() - 1], 1_000_000_000),
                _ => (part, 1),
            };
            match number.parse::<u64>() {
                Ok(number) => (number.saturating_mul(factor)).to_string(),
                Err(_) => part.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// A network without the host bits somebody left in it, and a single address
/// without its `/32`.
fn network(value: &str, cut: bool) -> String {
    let (not, rest) = match value.strip_prefix('!') {
        Some(rest) => ("!", rest),
        None => ("", value),
    };
    let Some((address, prefix)) = rest.split_once('/') else {
        return value.to_string();
    };
    let Ok(length) = prefix.parse::<u32>() else {
        return value.to_string();
    };
    if let Ok(v4) = address.parse::<std::net::Ipv4Addr>()
        && length <= 32
    {
        if length == 32 {
            return format!("{not}{v4}");
        }
        let mask = if length == 0 {
            0
        } else {
            u32::MAX << (32 - length)
        };
        let kept = if cut {
            u32::from(v4) & mask
        } else {
            u32::from(v4)
        };
        return format!("{not}{}/{length}", std::net::Ipv4Addr::from(kept));
    }
    if let Ok(v6) = address.parse::<std::net::Ipv6Addr>()
        && length <= 128
    {
        if length == 128 {
            return format!("{not}{v6}");
        }
        let mask = if length == 0 {
            0
        } else {
            u128::MAX << (128 - length)
        };
        let kept = if cut {
            u128::from(v6) & mask
        } else {
            u128::from(v6)
        };
        return format!("{not}{}/{length}", std::net::Ipv6Addr::from(kept));
    }
    value.to_string()
}

fn mac(value: &str) -> bool {
    let parts: Vec<&str> = value.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_hexdigit()))
}

/// How the values of one property are told apart. The data is asked once, and
/// then thousands of items can be gone through.
pub struct Reader<'a> {
    menu: &'a Menu,
    property: &'a str,
    free: bool,
    cut: bool,
    time: bool,
    rate: bool,
    set: bool,
    /// A prefix length is left out of it when it is printed.
    short: bool,
}

impl<'a> Reader<'a> {
    pub fn of(menu: &'a Menu, property: &'a str) -> Reader<'a> {
        let known = super::menus::known();
        Reader {
            menu,
            property,
            // The data speaks of the property, not of where it sits in a dotted
            // name: `output.redistribute` has an entry of its own.
            free: known.free.contains(property),
            cut: known.networks.contains(property),
            time: known.times.contains(property),
            rate: known.rates.contains(property),
            set: menu.is_set(property),
            short: menu.find_as.contains_key(property),
        }
    }

    /// Whether there is one way only to write this text, so that another text
    /// is another value.
    pub fn one_way(&self, text: &str) -> bool {
        self.free
            || !(self.time || self.rate || self.short || self.property == "policy")
                && !text.contains(['/', ':', ',', '*'])
    }

    /// The one form every way of writing a value has in common. Two values of
    /// a property are the same exactly when this is.
    pub fn form(&self, value: &Value) -> Value {
        let text = match value {
            Value::Is(text) => text,
            other => return other.clone(),
        };
        if self.one_way(text) {
            return value.clone();
        }
        if dangling(text) {
            return Value::Is("*".into());
        }
        let one = |part: &str| -> String {
            if mac(part) {
                return part.to_ascii_uppercase();
            }
            if self.time
                && let Some(ms) = millis(part)
            {
                return format!("{ms}ms");
            }
            if self.rate {
                return rate(part);
            }
            network(&whole(self.menu, self.property, part), self.cut)
        };
        let mut parts: Vec<String> = text.split(',').map(one).collect();
        if self.set {
            // A list of rights that says what it has not (`!write`) says
            // nothing more than the one that leaves it out.
            if self.property == "policy" {
                parts.retain(|part| !part.starts_with('!'));
            }
            let unique: BTreeSet<String> = parts.into_iter().collect();
            parts = unique.into_iter().collect();
        }
        Value::Is(parts.join(","))
    }
}

/// [`Reader::form`], for one value alone.
pub fn same_form(menu: &Menu, property: &str, value: &Value) -> Value {
    Reader::of(menu, property).form(value)
}

/// One condition of a `find`, or nothing when `find` does not find this
/// property although the item has it.
pub fn condition(menu: &Menu, property: &str, value: &Value) -> Option<String> {
    let known = super::menus::known();
    let text = match value {
        Value::Is(text) if !text.is_empty() => text,
        _ => return None,
    };
    if menu.unfindable.contains(property)
        || menu.secrets.contains_key(property)
        || dangling(text)
        || text.len() > 200
        || text.contains(['\n', '\r'])
    {
        return None;
    }
    if text == "yes" || text == "no" {
        return Some(format!("{property}={text}"));
    }
    if known.free.contains(property) {
        return Some(format!("{property}={}", string(text)));
    }
    if known.times.contains(property) {
        // Times are found only without quotes, and only whole ones.
        return millis(text)
            .filter(|_| text.chars().all(|c| c.is_ascii_alphanumeric()))
            .map(|_| format!("{property}={text}"));
    }
    if text.starts_with("0x") && text[2..].chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("{property}={text}"));
    }
    if text.ends_with("KiB") || text.ends_with("MiB") {
        return None;
    }
    if text.contains(',') {
        if known.lists.contains(property) || menu.sets.contains(property) && property == "policy" {
            let parts: Vec<String> = text.split(',').map(string).collect();
            return Some(format!("{property}=({})", parts.join(",")));
        }
        if !known.printed_lists.contains(property) {
            return None;
        }
    }
    Some(format!(
        "{property}={}",
        string(&whole(menu, property, text))
    ))
}

/// An address with its prefix length, where the router leaves the usual one out
/// when it prints and wants it when it looks: a `/32` of version 4, and the
/// `/64` of an address of version 6.
fn whole(menu: &Menu, property: &str, text: &str) -> String {
    let usual = match menu.find_as.get(property).map(String::as_str) {
        Some("prefix") => 32,
        Some("prefix64") => 64,
        _ => return text.to_string(),
    };
    if text.contains('/') || text.parse::<std::net::IpAddr>().is_err() {
        return text.to_string();
    }
    format!("{text}/{usual}")
}
