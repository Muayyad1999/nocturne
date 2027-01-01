//! Settings: read, prepared and written.
//!
//! A setting is never sent as it was wanted. The document is read first, the
//! wanted fields are laid upon it, and what goes out is either only what
//! changes or the whole document as the device just told it, so that nothing
//! it has and we do not know is lost.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::answer::{Heard, Outcome};
use super::ask::{Device, Gap, Standard, Visit};
use super::field::{self, Put, Target};
use super::fill::{Ask, Hidden, Thing, address};
use super::spec::{By, Form, Language, Make, Step, Then, Together, Way};
use super::standard;
use super::tree::{Node, Path, What, said, xml_with};
use crate::camera::{self, Is, Property, Purpose, Word};

/// A property as the device has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub word: Word,
    pub why: Option<String>,
    /// Which way of the file answered: remembered, and named in a plan.
    pub way: Option<usize>,
    pub ours: Map<String, Value>,
    /// The ways before it, and what each of them said.
    pub gaps: Vec<Gap>,
}

/// What a write would do. Nothing was sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub way: usize,
    /// The requests and operations it would send, in their order, by name:
    /// what a person approves beside the two columns.
    pub sends: Vec<String>,
    pub before: Map<String, Value>,
    /// As the device will hold it, which is not always what was typed: a place
    /// on the picture falls on the maker's grid.
    pub after: Map<String, Value>,
    /// The device has it already, and nothing would be sent.
    pub already: bool,
    pub then: Then,
    pub clashes: Vec<String>,
    /// How near the value read back must be, in seconds, for a clock.
    pub within_s: Option<u32>,
}

/// How a write ended. Whether it holds is another question: read it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    /// `Done`: every request was answered with the maker's word for success.
    /// `Empty`: the device had it already and nothing was sent.
    pub outcome: Outcome,
    pub why: Option<String>,
    /// How many requests the device took before it ended.
    pub sent: usize,
    pub restart_needed: bool,
}

/// Steps that go together: two in a row on one document are one reading and
/// one writing, and the operations of the standard for one property are its
/// engine's.
enum Work<'m> {
    Doc(&'m str, Vec<&'m Step>),
    Request(&'m Step, &'m str),
    Standard(Vec<&'m Step>),
}

fn works(way: &Way) -> Vec<Work<'_>> {
    let mut works: Vec<Work<'_>> = Vec::new();
    for step in &way.steps {
        match (&step.by, works.last_mut()) {
            (By::Doc(doc), Some(Work::Doc(there, steps))) if doc == there => steps.push(step),
            (By::Doc(doc), _) => works.push(Work::Doc(doc, vec![step])),
            (By::Standard(_), Some(Work::Standard(steps))) => steps.push(step),
            (By::Standard(_), _) => works.push(Work::Standard(vec![step])),
            (By::Request { name, .. }, _) => works.push(Work::Request(step, name)),
            // No file with one of these in a setting loads.
            (By::Upload { .. }, _) => {}
        }
    }
    works
}

/// The fields of ours that a step can hold.
fn holds(step: &Step, name: &str) -> bool {
    step.keys.iter().any(|(key, field)| match field.form {
        Some(Form::PosixZone) => name == "offset_min",
        Some(Form::PosixSummer) => true,
        _ => key == name,
    })
}

/// A document with the wanted fields in it.
struct Edited {
    tree: Node,
    /// What changed, by the maker's own names, with what goes along.
    pairs: Vec<(String, String)>,
    edits: Vec<Put>,
    changed: bool,
    /// The steps of which something changed.
    touched: Vec<usize>,
}

