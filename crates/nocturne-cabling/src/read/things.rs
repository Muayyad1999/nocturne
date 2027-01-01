//! A row about a thing: which one it is, and what of the row is new to it.

use std::collections::HashMap;

use crate::ident::{By, Found, Known, Miss, Names, Ref, RefKind, Wanted, find, fold, same_name};
use crate::model::{
    At, Body, CountedFrom, Dates, Face, Frame, Gear, GearKind, Nowhere, PlaceKind, Row,
};
use crate::op::{GearOp, Op, PutGear, Said, SaveGear, Set};
use crate::range;
use crate::rules::{Code, clean_name, clean_note};

use super::asks::{NEW, NONE, YES};
use super::cell::{Mac, macs, number, one_line, sockets, unit, whole};
use super::lexicon::{Sense, kind_by_name, senses, thing_kind};
use super::places::{Got, Spot};
use super::profile::yes_no;
use super::reader::{Beside, Item, Reader, Work, free_thing};
use super::role::{Plain, Role};
use super::types::{FieldKind, Free, Holder, Question, text};

/// A thing that is there, or one the list makes, by its `tmp`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Who {
    There(Ref),
    New(String),
}

impl Who {
    pub fn said(&self) -> Said {
        match self {
            Who::There(of) => of.into(),
            Who::New(tmp) => format!("tmp:{tmp}").into(),
        }
    }

    fn holder(&self) -> Holder {
        match self {
            Who::There(of) => Holder::There(of.clone()),
            Who::New(tmp) => Holder::New(tmp.clone()),
        }
    }
}

/// A thing that a row of the list makes.
#[derive(Clone, Debug)]
pub(super) struct One {
    pub name: String,
    pub n: u32,
    pub line: usize,
    pub place: Option<Spot>,
}

/// What the list itself has said so far.
#[derive(Default)]
pub(super) struct Made {
    /// By `tmp`.
    pub things: HashMap<String, One>,
    /// By folded name.
    pub called: HashMap<String, Vec<String>>,
    /// Things as they are once the rows before this one are written.
    gear: HashMap<Who, Gear>,
    place: HashMap<Who, Spot>,
}

impl Made {
    pub fn add(&mut self, tmp: &str, one: One) {
        for key in fold(&one.name).keys() {
            self.called
                .entry(key.to_owned())
                .or_default()
                .push(tmp.to_owned());
        }
        self.things.insert(tmp.to_owned(), one);
    }
}

/// A row with the things it is about, before anything is written of them: a
/// row above can name what a row below makes.
pub(super) struct Ready {
    pub work: Work,
    pub place: Got<Spot>,
    pub who: Vec<(String, Who)>,
}

