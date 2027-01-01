//! Writing a request: every placeholder filled, every sign encoded, and the
//! finished line held against what the file says may go out.
//!
//! Nothing is sent here. What comes out is refused or ready, never half done.

use std::collections::BTreeMap;
use std::fmt;

use chrono::{DateTime, Utc};
use serde_json::{Map, Value};

use super::seal::{Key, Unsealed};
use super::spec::{Allowed, Answers, Body, Make, Request, Verb, walk_texts};
use super::time::{self, Zone};
use super::tree::{self, Path, escape_xml, said};
use crate::camera::{Class, Purpose};

/// What the program fills in by itself. A file may not say what stands there.
pub const PROGRAMS: [&str; 11] = [
    "channel", "index", "set", "slot", "pairs", "thing", "secret", "typed", "from", "to", "clock",
];

/// A camera's number as a make may see it. A make's −1 for "all of them"
/// cannot be reached by counting.
pub const MAX_CHANNEL: u32 = 1024;

/// A line longer than this fits no device's reader; the longest of our own has
/// about 400 signs, and a list of addresses may bring it to a few thousand.
pub const MAX_LINE: usize = 8 * 1024;

/// What a request that only reads can never be called, whatever its file says:
/// with two makes everything goes by `GET`, and one word turns a question into
/// an order.
const WRITING_WORDS: [&str; 13] = [
    "set", "reboot", "reset", "delete", "add", "modify", "restore", "format", "upload", "shutdown",
    "remove", "erase", "clear",
];
/// Answers the password of every camera in clear.
const NEVER_ASKED: &str = "getcameraall";

/// Something that must not turn up in a debug line.
#[derive(Clone, Default, PartialEq)]
pub struct Hidden<T>(pub T);

impl<T> fmt::Debug for Hidden<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(not shown)")
    }
}

/// A whole document of a device with our fields changed.
#[derive(Clone, PartialEq)]
pub enum Thing {
    Json(Value),
    Xml(String),
}

impl fmt::Debug for Thing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(a document, not shown)")
    }
}

/// A request by name, and what its placeholders stand for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub name: String,
    /// The camera or lens, from 1.
    pub channel: Option<u32>,
    /// 0 day, 1 night, 2 normal.
    pub set: u32,
    /// Which of several texts or masks, from 0.
    pub slot: u32,
    /// By argument: `{num:preset}` takes `preset`, `{user}` takes `user`. A
    /// moment is RFC 3339 in UTC.
    pub values: BTreeMap<String, Value>,
    /// `name=value` for each field that changes.
    pub pairs: Hidden<Vec<(String, String)>>,
    pub thing: Option<Thing>,
}

impl Ask {
    pub fn new(name: &str) -> Ask {
        Ask {
            name: name.to_string(),
            ..Ask::default()
        }
    }

    pub fn with(mut self, argument: &str, value: impl Into<Value>) -> Ask {
        self.values.insert(argument.to_string(), value.into());
        self
    }

    pub fn on(mut self, channel: u32) -> Ask {
        self.channel = Some(channel);
        self
    }
}

/// What the program knows at the moment of sending.
#[derive(Clone, Debug, Default)]
pub struct Know {
    /// `new`, `old`, `manager`, `camera`: out of the vault, for this request.
    pub secrets: Hidden<BTreeMap<String, String>>,
    /// The device's own zone, once it was read.
    pub zone: Option<Zone>,
    /// What the device answered to the request that gives its key
    /// ([`Make::key_request`]).
    pub key: Option<Value>,
}

