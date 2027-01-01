//! What must hold when a list is done.
//!
//! Checked on the records as they would be, not on the way there. The tables
//! say some of it once more (one cable a socket, one name under a parent), so
//! nothing can be written that got past here.

use std::collections::{HashMap, HashSet};

use nocturne_cabling::ident::{Names, Ref, RefKind, fold};
use nocturne_cabling::model::{At, Body, Cable, End, MAX_LEVELS, Place, Row};
use nocturne_cabling::op::{
    CableOp, Connect, MergePlaces, MoveEnd, OnTaken, Op, OutOfSight, PlaceOp, RemoveCable, Side,
    Which,
};
use nocturne_cabling::rules::{Candidate, Code, Problem};

use super::{Moment, capital};
use crate::picture::{
    Change, Draft, Entry, Given, Picture, Register, View, slot_of, whom_it_names,
};

/// Records that cannot both stand, and why.
#[derive(Clone, Debug)]
pub struct Contradiction {
    pub between: Vec<Ref>,
    pub problem: Problem,
}

struct Looking<'a> {
    view: View<'a>,
    /// Every row of the list: each is looked at by itself.
    changed: HashSet<&'a Ref>,
    moment: &'a Moment,
    found: Vec<Contradiction>,
}

/// Everything that cannot be as it is now. `before` is the picture the list
/// began with.
pub fn at_the_end(draft: &Draft, before: &Picture, moment: &Moment) -> Vec<Contradiction> {
    let changes = draft.changes();
    let mut looking = Looking {
        view: draft.view(),
        changed: changes.iter().map(|change| &change.of).collect(),
        moment,
        found: Vec::new(),
    };
    for change in &changes {
        let Some(row) = &change.after else { continue };
        looking.written_by_a_newer_version(row);
        looking.names_somebody_there(row);
        match &row.body {
            Body::Place(place) => {
                looking.place(&row.of, place);
                looking.side_of_everything_in(&row.of, before);
            }
            Body::Gear(gear) => {
                looking.lab_and_real(&row.of, gear.place.as_ref());
                looking.on_itself(&row.of);
            }
            Body::Cable(cable) => looking.cable(&row.of, cable),
            Body::Port(_) | Body::Contact(_) | Body::Decision(_) | Body::Remark(_) => {}
        }
        looking.slot(row, before);
    }
    looking.codes(&changes, draft, before);
    looking.found
}

