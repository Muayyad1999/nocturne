//! Reading RouterOS: an export, or lines a person typed.
//!
//! An export is a script, so this reads the script language as far as a
//! configuration goes: menus, `add`, `set`, `remove`, `move`, quoting, lines
//! that go on behind a backslash, comments. Everything else becomes
//! [`Said::Unread`] with the reason, and is kept word for word: nothing that
//! was read is ever dropped without a word.

use super::value::{self, Value};

/// How a line says which item it means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handle {
    /// A menu that is one set of properties (`/ip dns set servers=…`).
    Only,
    /// By the word behind `set`: a name, an internal number (`*0`), a number in
    /// the list (`0`).
    Word(String),
    Find(Find),
}

/// What a `find` looks for, and what has to be true of its answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Find {
    pub conditions: Vec<Condition>,
    /// How many items it has to find; otherwise the router refuses the line.
    pub count: Option<usize>,
    /// Which of them is meant.
    pub index: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    Is(String, Value),
    /// `!property`: it has none.
    Without(String),
}

/// What one line does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Add {
        properties: Vec<(String, Value)>,
        before: Option<Handle>,
    },
    Set {
        item: Handle,
        properties: Vec<(String, Value)>,
    },
    Remove {
        item: Handle,
    },
    Move {
        item: Handle,
        before: Option<Handle>,
    },
    /// Not understood, and why. The line stands in [`Line::text`].
    Unread(String),
}

/// One line of a configuration or of a change, however many lines of text it
/// took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub menu: String,
    pub said: Said,
    /// As it was written, without the line breaks of an export.
    pub text: String,
}

/// Words that do something. What stands before the first of them is the menu.
const VERBS: [&str; 17] = [
    "add", "set", "remove", "move", "enable", "disable", "comment", "unset", "print", "export",
    "find", "get", "edit", "monitor", "reset", "import", "run",
];

/// Cut a text into statements: at line ends and `;`, but not inside quotation
/// marks or brackets, with the lines that a backslash continues put together.
/// Comments go; what opens and closes a menu in braces comes out on its own.
fn statements(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    let end = |current: &mut String, out: &mut Vec<String>| {
        let said = current.trim();
        if !said.is_empty() {
            out.push(said.to_string());
        }
        current.clear();
    };
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            continue;
        }
        if c == '\\' {
            let mut ahead = chars.clone();
            while ahead.peek() == Some(&'\r') {
                ahead.next();
            }
            if ahead.peek() == Some(&'\n') {
                ahead.next();
                while ahead.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
                    ahead.next();
                }
                chars = ahead;
                continue;
            }
            current.push(c);
            if let Some(next) = chars.next() {
                current.push(next);
            }
            continue;
        }
        if quoted {
            quoted = c != '"';
            current.push(c);
            continue;
        }
        match c {
            '"' => {
                quoted = true;
                current.push(c);
            }
            '#' if current.trim().is_empty() => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '[' | '(' => {
                depth += 1;
                current.push(c);
            }
            ']' | ')' => {
                depth = depth.saturating_sub(1);
                current.push(c);
            }
            // `/ip firewall { filter { add … } }`: a brace behind nothing but
            // a menu opens it. Any other one belongs to what it stands in.
            '{' if depth == 0 && only_a_menu(&current) => {
                end(&mut current, &mut out);
                out.push("{".into());
            }
            '{' => {
                depth += 1;
                current.push(c);
            }
            '}' if depth == 0 => {
                end(&mut current, &mut out);
                out.push("}".into());
            }
            '}' => {
                depth -= 1;
                current.push(c);
            }
            '\n' | ';' if depth == 0 => end(&mut current, &mut out),
            other => current.push(other),
        }
    }
    end(&mut current, &mut out);
    out
}

fn only_a_menu(text: &str) -> bool {
    let text = text.trim();
    (text.is_empty() || !text.starts_with(':'))
        && !text.contains('=')
        && !words(text)
            .iter()
            .any(|word| VERBS.contains(&word.as_str()))
}