/// Why a request was not written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unasked {
    #[error("this device type has no request `{0}`")]
    NoSuchRequest(String),
    #[error("`{name}` is {class} and was asked for {purpose}")]
    WrongDoor {
        name: String,
        class: &'static str,
        purpose: &'static str,
    },
    #[error("`{name}`: nobody said what stands for {{{placeholder}}}")]
    Missing { name: String, placeholder: String },
    #[error("`{name}`: what was given for {{{placeholder}}} does not fit; it looks like `{like}`")]
    DoesNotFit {
        name: String,
        placeholder: String,
        like: String,
    },
    #[error("`{name}`: the camera's number must be between 1 and {MAX_CHANNEL}")]
    Channel { name: String },
    #[error("`{name}`: the device's own time zone is not known, so its time cannot be written")]
    NoZone { name: String },
    #[error("`{name}`: a sign that cannot be written in a request")]
    Sign { name: String },
    #[error("`{name}`: longer than any request")]
    TooLong { name: String },
    #[error("`{name}`: one name would stand in it twice")]
    Twice { name: String },
    #[error("`{name}`: the finished request is none that this device type allows for {purpose}")]
    NotAllowed { name: String, purpose: &'static str },
    #[error("`{name}`: {why}")]
    Sealing { name: String, why: Unsealed },
}

/// What a request carries.
#[derive(Clone, PartialEq)]
pub enum Sent {
    Nothing {
        /// Send `Content-Length: 0`, which this make waits for.
        say_empty: bool,
    },
    Text {
        kind: &'static str,
        text: String,
    },
    /// The caller puts the file here: as a part of a form under this name, or
    /// alone.
    File {
        part: Option<String>,
    },
}

/// A request that may go out.
#[derive(Clone, PartialEq)]
pub struct Rendered {
    pub name: String,
    pub class: Class,
    pub verb: Verb,
    /// Path and query, encoded.
    pub line: String,
    pub body: Sent,
    pub login: bool,
    pub answer: Answers,
    /// The line for people: what is secret stands as its placeholder.
    pub shown: String,
    secrets: Vec<String>,
}

impl fmt::Debug for Rendered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rendered")
            .field("name", &self.name)
            .field("class", &self.class)
            .finish_non_exhaustive()
    }
}

/// What takes the place of a secret that a device repeated.
pub const TAKEN_OUT: &str = "(taken out)";

impl Rendered {
    /// Takes the secrets of this request out of something the device said, as
    /// they are and in every spelling in which they travelled.
    pub fn without_secrets(&self, text: &str) -> String {
        let mut text = text.to_string();
        for secret in &self.secrets {
            if text.contains(secret.as_str()) {
                text = text.replace(secret.as_str(), TAKEN_OUT);
            }
        }
        text
    }
}

/// The spellings of a secret, the longest first, so that no piece of a longer
/// one is left behind.
fn spellings(secrets: &[String]) -> Vec<String> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};

    let mut all = Vec::new();
    for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
        let percent = encoded(secret, "");
        all.extend([
            secret.clone(),
            lower_hex(&percent),
            percent.replace("%20", "+"),
            percent,
            STANDARD.encode(secret),
            STANDARD_NO_PAD.encode(secret),
            URL_SAFE_NO_PAD.encode(secret),
        ]);
        all.extend(escape_xml(secret));
        if let Ok(json) = serde_json::to_string(secret) {
            all.push(json.trim_matches('"').to_string());
        }
    }
    all.retain(|text| !text.is_empty());
    all.sort_by_key(|text| std::cmp::Reverse(text.len()));
    all.dedup();
    all
}

/// `%3D` as `%3d`, the way other servers write it; the letters between stay.
fn lower_hex(percent: &str) -> String {
    let mut out = String::with_capacity(percent.len());
    let mut hex = 0;
    for sign in percent.chars() {
        if hex > 0 {
            hex -= 1;
            out.push(sign.to_ascii_lowercase());
        } else {
            hex = if sign == '%' { 2 } else { 0 };
            out.push(sign);
        }
    }
    out
}

