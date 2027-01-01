//! Operations, uses and streams: what a device does, now or for good, and
//! where its picture is fetched.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::answer::{Heard, Outcome, is_one_of};
use super::ask::{Device, Gap, Question, Reading, Span, Standard, Visit};
use super::field::{self, Target};
use super::fill::{Ask, Piece, address, decoded, pieces};
use super::spec::{Arg, By, Clock, Look, Make, Step, Stream, StreamBy, Use, UseBy, Way, When};
use super::time;
use super::tree::{Path, said};
use crate::camera::{Is, Purpose, Topic, Word};

/// A longer address of a stream is none. The longest printed one has 120
/// signs.
pub const MAX_ADDRESS: usize = 2 * 1024;

// -------------------------------------------------------------- operations

/// What an operation is told, by the names of its arguments (`user`, `group`,
/// `level`, `path`, `number`, `host`, `http`, `rtsp`, `maker`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub channel: Option<u32>,
    pub values: BTreeMap<String, Value>,
    /// Who built the camera that is joined to a recorder.
    pub joins: Option<String>,
}

/// How an operation ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deed {
    /// `Done`: the device took every request. What becomes of it is watched.
    pub heard: Heard,
    pub way: Option<usize>,
    /// Requests the device took before it ended.
    pub sent: usize,
    /// No request is published: the step a person takes on the device's page.
    pub by_hand: Option<String>,
    /// The number under which the device works on it.
    pub task: Option<Value>,
    pub gaps: Vec<Gap>,
}

/// How far a long operation is.
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Going(Option<f64>),
    Done,
    /// It has this one already, or a newer one.
    HasIt(Option<String>),
    /// It could not say just now.
    AskAgain,
    Failed(String),
    /// A word nobody has described.
    Says(String),
    /// It did not answer, as a device does that restarts.
    Unheard(Heard),
}

fn holds(when: &When, own_accounts: bool, joins: Option<&str>) -> bool {
    when.own_onvif_accounts
        .is_none_or(|own| own == own_accounts)
        && (when.joins.is_empty()
            || joins.is_some_and(|maker| when.joins.iter().any(|known| known == maker)))
}

impl Make {
    /// The ways of an operation that fit this device and what is joined.
    pub fn ways_of(&self, operation: &str, joins: Option<&str>) -> Vec<(usize, &Way)> {
        let own = self.api.login.own_onvif_accounts;
        self.operations
            .get(operation)
            .into_iter()
            .flat_map(|operation| operation.ways.iter().enumerate())
            .filter(|(_, way)| way.steps.iter().all(|step| holds(&step.when, own, joins)))
            .collect()
    }

    /// The sentence for a step that only a person can take.
    pub fn by_hand(&self, operation: &str, told: &Told) -> Option<String> {
        let text = self.operations.get(operation)?.by_hand.as_ref()?;
        let mut sentence = text.clone();
        if let Some(channel) = told.channel {
            sentence = sentence.replace("{channel}", &channel.to_string());
        }
        for (name, value) in &told.values {
            sentence = sentence.replace(&format!("{{{name}}}"), &said(value).unwrap_or_default());
        }
        Some(sentence)
    }
}