/// Cut a statement at its blanks, but not inside quotation marks or brackets.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut depth) = (false, 0usize);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                current.push(c);
                current.extend(chars.next());
                continue;
            }
            '"' => quoted = !quoted,
            '[' | '(' | '{' if !quoted => depth += 1,
            ']' | ')' | '}' if !quoted => depth = depth.saturating_sub(1),
            c if c.is_whitespace() && !quoted && depth == 0 => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Whether every quotation mark and bracket of a statement is closed.
fn closed(text: &str) -> bool {
    let (mut quoted, mut open) = (false, Vec::new());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' => open.push(']'),
            '(' => open.push(')'),
            '{' => open.push('}'),
            ']' | ')' | '}' if open.pop() != Some(c) => return false,
            _ => {}
        }
    }
    !quoted && open.is_empty()
}

const OPEN: &str = "a quotation mark or a bracket in it is not closed";

/// Read a configuration, or the lines of a change.
pub fn read(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut menu: Vec<String> = Vec::new();
    // What each open brace goes back to.
    let mut outer: Vec<Vec<String>> = Vec::new();
    // A menu that was entered, until something is found in it: a name nothing
    // stands under and nobody knows may be a command (`/system reboot`).
    let mut entered: Option<Line> = None;
    for statement in statements(&value::bytes(text)) {
        if statement == "{" {
            outer.push(menu.clone());
            continue;
        }
        if statement == "}" {
            match outer.pop() {
                // A brace belongs to the menu it opened, and that menu stands
                // in the one before it.
                Some(_) => menu = outer.last().cloned().unwrap_or_default(),
                None => lines.push(unread(
                    &menu,
                    &statement,
                    "nothing is open that it could close",
                )),
            }
            continue;
        }
        if statement.starts_with(':') {
            lines.push(unread(
                &[],
                &statement,
                "it is a command of the script language, not configuration",
            ));
            continue;
        }
        let words = words(&statement);
        let mut path = if statement.starts_with('/') {
            Vec::new()
        } else {
            menu.clone()
        };
        let mut at = 0;
        let mut rest: Option<usize> = None;
        'path: while at < words.len() {
            for part in words[at].split('/').filter(|part| !part.is_empty()) {
                if VERBS.contains(&part) {
                    // `/ip/address/add`: the verb is the end of its word.
                    rest = Some(at);
                    break 'path;
                }
                if part == ".." {
                    path.pop();
                } else {
                    path.push(part.to_ascii_lowercase());
                }
            }
            at += 1;
        }
        let closed = closed(&statement);
        let Some(at) = rest else {
            if closed
                && path.iter().all(|word| {
                    word.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                })
            {
                lines.extend(entered.take());
                menu = path;
                if !super::menus::known().has(&menu_name(&menu)) {
                    entered = Some(unread(
                        &[],
                        &statement,
                        "it is no menu that is known here, and nothing stands in it",
                    ));
                }
            } else if closed {
                lines.push(unread(&menu, &statement, "no command is known in it"));
            } else {
                lines.push(unread(&menu, &statement, OPEN));
            }
            continue;
        };
        if !closed {
            lines.push(unread(&path, &statement, OPEN));
            continue;
        }
        if path.starts_with(&menu) {
            entered = None;
        }
        lines.extend(entered.take());
        // A menu that is entered with a command stays entered only for it.
        let verb = words[at].rsplit('/').next().unwrap_or_default().to_string();
        let name = menu_name(&path);
        let said = said(&verb, &words[at + 1..], &name).unwrap_or_else(Said::Unread);
        lines.push(Line {
            menu: name,
            said,
            text: statement,
        });
    }
    lines.extend(entered);
    lines
}

fn menu_name(path: &[String]) -> String {
    format!("/{}", path.join(" "))
}

