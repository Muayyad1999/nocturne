//! Places: made, changed, moved, removed.

use nocturne_app::util::new_id;
use nocturne_cabling::ident::{Names, Ref, RefKind, fold, guess_kind};
use nocturne_cabling::model::{Accepted, At, Body, End, Place, PlaceKind};
use nocturne_cabling::op::{Contents, MovePlace, Op, PlaceOp, RemovePlace, SavePlace};
use nocturne_cabling::rules::{Code, listing};
use serde_json::Value;

use super::names::From;
use super::{Doing, Stop, counted, stop};

/// The distance between two in an order, so that a third fits between them
/// without anybody else having to move.
const GAP: i64 = 1_024;

impl Doing<'_> {
    pub(super) fn place_save(&mut self, op: &SavePlace) -> Result<Ref, Stop> {
        let known = match &op.of {
            Some(said) => Some(self.place(said, &From::default())?),
            None => None,
        };
        let from = match &known {
            Some(of) => {
                self.unchanged(of, op.rev)?;
                self.from(of)
            }
            None => From::default(),
        };
        let mut set = self.fields::<Place>(&op.set, &from)?;
        // Closed is said as yes or no, and kept as since when.
        let closed = set.0.remove("closed");
        let before = known.as_ref().and_then(|of| self.view().place(of).cloned());
        let mut place = self.onto(&set, &before.clone().unwrap_or_default())?;
        if place.rec.name.is_empty() {
            return Err(stop(Code::NoName, "A place needs a name."));
        }
        match closed {
            None => {}
            Some(Value::Bool(true)) => {
                place.closed = place.closed.or(Some(self.moment.at));
            }
            Some(Value::Bool(false) | Value::Null) => place.closed = None,
            Some(_) => {
                return Err(stop(
                    Code::WrongValue,
                    "Closed is yes or no: `true` or `false`.",
                ));
            }
        }
        if set.get("kind").is_none() && before.is_none() {
            let parent = place
                .parent
                .as_ref()
                .and_then(|parent| self.view().place(parent).map(|parent| parent.kind));
            place.kind = guess_kind(&place.rec.name, parent);
        }
        if let Some(accepted) = &mut place.accepted
            && before
                .as_ref()
                .is_none_or(|before| before.accepted.as_ref() != Some(accepted))
        {
            // Whoever says so is whoever sends it, now.
            *accepted = Accepted {
                at: self.moment.at,
                by: self.moment.who.clone(),
                open: accepted.open.take(),
            };
        }
        self.tidy(
            before.as_ref().map(|before| &before.rec),
            &mut place.rec,
            &set,
        )?;
        let of = known.unwrap_or_else(|| Ref::place(&new_id()));
        let parent = place.parent.clone();
        if before
            .as_ref()
            .is_some_and(|before| before.parent != parent)
        {
            // Its rank was one among the old siblings.
            place.rank = 0;
        }
        let is_named = before
            .as_ref()
            .is_none_or(|before| before.rec.name != place.rec.name);
        if is_named {
            self.same_name_elsewhere(&of, &place);
        }
        self.write(&of, Body::Place(place));
        if let Some(before) = &op.before {
            let near = match &parent {
                Some(parent) => self.from(parent),
                None => From::default(),
            };
            let before = self.place(before, &near)?;
            self.order(&of, &before)?;
        }
        Ok(of)
    }

    pub(super) fn place_move(&mut self, op: &MovePlace) -> Result<Ref, Stop> {
        let to = match &op.to {
            Some(said) => Some(self.place(said, &From::default())?),
            None => None,
        };
        let of = self.place(&op.of, &From::default())?;
        self.unchanged(&of, op.rev)?;
        let mut place = self.a_place(&of)?;
        if place.parent != to {
            place.parent.clone_from(&to);
            place.rank = 0;
        }
        self.write(&of, Body::Place(place));
        if let Some(before) = &op.before {
            let near = match &to {
                Some(to) => self.from(to),
                None => From::default(),
            };
            let before = self.place(before, &near)?;
            self.order(&of, &before)?;
        }
        Ok(of)
    }

    pub(super) fn a_place(&self, of: &Ref) -> Result<Place, Stop> {
        self.view()
            .place(of)
            .cloned()
            .ok_or_else(|| stop(Code::NotFound, format!("{} is gone.", self.name(of))))
    }

    /// Put it before one of its siblings.
    fn order(&mut self, of: &Ref, before: &Ref) -> Result<(), Stop> {
        let parent = self.view().inside(of);
        if self.view().inside(before) != parent || of == before {
            let whom = match &parent {
                Some(parent) => format!("in {}", self.name(parent)),
                None => "at the top".into(),
            };
            return Err(stop(
                Code::NotThat,
                format!(
                    "{} cannot stand before {}, because that is not {whom}.",
                    self.name(of),
                    self.name(before)
                ),
            ));
        }
        let mut row = self.view().children(parent.as_ref());
        row.retain(|sibling| sibling != of);
        let at = row
            .iter()
            .position(|sibling| sibling == before)
            .unwrap_or(0);
        let rank =
            |doing: &Doing<'_>, of: &Ref| doing.view().place(of).map_or(0, |place| place.rank);
        let right = rank(self, before);
        let left = at
            .checked_sub(1)
            .map_or(right - 2 * GAP, |at| rank(self, &row[at]));
        let is_ordered = row.iter().all(|sibling| rank(self, sibling) != 0);
        let between = left + (right - left) / 2;
        let own = rank(self, of);
        if is_ordered && left < own && own < right {
            return Ok(());
        }
        if is_ordered && left < between && between < right && between != 0 {
            return self.rank(of, between);
        }
        row.insert(at, of.clone());
        for (at, sibling) in row.iter().enumerate() {
            self.rank(sibling, (at as i64 + 1) * GAP)?;
        }
        Ok(())
    }

    fn rank(&mut self, of: &Ref, rank: i64) -> Result<(), Stop> {
        let mut place = self.a_place(of)?;
        place.rank = rank;
        self.write(of, Body::Place(place));
        Ok(())
    }

    /// A second "Closet 2" in another building is right, and worth knowing.
    /// Every building has a "Floor 1", and nobody needs to hear that.
    fn same_name_elsewhere(&mut self, of: &Ref, place: &Place) {
        if !matches!(
            place.kind,
            PlaceKind::Site
                | PlaceKind::Building
                | PlaceKind::Closet
                | PlaceKind::Mast
                | PlaceKind::Outdoor
                | PlaceKind::Store
        ) {
            return;
        }
        let folded = fold(&place.rec.name);
        let other = {
            let view = self.view();
            let lab = place
                .rec
                .lab_id
                .clone()
                .or_else(|| place.parent.as_ref().and_then(|parent| view.lab(parent)));
            folded
                .keys()
                .flat_map(|key| view.called(key))
                .find(|known| {
                    known.of != *of
                        && known.of.is(RefKind::Place)
                        && !known.closed
                        && known.by == nocturne_cabling::ident::By::Name
                        && view.inside(&known.of) != place.parent
                        && view.lab(&known.of) == lab
                })
                .map(|known| view.spelled_path(&known.of))
        };
        if let Some(other) = other {
            self.say(Code::SameNameElsewhere, format!("There is also {other}."));
        }
    }

    pub(super) fn place_remove(&mut self, op: &RemovePlace) -> Result<Ref, Stop> {
        let of = self.place(&op.of, &From::default())?;
        self.unchanged(&of, op.rev)?;
        let (below, things) = {
            let view = self.view();
            let below = view.below(&of);
            let things: Vec<Ref> = std::iter::once(&of)
                .chain(&below)
                .flat_map(|at| view.records.things(Some(at)).to_vec())
                .collect();
            (below, things)
        };
        if !(below.is_empty() && things.is_empty()) && op.contents == Contents::Refuse {
            let mut what = Vec::new();
            if !below.is_empty() {
                what.push(counted(below.len(), "place"));
            }
            if !things.is_empty() {
                what.push(counted(things.len(), "thing"));
            }
            let label = if things.is_empty() {
                "Remove it with everything in it"
            } else {
                "Remove it; the things go to Without a place"
            };
            return Err(Box::new(
                nocturne_cabling::rules::Problem::new(
                    Code::HasContents,
                    format!("{} has {} in it.", self.name(&of), what.join(" and ")),
                )
                .offer(
                    label,
                    Op::Place(PlaceOp::Remove(RemovePlace {
                        of: (&of).into(),
                        rev: op.rev,
                        contents: Contents::Lift,
                    })),
                ),
            ));
        }
        if !below.is_empty() {
            let names: Vec<String> = below.iter().map(|at| self.name(at)).collect();
            self.say(
                Code::AlsoGoes,
                format!(
                    "With it {} removed: {}.",
                    if names.len() == 1 { "is" } else { "are" },
                    listing(&names, 6)
                ),
            );
        }
        for thing in &things {
            self.lift(thing);
        }
        if !things.is_empty() {
            self.say(
                Code::AlsoGoes,
                format!("{} to Without a place.", goes(things.len(), "thing")),
            );
        }
        let gone: Vec<Ref> = below.into_iter().rev().chain([of.clone()]).collect();
        self.secrets_go(&gone);
        for place in &gone {
            self.unname(place, None);
            self.draft.remove(place);
        }
        Ok(of)
    }

    /// Without a place, and so not anywhere in it either.
    fn lift(&mut self, thing: &Ref) {
        let Some(mut gear) = self.view().gear(thing).cloned() else {
            return;
        };
        gear.place = None;
        gear.at = None;
        self.write_gear(thing, gear);
    }

    /// What is kept in the vault for these goes with them, and no Undo brings
    /// it back.
    pub(super) fn secrets_go(&mut self, gone: &[Ref]) {
        let secrets: Vec<String> = gone
            .iter()
            .flat_map(|of| {
                let rec = self.view().records.row(of).and_then(|row| row.body.rec());
                let name = self.name(of);
                rec.map(|rec| rec.secrets.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .map(move |secret| format!("“{}” of {name}", secret.name))
            })
            .collect();
        if !secrets.is_empty() {
            self.say(
                Code::ForGood,
                format!(
                    "{} of its codes and passwords {} with it for good: {}.",
                    secrets.len(),
                    if secrets.len() == 1 { "goes" } else { "go" },
                    listing(&secrets, 4)
                ),
            );
        }
    }

    /// Nobody names it any more, or everybody names another one instead.
    pub(super) fn unname(&mut self, gone: &Ref, instead: Option<&Ref>) {
        for who in self.draft.records().named_by(gone).to_vec() {
            let Some(row) = self.draft.records().row(&who).cloned() else {
                continue;
            };
            let mut body = row.body.clone();
            if let Some(rec) = body.rec_mut() {
                change(&mut rec.owner, gone, instead);
            }
            match &mut body {
                Body::Place(place) => {
                    if let Some(access) = &mut place.access {
                        change(&mut access.holder, gone, instead);
                        change(&mut access.deputy, gone, instead);
                        change_all(&mut access.call, gone, instead);
                        if access.is_blank() {
                            place.access = None;
                        }
                    }
                }
                Body::Gear(gear) => {
                    change_all(&mut gear.sees, gone, instead);
                    if let Some(At::On { on, .. }) = &mut gear.at
                        && on == gone
                    {
                        match instead {
                            Some(instead) => on.clone_from(instead),
                            None => gear.at = None,
                        }
                    }
                }
                Body::Cable(cable) => {
                    change_all(&mut cable.route, gone, instead);
                    for line in &mut cable.lines {
                        for end in [&mut line.a, &mut line.b].into_iter().flatten() {
                            if let End::Text { place, .. } = end {
                                change(place, gone, instead);
                            }
                        }
                    }
                }
                Body::Remark(remark) => {
                    match instead {
                        Some(instead) if remark.of == *gone => remark.of.clone_from(instead),
                        // A remark about nothing says nothing.
                        None if remark.of == *gone
                            || remark.of.gear_of_port().as_ref() == Some(gone) =>
                        {
                            self.draft.remove(&who);
                            continue;
                        }
                        _ => {}
                    }
                    change_all(&mut remark.photos, gone, instead);
                }
                Body::Port(_) | Body::Contact(_) | Body::Decision(_) => {}
            }
            if let Body::Gear(gear) = body {
                self.write_gear(&who, gear);
            } else {
                self.write(&who, body);
            }
        }
    }
}

fn change(field: &mut Option<Ref>, gone: &Ref, instead: Option<&Ref>) {
    if field.as_ref() == Some(gone) {
        *field = instead.cloned();
    }
}

fn change_all(field: &mut Vec<Ref>, gone: &Ref, instead: Option<&Ref>) {
    let there = instead.is_some_and(|instead| field.contains(instead));
    match instead {
        Some(instead) if !there => {
            for of in field.iter_mut().filter(|of| *of == gone) {
                of.clone_from(instead);
            }
        }
        _ => field.retain(|of| of != gone),
    }
}

/// `4 things go`, `1 thing goes`.
pub(super) fn goes(count: usize, one: &str) -> String {
    format!(
        "{} {}",
        counted(count, one),
        if count == 1 { "goes" } else { "go" }
    )
}
