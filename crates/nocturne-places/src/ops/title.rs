//! What the history says of a list.
//!
//! A title names records and fields and never what stands in them: it goes
//! into the audit trail too, which nobody can rewrite. For the same reason it
//! never has the name of a person to call.

use std::collections::{BTreeSet, HashSet};

use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Body, Row};
use nocturne_cabling::op::{CableOp, ContactOp, GearOp, Op, PlaceOp, PortOp};
use nocturne_cabling::rules::listing;
use serde_json::Value;

use super::{Outcome, counted};
use crate::door::{Item, Status};
use crate::picture::{Change, View};

/// Longer than this no title is made; what the others did stands in the step.
const PARTS: usize = 3;

/// A field in a sentence: "the address", "who sits there".
pub fn field_words(path: &str) -> String {
    let words = match path {
        "name" => "the name",
        "aliases" => "the other names",
        "notes" => "the notes",
        "fields" => "fields of your own",
        "code" => "the code",
        "owner" => "whose it is",
        "keep_off" => "“do not touch”",
        "watch" => "whether it is watched",
        "kind" => "the kind",
        "parent" | "place" => "the place",
        "short" => "the short name",
        "number" => "the number",
        "closed" => "whether it is closed",
        "address" => "the address",
        "room" => "the room",
        "geo" => "the position",
        "notices" => "the notices at the door",
        "defaults" => "the usual cords",
        "frame" => "the frame",
        "pattern" => "the pattern of its names",
        "accepted" => "the handover",
        "duct" => "the duct",
        "access" => "how one gets in and whom to call",
        "access.holder" => "who has the key",
        "access.deputy" => "the deputy",
        "access.call" | "access.call[]" => "whom to call",
        "phone" => "the phone number",
        "private" => "whether it is private",
        "at" => "where exactly it is",
        "at.on" => "what it stands on",
        "nowhere" => "that it has no place",
        "state" => "whether it is in use",
        "model" => "the model",
        "ports" => "how many ports it has",
        "serial" => "the serial number",
        "asset" => "the asset number",
        "macs" => "the MAC addresses",
        "device_id" => "which device of the inventory it is",
        "belongs" => "whom it belongs to",
        "use" => "what it is for",
        "slide" => "the slide switch",
        "budget_w" => "the power it gives",
        "needs_w" => "the power it takes",
        "volts" => "the voltage",
        "rating" => "the rating",
        "weight_g" => "the weight",
        "mount" => "how it is mounted",
        "handoff" => "the provider's line",
        "sees" | "sees[]" => "what it looks at",
        "away" => "where it is lent to",
        "through" => "which front leads to which rear",
        "hold" => "what it is kept for",
        "dates" => "the dates",
        "label" => "the label",
        "printed" => "what is printed on the front",
        "sits" => "who sits there",
        "vlan" => "the VLAN",
        "mark" => "the mark",
        "for" => "what it is reserved for",
        "until" => "until when",
        "why" => "the reason",
        "sleeper" => "that it is used rarely",
        "one_building" => "that all behind it is in one building",
        "look" => "the colour, type and length",
        "metre_marks" => "the metre marks",
        "length_from" => "where the length comes from",
        "loops_mm" => "the spare loops",
        "bundle" => "the bundle",
        "route" | "route[]" => "the way it takes",
        "sticker" => "the sticker",
        "strands" => "the strands",
        "tests" => "the tests",
        "between" => "what is between its ends",
        "lines" => "what it connects",
        "secrets" => "codes and passwords",
        "rank" => "the order",
        "lab_id" => "the lab",
        "do" => "the decision",
        "text" => "the text",
        "photos" => "the photographs",
        "site" => "the Site it has in the inventory",
        "of" => "what it is about",
        other => return format!("“{other}”"),
    };
    words.to_owned()
}