impl<D: Device> Visit<'_, D> {
    /// Does an operation. The next way is tried only when the device does not
    /// have the first, and never once it has taken a request.
    pub async fn operate(&mut self, name: &str, told: &Told) -> Deed {
        let make = self.make;
        let mut deed = Deed {
            heard: Heard::of(Outcome::Absent, "this device type does not say how"),
            ..Deed::default()
        };
        let ways = make.ways_of(name, told.joins.as_deref());
        if ways.is_empty() {
            deed.by_hand = make.by_hand(name, told);
            if deed.by_hand.is_some() {
                deed.heard = Heard::of(Outcome::NotAsked, "no request is published for it");
            }
            return deed;
        }
        for (number, way) in ways {
            deed.way = Some(number);
            for step in &way.steps {
                deed.heard = self.deed(step, told, &mut deed.sent, &mut deed.task).await;
                if deed.heard.outcome != Outcome::Done {
                    break;
                }
            }
            let next = matches!(deed.heard.outcome, Outcome::Absent | Outcome::NotAsked);
            if deed.sent > 0 && deed.heard.outcome != Outcome::Done {
                // As with a setting: after the first of two requests the
                // device is not as it was, whatever it says to the second.
                let why = deed.heard.why.take().unwrap_or_default();
                if next {
                    deed.heard.outcome = Outcome::Failed;
                }
                deed.heard.why = Some(format!("a part of it is done, and then: {why}"));
            }
            if deed.sent > 0 || !next {
                break;
            }
            deed.gaps.push(Gap {
                what: way.place.clone(),
                word: deed.heard.word(),
                why: deed.heard.why.clone().unwrap_or_default(),
                optional: false,
            });
        }
        deed
    }

    async fn deed(
        &mut self,
        step: &Step,
        told: &Told,
        sent: &mut usize,
        task: &mut Option<Value>,
    ) -> Heard {
        let mut base = Ask {
            channel: told.channel,
            ..Ask::default()
        };
        base.values.extend(told.values.clone());
        if let Some(number) = told.values.get("number") {
            base.values.insert("preset".into(), number.clone());
        }
        base.values.extend(step.with.iter().cloned());
        let several: Vec<Ask> = match &step.with_each {
            Some((name, values)) => values
                .iter()
                .map(|value| base.clone().with(name, value.clone()))
                .collect(),
            None => vec![base],
        };
        let mut last = Heard::default();
        for mut ask in several {
            last = match &step.by {
                By::Request { name, .. } => {
                    ask.name.clone_from(name);
                    self.order(ask).await
                }
                By::Upload {
                    open,
                    task: path,
                    name,
                } => {
                    ask.name.clone_from(open);
                    let heard = self.order(ask.clone()).await;
                    if heard.outcome != Outcome::Done {
                        return unsure(heard);
                    }
                    *sent += 1;
                    let number = Path::read(path)
                        .ok()
                        .and_then(|path| heard.tree.text_at(&path));
                    let Some(number) = number else {
                        return Heard::of(
                            Outcome::Failed,
                            "it gave no number for the file, so none was sent",
                        );
                    };
                    *task = Some(number.clone());
                    ask.name.clone_from(name);
                    self.order(ask.with("task", number)).await
                }
                By::Standard(op) => {
                    let standard = Standard {
                        ops: vec![op.clone()],
                        property: None,
                        target: Target {
                            channel: told.channel.unwrap_or(1),
                            ..Target::default()
                        },
                        args: ask.values,
                        login: true,
                    };
                    self.standard(standard, Purpose::Change).await
                }
                By::Doc(_) => return Heard::default(),
            };
            if last.outcome != Outcome::Done {
                return unsure(last);
            }
            *sent += 1;
        }
        last
    }

    /// Asks how far an operation is, where the file says how.
    pub async fn progress(
        &mut self,
        name: &str,
        told: &Told,
        task: Option<&Value>,
    ) -> Option<Progress> {
        let watch = self.make.operations.get(name)?.watch.as_ref()?;
        let mut ask = Ask {
            name: watch.request.clone(),
            channel: told.channel,
            ..Ask::default()
        };
        if let Some(task) = task {
            ask.values.insert("task".into(), task.clone());
        }
        let heard = self.ask(Question::Ours(ask), Purpose::Read).await;
        if heard.outcome != Outcome::Done {
            return Some(Progress::Unheard(heard));
        }
        let target = Target {
            channel: told.channel.unwrap_or(1),
            ..Target::default()
        };
        let spot = self.spot(&heard.tree, target);
        let spot = match &watch.pick {
            Some(pick) => spot.at_pick(pick),
            None => Some(spot),
        };
        let text = |path: &str| {
            let spot = spot.as_ref()?;
            said(&spot.root.text_at(&spot.path(path)?)?)
        };
        let Some(state) = text(&watch.state) else {
            return Some(Progress::AskAgain);
        };
        let words = watch
            .says
            .iter()
            .find(|(value, _)| *value == state)
            .map(|(_, says)| says.clone());
        let percent = watch
            .percent
            .as_ref()
            .and_then(|path| text(path)?.parse::<f64>().ok())
            .filter(|percent| (0.0..=100.0).contains(percent));
        Some(if is_one_of(&state, &watch.good) {
            Progress::Done
        } else if is_one_of(&state, &watch.has_it) {
            Progress::HasIt(words)
        } else if is_one_of(&state, &watch.ask_again) {
            Progress::AskAgain
        } else if is_one_of(&state, &watch.bad) {
            Progress::Failed(words.unwrap_or(state))
        } else {
            match (percent, words) {
                (None, Some(words)) => Progress::Says(words),
                (percent, _) => Progress::Going(percent),
            }
        })
    }
}