impl Looking<'_> {
    fn no(&mut self, between: Vec<Ref>, problem: Problem) {
        self.found.push(Contradiction { between, problem });
    }

    /// A row that cannot be read is no row in any list here, and has its name,
    /// its device and its sockets all the same. The tables would refuse a
    /// second one without a word anybody understands.
    fn written_by_a_newer_version(&mut self, row: &Row) {
        const UNREAD: &str = "is written in a form this version cannot read";
        let records = self.view.records;
        let mut say = |text: String| {
            self.found.push(Contradiction {
                between: vec![row.of.clone()],
                problem: Problem::new(Code::Unreadable, text),
            });
        };
        let name = self.view.name(&row.of);
        if records.is_unreadable(&row.of) {
            say(format!(
                "What is known about {name} {UNREAD}, and nothing is written over it."
            ));
        }
        if let Some(slot) = slot_of(row)
            && records.held(&slot).is_some_and(|by| by != row.of.as_str())
        {
            say(match &row.body {
                Body::Place(_) => format!("There is a {name} already, and it {UNREAD}."),
                _ => format!("{name} is another thing already, and that {UNREAD}."),
            });
        }
        let Some(cable) = row.cable() else { return };
        for (_, _, end) in cable.ends() {
            if let Some(port) = end.port()
                && records.held(port.as_str()).is_some()
            {
                say(format!(
                    "{} has a cable already, and it {UNREAD}.",
                    self.view.name(port)
                ));
            }
        }
    }

    /// Whatever a record names has to be there. A list looks its names up, so
    /// this is for what comes back by Undo.
    fn names_somebody_there(&mut self, row: &Row) {
        let mut named = whom_it_names(&row.body);
        match &row.body {
            Body::Place(place) => named.extend(place.parent.clone()),
            Body::Gear(gear) => named.extend(gear.place.clone()),
            Body::Cable(cable) => named.extend(cable.things()),
            Body::Port(_) => named.extend(row.of.gear_of_port()),
            _ => {}
        }
        let gone = named.into_iter().find(|of| {
            !matches!(of.kind(), RefKind::Photo | RefKind::Ticket | RefKind::Model)
                && self.view.canonical(of).is_none()
                && !self.view.records.is_unreadable(of)
        });
        if let Some(gone) = gone {
            let name = capital(&self.view.name(&row.of));
            self.no(
                vec![row.of.clone()],
                Problem::new(
                    Code::NotFound,
                    format!("{name} names a {} that is gone.", gone.kind().spoken()),
                ),
            );
        }
    }

    fn place(&mut self, of: &Ref, place: &Place) {
        let mut above = Vec::new();
        let mut at = place.parent.clone();
        while let Some(parent) = at {
            if parent == *of {
                let name = self.view.name(of);
                self.no(
                    std::iter::once(of.clone()).chain(above).collect(),
                    Problem::new(Code::InItself, format!("{name} would be in itself.")),
                );
                return;
            }
            if above.contains(&parent) {
                // A ring further up; whoever closed it is told.
                return;
            }
            at = self
                .view
                .place(&parent)
                .and_then(|place| place.parent.clone());
            above.push(parent);
        }
        let levels = above.len() + 1 + self.height(of, 0);
        if levels > MAX_LEVELS {
            let name = self.view.name(of);
            self.no(
                vec![of.clone()],
                Problem::new(
                    Code::TooDeep,
                    format!(
                        "With {name} there would be {levels} levels of places; {MAX_LEVELS} is \
                         the most."
                    ),
                ),
            );
        }
        if let Some(lab) = &place.rec.lab_id
            && let Some(labs) = &self.moment.labs
            && !labs.contains(lab)
        {
            self.no(
                vec![of.clone()],
                Problem::new(Code::NotFound, format!("There is no lab `{lab}`.")),
            );
        }
        self.lab_and_real(of, place.parent.as_ref());
    }

    /// How many levels there are below it, of places that only came along.
    /// One that is in the list itself is the one to be told, and not each of
    /// the twenty above it.
    fn height(&self, of: &Ref, depth: usize) -> usize {
        if depth > MAX_LEVELS {
            return 0;
        }
        self.view
            .records
            .children(Some(of))
            .iter()
            .filter(|child| !self.changed.contains(child))
            .map(|child| 1 + self.height(child, depth + 1))
            .max()
            .unwrap_or(0)
    }

    /// A lab is under a place of its own, and nothing crosses over.
    fn lab_and_real(&mut self, of: &Ref, place: Option<&Ref>) {
        let Some(place) = place else { return };
        let there = self.view.lab(place);
        let Some(own) = self.view.own_side(of) else {
            return;
        };
        if own != there {
            let (name, place) = (self.view.name(of), self.view.name(place));
            let text = match own {
                Some(_) if there.is_some() => format!("{name} and {place} are in two labs."),
                Some(_) => format!("{name} is in a lab, and {place} is real."),
                None => format!("{name} is real, and {place} is in a lab."),
            };
            self.no(vec![of.clone()], Problem::new(Code::LabInReal, text));
        }
    }

    /// Everything in a place goes along when the place changes sides.
    fn side_of_everything_in(&mut self, of: &Ref, before: &Picture) {
        if before.records.row(of).is_none() || before.view().lab(of) == self.view.lab(of) {
            return;
        }
        let mut places = self.view.below(of);
        places.push(of.clone());
        let things: Vec<(Ref, Ref)> = places
            .iter()
            .flat_map(|place| {
                self.view
                    .records
                    .things(Some(place))
                    .iter()
                    .map(|thing| (thing.clone(), place.clone()))
            })
            .collect();
        let found = self.found.len();
        for (thing, place) in &things {
            self.lab_and_real(thing, Some(place));
            if self.found.len() > found {
                // One of them is enough to say it, and the place is to blame.
                if let Some(last) = self.found.last_mut() {
                    last.between = vec![of.clone()];
                }
                return;
            }
        }
    }

    fn on_itself(&mut self, of: &Ref) {
        let on = |of: &Ref| match self.view.gear(of)?.at.as_ref()? {
            At::On { on, .. } => Some(on.clone()),
            _ => None,
        };
        let mut seen = vec![of.clone()];
        let mut at = on(of);
        while let Some(under) = at {
            if under == *of {
                let name = self.view.name(of);
                self.no(
                    seen,
                    Problem::new(Code::InItself, format!("{name} would stand on itself.")),
                );
                return;
            }
            if seen.contains(&under) {
                return;
            }
            at = on(&under);
            seen.push(under);
        }
    }

    /// One name under one parent, one thing for one inventory device.
    fn slot(&mut self, row: &Row, before: &Picture) {
        let Some(slot) = slot_of(row) else { return };
        let there = self.view.records.slot(&slot);
        if there.len() < 2 {
            return;
        }
        // Said once for all of them, by the first.
        let Some(other) = there.iter().find(|other| **other != row.of).cloned() else {
            return;
        };
        let is_said = self.found.iter().any(|said| {
            matches!(said.problem.code, Code::SameName | Code::DeviceTaken)
                && said.between.contains(&row.of)
                && said.between.contains(&other)
        });
        if is_said {
            return;
        }
        let name = self.view.name(&row.of);
        let problem = if let Some(place) = row.place() {
            let whose = match &place.parent {
                Some(parent) => format!("{} has", self.view.name(parent)),
                None => "At the top there is".into(),
            };
            let mut problem = Problem::new(Code::SameName, format!("{whose} a {name} already."));
            problem.said = Some(name.clone());
            problem.candidates = vec![Candidate {
                of: other.clone(),
                name: self.view.name(&other),
                line: None,
            }];
            // Two that are both there may be one and the same.
            let (stays, goes) = if before.records.row(&other).is_some() {
                (&other, &row.of)
            } else {
                (&row.of, &other)
            };
            if before.records.row(&row.of).is_some() && before.records.row(&other).is_some() {
                problem = problem.offer(
                    "They are one place: merge them",
                    Op::Place(PlaceOp::Merge(MergePlaces {
                        keep: stays.into(),
                        drop: goes.into(),
                        secrets: Default::default(),
                        rev: None,
                    })),
                );
            }
            problem
        } else {
            Problem::new(Code::DeviceTaken, format!("{name} is that device already."))
        };
        self.no(vec![row.of.clone(), other], problem);
    }

    fn cable(&mut self, of: &Ref, cable: &Cable) {
        let mut sockets: HashSet<&Ref> = HashSet::new();
        for (_, _, end) in cable.ends() {
            if let Some(port) = end.port()
                && !sockets.insert(port)
            {
                let port = self.view.name(port);
                self.no(
                    vec![of.clone()],
                    Problem::new(
                        Code::OneSocket,
                        format!("Two ends of one cable would be in {port}."),
                    ),
                );
                return;
            }
        }
        let sides: HashSet<Option<String>> = cable
            .ends()
            .filter_map(|(_, _, end)| match end {
                End::Text { place, .. } => place.as_ref().map(|place| self.view.lab(place)),
                _ => end.gear().map(|gear| self.view.lab(&gear)),
            })
            .collect();
        if sides.len() > 1 {
            self.no(
                vec![of.clone()],
                Problem::new(Code::LabInReal, "One end is in a lab and the other is not."),
            );
        }
        for (n, letter, end) in cable.ends() {
            let Some(port) = end.port() else { continue };
            for other in self.view.records.in_socket(port).to_vec() {
                let is_said = self.found.iter().any(|said| {
                    said.problem.code == Code::SocketTaken
                        && said.between.contains(of)
                        && said.between.contains(&other)
                });
                if other == *of || is_said {
                    continue;
                }
                let problem = self.taken(of, cable, n, letter, port, &other);
                self.no(vec![of.clone(), other], problem);
            }
        }
    }

    /// A second cable in a socket, and the three things that can have
    /// happened there.
    fn taken(
        &self,
        of: &Ref,
        cable: &Cable,
        n: u32,
        letter: char,
        port: &Ref,
        other: &Ref,
    ) -> Problem {
        let view = self.view;
        let what = match view.cable(other) {
            Some(old) if old.number.is_none() && old.rec.name.is_empty() => {
                format!("a cable: {}", view.between(old))
            }
            _ => view.name(other),
        };
        let mut problem = Problem::new(
            Code::SocketTaken,
            format!("{} has {what} already.", view.name(port)),
        );
        problem.said = Some(view.name(port));
        // The other end of what is being plugged in.
        let far = cable.across(n, letter).cloned();
        if let (Some(far), Some(old)) = (&far, view.cable(other))
            && old.lines.len() == 1
            && let Some((line, own, _)) = old.ends().find(|(_, _, end)| end.port() == Some(port))
        {
            problem = problem.offer(
                "It is that cable: its other end was plugged in here",
                Op::Cable(CableOp::MoveEnd(MoveEnd {
                    of: other.into(),
                    rev: None,
                    line: Some(line),
                    end: if own == 'a' { Which::B } else { Which::A },
                    to: side_of(far),
                })),
            );
            let is_taken_too = far.port().is_some_and(|far| {
                view.records
                    .in_socket(far)
                    .iter()
                    .any(|third| third != of && third != other)
            });
            if is_taken_too {
                problem = problem.offer(
                    "The two were exchanged",
                    Op::Cable(CableOp::Connect(Connect {
                        a: Side::from(port),
                        b: side_of(far),
                        order: Default::default(),
                        cable: Default::default(),
                        tmp: None,
                        on_taken: OnTaken::Swap,
                    })),
                );
            }
        }
        problem.offer(
            "The old one was taken out",
            Op::Cable(CableOp::Remove(RemoveCable {
                of: other.into(),
                rev: None,
                whole_run: false,
            })),
        )
    }

    /// A code belongs to one record for ever, and so does the number of a
    /// cable: a sticker outlives what it was on.
    fn codes(&mut self, changes: &[Change], draft: &Draft, before: &Picture) {
        let mut taken: HashMap<Entry, Ref> = HashMap::new();
        for change in changes {
            let Some(row) = &change.after else { continue };
            for (register, text) in marks_of(&row.body) {
                let side = self.view.lab(&row.of).unwrap_or_default();
                let Some(entry) = entry(register, side, text) else {
                    self.no(
                        vec![row.of.clone()],
                        Problem::new(
                            Code::WrongValue,
                            format!("“{text}” has no letter and no digit."),
                        ),
                    );
                    continue;
                };
                let given = before.records.given(&entry);
                let whose = match (given, taken.get(&entry)) {
                    (_, Some(other)) => Some((other.clone(), None)),
                    (Some(given), None) if given.of != row.of => {
                        // Whoever had it may have given it away in this list.
                        let is_free = given.until.is_none()
                            && draft.was(&given.of).is_some()
                            && !draft.records().row(&given.of).is_some_and(|row| {
                                marks_of(&row.body).iter().any(|(own, text)| {
                                    *own == register && fold(text).key == entry.text
                                })
                            })
                            && draft.records().row(&given.of).is_some();
                        (!is_free).then(|| (given.of.clone(), given.until))
                    }
                    _ => None,
                };
                if let Some((other, until)) = whose {
                    let problem = self.not_yours(register, text, &other, until);
                    self.no(vec![row.of.clone(), other], problem);
                    continue;
                }
                taken.insert(entry, row.of.clone());
            }
        }
    }

    fn not_yours(
        &self,
        register: Register,
        text: &str,
        other: &Ref,
        until: Option<i64>,
    ) -> Problem {
        let what = match register {
            Register::Code => format!("The code {text}"),
            Register::Number => format!("Number {text}"),
        };
        let is_there = self.view.records.row(other).is_some();
        let whose = if is_there {
            format!(
                "that of {}",
                match self.view.cable(other) {
                    Some(cable) => format!("the cable from {}", self.view.between(cable)),
                    None => self.view.name(other),
                }
            )
        } else {
            "that of something that is gone".into()
        };
        let (code, text) = match (register, until) {
            (Register::Code, None) => (Code::CodeTaken, format!("{what} is {whose}.")),
            (Register::Number, None) => (Code::NumberTaken, format!("{what} is {whose}.")),
            (_, Some(until)) => (
                match register {
                    Register::Code => Code::CodeRetired,
                    Register::Number => Code::NumberRetired,
                },
                format!(
                    "{what} was {whose} until {}, and is never given again: a sticker outlives \
                     what it was on.",
                    crate::door::day(until)
                ),
            ),
        };
        let mut problem = Problem::new(code, text);
        if is_there {
            problem.candidates = vec![Candidate {
                of: other.clone(),
                name: self.view.name(other),
                line: None,
            }];
        }
        problem
    }
}

