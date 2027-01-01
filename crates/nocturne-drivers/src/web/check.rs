//! What a device type's file must hold before it loads. Every rule here is one
//! that a person would else learn from a camera that no longer answers.
//!
//! All mistakes are told at once, each with its place in the file.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::field::fits;
use super::fill::{self, Piece, Rendered, Sent, pieces};
use super::read::Problems;
use super::spec::{
    Answers, Arg, Asks, At, Body, By, Chosen, Done, EventsBy, Field, Form, Language, Make, Pattern,
    ROW, Read, Recordings, Request, StreamBy, UseBy, Verb, Way,
};
use super::standard;
use super::tree::said;
use crate::camera::{self, Class, Is, Kind};
use crate::profile::{Maturity, Origin};

/// The recordings of real devices that prove lines of our own files, by name.
/// Each is a folder under `tests/web/proven`, and a test reads it. Nobody has
/// recorded one yet.
pub const RECORDED: [&str; 0] = [];

const PACKS: &str = include_str!("packs.txt");

/// The makers, or the finders with their fields, that the identification packs
/// know.
pub(super) fn packs(part: &str) -> impl Iterator<Item = &'static str> {
    PACKS
        .lines()
        .skip_while(move |line| *line != part)
        .skip(1)
        .take_while(|line| line.starts_with("  "))
}

fn is_maker(id: &str) -> bool {
    packs("makers").any(|line| line.split_whitespace().any(|known| known == id))
}

/// What a request is named for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// Looks: a reading, a question before another request.
    Look,
    Use,
    /// A setting.
    Set,
    /// An operation: anything from a change upwards.
    Operate,
}

impl Role {
    fn allows(self, class: Class) -> bool {
        match self {
            Role::Look => class == Class::Read,
            Role::Use => class == Class::Use,
            Role::Set => class == Class::Change,
            Role::Operate => class >= Class::Change,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Role::Look => "only asks",
            Role::Use => "is a use",
            Role::Set => "is a setting",
            Role::Operate => "is an operation",
        }
    }
}

/// One place that names a request.
struct Named {
    place: String,
    request: String,
    role: Role,
    /// What this place puts in, beside the channel: the name of the argument,
    /// with its value where the file knows it.
    told: BTreeMap<String, Option<Value>>,
    secrets: &'static [&'static str],
}

pub(super) struct Check<'m> {
    make: &'m Make,
    origin: Origin,
    problems: &'m Problems,
    is_abstract: bool,
}

pub fn check(make: &Make, origin: Origin, problems: &Problems) {
    let check = Check {
        make,
        origin,
        problems,
        is_abstract: make.id.starts_with('_'),
    };
    check.about();
    check.values();
    check.policy();
    check.requests();
    let named = check.named();
    check.names(&named);
    check.standard_ways();
    check.tables();
    check.settings();
    check.secrets();
}

fn told<const N: usize>(words: [&str; N]) -> BTreeMap<String, Option<Value>> {
    words
        .into_iter()
        .map(|word| (word.to_string(), None))
        .collect()
}

fn with(
    mut told: BTreeMap<String, Option<Value>>,
    more: &[(String, Value)],
) -> BTreeMap<String, Option<Value>> {
    for (name, value) in more {
        told.insert(name.clone(), Some(value.clone()));
    }
    told
}

