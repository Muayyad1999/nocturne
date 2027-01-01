//! Rows about places, racks and people.

use std::collections::HashMap;

use crate::ident::{Names, Ref, RefKind, Wanted, find, fold, same_name};
use crate::model::{Access, Body, Contact, Frame, FrameForm, Place, PlaceKind};
use crate::op::{ContactOp, Op, PlaceOp, SaveContact, SavePlace, Set};
use crate::rules::{Code, clean_name};

use super::asks::{NEW, NONE};
use super::cell::{length_mm, one_line, whole};
use super::lexicon;
use super::line;
use super::outline::Entry;
use super::places::{Got, Hint, Spot};
use super::reader::{Beside, Item, Reader, Work};
use super::role::Plain;
use super::types::{Holder, Question};

/// What the rows before this one have said of places and people.
#[derive(Default)]
pub(super) struct Written {
    /// The row that made a place.
    places: HashMap<usize, u32>,
    place: HashMap<Spot, Place>,
    /// The row that made a person, and what its operation is called.
    people: HashMap<String, (u32, String)>,
}

impl Reader<'_> {
    fn place_now(&self, spot: &Spot) -> Place {
        if let Some(place) = self.written.place.get(spot) {
            return place.clone();
        }
        match spot {
            Spot::There(of) => self.near.row(of).and_then(|row| row.place().cloned()),
            Spot::New(_) => None,
        }
        .unwrap_or_default()
    }

    /// The row is about this place. Whether it is the first that makes it.
    fn is_about(&mut self, work: &mut Work, spot: &Spot) -> bool {
        let Spot::New(at) = spot else {
            return false;
        };
        work.needs(self.book.needs(spot));
        // What it is in is made with it, and is this row's as well.
        let mut is_first = false;
        for above in self.book.up(spot) {
            if let Spot::New(at) = above
                && !self.written.places.contains_key(&at)
            {
                self.written.places.insert(at, work.n);
                is_first = true;
            }
        }
        let first = self.written.places[at];
        if is_first {
            work.new = true;
            let a_kind = self.book.kind(spot).unwrap_or(PlaceKind::Room).a();
            let inside = self.book.inside(spot).map(|above| self.book.name(&above));
            work.say.push(match inside {
                Some(above) => format!("Makes {a_kind} in {above}"),
                None => format!("Makes {a_kind}"),
            });
        } else if first != work.n {
            work.say.push(format!("Stands in row {first} already"));
        }
        is_first
    }

    fn save_place(&mut self, work: &mut Work, spot: &Spot, set: Set) {
        if set.is_empty() {
            return;
        }
        let now = self.place_now(spot);
        let mut plain = set.clone();
        plain.0.remove("owner");
        plain.0.remove("access");
        if let Ok(next) = plain.onto::<Place>(&now) {
            self.written.place.insert(spot.clone(), next);
        }
        if matches!(spot, Spot::There(_)) {
            work.say.push("writes what is new".into());
        }
        work.ops.push(Op::Place(PlaceOp::Save(SavePlace {
            of: Some(self.book.said(spot)),
            set,
            ..SavePlace::default()
        })));
    }

    fn place_holds(&self, work: &mut Work, spot: &Spot) {
        let of = match spot {
            Spot::There(of) => Holder::There(of.clone()),
            Spot::New(at) => Holder::New(self.book.new[*at].tmp.clone()),
        };
        self.hold(work, &of);
    }

    /// Takes care of what a question, a mistake or nothing at all means for a
    /// row that is about a place.
    fn place_got(&self, work: &mut Work, got: Got<Spot>) -> Option<Spot> {
        match got {
            Got::Is(spot) => return Some(spot),
            Got::Waits => work.waits = true,
            Got::Not(why) => work.stop(Code::WrongValue, why),
            Got::Nothing => work.stop(Code::NoName, "It names no place."),
        }
        None
    }

    /// A row of a table of places.
    pub fn place_row(&mut self, work: &mut Work) {
        let above = self.place_of(work);
        let got = match (work.first(Plain::Name).cloned(), above) {
            (None, Got::Is(only)) if Some(&only) == self.within.as_ref() => Got::Nothing,
            (None, above) => above,
            (Some(item), above @ (Got::Is(_) | Got::Nothing)) => {
                let above = above.is();
                let said = work.first(Plain::Kind).cloned();
                let kind = said.as_ref().and_then(|said| {
                    let word = one_line(&said.text).to_lowercase();
                    lexicon::senses(&said.text)
                        .place()
                        .or_else(|| PlaceKind::ALL.into_iter().find(|kind| kind.word() == word))
                });
                if let Some(said) = said.filter(|_| kind.is_none()) {
                    work.wrong(said.cell, "This is no kind of place that is known.");
                }
                let hint = Hint {
                    kind,
                    column: Some(item.column),
                    ..Hint::default()
                };
                let (got, asked) =
                    self.book
                        .way(&mut self.asks, work.n, above.as_ref(), &item.text, hint);
                for ask in &asked {
                    work.asked(Some(item.cell), ask);
                }
                if let Got::Is(spot) = &got {
                    let of = match spot {
                        Spot::There(of) => Some(of.clone()),
                        Spot::New(_) => None,
                    };
                    work.means(item.cell, self.book.name(spot), of);
                }
                got
            }
            (Some(_), other) => other,
        };
        let Some(spot) = self.place_got(work, got) else {
            return;
        };
        self.is_about(work, &spot);
        let now = self.place_now(&spot);
        let mut set = Set::new();
        set = self.a_text(work, set, Plain::Short, "short", now.short.clone(), false);
        set = self.a_text(
            work,
            set,
            Plain::Number,
            "number",
            now.number.clone(),
            false,
        );
        set = self.a_text(
            work,
            set,
            Plain::Postal,
            "address",
            now.address.clone(),
            false,
        );
        set = self.place_basis(work, set, &now);
        set = self.owner(work, set, now.rec.owner.as_ref());
        set = self.access(work, set, now.access.as_ref());
        self.save_place(work, &spot, set);
        self.place_holds(work, &spot);
    }

    fn place_basis(&mut self, work: &mut Work, mut set: Set, now: &Place) -> Set {
        set = self.a_text(work, set, Plain::Code, "code", now.rec.code.clone(), false);
        set = self.notes(work, set, now.rec.notes.as_deref());
        set = self.aliases(
            work,
            set,
            now.rec.aliases.iter().map(|alias| alias.name.as_str()),
        );
        self.own_fields(work, set, &now.rec.fields)
    }

    /// What meets one at the door: which key, when it is open, whom to call.
    fn access(&mut self, work: &mut Work, set: Set, now: Option<&Access>) -> Set {
        let now = now.cloned().unwrap_or_default();
        let mut new = self.a_text(work, Set::new(), Plain::Key, "key", now.key.clone(), false);
        new = self.a_text(work, new, Plain::Hours, "hours", now.hours.clone(), false);
        let phone = work.first(Plain::Phone).cloned();
        let number = phone.as_ref().map(|item| one_line(&item.text));
        let call = work.first(Plain::Call).cloned();
        let holder = work.first(Plain::Holder).cloned();
        if let Some(item) = &holder {
            // The number beside two people is that of the one to call.
            let number = number.as_deref().filter(|_| call.is_none());
            if let Some(of) = self.person_beside(work, item, now.holder.as_ref(), number) {
                new = new.with("holder", of);
            }
        }
        if let Some(item) = &call {
            let is_there = now
                .call
                .iter()
                .any(|of| same_name(&self.near.name(of), &item.text));
            if !is_there {
                match self.person(work, item, number.as_deref()) {
                    Got::Is(of) => {
                        let mut all: Vec<String> = now.call.iter().map(Ref::to_string).collect();
                        if !all.contains(&of) {
                            all.push(of);
                            new = new.with("call", all);
                        }
                    }
                    Got::Waits => work.waits = true,
                    Got::Nothing | Got::Not(_) => {}
                }
            }
        }
        if let (Some(phone), None, None) = (&phone, &call, &holder) {
            work.wrong(phone.cell, "Whose number is this? The row names nobody.");
        }
        if new.is_empty() {
            return set;
        }
        // The rest of it stays: a field is written whole.
        let mut access = match serde_json::to_value(&now) {
            Ok(serde_json::Value::Object(access)) => access,
            _ => serde_json::Map::new(),
        };
        access.extend(new.0);
        set.with("access", access)
    }

    /// Lines that stand further in the deeper they are. `above` are the lines
    /// that are still open.
    pub fn outline_row(&mut self, work: &mut Work, entry: &Entry, above: &mut Vec<(u32, Above)>) {
        let parent = match closest(entry, above) {
            Some(Above::Is(parent)) => Some(parent.clone()),
            Some(Above::Open | Above::Left) => {
                // The line above it has a question, and nothing can be made in
                // nothing.
                above.push((entry.depth, Above::Open));
                work.waits = true;
                work.say.push("Waits for the line above it".into());
                return;
            }
            Some(Above::Stopped) => {
                above.push((entry.depth, Above::Stopped));
                work.stop(
                    Code::NotFound,
                    "The line that it stands in names no place, so nothing says where this is.",
                );
                return;
            }
            None => self.within.clone(),
        };
        let Some(item) = work.items.first().cloned() else {
            above.push((entry.depth, Above::Stopped));
            work.stop(Code::NoName, "It names no place.");
            return;
        };
        let text = if work.cells[item.cell].from.is_some() {
            item.text.clone()
        } else {
            entry.text.clone()
        };
        let (got, asked) = self.book.way(
            &mut self.asks,
            work.n,
            parent.as_ref(),
            &text,
            Hint {
                holds: entry.holds,
                ..Hint::default()
            },
        );
        for ask in &asked {
            work.asked(Some(item.cell), ask);
        }
        let spot = self.place_got(work, got);
        let here = match &spot {
            Some(spot) => Above::Is(spot.clone()),
            None if work.waits => Above::Open,
            None => Above::Stopped,
        };
        above.push((entry.depth, here));
        let Some(spot) = spot else { return };
        let of = match &spot {
            Spot::There(of) => Some(of.clone()),
            Spot::New(_) => None,
        };
        work.means(item.cell, self.book.name(&spot), of);
        self.is_about(work, &spot);
    }

    fn frame(
        &mut self,
        work: &mut Work,
        now: Option<&Frame>,
        said: FrameSaid,
        cell: usize,
    ) -> Option<Frame> {
        let mut form = said.form.or(now.map(|now| now.form));
        let units = said.units.or(now.map(|now| now.units));
        let has_more = form.is_some() || said.depth_mm.is_some() || said.inches.is_some();
        let Some(units) = units else {
            if has_more {
                work.wrong(
                    cell,
                    "How many units high is it? Without that its form is not written down.",
                );
            }
            return None;
        };
        if form.is_none() {
            let ask = "form";
            let answer = self.asks.ask(self.near, ask, work.n, || {
                FORMS
                    .iter()
                    .fold(
                        Question::new(
                            "What kind of rack are those of which the list does not say?",
                        ),
                        |question, (_, word, label)| question.or(*word, *label),
                    )
                    .taken("cabinet")
            });
            work.asked(None, ask);
            form = FORMS
                .iter()
                .find(|(_, word, _)| Some(*word) == answer.as_deref())
                .map(|(form, ..)| *form);
        }
        let mut frame = match now {
            Some(now) => now.clone(),
            None => serde_json::from_value(serde_json::json!({
                "form": form?, "units": units,
            }))
            .ok()?,
        };
        frame.form = form?;
        frame.units = units;
        if let Some(inches) = said.inches {
            frame.inches = inches;
        }
        if said.depth_mm.is_some() {
            frame.depth_mm = said.depth_mm;
        }
        (now != Some(&frame)).then_some(frame)
    }

    /// A row of a table of racks.
    pub fn rack_row(&mut self, work: &mut Work) {
        let named = work
            .first(Plain::Name)
            .or_else(|| work.first(Plain::Rack))
            .cloned();
        let Some(item) = named else {
            work.stop(Code::NoName, "Which rack? The row names none.");
            return;
        };
        let above = match self.place_but(work, Some(item.cell)) {
            Got::Is(spot) => Some(spot),
            Got::Nothing => None,
            other => {
                self.place_got(work, other);
                return;
            }
        };
        let Some(spot) = self.the_rack(work, &item, &item.text, above.as_ref()) else {
            return;
        };
        let now = self.place_now(&spot);
        let mut said = FrameSaid::default();
        let mut cell = item.cell;
        if let Some(units) = work.first(Plain::Units).cloned() {
            cell = units.cell;
            match line::height(&units.text).or_else(|| whole(&units.text)) {
                Some(units_said) => {
                    let beside = beside(now.frame.as_ref().map(|now| now.units), units_said);
                    if self.beside(work, &units, beside) {
                        said.units = Some(units_said);
                    }
                }
                None => work.wrong(units.cell, "This is no number of units."),
            }
        }
        if let Some(form) = work.first(Plain::Form).cloned() {
            cell = form.cell;
            match line::form(&form.text) {
                Some(is) => {
                    let beside = match now.frame.as_ref().map(|now| now.form) {
                        None => Beside::Empty,
                        Some(now) if now == is => Beside::Same,
                        Some(now) => Beside::Other(form_label(now).into()),
                    };
                    if self.beside(work, &form, beside) {
                        said.form = Some(is);
                    }
                }
                None => work.wrong(form.cell, "This is no kind of rack that is known."),
            }
        }
        if let Some(depth) = work.first(Plain::Depth).cloned() {
            let unit = self.columns.all[depth.column as usize].unit.clone();
            match length_mm(&depth.text, unit.as_deref().or(Some("mm"))) {
                Some(mm) => {
                    let there = now.frame.as_ref().and_then(|now| now.depth_mm);
                    if self.beside(work, &depth, beside(there, mm)) {
                        said.depth_mm = Some(mm);
                    }
                }
                None => work.wrong(depth.cell, "How deep is that? Write it as 800 mm."),
            }
        }
        self.write_rack(work, &spot, &now, said, cell);
        self.place_holds(work, &spot);
    }

    fn write_rack(
        &mut self,
        work: &mut Work,
        spot: &Spot,
        now: &Place,
        said: FrameSaid,
        cell: usize,
    ) {
        self.is_about(work, spot);
        let mut set = Set::new();
        if said != FrameSaid::default()
            && let Some(frame) = self.frame(work, now.frame.as_ref(), said, cell)
        {
            set = set.with("frame", serde_json::to_value(frame).unwrap_or_default());
        }
        set = self.place_basis(work, set, now);
        set = self.access(work, set, now.access.as_ref());
        self.save_place(work, spot, set);
    }

    fn the_rack(
        &mut self,
        work: &mut Work,
        item: &Item,
        text: &str,
        above: Option<&Spot>,
    ) -> Option<Spot> {
        let hint = Hint {
            kind: Some(PlaceKind::Rack),
            heading: self.columns.all[item.column as usize].heading.as_deref(),
            column: Some(item.column),
            holds: None,
        };
        let (got, asked) = self.book.way(&mut self.asks, work.n, above, text, hint);
        for ask in &asked {
            work.asked(Some(item.cell), ask);
        }
        let spot = self.place_got(work, got)?;
        let of = match &spot {
            Spot::There(of) => Some(of.clone()),
            Spot::New(_) => None,
        };
        work.means(item.cell, self.book.name(&spot), of);
        Some(spot)
    }

    /// `Rack 1, wall, 12`, in the place that is read for.
    pub fn rack_line(&mut self, work: &mut Work) {
        let Some(item) = work.items.first().cloned() else {
            return;
        };
        let rack = line::rack(&item.text);
        if !rack.left.is_empty() {
            work.stop(
                Code::WrongValue,
                format!(
                    "“{}” says nothing that is known of a rack. Write it as Rack 1, wall, 12.",
                    rack.left.join(", ")
                ),
            );
            return;
        }
        let above = self.within.clone();
        let Some(spot) = self.the_rack(work, &item, &rack.name, above.as_ref()) else {
            return;
        };
        // A whole line means no single name.
        work.cells[item.cell].means = None;
        let now = self.place_now(&spot);
        let said = FrameSaid {
            form: rack.form,
            units: rack.units,
            inches: rack.inches,
            depth_mm: rack.depth_mm,
        };
        self.write_rack(work, &spot, &now, said, item.cell);
    }

    /// A row of a list of people.
    pub fn contact_row(&mut self, work: &mut Work) {
        let Some(item) = work.first(Plain::Name).cloned() else {
            work.stop(Code::NoName, "Whose number is it? The row names nobody.");
            return;
        };
        let name = match clean_name("the name", &item.text) {
            Ok(name) => name,
            Err(problem) => {
                work.stop(problem.code, problem.text);
                return;
            }
        };
        let key = fold(&name).key;
        if let Some((first, _)) = self.written.people.get(&key) {
            let first = *first;
            let cells = |n: u32| {
                let lines = &self.grid.lines;
                let at = lines.binary_search_by_key(&n, |line| line.n).ok()?;
                Some(&lines[at].cells)
            };
            if cells(first) == cells(work.n) {
                work.say.push(format!("Stands in row {first} already"));
            } else {
                // A second number, or a second person: neither may get lost.
                work.stop(
                    Code::SameName,
                    format!(
                        "“{name}” stands in row {first} with something else. Write the names so \
                         that two people can be told apart, or put it all into one row."
                    ),
                );
            }
            return;
        }
        let of = match find(self.near, &name, Wanted::of(&[RefKind::Contact])) {
            Ok(found) => Some(found.of),
            Err(_) => {
                let near: Vec<Ref> = self
                    .near
                    .nearest(&name, &[RefKind::Contact])
                    .into_iter()
                    .map(|known| known.of)
                    .collect();
                if near.is_empty() {
                    None
                } else {
                    let records = self.around.records;
                    let ask = format!("person:{key}");
                    let answer = self.asks.ask(self.near, &ask, work.n, || {
                        near.iter()
                            .fold(
                                Question::new(format!(
                                    "Nobody is called “{name}”. Is it one of these?"
                                ))
                                .about(&name, Some(item.column)),
                                |question, of| {
                                    question.or_in(
                                        of.to_string(),
                                        records.name(of),
                                        records.line(of),
                                    )
                                },
                            )
                            .or(NEW, format!("A new contact, “{name}”"))
                            .or(NONE, "Leave this row out")
                    });
                    work.asked(Some(item.cell), &ask);
                    match answer.as_deref() {
                        None => {
                            work.waits = true;
                            return;
                        }
                        Some(NEW) => None,
                        Some(NONE) => {
                            work.say.push("left out, as you said".into());
                            return;
                        }
                        Some(of) => Ref::parse(of),
                    }
                }
            }
        };
        let now = of
            .as_ref()
            .and_then(|of| self.near.row(of))
            .and_then(|row| match &row.body {
                Body::Contact(contact) => Some(contact.clone()),
                _ => None,
            })
            .unwrap_or_else(Contact::default);
        let mut set = Set::new();
        if let Some(of) = &of {
            work.means(item.cell, self.near.name(of), Some(of.clone()));
        } else {
            set = set.with("name", name.as_str());
            work.new = true;
            work.say.push("New contact".into());
        }
        set = self.a_text(work, set, Plain::Phone, "phone", now.phone.clone(), false);
        set = self.notes(work, set, now.rec.notes.as_deref());
        set = self.aliases(
            work,
            set,
            now.rec.aliases.iter().map(|alias| alias.name.as_str()),
        );
        set = self.own_fields(work, set, &now.rec.fields);
        let tmp = format!("n{}", work.n);
        self.written.people.insert(key, (work.n, tmp.clone()));
        if set.is_empty() {
            return;
        }
        if of.is_some() {
            work.say.push("writes what is new".into());
        }
        work.ops.push(Op::Contact(ContactOp::Save(SaveContact {
            tmp: of.is_none().then_some(tmp),
            of: of.map(|of| (&of).into()),
            set,
            ..SaveContact::default()
        })));
    }
}