/// Percent-encodes every sign but the unreserved ones and those of `keep`.
pub fn encoded(text: &str, keep: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~')
            || (byte.is_ascii() && keep.as_bytes().contains(&byte));
        if plain {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    out
}

/// A piece of a template.
#[derive(Debug, PartialEq, Eq)]
pub enum Piece<'t> {
    Plain(&'t str),
    Hole {
        name: &'t str,
        part: Option<&'t str>,
    },
}

/// Cuts a template at its placeholders; `None` when a brace stands for
/// something else.
pub fn pieces(text: &str) -> Option<Vec<Piece<'_>>> {
    let word = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'_')
    };
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let (plain, after) = rest.split_at(open);
        if plain.contains('}') {
            return None;
        }
        if !plain.is_empty() {
            pieces.push(Piece::Plain(plain));
        }
        let (hole, after) = after[1..].split_once('}')?;
        let (name, part) = match hole.split_once(':') {
            Some((name, part)) => (name, Some(part)),
            None => (hole, None),
        };
        if !word(name) || !part.is_none_or(word) {
            return None;
        }
        pieces.push(Piece::Hole { name, part });
        rest = after;
    }
    if rest.contains('}') {
        return None;
    }
    if !rest.is_empty() {
        pieces.push(Piece::Plain(rest));
    }
    Some(pieces)
}

/// The placeholders in a text, as `name` or `name:part`.
pub fn placeholders(text: &str) -> Vec<String> {
    pieces(text)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Hole { name, part } => Some(written(name, part)),
            Piece::Plain(_) => None,
        })
        .collect()
}

fn written(name: &str, part: Option<&str>) -> String {
    match part {
        Some(part) => format!("{name}:{part}"),
        None => name.to_string(),
    }
}

/// Where the values come from.
#[derive(Clone, Copy)]
enum Source<'s> {
    Given(&'s Ask, &'s Know),
    /// The examples of the file, for trying it when it is loaded, and what
    /// the place that names the request puts in.
    Examples(&'s BTreeMap<String, Value>),
}

struct Filled {
    text: String,
    number: bool,
    /// A `/` stays as it is: the value is a way through folders.
    folders: bool,
    hidden: bool,
}

struct Pen<'m> {
    make: &'m Make,
    request: &'m Request,
    source: Source<'m>,
    key: Option<Key>,
    secrets: Vec<String>,
}