impl Reader<'_> {
    /// Which things a row is about.
    pub fn who_of(&mut self, mut work: Work, line: usize) -> Ready {
        let place = self.place_of(&mut work);
        if place == Got::Waits {
            work.waits = true;
        }
        let spot = match &place {
            Got::Is(spot) => Some(spot.clone()),
            _ => None,
        };
        let name = work.first(Plain::Name).cloned();
        let names = match &name {
            Some(item) => self.names_in(&mut work, item),
            None => Vec::new(),
        };
        let mut who = Vec::new();
        if names.is_empty() {
            match self.firmly(&mut work) {
                Some((of, _, _)) => who.push((self.near.name(&of), Who::There(of))),
                None if name.is_some() => {}
                None if work.items.is_empty() => {}
                None => work.stop(
                    Code::NoName,
                    "It has no name, and nothing else says which thing it is.",
                ),
            }
        }
        let several = names.len() > 1;
        for name in names {
            let cell = work.first(Plain::Name).map_or(0, |item| item.cell);
            match self.which(&mut work, cell, &name, spot.as_ref(), several) {
                Got::Is(Who::There(of)) => {
                    if !several {
                        work.means(cell, self.near.name(&of), Some(of.clone()));
                    }
                    who.push((name, Who::There(of)));
                }
                Got::Is(Who::New(_)) | Got::Nothing => {
                    if let Some(new) = self.make(&mut work, cell, &name, spot.as_ref(), line) {
                        who.push((name, new));
                    }
                }
                Got::Waits => work.waits = true,
                Got::Not(why) => {
                    work.wrong(cell, why.clone());
                    work.stop(Code::WrongValue, why);
                }
            }
        }
        Ready { work, place, who }
    }

    /// The names in a cell: one, a range in brackets, or several of them.
    fn names_in(&mut self, work: &mut Work, item: &Item) -> Vec<String> {
        let whole = one_line(&item.text);
        let is_known = |text: &str| {
            fold(text).keys().any(|key| {
                self.near
                    .called(key)
                    .iter()
                    .any(|known| known.of.is(RefKind::Gear))
            })
        };
        if is_known(&whole) {
            return vec![whole];
        }
        let parts: Vec<&str> = item
            .text
            .split([',', ';', '\n'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        let are_names = parts.len() > 1
            && parts.iter().all(|part| {
                is_known(part)
                    || part.split_whitespace().count() <= 2
                        && part.chars().any(|ch| ch.is_numeric())
            });
        let parts = if are_names {
            parts
        } else {
            vec![whole.as_str()]
        };
        let mut names = Vec::new();
        for part in parts {
            match range::names(part) {
                Ok(made) => names.extend(made),
                Err(why) => {
                    work.wrong(item.cell, format!("“{part}”: {why}."));
                    work.stop(Code::Range, format!("“{part}”: {why}."));
                    return Vec::new();
                }
            }
        }
        names
    }

    /// By what belongs to one thing and to no other: its code, its serial
    /// number. With the cell that said so.
    fn firmly(&self, work: &mut Work) -> Option<(Ref, By, usize)> {
        for (plain, by) in [
            (Plain::Code, By::Code),
            (Plain::Serial, By::Serial),
            (Plain::Asset, By::Asset),
            (Plain::Mac, By::Mac),
            (Plain::Address, By::Address),
        ] {
            for item in work.all(plain) {
                let texts = match by {
                    By::Mac => match macs(&item.text) {
                        Mac::Are(all) => all,
                        Mac::LostZeros(one) => vec![one],
                        _ => Vec::new(),
                    },
                    By::Address => vec![without_length(&item.text).to_owned()],
                    _ => vec![one_line(&item.text)],
                };
                for text in texts {
                    let mut found: Vec<Ref> = Vec::new();
                    for key in fold(&text).keys() {
                        for known in self.near.called(key) {
                            if known.by == by
                                && known.of.is(RefKind::Gear)
                                && self.near.lab(&known.of) == self.lab
                                && !found.contains(&known.of)
                            {
                                found.push(known.of);
                            }
                        }
                    }
                    // Two with one address say nothing.
                    if let [one] = found.as_slice() {
                        return Some((one.clone(), by, item.cell));
                    }
                }
            }
        }
        None
    }

    pub fn wanted<'w>(&'w self, near: Option<&'w Ref>) -> Wanted<'w> {
        Wanted::of(&[RefKind::Gear])
            .near(near)
            .in_lab(self.lab.as_deref())
    }

    fn which(
        &mut self,
        work: &mut Work,
        cell: usize,
        name: &str,
        place: Option<&Spot>,
        several: bool,
    ) -> Got<Who> {
        let firm = if several { None } else { self.firmly(work) };
        let near = match place {
            Some(Spot::There(of)) => Some(of.clone()),
            _ => None,
        };
        let found = find(self.near, name, self.wanted(near.as_ref()));
        let key = fold(name).key;
        let column = work.cells.get(cell).map(|cell| cell.column);
        match (found, firm) {
            (Ok(found), Some((of, by, _))) if found.of != of && by != By::Address => {
                let ask = format!("who:{key}:{of}");
                let records = self.around.records;
                let answer =
                    self.asks.ask(self.near, &ask, work.n, || {
                        Question::new(format!(
                        "“{name}” is one thing, and the {} beside it belongs to another. Which is \
                         meant?",
                        by_words(by)
                    ))
                    .about(name, column)
                    .or_in(
                        found.of.to_string(),
                        records.name(&found.of),
                        records.line(&found.of),
                    )
                    .or_in(of.to_string(), records.name(&of), records.line(&of))
                    });
                work.asked(Some(cell), &ask);
                there(answer)
            }
            (Ok(found), _) => self.here_or_another(work, cell, name, found, place),
            (Err(Miss::Nothing { .. } | Miss::Several { .. }), Some((of, _, _))) => {
                Got::Is(Who::There(of))
            }
            (Err(Miss::Several { among, .. }), None) => {
                self.one_of(work, cell, name, &among, place)
            }
            (Err(Miss::Nothing { near, .. }), None) => {
                let near: Vec<Ref> = near
                    .into_iter()
                    .map(|known| known.of)
                    .filter(|of| self.near.lab(of) == self.lab)
                    .collect();
                // What the list itself calls so is no slip.
                if near.is_empty() {
                    return Got::Nothing;
                }
                self.nearly(work, cell, name, &near)
            }
            (Err(Miss::Not(why)), _) => Got::Not(format!("“{name}”: {why}.")),
            (Err(Miss::NoPort { .. } | Miss::SeveralPorts { .. }), _) => Got::Nothing,
        }
    }

    /// The only one of that name stands somewhere else. A switch of the
    /// inventory is that switch; of two boxes called "Switch 1" each may be
    /// its own.
    fn here_or_another(
        &mut self,
        work: &mut Work,
        cell: usize,
        name: &str,
        found: Found,
        place: Option<&Spot>,
    ) -> Got<Who> {
        let records = self.around.records;
        let is_of_the_inventory = records.device(&found.of).is_some();
        let (Some(place), Some(at)) = (place, records.inside(&found.of)) else {
            return Got::Is(Who::There(found.of));
        };
        let at = Spot::There(at);
        let same_building = self.book.up(&at).contains(place)
            || self.book.up(place).contains(&at)
            || self.building(&at).is_some() && self.building(&at) == self.building(place);
        if is_of_the_inventory || same_building {
            return Got::Is(Who::There(found.of));
        }
        let ask = format!("same:{}:{}", fold(name).key, self.book.path(place));
        let column = work.cells.get(cell).map(|cell| cell.column);
        let (here, there_is) = (self.book.name(place), self.book.name(&at));
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            Question::new(format!(
                "There is a “{name}” in {there_is} already. Is this the same, or another one in \
                 {here}?"
            ))
            .about(name, column)
            .or_in(found.of.to_string(), "The same", records.line(&found.of))
            .or(NEW, format!("Another one, in {here}"))
        });
        work.asked(Some(cell), &ask);
        there(answer)
    }

    fn building(&self, spot: &Spot) -> Option<Spot> {
        self.book
            .up(spot)
            .into_iter()
            .find(|spot| self.book.kind(spot) == Some(PlaceKind::Building))
    }

    fn one_of(
        &mut self,
        work: &mut Work,
        cell: usize,
        name: &str,
        among: &[Known],
        place: Option<&Spot>,
    ) -> Got<Who> {
        let ask = format!(
            "thing:{}:{}",
            fold(name).key,
            place.map(|place| self.book.path(place)).unwrap_or_default()
        );
        let column = work.cells.get(cell).map(|cell| cell.column);
        let records = self.around.records;
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            let question = Question::new(format!(
                "There are {} things called “{name}”. Which is meant?",
                among.len()
            ))
            .about(name, column);
            free_thing(
                among
                    .iter()
                    .take(8)
                    .fold(question, |question, known| {
                        question.or_in(
                            known.of.to_string(),
                            records.name(&known.of),
                            records.line(&known.of),
                        )
                    })
                    .or(NEW, "Another one"),
            )
        });
        work.asked(Some(cell), &ask);
        self.answered(answer)
    }

    fn nearly(&mut self, work: &mut Work, cell: usize, name: &str, near: &[Ref]) -> Got<Who> {
        let ask = format!("thing:{}", fold(name).key);
        let column = work.cells.get(cell).map(|cell| cell.column);
        let records = self.around.records;
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            let names: Vec<String> = near.iter().map(|of| records.name(of)).collect();
            let question = Question::new(format!(
                "Nothing is called “{name}”. Is it {}?",
                names.join(" or ")
            ))
            .about(name, column);
            free_thing(
                near.iter()
                    .fold(question, |question, of| {
                        question.or_in(of.to_string(), records.name(of), records.line(of))
                    })
                    .or(NEW, format!("A new thing, “{name}”")),
            )
        });
        work.asked(Some(cell), &ask);
        self.answered(answer)
    }

    /// An answer that is a thing, `new`, or another name for it.
    fn answered(&self, answer: Option<String>) -> Got<Who> {
        match answer
            .as_deref()
            .and_then(|answer| answer.strip_prefix('='))
        {
            Some(other) => match find(self.near, other, self.wanted(None)) {
                Ok(found) => Got::Is(Who::There(found.of)),
                Err(_) => Got::Waits,
            },
            None => there(answer),
        }
    }

    /// A thing that is not there yet.
    fn make(
        &mut self,
        work: &mut Work,
        cell: usize,
        name: &str,
        place: Option<&Spot>,
        line: usize,
    ) -> Option<Who> {
        let before = self
            .made
            .called
            .get(&fold(name).key)
            .into_iter()
            .flatten()
            .find(|tmp| {
                let one = &self.made.things[*tmp];
                one.place.as_ref() == place
            })
            .cloned();
        if let Some(tmp) = before {
            let first = self.made.things[&tmp].clone();
            if self.grid.lines[first.line].cells == self.grid.lines[line].cells && first.n != work.n
            {
                work.say.push(format!("Stands in row {} already", first.n));
                return Some(Who::New(tmp));
            }
            let ask = "twice".to_owned();
            let column = work.cells.get(cell).map(|cell| cell.column);
            let answer = self.asks.ask(self.near, &ask, work.n, || {
                Question::new(
                    "Some names stand in several rows for the same place. Is that one thing, or \
                     are there several of that name?",
                )
                .about(name, column)
                .or("one", "One thing, and the rows say more about it")
                .or("several", "Several things with one name")
            });
            work.asked(Some(cell), &ask);
            match answer.as_deref() {
                None => {
                    work.waits = true;
                    return None;
                }
                Some("one") => {
                    work.names.push(tmp.clone());
                    return Some(Who::New(tmp));
                }
                Some(_) => {}
            }
        }
        let tmp = format!("g{}", self.made.things.len() + 1);
        self.made.add(
            &tmp,
            One {
                name: name.to_owned(),
                n: work.n,
                line,
                place: place.cloned(),
            },
        );
        work.new = true;
        Some(Who::New(tmp))
    }

    /// What of a row is new to its things, as operations.
    pub fn things(&mut self, ready: Ready) -> Work {
        let Ready {
            mut work,
            place,
            who,
        } = ready;
        if let Got::Not(why) = &place {
            work.stop(Code::NotFound, why.clone());
        }
        let several = who.len() > 1;
        for (name, who) in &who {
            self.thing(&mut work, name, who, &place, several);
        }
        if let [(_, one)] = who.as_slice() {
            self.hold(&mut work, &one.holder());
        } else if !work.secrets.is_empty() {
            for (_, cell, _) in std::mem::take(&mut work.secrets) {
                work.wrong(cell, "Of which of these things is it the password?");
            }
        }
        work
    }

    fn gear_now(&self, who: &Who) -> (Gear, bool) {
        if let Some(gear) = self.made.gear.get(who) {
            return (gear.clone(), true);
        }
        let gear = match who {
            Who::There(of) => {
                self.near
                    .row(of)
                    .and_then(|row: std::sync::Arc<Row>| match &row.body {
                        Body::Gear(gear) => Some(gear.clone()),
                        _ => None,
                    })
            }
            Who::New(_) => None,
        };
        (gear.unwrap_or_default(), false)
    }

    fn thing(&mut self, work: &mut Work, name: &str, who: &Who, place: &Got<Spot>, several: bool) {
        let (now, again) = self.gear_now(who);
        let device = match who {
            Who::There(of) => self.around.records.device(of),
            Who::New(_) => None,
        };
        let is_new = matches!(who, Who::New(_)) && !again;
        let mut set = Set::new();
        if is_new {
            match clean_name("its name", name) {
                Ok(name) => set = set.with("name", name),
                Err(problem) => {
                    work.stop(problem.code, problem.text);
                    return;
                }
            }
        } else if let Some(item) = work.first(Plain::Name).cloned().filter(|_| !several) {
            let called = match who {
                Who::There(of) => self.near.name(of),
                Who::New(tmp) => self.made.things[tmp].name.clone(),
            };
            // `sw-b2.example.com` is SW-B2 with where it lives.
            let host = name.split('.').next().unwrap_or_default();
            let is_called = same_name(&called, name)
                || same_name(&called, host) && !host.is_empty()
                || now
                    .rec
                    .aliases
                    .iter()
                    .any(|alias| same_name(&alias.name, name));
            if !is_called {
                if device.is_some() {
                    // Its name is the inventory's.
                    work.cells[item.cell].there = Some(called);
                } else if self.beside(work, &item, Beside::Other(called)) {
                    set = set.with("name", name);
                }
            }
        }
        let locked = |field: Option<&String>| device.is_some() && field.is_some();
        // --- what it is
        let kind = self.kind_of(work, name, who, &now, is_new);
        if let Some(kind) = kind {
            set = set.with("kind", kind.word());
        }
        // --- plain texts
        let model = device
            .as_ref()
            .and_then(|device| device.model.as_ref())
            .or(now.model.as_ref())
            .cloned();
        if let Some((item, said)) = model_of(work) {
            let beside = match &model {
                None => Beside::Empty,
                Some(there) if holds(there, &said) => Beside::Same,
                Some(there) => Beside::Other(there.clone()),
            };
            let is_locked = locked(device.as_ref().and_then(|device| device.model.as_ref()));
            if self.beside_locked(work, &item, beside, is_locked) {
                set = set.with("model", said);
            }
        }
        if !several {
            let serial = device
                .as_ref()
                .and_then(|device| device.serial.as_ref())
                .or(now.serial.as_ref())
                .cloned();
            let is_locked = locked(device.as_ref().and_then(|device| device.serial.as_ref()));
            set = self.a_text(work, set, Plain::Serial, "serial", serial, is_locked);
            set = self.a_text(work, set, Plain::Asset, "asset", now.asset.clone(), false);
            set = self.a_text(work, set, Plain::Code, "code", now.rec.code.clone(), false);
            set = self.macs(work, set, &now);
            if let (Some(item), Some(device)) = (work.first(Plain::Address).cloned(), &device)
                && let Some(address) = &device.address
                && !address.eq_ignore_ascii_case(without_length(&item.text))
            {
                work.cells[item.cell].there = Some(address.clone());
            }
        }
        set = self.notes(work, set, now.rec.notes.as_deref());
        set = self.aliases(
            work,
            set,
            now.rec.aliases.iter().map(|alias| alias.name.as_str()),
        );
        set = self.ports(work, set, who, &now, device.is_some());
        for (plain, field, now) in [
            (Plain::Budget, "budget_w", now.budget_w),
            (Plain::Needs, "needs_w", now.needs_w),
        ] {
            set = self.watts(work, set, plain, field, now);
        }
        let dates = now.dates.clone().unwrap_or_default();
        set = self.dates(work, set, &dates);
        set = self.uses(work, set, now.use_for.as_deref());
        set = self.owner(work, set, now.rec.owner.as_ref());
        set = self.own_fields(work, set, &now.rec.fields);

        // --- where it is
        let mut to = None;
        let was = match who {
            Who::There(of) => self
                .made
                .place
                .get(who)
                .cloned()
                .or_else(|| self.near.inside(of).map(Spot::There)),
            Who::New(_) => self.made.place.get(who).cloned(),
        };
        let mut stays = was.clone();
        if let Got::Is(spot) = place {
            let beside = match (&was, now.nowhere) {
                (Some(was), _) if was == spot || self.book.up(was).contains(spot) => Beside::Same,
                (Some(was), _) => Beside::Other(self.book.path(was)),
                (None, Some(nowhere)) => Beside::Other(has_no_place(nowhere).into()),
                (None, None) => Beside::Empty,
            };
            let item = where_item(work);
            let write = match (item, beside) {
                (Some(item), beside) => self.beside(work, &item, beside),
                // Only a heading over several rows, or the page itself, said
                // where: it fills what is empty.
                (None, beside) => {
                    beside == Beside::Empty
                        || matches!(beside, Beside::Other(_)) && self.choices.take.all
                }
            };
            if write {
                to = Some(spot.clone());
                stays = Some(spot.clone());
            }
        }
        let at = self.exactly(work, stays.as_ref(), &now, to.is_some(), several);
        if let Some(spot) = &to {
            work.needs(self.book.needs(spot));
            self.made.place.insert(who.clone(), spot.clone());
        }
        self.write(work, who, &now, set, to.as_ref(), at, is_new);
        if !several || who_hangs_alone(work) {
            self.hangs_on(work, who);
        }
    }

    #[allow(clippy::too_many_arguments)] // all of one thing
    fn write(
        &mut self,
        work: &mut Work,
        who: &Who,
        now: &Gear,
        set: Set,
        to: Option<&Spot>,
        at: Option<At>,
        is_new: bool,
    ) {
        // What a row after this one finds.
        let mut plain = set.clone();
        plain.0.remove("owner");
        if let Some(at) = &at {
            plain = plain.with("at", serde_json::to_value(at).unwrap_or_default());
        }
        if !plain.is_empty() {
            let mut base = now.clone();
            if plain.get("at").is_some() {
                base.at = None;
            }
            if let Ok(next) = plain.onto::<Gear>(&base) {
                self.made.gear.insert(who.clone(), next);
            }
        } else if is_new {
            self.made.gear.insert(who.clone(), now.clone());
        }
        let mut says: Vec<String> = Vec::new();
        if let Some(spot) = to {
            let name = self.book.name(spot);
            says.push(if is_new {
                format!("in {name}")
            } else {
                format!("goes to {name}")
            });
        }
        let at = at.map(|at| serde_json::to_value(at).unwrap_or_default());
        if !is_new {
            says.extend(
                set.0
                    .keys()
                    .map(|field| format!("writes {}", field_in_words(field))),
            );
            if at.is_some() && to.is_none() {
                says.push("writes where exactly".into());
            }
        }
        if set.is_empty() && !is_new {
            if let Some(spot) = to {
                work.ops.push(Op::Gear(GearOp::Put(PutGear {
                    of: who.said(),
                    rev: None,
                    place: Some(self.book.said(spot)),
                    at,
                    nowhere: None,
                })));
            } else if at.is_some() {
                work.ops
                    .push(save(who, false, Set::new().with_some("at", at)));
            }
        } else {
            let set = set
                .with_some("place", to.map(|spot| self.book.said(spot).0))
                .with_some("at", at);
            work.ops.push(save(who, is_new, set));
        }
        if is_new {
            let label = self
                .made
                .gear
                .get(who)
                .map_or(GearKind::Unknown, |gear| gear.kind)
                .label();
            says.insert(0, format!("New {label}"));
            work.say.push(says.join(" "));
        } else {
            work.say.extend(says);
        }
    }

    /// The kind to be written, where one is to be.
    fn kind_of(
        &mut self,
        work: &mut Work,
        name: &str,
        who: &Who,
        now: &Gear,
        is_new: bool,
    ) -> Option<GearKind> {
        let there = match who {
            Who::There(of) => self.around.records.kind(of),
            Who::New(_) => now.kind,
        };
        let item = work.first(Plain::Kind).cloned();
        let said = match &item {
            Some(item) => self.kind_said(work, item),
            None => None,
        };
        if let (Some(kind), Some(item)) = (said, &item) {
            let beside = match there {
                GearKind::Unknown => Beside::Empty,
                // "Switch" is what one also calls a box nobody can read.
                there if there == kind || is_a_switch(there) && is_a_switch(kind) => Beside::Same,
                there => Beside::Other(there.label().into()),
            };
            return self.beside(work, item, beside).then_some(kind);
        }
        if there != GearKind::Unknown {
            return None;
        }
        let guessed = self
            .choices
            .kind
            .or(self.columns.kind)
            .or_else(|| super::columns::kind_of_title(&self.layout.titles))
            .or_else(|| kind_by_name(name))
            .or_else(|| work.text(Plain::Model).and_then(thing_kind));
        if guessed == Some(GearKind::Switch) && is_new && self.choices.kind.is_none() {
            return self.which_switch(work);
        }
        if guessed.is_some() || !is_new {
            return guessed.filter(|_| is_new || self.choices.kind.is_some());
        }
        // A box with a number of ports that the inventory does not have is a
        // switch nobody can ask.
        let has_ports = [Plain::Ports, Plain::PortsPoe, Plain::PortsCopper]
            .into_iter()
            .any(|plain| work.first(plain).is_some());
        let taken = if has_ports {
            GearKind::UnmanagedSwitch
        } else {
            GearKind::Unknown
        };
        let ask = if has_ports { "kind:ports" } else { "kind" };
        let answer = self.asks.ask(self.near, ask, work.n, || {
            usual_kinds(Question::new(if has_ports {
                "The new things with a number of ports: what are they?"
            } else {
                "Nothing says what the new things are. What are they?"
            }))
            .or(word(GearKind::Unknown), "It is not known")
            .taken(word(taken))
        });
        work.asked(None, ask);
        answer
            .as_deref()
            .and_then(kind_in)
            .filter(|kind| *kind != GearKind::Unknown)
    }

    /// Switches that the inventory does not have are mostly those nobody can
    /// ask. Only a person knows, so it is asked; what is taken until then is
    /// true of both.
    fn which_switch(&mut self, work: &mut Work) -> Option<GearKind> {
        let ask = "kind:switch";
        let answer = self.asks.ask(self.near, ask, work.n, || {
            Question::new("The new switches are not in the inventory. What are they?")
                .or(word(GearKind::Switch), "Switches, nothing more is known")
                .or(
                    word(GearKind::UnmanagedSwitch),
                    "Unmanaged switches, which nobody can ask",
                )
                .taken(word(GearKind::Switch))
        });
        work.asked(None, ask);
        answer.as_deref().and_then(kind_in)
    }

    fn kind_said(&mut self, work: &mut Work, item: &Item) -> Option<GearKind> {
        let heading = self.columns.all[item.column as usize]
            .heading
            .as_deref()
            .unwrap_or_default();
        // *Managed*: yes, no.
        if let Some(yes) = yes_no(&item.text).filter(|_| senses(heading).has(Sense::Managed)) {
            let kind = if yes {
                GearKind::Switch
            } else {
                GearKind::UnmanagedSwitch
            };
            work.means(item.cell, kind.label(), None);
            return Some(kind);
        }
        if let Some(kind) = thing_kind(&item.text) {
            if fold(kind.label()).key != fold(&item.text).key {
                work.means(item.cell, kind.label(), None);
            }
            return Some(kind);
        }
        let said = one_line(&item.text);
        let ask = format!("kind:{}", fold(&said).key);
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            usual_kinds(
                Question::new(format!("What is a “{said}”?")).about(&said, Some(item.column)),
            )
            .or(word(GearKind::Unknown), "Leave it open")
            .taken(word(GearKind::Unknown))
        });
        work.asked(Some(item.cell), &ask);
        answer
            .as_deref()
            .and_then(kind_in)
            .filter(|kind| *kind != GearKind::Unknown)
            .inspect(|kind| work.means(item.cell, kind.label(), None))
    }

    /// The same, where the inventory has the last word.
    fn beside_locked(
        &mut self,
        work: &mut Work,
        item: &Item,
        beside: Beside,
        is_locked: bool,
    ) -> bool {
        match beside {
            Beside::Other(there) if is_locked => {
                work.cells[item.cell].there = Some(there);
                false
            }
            beside => self.beside(work, item, beside),
        }
    }

    pub fn a_text(
        &mut self,
        work: &mut Work,
        set: Set,
        plain: Plain,
        field: &str,
        now: Option<String>,
        is_locked: bool,
    ) -> Set {
        let Some(item) = work.first(plain).cloned() else {
            return set;
        };
        let said = match clean_name(plain.label(), &item.text) {
            Ok(said) if !said.is_empty() => said,
            Ok(_) => return set,
            Err(problem) => {
                work.wrong(item.cell, problem.text);
                return set;
            }
        };
        if matches!(plain, Plain::Serial | Plain::Asset | Plain::Code)
            && macs(&said) == Mac::Rounded
        {
            work.wrong(
                item.cell,
                "The spreadsheet rounded this number; its last digits are lost.",
            );
            return set;
        }
        let beside = match now.filter(|now| !now.is_empty()) {
            None => Beside::Empty,
            Some(now) if same_name(&now, &said) => Beside::Same,
            Some(now) => Beside::Other(now),
        };
        if self.beside_locked(work, &item, beside, is_locked) {
            set.with(field, said)
        } else {
            set
        }
    }

    fn macs(&mut self, work: &mut Work, set: Set, now: &Gear) -> Set {
        let mut all = now.macs.clone();
        for item in work.all(Plain::Mac) {
            let found = match macs(&item.text) {
                Mac::Are(found) => found,
                Mac::LostZeros(one) => {
                    let ask = "zeros".to_owned();
                    let answer = self.asks.ask(self.near, &ask, work.n, || {
                        Question::new(
                            "Some MAC addresses have less than twelve digits: a spreadsheet took \
                             them for numbers and dropped the zeros in front. Put them back?",
                        )
                        .or(YES, "Yes")
                        .or(NONE, "No, leave these addresses out")
                        .taken(YES)
                        .at(Some(item.column))
                    });
                    work.asked(Some(item.cell), &ask);
                    if answer.as_deref() != Some(YES) {
                        continue;
                    }
                    vec![one]
                }
                Mac::Rounded => {
                    work.wrong(
                        item.cell,
                        "The spreadsheet rounded this address; its last digits are lost. Write it \
                         with colons.",
                    );
                    continue;
                }
                Mac::No => {
                    work.wrong(item.cell, "This is no MAC address.");
                    continue;
                }
            };
            work.means(item.cell, found.join(", "), None);
            for mac in found {
                if !all.contains(&mac) {
                    all.push(mac);
                }
            }
        }
        if all.len() == now.macs.len() {
            return set;
        }
        set.with("macs", all)
    }

    /// All columns of remarks in one note, those behind the first with what
    /// stands over them.
    pub fn notes(&mut self, work: &mut Work, set: Set, now: Option<&str>) -> Set {
        let items = work.all(Plain::Notes);
        let Some(first) = items.first().cloned() else {
            return set;
        };
        let mut lines: Vec<String> = Vec::new();
        for (at, item) in items.iter().enumerate() {
            let said = item.text.trim();
            let heading = self.columns.all[item.column as usize].heading.as_deref();
            lines.push(match heading.filter(|_| at > 0) {
                Some(heading) => format!("{heading}: {said}"),
                None => said.to_owned(),
            });
        }
        let note = match clean_note("the note", &lines.join("\n")) {
            Ok(note) if !note.is_empty() => note,
            Ok(_) => return set,
            Err(problem) => {
                work.wrong(first.cell, problem.text);
                return set;
            }
        };
        let plain = |text: &str| one_line(text).to_lowercase();
        let beside = match now.filter(|now| !now.trim().is_empty()) {
            None => Beside::Empty,
            Some(now) if plain(now).contains(&plain(&note)) => Beside::Same,
            Some(now) => Beside::Other(now.to_owned()),
        };
        if self.beside(work, &first, beside) {
            set.with("notes", note)
        } else {
            set
        }
    }

    /// Further names are added; nobody loses one.
    pub fn aliases<'n>(
        &mut self,
        work: &mut Work,
        set: Set,
        now: impl Iterator<Item = &'n str>,
    ) -> Set {
        let items = work.all(Plain::Aliases);
        if items.is_empty() {
            return set;
        }
        let mut all: Vec<String> = now.map(str::to_owned).collect();
        let before = all.len();
        for item in items {
            for name in item.text.split([',', ';', '\n']) {
                let name = match clean_name("another name", name) {
                    Ok(name) if !name.is_empty() => name,
                    Ok(_) => continue,
                    Err(problem) => {
                        work.wrong(item.cell, problem.text);
                        continue;
                    }
                };
                if !all.iter().any(|other| same_name(other, &name)) {
                    all.push(name);
                }
            }
        }
        if all.len() == before {
            return set;
        }
        set.with("aliases", all)
    }

    fn ports(&mut self, work: &mut Work, set: Set, who: &Who, now: &Gear, is_device: bool) -> Set {
        let Some((item, said)) = ports_said(work) else {
            return set;
        };
        if let Some(there) = &now.ports {
            let beside = if *there == said {
                Beside::Same
            } else {
                Beside::Other(there.clone())
            };
            return if self.beside(work, &item, beside) {
                set.with("ports", said)
            } else {
                set
            };
        }
        // What was read from the device itself needs nobody to count it.
        if is_device
            && let Who::There(of) = who
            && let crate::ident::Ports::Listed(all) = self.near.ports(of)
        {
            let count = all.iter().filter(|port| !port.is_virtual).count();
            let counted = crate::ident::Sockets::parse(&said).map(|sockets| sockets.total());
            if counted != u32::try_from(count).ok() {
                work.cells[item.cell].there = Some(format!("{count} were read from it"));
            }
            return set;
        }
        if item.text.trim() != said {
            work.means(item.cell, said.as_str(), None);
        }
        set.with("ports", said)
    }

    fn watts(
        &mut self,
        work: &mut Work,
        set: Set,
        plain: Plain,
        field: &str,
        now: Option<f64>,
    ) -> Set {
        let Some(item) = work.first(plain).cloned() else {
            return set;
        };
        let Some((watts, _)) = number(&item.text)
            .filter(|(_, rest)| matches!(fold(rest).key.as_str(), "" | "w" | "watt" | "watts"))
        else {
            work.wrong(item.cell, "This is no number of watts.");
            return set;
        };
        let beside = match now {
            None => Beside::Empty,
            Some(now) if (now - watts).abs() < 0.05 => Beside::Same,
            Some(now) => Beside::Other(format!("{now} W")),
        };
        if self.beside(work, &item, beside) {
            set.with(field, watts)
        } else {
            set
        }
    }

    fn dates(&mut self, work: &mut Work, set: Set, now: &Dates) -> Set {
        let mut dates = serde_json::Map::new();
        for (plain, field, now) in [
            (Plain::Bought, "bought", now.bought),
            (Plain::Warranty, "warranty", now.warranty),
        ] {
            let Some(item) = work.first(plain).cloned() else {
                continue;
            };
            let Some(day) = self.day(work, &item) else {
                continue;
            };
            let beside = match now {
                None => Beside::Empty,
                Some(now) if (now - day).abs() < 86_400_000 => Beside::Same,
                Some(_) => Beside::Other("another date".into()),
            };
            if self.beside(work, &item, beside) {
                dates.insert(field.into(), day.into());
            }
        }
        if dates.is_empty() {
            set
        } else {
            set.with("dates", dates)
        }
    }

    pub fn uses(&mut self, work: &mut Work, set: Set, now: Option<&str>) -> Set {
        let Some(item) = work.first(Plain::Use).cloned() else {
            return set;
        };
        let said = one_line(&item.text);
        let uses = self.around.uses;
        let known = uses
            .iter()
            .find(|(id, name)| same_name(id, &said) || same_name(name, &said));
        let id = match known {
            Some((id, _)) => id.clone(),
            None => {
                let ask = format!("use:{}", fold(&said).key);
                let answer = self.asks.ask(self.near, &ask, work.n, || {
                    uses.iter()
                        .fold(
                            Question::new(format!("What is “{said}” for?"))
                                .about(&said, Some(item.column)),
                            |question, (id, name)| question.or(format!("use:{id}"), name.clone()),
                        )
                        .or(NONE, "Leave it out")
                        .taken(NONE)
                });
                work.asked(Some(item.cell), &ask);
                match answer
                    .as_deref()
                    .and_then(|answer| answer.strip_prefix("use:"))
                {
                    Some(id) => id.to_owned(),
                    None => return set,
                }
            }
        };
        let name = |id: &str| {
            uses.iter()
                .find(|(other, _)| other == id)
                .map_or_else(|| id.to_owned(), |(_, name)| name.clone())
        };
        let beside = match now {
            None => Beside::Empty,
            Some(now) if now == id => Beside::Same,
            Some(now) => Beside::Other(name(now)),
        };
        if self.beside(work, &item, beside) {
            set.with("use", id)
        } else {
            set
        }
    }

    pub fn owner(&mut self, work: &mut Work, set: Set, now: Option<&Ref>) -> Set {
        let Some(item) = work.first(Plain::Owner).cloned() else {
            return set;
        };
        match self.person_beside(work, &item, now, None) {
            Some(of) => set.with("owner", of),
            None => set,
        }
    }

    /// A person of a row beside the one that is written there.
    pub fn person_beside(
        &mut self,
        work: &mut Work,
        item: &Item,
        now: Option<&Ref>,
        phone: Option<&str>,
    ) -> Option<String> {
        let now_name = now.map(|now| self.near.name(now));
        if now_name
            .as_deref()
            .is_some_and(|now| same_name(now, &item.text))
        {
            return None;
        }
        // Whoever stays is asked nothing about the one that does not come.
        if let Some(there) = now_name.filter(|_| !self.choices.take.takes(work.n, item.column)) {
            work.cells[item.cell].there = Some(there);
            return None;
        }
        match self.person(work, item, phone) {
            Got::Is(of) => {
                if let Some(now) = now {
                    if now.as_str() == of {
                        return None;
                    }
                    let there = self.near.name(now);
                    self.beside(work, item, Beside::Other(there));
                }
                Some(of)
            }
            Got::Waits => {
                work.waits = true;
                None
            }
            Got::Nothing | Got::Not(_) => None,
        }
    }

    /// Columns that are fields of one's own.
    pub fn own_fields(&mut self, work: &mut Work, set: Set, now: &crate::model::Fields) -> Set {
        let items: Vec<Item> = work
            .items
            .iter()
            .filter(|item| matches!(item.role, Role::Field(_)))
            .cloned()
            .collect();
        let mut fields = serde_json::Map::new();
        for item in items {
            let Role::Field(key) = &item.role else {
                continue;
            };
            let Some(field) = self.around.fields.iter().find(|field| field.key == *key) else {
                work.wrong(item.cell, "There is no such field of your own any more.");
                continue;
            };
            let said = one_line(&item.text);
            let value = match field.kind {
                FieldKind::Text | FieldKind::Address | FieldKind::Person => {
                    match clean_name(&field.name, &said) {
                        Ok(said) => text(said),
                        Err(problem) => {
                            work.wrong(item.cell, problem.text);
                            continue;
                        }
                    }
                }
                FieldKind::Number => match number(&said).filter(|(_, rest)| rest.is_empty()) {
                    Some((number, _)) => number.into(),
                    None => {
                        work.wrong(item.cell, format!("“{}” wants a number.", field.name));
                        continue;
                    }
                },
                FieldKind::Date => match self.day(work, &item) {
                    Some(day) => day.into(),
                    None => continue,
                },
                FieldKind::Choice => {
                    let choice = field
                        .choices
                        .iter()
                        .find(|choice| same_name(choice, &said))
                        .cloned();
                    match choice {
                        Some(choice) => text(choice),
                        None => {
                            work.wrong(
                                item.cell,
                                format!(
                                    "“{}” wants one of {}.",
                                    field.name,
                                    field.choices.join(", ")
                                ),
                            );
                            continue;
                        }
                    }
                }
            };
            let beside = match now.get(key).filter(|now| !now.is_null()) {
                None => Beside::Empty,
                Some(now) if *now == value => Beside::Same,
                Some(serde_json::Value::String(now)) => {
                    if same_name(now, &said) {
                        Beside::Same
                    } else {
                        Beside::Other(now.clone())
                    }
                }
                Some(now) => match (now.as_f64(), value.as_f64()) {
                    (Some(one), Some(other)) if (one - other).abs() < f64::EPSILON => Beside::Same,
                    _ if field.kind == FieldKind::Date => Beside::Other("another date".into()),
                    _ => Beside::Other(now.to_string()),
                },
            };
            if self.beside(work, &item, beside) {
                fields.insert(key.clone(), value);
            }
        }
        if fields.is_empty() {
            set
        } else {
            set.with("fields", fields)
        }
    }

    /// Where exactly: in which units, or in words.
    fn exactly(
        &mut self,
        work: &mut Work,
        place: Option<&Spot>,
        now: &Gear,
        moves: bool,
        several: bool,
    ) -> Option<At> {
        let now_at = now.at.as_ref().filter(|_| !moves);
        if let Some(item) = work.first(Plain::Unit).cloned() {
            if several {
                work.wrong(item.cell, "Several things cannot stand in one unit.");
                return None;
            }
            let Some((from, to)) = unit(&item.text) else {
                work.wrong(item.cell, "This is no unit of a rack.");
                return None;
            };
            let height = work
                .first(Plain::Height)
                .and_then(|item| super::line::height(&item.text).or_else(|| whole(&item.text)));
            let Some(rack) = place.filter(|place| self.book.kind(place) == Some(PlaceKind::Rack))
            else {
                work.wrong(item.cell, "In which rack? A unit needs its rack.");
                return None;
            };
            let at = match self.in_units(rack, from, to, height) {
                Ok(at) => at,
                Err(why) => {
                    work.wrong(item.cell, why);
                    return None;
                }
            };
            let beside = match now_at {
                None => Beside::Empty,
                Some(now) if *now == at => Beside::Same,
                Some(_) => Beside::Other("other units".into()),
            };
            return self.beside(work, &item, beside).then_some(at);
        }
        let item = work.first(Plain::Spot).cloned()?;
        let spot = match clean_name("where exactly", &item.text) {
            Ok(spot) if !spot.is_empty() => spot,
            _ => return None,
        };
        if place.is_none() {
            work.wrong(item.cell, "At which place? Nothing in the row says it.");
            return None;
        }
        let beside = match now_at {
            None => Beside::Empty,
            Some(At::Spot { spot: now }) if same_name(now, &spot) => Beside::Same,
            Some(At::Spot { spot: now }) => Beside::Other(now.clone()),
            Some(_) => Beside::Other("something else".into()),
        };
        self.beside(work, &item, beside)
            .then_some(At::Spot { spot })
    }

    /// Units as the rails count them, in half units from the bottom.
    pub fn in_units(
        &self,
        rack: &Spot,
        from: u32,
        to: u32,
        height: Option<u32>,
    ) -> Result<At, String> {
        let frame: Option<Frame> = match rack {
            Spot::There(of) => self
                .near
                .row(of)
                .and_then(|row| row.place().and_then(|place| place.frame.clone())),
            Spot::New(_) => None,
        };
        let first = frame.as_ref().and_then(|frame| frame.first).unwrap_or(1);
        let counted_down = frame
            .as_ref()
            .is_some_and(|frame| frame.from == CountedFrom::Top);
        // `U12` with a height of 2 is 12 and 13, upward from the number.
        let units = (to - from + 1).max(height.unwrap_or(1));
        let low = if counted_down {
            let all = frame.as_ref().map_or(0, |frame| frame.units);
            (first + all).checked_sub(from + units)
        } else {
            from.checked_sub(first)
        };
        let Some(low) = low else {
            return Err(format!(
                "There is no unit {from} in {}.",
                self.book.name(rack)
            ));
        };
        if let Some(frame) = &frame
            && low + units > frame.units
        {
            return Err(format!(
                "{} has {} units.",
                self.book.name(rack),
                frame.units
            ));
        }
        Ok(At::Units {
            u: low * 2,
            h: units * 2,
            face: Face::Front,
            half: None,
            third: None,
            depth: None,
        })
    }
}