/// An order nobody answered may have been done all the same.
fn unsure(mut heard: Heard) -> Heard {
    if matches!(
        heard.outcome,
        Outcome::Silent | Outcome::Broken | Outcome::Empty
    ) {
        heard.outcome = Outcome::Unknown;
    }
    heard
}

// -------------------------------------------------------------------- uses

/// What somebody wants a device to do now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wish {
    pub channel: u32,
    /// Which one: `open`, `near`, `start`, `stop`, `main` … For a lamp, a
    /// siren and a patrol `start` and `stop`.
    pub word: Option<String>,
    /// `pan`, `tilt`, `zoom` −1 to 1 (to the right, up, nearer); `seconds`;
    /// `preset`, `patrol`, `output`; `x1`, `y1`, `x2`, `y2`, `focus` 0 to 1.
    pub values: BTreeMap<String, f64>,
}

impl Wish {
    fn value(&self, name: &str) -> f64 {
        self.values.get(name).copied().unwrap_or(0.0)
    }
}

/// A use as it was sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Acted {
    pub heard: Heard,
    pub way: Option<usize>,
    /// It ends by itself. If not, a movement (`move`, `focus`, `iris`) goes on
    /// until `end` is sent, whatever happened to whoever began it.
    pub stops_itself: bool,
    /// What ends it. For a lamp, a siren, a wiper, a heater and a patrol this
    /// is the other half of a switch, sent when somebody wants it off.
    pub end: Option<Question>,
    pub gaps: Vec<Gap>,
}

/// A use prepared for one way of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub start: Question,
    pub end: Option<Question>,
}

