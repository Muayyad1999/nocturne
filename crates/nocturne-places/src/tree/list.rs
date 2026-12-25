//! The whole tree, and how many are how in each part of it.

use std::collections::HashMap;

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppResult};
use nocturne_cabling::ident::{Names, Ref};
use nocturne_cabling::model::{PlaceKind, Tone};
use serde::Serialize;

use crate::picture::{self, States, View};

#[derive(Clone, Debug, Serialize)]
pub struct PlaceRow {
    pub id: String,
    #[serde(rename = "ref")]
    pub of: Ref,
    pub kind: PlaceKind,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// Other names it has or had: the page finds it as one types.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lab_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<i64>,
    pub devices: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worst: Option<Tone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub units: Option<u32>,
}

impl PlaceRow {
    pub fn of(view: &View<'_>, of: &Ref, tally: &Tally) -> Option<PlaceRow> {
        let place = view.place(of)?;
        let states = tally.at(of);
        Some(PlaceRow {
            id: of.id().to_owned(),
            of: of.clone(),
            kind: place.kind,
            name: place.rec.name.clone(),
            short: place.short.clone(),
            number: place.number.clone(),
            also: place
                .rec
                .aliases
                .iter()
                .map(|alias| alias.name.clone())
                .collect(),
            parent: place.parent.clone(),
            rank: (place.rank != 0).then_some(place.rank),
            lab_id: place.rec.lab_id.clone(),
            closed: place.closed,
            devices: states.all(),
            worst: states.worst(),
            units: place.frame.as_ref().map(|frame| frame.units),
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Unreadable {
    #[serde(rename = "ref")]
    pub of: String,
    pub why: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaceList {
    pub places: Vec<PlaceRow>,
    pub without_place: usize,
    pub nowhere: usize,
    pub rev: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<Unreadable>,
}

/// Every place, each after the one it is in, siblings in their order. One
/// whose parent cannot be read stands at the top and not nowhere.
pub fn in_order(view: &View<'_>) -> Vec<Ref> {
    let mut tops = view.children(None);
    let mut lost: Vec<Ref> = view
        .records
        .rows()
        .filter(|row| {
            row.place()
                .and_then(|place| place.parent.as_ref())
                .is_some_and(|parent| view.place(parent).is_none())
        })
        .map(|row| row.of.clone())
        .collect();
    lost.sort();
    tops.extend(lost);
    let mut all = Vec::new();
    for top in tops {
        let below = view.below(&top);
        all.push(top);
        all.extend(below);
    }
    all
}

/// What stands where and how it is, counted once for all places.
///
/// A thing counts where it is and everywhere above, as far as the next closed
/// place: what is in a closed building is still in it, and in no sum of the
/// campus. Things of labs are only ever under a lab.
#[derive(Default)]
pub struct Tally {
    at: HashMap<Ref, States>,
    pub without_place: usize,
    pub nowhere: usize,
}

impl Tally {
    /// `places` as [`in_order`] gives them.
    pub fn of(view: &View<'_>, places: &[Ref], now: i64) -> Tally {
        let mut tally = Tally::default();
        for of in view.things().filter(|of| view.counts(of)) {
            if let Some(place) = view.inside(&of) {
                let word = view.state(&of, now).word;
                tally.at.entry(place).or_default().count(word);
            } else if view.lab(&of).is_none() {
                if view.gear(&of).is_some_and(|gear| gear.nowhere.is_some()) {
                    tally.nowhere += 1;
                } else {
                    tally.without_place += 1;
                }
            }
        }
        // From the last to the first, each is whole before the one above it
        // is counted.
        for of in places.iter().rev() {
            let Some(place) = view.place(of) else {
                continue;
            };
            if let (Some(parent), None) = (&place.parent, place.closed) {
                let own = tally.at(of);
                if own.all() > 0 {
                    tally.at.entry(parent.clone()).or_default().add(own);
                }
            }
        }
        tally
    }

    pub fn at(&self, of: &Ref) -> States {
        self.at.get(of).copied().unwrap_or_default()
    }
}

pub fn list(app: &App) -> AppResult<PlaceList> {
    let picture = picture::now(app)?;
    let view = picture.view();
    let places = in_order(&view);
    let tally = Tally::of(&view, &places, now_ms());
    Ok(PlaceList {
        places: places
            .iter()
            .filter_map(|of| PlaceRow::of(&view, of, &tally))
            .collect(),
        without_place: tally.without_place,
        nowhere: tally.nowhere,
        rev: view.records.step,
        unreadable: view
            .records
            .unreadable()
            .iter()
            .map(|(of, why)| Unreadable {
                of: of.clone(),
                why: why.clone(),
            })
            .collect(),
    })
}
