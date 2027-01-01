//! What each operation does to the records.
//!
//! A list is worked through on a [`Draft`]: every operation sees what the ones
//! before it did, and nothing is written. Whether an operation can be done at
//! all shows while it is done; whether the records contradict each other
//! shows only **at the end**, so two names can be exchanged in one list, or
//! two cords. What is wrong then is laid at the door of the operation that
//! touched it last, that one is left out, and the list is worked through
//! again without it, because others may have built on it.

mod cable;
mod connect;
mod contact;
mod end;
mod fields;
mod gear;
mod merge;
mod names;
mod place;
mod port;
mod settle;
mod title;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use nocturne_app::AppBuilder;
use nocturne_cabling::ident::Ref;
use nocturne_cabling::model::{Body, How, Who};
use nocturne_cabling::op::{CableOp, ContactOp, GearOp, Op, PlaceOp, PortOp, RemarkOp, SettleOp};
use nocturne_cabling::rules::{Code, Level, Problem};

use crate::door::{Item, Status};
use crate::picture::{Draft, Mark, Picture, View};
use crate::settings::PlacesSettings;

pub use end::{Contradiction, at_the_end, retire_and_give};
pub(crate) use gear::WAS_IN;
pub use merge::SecretMove;
pub(crate) use names::{any_of, candidates, not_there, one_named, refused};
pub use title::{field_words, fields_that_differ, is_a_person, title_of};

pub fn init(_builder: &mut AppBuilder) {}

/// Why an operation cannot be done.
type Stop = Box<Problem>;

/// What every operation of a list has in common.
#[derive(Clone, Debug)]
pub struct Moment {
    /// When the work was done.
    pub at: i64,
    pub who: Who,
    pub how: How,
    pub settings: Arc<PlacesSettings>,
    /// The labs there are, where somebody could say so.
    pub labs: Option<Arc<HashSet<String>>>,
}

/// What became of one operation.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub status: Status,
    /// What it made or changed, or what it is about where nothing changed.
    pub of: Vec<Ref>,
    pub problems: Vec<Problem>,
    /// Rows that are not what they were when the operation was made.
    pub moved: Vec<Ref>,
    /// What is there already and keeps it from being done, and the sentence
    /// about it: a cable in the same socket.
    pub in_the_way: Vec<(Ref, String)>,
    /// Texts of the vault that go from one record to another.
    pub secrets: Vec<SecretMove>,
    /// The place that went, and the one it is part of now.
    pub merged: Option<(Ref, Ref)>,
}

/// A list that was worked through.
pub struct Ran {
    pub draft: Draft,
    pub outcomes: Vec<Outcome>,
    /// The words an import had for a row, by what was made of it.
    pub quotes: HashMap<Ref, String>,
}

/// One operation at work.
struct Doing<'a> {
    draft: &'a mut Draft,
    moment: &'a Moment,
    /// What `tmp:x` leads to. `None`: what would have made it was stopped.
    made: &'a HashMap<String, Option<Ref>>,
    /// What is worth saying although it passes.
    said: Vec<Problem>,
    /// Rows that moved since the operation was made from them.
    moved: Vec<Ref>,
    moves: Vec<SecretMove>,
    merged: Option<(Ref, Ref)>,
}

/// So many times a list is worked through without what was stopped. Each time
/// takes away at least one operation, and more than a few times happens only
/// where a long chain of cords moves up by one.
const ROUNDS: usize = 40;

/// Work a list through. Reads nothing but the picture, so it can be done
/// anywhere and as often as one likes.
pub fn run(
    picture: &Picture,
    items: &[Item],
    whys: &BTreeMap<usize, String>,
    moment: &Moment,
) -> Ran {
    let mut out: HashMap<usize, Vec<Contradiction>> = HashMap::new();
    for round in 1.. {
        let mut ran = once_through(picture, items, whys, moment, &out);
        let contradictions = at_the_end(&ran.draft, picture, moment);
        if contradictions.is_empty() {
            retire_and_give(&mut ran.draft, picture, moment, false);
            return ran.done();
        }
        let mut found = 0;
        for wrong in contradictions {
            // The last one that touched any of them; without one, nothing in
            // this list is to blame and it was like that before.
            let Some(blame) = wrong.between.iter().filter_map(|of| ran.by.get(of)).max() else {
                continue;
            };
            out.entry(*blame).or_default().push(wrong);
            found += 1;
        }
        if found == 0 {
            retire_and_give(&mut ran.draft, picture, moment, false);
            return ran.done();
        }
        if round == ROUNDS {
            for i in 0..items.len() {
                out.entry(i).or_insert_with(|| {
                    let problem = Problem::new(
                        Code::NeedsAnother,
                        "Too many of these operations depend on one another and on one that is \
                         stopped. Send fewer of them at once.",
                    );
                    vec![Contradiction {
                        between: Vec::new(),
                        problem,
                    }]
                });
            }
        }
    }
    unreachable!("the last round stops everything, and nothing cannot contradict itself")
}