/// The fields two bodies differ in, by their names; what wrote it and when is
/// none.
pub fn fields_that_differ(before: Option<&Body>, after: Option<&Body>) -> Vec<String> {
    let fields = |body: Option<&Body>| match body.map(Body::to_value) {
        Some(Value::Object(fields)) => fields,
        _ => Default::default(),
    };
    let (before, after) = (fields(before), fields(after));
    let all: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    all.into_iter()
        .filter(|field| !matches!(field.as_str(), "src" | "checked"))
        .filter(|field| before.get(*field) != after.get(*field))
        .cloned()
        .collect()
}

/// What belongs together in one title: what was done, and to what kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    AddedPlace,
    ChangedPlace,
    MovedPlace,
    Merged,
    RemovedPlace,
    AddedContact,
    ChangedContact,
    RemovedContact,
    AddedGear,
    ChangedGear,
    Put,
    Nowhere,
    OutOfPlace,
    Retired,
    RemovedGear,
    WrotePorts,
    Connected,
    ChangedCable,
    MovedEnd,
    TookOut,
    Decided,
    Remarked,
}

fn what(op: &Op, status: Status) -> Option<Did> {
    let is_new = status == Status::New;
    Some(match op {
        Op::Place(PlaceOp::Save(_)) if is_new => Did::AddedPlace,
        Op::Place(PlaceOp::Save(_)) => Did::ChangedPlace,
        Op::Place(PlaceOp::Move(_)) => Did::MovedPlace,
        Op::Place(PlaceOp::Merge(_)) => Did::Merged,
        Op::Place(PlaceOp::Remove(_)) => Did::RemovedPlace,
        Op::Contact(ContactOp::Save(_)) if is_new => Did::AddedContact,
        Op::Contact(ContactOp::Save(_)) => Did::ChangedContact,
        Op::Contact(ContactOp::Remove(_)) => Did::RemovedContact,
        // The first thing written about a device is a new row, and not a new
        // device.
        Op::Gear(GearOp::Save(op)) if op.of.is_none() => Did::AddedGear,
        Op::Gear(GearOp::Save(op)) => {
            let only = |field: &str| matches!(field, "place" | "at" | "nowhere");
            let says = |field: &str| op.set.get(field).map(|value| !value.is_null());
            if op.set.0.keys().all(|field| only(field)) {
                put(says("place"), says("nowhere")).unwrap_or(Did::ChangedGear)
            } else {
                Did::ChangedGear
            }
        }
        Op::Gear(GearOp::Put(op)) => put(Some(op.place.is_some()), Some(op.nowhere.is_some()))?,
        Op::Gear(GearOp::Retire(_)) => Did::Retired,
        Op::Gear(GearOp::Remove(_)) => Did::RemovedGear,
        Op::Port(PortOp::Write(_)) => Did::WrotePorts,
        Op::Cable(CableOp::Connect(_)) if is_new => Did::Connected,
        Op::Cable(CableOp::Connect(_)) => Did::MovedEnd,
        Op::Cable(CableOp::Save(_)) => Did::ChangedCable,
        Op::Cable(CableOp::MoveEnd(_)) => Did::MovedEnd,
        Op::Cable(CableOp::Remove(_)) => Did::TookOut,
        Op::Settle(_) => Did::Decided,
        Op::Remark(_) => Did::Remarked,
        _ => return None,
    })
}

/// Whether each was named, and whether it was given or taken away.
fn put(place: Option<bool>, nowhere: Option<bool>) -> Option<Did> {
    match (place, nowhere) {
        (Some(true), _) => Some(Did::Put),
        (_, Some(true)) => Some(Did::Nowhere),
        (Some(false), _) => Some(Did::OutOfPlace),
        _ => None,
    }
}