/// What a row says of a rack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct FrameSaid {
    form: Option<FrameForm>,
    units: Option<u32>,
    inches: Option<u32>,
    depth_mm: Option<u32>,
}

fn beside(now: Option<u32>, said: u32) -> Beside {
    match now {
        None => Beside::Empty,
        Some(now) if now == said => Beside::Same,
        Some(now) => Beside::Other(now.to_string()),
    }
}

const FORMS: [(FrameForm, &str, &str); 9] = [
    (FrameForm::Cabinet, "cabinet", "Cabinets"),
    (FrameForm::Wall, "wall", "On the wall"),
    (FrameForm::FourPost, "four_post", "Open, with four posts"),
    (FrameForm::TwoPost, "two_post", "Open, with two posts"),
    (FrameForm::Street, "street", "Cabinets in the street"),
    (FrameForm::Bracket, "bracket", "Brackets"),
    (FrameForm::Shelf, "shelf", "Shelves"),
    (FrameForm::Plate, "plate", "Mounting plates"),
    (FrameForm::Din, "din", "DIN rails"),
];

fn form_label(form: FrameForm) -> &'static str {
    FORMS
        .iter()
        .find(|(own, ..)| *own == form)
        .map_or("something else", |(_, _, label)| label)
}

/// What became of a line that others stand in.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Above {
    Is(Spot),
    /// It has a question.
    Open,
    /// It has a mistake, and no answer here repairs that.
    Stopped,
    /// Somebody left it out, and what is in it with it: in the line before it
    /// these would be in the wrong place.
    Left,
}

/// The line that this one stands in, and those that end with it are closed.
fn closest<'s>(entry: &Entry, above: &'s mut Vec<(u32, Above)>) -> Option<&'s Above> {
    while above.pop_if(|(depth, _)| *depth >= entry.depth).is_some() {}
    above.last().map(|(_, above)| above)
}

pub(super) fn leave(entry: &Entry, above: &mut Vec<(u32, Above)>) {
    closest(entry, above);
    above.push((entry.depth, Above::Left));
}

pub(super) fn is_left_with(entry: &Entry, above: &mut Vec<(u32, Above)>) -> bool {
    let is_left = closest(entry, above) == Some(&Above::Left);
    if is_left {
        above.push((entry.depth, Above::Left));
    }
    is_left
}