fn unread(menu: &[String], text: &str, why: &str) -> Line {
    Line {
        menu: menu_name(menu),
        said: Said::Unread(why.into()),
        text: text.to_string(),
    }
}

fn said(verb: &str, words: &[String], menu: &str) -> Result<Said, String> {
    let data = super::menus::known().menu(menu);
    let only = data.only;
    match verb {
        "add" => {
            let (mut properties, others) = properties(words)?;
            if let Some(word) = others.first() {
                return Err(format!("`{}` is no property", value::shown(word)));
            }
            let mut before = None;
            if let Some(at) = properties
                .iter()
                .position(|(name, _)| name == "place-before")
            {
                let (_, raw) = properties.remove(at);
                before = Some(handle(&raw)?);
            }
            if properties.iter().any(|(name, _)| name == "copy-from") {
                return Err("`copy-from` takes what another item holds at that moment".into());
            }
            Ok(Said::Add {
                properties: valued(properties)?,
                before,
            })
        }
        "set" => {
            let (item, properties) = item_and(words, only)?;
            let item = match item {
                Some(item) => item,
                None if only || data.unknown => Handle::Only,
                None => return Err("it does not say which item it is about".into()),
            };
            Ok(Said::Set { item, properties })
        }
        "enable" | "disable" | "comment" => {
            let (item, mut properties) = item_and(words, only)?;
            let item = item.ok_or("it does not say which item it is about")?;
            if verb != "comment" {
                let answer = if verb == "enable" { "no" } else { "yes" };
                properties = vec![("disabled".into(), Value::Is(answer.into()))];
            }
            Ok(Said::Set { item, properties })
        }
        "remove" => {
            let (item, properties) = item_and(words, only)?;
            match item {
                Some(item) if properties.is_empty() => Ok(Said::Remove { item }),
                _ => Err("it does not say which one item it is about".into()),
            }
        }
        "move" => {
            let (properties, others) = properties(words)?;
            let named = |names: &[&str]| {
                properties
                    .iter()
                    .find(|(name, _)| names.contains(&name.as_str()))
                    .map(|(_, raw)| raw.clone())
            };
            let item = others
                .first()
                .cloned()
                .or_else(|| named(&["numbers"]))
                .ok_or("it does not say which item it is about")?;
            let before = others.get(1).cloned().or_else(|| named(&["destination"]));
            Ok(Said::Move {
                item: handle(&item)?,
                before: before.map(|raw| handle(&raw)).transpose()?,
            })
        }
        other => Err(format!("`{other}` is not configuration")),
    }
}

/// The item a line is about, and the properties behind it.
type About = (Option<Handle>, Vec<(String, Value)>);

fn item_and(words: &[String], only: bool) -> Result<About, String> {
    let mut words = words;
    let mut item = None;
    if let Some(first) = words.first()
        && !only
        && !first.starts_with('!')
        && assignment(first).is_none()
    {
        item = Some(handle(first)?);
        words = &words[1..];
    }
    let (mut properties, others) = properties(words)?;
    if let Some(word) = others.first() {
        return Err(format!("`{}` is no property", value::shown(word)));
    }
    if let Some(at) = properties.iter().position(|(name, _)| name == "numbers") {
        let (_, raw) = properties.remove(at);
        item = Some(handle(&raw)?);
    }
    Ok((item, valued(properties)?))
}

/// `name=value`, cut at its first `=`.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, raw) = word.split_once('=')?;
    let good = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.!".contains(c));
    good.then_some((name, raw))
}

/// The assignments among some words with their values still as written, and the
/// words that are none.
type Raw = (Vec<(String, String)>, Vec<String>);

const UNSET: &str = "\0unset";
const FLAG: &str = "\0flag";

