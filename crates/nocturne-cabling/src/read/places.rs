//! From the words for a place to the place: one that is there, one that the
//! list makes, or a question.
//!
//! Two spellings of one place are one (`Bldg B`, `building b`), a name that is
//! only nearly the same is asked about, and everything else is a new place,
//! shown with its kind before anything is made.

use std::collections::HashMap;

use crate::ident::{Known, Names, Ref, RefKind, fold, guess_kind, split_path};
use crate::model::{Body, PlaceKind};
use crate::op::{Op, PlaceOp, Said, SavePlace, Set};
use crate::rules::{clean_name, listing};

use super::around::{Around, Near};
use super::asks::{Asks, NEW, NONE};
use super::cell::one_line;
use super::lexicon::{self, core, is_below, place_name, word_for};
use super::profile::is_bare;
use super::types::{Choices, Free, NewPlace, Question, Shared};

/// A place that is there, or the n-th new one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Spot {
    There(Ref),
    New(usize),
}

/// What looking something up came to.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Got<T> {
    Is(T),
    /// Nothing is said.
    Nothing,
    /// A question is open.
    Waits,
    /// It cannot be: why, in a sentence.
    Not(String),
}

impl<T> Got<T> {
    pub fn is(self) -> Option<T> {
        match self {
            Got::Is(it) => Some(it),
            _ => None,
        }
    }
}

/// What a column says the places in it are.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hint<'t> {
    pub kind: Option<PlaceKind>,
    /// What it is by what is in it, which says more than a word in its name.
    pub holds: Option<PlaceKind>,
    pub heading: Option<&'t str>,
    pub column: Option<u32>,
}

#[derive(Clone, Debug)]
pub(super) struct NewOne {
    pub key: String,
    pub tmp: String,
    pub name: String,
    pub kind: PlaceKind,
    pub guessed: bool,
    pub parent: Option<Spot>,
    pub quote: String,
}

type Memo = (Got<Spot>, Vec<String>);
/// What a place is called, and whether that is below the ground, where a
/// dash counts.
type Called = (Option<Spot>, String, bool, Option<PlaceKind>);

pub(super) struct Book<'a> {
    around: &'a Around<'a>,
    near: &'a Near<'a>,
    choices: &'a Choices,
    lab: Option<String>,
    pub new: Vec<NewOne>,
    /// New places by what they are in and what they are called.
    new_at: HashMap<(Option<Spot>, PlaceKind, String), usize>,
    /// Places that are there, by what their names come down to.
    there: HashMap<(PlaceKind, String), Vec<Ref>>,
    memo: HashMap<Called, Memo>,
    sites: Vec<Ref>,
}