pub(super) fn save(who: &Who, is_new: bool, set: Set) -> Op {
    Op::Gear(GearOp::Save(SaveGear {
        of: (!is_new).then(|| who.said()),
        tmp: match who {
            Who::New(tmp) if is_new => Some(tmp.clone()),
            _ => None,
        },
        rev: None,
        set,
    }))
}

fn there(answer: Option<String>) -> Got<Who> {
    match answer.as_deref() {
        None => Got::Waits,
        Some(answer) => match Ref::parse(answer) {
            Some(of) => Got::Is(Who::There(of)),
            None => Got::Nothing,
        },
    }
}

/// Only what several things can share: a cable ends at one of them.
fn who_hangs_alone(work: &mut Work) -> bool {
    if let Some(item) = work.first(Plain::HangsOn).cloned()
        && work.first(Plain::HangsOnPort).is_some()
    {
        work.wrong(item.cell, "Several things cannot hang on one port.");
        return false;
    }
    true
}

/// The cell that says most exactly where the thing is.
fn where_item(work: &Work) -> Option<Item> {
    [
        Plain::Rack,
        Plain::Closet,
        Plain::Room,
        Plain::Place,
        Plain::Floor,
        Plain::Building,
        Plain::Site,
    ]
    .into_iter()
    .find_map(|plain| work.items.iter().rfind(|item| item.role.is(plain)))
    .cloned()
}