impl Pen<'_> {
    fn name(&self) -> String {
        self.request.name.clone()
    }

    fn missing(&self, placeholder: String) -> Unasked {
        Unasked::Missing {
            name: self.name(),
            placeholder,
        }
    }

    fn fill(&mut self, name: &str, part: Option<&str>) -> Result<Filled, Unasked> {
        let placeholder = written(name, part);
        let number = |number: u32| {
            Ok(Filled {
                text: number.to_string(),
                number: true,
                folders: false,
                hidden: false,
            })
        };
        let api = &self.make.api;
        match name {
            "channel" | "index" => {
                let from = if name == "channel" { api.asks_from } else { 0 };
                let channel = match self.source {
                    Source::Given(ask, _) => ask
                        .channel
                        .ok_or_else(|| self.missing(placeholder.clone()))?,
                    Source::Examples(_) => 1,
                };
                let there = channel
                    .checked_sub(1)
                    .map(|index| index + from)
                    .filter(|_| channel <= MAX_CHANNEL)
                    .ok_or_else(|| Unasked::Channel { name: self.name() })?;
                return number(there);
            }
            "set" | "slot" => {
                return match self.source {
                    Source::Given(ask, _) => number(if name == "set" { ask.set } else { ask.slot }),
                    Source::Examples(_) => number(0),
                };
            }
            "secret" => {
                let secret = match self.source {
                    Source::Given(_, know) => part
                        .and_then(|part| know.secrets.0.get(part))
                        .cloned()
                        .ok_or_else(|| self.missing(placeholder))?,
                    Source::Examples(_) => "Example1".to_string(),
                };
                self.secrets.push(secret.clone());
                return Ok(Filled {
                    text: secret,
                    number: false,
                    folders: false,
                    hidden: true,
                });
            }
            _ => {}
        }
        let allowed = self
            .make
            .values
            .get(name)
            .ok_or_else(|| self.missing(placeholder.clone()))?;
        let text = match self.source {
            Source::Examples(told) => told
                .get(part.unwrap_or(name))
                .and_then(said)
                .unwrap_or_else(|| allowed.like.clone()),
            Source::Given(ask, know) => {
                let given = ask.values.get(part.unwrap_or(name));
                match (name, given) {
                    ("uuid", None) => uuid().map_err(|why| Unasked::Sealing {
                        name: self.name(),
                        why,
                    })?,
                    (_, None | Some(Value::Null)) => return Err(self.missing(placeholder)),
                    (_, Some(value)) => self.say(name, value, know, &placeholder, allowed)?,
                }
            }
        };
        let folders = matches!(name, "doc" | "path");
        if !allowed.is.is_match(&text) || (folders && text.contains("..")) {
            return Err(self.does_not_fit(&placeholder, allowed));
        }
        Ok(Filled {
            text,
            number: allowed.number,
            folders,
            hidden: self.request.hide.contains(&placeholder),
        })
    }

    fn does_not_fit(&self, placeholder: &str, allowed: &Allowed) -> Unasked {
        Unasked::DoesNotFit {
            name: self.name(),
            placeholder: placeholder.to_string(),
            like: allowed.like.clone(),
        }
    }

    /// A value as a text; a moment in the spelling its placeholder is named for.
    fn say(
        &self,
        name: &str,
        value: &Value,
        know: &Know,
        placeholder: &str,
        allowed: &Allowed,
    ) -> Result<String, Unasked> {
        let text = said(value).ok_or_else(|| self.does_not_fit(placeholder, allowed))?;
        if !matches!(name, "time" | "epoch" | "utc") {
            // `said` is for comparing and cuts the blanks off. What goes out
            // arrives as it was typed, or its pattern refuses it.
            return Ok(value.as_str().map_or(text, str::to_string));
        }
        let Some(moment) = text
            .parse::<DateTime<Utc>>()
            .ok()
            .filter(|_| text.contains('T'))
        else {
            return Ok(text);
        };
        if !time::is_usable(moment) {
            return Err(self.does_not_fit(placeholder, allowed));
        }
        match name {
            "epoch" => Ok(moment.timestamp().to_string()),
            "utc" => Ok(time::ours(moment)),
            _ => {
                let local = know
                    .zone
                    .and_then(|zone| zone.local(moment))
                    .ok_or_else(|| Unasked::NoZone { name: self.name() })?;
                Ok(local.format("%Y-%m-%d %H:%M:%S").to_string())
            }
        }
    }

    /// The line to send, and the one to show.
    fn line(&mut self, template: &str) -> Result<(String, String), Unasked> {
        let plain = self.make.api.dialect.plain.clone();
        let (mut line, mut shown) = (String::new(), String::new());
        let pieces = pieces(template).ok_or_else(|| Unasked::Sign { name: self.name() })?;
        for piece in pieces {
            let (name, part) = match piece {
                Piece::Plain(text) => {
                    line.push_str(text);
                    shown.push_str(text);
                    continue;
                }
                Piece::Hole { name, part } => (name, part),
            };
            if name == "pairs" {
                line.push_str(&self.pairs(&plain)?);
                shown.push_str("{pairs}");
                continue;
            }
            let filled = self.fill(name, part)?;
            let keep = if filled.folders {
                format!("{plain}/")
            } else {
                plain.clone()
            };
            let text = encoded(&filled.text, &keep);
            line.push_str(&text);
            if filled.hidden {
                shown.push_str(&format!("{{{}}}", written(name, part)));
            } else {
                shown.push_str(&text);
            }
        }
        Ok((line, shown))
    }

    fn pairs(&self, plain: &str) -> Result<String, Unasked> {
        let Source::Given(ask, _) = self.source else {
            return Ok("Name=Value".to_string());
        };
        if ask.pairs.0.is_empty() {
            return Err(self.missing("pairs".into()));
        }
        Ok(ask
            .pairs
            .0
            .iter()
            .map(|(name, value)| format!("{}={}", encoded(name, plain), encoded(value, plain)))
            .collect::<Vec<_>>()
            .join("&"))
    }

    fn body(&mut self) -> Result<Sent, Unasked> {
        match &self.request.body {
            Body::None => Ok(Sent::Nothing {
                say_empty: self.make.api.dialect.empty_body_needs_length
                    && matches!(self.request.verb, Verb::Put | Verb::Post),
            }),
            Body::Json(template) => {
                let mut value = self.json(template)?;
                if let (Some(key), Some(encrypt), Value::Object(body)) =
                    (&self.key, &self.make.api.dialect.encrypt, &mut value)
                {
                    body.insert(encrypt.send_key_as.clone(), key.as_given.clone());
                }
                Ok(Sent::Text {
                    kind: "application/json",
                    text: value.to_string(),
                })
            }
            Body::Xml(template) => Ok(Sent::Text {
                kind: "application/xml",
                text: self.xml(template)?,
            }),
            Body::Part(name) => Ok(Sent::File {
                part: Some(name.clone()),
            }),
            Body::File => Ok(Sent::File { part: None }),
        }
    }

    fn json(&mut self, template: &Value) -> Result<Value, Unasked> {
        match template {
            Value::String(text) => self.json_text(text),
            Value::Array(list) => list.iter().map(|value| self.json(value)).collect(),
            Value::Object(map) => {
                let mut out = Map::new();
                for (name, value) in map {
                    out.insert(name.clone(), self.json(value)?);
                }
                Ok(Value::Object(out))
            }
            plain => Ok(plain.clone()),
        }
    }

    fn json_text(&mut self, text: &str) -> Result<Value, Unasked> {
        let pieces = pieces(text).ok_or_else(|| Unasked::Sign { name: self.name() })?;
        if let [Piece::Hole { name, part }] = pieces.as_slice() {
            if *name == "thing" {
                return match self.source {
                    Source::Given(ask, _) => match &ask.thing {
                        Some(Thing::Json(value)) => Ok(value.clone()),
                        _ => Err(self.missing("thing".into())),
                    },
                    Source::Examples(_) => Ok(Value::Object(Map::new())),
                };
            }
            let filled = self.fill(name, *part)?;
            if filled.number {
                // The pattern admits digits, a sign and a point; `5` stays 5
                // and `0.5` becomes 0.5.
                let number = filled
                    .text
                    .parse::<i64>()
                    .map(Value::from)
                    .or_else(|_| filled.text.parse::<f64>().map(Value::from));
                return number.map_err(|_| Unasked::Sign { name: self.name() });
            }
            return Ok(Value::String(self.maybe_sealed(name, filled.text)?));
        }
        let mut out = String::new();
        for piece in pieces {
            match piece {
                Piece::Plain(text) => out.push_str(text),
                Piece::Hole { name, part } => {
                    let filled = self.fill(name, part)?;
                    out.push_str(&self.maybe_sealed(name, filled.text)?);
                }
            }
        }
        Ok(Value::String(out))
    }

    fn maybe_sealed(&mut self, name: &str, text: String) -> Result<String, Unasked> {
        if name != "secret" || self.make.api.dialect.encrypt.is_none() {
            return Ok(text);
        }
        let Source::Given(..) = self.source else {
            return Ok(text);
        };
        let key = self.key.as_ref().ok_or(Unsealed::NoKey);
        let sealed = key
            .and_then(|key| key.seal(&text))
            .map_err(|why| Unasked::Sealing {
                name: self.name(),
                why,
            })?;
        self.secrets.push(sealed.clone());
        Ok(sealed)
    }

    fn xml(&mut self, template: &str) -> Result<String, Unasked> {
        let pieces = pieces(template).ok_or_else(|| Unasked::Sign { name: self.name() })?;
        let mut out = String::new();
        for piece in pieces {
            match piece {
                Piece::Plain(text) => out.push_str(text),
                Piece::Hole { name: "thing", .. } => match self.source {
                    Source::Given(ask, _) => match &ask.thing {
                        Some(Thing::Xml(text)) => out.push_str(text),
                        _ => return Err(self.missing("thing".into())),
                    },
                    Source::Examples(_) => out.push_str("<Thing/>"),
                },
                Piece::Hole { name, part } => {
                    let filled = self.fill(name, part)?;
                    let text = self.maybe_sealed(name, filled.text)?;
                    let text =
                        escape_xml(&text).ok_or_else(|| Unasked::Sign { name: self.name() })?;
                    out.push_str(&text);
                }
            }
        }
        Ok(out)
    }
}