impl Make {
    /// Writes a use in the words of one way, with what ends it.
    pub fn ready(&self, word: &str, way: &Use, wish: &Wish) -> Result<Ready, String> {
        for (name, value) in &wish.values {
            if !value.is_finite() {
                return Err(format!("{name}: is no number"));
            }
        }
        let UseBy::Request(request) = &way.by else {
            let UseBy::Standard(op) = &way.by else {
                return Err("speaking goes over the stream itself".into());
            };
            let start = self.standard_use(op, way, wish);
            let end = (word == "move")
                .then(|| self.end_of_move(way, wish))
                .flatten();
            return Ok(Ready {
                start: Question::Standard(start),
                end,
            });
        };
        let mut ask = Ask::new(request).on(wish.channel);
        ask.values.extend(way.with.iter().cloned());
        let codes = |name: &str| {
            way.codes
                .iter()
                .find(|(word, _)| word == name)
                .map(|(_, code)| code.clone())
        };
        if let Some(code) = &way.code {
            ask.values.insert("code".into(), code.clone());
        }

        // Where the ends of the range are both above 0 it is how fast, and
        // the code says which way.
        let named = if word == "move" && !way.codes.is_empty() {
            Some(direction(wish).ok_or("says no direction")?)
        } else {
            wish.word.as_deref().or(match word {
                "key_picture" => Some("main"),
                "stop" => Some("move"),
                "lamp" | "siren" | "heater" | "wiper" | "patrol" => Some("start"),
                _ => None,
            })
        };
        let switched_off = named == Some("stop");
        if !way.codes.is_empty() {
            let named = named.ok_or("does not say which")?;
            match codes(named) {
                Some(code) => {
                    ask.values.insert("code".into(), code);
                }
                None if switched_off && (way.stop_by.is_some() || !way.stop.is_empty()) => {}
                None => return Err(format!("this device has no `{named}` here")),
            }
        }
        for (name, value) in &wish.values {
            let value = match name.as_str() {
                "pan" | "tilt" | "zoom" => speed(way, *value),
                "x1" | "y1" | "x2" | "y2" => {
                    let grid = way.grid.unwrap_or(1.0);
                    (value.clamp(0.0, 1.0) * grid).round()
                }
                "focus" if word == "focus" => value.clamp(0.0, 1.0),
                "seconds" => value.clamp(0.0, 60.0).ceil(),
                _ => *value,
            };
            let value = field::number(value, 4).ok_or_else(|| format!("{name}: is no number"))?;
            // What the file fixes beside the use stands above what was asked.
            ask.values.entry(name.clone()).or_insert(value);
        }
        if word == "move" {
            // Who pushes to one side alone says with it that the rest stays.
            for axis in ["pan", "tilt", "zoom"] {
                ask.values.entry(axis.into()).or_insert(json!(0));
            }
        }
        if !way.args.is_empty() {
            for n in 1..=4 {
                let value = match way.args.get(n - 1) {
                    Some(Arg::Named(name)) => ask.values.get(name).cloned().unwrap_or(json!(0)),
                    Some(Arg::Always(value)) => field::number(*value, 4).unwrap_or(json!(0)),
                    None => json!(0),
                };
                ask.values.insert(n.to_string(), value);
            }
        }

        let mut end = None;
        if !way.start.is_empty() || !way.stop.is_empty() {
            let (mut on, mut off) = (ask.clone(), ask.clone());
            on.values.extend(way.start.iter().cloned());
            off.values.extend(way.stop.iter().cloned());
            if switched_off {
                ask = off;
            } else {
                end = Some(Question::Ours(off));
                ask = on;
            }
        } else if let Some(stop) = &way.stop_by {
            let mut off = ask.clone();
            off.name.clone_from(stop);
            if switched_off {
                ask = off;
            } else {
                end = Some(Question::Ours(off));
            }
        } else if let Some(code) = named
            .filter(|_| !switched_off && word != "move")
            .and_then(|named| codes(&format!("{named}_stop")).or_else(|| codes("stop")))
        {
            end = Some(Question::Ours(ask.clone().with("code", code)));
        }
        if word == "move" {
            end = self.end_of_move(way, wish);
        }
        if word == "goto" && !wish.values.contains_key("preset") {
            return Err("does not say to which position".into());
        }
        if way.always_send_both
            && let Some(missing) = ["focus", "zoom"]
                .into_iter()
                .find(|name| !ask.values.contains_key(*name))
        {
            // With the one a make drives its motor to the end for the other.
            return Err(format!(
                "{missing}: is not known, and this device wants both"
            ));
        }
        Ok(Ready {
            start: Question::Ours(ask),
            end,
        })
    }

    fn standard_use(&self, op: &str, way: &Use, wish: &Wish) -> Standard {
        let mut args: BTreeMap<String, Value> = way.with.iter().cloned().collect();
        for (name, value) in &wish.values {
            if let Some(value) = field::number(*value, 5) {
                args.insert(name.clone(), value);
            }
        }
        if let Some(word) = &wish.word {
            args.insert("word".into(), Value::from(word.clone()));
        }
        Standard {
            ops: vec![op.to_string()],
            property: None,
            target: Target {
                channel: wish.channel,
                ..Target::default()
            },
            args,
            login: true,
        }
    }

    /// The stop that belongs to a movement: of the same interface, because a
    /// dome does not stop what another one started.
    fn end_of_move(&self, way: &Use, wish: &Wish) -> Option<Question> {
        let ours = matches!(way.by, UseBy::Request(_));
        let stop = self
            .uses
            .get("stop")?
            .iter()
            .find(|stop| matches!(stop.by, UseBy::Request(_)) == ours)?;
        let named = direction(wish)
            .filter(|named| stop.codes.iter().any(|(word, _)| word == named))
            .unwrap_or("move");
        let wish = Wish {
            channel: wish.channel,
            word: Some(named.to_string()),
            values: BTreeMap::new(),
        };
        self.ready("stop", stop, &wish)
            .ok()
            .map(|ready| ready.start)
    }
}