impl<D: Device> Visit<'_, D> {
    /// Reads a property by the first way this device knows.
    pub async fn setting(&mut self, name: &str, target: Target) -> Setting {
        let make = self.make;
        let mut nothing = Setting {
            word: Word::NotSupported,
            why: Some("this device type does not say how".into()),
            way: None,
            ours: Map::new(),
            gaps: Vec::new(),
        };
        let (Some(property), Some(ways)) = (camera::property(name), make.settings.get(name)) else {
            return nothing;
        };
        for (number, way) in ways.iter().enumerate() {
            let (heard, ours) = self.way(way, property, target).await;
            if heard.outcome == Outcome::Done && !ours.is_empty() {
                nothing.word = Word::Value;
                nothing.why = None;
                nothing.way = Some(number);
                nothing.ours = ours;
                return nothing;
            }
            let (word, why) = match heard.outcome {
                // It has such a document, and none of these fields in it.
                Outcome::Done => (
                    Word::NotSupported,
                    "this device does not say anything about it".to_string(),
                ),
                _ => (heard.word(), heard.why.clone().unwrap_or_default()),
            };
            nothing.word = word;
            nothing.why = Some(why.clone());
            nothing.gaps.push(Gap {
                what: way.place.clone(),
                word,
                why,
                optional: false,
            });
            // After a refusal, an error or silence nothing else is tried.
            if !matches!(
                heard.outcome,
                Outcome::Done | Outcome::Absent | Outcome::NotAsked
            ) {
                break;
            }
        }
        nothing
    }

    async fn way(
        &mut self,
        way: &Way,
        property: &Property,
        target: Target,
    ) -> (Heard, Map<String, Value>) {
        let mut ours = Map::new();
        let mut last = Heard::of(Outcome::Absent, "this device type does not say how");
        for work in works(way) {
            let (heard, more) = match &work {
                Work::Doc(doc, steps) => {
                    let heard = self.document(doc, target, false).await;
                    let tree = self.make.without_secrets(&heard.tree);
                    let more = self.ours(&tree, steps, property, target);
                    (heard, more)
                }
                Work::Request(step, _) => self.answered(step, property, target).await,
                Work::Standard(steps) => {
                    let heard = self.standard_reading(steps, property, target).await;
                    let more = common(&heard, property);
                    (heard, more)
                }
            };
            if heard.outcome != Outcome::Done {
                return (heard, Map::new());
            }
            for (name, value) in more {
                ours.entry(name).or_insert(value);
            }
            last = heard;
        }
        (last, ours)
    }

    /// Asks for one of the maker's documents. `fresh`: not one that was read a
    /// moment ago, because it will be written back.
    async fn document(&mut self, doc: &str, target: Target, fresh: bool) -> Heard {
        let make = self.make;
        let Some((store, doc)) =
            make.api
                .store
                .as_ref()
                .zip(address(make, doc, target.channel, None))
        else {
            return Heard::of(Outcome::NotAsked, "there is no such camera on this device");
        };
        if fresh {
            self.forget();
        }
        self.read(Ask::new(&store.read).on(target.channel).with("doc", doc))
            .await
    }

    fn ours(
        &self,
        tree: &Node,
        steps: &[&Step],
        property: &Property,
        target: Target,
    ) -> Map<String, Value> {
        let mut ours = Map::new();
        for step in steps {
            let spot = self.spot(tree, target);
            let spot = match &step.pick {
                Some(pick) => spot.at_pick(pick),
                None => spot.at_base(step.base.as_deref()),
            };
            let Some(spot) = spot else { continue };
            for (name, value) in field::read_all(&step.keys, &spot, &|name| property.field(name)) {
                ours.entry(name).or_insert(value);
            }
        }
        ours
    }

    /// What reads back a request of its own: a reading that asks the same
    /// question says where its fields are; else they stand in the answer under
    /// the names by which they are sent.
    async fn answered(
        &mut self,
        step: &Step,
        property: &Property,
        target: Target,
    ) -> (Heard, Map<String, Value>) {
        let make = self.make;
        let By::Request {
            read: Some(read), ..
        } = &step.by
        else {
            return (Heard::default(), Map::new());
        };
        let mut ask = Ask::new(read).on(target.channel);
        (ask.set, ask.slot) = (target.set, target.slot);
        ask.values.extend(step.with.iter().cloned());
        let heard = self.read(ask).await;
        let tree = make.without_secrets(&heard.tree);
        let spot = self.spot(&tree, target);
        let same = make.reads.values().flatten().find(|reading| {
            matches!(&reading.asks, super::spec::Asks::Request(name) if name == read)
                && step.keys.keys().all(|name| reading.map.contains_key(name))
        });
        let map = same.map_or(&step.keys, |reading| &reading.map);
        let mut ours = field::read_all(map, &spot, &|name| property.field(name));
        ours.retain(|name, _| step.keys.contains_key(name));
        (heard, ours)
    }

    async fn standard_reading(
        &mut self,
        steps: &[&Step],
        property: &Property,
        target: Target,
    ) -> Heard {
        let mut ops: Vec<String> = Vec::new();
        for step in steps {
            let By::Standard(name) = &step.by else {
                continue;
            };
            let back = standard::operation(name).and_then(|operation| operation.reads_back);
            if let Some(back) = back.filter(|back| !ops.iter().any(|there| there == back)) {
                ops.push(back.to_string());
            }
        }
        self.standard(
            Standard {
                ops,
                property: Some(property.name.to_string()),
                target,
                args: BTreeMap::new(),
                login: true,
            },
            Purpose::Read,
        )
        .await
    }

    /// Says what a write would send and what would be different afterwards.
    /// `way` is the one that answered, where it is known. An error is a
    /// sentence for the person who asked.
    pub async fn prepare(
        &mut self,
        name: &str,
        target: Target,
        want: &Map<String, Value>,
        way: Option<usize>,
    ) -> Result<Prepared, String> {
        let make = self.make;
        let property =
            camera::property(name).ok_or_else(|| format!("there is no setting `{name}`"))?;
        let ways = make
            .settings
            .get(name)
            .ok_or_else(|| format!("{} does not say how {name} is set", make.name))?;
        is_wanted(property, want)?;
        let number = match way {
            Some(number) => number,
            None => {
                let now = self.setting(name, target).await;
                now.way
                    .ok_or_else(|| now.why.unwrap_or_else(|| "it cannot be read".into()))?
            }
        };
        let way = ways
            .get(number)
            .ok_or("this device type has no such way any more")?;
        let holds_all = |wanted: &str| {
            way.steps
                .iter()
                .any(|step| matches!(step.by, By::Standard(_)) || holds(step, wanted))
        };
        if let Some(missing) = want.keys().find(|wanted| !holds_all(wanted)) {
            return Err(format!("this device has no `{missing}` here"));
        }

        let mut prepared = Prepared {
            way: number,
            sends: Vec::new(),
            before: Map::new(),
            after: Map::new(),
            already: true,
            then: Then::default(),
            clashes: Vec::new(),
            within_s: None,
        };
        for work in works(way) {
            self.prepare_work(&work, property, target, want, &mut prepared)
                .await?;
        }
        if prepared.before.is_empty() {
            return Err("it cannot be read, so it is not written".into());
        }
        if let Some(limits) = way.steps.iter().find_map(|step| step.limits.as_deref()) {
            self.within(limits, name, target, &prepared, want).await?;
        }
        Ok(prepared)
    }

    async fn prepare_work(
        &mut self,
        work: &Work<'_>,
        property: &Property,
        target: Target,
        want: &Map<String, Value>,
        prepared: &mut Prepared,
    ) -> Result<(), String> {
        let make = self.make;
        let (before, after, steps, sends): (_, _, Vec<&Step>, Vec<String>) = match work {
            Work::Doc(doc, steps) => {
                let heard = self.document(doc, target, false).await;
                let heard = done(heard)?;
                let edited = self.edited(&heard, steps, target, want)?;
                // Two columns for a person, so nothing secret in either.
                let shown =
                    |tree: &Node| self.ours(&make.without_secrets(tree), steps, property, target);
                let (before, after) = (shown(&heard.tree), shown(&edited.tree));
                let touched = edited.touched.iter().map(|n| steps[*n]).collect();
                let sends = match (&make.api.store, edited.changed) {
                    (Some(store), true) => vec![format!(
                        "{} {}",
                        store.write,
                        address(make, doc, target.channel, None).unwrap_or_default()
                    )],
                    _ => Vec::new(),
                };
                (before, after, touched, sends)
            }
            Work::Request(step, request) => {
                let (heard, before) = self.answered(step, property, target).await;
                done(heard)?;
                let mut after = before.clone();
                after.extend(
                    want.iter()
                        .map(|(name, value)| (name.clone(), value.clone())),
                );
                // Whether it can be written at all shows here and not later.
                self.arguments(step, target, want)?;
                let sends = match after == before {
                    true => Vec::new(),
                    false => vec![(*request).to_string()],
                };
                (before, after, vec![*step], sends)
            }
            Work::Standard(steps) => {
                let heard = self.standard_reading(steps, property, target).await;
                let heard = done(heard)?;
                let before = common(&heard, property);
                let mut after = before.clone();
                after.extend(
                    want.iter()
                        .map(|(name, value)| (name.clone(), value.clone())),
                );
                let sends = match after == before {
                    true => Vec::new(),
                    false => steps
                        .iter()
                        .filter_map(|step| match &step.by {
                            By::Standard(name) => Some(format!("ONVIF {name}")),
                            _ => None,
                        })
                        .collect(),
                };
                (before, after, steps.clone(), sends)
            }
        };
        prepared.before.extend(before);
        prepared.after.extend(after);
        if sends.is_empty() {
            return Ok(());
        }
        prepared.already = false;
        prepared.sends.extend(sends);
        for step in steps {
            let then = &mut prepared.then;
            then.cuts_off |= step.then.cuts_off;
            then.cuts_off_streams |= step.then.cuts_off_streams;
            then.needs_restart |= step.then.needs_restart;
            then.may_restart |= step.then.may_restart;
            then.breaks_streams |= step.then.breaks_streams;
            then.answer_may_be_lost |= step.then.answer_may_be_lost;
            prepared.clashes.extend(step.clashes.clone());
            prepared.within_s = prepared.within_s.or(step.within_s);
        }
        Ok(())
    }

    /// Lays what is wanted upon a document that was just read.
    fn edited(
        &self,
        heard: &Heard,
        steps: &[&Step],
        target: Target,
        want: &Map<String, Value>,
    ) -> Result<Edited, String> {
        let mut edited = Edited {
            tree: heard.tree.clone(),
            pairs: Vec::new(),
            edits: Vec::new(),
            changed: false,
            touched: Vec::new(),
        };
        for (number, step) in steps.iter().enumerate() {
            let concerned = step.keys.is_empty() || want.keys().any(|name| holds(step, name));
            if !concerned {
                continue;
            }
            // Each step sees what the one before it changed: two halves of one
            // text may be two steps.
            let tree = edited.tree.clone();
            let spot = self.spot(&tree, target);
            let spot = match &step.pick {
                Some(pick) => spot.at_pick(pick),
                None => spot.at_base(step.base.as_deref()),
            }
            .ok_or("this device has no such entry, and none is made from here")?;
            let puts = field::write_all(&step.keys, &spot, want)
                .map_err(|(name, why)| format!("{name}: {why}"))?;
            let mut changes: Vec<Put> = Vec::new();
            let mut changed: Vec<&String> = Vec::new();
            for (name, puts) in &puts {
                let new: Vec<Put> = puts
                    .iter()
                    .filter(|put| !is_there(&tree, put))
                    .cloned()
                    .collect();
                if !new.is_empty() {
                    changed.push(name);
                    changes.extend(new);
                }
            }
            // What the file wants sent beside them. It goes also where the
            // device did not send it: that it is taken is what the maker's
            // text says, and not what an answer shows.
            let mut beside: Vec<Put> = Vec::new();
            for (name, value) in &step.with {
                let path = spot.path(name).ok_or("the file names no place")?;
                let put = match spot.root.text_at(&path) {
                    Some(old) => Put::One(path, field::as_there(&old, value.clone())),
                    None => Put::More(path, value.clone()),
                };
                if matches!(put, Put::One(..)) && !is_there(&tree, &put) {
                    changes.push(put);
                } else {
                    beside.push(put);
                }
            }
            if changes.is_empty() {
                continue;
            }
            let together: Vec<&String> = match &step.together {
                Together::Apart => Vec::new(),
                Together::All => step.keys.keys().collect(),
                Together::These(names) if changed.iter().any(|name| names.contains(name)) => {
                    names.iter().collect()
                }
                Together::These(_) => Vec::new(),
            };
            for field in together.into_iter().filter_map(|name| step.keys.get(name)) {
                for path in field::places(field, &spot, &step.keys) {
                    let sent = changes.iter().any(|put| path_of(put) == &path);
                    if let Some(value) = spot.root.text_at(&path).filter(|_| !sent) {
                        beside.push(Put::One(path, value));
                    }
                }
            }
            edited.changed = true;
            edited.touched.push(number);
            for put in changes.into_iter().chain(beside) {
                if !apply(&mut edited.tree, &put) {
                    return Err("this device did not send this field, so it is not written".into());
                }
                if let Put::One(path, value) | Put::More(path, value) = &put {
                    let name = path.to_string();
                    edited.pairs.retain(|(there, _)| *there != name);
                    edited.pairs.push((name, as_text(value)));
                }
                edited.edits.push(put);
            }
        }
        Ok(edited)
    }

    /// The request that writes a document, or nothing when it is so already.
    fn writing(
        &self,
        doc: &str,
        heard: &Heard,
        edited: Edited,
        target: Target,
    ) -> Result<Option<Ask>, String> {
        let make = self.make;
        if !edited.changed {
            return Ok(None);
        }
        let store = make.api.store.as_ref().ok_or("no way to write it")?;
        let doc = address(make, doc, target.channel, None).ok_or("there is no such camera")?;
        let mut ask = Ask::new(&store.write).on(target.channel).with("doc", doc);
        if !store.whole {
            ask.pairs = Hidden(edited.pairs);
            return Ok(Some(ask));
        }
        ask.thing = Some(match (make.api.dialect.answers, &heard.text) {
            (Language::Xml, Some(text)) => {
                let changes: Option<Vec<(Path, String)>> = edited
                    .edits
                    .into_iter()
                    .map(|put| match put {
                        Put::One(path, value) => Some((path, as_text(&value))),
                        _ => None,
                    })
                    .collect();
                // The last word for a place wins, as in the tree.
                let changes = changes.map(|mut changes| {
                    changes.reverse();
                    let mut seen: Vec<Path> = Vec::new();
                    changes.retain(|(path, _)| {
                        let new = !seen.contains(path);
                        seen.push(path.clone());
                        new
                    });
                    changes
                });
                let text = changes
                    .and_then(|changes| xml_with(text, &heard.tree, &changes))
                    .ok_or("this document cannot be written back as it came")?;
                Thing::Xml(text)
            }
            _ => Thing::Json(edited.tree.as_json()),
        });
        Ok(Some(ask))
    }

    /// The values of a request of its own.
    fn arguments(
        &self,
        step: &Step,
        target: Target,
        want: &Map<String, Value>,
    ) -> Result<Ask, String> {
        let By::Request { name, .. } = &step.by else {
            return Err("no request".into());
        };
        let mut ask = Ask::new(name).on(target.channel);
        (ask.set, ask.slot) = (target.set, target.slot);
        ask.values.extend(step.with.iter().cloned());
        for (ours, field) in &step.keys {
            let Some(wanted) = want.get(ours) else {
                continue;
            };
            let [path] = field.at.paths()[..] else {
                return Err(format!("{ours}: is not one value of this request"));
            };
            let value = field::write_one(field, wanted, None, self.zone)
                .map_err(|why| format!("{ours}: {why}"))?;
            ask.values.insert(path.to_string(), value);
        }
        Ok(ask)
    }

    /// Writes a property by the way that was approved, and by no other. Ends
    /// at the first request that is not answered with success; what is unsure
    /// is never sent a second time.
    pub async fn write(
        &mut self,
        name: &str,
        target: Target,
        want: &Map<String, Value>,
        way: usize,
    ) -> Written {
        let mut written = self.send(name, target, want, way).await;
        // "Nothing was sent" and "it does not have it" are said of a device
        // that is as it was. After the first of two requests it is not.
        if written.sent > 0 && written.outcome != Outcome::Done {
            let why = written.why.take().unwrap_or_default();
            if matches!(
                written.outcome,
                Outcome::NotAsked | Outcome::Absent | Outcome::Empty
            ) {
                written.outcome = Outcome::Failed;
            }
            written.why = Some(format!("a part of it is written, and then: {why}"));
        }
        written
    }

    async fn send(
        &mut self,
        name: &str,
        target: Target,
        want: &Map<String, Value>,
        way: usize,
    ) -> Written {
        let make = self.make;
        let mut written = Written {
            outcome: Outcome::Empty,
            why: None,
            sent: 0,
            restart_needed: false,
        };
        let refused = |mut written: Written, why: String| {
            written.outcome = Outcome::NotAsked;
            written.why = Some(why);
            written
        };
        let (Some(property), Some(way)) = (
            camera::property(name),
            make.settings.get(name).and_then(|ways| ways.get(way)),
        ) else {
            return refused(written, "this device type has no such way any more".into());
        };
        if let Err(why) = is_wanted(property, want) {
            return refused(written, why);
        }
        for work in works(way) {
            let (heard, restart) = match &work {
                Work::Doc(doc, steps) => {
                    let heard = self.document(doc, target, true).await;
                    if heard.outcome != Outcome::Done {
                        written.outcome = heard.outcome;
                        written.why = heard.why;
                        return written;
                    }
                    let asked = self
                        .edited(&heard, steps, target, want)
                        .and_then(|edited| self.writing(doc, &heard, edited, target));
                    let ask = match asked {
                        Ok(Some(ask)) => ask,
                        Ok(None) => continue,
                        Err(why) => return refused(written, why),
                    };
                    let restart = steps.iter().any(|step| step.then.needs_restart);
                    (self.order(ask).await, restart)
                }
                Work::Request(step, _) => {
                    let ask = match self.arguments(step, target, want) {
                        Ok(ask) => ask,
                        Err(why) => return refused(written, why),
                    };
                    (self.order(ask).await, step.then.needs_restart)
                }
                Work::Standard(steps) => {
                    let mut args: BTreeMap<String, Value> = steps
                        .iter()
                        .flat_map(|step| step.with.iter().cloned())
                        .collect();
                    args.extend(
                        want.iter()
                            .map(|(name, value)| (name.clone(), value.clone())),
                    );
                    let ops = steps
                        .iter()
                        .filter_map(|step| match &step.by {
                            By::Standard(name) => Some(name.clone()),
                            _ => None,
                        })
                        .collect();
                    let standard = Standard {
                        ops,
                        property: Some(name.to_string()),
                        target,
                        args,
                        login: true,
                    };
                    let heard = self.standard(standard, Purpose::Change).await;
                    self.forget();
                    (heard, steps.iter().any(|step| step.then.needs_restart))
                }
            };
            written.outcome = match heard.outcome {
                Outcome::Done => Outcome::Done,
                // Sent, and nothing came back that says what became of it.
                Outcome::Silent | Outcome::Broken | Outcome::Empty => Outcome::Unknown,
                other => other,
            };
            written.restart_needed |= heard.restart_needed || restart;
            if heard.outcome != Outcome::Done {
                written.why = heard.why;
                return written;
            }
            written.sent += 1;
        }
        written
    }

    pub(super) async fn order(&mut self, ask: Ask) -> Heard {
        self.forget();
        self.ask(super::ask::Question::Ours(ask), Purpose::Change)
            .await
    }

    /// Holds what would be set against what this device says it can.
    async fn within(
        &mut self,
        topic: &str,
        property: &str,
        target: Target,
        prepared: &Prepared,
        want: &Map<String, Value>,
    ) -> Result<(), String> {
        let stream = property.rsplit('.').next().unwrap_or(property);
        let reading = self.topic(topic, target, None).await;
        let Some(row) = reading
            .rows
            .iter()
            .find(|row| row.get("stream").and_then(Value::as_str) == Some(stream))
        else {
            // It did not say what it can: the device itself refuses.
            return Ok(());
        };
        let list = |name: &str| {
            row.get(name)
                .and_then(Value::as_array)
                .filter(|list| !list.is_empty())
                .map(|list| list.iter().filter_map(said).collect::<Vec<String>>())
        };
        if let (Some(codec), Some(codecs)) = (want.get("codec").and_then(said), list("codecs"))
            && !codecs.contains(&codec)
        {
            return Err(format!("codec: this device has {}", codecs.join(", ")));
        }
        if (want.contains_key("width") || want.contains_key("height"))
            && let Some(sizes) = list("sizes")
        {
            let side = |name: &str| prepared.after.get(name).and_then(said).unwrap_or_default();
            let size = format!("{}x{}", side("width"), side("height"));
            if !sizes.contains(&size) {
                return Err(format!("{size}: this device has {}", sizes.join(", ")));
            }
        }
        if let (Some(fps), Some(most)) = (
            want.get("fps").and_then(Value::as_f64),
            row.get("fps_max").and_then(Value::as_f64),
        ) && fps > most
        {
            return Err(format!("fps: this device gives at most {most}"));
        }
        let end = |name: &str| row.get("kbps")?.get(name)?.as_f64();
        if let (Some(kbps), Some(low), Some(high)) = (
            want.get("kbps").and_then(Value::as_f64),
            end("min"),
            end("max"),
        ) && !(low..=high).contains(&kbps)
        {
            return Err(format!("kbps: this device takes {low} to {high}"));
        }
        Ok(())
    }
}

