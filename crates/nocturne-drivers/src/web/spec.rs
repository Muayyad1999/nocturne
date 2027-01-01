//! What a device type's file says about a camera or a recorder, as types, and
//! the reader that makes them. Every list of keys here is closed.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::read::{Keys, Place, Problems};
use crate::camera::{Class, Kind, WAYS_BACK, is_operation, property, topic};
use crate::profile::Maturity;

/// Where a line comes from. None of the three says that it ever met a device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The maker's published text.
    #[default]
    Doc,
    /// A standard.
    Std,
    /// Described by an independent open project, published by no maker.
    Seen,
}

const FROM: [(&str, Source); 3] = [
    ("doc", Source::Doc),
    ("std", Source::Std),
    ("seen", Source::Seen),
];

/// A regular expression that is equal to another when its text is.
#[derive(Clone, Debug)]
pub struct Pattern(pub Regex);

impl PartialEq for Pattern {
    fn eq(&self, other: &Pattern) -> bool {
        self.0.as_str() == other.0.as_str()
    }
}

impl Pattern {
    pub fn is_match(&self, text: &str) -> bool {
        self.0.is_match(text)
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    fn read(place: &Place<'_>) -> Option<Pattern> {
        let text = place.text();
        if text.is_empty() {
            return None;
        }
        match Regex::new(&text) {
            Ok(pattern) => Some(Pattern(pattern)),
            Err(error) => {
                let last = error.to_string();
                let last = last.lines().last().unwrap_or_default().trim();
                place.say(format_args!("is no pattern: {last}"));
                None
            }
        }
    }

    /// Whether it holds the whole text and not a piece of it.
    pub fn is_anchored(&self) -> bool {
        let text = self.as_str();
        // `a|b` at the top level anchors only its ends: `^a|b$`.
        text.starts_with('^')
            && text.ends_with('$')
            && !text.ends_with("\\$")
            && !splits_outside_brackets(text)
    }
}

fn splits_outside_brackets(text: &str) -> bool {
    let (mut depth, mut class, mut escaped) = (0_i32, false, false);
    for sign in text.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match sign {
            '\\' => escaped = true,
            '[' if !class => class = true,
            ']' if class => class = false,
            '(' if !class => depth += 1,
            ')' if !class => depth -= 1,
            '|' if !class && depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// By what a found thing is known to be of this make.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    /// The maker's id in the identification packs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder: Option<String>,
    /// `onvif` or `rtsp`: what it speaks, when nobody knows who built it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaks: Option<String>,
    pub kind: Vec<Kind>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FirstLogin {
    /// There is no password until somebody sets one.
    None,
    /// The maker prints it in the manual.
    Printed,
    #[default]
    Unknown,
}

/// A device fresh out of the box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct New {
    pub address: Option<String>,
    pub dhcp: Option<bool>,
    pub first_login: FirstLogin,
    pub password: Option<PasswordRule>,
    pub first_password: Option<FirstPassword>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PasswordRule {
    pub min: u32,
    pub max: u32,
    /// How many of capital letters, small letters, digits and signs.
    pub kinds: u32,
    /// Kinds that must be there, whatever the number.
    pub of: Vec<String>,
    /// Signs the maker refuses.
    pub never: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FirstPassword {
    /// `request` is a way that somebody proved; `page` is a person's.
    pub by_request: bool,
    pub watch: Option<Watched>,
    pub by_itself: Option<String>,
}

/// What a maker's search says that turns when somebody set the password.
#[derive(Clone, Debug, PartialEq)]
pub struct Watched {
    pub finder: String,
    pub field: String,
    pub becomes: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub path: String,
    pub needs: Option<String>,
}

/// What may stand in a request.
#[derive(Clone, Debug, PartialEq)]
pub struct Allowed {
    pub is: Pattern,
    pub like: String,
    /// In JSON it is a number.
    pub number: bool,
}

/// What may go out, said a second time about the finished line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Policy {
    pub read_only: Vec<Pattern>,
    pub uses: Vec<UseLine>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UseLine {
    pub line: Pattern,
    /// Where one address does everything: the field of the body that decides,
    /// and what may stand there.
    pub code: Option<(String, Vec<Value>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    Digest,
    Token,
}

/// When a device locks the login out.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Lock {
    pub tries: u32,
    pub minutes: u32,
    pub account: bool,
    pub address: bool,
    /// The property that says this device's own numbers.
    pub ask: Option<String>,
    /// From a manual, not from this device.
    pub assumed: bool,
}

/// The question whose answer says how many tries are left.
#[derive(Clone, Debug, PartialEq)]
pub struct TriesLeft {
    pub request: String,
    pub tries: Option<String>,
    pub unlock_s: Option<String>,
    pub locked: Option<(String, Value, Value)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Login {
    pub ways: Vec<SignIn>,
    /// Basic sign-in exists, and needs a person's yes for the one device.
    pub basic: bool,
    /// The standard has a list of accounts of its own.
    pub own_onvif_accounts: bool,
    pub refused: Vec<u16>,
    pub refused_in_answer: Vec<(String, Vec<Value>)>,
    pub not_allowed: Vec<u16>,
    pub not_allowed_in_answer: Vec<(String, Vec<Value>)>,
    pub lock: Option<Lock>,
    pub tells: Option<TriesLeft>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Pace {
    pub at_once: u32,
    pub gap_ms: u32,
    pub answer_s: u32,
    pub answer_kib: u32,
}

impl Default for Pace {
    /// What is careful where a file says nothing.
    fn default() -> Pace {
        Pace {
            at_once: 1,
            gap_ms: 100,
            answer_s: 10,
            answer_kib: 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    Keys,
    Json,
    Xml,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Done {
    Text(Pattern),
    Fields(Vec<(String, Vec<Value>)>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Absent {
    pub status: Vec<u16>,
    pub codes: Vec<(String, Vec<Value>)>,
    /// For a reading only.
    pub empty: bool,
    pub broken: bool,
}

/// How a make turns a password into what travels.
#[derive(Clone, Debug, PartialEq)]
pub struct Encrypt {
    pub key: String,
    pub send_key_as: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dialect {
    pub answers: Language,
    pub strip: String,
    pub inside: Option<String>,
    pub done: Option<Done>,
    pub refused: Option<Pattern>,
    pub absent: Absent,
    pub restart_needed: Vec<(String, Vec<Value>)>,
    pub plain: String,
    pub empty_body_needs_length: bool,
    pub encrypt: Option<Encrypt>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Store {
    pub read: String,
    pub write: String,
    pub whole: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Verb {
    Get,
    Post,
    Put,
    Delete,
}

impl Verb {
    pub fn as_str(self) -> &'static str {
        match self {
            Verb::Get => "GET",
            Verb::Post => "POST",
            Verb::Put => "PUT",
            Verb::Delete => "DELETE",
        }
    }
}

const VERBS: [(&str, Verb); 4] = [
    ("get", Verb::Get),
    ("post", Verb::Post),
    ("put", Verb::Put),
    ("delete", Verb::Delete),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Body {
    #[default]
    None,
    Json(Value),
    Xml(String),
    /// A file as a part of a form, under this name.
    Part(String),
    /// A file and nothing around it.
    File,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answers {
    #[default]
    Words,
    Jpeg,
    File,
}

/// One request of a make, as its file writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub name: String,
    pub verb: Verb,
    pub line: String,
    pub body: Body,
    pub class: Class,
    /// `false`: it is asked without a login.
    pub login: bool,
    pub answer: Answers,
    pub done: Option<Vec<(String, Vec<Value>)>>,
    /// Placeholders that never stand in anything shown.
    pub hide: Vec<String>,
    pub may_hold_secrets: bool,
    pub from: Source,
}

impl Request {
    /// Every placeholder in it, as `name` or `name:part`.
    pub fn placeholders(&self) -> Vec<String> {
        let mut found = super::fill::placeholders(&self.line);
        match &self.body {
            Body::Json(value) => walk_texts(value, &mut |text| {
                found.extend(super::fill::placeholders(text));
            }),
            Body::Xml(text) => found.extend(super::fill::placeholders(text)),
            Body::None | Body::Part(_) | Body::File => {}
        }
        found
    }

    /// Whether it goes on page by page.
    pub fn has_pages(&self) -> bool {
        self.placeholders().iter().any(|name| name == "num:offset")
    }
}

pub(super) fn walk_texts(value: &Value, with: &mut dyn FnMut(&str)) {
    match value {
        Value::String(text) => with(text),
        Value::Array(list) => list.iter().for_each(|value| walk_texts(value, with)),
        Value::Object(map) => map.values().for_each(|value| walk_texts(value, with)),
        _ => {}
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Api {
    pub schemes: Vec<String>,
    pub ports: BTreeMap<String, u16>,
    pub login: Login,
    pub pace: Pace,
    pub asks_from: u32,
    pub tells_from: u32,
    pub dialect: Dialect,
    pub secrets: Vec<Pattern>,
    pub store: Option<Store>,
    pub read_only_docs: Vec<String>,
    pub requests: IndexMap<String, Request>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Utc,
    DeviceLocal,
}

const CLOCKS: [(&str, Option<Clock>); 2] = [
    ("utc", Some(Clock::Utc)),
    ("device_local", Some(Clock::DeviceLocal)),
];

/// What a reading asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Asks {
    Request(String),
    Standard(String),
    /// A question that is opened, read until it gives nothing, and closed.
    Series {
        open: Option<String>,
        start: Option<String>,
        next: String,
        close: Option<String>,
        token: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub asks: Asks,
    pub with: Vec<(String, Value)>,
    pub login: bool,
    pub set: Vec<(String, Value)>,
    pub rows: Vec<String>,
    pub map: IndexMap<String, Field>,
    pub clock: Option<Clock>,
    pub merge_on: Option<String>,
    pub optional: bool,
}

/// Where a field of ours stands in the maker's answer.
#[derive(Clone, Debug, PartialEq)]
pub enum At {
    One(String),
    /// All of them together are one value of ours.
    All(Vec<String>),
    /// One of them, by what `by` or `which` says.
    Either(Vec<(String, String)>),
}

impl At {
    pub fn paths(&self) -> Vec<&str> {
        match self {
            At::One(path) => vec![path],
            At::All(paths) => paths.iter().map(String::as_str).collect(),
            At::Either(paths) => paths.iter().map(|(_, path)| path.as_str()).collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    /// Theirs is ours times this.
    Times(f64),
    /// Our 0 to 100 laid upon theirs.
    Between(f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Mask,
    DeviceLocal,
    Iso,
    Epoch,
    GmtText,
    Bit,
    Mac,
    Rows18x22,
    Packbits22x18,
    Hex18x22,
    WeekLines,
    WeekObjects,
    PosixZone,
    PosixSummer,
    List,
    Sizes,
    Range,
}

const FORMS: [(&str, Option<Form>); 17] = [
    ("mask", Some(Form::Mask)),
    ("device_local", Some(Form::DeviceLocal)),
    ("iso", Some(Form::Iso)),
    ("epoch", Some(Form::Epoch)),
    ("gmt_text", Some(Form::GmtText)),
    ("bit", Some(Form::Bit)),
    ("mac", Some(Form::Mac)),
    ("rows_18x22", Some(Form::Rows18x22)),
    ("packbits_22x18", Some(Form::Packbits22x18)),
    ("hex_18x22", Some(Form::Hex18x22)),
    ("week_lines", Some(Form::WeekLines)),
    ("week_objects", Some(Form::WeekObjects)),
    ("posix_zone", Some(Form::PosixZone)),
    ("posix_summer", Some(Form::PosixSummer)),
    ("list", Some(Form::List)),
    ("sizes", Some(Form::Sizes)),
    ("range", Some(Form::Range)),
];

impl Form {
    /// Those three only read.
    fn is_for_reading(self) -> bool {
        matches!(self, Form::List | Form::Sizes | Form::Range)
    }
}

/// How a week is written by a make.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeekForm {
    /// `"{kinds} {from}-{to}"`, for one text a piece.
    pub line: String,
    pub days: Vec<(String, u32)>,
    pub kinds: Vec<(String, i64)>,
    /// The field of a piece that says for what it is.
    pub kinds_at: Option<String>,
    pub day: String,
    pub slots: String,
    pub from: String,
    pub to: String,
    /// The field of a day that counts its pieces.
    pub count: Option<String>,
}

/// Which of the places holds a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Chosen {
    /// By what another field of ours says.
    By(String),
    /// By a field of theirs: where it stands, and our word for each of its values.
    Which(String, Vec<(String, Value)>),
}

/// A field of ours in a maker's answer or setting, both ways.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Where in the file it stands.
    pub place: String,
    pub at: At,
    /// Our word, and theirs: several for reading, or one for each place.
    pub table: Option<Vec<(String, Vec<Value>)>>,
    pub chosen: Option<Chosen>,
    pub scale: Option<Scale>,
    pub grid: Option<f64>,
    pub form: Option<Form>,
    pub week: Option<WeekForm>,
    pub line_break: Option<String>,
    /// Takes an address and no name.
    pub only_address: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub upto: Option<String>,
    pub after: Option<String>,
    pub nothing_when: Vec<Value>,
    pub from: Option<Source>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Then {
    pub cuts_off: bool,
    /// Only the addresses of the streams move.
    pub cuts_off_streams: bool,
    pub needs_restart: bool,
    pub may_restart: bool,
    pub breaks_streams: bool,
    pub answer_may_be_lost: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Together {
    #[default]
    Apart,
    All,
    These(Vec<String>),
}

/// Which entry of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub list: String,
    pub inside: Option<String>,
    pub where_: Vec<(String, Value)>,
    /// Any entry of a list inside it may fit.
    pub any: bool,
    pub nth: Nth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Nth {
    #[default]
    First,
    Number(u32),
    Slot,
}

/// What carries a way out.
#[derive(Clone, Debug, PartialEq)]
pub enum By {
    Doc(String),
    Request {
        name: String,
        read: Option<String>,
    },
    Standard(String),
    /// Ask for a number, then send the file under it.
    Upload {
        open: String,
        task: String,
        name: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct When {
    /// Only where the standard has the same accounts, or its own.
    pub own_onvif_accounts: Option<bool>,
    /// Only for a camera of one of these makers.
    pub joins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub place: String,
    pub by: By,
    pub base: Option<String>,
    pub pick: Option<Pick>,
    pub keys: IndexMap<String, Field>,
    pub with: Vec<(String, Value)>,
    /// A list in `with`: one request for each.
    pub with_each: Option<(String, Vec<Value>)>,
    pub together: Together,
    /// The reading that holds what this device allows.
    pub limits: Option<String>,
    pub then: Then,
    pub within_s: Option<u32>,
    pub clashes: Option<String>,
    pub when: When,
    pub from: Option<Source>,
}

/// One way to do a thing: its steps in their order.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub place: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Watch {
    pub request: String,
    /// Which entry of a list speaks of the camera that is meant.
    pub pick: Option<Pick>,
    pub state: String,
    pub percent: Option<String>,
    pub good: Vec<Value>,
    pub has_it: Vec<Value>,
    pub ask_again: Vec<Value>,
    pub bad: Vec<Value>,
    pub says: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    pub ways: Vec<Way>,
    /// The step of a person, where no request is published.
    pub by_hand: Option<String>,
    pub keeps: Option<Vec<String>>,
    pub way_back: String,
    pub evidence: Option<String>,
    pub back_within_s: Option<u32>,
    pub takes_min: Option<u32>,
    pub assumed: bool,
    pub becomes_new: bool,
    pub then_try: Vec<String>,
    pub watch: Option<Watch>,
}

/// Where a stream is.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamBy {
    Address(String),
    Ask { request: String, at: String },
    Standard(String),
    Picture(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub place: String,
    pub by: StreamBy,
    pub with: Vec<(String, Value)>,
    /// A property that must be on.
    pub needs: Option<String>,
    pub clock: Clock,
    /// `epoch`, or how the time is written.
    pub format: Option<String>,
    /// Speed by a new address and not by asking for it.
    pub reopen: bool,
}

/// Where a use looks: what the device is doing, or whether it can.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub request: String,
    pub at: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UseBy {
    Request(String),
    Standard(String),
    /// Sound back to the camera over the stream's own connection.
    RtspBack,
}

/// An argument of `args`: one of the caller's, or a number that always stands
/// there.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Named(String),
    Always(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Use {
    pub place: String,
    pub by: UseBy,
    pub code: Option<Value>,
    pub codes: Vec<(String, Value)>,
    pub with: Vec<(String, Value)>,
    pub args: Vec<Arg>,
    pub range: Option<(f64, f64)>,
    pub grid: Option<f64>,
    pub stops_itself: bool,
    pub always_send_both: bool,
    pub start: Vec<(String, Value)>,
    pub stop: Vec<(String, Value)>,
    /// A request of its own that ends it.
    pub stop_by: Option<String>,
    pub state: Option<Look>,
    pub can: Option<Look>,
    pub ask_each_time: bool,
    pub rows: Vec<String>,
    pub map: IndexMap<String, Field>,
    pub codec: Option<String>,
    pub rate: Option<u32>,
    pub from: Option<Source>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parts {
    /// `Code=…;action=…;index=…;data={…}`
    Lines,
    Xml,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EventsBy {
    Request {
        name: String,
        parts: Parts,
        beat_s: Option<u32>,
        /// What is sent only to say "still here": their kind and its state.
        beat: Vec<(String, String)>,
        what: Option<String>,
        state: Option<(String, Vec<Value>, Vec<Value>)>,
        channel: Option<String>,
        at: Option<String>,
        names: Vec<(String, String)>,
    },
    /// By the standard, whose engine has the standard's own topics. `names`
    /// are those this maker adds.
    PullPoint { names: Vec<(String, String)> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Until {
    FoundNone,
    FirstRowAgain,
    /// As long as the place says this.
    Not(String, Value),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Days {
    pub request: String,
    pub at: String,
    pub none: Value,
    pub event: Value,
    pub some: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Recordings {
    Ours(Box<Found>),
    Standard {
        op: String,
        clock: Clock,
    },
    /// A recorder that searches by itself.
    Search(Vec<Search>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub place: String,
    pub asks: Asks,
    pub rows: Vec<String>,
    pub map: IndexMap<String, Field>,
    pub clock: Clock,
    pub sorted: bool,
    pub until: Until,
    pub days: Vec<Days>,
    pub fetch: Option<String>,
    pub fetch_span: Option<String>,
    pub container: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    pub by: String,
    pub request: String,
    pub with: Vec<(String, Value)>,
    pub rows: Vec<String>,
    pub map: IndexMap<String, Field>,
    pub clock: Clock,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channels {
    pub steps: Vec<Read>,
    pub states: Vec<(String, Vec<Value>)>,
    pub reasons: Vec<(String, Vec<Value>)>,
    pub power: Vec<(String, Vec<Value>)>,
    /// `false`: it lists its cameras and never says whether they are there.
    pub says_state: bool,
    pub own_network: Option<String>,
    pub says_port: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Limits {
    pub streams: Option<u32>,
    pub films: Option<u32>,
    pub users: Option<u32>,
    pub assumed: bool,
}

/// The camera part of a device type, whole: its own file over its parents'.
#[derive(Clone, Debug, PartialEq)]
pub struct Make {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub kind: Kind,
    pub maturity: Maturity,
    /// Recordings of real devices that prove lines of this file.
    pub proven: Vec<String>,
    pub identity: Option<Identity>,
    pub new: New,
    pub forgot: Vec<String>,
    pub page: Option<Page>,
    pub says: Vec<(String, Vec<String>)>,
    pub values: IndexMap<String, Allowed>,
    pub policy: Policy,
    pub api: Api,
    pub reads: IndexMap<String, Vec<Read>>,
    pub settings: IndexMap<String, Vec<Way>>,
    pub operations: IndexMap<String, Operation>,
    pub streams: IndexMap<String, Vec<Stream>>,
    pub uses: IndexMap<String, Vec<Use>>,
    pub events: Vec<EventsBy>,
    pub recordings: Vec<Recordings>,
    pub channels: Option<Channels>,
    pub limits: Limits,
}

// --------------------------------------------------------------- the reader

/// Every key, by where it may stand. The guide in `docs/profiles.md` explains
/// them; a test holds the two against each other.
pub mod known {
    pub const FILE: &[&str] = &[
        "id",
        "name",
        "vendor",
        "kind",
        "extends",
        "maturity",
        "proven",
        "description",
        "detect",
        "new",
        "forgot",
        "page",
        "says",
        "values",
        "policy",
        "api",
        "reads",
        "settings",
        "operations",
        "streams",
        "use",
        "events",
        "recordings",
        "channels",
        "limits",
    ];
    pub const DETECT: &[&str] = &["identity"];
    pub const IDENTITY: &[&str] = &["builder", "speaks", "kind"];
    pub const NEW: &[&str] = &[
        "address",
        "dhcp",
        "first_login",
        "password",
        "first_password",
    ];
    pub const PASSWORD: &[&str] = &["min", "max", "kinds", "of", "never"];
    pub const FIRST_PASSWORD: &[&str] = &["way", "watch", "by_itself"];
    pub const WATCHED: &[&str] = &["finder", "field", "becomes"];
    pub const PAGE: &[&str] = &["path", "needs"];
    pub const VALUE: &[&str] = &["is", "like", "number"];
    pub const POLICY: &[&str] = &["read_only", "use"];
    pub const USE_LINE: &[&str] = &["line", "field", "is"];
    pub const API: &[&str] = &[
        "schemes",
        "ports",
        "login",
        "pace",
        "channel",
        "dialect",
        "secrets",
        "store",
        "read_only_docs",
        "requests",
    ];
    pub const PORTS: &[&str] = &["http", "https", "rtsp", "maker"];
    pub const LOGIN: &[&str] = &[
        "ways",
        "basic",
        "onvif_accounts",
        "refused",
        "refused_in_answer",
        "not_allowed",
        "not_allowed_in_answer",
        "lock",
        "tells_tries_left",
    ];
    pub const LOCK: &[&str] = &["tries", "minutes", "locks", "ask", "assumed"];
    pub const TRIES_LEFT: &[&str] = &["request", "tries", "unlock_s", "locked"];
    pub const LOCKED: &[&str] = &["at", "as"];
    pub const PACE: &[&str] = &["at_once", "gap_ms", "answer_s", "answer_kib"];
    pub const CHANNEL: &[&str] = &["asks_from", "tells_from"];
    pub const DIALECT: &[&str] = &[
        "answers",
        "strip",
        "inside",
        "done",
        "refused",
        "absent",
        "restart_needed",
        "plain",
        "empty_body_needs_length",
        "encrypt",
    ];
    pub const ABSENT: &[&str] = &["status", "codes", "empty", "broken"];
    pub const ENCRYPT: &[&str] = &["key", "scheme", "encoding", "send_key_as"];
    pub const STORE: &[&str] = &["read", "write", "whole"];
    pub const REQUEST: &[&str] = &[
        "get",
        "post",
        "put",
        "delete",
        "json",
        "xml",
        "file",
        "class",
        "login",
        "answer",
        "done",
        "hide",
        "may_hold_secrets",
        "from",
    ];
    pub const READ: &[&str] = &[
        "request", "onvif", "open", "next", "close", "with", "token", "login", "set", "rows",
        "map", "clock", "merge_on", "optional",
    ];
    pub const READ_FIELD: &[&str] = &[
        "at",
        "form",
        "as",
        "scale",
        "upto",
        "after",
        "nothing_when",
        "from",
    ];
    pub const WAY: &[&str] = &[
        "doc", "request", "read", "onvif", "steps", "open", "task", "base", "keys", "with", "pick",
        "together", "limits", "then", "check", "clashes", "when", "only", "from",
    ];
    pub const THEN: &[&str] = &[
        "cuts_off",
        "needs_restart",
        "may_restart",
        "breaks_streams",
        "answer_may_be_lost",
    ];
    pub const CHECK: &[&str] = &["within_s"];
    pub const WHEN: &[&str] = &["onvif_accounts", "joins"];
    pub const PICK: &[&str] = &["list", "inside", "where", "where_any", "nth"];
    pub const FIELD: &[&str] = &[
        "at",
        "as",
        "by",
        "which",
        "scale",
        "grid",
        "form",
        "line_break",
        "only",
        "min",
        "max",
        "from",
    ];
    /// Beside `form: week_lines`.
    pub const WEEK_LINES: &[&str] = &["at", "form", "line", "days", "kinds", "max"];
    /// Beside `form: week_objects`, where `from` is a place.
    pub const WEEK_OBJECTS: &[&str] = &[
        "at", "form", "day", "days", "slots", "from", "to", "count", "kinds", "max",
    ];
    pub const WHICH: &[&str] = &["at", "as"];
    pub const OPERATION: &[&str] = &[
        "ways",
        "only",
        "by_hand",
        "keeps",
        "way_back",
        "evidence",
        "back_within_s",
        "takes_min",
        "assumed",
        "becomes",
        "then_try",
        "watch",
    ];
    pub const WATCH: &[&str] = &[
        "request",
        "pick",
        "state",
        "percent",
        "good",
        "has_it",
        "ask_again",
        "bad",
        "says",
    ];
    pub const STREAM: &[&str] = &[
        "rtsp", "ask", "with", "at", "onvif", "request", "needs", "clock", "format", "speed",
        "only",
    ];
    pub const USE: &[&str] = &[
        "request",
        "onvif",
        "rtsp_back",
        "code",
        "codes",
        "with",
        "args",
        "range",
        "grid",
        "stops_itself",
        "always_send_both",
        "start",
        "stop",
        "state",
        "can",
        "ask_each_time",
        "rows",
        "map",
        "codec",
        "rate",
        "only",
        "from",
    ];
    pub const LOOK: &[&str] = &["request", "at"];
    pub const EVENT: &[&str] = &[
        "request", "read", "beat_s", "beat", "map", "names", "onvif", "only",
    ];
    pub const EVENT_MAP: &[&str] = &["what", "state", "channel", "at"];
    pub const EVENT_STATE: &[&str] = &["at", "as"];
    pub const RECORDING: &[&str] = &[
        "find",
        "open",
        "start",
        "next",
        "close",
        "token",
        "rows",
        "map",
        "clock",
        "sorted",
        "read_until",
        "days",
        "fetch",
        "fetch_span",
        "container",
        "onvif",
        "search",
        "only",
    ];
    pub const UNTIL: &[&str] = &["at", "not"];
    pub const DAYS: &[&str] = &["request", "at", "as"];
    pub const SEARCH: &[&str] = &["by", "request", "with", "rows", "map", "clock"];
    pub const CHANNELS: &[&str] = &[
        "steps",
        "states",
        "reasons",
        "power",
        "says_state",
        "own_network",
    ];
    pub const OWN_NETWORK: &[&str] = &["addresses", "says_port"];
    pub const LIMITS: &[&str] = &["streams", "films", "users", "assumed"];
}

/// The same place, after saying what in it is none of these words: a table with
/// a word nobody reads would load and mean less than it says.
fn only<'p, 'f>(place: Option<&'p Place<'f>>, words: &[&str]) -> Option<&'p Place<'f>> {
    place.inspect(|place| {
        place.keys(words);
    })
}

fn pairs(place: Option<&Place<'_>>) -> Vec<(String, Value)> {
    place
        .map(|place| {
            place
                .entries()
                .into_iter()
                .map(|(name, place)| (name, place.value()))
                .collect()
        })
        .unwrap_or_default()
}

/// `{<path>: value | [value]}`
fn tests(place: Option<&Place<'_>>) -> Vec<(String, Vec<Value>)> {
    place
        .map(|place| {
            place
                .entries()
                .into_iter()
                .map(|(path, place)| {
                    check_path(&place, &path);
                    (path, place.values())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A path, with the placeholders of the program in it.
fn path(place: &Place<'_>) -> String {
    let text = place.text();
    check_path(place, &text);
    text
}

fn check_path(place: &Place<'_>, text: &str) {
    if text.is_empty() || text == ROW {
        return;
    }
    let plain = text
        .replace("{index}", "0")
        .replace("{channel}", "1")
        .replace("{set}", "0")
        .replace("{slot}", "0");
    if let Err(why) = super::tree::Path::read(&plain) {
        place.say(why);
    }
}

/// The number of the row itself.
pub const ROW: &str = "{*}";

fn status(place: Option<&Place<'_>>) -> Vec<u16> {
    place
        .map(|place| {
            place
                .list_or_one()
                .iter()
                .map(|place| {
                    let number = place.count();
                    if !(100..=999).contains(&number) {
                        place.say("is no HTTP status");
                    }
                    number as u16
                })
                .collect()
        })
        .unwrap_or_default()
}

fn from(keys: &Keys<'_>) -> Option<Source> {
    keys.get("from").map(|place| place.word(&FROM))
}

/// Reads a whole file, its parents already under it.
pub fn make(whole: &serde_yaml_ng::Value, problems: &Problems) -> Option<Make> {
    let file = Place {
        at: String::new(),
        is: whole,
        problems,
    }
    .keys(known::FILE);
    let kinds: Vec<(&str, Option<Kind>)> = Kind::ALL
        .iter()
        .map(|(name, kind)| (*name, Some(*kind)))
        .collect();
    let kind = file.get("kind").and_then(|place| place.word(&kinds));
    let maturity = match file.text("maturity").as_deref() {
        Some("verified") => Maturity::Verified,
        Some("community") => Maturity::Community,
        Some("experimental") | None => Maturity::Experimental,
        Some(other) => {
            problems.say(
                "maturity",
                format_args!("`{other}` is not one of: verified, community, experimental"),
            );
            Maturity::Experimental
        }
    };
    let detect = file.get("detect").map(|place| place.keys(known::DETECT));
    let identity = detect
        .as_ref()
        .and_then(|keys| keys.get("identity"))
        .map(identity);
    let make = Make {
        id: file.text("id").unwrap_or_default(),
        name: file.text("name").unwrap_or_default(),
        vendor: file.text("vendor").unwrap_or_default(),
        kind: kind.unwrap_or(Kind::Camera),
        maturity,
        proven: file.texts("proven"),
        identity,
        new: file.get("new").map(new).unwrap_or_default(),
        forgot: file.texts("forgot"),
        page: file.get("page").map(|place| {
            let keys = place.keys(known::PAGE);
            Page {
                path: keys.text("path").unwrap_or_else(|| "/".into()),
                needs: keys.text("needs"),
            }
        }),
        says: file
            .get("says")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .map(|(word, place)| {
                        if !crate::camera::is_word(&word) {
                            place.say("is no word of ours");
                        }
                        (word, place.texts())
                    })
                    .collect()
            })
            .unwrap_or_default(),
        values: file.get("values").map(values).unwrap_or_default(),
        policy: file.get("policy").map(policy).unwrap_or_default(),
        api: file.get("api").map(api).unwrap_or_default(),
        reads: file
            .get("reads")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .filter_map(|(name, place)| {
                        let Some(topic) = topic(&name) else {
                            place.say("is no topic");
                            return None;
                        };
                        let reads = place
                            .list()
                            .iter()
                            .filter_map(|place| read(place, topic))
                            .collect();
                        Some((name, reads))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        settings: file
            .get("settings")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .filter_map(|(name, place)| {
                        if property(&name).is_none() {
                            place.say("is no word of ours");
                            return None;
                        }
                        let ways = place
                            .list()
                            .iter()
                            .map(|place| way(place, Some(&name)))
                            .collect();
                        Some((name, ways))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        operations: file
            .get("operations")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .filter_map(|(name, place)| {
                        if !is_operation(&name) {
                            place.say("is no operation there is");
                            return None;
                        }
                        let operation = operation(&place);
                        Some((name, operation))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        streams: file
            .get("streams")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .filter_map(|(name, place)| {
                        if !crate::camera::STREAMS.contains(&name.as_str()) {
                            place.say("is no stream there is");
                            return None;
                        }
                        let ways = place
                            .list()
                            .iter()
                            .filter_map(|place| stream(place, &name))
                            .collect();
                        Some((name, ways))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        uses: file
            .get("use")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .filter_map(|(name, place)| {
                        if !crate::camera::USES.contains(&name.as_str()) {
                            place.say("is no use there is");
                            return None;
                        }
                        let ways = place.list().iter().filter_map(use_).collect();
                        Some((name, ways))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        events: file
            .get("events")
            .map(|place| place.list().iter().filter_map(events).collect())
            .unwrap_or_default(),
        recordings: file
            .get("recordings")
            .map(|place| place.list().iter().filter_map(recordings).collect())
            .unwrap_or_default(),
        channels: file.get("channels").map(channels),
        limits: file
            .get("limits")
            .map(|place| {
                let keys = place.keys(known::LIMITS);
                Limits {
                    streams: keys.count("streams"),
                    films: keys.count("films"),
                    users: keys.count("users"),
                    assumed: keys.yes("assumed"),
                }
            })
            .unwrap_or_default(),
    };
    kind.map(|_| make)
}

fn identity(place: &Place<'_>) -> Identity {
    let keys = place.keys(known::IDENTITY);
    let builder = keys.text("builder");
    let speaks = keys.text("speaks");
    if builder.is_some() == speaks.is_some() {
        place.say("names either a `builder` or what it `speaks`");
    }
    if let Some(speaks) = &speaks
        && speaks != "onvif"
        && speaks != "rtsp"
    {
        place.say(format_args!(
            "speaks: `{speaks}` is not one of: onvif, rtsp"
        ));
    }
    let kinds: Vec<(&str, Option<Kind>)> = Kind::ALL
        .iter()
        .map(|(name, kind)| (*name, Some(*kind)))
        .collect();
    let kind: Vec<Kind> = keys
        .get("kind")
        .map(|place| {
            place
                .list_or_one()
                .iter()
                .filter_map(|place| place.word(&kinds))
                .collect()
        })
        .unwrap_or_default();
    if kind.is_empty() {
        place.say("must say for which `kind` it is");
    }
    Identity {
        builder,
        speaks,
        kind,
    }
}

fn new(place: &Place<'_>) -> New {
    let keys = place.keys(known::NEW);
    if let Some(address) = keys.get("address")
        && address.text().parse::<std::net::IpAddr>().is_err()
    {
        address.say("is no address");
    }
    New {
        address: keys.text("address"),
        dhcp: keys.get("dhcp").map(Place::yes),
        first_login: keys
            .get("first_login")
            .map(|place| {
                place.word(&[("none", FirstLogin::None), ("printed", FirstLogin::Printed)])
            })
            .unwrap_or_default(),
        password: keys.get("password").map(|place| {
            let keys = place.keys(known::PASSWORD);
            let rule = PasswordRule {
                min: keys.count("min").unwrap_or(1),
                max: keys.count("max").unwrap_or(64),
                kinds: keys.count("kinds").unwrap_or(1),
                of: keys.texts("of"),
                never: keys.text("never").unwrap_or_default(),
            };
            if rule.min == 0 || rule.min > rule.max || rule.kinds == 0 || rule.kinds > 4 {
                place.say("is a rule no password keeps");
            }
            for of in &rule.of {
                if !["letters", "digits", "signs"].contains(&of.as_str()) {
                    place.say(format_args!(
                        "of: `{of}` is not one of: letters, digits, signs"
                    ));
                }
            }
            rule
        }),
        first_password: keys.get("first_password").map(|place| {
            let keys = place.keys(known::FIRST_PASSWORD);
            FirstPassword {
                by_request: keys
                    .get("way")
                    .is_some_and(|place| place.word(&[("page", false), ("request", true)])),
                watch: keys.get("watch").map(|place| {
                    let keys = place.keys(known::WATCHED);
                    Watched {
                        finder: keys.text("finder").unwrap_or_default(),
                        field: keys.text("field").unwrap_or_default(),
                        becomes: keys.get("becomes").map(Place::value).unwrap_or_default(),
                    }
                }),
                by_itself: keys.text("by_itself"),
            }
        }),
    }
}

fn values(place: &Place<'_>) -> IndexMap<String, Allowed> {
    place
        .entries()
        .into_iter()
        .filter_map(|(name, place)| {
            if super::fill::PROGRAMS.contains(&name.as_str()) {
                place.say("the program fills this in by itself");
                return None;
            }
            let keys = place.keys(known::VALUE);
            let Some(is) = keys.get("is") else {
                place.say("needs a pattern, `is`");
                return None;
            };
            let Some(like) = keys.text("like") else {
                place.say("needs an example, `like`");
                return None;
            };
            let is = Pattern::read(is)?;
            Some((
                name,
                Allowed {
                    is,
                    like,
                    number: keys.yes("number"),
                },
            ))
        })
        .collect()
}

fn policy(place: &Place<'_>) -> Policy {
    let keys = place.keys(known::POLICY);
    Policy {
        read_only: keys
            .get("read_only")
            .map(|place| place.list().iter().filter_map(Pattern::read).collect())
            .unwrap_or_default(),
        uses: keys
            .get("use")
            .map(|place| place.list().iter().filter_map(use_line).collect())
            .unwrap_or_default(),
    }
}

fn use_line(place: &Place<'_>) -> Option<UseLine> {
    if !place.is_map() {
        return Some(UseLine {
            line: Pattern::read(place)?,
            code: None,
        });
    }
    let keys = place.keys(known::USE_LINE);
    let (Some(line), Some(field), Some(is)) = (keys.get("line"), keys.get("field"), keys.get("is"))
    else {
        place.say("needs `line`, `field` and `is`");
        return None;
    };
    Some(UseLine {
        line: Pattern::read(line)?,
        code: Some((path(field), is.values())),
    })
}

fn api(place: &Place<'_>) -> Api {
    let keys = place.keys(known::API);
    let requests = keys.get("requests").map(|place| {
        place
            .entries()
            .into_iter()
            .filter_map(|(name, place)| Some((name.clone(), request(&place, name)?)))
            .collect()
    });
    let schemes = keys.texts("schemes");
    for scheme in &schemes {
        if scheme != "https" && scheme != "http" {
            keys.say(format_args!(
                "schemes: `{scheme}` is not one of: https, http"
            ));
        }
    }
    let channel = keys.get("channel").map(|place| place.keys(known::CHANNEL));
    let from = |key: &str| {
        let from = channel
            .as_ref()
            .and_then(|keys| keys.count(key))
            .unwrap_or(1);
        if from > 1 {
            keys.say(format_args!("channel.{key}: counts from 0 or from 1"));
        }
        from.min(1)
    };
    Api {
        schemes,
        ports: keys
            .get("ports")
            .map(|place| {
                let keys = place.keys(known::PORTS);
                keys.names()
                    .filter_map(|name| {
                        let number = keys.count(name)?;
                        match u16::try_from(number) {
                            Ok(port) if port > 0 => Some((name.to_string(), port)),
                            _ => {
                                place.say(format_args!("{name}: is no port"));
                                None
                            }
                        }
                    })
                    .collect()
            })
            .unwrap_or_default(),
        login: keys.get("login").map(login).unwrap_or_default(),
        pace: keys
            .get("pace")
            .map(|place| {
                let keys = place.keys(known::PACE);
                let usual = Pace::default();
                let pace = Pace {
                    at_once: keys.count("at_once").unwrap_or(usual.at_once),
                    gap_ms: keys.count("gap_ms").unwrap_or(usual.gap_ms),
                    answer_s: keys.count("answer_s").unwrap_or(usual.answer_s),
                    answer_kib: keys.count("answer_kib").unwrap_or(usual.answer_kib),
                };
                let largest = (super::tree::MAX_ANSWER / 1024) as u32;
                if pace.at_once == 0 || pace.answer_s == 0 || pace.answer_kib == 0 {
                    place.say("would never ask anything");
                }
                if pace.answer_kib > largest {
                    place.say(format_args!("answer_kib: no answer over {largest} is read"));
                }
                pace
            })
            .unwrap_or_default(),
        asks_from: from("asks_from"),
        tells_from: from("tells_from"),
        dialect: keys.get("dialect").map(dialect).unwrap_or_default(),
        secrets: keys
            .get("secrets")
            .map(|place| place.list().iter().filter_map(Pattern::read).collect())
            .unwrap_or_default(),
        store: keys.get("store").and_then(|place| {
            let keys = place.keys(known::STORE);
            let (Some(read), Some(write)) = (keys.text("read"), keys.text("write")) else {
                place.say("needs `read` and `write`");
                return None;
            };
            Some(Store {
                read,
                write,
                whole: keys.yes("whole"),
            })
        }),
        read_only_docs: keys.texts("read_only_docs"),
        requests: requests.unwrap_or_default(),
    }
}

fn login(place: &Place<'_>) -> Login {
    let keys = place.keys(known::LOGIN);
    Login {
        ways: keys
            .get("ways")
            .map(|place| {
                place
                    .list_or_one()
                    .iter()
                    .filter_map(|place| {
                        place.word(&[
                            ("digest", Some(SignIn::Digest)),
                            ("token", Some(SignIn::Token)),
                        ])
                    })
                    .collect()
            })
            .unwrap_or_default(),
        basic: keys
            .get("basic")
            .is_some_and(|place| place.word(&[("ask", true)])),
        own_onvif_accounts: keys
            .get("onvif_accounts")
            .is_some_and(|place| place.word(&[("same", false), ("own", true)])),
        refused: status(keys.get("refused")),
        refused_in_answer: tests(keys.get("refused_in_answer")),
        not_allowed: status(keys.get("not_allowed")),
        not_allowed_in_answer: tests(keys.get("not_allowed_in_answer")),
        lock: keys.get("lock").map(|place| {
            let keys = place.keys(known::LOCK);
            let mut lock = Lock {
                tries: keys.count("tries").unwrap_or(0),
                minutes: keys.count("minutes").unwrap_or(0),
                ask: keys.text("ask"),
                assumed: keys.yes("assumed"),
                ..Lock::default()
            };
            for what in keys.texts("locks") {
                match what.as_str() {
                    "account" => lock.account = true,
                    "address" => lock.address = true,
                    other => place.say(format_args!(
                        "locks: `{other}` is not one of: account, address"
                    )),
                }
            }
            if lock.tries == 0 {
                place.say("must say after how many `tries`");
            }
            if let Some(ask) = &lock.ask
                && property(ask).is_none()
            {
                place.say(format_args!("ask: `{ask}` is no word of ours"));
            }
            lock
        }),
        tells: keys.get("tells_tries_left").and_then(|place| {
            let keys = place.keys(known::TRIES_LEFT);
            let Some(request) = keys.text("request") else {
                place.say("needs a `request`");
                return None;
            };
            Some(TriesLeft {
                request,
                tries: keys.get("tries").map(path),
                unlock_s: keys.get("unlock_s").map(path),
                locked: keys.get("locked").and_then(|place| {
                    let keys = place.keys(known::LOCKED);
                    let table = pairs(only(keys.get("as"), &["true", "false"]));
                    let of = |word: &str| {
                        table
                            .iter()
                            .find(|(ours, _)| ours == word)
                            .map(|(_, theirs)| theirs.clone())
                    };
                    match (keys.get("at").map(path), of("true"), of("false")) {
                        (Some(at), Some(yes), Some(no)) => Some((at, yes, no)),
                        _ => {
                            place.say("needs `at`, and `as` with \"true\" and \"false\"");
                            None
                        }
                    }
                }),
            })
        }),
    }
}

fn dialect(place: &Place<'_>) -> Dialect {
    let keys = place.keys(known::DIALECT);
    let absent = keys.get("absent").map(|place| place.keys(known::ABSENT));
    Dialect {
        answers: keys
            .get("answers")
            .map(|place| {
                place.word(&[
                    ("keys", Language::Keys),
                    ("json", Language::Json),
                    ("xml", Language::Xml),
                ])
            })
            .unwrap_or_default(),
        strip: keys.text("strip").unwrap_or_default(),
        inside: keys.get("inside").map(path),
        done: keys.get("done").and_then(|place| {
            if place.is_map() {
                Some(Done::Fields(tests(Some(place))))
            } else {
                Pattern::read(place).map(Done::Text)
            }
        }),
        refused: keys.get("refused").and_then(Pattern::read),
        absent: absent
            .map(|keys| Absent {
                status: status(keys.get("status")),
                codes: tests(keys.get("codes")),
                empty: keys.yes("empty"),
                broken: keys.yes("broken"),
            })
            .unwrap_or_default(),
        restart_needed: tests(keys.get("restart_needed")),
        plain: {
            let plain = keys.text("plain").unwrap_or_default();
            if let Some(sign) = plain.chars().find(|sign| {
                !sign.is_ascii_graphic()
                    || matches!(sign, '&' | '=' | '#' | '%' | '+' | '?' | '/' | ';')
            }) {
                keys.say(format_args!(
                    "plain: `{sign}` means something in a request and is always encoded"
                ));
            }
            plain
        },
        empty_body_needs_length: keys.yes("empty_body_needs_length"),
        encrypt: keys.get("encrypt").and_then(|place| {
            let keys = place.keys(known::ENCRYPT);
            for (key, only) in [("scheme", "rsa_pkcs1"), ("encoding", "base64")] {
                if keys.text(key).as_deref() != Some(only) {
                    place.say(format_args!("{key}: only `{only}` is known"));
                }
            }
            match (keys.text("key"), keys.text("send_key_as")) {
                (Some(key), Some(send_key_as)) => Some(Encrypt { key, send_key_as }),
                _ => {
                    place.say("needs `key` and `send_key_as`");
                    None
                }
            }
        }),
    }
}

fn request(place: &Place<'_>, name: String) -> Option<Request> {
    let keys = place.keys(known::REQUEST);
    let verbs: Vec<(Verb, String)> = VERBS
        .iter()
        .filter_map(|(key, verb)| Some((*verb, keys.text(key)?)))
        .collect();
    let [(verb, line)] = verbs.as_slice() else {
        place.say("needs exactly one of: get, post, put, delete");
        return None;
    };
    let classes: Vec<(&str, Option<Class>)> = Class::ALL
        .iter()
        .map(|(name, class)| (*name, Some(*class)))
        .collect();
    let Some(class) = keys.get("class") else {
        place.say("must say its `class`: what it does to the device");
        return None;
    };
    let class = class.word(&classes)?;
    let Some(origin) = keys.get("from") else {
        place.say("must say where it comes `from`: doc, std or seen");
        return None;
    };
    let mut bodies = Vec::new();
    if let Some(json) = keys.get("json") {
        match serde_json::to_value(json.is) {
            Ok(value) => bodies.push(Body::Json(value)),
            Err(why) => json.say(why),
        }
    }
    if let Some(xml) = keys.text("xml") {
        bodies.push(Body::Xml(xml));
    }
    if let Some(file) = keys.text("file") {
        bodies.push(if file == "body" {
            Body::File
        } else {
            Body::Part(file)
        });
    }
    if bodies.len() > 1 {
        place.say("has more than one body");
    }
    if !line.starts_with('/') {
        place.say("must begin with a `/`: the address of the device is never in a file");
    }
    Some(Request {
        name,
        verb: *verb,
        line: line.clone(),
        body: bodies.pop().unwrap_or_default(),
        class,
        login: keys
            .get("login")
            .is_none_or(|place| !place.word(&[("none", true)])),
        answer: keys
            .get("answer")
            .map(|place| place.word(&[("jpeg", Answers::Jpeg), ("file", Answers::File)]))
            .unwrap_or_default(),
        done: keys.get("done").map(|place| tests(Some(place))),
        hide: keys.texts("hide"),
        may_hold_secrets: keys.yes("may_hold_secrets"),
        from: origin.word(&FROM),
    })
}

fn read(place: &Place<'_>, topic: &crate::camera::Topic) -> Option<Read> {
    let keys = place.keys(known::READ);
    let asks = asks(place, &keys, false)?;
    let clock = keys.get("clock").and_then(|place| place.word(&CLOCKS));
    let map = map(keys.get("map"), topic);
    let set = pairs(keys.get("set"));
    for (name, _) in &set {
        if topic.field(name).is_none() {
            place.say(format_args!("set.{name}: is no field of {}", topic.name));
        }
    }
    if let Some(on) = keys.text("merge_on")
        && !map.contains_key(&on)
    {
        place.say(format_args!("merge_on: `{on}` is not in its `map`"));
    }
    if map.is_empty() && !matches!(asks, Asks::Standard(_)) {
        place.say("needs a `map`: what the answer means");
    }
    Some(Read {
        asks,
        with: pairs(keys.get("with")),
        login: keys
            .get("login")
            .is_none_or(|place| !place.word(&[("none", true)])),
        set,
        rows: rows(keys.get("rows")),
        map,
        clock,
        merge_on: keys.text("merge_on"),
        optional: keys.yes("optional"),
    })
}

fn rows(place: Option<&Place<'_>>) -> Vec<String> {
    place
        .map(|place| {
            place
                .list_or_one()
                .iter()
                .map(|place| {
                    let text = path(place);
                    if !text.contains("[*]") {
                        place.say("names no list: a `[*]` is missing");
                    }
                    text
                })
                .collect()
        })
        .unwrap_or_default()
}

fn asks(place: &Place<'_>, keys: &Keys<'_>, film: bool) -> Option<Asks> {
    let single = if film { "find" } else { "request" };
    let mut found = Vec::new();
    if let Some(name) = keys.text(single) {
        found.push(Asks::Request(name));
    }
    if let Some(name) = keys.text("onvif") {
        found.push(Asks::Standard(name));
    }
    if let Some(next) = keys.text("next") {
        found.push(Asks::Series {
            open: keys.text("open"),
            start: film.then(|| keys.text("start")).flatten(),
            next,
            close: keys.text("close"),
            token: keys.get("token").map(path),
        });
        if keys.has("open") != keys.has("token") {
            place.say("`open` and `token` belong together");
        }
    } else if keys.has("open") || keys.has("close") || keys.has("token") || keys.has("start") {
        place.say("a series needs its `next`");
    }
    if found.len() != 1 {
        place.say(format_args!(
            "needs exactly one of: {single}, onvif, next with open and close"
        ));
        return None;
    }
    found.pop()
}

fn map(place: Option<&Place<'_>>, topic: &crate::camera::Topic) -> IndexMap<String, Field> {
    place
        .map(|place| {
            place
                .entries()
                .into_iter()
                .filter_map(|(name, place)| {
                    if topic.field(&name).is_none() {
                        place.say(format_args!("is no field of {}", topic.name));
                        return None;
                    }
                    Some((name, field(&place, true)?))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Any field that is not one of a topic of ours: presets, for instance.
fn free_map(place: Option<&Place<'_>>, allowed: &[&str]) -> IndexMap<String, Field> {
    place
        .map(|place| {
            place
                .entries()
                .into_iter()
                .filter_map(|(name, place)| {
                    if !allowed.contains(&name.as_str()) {
                        place.say(format_args!("is not one of: {}", allowed.join(", ")));
                        return None;
                    }
                    Some((name, field(&place, true)?))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn field(place: &Place<'_>, reading: bool) -> Option<Field> {
    let plain = |at: At| Field {
        place: place.at.clone(),
        at,
        table: None,
        chosen: None,
        scale: None,
        grid: None,
        form: None,
        week: None,
        line_break: None,
        only_address: false,
        min: None,
        max: None,
        upto: None,
        after: None,
        nothing_when: Vec::new(),
        from: None,
    };
    if !place.is_map() {
        return Some(plain(At::One(path(place))));
    }
    let form = place
        .is
        .get("form")
        .and_then(serde_yaml_ng::Value::as_str)
        .unwrap_or_default();
    let known = match (reading, form) {
        (false, "week_lines") => known::WEEK_LINES,
        (false, "week_objects") => known::WEEK_OBJECTS,
        (true, _) => known::READ_FIELD,
        (false, _) => known::FIELD,
    };
    if !reading && (place.is.get("upto").is_some() || place.is.get("after").is_some()) {
        place.say("text may only be cut in a reading: a setting is written back");
        return None;
    }
    let keys = place.keys(known);
    let Some(at) = keys.get("at") else {
        place.say("needs its place, `at`");
        return None;
    };
    let at = if at.is_map() {
        At::Either(
            at.entries()
                .into_iter()
                .map(|(word, place)| (word, path(&place)))
                .collect(),
        )
    } else if at.is_list() {
        At::All(at.list().iter().map(path).collect())
    } else {
        At::One(path(at))
    };
    let form = keys.get("form").and_then(|place| {
        let form = place.word(&FORMS);
        if !reading && form.is_some_and(Form::is_for_reading) {
            place.say("only reads: a setting needs one that can be written back");
        }
        form
    });
    let week = match form {
        Some(Form::WeekLines | Form::WeekObjects) if !reading => Some(week(place, &keys, form)),
        _ => None,
    };
    let (chosen, origin) = if week.is_some() {
        (None, None)
    } else {
        (chosen(place, &keys), from(&keys))
    };
    Some(Field {
        table: if week.is_some() {
            None
        } else {
            keys.get("as").map(|place| {
                place
                    .entries()
                    .into_iter()
                    .map(|(ours, place)| (ours, place.values()))
                    .collect()
            })
        },
        chosen,
        scale: keys.get("scale").map(scale),
        grid: keys.number("grid").inspect(|grid| {
            if *grid < 1.0 {
                place.say("grid: must be 1 or more");
            }
        }),
        form,
        week,
        line_break: keys.text("line_break"),
        only_address: keys
            .get("only")
            .is_some_and(|place| place.word(&[("address", true)])),
        min: keys.number("min"),
        max: keys.number("max"),
        upto: keys.text("upto"),
        after: keys.text("after"),
        nothing_when: keys.values("nothing_when"),
        from: origin,
        ..plain(at)
    })
}

fn scale(place: &Place<'_>) -> Scale {
    if !place.is_list() {
        let times = place.number();
        if times <= 0.0 {
            place.say("must be more than 0");
        }
        return Scale::Times(times.max(f64::MIN_POSITIVE));
    }
    let numbers: Vec<f64> = place.list().iter().map(Place::number).collect();
    match numbers.as_slice() {
        [low, high] if low < high => Scale::Between(*low, *high),
        _ => {
            place.say("must be one number, or the lowest and the highest");
            Scale::Times(1.0)
        }
    }
}

fn chosen(place: &Place<'_>, keys: &Keys<'_>) -> Option<Chosen> {
    if keys.has("by") && keys.has("which") {
        place.say("is chosen by `by` or by `which`, not by both");
    }
    if let Some(by) = keys.text("by") {
        return Some(Chosen::By(by));
    }
    let which = keys.get("which")?.keys(known::WHICH);
    let (Some(at), table) = (which.get("at").map(path), pairs(which.get("as"))) else {
        place.say("which: needs `at` and `as`");
        return None;
    };
    Some(Chosen::Which(at, table))
}

fn week(place: &Place<'_>, keys: &Keys<'_>, form: Option<Form>) -> WeekForm {
    let days: Vec<(String, u32)> = keys
        .get("days")
        .map(|place| {
            place
                .entries()
                .into_iter()
                .map(|(day, place)| {
                    if !crate::camera::DAYS.contains(&day.as_str()) {
                        place.say("is no day");
                    }
                    (day, place.count())
                })
                .collect()
        })
        .unwrap_or_default();
    if days.len() != 7 {
        place.say("days: all seven days must have their number");
    }
    let mut kinds_at = None;
    let kinds: Vec<(String, i64)> = keys
        .get("kinds")
        .map(|place| {
            place
                .entries()
                .into_iter()
                .filter_map(|(kind, place)| {
                    if kind == "at" {
                        kinds_at = Some(path(&place));
                        return None;
                    }
                    if !crate::camera::PIECE_KINDS.contains(&kind.as_str()) {
                        place.say("is no kind of piece");
                    }
                    Some((kind, place.whole()))
                })
                .collect()
        })
        .unwrap_or_default();
    if kinds.is_empty() {
        place.say("kinds: must say what a piece is for");
    }
    let week = WeekForm {
        line: keys.text("line").unwrap_or_default(),
        days,
        kinds,
        kinds_at,
        day: keys.get("day").map(path).unwrap_or_default(),
        slots: keys.get("slots").map(path).unwrap_or_default(),
        from: keys.get("from").map(path).unwrap_or_default(),
        to: keys.get("to").map(path).unwrap_or_default(),
        count: keys.get("count").map(path),
    };
    if form == Some(Form::WeekLines) {
        if ["{kinds}", "{from}", "{to}"]
            .iter()
            .any(|part| week.line.matches(part).count() != 1)
        {
            place.say("line: must hold {kinds}, {from} and {to}, each once");
        }
    } else if week.day.is_empty()
        || week.slots.is_empty()
        || week.from.is_empty()
        || week.to.is_empty()
    {
        place.say("needs `day`, `slots`, `from` and `to`");
    }
    week
}

fn way(place: &Place<'_>, property: Option<&str>) -> Way {
    let keys = place.keys(known::WAY);
    if let Some(steps) = keys.get("steps") {
        let beside: Vec<&str> = keys
            .names()
            .filter(|name| !matches!(*name, "steps" | "only"))
            .collect();
        if !beside.is_empty() {
            place.say(format_args!(
                "beside `steps` nothing else may stand: {}",
                beside.join(", ")
            ));
        }
        let steps = steps.list();
        if steps.is_empty() {
            place.say("has no steps");
        }
        return Way {
            place: place.at.clone(),
            steps: steps
                .iter()
                .filter_map(|place| step(place, &place.keys(known::WAY), property))
                .collect(),
        };
    }
    Way {
        place: place.at.clone(),
        steps: step(place, &keys, property).into_iter().collect(),
    }
}

fn step(place: &Place<'_>, keys: &Keys<'_>, of: Option<&str>) -> Option<Step> {
    if keys.has("steps") {
        place.say("steps do not stand in steps");
    }
    let by = match (
        keys.text("doc"),
        keys.text("request"),
        keys.text("onvif"),
        keys.text("open"),
    ) {
        (Some(doc), None, None, None) => By::Doc(doc),
        (None, Some(name), None, None) => By::Request {
            name,
            read: keys.text("read"),
        },
        (None, None, Some(op), None) => By::Standard(op),
        (None, Some(name), None, Some(open)) => By::Upload {
            open,
            task: keys.get("task").map(path).unwrap_or_else(|| {
                place.say("needs `task`: where the number stands in the answer");
                String::new()
            }),
            name,
        },
        _ => {
            place.say("needs exactly one of: doc, request, onvif, steps");
            return None;
        }
    };
    let mut fields: IndexMap<String, Field> = IndexMap::new();
    if let Some(place) = keys.get("keys") {
        for (name, place) in place.entries() {
            let Some(field) = field(&place, false) else {
                continue;
            };
            if let Some(of) = of.and_then(property) {
                let half = matches!(field.form, Some(Form::PosixZone | Form::PosixSummer));
                if (name == "all") != half {
                    place.say("`all` and a form for half a text belong together");
                } else if !half && of.field(&name).is_none() {
                    place.say(format_args!("is no field of {}", of.name));
                }
            }
            fields.insert(name, field);
        }
    }
    let mut with = Vec::new();
    let mut with_each = None;
    if let Some(place) = keys.get("with") {
        for (name, place) in place.entries() {
            if place.is_list() {
                if with_each.is_some() {
                    place.say("only one list may stand in `with`");
                }
                with_each = Some((name, place.values()));
            } else {
                with.push((name, place.value()));
            }
        }
    }
    if let By::Doc(doc) = &by {
        let plain = doc.replace("{channel}", "");
        if plain.contains(['{', '}']) {
            place.say("doc: only {channel} may stand in the name of a document");
        }
        if keys.get("keys").is_none() {
            place.say("needs `keys`: which of its fields ours are");
        }
    }
    Some(Step {
        place: place.at.clone(),
        by,
        base: keys.get("base").map(path),
        pick: keys.get("pick").map(pick),
        keys: fields,
        with,
        with_each,
        together: keys
            .get("together")
            .map(|place| {
                if place.is_text() {
                    if place.text() != "all" {
                        place.say("must be `all` or a list of our fields");
                    }
                    Together::All
                } else {
                    Together::These(place.texts())
                }
            })
            .unwrap_or_default(),
        limits: keys.text("limits"),
        then: keys.get("then").map(then).unwrap_or_default(),
        within_s: keys
            .get("check")
            .and_then(|place| place.keys(known::CHECK).count("within_s")),
        clashes: keys.text("clashes"),
        when: keys
            .get("when")
            .map(|place| {
                let keys = place.keys(known::WHEN);
                When {
                    own_onvif_accounts: keys.get("onvif_accounts").and_then(|place| {
                        place.word(&[("same", Some(false)), ("own", Some(true))])
                    }),
                    joins: keys.texts("joins"),
                }
            })
            .unwrap_or_default(),
        from: from(keys),
    })
}

fn then(place: &Place<'_>) -> Then {
    let keys = place.keys(known::THEN);
    let (mut cuts_off, mut cuts_off_streams) = (false, false);
    if let Some(place) = keys.get("cuts_off") {
        if place.is_text() {
            cuts_off_streams = place.word(&[("rtsp", true)]);
        } else {
            cuts_off = place.yes();
        }
    }
    Then {
        cuts_off,
        cuts_off_streams,
        needs_restart: keys.yes("needs_restart"),
        may_restart: keys.yes("may_restart"),
        breaks_streams: keys.yes("breaks_streams"),
        answer_may_be_lost: keys.yes("answer_may_be_lost"),
    }
}

fn pick(place: &Place<'_>) -> Pick {
    let keys = place.keys(known::PICK);
    if keys.has("where") == keys.has("where_any") {
        place.say("needs `where` or `where_any`");
    }
    let any = keys.has("where_any");
    Pick {
        list: keys.get("list").map(path).unwrap_or_else(|| {
            place.say("needs its `list`");
            String::new()
        }),
        inside: keys.get("inside").map(path),
        where_: pairs(keys.get(if any { "where_any" } else { "where" })),
        any,
        nth: keys
            .get("nth")
            .map(|place| {
                if place.is_text() {
                    if place.text() != "{slot}" {
                        place.say("must be a number or \"{slot}\"");
                    }
                    Nth::Slot
                } else {
                    Nth::Number(place.count())
                }
            })
            .unwrap_or_default(),
    }
}

fn operation(place: &Place<'_>) -> Operation {
    let keys = place.keys(known::OPERATION);
    let way_back = keys.text("way_back").unwrap_or_else(|| {
        place.say("says nothing about its way back; `none` is an answer");
        String::new()
    });
    if !way_back.is_empty() && !WAYS_BACK.contains(&way_back.as_str()) && !is_operation(&way_back) {
        place.say(format_args!(
            "way_back: `{way_back}` is neither an operation nor one of: {}",
            WAYS_BACK.join(", ")
        ));
    }
    let ways: Vec<Way> = keys
        .get("ways")
        .map(|place| place.list().iter().map(|place| way(place, None)).collect())
        .unwrap_or_default();
    let by_hand = keys.text("by_hand");
    if ways.is_empty() && by_hand.is_none() {
        place.say("has neither a way nor `by_hand`: what a person does instead");
    }
    let keeps = keys.get("keeps").map(|place| {
        let keeps = place.texts();
        for what in &keeps {
            if what != "address" && what != "accounts" {
                place.say(format_args!("`{what}` is not one of: address, accounts"));
            }
        }
        keeps
    });
    let then_try = keys.texts("then_try");
    for what in &then_try {
        if !["web", "rtsp", "onvif"].contains(&what.as_str()) {
            place.say(format_args!(
                "then_try: `{what}` is not one of: web, rtsp, onvif"
            ));
        }
    }
    Operation {
        ways,
        by_hand,
        keeps,
        way_back,
        evidence: keys.text("evidence"),
        back_within_s: keys.count("back_within_s"),
        takes_min: keys.count("takes_min"),
        assumed: keys.yes("assumed"),
        becomes_new: keys
            .get("becomes")
            .is_some_and(|place| place.word(&[("new", true)])),
        then_try,
        watch: keys.get("watch").and_then(|place| {
            let keys = place.keys(known::WATCH);
            let (Some(request), Some(state)) = (keys.text("request"), keys.get("state")) else {
                place.say("needs `request` and `state`");
                return None;
            };
            Some(Watch {
                request,
                pick: keys.get("pick").map(pick),
                state: path(state),
                percent: keys.get("percent").map(path),
                good: keys.values("good"),
                has_it: keys.values("has_it"),
                ask_again: keys.values("ask_again"),
                bad: keys.values("bad"),
                says: keys
                    .get("says")
                    .map(|place| {
                        place
                            .entries()
                            .into_iter()
                            .map(|(value, place)| (value, place.text()))
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        }),
    }
}

fn stream(place: &Place<'_>, name: &str) -> Option<Stream> {
    let keys = place.keys(known::STREAM);
    let by = match (
        keys.text("rtsp"),
        keys.text("ask"),
        keys.text("onvif"),
        keys.text("request"),
    ) {
        (Some(address), None, None, None) => StreamBy::Address(address),
        (None, Some(request), None, None) => StreamBy::Ask {
            request,
            at: keys.get("at").map(path).unwrap_or_else(|| {
                place.say("needs `at`: where the address stands in the answer");
                String::new()
            }),
        },
        (None, None, Some(op), None) => StreamBy::Standard(op),
        (None, None, None, Some(request)) => StreamBy::Picture(request),
        _ => {
            place.say("needs exactly one of: rtsp, ask, onvif, request");
            return None;
        }
    };
    let clock = keys.get("clock").and_then(|place| place.word(&CLOCKS));
    let format = keys.text("format");
    if name == "playback" {
        if clock.is_none() {
            place.say("must say in which `clock` a moment is written");
        }
        if matches!(by, StreamBy::Address(_)) && format.is_none() {
            place.say("must say in which `format` a moment is written");
        }
    }
    if let Some(format) = &format
        && format != "epoch"
        && !super::time::is_format(format)
    {
        place.say(format_args!("format: `{format}` writes no time"));
    }
    let needs = keys.text("needs");
    if let Some(needs) = &needs
        && property(needs).is_none_or(|property| property.field("enabled").is_none())
    {
        place.say(format_args!(
            "needs: `{needs}` is nothing that can be switched on"
        ));
    }
    Some(Stream {
        place: place.at.clone(),
        by,
        with: pairs(keys.get("with")),
        needs,
        clock: clock.unwrap_or(Clock::Utc),
        format,
        reopen: keys
            .get("speed")
            .is_none_or(|place| place.word(&[("reopen", true), ("scale", false)])),
    })
}

fn look(place: &Place<'_>) -> Option<Look> {
    let keys = place.keys(known::LOOK);
    let Some(request) = keys.text("request") else {
        place.say("needs a `request`");
        return None;
    };
    Some(Look {
        request,
        at: keys.get("at").map(path),
    })
}

fn use_(place: &Place<'_>) -> Option<Use> {
    let keys = place.keys(known::USE);
    let by = match (
        keys.text("request"),
        keys.text("onvif"),
        keys.get("rtsp_back").map(Place::yes),
    ) {
        (Some(name), None, None) => UseBy::Request(name),
        (None, Some(op), None) => UseBy::Standard(op),
        (None, None, Some(true)) => UseBy::RtspBack,
        _ => {
            place.say("needs exactly one of: request, onvif, rtsp_back");
            return None;
        }
    };
    if keys.has("code") && keys.has("codes") {
        place.say("has `code` or `codes`, not both");
    }
    let (mut stop, mut stop_by) = (Vec::new(), None);
    if let Some(place) = keys.get("stop") {
        for (name, value) in pairs(Some(place)) {
            if name == "request" {
                stop_by = value.as_str().map(str::to_string);
            } else {
                stop.push((name, value));
            }
        }
    }
    Some(Use {
        place: place.at.clone(),
        by,
        code: keys.get("code").map(Place::value),
        codes: pairs(keys.get("codes")),
        with: pairs(keys.get("with")),
        args: keys
            .get("args")
            .map(|place| {
                let args = place.list();
                if args.len() > 4 {
                    place.say("has more than four places");
                }
                args.iter()
                    .map(|place| {
                        if place.is_text() {
                            Arg::Named(place.text())
                        } else {
                            Arg::Always(place.number())
                        }
                    })
                    .collect()
            })
            .unwrap_or_default(),
        range: keys.get("range").and_then(|place| {
            let numbers: Vec<f64> = place.list().iter().map(Place::number).collect();
            match numbers.as_slice() {
                [low, high] if low < high => Some((*low, *high)),
                _ => {
                    place.say("must be the lowest and the highest");
                    None
                }
            }
        }),
        grid: keys.number("grid"),
        stops_itself: keys.yes("stops_itself"),
        always_send_both: keys.yes("always_send_both"),
        start: pairs(keys.get("start")),
        stop,
        stop_by,
        state: keys.get("state").and_then(look),
        can: keys.get("can").and_then(look),
        ask_each_time: keys.yes("ask_each_time"),
        rows: rows(keys.get("rows")),
        map: free_map(keys.get("map"), &["number", "name"]),
        codec: keys.get("codec").and_then(|place| {
            place
                .word(&[("pcma", Some("pcma")), ("pcmu", Some("pcmu"))])
                .map(str::to_string)
        }),
        rate: keys.count("rate"),
        from: from(&keys),
    })
}

fn events(place: &Place<'_>) -> Option<EventsBy> {
    let keys = place.keys(known::EVENT);
    match (keys.text("request"), keys.text("onvif")) {
        (None, Some(op)) => {
            if op != "PullPoint" {
                place.say(format_args!(
                    "onvif: events come by `PullPoint`, not by `{op}`"
                ));
            }
            for key in keys
                .names()
                .filter(|key| !["onvif", "names", "only"].contains(key))
            {
                keys.say(format_args!("{key}: means nothing beside `onvif`"));
            }
            return Some(EventsBy::PullPoint {
                names: event_names(keys.get("names")),
            });
        }
        (Some(_), None) => {}
        _ => {
            place.say("needs exactly one of: request, onvif");
            return None;
        }
    }
    let Some(parts) = keys.get("read").and_then(|place| {
        place.word(&[
            ("multipart_lines", Some(Parts::Lines)),
            ("multipart_xml", Some(Parts::Xml)),
        ])
    }) else {
        place.say("must say how it is `read`");
        return None;
    };
    let map = keys.get("map").map(|place| place.keys(known::EVENT_MAP));
    let at = |key: &str| map.as_ref().and_then(|keys| keys.get(key)).map(path);
    if parts == Parts::Xml && at("what").is_none() {
        place.say("map: must say `what` happened");
    }
    let state = map
        .as_ref()
        .and_then(|keys| keys.get("state"))
        .and_then(|place| {
            let keys = place.keys(known::EVENT_STATE);
            let table = only(keys.get("as"), &["start", "stop"])
                .map(|place| place.entries())
                .unwrap_or_default();
            let of = |word: &str| {
                table
                    .iter()
                    .find(|(ours, _)| ours == word)
                    .map(|(_, place)| place.values())
                    .unwrap_or_default()
            };
            Some((keys.get("at").map(path)?, of("start"), of("stop")))
        });
    Some(EventsBy::Request {
        name: keys.text("request").unwrap_or_default(),
        parts,
        beat_s: keys.count("beat_s"),
        beat: keys
            .get("beat")
            .map(|place| {
                place
                    .entries()
                    .into_iter()
                    .map(|(kind, place)| (kind, place.text()))
                    .collect()
            })
            .unwrap_or_default(),
        what: at("what"),
        state,
        channel: at("channel"),
        at: at("at"),
        names: event_names(keys.get("names")),
    })
}

/// A maker's words for what happens, and ours.
fn event_names(place: Option<&Place<'_>>) -> Vec<(String, String)> {
    let entries = place.map(Place::entries).unwrap_or_default();
    entries
        .into_iter()
        .map(|(theirs, place)| {
            let ours = place.text();
            if !crate::camera::EVENTS.contains(&ours.as_str()) {
                place.say(format_args!("`{ours}` is no event of ours"));
            }
            (theirs, ours)
        })
        .collect()
}

fn recordings(place: &Place<'_>) -> Option<Recordings> {
    let keys = place.keys(known::RECORDING);
    let clock = keys.get("clock").and_then(|place| place.word(&CLOCKS));
    if let Some(search) = keys.get("search") {
        return Some(Recordings::Search(
            search
                .list()
                .iter()
                .filter_map(|place| {
                    let keys = place.keys(known::SEARCH);
                    let by = keys.get("by").and_then(|place| {
                        place.word(&[
                            ("words", Some("words")),
                            ("plate", Some("plate")),
                            ("colour", Some("colour")),
                            ("text", Some("text")),
                        ])
                    });
                    let (Some(by), Some(request)) = (by, keys.text("request")) else {
                        place.say("needs `by` and `request`");
                        return None;
                    };
                    Some(Search {
                        by: by.to_string(),
                        request,
                        with: pairs(keys.get("with")),
                        rows: rows(keys.get("rows")),
                        map: free_map(keys.get("map"), &["channel", "at", "what"]),
                        clock: keys
                            .get("clock")
                            .and_then(|place| place.word(&CLOCKS))
                            .unwrap_or(Clock::Utc),
                    })
                })
                .collect(),
        ));
    }
    let Some(clock) = clock else {
        place.say("must say in which `clock` its moments are");
        return None;
    };
    let asks = asks(place, &keys, true)?;
    if let Asks::Standard(op) = asks {
        return Some(Recordings::Standard { op, clock });
    }
    let until = match keys.get("read_until") {
        None => {
            place.say("must say how long it is `read_until`");
            return None;
        }
        Some(place) if place.is_map() => {
            let keys = place.keys(known::UNTIL);
            match (keys.get("at"), keys.get("not")) {
                (Some(at), Some(not)) => Until::Not(path(at), not.value()),
                _ => {
                    place.say("needs `at` and `not`");
                    return None;
                }
            }
        }
        Some(place) => place
            .word(&[
                ("found_none", Some(Until_::FoundNone)),
                ("first_row_again", Some(Until_::FirstRowAgain)),
            ])?
            .into(),
    };
    Some(Recordings::Ours(Box::new(Found {
        place: place.at.clone(),
        asks,
        rows: rows(keys.get("rows")),
        map: map(keys.get("map"), &crate::camera::RECORDINGS),
        clock,
        sorted: keys.yes("sorted"),
        until,
        days: keys
            .get("days")
            .map(|place| place.list().iter().filter_map(days).collect())
            .unwrap_or_default(),
        fetch: keys.text("fetch"),
        fetch_span: keys.text("fetch_span"),
        container: keys.get("container").and_then(|place| {
            place
                .word(&[("dav", Some("dav")), ("mp4", Some("mp4"))])
                .map(str::to_string)
        }),
    })))
}

#[derive(Clone, Copy)]
enum Until_ {
    FoundNone,
    FirstRowAgain,
}

impl From<Until_> for Until {
    fn from(until: Until_) -> Until {
        match until {
            Until_::FoundNone => Until::FoundNone,
            Until_::FirstRowAgain => Until::FirstRowAgain,
        }
    }
}

fn days(place: &Place<'_>) -> Option<Days> {
    let keys = place.keys(known::DAYS);
    let table = pairs(only(keys.get("as"), &["none", "event", "some"]));
    let of = |word: &str| {
        table
            .iter()
            .find(|(ours, _)| ours == word)
            .map(|(_, theirs)| theirs.clone())
    };
    match (
        keys.text("request"),
        keys.get("at").map(path),
        of("none"),
        of("event"),
        of("some"),
    ) {
        (Some(request), Some(at), Some(none), Some(event), Some(some)) => Some(Days {
            request,
            at,
            none,
            event,
            some,
        }),
        _ => {
            place.say("needs `request`, `at`, and `as` with none, event and some");
            None
        }
    }
}

fn channels(place: &Place<'_>) -> Channels {
    let keys = place.keys(known::CHANNELS);
    let table = |key: &str, known: &[&str]| -> Vec<(String, Vec<Value>)> {
        keys.get(key)
            .map(|place| {
                place
                    .keys(known)
                    .into_places()
                    .into_iter()
                    .map(|(name, place)| (name, place.values()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let own = keys
        .get("own_network")
        .map(|place| place.keys(known::OWN_NETWORK));
    Channels {
        steps: keys
            .get("steps")
            .map(|place| {
                place
                    .list()
                    .iter()
                    .filter_map(|place| read(place, &crate::camera::CHANNELS))
                    .collect()
            })
            .unwrap_or_default(),
        states: table("states", &crate::camera::CHANNEL_STATES),
        reasons: table("reasons", &crate::camera::CHANNEL_REASONS),
        power: table("power", &crate::camera::CHANNEL_POWER),
        says_state: keys.get("says_state").is_none_or(Place::yes),
        own_network: own.as_ref().and_then(|keys| {
            let place = keys.get("addresses")?;
            let text = place.text();
            let fits = text.split_once('/').is_some_and(|(address, prefix)| {
                address.parse::<std::net::Ipv4Addr>().is_ok()
                    && prefix.parse::<u8>().is_ok_and(|prefix| prefix <= 32)
            });
            if !fits {
                place.say("is no network");
            }
            Some(text)
        }),
        says_port: own.as_ref().is_some_and(|keys| keys.yes("says_port")),
    }
}