/// A new number for every search (RFC 9562, version 4).
fn uuid() -> Result<String, Unsealed> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Unsealed::NoRandom)?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

impl Make {
    pub fn request(&self, name: &str) -> Option<&Request> {
        self.api.requests.get(name)
    }

    /// What has to be asked just before a request goes out: the request whose
    /// answer is the device's own key, where a password travels sealed with
    /// it. Its answer goes into [`Know::key`]. The key changes at every
    /// restart, so it is never kept.
    pub fn key_request(&self, name: &str) -> Option<&str> {
        let encrypt = self.api.dialect.encrypt.as_ref()?;
        holds_secret(self.request(name)?).then_some(encrypt.key.as_str())
    }

    /// Writes a request, or says why it may not go out. The class is looked at
    /// first and the finished line last: two checks that do not trust each
    /// other, because with two makes a question and an order both go by `GET`.
    pub fn render(&self, purpose: Purpose, ask: &Ask, know: &Know) -> Result<Rendered, Unasked> {
        let request = self
            .request(&ask.name)
            .ok_or_else(|| Unasked::NoSuchRequest(ask.name.clone()))?;
        if !purpose.allows(request.class) {
            return Err(Unasked::WrongDoor {
                name: ask.name.clone(),
                class: request.class.as_str(),
                purpose: purpose.as_str(),
            });
        }
        let rendered = self.written(request, Source::Given(ask, know))?;
        if !self.may_go(request.class, &rendered) {
            return Err(Unasked::NotAllowed {
                name: ask.name.clone(),
                purpose: purpose.as_str(),
            });
        }
        Ok(rendered)
    }