/// A sentence for the list: "Put 40 things into Building B", "Added Closet 2A
/// and connected 24 cables".
pub fn title_of(
    items: &[Item],
    outcomes: &[Outcome],
    changes: &[Change],
    before: View<'_>,
    after: View<'_>,
) -> String {
    let mut parts: Vec<(Did, Vec<&Ref>)> = Vec::new();
    for (item, outcome) in items.iter().zip(outcomes) {
        if !matches!(outcome.status, Status::New | Status::Changed) {
            continue;
        }
        let Some(did) = what(&item.op, outcome.status) else {
            continue;
        };
        match parts.iter_mut().find(|(other, _)| *other == did) {
            Some((_, all)) => all.extend(&outcome.of),
            None => parts.push((did, outcome.of.iter().collect())),
        }
    }
    let says = Says {
        changes,
        before,
        after,
    };
    let mut said: Vec<String> = parts
        .iter()
        .take(PARTS)
        .map(|(did, all)| {
            let mut all: Vec<&Ref> = all.clone();
            all.sort();
            all.dedup();
            says.one(*did, &all)
        })
        .collect();
    if parts.len() > PARTS {
        said.push(format!("{} more", parts.len() - PARTS));
    }
    for part in said.iter_mut().skip(1) {
        // Only a word of ours comes first in each of them.
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            *part = first.to_lowercase().chain(chars).collect();
        }
    }
    listing(&said, PARTS + 1)
}

struct Says<'a> {
    changes: &'a [Change],
    before: View<'a>,
    after: View<'a>,
}