fn is_wanted(property: &Property, want: &Map<String, Value>) -> Result<(), String> {
    if want.is_empty() {
        return Err("nothing is wanted".into());
    }
    for (name, value) in want {
        let is: Is = property
            .field(name)
            .ok_or_else(|| format!("{} has no `{name}`", property.name))?;
        field::fits(is, value).map_err(|why| format!("{name}: {why}"))?;
    }
    Ok(())
}

fn done(heard: Heard) -> Result<Heard, String> {
    match heard.outcome {
        Outcome::Done => Ok(heard),
        _ => Err(heard
            .why
            .unwrap_or_else(|| "it cannot be read, so it is not written".into())),
    }
}

fn common(heard: &Heard, property: &Property) -> Map<String, Value> {
    match heard.tree.as_json() {
        Value::Object(mut map) => {
            map.retain(|name, value| property.field(name).is_some() && !value.is_null());
            map
        }
        _ => Map::new(),
    }
}

/// A value as it is sent: what a person typed goes as it was typed.
fn as_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => said(other).unwrap_or_default(),
    }
}

fn path_of(put: &Put) -> &Path {
    match put {
        Put::One(path, _) | Put::More(path, _) | Put::List(path, _) => path,
    }
}

/// Whether the device has this already.
fn is_there(tree: &Node, put: &Put) -> bool {
    match put {
        Put::One(path, value) => tree
            .text_at(path)
            .is_some_and(|old| as_text(&old) == as_text(value)),
        Put::More(..) => false,
        Put::List(path, entries) => {
            let Some(What::List(list)) = tree.find(path).map(|node| &node.what) else {
                return false;
            };
            // Only what would be written is compared: a device may say more
            // about a piece than it takes.
            list.len() == entries.len()
                && list.values().zip(entries).all(|(there, entry)| {
                    let Value::Object(entry) = entry else {
                        return false;
                    };
                    entry.iter().all(|(name, value)| {
                        Path::read(name)
                            .ok()
                            .and_then(|path| there.text_at(&path))
                            .is_some_and(|old| as_text(&old) == as_text(value))
                    })
                })
        }
    }
}

fn apply(tree: &mut Node, put: &Put) -> bool {
    match put {
        Put::One(path, value) => tree.put(path, value.clone()),
        Put::More(path, value) => tree.add(path, value.clone()) || tree.append(path, value.clone()),
        Put::List(path, entries) => {
            if tree.list_mut(path).is_none() {
                tree.add(path, Value::Array(Vec::new()));
            }
            let Some(list) = tree.list_mut(path) else {
                return false;
            };
            *list = (0..)
                .zip(entries)
                .map(|(number, entry)| (number, Node::from_json(entry)))
                .collect();
            true
        }
    }
}

impl Make {
    /// The way a plan names by its number, for its place in the file.
    pub fn way_of(&self, property: &str, way: usize) -> Option<&Way> {
        self.settings.get(property)?.get(way)
    }
}