    /// The request filled with the examples of the file and with what the
    /// place that names it puts in, before any policy.
    pub(super) fn example(
        &self,
        request: &Request,
        told: &BTreeMap<String, Value>,
    ) -> Result<Rendered, Unasked> {
        self.written(request, Source::Examples(told))
    }

    fn written(&self, request: &Request, source: Source<'_>) -> Result<Rendered, Unasked> {
        let key = match (&self.api.dialect.encrypt, source) {
            (Some(_), Source::Given(_, know)) if holds_secret(request) => {
                let key = know.key.as_ref().ok_or(Unsealed::NoKey);
                Some(key.and_then(Key::read).map_err(|why| Unasked::Sealing {
                    name: request.name.clone(),
                    why,
                })?)
            }
            _ => None,
        };
        let mut pen = Pen {
            make: self,
            request,
            source,
            key,
            secrets: Vec::new(),
        };
        let (line, shown) = pen.line(&request.line)?;
        let body = pen.body()?;
        if line.len() > MAX_LINE {
            return Err(Unasked::TooLong {
                name: request.name.clone(),
            });
        }
        // `..` is a folder up in any spelling: a pattern that lets a name
        // through lets this through as well, and then another request goes out
        // than the one the policy knows.
        let path = line.split('?').next().unwrap_or(&line);
        if decoded(path)
            .split(['/', '\\'])
            .any(|folder| matches!(folder, "." | ".."))
        {
            return Err(Unasked::Sign {
                name: request.name.clone(),
            });
        }
        if name_twice(&line) {
            return Err(Unasked::Twice {
                name: request.name.clone(),
            });
        }
        Ok(Rendered {
            name: request.name.clone(),
            class: request.class,
            verb: request.verb,
            shown: format!("{} {shown}", request.verb.as_str()),
            line,
            body,
            login: request.login,
            answer: request.answer,
            secrets: spellings(&pen.secrets),
        })
    }