fn model_of(work: &Work) -> Option<(Item, String)> {
    let maker = work.first(Plain::Maker);
    let model = work.first(Plain::Model);
    let item = model.or(maker)?.clone();
    let clean = |item: Option<&Item>| item.map(|item| one_line(&item.text));
    let said = match (clean(maker), clean(model)) {
        (Some(maker), Some(model)) if !holds(&model, &maker) => format!("{maker} {model}"),
        (_, Some(model)) => model,
        (Some(maker), None) => maker,
        (None, None) => return None,
    };
    Some((item, said.chars().take(200).collect()))
}

/// Whether one text has the other in it, however it is spelled.
fn holds(whole: &str, part: &str) -> bool {
    let (whole, part) = (fold(whole).key, fold(part).key);
    !part.is_empty() && whole.contains(&part) || part.contains(&whole) && !whole.is_empty()
}

/// How many ports, out of the one column or the three.
fn ports_said(work: &mut Work) -> Option<(Item, String)> {
    let counted = |work: &mut Work, plain: Plain| -> Option<(Item, u32)> {
        let item = work.first(plain)?.clone();
        let count = whole(&item.text).or_else(|| number(&item.text).map(|(count, _)| count as u32));
        if count.is_none() && yes_no(&item.text).is_none() {
            work.wrong(item.cell, "This is no number of ports.");
        }
        Some((item, count?))
    };
    let all = work.first(Plain::Ports).cloned();
    let poe = work.first(Plain::PortsPoe).cloned();
    let has_power = poe.as_ref().and_then(|item| yes_no(&item.text));
    let with_power = match has_power {
        Some(_) => None,
        None => counted(work, Plain::PortsPoe),
    };
    let copper = counted(work, Plain::PortsCopper).filter(|(_, count)| *count > 0);
    let modules = counted(work, Plain::PortsSfp).filter(|(_, count)| *count > 0);
    let mut groups: Vec<String> = Vec::new();
    let item = all
        .clone()
        .or_else(|| with_power.clone().map(|(item, _)| item))
        .or_else(|| copper.clone().map(|(item, _)| item))
        .or_else(|| modules.clone().map(|(item, _)| item))?;
    if let Some(all) = &all {
        let Some(said) = sockets(&all.text).filter(|_| all.text.trim() != "0") else {
            work.wrong(all.cell, "This does not say how many ports it has.");
            return None;
        };
        let Some(total) = whole(&said) else {
            // `24p+2s` says all of it.
            return Some((item, said));
        };
        let sfp = modules.as_ref().map_or(0, |(_, count)| *count);
        let powered = with_power.as_ref().map(|(_, count)| *count);
        match (has_power, powered) {
            (Some(true), _) => groups.push(format!("{total}p")),
            (Some(false), _) => groups.push(format!("{total}c")),
            (None, Some(powered)) if powered >= total => groups.push(format!("{total}p")),
            (None, Some(0)) => groups.push(format!("{total}c")),
            (None, Some(powered)) => {
                groups.push(format!("{powered}p"));
                // 24 with power of 26 and 2 for modules: the rest are those.
                if total - powered != sfp {
                    groups.push(format!("{}c", total - powered));
                }
            }
            (None, None) => groups.push(total.to_string()),
        }
        if sfp > 0 {
            groups.push(format!("{sfp}s"));
        }
    } else {
        for (count, letter) in [(&with_power, 'p'), (&copper, 'c'), (&modules, 's')] {
            if let Some((_, count)) = count.as_ref().filter(|(_, count)| *count > 0) {
                groups.push(format!("{count}{letter}"));
            }
        }
    }
    let said = groups.join("+");
    let sockets = crate::ident::Sockets::parse(&said)?;
    Some((item, sockets.to_string()))
}