impl Says<'_> {
    fn one(&self, did: Did, all: &[&Ref]) -> String {
        let one = |word: &str| self.these(all, word);
        match did {
            // Building, floors and closets in one go are in as many places as
            // they are themselves.
            Did::AddedPlace => match self.places(all).as_slice() {
                [Some(place)] => format!("Added {} in {}", one("place"), self.after.name(place)),
                _ => format!("Added {}", one("place")),
            },
            Did::ChangedPlace => format!("Changed {} of {}", self.fields(all), one("place")),
            Did::MovedPlace => format!("Moved {}{}", one("place"), self.whereabouts(all, " to ")),
            Did::Merged => format!("Merged into {}", one("place")),
            Did::RemovedPlace => format!("Removed {}", one("place")),
            Did::AddedContact => format!("Added {}", people(all)),
            Did::ChangedContact => format!("Changed {} of {}", self.fields(all), people(all)),
            Did::RemovedContact => format!("Removed {}", people(all)),
            Did::AddedGear => format!("Added {}{}", one("thing"), self.whereabouts(all, " in ")),
            Did::ChangedGear => format!("Changed {} of {}", self.fields(all), one("thing")),
            Did::Put => format!("Put {}{}", one("thing"), self.whereabouts(all, " into ")),
            Did::Nowhere if all.len() == 1 => format!("Said that {} has no place", one("thing")),
            Did::Nowhere => format!("Said that {} have no place", one("thing")),
            Did::OutOfPlace if all.len() == 1 => format!("Took {} out of its place", one("thing")),
            Did::OutOfPlace => format!("Took {} out of their places", one("thing")),
            Did::Retired => format!("Took {} out of service", one("thing")),
            Did::RemovedGear => format!("Removed what was written about {}", one("thing")),
            Did::WrotePorts => format!("Changed {} of {}", self.fields(all), self.ports(all)),
            Did::Connected => match all {
                [one] => format!("Connected {}", self.ends(one)),
                _ => format!("Connected {}", self.cables(all)),
            },
            Did::ChangedCable => format!("Changed {} of {}", self.fields(all), one("cable")),
            Did::MovedEnd => format!("Plugged in {} elsewhere", one("cable")),
            Did::TookOut => format!("Took out {}", one("cable")),
            Did::Decided => match all.len() {
                1 => "Decided about a finding".into(),
                count => format!("Decided about {}", counted(count, "finding")),
            },
            Did::Remarked => match all {
                [one] => format!("Left {}", self.name(one)),
                _ => format!("Left {}", counted(all.len(), "remark")),
            },
        }
    }

    fn row(&self, of: &Ref) -> Option<&Row> {
        self.changes
            .iter()
            .find(|change| change.of == *of)
            .and_then(Change::row)
            .map(AsRef::as_ref)
    }

    /// By the name it has afterwards; what is gone by the one it had.
    fn name(&self, of: &Ref) -> String {
        if self.after.canonical(of).is_some() {
            self.after.name(of)
        } else {
            self.before.name(of)
        }
    }

    fn these(&self, all: &[&Ref], word: &str) -> String {
        match all {
            [one] => self.name(one),
            _ => counted(all.len(), word),
        }
    }

    /// The places they are in, each once; `None` for what is in none.
    fn places(&self, all: &[&Ref]) -> Vec<Option<Ref>> {
        let mut places: Vec<Option<Ref>> = all.iter().map(|of| self.after.inside(of)).collect();
        places.sort();
        places.dedup();
        places
    }

    /// Where they went, if that is one place; how many it is otherwise.
    fn whereabouts(&self, all: &[&Ref], word: &str) -> String {
        match self.places(all).as_slice() {
            [Some(place)] => format!("{word}{}", self.after.name(place)),
            [] | [None] => String::new(),
            several => format!(
                "{word}{}",
                counted(several.iter().flatten().count(), "place")
            ),
        }
    }

    /// Which fields, where that can still be read.
    fn fields(&self, all: &[&Ref]) -> String {
        let mut fields: BTreeSet<String> = BTreeSet::new();
        let all: HashSet<&Ref> = all.iter().copied().collect();
        for change in self
            .changes
            .iter()
            .filter(|change| all.contains(&change.of))
        {
            fields.extend(fields_that_differ(
                change.before.as_ref().map(|row| &row.body),
                change.after.as_ref().map(|row| &row.body),
            ));
        }
        // An old name that is kept is no change anybody made.
        if fields.contains("name") || fields.contains("code") || fields.contains("number") {
            fields.remove("aliases");
        }
        match fields.len() {
            0 => "something".into(),
            1..=3 => {
                let words: Vec<String> = fields.iter().map(|field| field_words(field)).collect();
                listing(&words, 3)
            }
            count => counted(count, "field"),
        }
    }

    fn ports(&self, all: &[&Ref]) -> String {
        match all {
            [one] => self.name(one),
            _ => {
                let mut things: Vec<Ref> =
                    all.iter().filter_map(|port| port.gear_of_port()).collect();
                things.sort();
                things.dedup();
                let of = match things.as_slice() {
                    [one] => self.name(one),
                    _ => counted(things.len(), "thing"),
                };
                format!("{} of {of}", counted(all.len(), "port"))
            }
        }
    }

    fn ends(&self, of: &Ref) -> String {
        match self.row(of).map(|row| &row.body) {
            Some(Body::Cable(cable)) => self.after.between(cable),
            _ => self.name(of),
        }
    }

    /// "24 cables between SW-B2 and Panel A".
    fn cables(&self, all: &[&Ref]) -> String {
        let mut things: Vec<Ref> = all
            .iter()
            .filter_map(|of| self.after.cable(of))
            .flat_map(|cable| cable.things())
            .collect();
        things.sort();
        things.dedup();
        let cables = counted(all.len(), "cable");
        match things.as_slice() {
            [one] => format!("{cables} at {}", self.name(one)),
            [one, other] => {
                format!(
                    "{cables} between {} and {}",
                    self.name(one),
                    self.name(other)
                )
            }
            _ => cables,
        }
    }
}

/// Never by name: a title stands in the audit trail for ever.
fn people(all: &[&Ref]) -> String {
    match all.len() {
        1 => "a contact".into(),
        count => counted(count, "contact"),
    }
}

/// Whether a record's name is a person's.
pub fn is_a_person(of: &Ref) -> bool {
    of.is(RefKind::Contact)
}