fn properties(words: &[String]) -> Result<Raw, String> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut others = Vec::new();
    // `remote.address=… .as=…`: what stands before the point is said once.
    let mut stem = String::new();
    for word in words {
        let (name, raw) = match assignment(word) {
            Some((name, raw)) => (name.to_string(), raw.to_string()),
            None => match word.strip_prefix('!') {
                Some(name) if !name.is_empty() && !name.contains(['"', '[', '(']) => {
                    (name.to_string(), UNSET.to_string())
                }
                // A flag stands among properties; the first word may be the
                // item instead, and whoever asked knows that.
                _ if word
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-.".contains(c))
                    && word.chars().any(|c| c.is_ascii_alphabetic())
                    && is_flag(word, words) =>
                {
                    (word.clone(), FLAG.to_string())
                }
                _ => {
                    others.push(word.clone());
                    continue;
                }
            },
        };
        let name = if name.starts_with('.') {
            format!("{stem}{name}")
        } else {
            if let Some((before, _)) = name.split_once('.') {
                stem = before.to_string();
            }
            name
        };
        found.retain(|(other, _)| *other != name);
        found.push((name, raw));
    }
    Ok((found, others))
}

/// A word without a value among others that have one.
fn is_flag(word: &str, words: &[String]) -> bool {
    !word.starts_with('*')
        && !word.chars().all(|c| c.is_ascii_digit())
        && words.iter().any(|other| assignment(other).is_some())
}

fn valued(raw: Vec<(String, String)>) -> Result<Vec<(String, Value)>, String> {
    raw.into_iter()
        .map(|(name, raw)| {
            let value = match raw.as_str() {
                UNSET => Value::Unset,
                FLAG => Value::Flag,
                raw => Value::Is(
                    value::unquote(raw).map_err(|why| format!("the value of `{name}`: {why}"))?,
                ),
            };
            Ok((name, value))
        })
        .collect()
}

/// Which item a word means.
fn handle(raw: &str) -> Result<Handle, String> {
    if raw == UNSET || raw == FLAG {
        return Err("it does not say which item it is about".into());
    }
    // `([…]->1)`: one of those that were found.
    if let Some(inner) = raw
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
    {
        if let Some((list, index)) = inner.rsplit_once("->")
            && let Ok(index) = index.trim().parse()
            && let Handle::Find(find) = handle(list.trim())?
        {
            return Ok(Handle::Find(Find {
                index: Some(index),
                ..find
            }));
        }
        return Err("it is an expression, which only the router can work out".into());
    }
    let Some(inner) = raw
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    else {
        let word = value::unquote(raw)?;
        if word.contains(',') {
            return Err("it is about several items at once".into());
        }
        return Ok(Handle::Word(word));
    };
    let inner = inner.trim();
    // The form this program writes: a `find` that is counted first.
    if let Some(rest) = inner.strip_prefix(":if ([:len [") {
        let (counted, rest) = rest.split_once("]]!=").unwrap_or_default();
        let (count, rest) = rest.split_once(") do={").unwrap_or_default();
        let list = rest.rsplit_once("}; ").map(|(_, list)| list);
        if let (Ok(count), Some(list)) = (count.parse(), list)
            && list == counted
        {
            return Ok(Handle::Find(Find {
                conditions: conditions(list)?,
                count: Some(count),
                index: None,
            }));
        }
        return Err("it is an expression, which only the router can work out".into());
    }
    Ok(Handle::Find(Find {
        conditions: conditions(inner)?,
        ..Find::default()
    }))
}

fn conditions(text: &str) -> Result<Vec<Condition>, String> {
    let words = words(text);
    let mut words = words.iter().map(String::as_str);
    if words.next() != Some("find") {
        return Err("it is an expression, which only the router can work out".into());
    }
    let mut out = Vec::new();
    for word in words {
        if matches!(word, "where" | "and" | "&&") {
            continue;
        }
        if let Some((name, raw)) = assignment(word)
            && !name.ends_with('!')
        {
            // `("one","two")`: a list, written as the array `find` wants.
            let value = match raw
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
            {
                Some(list) => {
                    let parts: Result<Vec<String>, String> = list
                        .split(',')
                        .map(|part| value::unquote(part.trim()))
                        .collect();
                    parts?.join(",")
                }
                None => value::unquote(raw)?,
            };
            out.push(Condition::Is(name.to_string(), Value::Is(value)));
        } else if let Some(name) = word.strip_prefix('!')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-.".contains(c))
        {
            out.push(Condition::Without(name.to_string()));
        } else {
            return Err(format!(
                "`{}` is a condition only the router can judge",
                value::shown(word)
            ));
        }
    }
    Ok(out)
}