impl Check<'_> {
    fn say(&self, place: &str, what: impl std::fmt::Display) {
        self.problems.say(place, what);
    }

    // -------------------------------------------------- the file as a whole

    fn about(&self) {
        let make = self.make;
        if make.id.is_empty() {
            self.say("id", "is missing");
        }
        if make.name.is_empty() {
            self.say("name", "is missing");
        }
        match &make.identity {
            None if !self.is_abstract => {
                self.say("detect.identity", "must say by what it is known");
            }
            Some(identity) => {
                if let Some(builder) = &identity.builder
                    && !is_maker(builder)
                {
                    self.say(
                        "detect.identity.builder",
                        format_args!("the packs know no maker `{builder}`"),
                    );
                }
                let recorder = make.kind == Kind::Recorder;
                if identity
                    .kind
                    .iter()
                    .any(|k| (*k == Kind::Recorder) != recorder)
                {
                    self.say(
                        "detect.identity.kind",
                        format_args!("does not go with `kind: {}`", make.kind.as_str()),
                    );
                }
            }
            None => {}
        }
        // A person opens it with a click, believing it to be the device.
        if let Some(page) = &make.page
            && (!page.path.starts_with('/') || page.path.starts_with("//") || !is_plain(&page.path))
        {
            self.say(
                "page.path",
                "must be a path on the device itself, from one `/` on",
            );
        }
        if let Some(watch) = make
            .new
            .first_password
            .as_ref()
            .and_then(|p| p.watch.as_ref())
        {
            let finder = packs("finders")
                .map(|line| line.split_whitespace().collect::<Vec<_>>())
                .find(|words| words.first() == Some(&watch.finder.as_str()));
            match finder {
                None => self.say(
                    "new.first_password.watch.finder",
                    format_args!("the packs have no finder `{}`", watch.finder),
                ),
                Some(words) if !words[1..].contains(&watch.field.as_str()) => self.say(
                    "new.first_password.watch.field",
                    format_args!("`{}` does not say `{}`", watch.finder, watch.field),
                ),
                Some(_) => {}
            }
        }
        for (n, step) in make.forgot.iter().enumerate() {
            let bad = pieces(step).is_none_or(|pieces| {
                pieces.iter().any(|piece| {
                    matches!(piece, Piece::Hole { name, part } if *name != "clock" || part.is_some())
                })
            });
            if bad {
                self.say(&format!("forgot[{n}]"), "only {clock} may stand in it");
            }
        }
        if !make.proven.is_empty() && self.origin == Origin::User {
            self.say(
                "proven",
                "a file of one's own proves nothing by itself: hand in the recording",
            );
        }
        for name in &make.proven {
            if self.origin != Origin::User && !RECORDED.contains(&name.as_str()) {
                self.say("proven", format_args!("there is no recording `{name}`"));
            }
        }
        if make.maturity == Maturity::Verified && make.proven.is_empty() {
            self.say(
                "maturity",
                "`verified` needs the recording that proves it, in `proven`",
            );
        }
        if !self.is_abstract && make.api.schemes.is_empty() && !make.api.requests.is_empty() {
            self.say("api.schemes", "is missing: http or https");
        }
        let lock = &make.api.login.lock;
        if !self.is_abstract && lock.is_none() {
            self.say("api.login.lock", "is missing: after how many tries it locks, or a careful guess with `assumed: true`");
        }
    }

    // --------------------------------------------------------------- values

    fn values(&self) {
        for (name, value) in &self.make.values {
            let place = format!("values.{name}");
            self.anchored(&format!("{place}.is"), &value.is);
            if !value.is.is_match(&value.like) {
                self.say(
                    &place,
                    format_args!("its own example `{}` does not fit the pattern", value.like),
                );
            }
            if value.number && !is_of_digits(value.is.as_str()) {
                self.say(
                    &place,
                    "`number: true` over a pattern that lets more through than digits, a sign and a point",
                );
            }
            if value.number && value.like.parse::<f64>().is_err() {
                self.say(&place, format_args!("`{}` is no number", value.like));
            }
        }
    }

    fn anchored(&self, place: &str, pattern: &Pattern) {
        if !pattern.is_anchored() {
            self.say(
                place,
                "must hold the whole text, from `^` to `$`, without a choice outside brackets",
            );
        }
    }

    fn policy(&self) {
        for (n, pattern) in self.make.policy.read_only.iter().enumerate() {
            self.anchored(&format!("policy.read_only[{n}]"), pattern);
        }
        for (n, line) in self.make.policy.uses.iter().enumerate() {
            self.anchored(&format!("policy.use[{n}]"), &line.line);
        }
    }

    // ------------------------------------------------------------- requests

    fn requests(&self) {
        let api = &self.make.api;
        for (name, request) in &api.requests {
            let place = format!("api.requests.{name}");
            if request.line.starts_with("//") {
                self.say(&place, "begins with two slashes: that is another computer");
            }
            if !is_plain(&request.line) {
                self.say(&place, "holds a sign that no line of a request may hold");
            }
            if fill::name_twice(&request.line) {
                self.say(&place, "has one name twice: the device chooses for us");
            }
            let mut asks_for_passwords = fill::is_never_asked(&request.line);
            match &request.body {
                Body::Json(body) => super::spec::walk_texts(body, &mut |text| {
                    asks_for_passwords |= fill::is_never_asked(text);
                }),
                Body::Xml(body) => asks_for_passwords |= fill::is_never_asked(body),
                _ => {}
            }
            if asks_for_passwords {
                self.say(
                    &place,
                    "answers the password of every camera in clear; no file may ask for it",
                );
            }
            self.holes(&place, request);
            if matches!(request.verb, Verb::Get | Verb::Delete)
                && matches!(request.body, Body::Part(_) | Body::File)
            {
                self.say(&place, "sends a file with a verb that carries none");
            }
            if matches!(request.body, Body::Part(_) | Body::File)
                && request.class != Class::Dangerous
            {
                self.say(
                    &place,
                    "sends a file to the device and is not called dangerous",
                );
            }
            if request.answer != Answers::Words && request.class != Class::Use {
                self.say(
                    &place,
                    "fetches a picture or a file and is not called a use",
                );
            }
            if request.done.as_ref().is_some_and(Vec::is_empty) {
                self.say(
                    &place,
                    "done: is empty, and then every answer would be a good one",
                );
            }
            for (path, _) in request.done.iter().flatten() {
                if path.contains("[*]") {
                    self.say(&place, "done: must name one place");
                }
            }
        }
        for name in &api.read_only_docs {
            if self
                .make
                .values
                .get("doc")
                .is_some_and(|doc| !doc.is.is_match(name))
            {
                self.say(
                    "api.read_only_docs",
                    format_args!("`{name}` does not fit `values.doc`"),
                );
            }
        }
    }

    fn holes(&self, place: &str, request: &Request) {
        let mut texts = vec![request.line.clone()];
        match &request.body {
            Body::Json(value) => {
                super::spec::walk_texts(value, &mut |text| texts.push(text.to_string()));
            }
            Body::Xml(text) => texts.push(text.clone()),
            Body::None | Body::Part(_) | Body::File => {}
        }
        for (n, text) in texts.iter().enumerate() {
            let Some(pieces) = pieces(text) else {
                self.say(place, "has a brace that is no placeholder");
                continue;
            };
            let alone = pieces.len() == 1;
            for piece in pieces {
                let Piece::Hole { name, part } = piece else {
                    continue;
                };
                match name {
                    "channel" | "index" | "set" | "slot" => {
                        if part.is_some() {
                            self.say(place, format_args!("{{{name}}} has no parts"));
                        }
                    }
                    "secret" => {
                        if !part
                            .is_some_and(|part| ["new", "old", "manager", "camera"].contains(&part))
                        {
                            self.say(place, "{secret:…} is one of: new, old, manager, camera");
                        }
                        if n == 0 && self.make.api.dialect.encrypt.is_some() {
                            self.say(place, "a secret in the line cannot be encrypted");
                        }
                    }
                    "pairs" => {
                        if n != 0 || request.class != Class::Change {
                            self.say(place, "{pairs} stands in the line of a change only");
                        }
                    }
                    "thing" => {
                        if n == 0 || !alone || request.class != Class::Change {
                            self.say(place, "{thing} is the whole body of a change");
                        }
                    }
                    "typed" | "from" | "to" | "clock" => {
                        self.say(
                            place,
                            format_args!("{{{name}}} does not stand in a request"),
                        );
                    }
                    other if !self.make.values.contains_key(other) => {
                        self.say(
                            place,
                            format_args!("{{{other}}} has no pattern in `values`"),
                        );
                    }
                    _ => {}
                }
            }
        }
    }

    // ------------------------------------------- who names which request

    fn named(&self) -> Vec<Named> {
        let make = self.make;
        let mut all = Vec::new();
        let mut name = |place: String, request: &str, role, told, secrets| {
            all.push(Named {
                place,
                request: request.to_string(),
                role,
                told,
                secrets,
            });
        };

        if let Some(encrypt) = &make.api.dialect.encrypt {
            name(
                "api.dialect.encrypt.key".into(),
                &encrypt.key,
                Role::Look,
                told([]),
                &[],
            );
        }
        if let Some(tells) = &make.api.login.tells {
            name(
                "api.login.tells_tries_left".into(),
                &tells.request,
                Role::Look,
                told([]),
                &[],
            );
        }

        let mut reads: Vec<(String, &Read)> = Vec::new();
        for (topic, list) in &make.reads {
            for (n, read) in list.iter().enumerate() {
                reads.push((format!("reads.{topic}[{n}]"), read));
            }
        }
        for (n, read) in make.channels.iter().flat_map(|c| &c.steps).enumerate() {
            reads.push((format!("channels.steps[{n}]"), read));
        }
        for (place, read) in reads {
            let mut known = with(told(["offset"]), &read.with);
            if place.starts_with("reads.log") {
                known.extend(told(["from", "to"]));
            }
            self.asks(&read.asks, &place, known, &mut name);
        }

        let store = make.api.store.as_ref();
        for (property, ways) in &make.settings {
            for step in ways.iter().flat_map(|way| &way.steps) {
                match &step.by {
                    By::Doc(doc) => {
                        let Some(store) = store else {
                            self.say(
                                &step.place,
                                "needs `api.store`: how documents are read and written",
                            );
                            continue;
                        };
                        let known = told(["doc"]);
                        let doc = [(
                            "doc".to_string(),
                            Value::from(doc.replace("{channel}", "1")),
                        )];
                        let mut writes = with(known, &doc);
                        name(
                            step.place.clone(),
                            &store.read,
                            Role::Look,
                            writes.clone(),
                            &[],
                        );
                        writes.extend(told(["pairs", "thing"]));
                        name(step.place.clone(), &store.write, Role::Set, writes, &[]);
                    }
                    By::Request {
                        name: request,
                        read,
                    } => {
                        let mut known = with(told([]), &step.with);
                        for field in step.keys.values() {
                            for path in field.at.paths() {
                                known.insert(path.to_string(), None);
                            }
                        }
                        name(step.place.clone(), request, Role::Set, known, &[]);
                        match read {
                            Some(read) => {
                                name(
                                    step.place.clone(),
                                    read,
                                    Role::Look,
                                    with(told([]), &step.with),
                                    &[],
                                );
                            }
                            None => self.say(
                                &step.place,
                                format_args!(
                                    "nothing reads {property} back: name the request, `read`"
                                ),
                            ),
                        }
                    }
                    By::Standard(_) => {}
                    By::Upload { .. } => {
                        self.say(
                            &step.place,
                            "a file is sent by an operation, not by a setting",
                        );
                    }
                }
            }
        }

        for (operation, is) in &make.operations {
            let (known, secrets) = args_of(operation);
            for step in is.ways.iter().flat_map(|way| &way.steps) {
                let mut known = with(known.clone(), &step.with);
                if let Some((each, _)) = &step.with_each {
                    known.insert(each.clone(), None);
                }
                match &step.by {
                    By::Request {
                        name: request,
                        read,
                    } => {
                        name(step.place.clone(), request, Role::Operate, known, secrets);
                        if let Some(read) = read {
                            name(step.place.clone(), read, Role::Look, told([]), &[]);
                        }
                    }
                    By::Upload {
                        open,
                        name: request,
                        ..
                    } => {
                        name(
                            step.place.clone(),
                            open,
                            Role::Operate,
                            known.clone(),
                            secrets,
                        );
                        known.extend(told(["task"]));
                        name(step.place.clone(), request, Role::Operate, known, secrets);
                    }
                    By::Doc(_) => {
                        self.say(&step.place, "an operation names a request, not a document")
                    }
                    By::Standard(_) => {}
                }
            }
            if let Some(watch) = &is.watch {
                name(
                    format!("operations.{operation}.watch"),
                    &watch.request,
                    Role::Look,
                    told(["task"]),
                    &[],
                );
            }
        }

        for (kind, ways) in &make.streams {
            for stream in ways {
                match &stream.by {
                    StreamBy::Ask { request, .. } => {
                        name(
                            stream.place.clone(),
                            request,
                            Role::Look,
                            with(told([]), &stream.with),
                            &[],
                        );
                    }
                    StreamBy::Picture(request) => {
                        name(
                            stream.place.clone(),
                            request,
                            Role::Use,
                            with(told([]), &stream.with),
                            &[],
                        );
                        if kind != "still" {
                            self.say(&stream.place, "a single picture is the stream `still`");
                        }
                    }
                    StreamBy::Address(address) => self.address(&stream.place, kind, address),
                    StreamBy::Standard(_) => {}
                }
            }
        }

        for way in make.uses.get("move").into_iter().flatten() {
            let stops = way.stops_itself || !way.stop.is_empty() || way.stop_by.is_some();
            let is_told = make.uses.get("stop").into_iter().flatten().any(|stop| {
                // Two ways to speak to a camera: what one began the other need
                // not end.
                matches!(stop.by, UseBy::Standard(_)) == matches!(way.by, UseBy::Standard(_))
            });
            if !stops && !is_told && !self.is_abstract {
                self.say(
                    &way.place,
                    "goes on until it is told to stop, and no `stop` tells it the same way",
                );
            }
        }
        for (word, ways) in &make.uses {
            let args = args_of_use(word);
            for way in ways {
                let looks = word == "presets";
                if let UseBy::Request(request) = &way.by {
                    let role = if looks { Role::Look } else { Role::Use };
                    let mut base = with(told([]), &way.with);
                    for arg in args {
                        base.insert((*arg).to_string(), None);
                    }
                    for (n, arg) in way.args.iter().enumerate() {
                        if let Arg::Named(arg) = arg
                            && !args.contains(&arg.as_str())
                        {
                            self.say(
                                &way.place,
                                format_args!(
                                    "args: nobody tells `{arg}` for {word}; known: {}",
                                    args.join(", ")
                                ),
                            );
                        }
                        base.insert((n + 1).to_string(), None);
                    }
                    if !way.args.is_empty() {
                        for n in way.args.len()..4 {
                            base.insert((n + 1).to_string(), None);
                        }
                    }
                    let codes: Vec<&Value> = way
                        .code
                        .iter()
                        .chain(way.codes.iter().map(|(_, code)| code))
                        .collect();
                    let switched = [&way.start, &way.stop].map(|more| with(base.clone(), more));
                    for known in switched {
                        if codes.is_empty() {
                            name(way.place.clone(), request, role, known, &[]);
                            continue;
                        }
                        for code in &codes {
                            let mut known = known.clone();
                            known.insert("code".into(), Some((*code).clone()));
                            name(way.place.clone(), request, role, known, &[]);
                        }
                    }
                    if let Some(stop) = &way.stop_by {
                        for code in if codes.is_empty() {
                            vec![None]
                        } else {
                            codes.into_iter().map(Some).collect()
                        } {
                            let mut known = base.clone();
                            if let Some(code) = code {
                                known.insert("code".into(), Some(code.clone()));
                            }
                            name(way.place.clone(), stop, Role::Use, known, &[]);
                        }
                    }
                }
                for look in way.state.iter().chain(&way.can) {
                    name(way.place.clone(), &look.request, Role::Look, told([]), &[]);
                }
            }
        }

        for (n, way) in make.events.iter().enumerate() {
            if let EventsBy::Request { name: request, .. } = way {
                name(format!("events[{n}]"), request, Role::Look, told([]), &[]);
            }
        }

        for (n, way) in make.recordings.iter().enumerate() {
            let place = format!("recordings[{n}]");
            match way {
                Recordings::Standard { .. } => {}
                Recordings::Search(list) => {
                    for search in list {
                        let mut known = with(told(["from", "to", "offset"]), &search.with);
                        known.insert(search.by.clone(), None);
                        name(place.clone(), &search.request, Role::Look, known, &[]);
                    }
                }
                Recordings::Ours(found) => {
                    let span = told(["from", "to", "offset"]);
                    self.asks(&found.asks, &place, span.clone(), &mut name);
                    for days in &found.days {
                        name(
                            place.clone(),
                            &days.request,
                            Role::Look,
                            told(["year", "month"]),
                            &[],
                        );
                    }
                    if let Some(fetch) = &found.fetch {
                        name(place.clone(), fetch, Role::Use, told(["path"]), &[]);
                    }
                    if let Some(fetch) = &found.fetch_span {
                        let mut known = span;
                        known.insert("stream".into(), Some(Value::from(0)));
                        name(place.clone(), fetch, Role::Use, known, &[]);
                    }
                }
            }
        }
        all
    }

    fn asks(
        &self,
        asks: &Asks,
        place: &str,
        known: BTreeMap<String, Option<Value>>,
        name: &mut impl FnMut(
            String,
            &str,
            Role,
            BTreeMap<String, Option<Value>>,
            &'static [&'static str],
        ),
    ) {
        match asks {
            Asks::Request(request) => name(place.into(), request, Role::Look, known, &[]),
            Asks::Standard(_) => {}
            Asks::Series {
                open,
                start,
                next,
                close,
                ..
            } => {
                for request in [open, start, close].into_iter().flatten().chain([next]) {
                    let mut known = known.clone();
                    if Some(request) != open.as_ref() {
                        known.extend(told(["token"]));
                    }
                    name(place.into(), request, Role::Look, known, &[]);
                }
            }
        }
    }

    fn names(&self, named: &[Named]) {
        let api = &self.make.api;
        for one in named {
            let Some(request) = api.requests.get(&one.request) else {
                self.say(
                    &one.place,
                    format_args!(
                        "names the request `{}`, which is written nowhere",
                        one.request
                    ),
                );
                continue;
            };
            if !one.role.allows(request.class) {
                self.say(
                    &one.place,
                    format_args!(
                        "{}, and `{}` is called {}",
                        one.role.words(),
                        one.request,
                        request.class.as_str()
                    ),
                );
                continue;
            }
            let mut missing = false;
            for hole in request.placeholders() {
                let (name, part) = match hole.split_once(':') {
                    Some((name, part)) => (name, Some(part)),
                    None => (hole.as_str(), None),
                };
                let known = match name {
                    "channel" | "index" | "set" | "slot" | "uuid" => true,
                    "secret" => part.is_some_and(|part| one.secrets.contains(&part)),
                    _ => one.told.contains_key(part.unwrap_or(name)),
                };
                if !known {
                    missing = true;
                    self.say(
                        &one.place,
                        format_args!(
                            "nobody says what stands for {{{hole}}} of `{}`",
                            one.request
                        ),
                    );
                }
            }
            if missing {
                continue;
            }
            let values: BTreeMap<String, Value> = one
                .told
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), value.clone()?)))
                .collect();
            self.goes_out(&one.place, request, &values);
        }
        for (name, request) in &api.requests {
            let place = format!("api.requests.{name}");
            if !named.iter().any(|one| one.request == *name) {
                if !self.is_abstract {
                    self.say(&place, "is written here and named nowhere");
                }
                // What an abstract file does not name itself is looked at too.
                self.goes_out(&place, request, &BTreeMap::new());
            }
        }
    }

    /// Writes the request with its examples and holds it against the policy.
    fn goes_out(&self, place: &str, request: &Request, values: &BTreeMap<String, Value>) {
        let rendered = match self.make.example(request, values) {
            Ok(rendered) => rendered,
            Err(why) => {
                self.say(place, why);
                return;
            }
        };
        if request.class < Class::Change {
            let called = match request.class {
                Class::Read => "a read",
                _ => "a use",
            };
            let gives = if fill::is_order_verb(request.class, rendered.verb) {
                "its verb changes something"
            } else if fill::writes(&rendered) {
                "its line gives an order"
            } else {
                ""
            };
            if !gives.is_empty() {
                self.say(
                    place,
                    format_args!("`{}` is called {called}, and {gives}", request.name),
                );
                return;
            }
        }
        if request.class >= Class::Change {
            self.writes_known_by_name(place, &rendered);
        }
        if self.make.may_go(request.class, &rendered) {
            return;
        }
        let what = match request.class {
            Class::Read | Class::Use => format!(
                "`{}` is called {}, and `policy` does not know it as one",
                request.name,
                request.class.as_str()
            ),
            _ => format!(
                "`{}` is called {}, and `policy` would let it through as something that changes nothing",
                request.name,
                request.class.as_str()
            ),
        };
        self.say(place, what);
    }

    fn address(&self, place: &str, kind: &str, address: &str) {
        let Some(pieces) = pieces(address) else {
            self.say(place, "has a brace that is no placeholder");
            return;
        };
        for piece in &pieces {
            let Piece::Hole { name, part } = piece else {
                continue;
            };
            let good = match (*name, *part) {
                ("channel" | "index", None) => true,
                ("from" | "to", None) => kind == "playback",
                ("typed", Some("main" | "light")) => pieces.len() == 1 && kind != "playback",
                _ => false,
            };
            if !good {
                self.say(
                    place,
                    format_args!("{{{name}}} does not stand in this address"),
                );
            }
        }
        let typed = matches!(pieces.as_slice(), [Piece::Hole { name: "typed", .. }]);
        if !typed && (!address.starts_with('/') || address.starts_with("//")) {
            self.say(
                place,
                "must be the part of the address that begins with one `/`",
            );
        }
        if !is_plain(address) {
            self.say(place, "holds a sign that no address may hold");
        }
        if holds_login(address) {
            self.say(place, "a login never stands in an address");
        }
    }

    // --------------------------------------------------------- the standard

    fn standard_ways(&self) {
        let make = self.make;
        let look = |place: &str, name: &str, role: Role| {
            let Some(operation) = standard::operation(name) else {
                self.say(place, format_args!("onvif: a file cannot name `{name}`"));
                return None;
            };
            if !role.allows(operation.class) {
                self.say(
                    place,
                    format_args!(
                        "{}, and `{name}` is {}",
                        role.words(),
                        operation.class.as_str()
                    ),
                );
            }
            Some(operation)
        };
        for (topic, list) in &make.reads {
            for (n, read) in list.iter().enumerate() {
                if let Asks::Standard(name) = &read.asks {
                    look(&format!("reads.{topic}[{n}]"), name, Role::Look);
                }
            }
        }
        for (n, read) in make.channels.iter().flat_map(|c| &c.steps).enumerate() {
            if let Asks::Standard(name) = &read.asks {
                look(&format!("channels.steps[{n}]"), name, Role::Look);
            }
        }
        for (property, ways) in &make.settings {
            for step in ways.iter().flat_map(|way| &way.steps) {
                let By::Standard(name) = &step.by else {
                    continue;
                };
                if let Some(operation) = look(&step.place, name, Role::Set)
                    && !operation.sets.contains(&property.as_str())
                {
                    self.say(
                        &step.place,
                        format_args!("`{name}` does not set {property}"),
                    );
                }
            }
        }
        for is in make.operations.values() {
            for step in is.ways.iter().flat_map(|way| &way.steps) {
                let By::Standard(name) = &step.by else {
                    continue;
                };
                look(&step.place, name, Role::Operate);
                if standard::ACCOUNTS.contains(&name.as_str())
                    && step.when.own_onvif_accounts.is_none()
                {
                    self.say(
                        &step.place,
                        format_args!(
                            "`{name}` needs `when: {{onvif_accounts: same}}` or `own`: with a second list of accounts it would change the wrong password and report success"
                        ),
                    );
                }
            }
        }
        for ways in make.streams.values() {
            for stream in ways {
                if let StreamBy::Standard(name) = &stream.by {
                    look(&stream.place, name, Role::Look);
                }
            }
        }
        for (word, ways) in &make.uses {
            for way in ways {
                if let UseBy::Standard(name) = &way.by {
                    look(
                        &way.place,
                        name,
                        if word == "presets" {
                            Role::Look
                        } else {
                            Role::Use
                        },
                    );
                }
            }
        }
        for (n, way) in make.recordings.iter().enumerate() {
            if let Recordings::Standard { op, .. } = way {
                look(&format!("recordings[{n}]"), op, Role::Look);
            }
        }
    }

    // --------------------------------------------------------------- tables

    fn tables(&self) {
        let make = self.make;
        for (name, list) in &make.reads {
            let topic = camera::topic(name);
            for field in list.iter().flat_map(|read| &read.map) {
                if let Some(is) = topic.and_then(|topic| topic.field(field.0)) {
                    self.field(field.1, is, false);
                }
            }
        }
        for (name, field) in make
            .channels
            .iter()
            .flat_map(|c| &c.steps)
            .flat_map(|r| &r.map)
        {
            if let Some(is) = camera::CHANNELS.field(name) {
                self.field(field, is, false);
            }
        }
        for way in &make.recordings {
            if let Recordings::Ours(found) = way {
                for (name, field) in &found.map {
                    if let Some(is) = camera::RECORDINGS.field(name) {
                        self.field(field, is, false);
                    }
                }
            }
        }
        for (name, ways) in &make.settings {
            let Some(property) = camera::property(name) else {
                continue;
            };
            for step in ways.iter().flat_map(|way| &way.steps) {
                for (name, field) in &step.keys {
                    self.field(field, property.field(name).unwrap_or(Is::Text), true);
                    if let Some(Chosen::By(other)) = &field.chosen {
                        self.chosen_by(step.keys.get(other), other, field);
                    }
                }
            }
        }
    }

    fn chosen_by(&self, other: Option<&Field>, name: &str, field: &Field) {
        let Some(other) = other else {
            self.say(
                &field.place,
                format_args!("by: `{name}` is not among the fields beside it"),
            );
            return;
        };
        let (At::Either(paths), Some(table)) = (&field.at, &other.table) else {
            self.say(
                &field.place,
                format_args!("by: `{name}` needs a table, and this field its places by word"),
            );
            return;
        };
        let (mut ours, mut places): (Vec<&str>, Vec<&str>) = (
            table.iter().map(|(word, _)| word.as_str()).collect(),
            paths.iter().map(|(word, _)| word.as_str()).collect(),
        );
        ours.sort_unstable();
        places.sort_unstable();
        if ours != places {
            self.say(
                &field.place,
                format_args!(
                    "by: `{name}` can be {}, and there are places for {}",
                    ours.join(", "),
                    places.join(", ")
                ),
            );
        }
    }

    fn field(&self, field: &Field, is: Is, written: bool) {
        let place = &field.place;
        let several = match &field.at {
            At::One(path) => {
                if path == ROW && (written || !place.ends_with(".index")) {
                    self.say(
                        place,
                        "the number of the row is only the `index` of a reading",
                    );
                }
                if path.contains("[*]") && !matches!(is, Is::List | Is::Any) && field.form.is_none()
                {
                    self.say(place, "names many places for one value");
                }
                None
            }
            At::All(paths) => Some(paths.len()),
            At::Either(_) => {
                if field.chosen.is_none() {
                    self.say(
                        place,
                        "several places need `by` or `which`: which of them holds the value",
                    );
                }
                if let Some(Chosen::Which(_, table)) = &field.chosen {
                    let mut places = field_words(&field.at);
                    let mut words: Vec<&str> =
                        table.iter().map(|(word, _)| word.as_str()).collect();
                    places.sort_unstable();
                    words.sort_unstable();
                    if places != words {
                        self.say(
                            place,
                            "which: must have a value for each place, and a place for each value",
                        );
                    }
                    self.one_to_one(
                        place,
                        &table
                            .iter()
                            .map(|(w, v)| (w.clone(), vec![v.clone()]))
                            .collect::<Vec<_>>(),
                        false,
                    );
                }
                None
            }
        };
        if field.chosen.is_some() && !matches!(field.at, At::Either(_)) {
            self.say(
                place,
                "`by` and `which` choose between places, and there is only one",
            );
        }
        if several.is_some()
            && field.table.is_none()
            && !matches!(field.form, Some(Form::Sizes | Form::Range))
        {
            self.say(place, "several places for one value need a table, `as`");
        }
        let ways = [
            field.table.is_some() && !matches!(field.form, Some(Form::List | Form::Sizes)),
            field.scale.is_some() && field.form != Some(Form::Range),
            field.grid.is_some(),
            field.form.is_some(),
            field.line_break.is_some(),
        ];
        if ways.iter().filter(|there| **there).count() > 1 {
            self.say(place, "is changed in more than one way: `as`, `scale`, `grid`, `form` and `line_break` stand alone");
        }
        if (field.scale.is_some() || field.grid.is_some()) && !is_number(is) {
            self.say(place, "is no number that a factor could change");
        }
        if let Some(form) = field.form {
            self.form(place, form, is);
        }
        let Some(table) = &field.table else { return };
        // A table over the entries of a list, one by one.
        let each = matches!(field.form, Some(Form::List | Form::Sizes))
            || (is == Is::List && matches!(&field.at, At::One(path) if path.contains("[*]")));
        if each {
            if written {
                self.say(place, "as: the entries of a list are written as they are");
            }
            self.one_to_one(place, table, false);
            return;
        }
        if let Some(paths) = several {
            for (ours, row) in table {
                if row.len() != paths {
                    self.say(
                        place,
                        format_args!("as: the row `{ours}` must fill all {paths} places"),
                    );
                }
            }
            self.rows_differ(place, table);
        } else {
            self.one_to_one(place, table, written);
        }
        for (ours, _) in table {
            let value = match is {
                Is::Bool => ours.parse::<bool>().map(Value::from).ok(),
                Is::Whole(..) => ours.parse::<i64>().map(Value::from).ok(),
                Is::Number | Is::Percent | Is::Place => ours.parse::<f64>().map(Value::from).ok(),
                _ => Some(Value::from(ours.clone())),
            };
            if value.is_none_or(|value| fits(is, &value).is_err()) {
                self.say(place, format_args!("as: `{ours}` is no value of ours here"));
            }
        }
    }

    fn form(&self, place: &str, form: Form, is: Is) {
        let fits = match form {
            Form::Mask => matches!(is, Is::Whole(0, 32)),
            Form::Bit => is == Is::Bool,
            Form::GmtText => matches!(is, Is::Whole(..)),
            Form::Mac => is == Is::Text,
            Form::DeviceLocal | Form::Iso | Form::Epoch => is == Is::Moment,
            Form::Rows18x22 | Form::Packbits22x18 | Form::Hex18x22 => is == Is::Area,
            Form::WeekLines | Form::WeekObjects => is == Is::Week,
            // These two stand under `all`, which is no field of ours.
            Form::PosixZone | Form::PosixSummer => is == Is::Text,
            Form::List | Form::Sizes => is == Is::List,
            Form::Range => matches!(is, Is::Any | Is::Number | Is::Whole(..)),
        };
        if !fits {
            self.say(place, "form: gives something else than this field holds");
        }
    }

    /// No two rows may mean the same of theirs: reading it back would be a
    /// guess.
    fn one_to_one(&self, place: &str, table: &[(String, Vec<Value>)], written: bool) {
        let mut seen: BTreeMap<String, &str> = BTreeMap::new();
        for (ours, theirs) in table {
            if theirs.is_empty() || (written && theirs.len() != 1) {
                self.say(
                    place,
                    format_args!(
                        "as: `{ours}` must have exactly one value of theirs, because it is written"
                    ),
                );
            }
            for value in theirs {
                let Some(text) = said(value) else {
                    self.say(place, format_args!("as: `{ours}` stands for nothing"));
                    continue;
                };
                if let Some(other) = seen.insert(text.to_lowercase(), ours)
                    && other != ours
                {
                    self.say(
                        place,
                        format_args!(
                            "as: `{text}` is both `{other}` and `{ours}`: it could not be read back"
                        ),
                    );
                }
            }
        }
    }

    fn rows_differ(&self, place: &str, table: &[(String, Vec<Value>)]) {
        for (n, (ours, row)) in table.iter().enumerate() {
            let same = |other: &[Value]| {
                // As they are compared when an answer is read.
                let words = |row: &[Value]| -> Vec<Option<String>> {
                    row.iter()
                        .map(|value| said(value).map(|text| text.to_ascii_lowercase()))
                        .collect()
                };
                words(other) == words(row)
            };
            if let Some((other, _)) = table[..n].iter().find(|(_, other)| same(other)) {
                self.say(
                    place,
                    format_args!("as: `{other}` and `{ours}` are one row of theirs: it could not be read back"),
                );
            }
        }
    }

    // ------------------------------------------------------------- settings

    fn settings(&self) {
        let make = self.make;
        for ways in make.settings.values() {
            for step in ways.iter().flat_map(|way| &way.steps) {
                if let By::Doc(doc) = &step.by {
                    self.known_by_name(&step.place, doc);
                    // Where single fields go back, a field names its document
                    // itself, and could name another than `doc`.
                    if make.api.store.as_ref().is_some_and(|store| !store.whole) {
                        let fields = step.keys.values().flat_map(|field| field.at.paths());
                        for name in fields.chain(step.with.iter().map(|(name, _)| name)) {
                            match &step.base {
                                Some(base) => self.known_by_name(&step.place, base),
                                None => self.known_by_name(&step.place, name),
                            }
                        }
                    }
                }
                if let Some((each, _)) = &step.with_each {
                    self.say(
                        &step.place,
                        format_args!("with.{each}: a setting sends no list"),
                    );
                }
                if let Some(limits) = &step.limits {
                    let read = make
                        .reads
                        .get(limits)
                        .is_some_and(|reads| !reads.is_empty());
                    if limits != "video_limits" || !read {
                        self.say(
                            &step.place,
                            format_args!("limits: nothing reads `{limits}` here"),
                        );
                    }
                }
                let xml = make.api.dialect.answers == Language::Xml;
                for field in step.keys.values() {
                    let list = field.at.paths().iter().any(|path| path.contains("[*]"));
                    if xml
                        && (list
                            || matches!(
                                field.form,
                                Some(Form::WeekObjects | Form::WeekLines | Form::Rows18x22)
                            ))
                    {
                        self.say(
                            &field.place,
                            "a list inside an XML document cannot be written anew yet",
                        );
                    }
                }
            }
        }
        for is in make.operations.values() {
            for step in is.ways.iter().flat_map(|way| &way.steps) {
                let docs = step
                    .with
                    .iter()
                    .filter(|(name, _)| name == "doc")
                    .map(|(_, doc)| doc)
                    .chain(
                        step.with_each
                            .iter()
                            .filter(|(name, _)| name == "doc")
                            .flat_map(|(_, docs)| docs),
                    );
                for doc in docs.filter_map(said) {
                    self.known_by_name(&step.place, &doc);
                }
                for maker in &step.when.joins {
                    if !is_maker(maker) {
                        self.say(
                            &step.place,
                            format_args!("when.joins: the packs know no maker `{maker}`"),
                        );
                    }
                }
            }
        }
        if let Some(store) = &make.api.store {
            for (key, name, needs) in [
                ("read", &store.read, None),
                (
                    "write",
                    &store.write,
                    Some(if store.whole { "thing" } else { "pairs" }),
                ),
            ] {
                let Some(request) = make.api.requests.get(name) else {
                    self.say(
                        &format!("api.store.{key}"),
                        format_args!("names the request `{name}`, which is written nowhere"),
                    );
                    continue;
                };
                if let Some(needs) = needs
                    && !request.placeholders().iter().any(|hole| hole == needs)
                {
                    self.say(
                        &format!("api.store.{key}"),
                        format_args!("`{name}` has no {{{needs}}}"),
                    );
                }
            }
        }
    }

    /// A document known by name only may also stand in the line or the body of
    /// a request of its own, where no `doc` names it.
    fn writes_known_by_name(&self, place: &str, rendered: &Rendered) {
        let line = fill::decoded(&rendered.line);
        let (path, query) = line.split_once('?').unwrap_or((&line, ""));
        let mut words: Vec<String> = query
            .split('&')
            .flat_map(|pair| pair.split('='))
            .map(str::to_string)
            .collect();
        // A document that is a way through folders is the end of the line.
        words.extend(
            path.match_indices('/')
                .map(|(at, _)| path[at..].to_string()),
        );
        if let Sent::Text { text, .. } = &rendered.body {
            match serde_json::from_str::<Value>(text) {
                Ok(body) => super::spec::walk_texts(&body, &mut |text| words.push(text.into())),
                // In XML both the name of an element and what stands in it, and
                // a document that is a way through folders has slashes.
                Err(_) => words.extend(
                    text.split(['<', '>'])
                        .flat_map(|piece| [piece, piece.trim_end_matches('/')])
                        .map(|piece| piece.trim().to_string()),
                ),
            }
        }
        words.sort_unstable();
        words.dedup();
        for word in words {
            self.known_by_name(place, &word);
        }
    }

    fn known_by_name(&self, place: &str, doc: &str) {
        let known = self.make.api.read_only_docs.iter().any(|name| {
            doc.strip_prefix(name.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '.', '[']))
        });
        if known {
            self.say(
                place,
                format_args!("`{doc}` is known by name only (`api.read_only_docs`): it may be recorded and never written"),
            );
        }
    }

    // -------------------------------------------------------------- secrets

    fn secrets(&self) {
        let api = &self.make.api;
        for (name, request) in &api.requests {
            let place = format!("api.requests.{name}");
            let holes: BTreeSet<String> = request.placeholders().into_iter().collect();
            for hole in &holes {
                let secret = hole.starts_with("secret:") || hole == "pairs";
                if secret && !request.hide.contains(hole) {
                    self.say(&place, format_args!("{{{hole}}} must stand in its `hide`"));
                }
            }
            for hidden in &request.hide {
                if !holes.contains(hidden) {
                    self.say(&place, format_args!("hide: there is no {{{hidden}}} in it"));
                }
            }
            if request.may_hold_secrets && api.secrets.is_empty() {
                self.say(
                    &place,
                    "may hold secrets, and `api.secrets` names nothing that takes them out",
                );
            }
            if holds_login(&request.line) {
                self.say(&place, "a login never stands in an address");
            }
        }
        let fields = self
            .make
            .reads
            .values()
            .flatten()
            .chain(
                self.make
                    .channels
                    .iter()
                    .flat_map(|channels| &channels.steps),
            )
            .flat_map(|read| read.map.values())
            .chain(
                self.make
                    .settings
                    .values()
                    .flatten()
                    .flat_map(|way| &way.steps)
                    .flat_map(|step| step.keys.values()),
            );
        for field in fields {
            for path in field.at.paths() {
                let names = path.replace(['{', '}'], "");
                let secret = super::tree::Path::read(&names)
                    .is_ok_and(|path| path.names().any(|name| self.make.is_secret(&name)));
                if secret {
                    self.say(
                        &field.place,
                        "is on the list of secrets, which never reach a value",
                    );
                }
            }
        }
        if let Some(Done::Fields(tests)) = &api.dialect.done
            && tests.is_empty()
        {
            self.say(
                "api.dialect.done",
                "names nothing, so everything would be success",
            );
        }
    }
}

