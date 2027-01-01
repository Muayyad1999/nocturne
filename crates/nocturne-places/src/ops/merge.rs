//! Two places that are one.

use nocturne_cabling::ident::{Names, Ref, same_name};
use nocturne_cabling::model::{Alias, Body, MAX_SECRETS, Place, Secret};
use nocturne_cabling::op::{MergePlaces, Op, PlaceOp, WhichOne};
use nocturne_cabling::rules::{Code, Problem, listing};
use serde_json::{Map, Value};

use super::names::From;
use super::{Doing, Stop, stop};

/// A text in the vault that belongs to another record from now on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretMove {
    pub from: Ref,
    pub from_name: String,
    pub to: Ref,
    pub to_name: String,
}

/// What the place that stays never takes over: what it is and where, and what
/// is put together field by field below.
const OWN: &[&str] = &[
    "name", "kind", "parent", "rank", "closed", "code", "aliases", "notes", "fields", "access",
    "notices", "secrets", "src", "checked", "lab_id",
];

impl Doing<'_> {
    pub(super) fn place_merge(&mut self, op: &MergePlaces) -> Result<Ref, Stop> {
        let keep = self.place(&op.keep, &From::default())?;
        let gone = self.place(&op.drop, &From::default())?;
        self.unchanged(&keep, op.rev)?;
        if keep == gone {
            return Err(stop(Code::InItself, "That is one place already."));
        }
        if self.view().above(&keep).contains(&gone) {
            return Err(stop(
                Code::InItself,
                format!(
                    "{} is in {}. Move it out first, or merge the other way round.",
                    self.name(&keep),
                    self.name(&gone)
                ),
            ));
        }
        let (stays, goes) = (self.a_place(&keep)?, self.a_place(&gone)?);
        let (secrets, moves, lost) = self.whose_secrets(op, &keep, &stays, &gone, &goes)?;
        let mut place = self.together(&stays, &goes);
        place.rec.secrets = secrets;
        for mut row in moves {
            row.to.clone_from(&keep);
            self.moves.push(row);
        }
        if !lost.is_empty() {
            self.say(
                Code::ForGood,
                format!("{} cannot be brought back.", listing(&lost, 4)),
            );
        }
        self.write(&keep, Body::Place(place));
        for child in self.draft.records().children(Some(&gone)).to_vec() {
            let mut child_place = self.a_place(&child)?;
            child_place.parent = if child == keep {
                goes.parent.clone()
            } else {
                Some(keep.clone())
            };
            child_place.rank = 0;
            self.write(&child, Body::Place(child_place));
        }
        for thing in self.draft.records().things(Some(&gone)).to_vec() {
            if let Some(mut gear) = self.view().gear(&thing).cloned() {
                gear.place = Some(keep.clone());
                self.write_gear(&thing, gear);
            }
        }
        self.unname(&gone, Some(&keep));
        self.draft.remove(&gone);
        self.merged = Some((gone, keep.clone()));
        Ok(keep)
    }

    /// Everything of both: where only one says something, that; the names of
    /// the one that goes stay names of the one that stays.
    fn together(&self, stays: &Place, goes: &Place) -> Place {
        let at = self.moment.at;
        let (mut both, mut other) = (as_fields(stays), as_fields(goes));
        for field in OWN {
            other.remove(*field);
        }
        for (field, value) in other {
            both.entry(field).or_insert(value);
        }
        let mut place: Place =
            serde_json::from_value(Value::Object(both)).unwrap_or_else(|_| stays.clone());
        for (key, value) in &goes.rec.fields {
            place
                .rec
                .fields
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
        if let Some(from) = &goes.access {
            let access = place.access.get_or_insert_default();
            for (field, from) in [
                (&mut access.key, &from.key),
                (&mut access.card, &from.card),
                (&mut access.hours, &from.hours),
                (&mut access.rules, &from.rules),
                (&mut access.breaker, &from.breaker),
                (&mut access.light, &from.light),
            ] {
                if field.is_none() {
                    field.clone_from(from);
                }
            }
            for (field, from) in [
                (&mut access.holder, &from.holder),
                (&mut access.deputy, &from.deputy),
            ] {
                if field.is_none() {
                    field.clone_from(from);
                }
            }
            for whom in &from.call {
                if !access.call.contains(whom) {
                    access.call.push(whom.clone());
                }
            }
        }
        place.notices.extend(
            goes.notices
                .iter()
                .filter(|notice| !stays.notices.contains(notice))
                .cloned(),
        );
        place.rec.notes = match (&stays.rec.notes, &goes.rec.notes) {
            (Some(a), Some(b)) if a != b => Some(format!("{a}\n{b}")),
            (a, b) => a.clone().or_else(|| b.clone()),
        };
        // By whatever it was called, it is found here now.
        let was = |name: &str| Alias {
            name: name.to_owned(),
            until: Some(at),
        };
        let mut names = vec![was(&goes.rec.name)];
        names.extend(goes.rec.aliases.iter().cloned());
        names.extend(goes.rec.code.as_deref().map(was));
        for (old, now) in [(&goes.short, &place.short), (&goes.number, &place.number)] {
            if old != now {
                names.extend(old.as_deref().map(was));
            }
        }
        for alias in names {
            let already = same_name(&alias.name, &place.rec.name)
                || place
                    .rec
                    .aliases
                    .iter()
                    .any(|other| same_name(&other.name, &alias.name));
            if !already {
                place.rec.aliases.push(alias);
            }
        }
        place
    }

    /// Of two codes of one name one is right, and nobody here knows which.
    fn whose_secrets(
        &self,
        op: &MergePlaces,
        keep: &Ref,
        stays: &Place,
        gone: &Ref,
        goes: &Place,
    ) -> Result<(Vec<Secret>, Vec<SecretMove>, Vec<String>), Stop> {
        let mut secrets = stays.rec.secrets.clone();
        let (mut moves, mut lost, mut open) = (Vec::new(), Vec::new(), Vec::new());
        for theirs in &goes.rec.secrets {
            let moved = |to_name: &str| SecretMove {
                from: gone.clone(),
                from_name: theirs.name.clone(),
                to: keep.clone(),
                to_name: to_name.to_owned(),
            };
            let Some(own) = secrets
                .iter_mut()
                .find(|own| same_name(&own.name, &theirs.name))
            else {
                moves.push(moved(&theirs.name));
                secrets.push(theirs.clone());
                continue;
            };
            let said = op
                .secrets
                .iter()
                .find(|(name, _)| same_name(name, &own.name));
            match said {
                Some((_, WhichOne::Keep)) => {
                    lost.push(format!("“{}” of {}", theirs.name, goes.rec.name));
                }
                Some((_, WhichOne::Drop)) => {
                    lost.push(format!("“{}” of {}", own.name, stays.rec.name));
                    moves.push(moved(&own.name));
                    own.changed_at = theirs.changed_at;
                    own.by = theirs.by.clone();
                    own.wifi = theirs.wifi;
                }
                None => open.push(own.name.clone()),
            }
        }
        if !open.is_empty() {
            let (a, b) = (&stays.rec.name, &goes.rec.name);
            let mut problem = Problem::new(
                Code::Secrets,
                format!("{}: that of {a} or of {b}?", listing(&open, 4)),
            );
            for (whose, which) in [(a, WhichOne::Keep), (b, WhichOne::Drop)] {
                let mut answered = op.clone();
                answered
                    .secrets
                    .extend(open.iter().map(|name| (name.clone(), which)));
                problem = problem.offer(
                    format!("That of {whose}"),
                    Op::Place(PlaceOp::Merge(answered)),
                );
            }
            return Err(Box::new(problem));
        }
        if secrets.len() > MAX_SECRETS {
            return Err(stop(
                Code::Secrets,
                format!(
                    "Together they would have {} codes and passwords; {MAX_SECRETS} is the most.",
                    secrets.len()
                ),
            ));
        }
        Ok((secrets, moves, lost))
    }
}

fn as_fields(place: &Place) -> Map<String, Value> {
    match serde_json::to_value(place) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    }
}