/// One time through the list.
struct Pass {
    draft: Draft,
    outcomes: Vec<Outcome>,
    quotes: HashMap<Ref, String>,
    /// Which operation touched a row last.
    by: HashMap<Ref, usize>,
}

impl Pass {
    fn done(self) -> Ran {
        Ran {
            draft: self.draft,
            outcomes: self.outcomes,
            quotes: self.quotes,
        }
    }
}

fn once_through(
    picture: &Picture,
    items: &[Item],
    whys: &BTreeMap<usize, String>,
    moment: &Moment,
    out: &HashMap<usize, Vec<Contradiction>>,
) -> Pass {
    let mut pass = Pass {
        draft: Draft::of(picture),
        outcomes: Vec::with_capacity(items.len()),
        quotes: HashMap::new(),
        by: HashMap::new(),
    };
    let mut made: HashMap<String, Option<Ref>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        let mark = pass.draft.mark();
        let mut doing = Doing {
            draft: &mut pass.draft,
            moment,
            made: &made,
            said: Vec::new(),
            moved: Vec::new(),
            moves: Vec::new(),
            merged: None,
        };
        let mut in_the_way = Vec::new();
        let result = match out.get(&i) {
            None => doing.one(&item.op),
            // It is not done again, so its row has a problem each and once.
            Some(wrong) => {
                doing.said = wrong.iter().map(|wrong| wrong.problem.clone()).collect();
                in_the_way = were_there(picture, wrong);
                Ok(Vec::new())
            }
        };
        let Doing {
            mut said,
            moved,
            moves,
            merged,
            ..
        } = doing;
        let of = result.unwrap_or_else(|problem| {
            said.push(*problem);
            Vec::new()
        });
        let stops = said.iter().any(|problem| match problem.level {
            Level::Stop => true,
            Level::Reason => whys.get(&i).is_none_or(|why| why.trim().is_empty()),
            Level::Look => false,
        });
        let status = if stops {
            pass.draft.back_to(mark);
            Status::Stopped
        } else {
            let touched = pass.draft.since(mark);
            for of in &touched {
                pass.by.insert(of.clone(), i);
            }
            if let Some(quote) = &item.quote {
                for of in &of {
                    pass.quotes.insert(of.clone(), quote.clone());
                }
            }
            what_it_did(&pass.draft, mark, &of)
        };
        if let Some(tmp) = tmp_of(&item.op) {
            let of = (status != Status::Stopped)
                .then(|| of.first().cloned())
                .flatten();
            made.insert(tmp.to_owned(), of);
        }
        said.sort_by_key(|problem| std::cmp::Reverse(problem.level));
        pass.outcomes.push(Outcome {
            status,
            of,
            problems: said,
            moved,
            in_the_way,
            secrets: moves,
            merged,
        });
    }
    pass
}

/// Of what contradicts each other the part that no operation of this list made.
fn were_there(picture: &Picture, wrong: &[Contradiction]) -> Vec<(Ref, String)> {
    wrong
        .iter()
        .flat_map(|wrong| {
            wrong
                .between
                .iter()
                .filter(|of| picture.records.row(of).is_some())
                .map(|of| (of.clone(), wrong.problem.text.clone()))
        })
        .collect()
}

/// *New* where what it is about was not there, *same* where nothing says
/// anything else than before.
fn what_it_did(draft: &Draft, mark: Mark, of: &[Ref]) -> Status {
    let changed = draft.differs_since(mark);
    if changed.is_empty() {
        return Status::Same;
    }
    let is_new = of
        .iter()
        .any(|of| changed.iter().any(|(at, was)| at == of && !was));
    if is_new { Status::New } else { Status::Changed }
}