impl<'a> Book<'a> {
    pub fn new(
        around: &'a Around<'a>,
        near: &'a Near<'a>,
        choices: &'a Choices,
        lab: Option<String>,
    ) -> Book<'a> {
        let mut there: HashMap<(PlaceKind, String), Vec<Ref>> = HashMap::new();
        let mut sites = Vec::new();
        for of in around.records.all(RefKind::Place) {
            let Some(row) = around.records.row(&of) else {
                continue;
            };
            let Body::Place(place) = &row.body else {
                continue;
            };
            if around.records.lab(&of) != lab || place.closed.is_some() {
                continue;
            }
            if place.kind == PlaceKind::Site && place.parent.is_none() {
                sites.push(of.clone());
            }
            let names = std::iter::once(&place.rec.name)
                .chain(
                    place
                        .rec
                        .aliases
                        .iter()
                        .filter(|alias| alias.until.is_none())
                        .map(|alias| &alias.name),
                )
                .chain(&place.short)
                .chain(&place.number);
            for name in names {
                let key = place_name(name).map_or_else(
                    || (place.kind, core(name)),
                    |apart| (apart.kind, apart.core),
                );
                let all = there.entry(key).or_default();
                if !all.contains(&of) {
                    all.push(of.clone());
                }
            }
        }
        Book {
            around,
            near,
            choices,
            lab,
            new: Vec::new(),
            new_at: HashMap::new(),
            there,
            memo: HashMap::new(),
            sites,
        }
    }

    pub fn name(&self, spot: &Spot) -> String {
        match spot {
            Spot::There(of) => self.around.records.name(of),
            Spot::New(at) => self.new[*at].name.clone(),
        }
    }

    pub fn kind(&self, spot: &Spot) -> Option<PlaceKind> {
        match spot {
            Spot::There(of) => self
                .around
                .records
                .row(of)
                .and_then(|row| row.place().map(|place| place.kind)),
            Spot::New(at) => Some(self.new[*at].kind),
        }
    }

    pub fn inside(&self, spot: &Spot) -> Option<Spot> {
        match spot {
            Spot::There(of) => self.around.records.inside(of).map(Spot::There),
            Spot::New(at) => self.new[*at].parent.clone(),
        }
    }

    /// It and what it is in, up to the top.
    pub fn up(&self, spot: &Spot) -> Vec<Spot> {
        let mut up = vec![spot.clone()];
        while let Some(next) = self.inside(&up[up.len() - 1]) {
            if up.contains(&next) || up.len() > crate::model::MAX_LEVELS * 2 {
                break;
            }
            up.push(next);
        }
        up
    }

    /// `HQ / Building B / Closet 2A`
    pub fn path(&self, spot: &Spot) -> String {
        let mut names: Vec<String> = self.up(spot).iter().map(|spot| self.name(spot)).collect();
        names.reverse();
        names.join(" / ")
    }

    pub fn said(&self, spot: &Spot) -> Said {
        match spot {
            Spot::There(of) => of.into(),
            Spot::New(at) => format!("tmp:{}", self.new[*at].tmp).into(),
        }
    }

    pub fn needs(&self, spot: &Spot) -> Vec<String> {
        match spot {
            Spot::There(_) => Vec::new(),
            Spot::New(at) => vec![self.new[*at].tmp.clone()],
        }
    }

    /// The next place on the way down.
    pub fn step(
        &mut self,
        asks: &mut Asks<'_>,
        n: u32,
        parent: Option<&Spot>,
        text: &str,
        hint: Hint<'_>,
    ) -> Memo {
        let text = one_line(text);
        let text = text.trim_end_matches([':', ',']).trim();
        let key = (parent.cloned(), fold(text).key, is_below(text), hint.kind);
        if let Some((got, asked)) = self.memo.get(&key) {
            for ask in asked {
                asks.also(ask, n);
            }
            return (got.clone(), asked.clone());
        }
        let mut asked = Vec::new();
        let got = self.look(asks, n, parent, text, hint, &mut asked, 0);
        // What is known about a row holds for the next; only a slip that is a
        // sentence about one row is not kept.
        self.memo.insert(key, (got.clone(), asked.clone()));
        (got, asked)
    }

    /// A whole way down in one text.
    pub fn way(
        &mut self,
        asks: &mut Asks<'_>,
        n: u32,
        parent: Option<&Spot>,
        text: &str,
        hint: Hint<'_>,
    ) -> Memo {
        let parts: Vec<String> = match split_path(text) {
            parts if parts.len() > 1 => parts.into_iter().map(str::to_owned).collect(),
            _ => match lexicon::levels(text).filter(|_| self.called(text).is_empty()) {
                Some(levels) => levels,
                None => vec![text.to_owned()],
            },
        };
        let mut at = parent.cloned();
        let mut first = 0;
        // A list that says the building in one column, or that is read for a
        // site, and the whole way in another.
        if let Some(parent) = parent
            && parts.len() > 1
            && let Some(known) = self
                .up(parent)
                .into_iter()
                .find(|above| self.is_called(above, &parts[0]))
        {
            at = Some(known);
            first = 1;
        }
        let mut asked = Vec::new();
        let last = parts.len() - 1;
        for (i, part) in parts.iter().enumerate().skip(first) {
            let hint = Hint {
                kind: hint.kind.filter(|_| i == last),
                holds: hint.holds.filter(|_| i == last),
                ..hint
            };
            let (got, more) = self.step(asks, n, at.as_ref(), part, hint);
            asked.extend(more);
            match got {
                Got::Is(spot) => at = Some(spot),
                other => return (other, asked),
            }
        }
        (at.map_or(Got::Nothing, Got::Is), asked)
    }

    fn is_called(&self, spot: &Spot, text: &str) -> bool {
        let name = self.name(spot);
        if is_below(&name) != is_below(text) {
            return false;
        }
        if crate::ident::same_name(&name, text) {
            return true;
        }
        match (place_name(&name), place_name(text)) {
            (Some(one), Some(other)) => one.kind == other.kind && one.core == other.core,
            _ => false,
        }
    }

    fn called(&self, text: &str) -> Vec<Ref> {
        let mut all: Vec<Known> = fold(text)
            .keys()
            .filter(|key| !key.is_empty())
            .flat_map(|key| self.near.called(key))
            .filter(|known| known.of.is(RefKind::Place))
            .filter(|known| is_below(&known.text) == is_below(text))
            .collect();
        // One that is closed, or was called that once, only where no other is.
        for passes in [
            (|known: &Known| !known.closed) as fn(&Known) -> bool,
            |known| known.until.is_none(),
        ] {
            if all.iter().any(passes) {
                all.retain(passes);
            }
        }
        let mut found: Vec<Ref> = Vec::new();
        for known in all {
            if !found.contains(&known.of) && self.around.records.lab(&known.of) == self.lab {
                found.push(known.of);
            }
        }
        found
    }

    /// Of these, those in `parent`: right in it, else anywhere below.
    fn under(&self, parent: Option<&Spot>, all: Vec<Ref>) -> Vec<Ref> {
        let parent = match parent {
            None => return all,
            Some(Spot::New(_)) => return Vec::new(),
            Some(Spot::There(parent)) => parent,
        };
        let records = self.around.records;
        let direct: Vec<Ref> = all
            .iter()
            .filter(|of| records.inside(of).as_ref() == Some(parent))
            .cloned()
            .collect();
        if !direct.is_empty() {
            return direct;
        }
        all.into_iter()
            .filter(|of| records.above(of).contains(parent))
            .collect()
    }

    #[allow(clippy::too_many_arguments)] // one call, and every one of them is another thing
    fn look(
        &mut self,
        asks: &mut Asks<'_>,
        n: u32,
        parent: Option<&Spot>,
        text: &str,
        hint: Hint<'_>,
        asked: &mut Vec<String>,
        depth: usize,
    ) -> Got<Spot> {
        if text.is_empty() {
            return Got::Nothing;
        }
        if let Some(of) = Ref::parse(text).filter(|of| of.is(RefKind::Place)) {
            return match self.near.canonical(&of) {
                Some(of) => Got::Is(Spot::There(of)),
                None => Got::Not("There is no such place any more.".into()),
            };
        }
        // Named again on its way down: "Building B" in the section and in the
        // row.
        if let Some(parent) = parent
            && self.is_called(parent, text)
            && self.under(Some(parent), self.called(text)).is_empty()
        {
            return Got::Is(parent.clone());
        }
        let apart = place_name(text);
        let bare = apart.is_none() && is_bare(text);
        // `Head office` with buildings in it is no room: none of these holds
        // a floor, whatever the name says.
        let by_name = apart.as_ref().map(|apart| apart.kind).filter(|kind| {
            hint.holds.is_none()
                || !matches!(
                    kind,
                    PlaceKind::Floor
                        | PlaceKind::Room
                        | PlaceKind::Closet
                        | PlaceKind::Store
                        | PlaceKind::Rack
                )
        });
        let kind_said = by_name.or(hint.kind);
        let right_kind = |of: &Ref| {
            self.around.records.row(of).is_some_and(|row| {
                row.place()
                    .is_some_and(|place| Some(place.kind) == hint.kind)
            })
        };
        let mut found = self.called(text);
        // `B` under *Building* is no rack of that name.
        if hint.kind.is_some() && (bare || found.iter().any(right_kind)) {
            found.retain(right_kind);
        }
        let mut found = self.under(parent, found);
        if found.is_empty()
            && let Some(kind) = kind_said
        {
            let core = apart
                .as_ref()
                .map_or_else(|| core(text), |apart| apart.core.clone());
            let alike = self.there.get(&(kind, core)).cloned().unwrap_or_default();
            found = self.under(parent, alike);
        }
        if let [one] = found.as_slice() {
            return Got::Is(Spot::There(one.clone()));
        }
        let kind = kind_said.or(hint.holds).unwrap_or_else(|| {
            let parent = parent.and_then(|parent| self.kind(parent));
            guess_kind(text, parent)
        });
        let core = apart
            .as_ref()
            .map_or_else(|| core(text), |apart| apart.core.clone());
        // `Building A / 1`: once it is clear that a floor is meant, it may be
        // the one that is there.
        if bare && kind_said.is_none() && parent.is_some() {
            let alike = self.there.get(&(kind, core.clone())).cloned();
            if let [one] = self.under(parent, alike.unwrap_or_default()).as_slice() {
                return Got::Is(Spot::There(one.clone()));
            }
        }
        let at = (parent.cloned(), kind, core.clone());
        if let Some(new) = self.new_at.get(&at) {
            return Got::Is(Spot::New(*new));
        }
        let key = format!(
            "{}{}:{}",
            parent
                .map(|parent| format!("{}/", self.key(parent)))
                .unwrap_or_default(),
            kind.word(),
            if core.is_empty() {
                fold(text).key
            } else {
                core
            }
        );
        let near: Vec<Ref> = if found.is_empty() {
            let near = self
                .near
                .nearest(text, &[RefKind::Place])
                .into_iter()
                .map(|known| known.of)
                .filter(|of| self.around.records.lab(of) == self.lab)
                .collect();
            self.under(parent, near)
        } else {
            found.clone()
        };
        if !near.is_empty() {
            let ask = format!("place:{key}");
            asked.push(ask.clone());
            let records = self.around.records;
            let several = !found.is_empty();
            let answer = asks.ask(self.near, &ask, n, || {
                let names: Vec<String> = near.iter().map(|of| records.name(of)).collect();
                let question = Question::new(if several {
                    format!(
                        "There are {} places called “{text}”. Which is meant?",
                        near.len()
                    )
                } else {
                    format!("No place is called “{text}”. Is it {}?", listing(&names, 3))
                });
                let question = near.iter().take(8).fold(question, |question, of| {
                    question.or_in(of.to_string(), records.name(of), records.line(of))
                });
                question
                    .or(NEW, format!("A new place, “{text}”"))
                    .about(text, hint.column)
                    .free(Free::Place)
            });
            match answer.as_deref() {
                None => return Got::Waits,
                Some(NEW) => {}
                Some(answer) => {
                    if let Some(of) = Ref::parse(answer) {
                        return Got::Is(Spot::There(of));
                    }
                    let other = answer.trim_start_matches('=').trim();
                    if depth < 3 && fold(other).key != fold(text).key {
                        return self.look(asks, n, parent, other, hint, asked, depth + 1);
                    }
                }
            }
        }
        self.make(asks, n, parent, text, hint, kind, kind_said, key, at, asked)
    }

    fn key(&self, spot: &Spot) -> String {
        match spot {
            Spot::There(of) => of.to_string(),
            Spot::New(at) => self.new[*at].key.clone(),
        }
    }

    #[allow(clippy::too_many_arguments)] // the second half of `look`
    fn make(
        &mut self,
        asks: &mut Asks<'_>,
        n: u32,
        parent: Option<&Spot>,
        text: &str,
        hint: Hint<'_>,
        kind: PlaceKind,
        kind_said: Option<PlaceKind>,
        key: String,
        at: (Option<Spot>, PlaceKind, String),
        asked: &mut Vec<String>,
    ) -> Got<Spot> {
        let name = if place_name(text).is_none() && is_bare(text) {
            word_for(kind, hint.heading)
                .filter(|_| kind_said.is_some())
                .map_or_else(|| text.to_owned(), |word| format!("{word} {text}"))
        } else {
            lexicon::spelled(text).unwrap_or_else(|| text.to_owned())
        };
        let name = match clean_name("the name of a place", &name) {
            Ok(name) if !name.is_empty() => name,
            Ok(_) => return Got::Nothing,
            Err(problem) => return Got::Not(problem.text),
        };
        let chosen = self.choices.kinds.get(&key).copied();
        let kind = chosen.unwrap_or(kind);
        let parent = match parent {
            Some(parent) => Some(parent.clone()),
            None => match self.top(asks, n, kind, asked) {
                Got::Is(top) => top,
                Got::Waits => return Got::Waits,
                Got::Nothing => None,
                Got::Not(why) => return Got::Not(why),
            },
        };
        self.new.push(NewOne {
            key,
            tmp: format!("p{}", self.new.len() + 1),
            name,
            kind,
            guessed: chosen.is_none() && kind_said.is_none(),
            parent,
            quote: text.to_owned(),
        });
        let new = self.new.len() - 1;
        // Where another row says the site it is in, it is the same building.
        let (_, kind, core) = at.clone();
        self.new_at
            .insert((self.new[new].parent.clone(), kind, core), new);
        self.new_at.insert(at, new);
        Got::Is(Spot::New(new))
    }

    /// What a new place is in, where the list does not say so.
    fn top(
        &mut self,
        asks: &mut Asks<'_>,
        n: u32,
        kind: PlaceKind,
        asked: &mut Vec<String>,
    ) -> Got<Option<Spot>> {
        if kind == PlaceKind::Site {
            return Got::Nothing;
        }
        let records = self.around.records;
        // A store or a car park belongs to a site as a building does.
        if kind.stands_alone() || matches!(kind, PlaceKind::Store | PlaceKind::Area) {
            if self.sites.is_empty() {
                return Got::Nothing;
            }
            let ask = "top".to_owned();
            asked.push(ask.clone());
            let sites = self.sites.clone();
            let answer = asks.ask(self.near, &ask, n, || {
                let question = Question::new("In which site are the new buildings?");
                let mut question = sites
                    .iter()
                    .take(20)
                    .fold(question, |question, of| {
                        question.or_in(of.to_string(), records.name(of), records.line(of))
                    })
                    .or(NONE, "In none, they stand for themselves")
                    .free(Free::Place);
                // With one site there is hardly another answer; it is shown,
                // and one click changes it.
                if let [only] = sites.as_slice() {
                    question = question.taken(only.to_string());
                }
                question
            });
            return in_answer(answer);
        }
        let ask = "within".to_owned();
        asked.push(ask.clone());
        let answer = asks.ask(self.near, &ask, n, || {
            let question = Question::new(
                "Nothing says in which building the new rooms, floors and closets of this list \
                 are. Which is it?",
            );
            let buildings: Vec<Ref> = records
                .all(RefKind::Place)
                .into_iter()
                .filter(|of| records.lab(of) == self.lab)
                .filter(|of| {
                    records.row(of).is_some_and(|row| {
                        row.place()
                            .is_some_and(|place| place.kind == PlaceKind::Building)
                    })
                })
                .take(20)
                .collect();
            buildings
                .iter()
                .fold(question, |question, of| {
                    question.or_in(of.to_string(), records.name(of), records.line(of))
                })
                .or(NONE, "In none")
                .free(Free::Place)
        });
        in_answer(answer)
    }

    /// What makes the new places, each with what it needs itself.
    pub fn makers(&self) -> Vec<Shared> {
        self.new
            .iter()
            .map(|new| Shared {
                tmp: new.tmp.clone(),
                op: Op::Place(PlaceOp::Save(SavePlace {
                    tmp: Some(new.tmp.clone()),
                    set: Set::new()
                        .with("name", new.name.as_str())
                        .with("kind", new.kind.word())
                        .with_some(
                            "parent",
                            new.parent.as_ref().map(|parent| self.said(parent).0),
                        ),
                    ..SavePlace::default()
                })),
                needs: new
                    .parent
                    .as_ref()
                    .map(|parent| self.needs(parent))
                    .unwrap_or_default(),
                quote: Some(new.quote.clone()),
            })
            .collect()
    }

    /// The new places as they are shown, without the rows that need them.
    pub fn shown(&self) -> Vec<(String, NewPlace)> {
        self.new
            .iter()
            .enumerate()
            .map(|(at, new)| {
                let spot = Spot::New(at);
                let above = self.up(&spot).len() - 1;
                (
                    new.tmp.clone(),
                    NewPlace {
                        key: new.key.clone(),
                        name: new.name.clone(),
                        kind: new.kind,
                        guessed: new.guessed,
                        path: new
                            .parent
                            .as_ref()
                            .map(|parent| self.path(parent))
                            .unwrap_or_default(),
                        parent: match &new.parent {
                            Some(Spot::New(parent)) => Some(self.new[*parent].key.clone()),
                            _ => None,
                        },
                        depth: u32::try_from(above).unwrap_or(0),
                        rows: 0,
                        first: 0,
                    },
                )
            })
            .collect()
    }
}

fn in_answer(answer: Option<String>) -> Got<Option<Spot>> {
    match answer.as_deref() {
        None => Got::Waits,
        Some(answer) => Got::Is(Ref::parse(answer).map(Spot::There)),
    }
}