fn field_words(at: &At) -> Vec<&str> {
    match at {
        At::Either(paths) => paths.iter().map(|(word, _)| word.as_str()).collect(),
        _ => Vec::new(),
    }
}

fn is_number(is: Is) -> bool {
    matches!(
        is,
        Is::Whole(..) | Is::Number | Is::Percent | Is::Place | Is::Any
    )
}

/// What the caller of an operation tells, and which secrets go with it.
pub(super) fn args_of(
    operation: &str,
) -> (BTreeMap<String, Option<Value>>, &'static [&'static str]) {
    match operation {
        "password" => (told(["user"]), &["new", "old"]),
        "onvif_password" => (told(["user", "manager"]), &["new", "old", "manager"]),
        "account_add" => (told(["user", "group", "level"]), &["new"]),
        "account_remove" => (told(["user"]), &[]),
        "format" => (told(["path"]), &[]),
        "film_lock" => (told(["path", "locked"]), &[]),
        "preset_save" | "preset_remove" => (told(["preset"]), &[]),
        "channel_add" => (told(["user", "host", "http", "rtsp", "maker"]), &["camera"]),
        "channel_password" => (told(["user"]), &["camera"]),
        _ => (told([]), &[]),
    }
}

/// What the caller of a use tells.
pub(super) fn args_of_use(word: &str) -> &'static [&'static str] {
    match word {
        // A stop goes out when a button is let go, and nobody is asked how
        // fast: what else it needs the file itself must say.
        "move" => &["pan", "tilt", "zoom", "seconds"],
        "goto" => &["preset"],
        "centre" => &["x1", "y1", "x2", "y2"],
        "focus" => &["focus", "zoom"],
        "patrol" => &["patrol"],
        "relay" => &["output"],
        _ => &[],
    }
}