/// The name an operation gives to what it makes.
pub(crate) fn tmp_of(op: &Op) -> Option<&str> {
    match op {
        Op::Place(PlaceOp::Save(op)) => op.tmp.as_deref(),
        Op::Contact(ContactOp::Save(op)) => op.tmp.as_deref(),
        Op::Gear(GearOp::Save(op)) => op.tmp.as_deref(),
        Op::Cable(CableOp::Connect(op)) => op.tmp.as_deref(),
        _ => None,
    }
}

impl Doing<'_> {
    /// Do it. Answers with what it made or changed.
    fn one(&mut self, op: &Op) -> Result<Vec<Ref>, Stop> {
        let one = |of: Ref| vec![of];
        match op {
            Op::Place(PlaceOp::Save(op)) => self.place_save(op).map(one),
            Op::Place(PlaceOp::Move(op)) => self.place_move(op).map(one),
            Op::Place(PlaceOp::Merge(op)) => self.place_merge(op).map(one),
            Op::Place(PlaceOp::Remove(op)) => self.place_remove(op).map(one),
            Op::Contact(ContactOp::Save(op)) => self.contact_save(op).map(one),
            Op::Contact(ContactOp::Remove(op)) => self.contact_remove(op).map(one),
            Op::Gear(GearOp::Save(op)) => self.gear_save(op).map(one),
            Op::Gear(GearOp::Put(op)) => self.gear_put(op).map(one),
            Op::Gear(GearOp::Retire(op)) => self.gear_retire(op).map(one),
            Op::Gear(GearOp::Remove(op)) => self.gear_remove(op).map(one),
            Op::Port(PortOp::Write(op)) => self.port_write(op),
            Op::Cable(CableOp::Connect(op)) => self.connect(op),
            Op::Cable(CableOp::Save(op)) => self.cable_save(op).map(one),
            Op::Cable(CableOp::MoveEnd(op)) => self.move_end(op).map(one),
            Op::Cable(CableOp::Remove(op)) => self.cable_remove(op),
            Op::Settle(SettleOp::Decide(op)) => self.decide(op).map(one),
            Op::Remark(RemarkOp::Add(op)) => self.remark(op).map(one),
            // These families have no word yet, so none of them can be sent.
            other => Err(stop(
                Code::WrongValue,
                format!("`{}` is not something this version does.", other.word()),
            )),
        }
    }

    fn view(&self) -> View<'_> {
        self.draft.view()
    }

    /// Say something although it passes.
    fn say(&mut self, code: Code, text: impl Into<String>) {
        self.said.push(Problem::new(code, text));
    }

    /// Whether the row is still the one the operation was made from.
    fn unchanged(&mut self, of: &Ref, rev: Option<i64>) -> Result<(), Stop> {
        let (Some(rev), now) = (rev, self.draft.was(of).map_or(0, |row| row.rev)) else {
            return Ok(());
        };
        if rev == now {
            return Ok(());
        }
        self.moved.push(of.clone());
        Err(stop(
            Code::Changed,
            format!(
                "{} was changed since you looked at it.",
                capital(&self.name(of))
            ),
        ))
    }

    /// Write a record, unless it says what it said before.
    fn write(&mut self, of: &Ref, body: Body) {
        let same = self
            .draft
            .records()
            .row(of)
            .is_some_and(|row| row.body.says_the_same(&body));
        if !same {
            self.draft.write(of, body);
        }
    }
}

fn stop(code: Code, text: impl Into<String>) -> Stop {
    Box::new(Problem::new(code, text))
}

/// The first letter large: a sentence may begin with a name of ours.
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        // A device's own name keeps its spelling.
        Some(first) if text.starts_with("a ") || text.starts_with("cable ") => {
            first.to_uppercase().chain(chars).collect()
        }
        _ => text.to_owned(),
    }
}

/// `1 cable`, `4 cables`.
pub(crate) fn counted(count: usize, one: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else if let Some(stem) = one.strip_suffix('y')
        && !one.ends_with("ay")
    {
        format!("{count} {stem}ies")
    } else if one.ends_with("ch") || one.ends_with('s') {
        format!("{count} {one}es")
    } else {
        format!("{count} {one}s")
    }
}