pub(super) fn without_length(address: &str) -> &str {
    let address = address.trim();
    address
        .split_once('/')
        .map_or(address, |(address, _)| address)
}

fn is_a_switch(kind: GearKind) -> bool {
    matches!(kind, GearKind::Switch | GearKind::UnmanagedSwitch)
}

fn has_no_place(nowhere: Nowhere) -> &'static str {
    match nowhere {
        Nowhere::Virtual => "It is virtual and has no place",
        Nowhere::Cloud => "It is in the cloud and has no place",
        Nowhere::Moves => "It moves about and has no place",
    }
}

fn by_words(by: By) -> &'static str {
    match by {
        By::Code => "code",
        By::Serial => "serial number",
        By::Asset => "asset number",
        By::Mac => "MAC address",
        _ => "address",
    }
}

fn field_in_words(field: &str) -> &str {
    match field {
        "kind" => "what it is",
        "macs" => "its MAC address",
        "aliases" => "another name",
        "budget_w" | "needs_w" => "its power",
        "use" => "what it is for",
        "fields" => "your own fields",
        "serial" => "its serial number",
        "asset" => "its asset number",
        other => other,
    }
}

pub(super) fn word(kind: GearKind) -> String {
    format!("kind:{}", kind.word())
}

pub(super) fn kind_in(answer: &str) -> Option<GearKind> {
    GearKind::from_word(answer.strip_prefix("kind:")?)
}

fn usual_kinds(question: Question) -> Question {
    [
        GearKind::UnmanagedSwitch,
        GearKind::Switch,
        GearKind::Camera,
        GearKind::AccessPoint,
        GearKind::Recorder,
        GearKind::Phone,
        GearKind::Panel,
    ]
    .into_iter()
    .fold(question, |question, kind| {
        question.or(word(kind), kind.label())
    })
    .free(Free::Kind)
}