fn side_of(end: &End) -> Side {
    match end {
        End::Port { port } => port.into(),
        End::Gear { gear } => gear.into(),
        End::Text { place, text } => Side::Text(OutOfSight {
            place: place.as_ref().map(Into::into),
            text: text.clone(),
        }),
    }
}

/// What stands on the sticker of a record.
fn marks_of(body: &Body) -> Vec<(Register, &str)> {
    let mut marks = Vec::new();
    if let Some(code) = body.rec().and_then(|rec| rec.code.as_deref()) {
        marks.push((Register::Code, code));
    }
    if let Body::Cable(cable) = body
        && let Some(number) = &cable.number
    {
        marks.push((Register::Number, number.as_str()));
    }
    marks
}

fn entry(register: Register, side: String, text: &str) -> Option<Entry> {
    let text = fold(text).key;
    (!text.is_empty()).then_some(Entry {
        register,
        side,
        text,
    })
}

/// Write down whose every code and number is now. What nobody has any more is
/// retired and never given again, unless the step that gave it is being taken
/// back: then it was never given.
pub fn retire_and_give(draft: &mut Draft, before: &Picture, moment: &Moment, take_back: bool) {
    let changes = draft.changes();
    let mut new: Vec<(Entry, Given)> = Vec::new();
    for change in &changes {
        if let Some(row) = &change.before {
            let side = before.view().lab(&row.of).unwrap_or_default();
            for (register, text) in marks_of(&row.body) {
                let Some(entry) = entry(register, side.clone(), text) else {
                    continue;
                };
                let kept = change.after.as_ref().is_some_and(|after| {
                    marks_of(&after.body)
                        .iter()
                        .any(|(own, now)| *own == register && fold(now).key == entry.text)
                });
                if kept {
                    continue;
                }
                let given = (!take_back).then(|| Given {
                    of: row.of.clone(),
                    until: Some(moment.at),
                });
                draft.give(entry, given);
            }
        }
        if let Some(row) = &change.after {
            let side = draft.view().lab(&row.of).unwrap_or_default();
            for (register, text) in marks_of(&row.body) {
                if let Some(entry) = entry(register, side.clone(), text) {
                    new.push((
                        entry,
                        Given {
                            of: row.of.clone(),
                            until: None,
                        },
                    ));
                }
            }
        }
    }
    // After all of the others: a code that went from one record to another in
    // one list is the new one's.
    for (entry, given) in new {
        if draft.records().given(&entry) != Some(&given) {
            draft.give(entry, Some(given));
        }
    }
}