/// Our −1 to 1 as a make's speed. What is not nothing stays something, or a
/// light push would do nothing at all.
fn speed(way: &Use, value: f64) -> f64 {
    let value = value.clamp(-1.0, 1.0);
    let Some((low, high)) = way.range else {
        return value;
    };
    if value == 0.0 {
        return 0.0;
    }
    if low > 0.0 {
        return (low + value.abs() * (high - low)).round();
    }
    let speed = if value > 0.0 {
        value * high
    } else {
        -value * low
    };
    if speed.abs() < 1.0 {
        speed.signum()
    } else {
        speed.round()
    }
}

fn direction(wish: &Wish) -> Option<&'static str> {
    let (pan, tilt, zoom) = (wish.value("pan"), wish.value("tilt"), wish.value("zoom"));
    let side = |value: f64| (value > 0.0) as i8 - (value < 0.0) as i8;
    Some(match (side(pan), side(tilt), side(zoom)) {
        (0, 0, 0) => return None,
        (0, 0, 1) => "nearer",
        (0, 0, _) => "wider",
        (0, 1, _) => "up",
        (0, _, _) => "down",
        (1, 0, _) => "right",
        (_, 0, _) => "left",
        (1, 1, _) => "up_right",
        (1, _, _) => "down_right",
        (_, 1, _) => "up_left",
        (_, _, _) => "down_left",
    })
}

/// The places a dome was taught.
const PRESETS: Topic = Topic {
    name: "presets",
    one: false,
    key: Some("number"),
    fields: &[("number", Is::Whole(0, 100_000)), ("name", Is::Text)],
};