/// Whether a pattern can only let a number through. Read from its text: what
/// is not known here counts as a letter.
fn is_of_digits(pattern: &str) -> bool {
    let mut signs = pattern.chars().peekable();
    let mut class = false;
    while let Some(sign) = signs.next() {
        match sign {
            '\\' => {
                if !matches!(signs.next(), Some('d' | '.' | '-' | '+')) {
                    return false;
                }
            }
            '[' if !class => {
                class = true;
                if signs.peek() == Some(&'^') {
                    return false;
                }
            }
            ']' => class = false,
            '{' if !class => {
                for sign in signs.by_ref() {
                    if sign == '}' {
                        break;
                    }
                }
            }
            '.' if !class => return false,
            '0'..='9' | '-' | '+' | '.' => {}
            '^' | '$' | '(' | ')' | '|' | '?' | '*' if !class => {}
            _ => return false,
        }
    }
    true
}

/// Only signs that a line of a request can hold. A line end in it would begin
/// a second request.
fn is_plain(line: &str) -> bool {
    line.chars()
        .all(|sign| sign.is_ascii_graphic() && !matches!(sign, '@' | '#' | '\\'))
}

/// A name before an `@`, or a field that is called for a login.
fn holds_login(address: &str) -> bool {
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    if address.contains('@') || path.contains("{secret") || path.contains("{user") {
        return true;
    }
    // The password in the line of the request that changes it is the one
    // exception, and there it stands as a placeholder on the `hide` list.
    query.split('&').any(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = name.to_lowercase();
        let login = [
            "user",
            "username",
            "password",
            "pwd",
            "passwd",
            "pass",
            "auth",
            "authbasic",
            "login",
        ]
        .iter()
        .any(|word| name == *word);
        login && !value.starts_with('{')
    })
}

/// Every way of a list of ways, flat.
pub(super) fn steps(ways: &[Way]) -> impl Iterator<Item = &super::spec::Step> {
    ways.iter().flat_map(|way| &way.steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_for_a_number_lets_nothing_else_through() {
        for good in [
            r"^\d{1,5}$",
            r"^[124]$",
            r"^-?\d{1,4}(\.\d{1,4})?$",
            "^(1|20)$",
        ] {
            assert!(is_of_digits(good), "{good}");
        }
        for bad in [
            r"^\w+$",
            "^.$",
            "^[0-9a-f]+$",
            "^[^a]$",
            r"^\d+ $",
            r"^\d+e\d$",
        ] {
            assert!(!is_of_digits(bad), "{bad}");
        }
    }

    #[test]
    fn a_login_in_an_address_is_seen() {
        assert!(holds_login("/live?user=admin&password=x"));
        assert!(holds_login("/{user}/live"));
        assert!(holds_login("rtsp://a:b@c/"));
        assert!(!holds_login("/cam/realmonitor?channel={channel}&subtype=0"));
    }
}