    /// What the policy of the file says of a finished request, and above it
    /// what no file can lift.
    pub(super) fn may_go(&self, class: Class, rendered: &Rendered) -> bool {
        // Whatever it is called, and whichever value brought the word in.
        if asks_for_passwords(rendered) {
            return false;
        }
        let line = format!("{} {}", rendered.verb.as_str(), rendered.line);
        let read = self
            .policy
            .read_only
            .iter()
            .any(|pattern| pattern.is_match(&line));
        let used = self.policy.uses.iter().any(|allowed| {
            allowed.line.is_match(&line)
                && allowed.code.as_ref().is_none_or(|(field, codes)| {
                    body_says(&rendered.body, field)
                        .is_some_and(|said| codes.iter().filter_map(tree::said).any(|c| c == said))
                })
        });
        match class {
            Class::Read | Class::Use if is_order_verb(class, rendered.verb) => false,
            Class::Read => read && !writes(rendered),
            Class::Use => used && !writes(rendered),
            // Something the file would let through as a question is either no
            // change or a hole in the file.
            Class::Change | Class::Disruptive | Class::Dangerous => !read && !used,
        }
    }
}

fn holds_secret(request: &Request) -> bool {
    request
        .placeholders()
        .iter()
        .any(|name| name.starts_with("secret:"))
}

fn body_says(body: &Sent, field: &str) -> Option<String> {
    let Sent::Text { kind, text } = body else {
        return None;
    };
    let tree = if kind.ends_with("json") {
        tree::json(text.as_bytes()).ok()?
    } else {
        tree::xml(text).ok()?.1
    };
    tree.text_at(&Path::read(field).ok()?)
        .as_ref()
        .and_then(said)
}

/// Whether the verb alone says that something is changed. A dome is turned with
/// `PUT`, so that one is open to a use; nothing is asked with it.
pub(super) fn is_order_verb(class: Class, verb: Verb) -> bool {
    match class {
        Class::Read => matches!(verb, Verb::Put | Verb::Delete),
        Class::Use => verb == Verb::Delete,
        Class::Change | Class::Disruptive | Class::Dangerous => false,
    }
}

/// Whether it asks for what no file may ask for, in its line or in its body.
fn asks_for_passwords(rendered: &Rendered) -> bool {
    let body = match &rendered.body {
        Sent::Text { text, .. } => text.as_str(),
        _ => "",
    };
    [&*decoded(&rendered.line), body]
        .iter()
        .any(|text| is_never_asked(text))
}

pub(super) fn is_never_asked(text: &str) -> bool {
    text.to_ascii_lowercase().contains(NEVER_ASKED)
}

/// Whether a request that is called a reading or a use has the name of an order.
pub(super) fn writes(rendered: &Rendered) -> bool {
    if asks_for_passwords(rendered) {
        return true;
    }
    let line = decoded(&rendered.line);
    let (path, query) = line.split_once('?').unwrap_or((&line, ""));
    let in_path = path
        .split('/')
        .any(|part| is_order(part.split('.').next().unwrap_or(part)));
    let in_query = query
        .split(['&', ';'])
        .filter_map(|pair| pair.split_once('='))
        .any(|(name, value)| is_deed(name) && value.split('.').any(is_order));
    let mut in_body = false;
    if let Sent::Text { text, .. } = &rendered.body {
        match serde_json::from_str::<Value>(text) {
            Ok(value) => deeds(&value, &mut |deed| {
                in_body |= deed.split(['.', '/']).any(is_order);
            }),
            // In XML the order is the name of an element: `<SetClock>`. A word
            // of small letters alone is a field: `<format>`.
            Err(_) => {
                in_body = text
                    .split('<')
                    .skip(1)
                    .filter_map(|tag| tag.split([' ', '>', '/', '\r', '\n', '\t']).next())
                    .map(|name| name.rsplit(':').next().unwrap_or(name))
                    .any(|name| is_order(name) && name.contains(|c: char| !c.is_lowercase()));
            }
        }
    }
    in_path || in_query || in_body
}