impl<D: Device> Visit<'_, D> {
    /// Does something now. `end` of what comes back is sent by whoever holds
    /// the button, on the lane that waits for nobody.
    pub async fn act(&mut self, word: &str, wish: &Wish) -> Acted {
        let make = self.make;
        let mut acted = Acted {
            heard: Heard::of(Outcome::Absent, "this device type does not say how"),
            ..Acted::default()
        };
        for (number, way) in make.uses.get(word).into_iter().flatten().enumerate() {
            let mut wish = wish.clone();
            if way.always_send_both {
                self.fill_in(&mut wish).await;
            }
            acted.way = Some(number);
            let ready = match make.ready(word, way, &wish) {
                Ok(ready) => ready,
                Err(why) => {
                    acted.heard = Heard::of(Outcome::NotAsked, format!("{word}: {why}"));
                    return acted;
                }
            };
            acted.heard = match ready.start {
                Question::Standard(standard) => self.standard(standard, Purpose::Use).await,
                ours => self.ask(ours, Purpose::Use).await,
            };
            acted.stops_itself = way.stops_itself;
            acted.end = ready.end;
            if !matches!(acted.heard.outcome, Outcome::Absent | Outcome::NotAsked) {
                break;
            }
            acted.gaps.push(Gap {
                what: way.place.clone(),
                word: acted.heard.word(),
                why: acted.heard.why.clone().unwrap_or_default(),
                optional: false,
            });
            acted.end = None;
        }
        acted
    }

    /// Where the lens stands now, for the half nobody asked to move.
    async fn fill_in(&mut self, wish: &mut Wish) {
        if wish.values.contains_key("focus") && wish.values.contains_key("zoom") {
            return;
        }
        let target = Target {
            channel: wish.channel,
            ..Target::default()
        };
        self.forget();
        let lens = self.topic("lens", target, None).await;
        for name in ["focus", "zoom"] {
            if let Some(there) = lens
                .rows
                .first()
                .and_then(|row| row.get(name))
                .and_then(Value::as_f64)
            {
                wish.values.entry(name.to_string()).or_insert(there);
            }
        }
    }

    /// The places a dome was taught, by number.
    pub async fn presets(&mut self, channel: u32) -> Reading {
        let make = self.make;
        let mut reading = Reading::default();
        for way in make.uses.get("presets").into_iter().flatten() {
            let target = Target {
                channel,
                ..Target::default()
            };
            let (what, heard, rows) = match &way.by {
                UseBy::Request(request) => {
                    let mut ask = Ask::new(request).on(channel);
                    ask.values.extend(way.with.iter().cloned());
                    let heard = self.read(ask).await;
                    let rows = self.rows(&heard, &PRESETS, &way.rows, &way.map, target);
                    (request.clone(), heard, rows)
                }
                UseBy::Standard(op) => {
                    let wish = Wish {
                        channel,
                        ..Wish::default()
                    };
                    let heard = self
                        .standard(make.standard_use(op, way, &wish), Purpose::Read)
                        .await;
                    let rows = super::ask::plain_rows(&heard.tree, &PRESETS);
                    (op.clone(), heard, rows)
                }
                UseBy::RtspBack => continue,
            };
            match heard.outcome {
                Outcome::Done | Outcome::Empty => {
                    reading.answered = true;
                    reading.rows = rows;
                    break;
                }
                _ => reading.gaps.push(Gap {
                    what,
                    word: heard.word(),
                    why: heard.why.clone().unwrap_or_default(),
                    optional: false,
                }),
            }
            if !matches!(heard.outcome, Outcome::Absent | Outcome::NotAsked) {
                break;
            }
        }
        reading
    }

    /// Whether this device can do it: `None` where nothing says so.
    pub async fn can(&mut self, word: &str, channel: u32) -> Option<bool> {
        let make = self.make;
        let look = make
            .uses
            .get(word)?
            .iter()
            .find_map(|way| way.can.as_ref())?;
        let (outcome, says) = self.look(look, channel).await;
        match (outcome, &look.at) {
            (Outcome::Done, Some(_)) => says.as_ref().and_then(as_yes),
            (Outcome::Done, None) => Some(true),
            (Outcome::Absent | Outcome::Empty | Outcome::Failed, _) => Some(false),
            _ => None,
        }
    }

    /// Whether it is on now: `None` where nothing says so.
    pub async fn is_on(&mut self, word: &str, channel: u32) -> Option<bool> {
        let make = self.make;
        let look = make
            .uses
            .get(word)?
            .iter()
            .find_map(|way| way.state.as_ref())?;
        self.forget();
        let (_, says) = self.look(look, channel).await;
        says.as_ref().and_then(as_yes)
    }

    async fn look(&mut self, look: &Look, channel: u32) -> (Outcome, Option<Value>) {
        let heard = self.read(Ask::new(&look.request).on(channel)).await;
        let says = look
            .at
            .as_ref()
            .and_then(|path| Path::read(path).ok())
            .and_then(|path| heard.tree.text_at(&path));
        (heard.outcome, says)
    }
}

fn as_yes(value: &Value) -> Option<bool> {
    match said(value)?.to_ascii_lowercase().as_str() {
        "1" | "true" | "on" => Some(true),
        "0" | "false" | "off" => Some(false),
        _ => None,
    }
}

// ----------------------------------------------------------------- streams

/// Where a picture comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    /// On the device itself, at its RTSP port.
    Path(String),
    /// An address the device or a person named, without the login that stood
    /// in it. Whether that is still the same device is for the caller to see.
    Address { address: String, held_login: bool },
    /// A single picture by this request.
    Picture(Ask),
}

/// Where film is played back from.
#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub from: From,
    /// Another speed needs a new address; else it is asked of the stream.
    pub reopen: bool,
}