fn write_properties(properties: &[(String, Value)], out: &mut String) {
    for (name, value) in properties {
        out.push(' ');
        match value {
            Value::Is(text) => {
                out.push_str(name);
                out.push('=');
                out.push_str(&value::quote(text));
            }
            Value::Unset => {
                out.push('!');
                out.push_str(name);
            }
            Value::Flag => out.push_str(name),
        }
    }
}

impl Line {
    /// The line in the one way this program writes it: an item on one line,
    /// with its menu in front.
    pub fn render(&self) -> String {
        let mut out = self.menu.clone();
        match &self.said {
            Said::Unread(_) => {
                // Word for word; only the menu it stands in has to be said.
                let text = value::shown(&self.text);
                return if text.starts_with(['/', ':']) || self.menu == "/" {
                    text
                } else {
                    format!("{} {text}", self.menu)
                };
            }
            Said::Add { properties, before } => {
                out.push_str(" add");
                write_properties(properties, &mut out);
                if let Some(before) = before {
                    out.push_str(" place-before=");
                    out.push_str(&before.render(&self.menu));
                }
            }
            Said::Set { item, properties } => {
                out.push_str(" set");
                if *item != Handle::Only {
                    out.push(' ');
                    out.push_str(&item.render(&self.menu));
                }
                write_properties(properties, &mut out);
            }
            Said::Remove { item } => {
                out.push_str(" remove ");
                out.push_str(&item.render(&self.menu));
            }
            Said::Move { item, before } => {
                out.push_str(" move ");
                out.push_str(&item.render(&self.menu));
                if let Some(before) = before {
                    out.push_str(" destination=");
                    out.push_str(&before.render(&self.menu));
                }
            }
        }
        out
    }
}

impl Handle {
    fn render(&self, menu: &str) -> String {
        match self {
            Handle::Only => String::new(),
            Handle::Word(word) => value::quote(word),
            Handle::Find(find) => find.render(menu),
        }
    }
}

impl Find {
    /// `[find …]`, and where a number is promised, a `find` whose answer is
    /// counted in the same line: with another number the router refuses the
    /// line with an error, and nothing is set or removed. The menu and the verb
    /// stay in front, where everything that reads a line looks for them.
    fn render(&self, menu: &str) -> String {
        let mut looks = String::from("find");
        for (at, condition) in self.conditions.iter().enumerate() {
            let first = at == 0 && self.count.is_some();
            looks.push_str(if first { " where " } else { " " });
            match condition {
                // As an export prints it.
                Condition::Is(name, value) if self.count.is_none() => {
                    looks.push_str(name);
                    looks.push('=');
                    looks.push_str(&value::quote(value.text()));
                }
                Condition::Is(name, value) => {
                    let data = super::menus::known().menu(menu);
                    looks.push_str(
                        &value::condition(&data, name, value)
                            .unwrap_or_else(|| format!("{name}={}", value::string(value.text()))),
                    );
                }
                Condition::Without(name) => {
                    looks.push('!');
                    looks.push_str(name);
                }
            }
        }
        let Some(count) = self.count else {
            return format!("[ {looks} ]");
        };
        let counted = format!(
            "[:if ([:len [{looks}]]!={count}) do={{:error \"failure: this is not the one item it was when the change was planned\"}}; {looks}]"
        );
        match self.index {
            Some(index) => format!("({counted}->{index})"),
            None => counted,
        }
    }
}