/// The names under which makes say what a request does.
fn is_deed(name: &str) -> bool {
    [
        "action",
        "code",
        "method",
        "cmd",
        "command",
        "op",
        "operation",
        "function",
    ]
    .iter()
    .any(|deed| name.eq_ignore_ascii_case(deed))
}

fn deeds(value: &Value, with: &mut dyn FnMut(&str)) {
    match value {
        Value::Object(map) => {
            for (name, value) in map {
                if is_deed(name) {
                    walk_texts(value, with);
                }
                deeds(value, with);
            }
        }
        Value::Array(list) => list.iter().for_each(|value| deeds(value, with)),
        _ => {}
    }
}

/// `setConfig`, `Reboot`, `delete`; not `settings`, `address` or `formatted`.
fn is_order(word: &str) -> bool {
    WRITING_WORDS.iter().any(|order| {
        let begins = word
            .get(..order.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(order));
        begins
            && word[order.len()..]
                .chars()
                .next()
                .is_none_or(|next| !next.is_ascii_lowercase())
    })
}

pub(super) fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match pair {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A device that gets two values for one name chooses for us.
pub(super) fn name_twice(line: &str) -> bool {
    let Some((_, query)) = line.split_once('?') else {
        return false;
    };
    let mut names: Vec<String> = query
        .split('&')
        .map(|pair| decoded(pair.split('=').next().unwrap_or(pair)))
        .collect();
    let all = names.len();
    names.sort_unstable();
    names.dedup();
    names.len() != all
}

/// Fills the address of a stream or of its film. What is asked of a stream is
/// no request: it goes through the door for video, whose verbs are a closed
/// list.
pub fn address(
    make: &Make,
    template: &str,
    channel: u32,
    span: Option<(&str, &str)>,
) -> Option<String> {
    let mut out = String::new();
    for piece in pieces(template)? {
        match piece {
            Piece::Plain(text) => out.push_str(text),
            Piece::Hole { name, part: None } => match name {
                "channel" | "index" => {
                    let from = if name == "channel" {
                        make.api.asks_from
                    } else {
                        0
                    };
                    if channel == 0 || channel > MAX_CHANNEL {
                        return None;
                    }
                    out.push_str(&(channel - 1 + from).to_string());
                }
                "from" => out.push_str(&encoded(span?.0, "")),
                "to" => out.push_str(&encoded(span?.1, "")),
                _ => return None,
            },
            Piece::Hole { .. } => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_that_only_begins_like_an_order_is_none() {
        for order in [
            "set",
            "setConfig",
            "Reboot",
            "resetSystemEx",
            "deleteUser",
            "format",
            "uploadFirmware",
            "set2",
            "Set_Time",
        ] {
            assert!(is_order(order), "{order}");
        }
        for other in [
            "settings",
            "getConfig",
            "address",
            "additional",
            "formatted",
            "uploads",
            "",
        ] {
            assert!(!is_order(other), "{other}");
        }
    }

    #[test]
    fn one_name_twice_is_seen_through_its_encoding() {
        assert!(name_twice("/a?x=1&y=2&x=3"));
        assert!(name_twice("/a?x=1&%78=3"));
        assert!(!name_twice("/a?x=1&y=x=1"));
        assert!(!name_twice("/a"));
    }

    #[test]
    fn a_brace_that_is_no_placeholder_is_no_template() {
        assert_eq!(
            pieces("/a{channel}01?x={num:1}"),
            Some(vec![
                Piece::Plain("/a"),
                Piece::Hole {
                    name: "channel",
                    part: None
                },
                Piece::Plain("01?x="),
                Piece::Hole {
                    name: "num",
                    part: Some("1")
                },
            ])
        );
        for text in ["{", "}", "{}", "{a", "a}b", "{A}", "{a:}", "{a b}", "}{a}"] {
            assert_eq!(pieces(text), None, "{text}");
        }
    }

    #[test]
    fn a_new_number_is_one_of_its_kind() {
        let (one, two) = (uuid().expect("random"), uuid().expect("random"));
        assert_ne!(one, two);
        assert_eq!(one.len(), 36);
        assert_eq!(&one[14..15], "4");
    }
}