/// Takes the login out of an address: what stands before an `@`, and in the
/// query whatever is called for one.
pub fn without_login(text: &str) -> Option<(String, bool)> {
    let text = text.trim();
    let plain = text.len() <= MAX_ADDRESS
        && !text
            .chars()
            .any(|sign| sign.is_control() || sign.is_whitespace());
    let (scheme, rest) = text.split_once("://").filter(|_| plain)?;
    let scheme = scheme.to_ascii_lowercase();
    if !["rtsp", "rtsps", "http", "https"].contains(&scheme.as_str()) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    let (login, host) = match host.rsplit_once('@') {
        Some((_, host)) => (true, host),
        None => (false, host),
    };
    // A password with a `/`, `?` or `#` that nobody escaped ends the host too
    // early: `user:pa` is left as the host and the rest of the password stands
    // in the path. Such an address is none, rather than one that shows it.
    let port = match host.rsplit_once(']') {
        Some((_, after)) => after.strip_prefix(':'),
        None => host.split_once(':').map(|(_, port)| port),
    };
    let is_port = port.is_none_or(|port| port.parse::<u16>().is_ok());
    // An `@` that somebody escaped as well: no name of a host holds a `%`.
    let escaped = host.split(']').next_back().unwrap_or(host).contains('%');
    if host.is_empty() || !is_port || escaped || path.contains('@') {
        return None;
    }
    // One family of cameras wants the login inside the path. It cannot be taken
    // out there without spoiling the address, so the address is not taken.
    let inside = decoded(path.split('?').next().unwrap_or(path)).to_ascii_lowercase();
    if ["password=", "passwd=", "pwd="]
        .iter()
        .any(|name| inside.contains(name))
    {
        return None;
    }
    let path = path.split('#').next().unwrap_or(path);
    let (path, query) = match path.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path, None),
    };
    let mut held = login;
    let mut kept = Vec::new();
    for pair in query.into_iter().flat_map(|query| query.split('&')) {
        // Some devices divide by `;`. What stands behind one cannot be told from
        // the rest of a value, so an address with a login there is none.
        let text = decoded(pair).to_ascii_lowercase();
        let mut names = text
            .split(';')
            .map(|piece| piece.split('=').next().unwrap_or(piece).trim().to_string());
        let of_login = [
            "user",
            "username",
            "usr",
            "password",
            "passwd",
            "pass",
            "pwd",
            "auth",
            "authbasic",
            "login",
            "token",
        ];
        if names
            .next()
            .is_some_and(|name| of_login.contains(&name.as_str()))
        {
            held = true;
        } else if names.any(|name| of_login.contains(&name.as_str())) {
            return None;
        } else {
            kept.push(pair);
        }
    }
    let mut address = format!("{scheme}://{host}{path}");
    if !kept.is_empty() {
        address.push('?');
        address.push_str(&kept.join("&"));
    }
    Some((address, held))
}

fn no(what: &str, word: Word, why: impl Into<String>) -> Gap {
    Gap {
        what: what.to_string(),
        word,
        why: why.into(),
        optional: false,
    }
}

impl<D: Device> Visit<'_, D> {
    /// Where the picture of a stream comes from, by the first way from `after`
    /// on that this device knows. A way that gave an address at which nothing
    /// is opens the next: the caller asks again, with the number after it.
    pub async fn stream(
        &mut self,
        kind: &str,
        channel: u32,
        typed: Option<&str>,
        after: usize,
    ) -> Result<(usize, From), Gap> {
        let make = self.make;
        let mut gap = no(
            kind,
            Word::NotSupported,
            "this device type does not say how",
        );
        let ways = make.streams.get(kind).into_iter().flatten().enumerate();
        for (number, way) in ways.skip(after) {
            match self.from(way, channel, typed).await {
                Ok(from) => return Ok((number, from)),
                Err(why) => {
                    gap = why;
                    if !matches!(gap.word, Word::NotSupported | Word::NotAsked) {
                        break;
                    }
                }
            }
        }
        Err(gap)
    }

    async fn from(&mut self, way: &Stream, channel: u32, typed: Option<&str>) -> Result<From, Gap> {
        let make = self.make;
        if let Some(needs) = &way.needs {
            let target = Target {
                channel,
                ..Target::default()
            };
            let setting = self.setting(needs, target).await;
            if setting.ours.get("enabled") == Some(&Value::Bool(false)) {
                let why = format!("`{needs}` is off on this device");
                return Err(no(&way.place, Word::Refused, why));
            }
        }
        match &way.by {
            StreamBy::Address(template) => {
                if let Some([Piece::Hole { name: "typed", .. }]) = pieces(template).as_deref() {
                    let typed = typed.ok_or_else(|| {
                        no(&way.place, Word::NotAsked, "nobody typed an address for it")
                    })?;
                    let (address, held_login) = without_login(typed).ok_or_else(|| {
                        let why = "what was typed is no address, or one in which a login stands \
                                   where it cannot be taken out";
                        no(&way.place, Word::NotAsked, why)
                    })?;
                    return Ok(From::Address {
                        address,
                        held_login,
                    });
                }
                address(make, template, channel, None)
                    .map(From::Path)
                    .ok_or_else(|| no(&way.place, Word::NotAsked, "there is no such camera on it"))
            }
            StreamBy::Picture(request) => {
                let mut ask = Ask::new(request).on(channel);
                ask.values.extend(way.with.iter().cloned());
                Ok(From::Picture(ask))
            }
            StreamBy::Ask { request, at } => {
                let mut ask = Ask::new(request).on(channel);
                ask.values.extend(way.with.iter().cloned());
                let heard = self.read(ask).await;
                named(&way.place, &heard, at)
            }
            StreamBy::Standard(op) => {
                let standard = Standard {
                    ops: vec![op.clone()],
                    property: None,
                    target: Target {
                        channel,
                        ..Target::default()
                    },
                    args: way.with.iter().cloned().collect(),
                    login: true,
                };
                let heard = self.standard(standard, Purpose::Read).await;
                named(&way.place, &heard, "address")
            }
        }
    }

    /// Where film between two moments is played from. The zone of the device
    /// must be known where its addresses hold its own time.
    pub async fn playback(&mut self, channel: u32, span: &Span) -> Result<Film, Gap> {
        let make = self.make;
        let mut gap = no(
            "playback",
            Word::NotSupported,
            "this device type does not say how",
        );
        for way in make.streams.get("playback").into_iter().flatten() {
            let from = match &way.by {
                StreamBy::Address(template) => {
                    let format = way.format.as_deref().unwrap_or("epoch");
                    let write = |text: &str| {
                        let utc = text
                            .parse::<DateTime<Utc>>()
                            .ok()
                            .filter(|moment| time::is_usable(*moment))
                            .ok_or("that is no moment")?;
                        if format == "epoch" {
                            return Ok(utc.timestamp().to_string());
                        }
                        let moment = match way.clock {
                            Clock::Utc => utc.naive_utc(),
                            Clock::DeviceLocal => self
                                .zone
                                .and_then(|zone| zone.local(utc))
                                .ok_or("the device's own time zone is not known")?,
                        };
                        Ok::<String, &str>(time::written(moment, format))
                    };
                    write(&span.from)
                        .and_then(|from| Ok((from, write(&span.to)?)))
                        .and_then(|(from, to)| {
                            address(make, template, channel, Some((&from, &to)))
                                .ok_or("there is no such camera on it")
                        })
                        .map(From::Path)
                        .map_err(|why| no(&way.place, Word::NotAsked, why))
                }
                StreamBy::Standard(op) => {
                    let mut args: BTreeMap<String, Value> = way.with.iter().cloned().collect();
                    args.insert("from".into(), Value::from(span.from.as_str()));
                    args.insert("to".into(), Value::from(span.to.as_str()));
                    let standard = Standard {
                        ops: vec![op.clone()],
                        property: None,
                        target: Target {
                            channel,
                            ..Target::default()
                        },
                        args,
                        login: true,
                    };
                    let heard = self.standard(standard, Purpose::Read).await;
                    named(&way.place, &heard, "address")
                }
                _ => continue,
            };
            match from {
                Ok(from) => {
                    return Ok(Film {
                        from,
                        reopen: way.reopen,
                    });
                }
                Err(why) => gap = why,
            }
            if gap.word != Word::NotSupported {
                break;
            }
        }
        Err(gap)
    }
}

fn named(place: &str, heard: &Heard, at: &str) -> Result<From, Gap> {
    if heard.outcome != Outcome::Done {
        let why = heard.why.clone().unwrap_or_default();
        return Err(no(place, heard.word(), why));
    }
    let text = Path::read(at)
        .ok()
        .and_then(|path| heard.tree.text_at(&path))
        .as_ref()
        .and_then(said);
    let (address, held_login) = text
        .as_deref()
        .and_then(without_login)
        .ok_or_else(|| no(place, Word::Broken, "it named an address that is none"))?;
    Ok(From::Address {
        address,
        held_login,
    })
}
