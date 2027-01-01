//! A tile a building, or a closet, with its trouble in words:
//! `places.summary`.

use std::cmp::Reverse;

use chrono::{Local, TimeZone};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{PlaceKind, Tone};
use nocturne_cabling::op::Said;
use serde::{Deserialize, Serialize};

use super::list::{Tally, in_order};
use super::{Page, PathPart, Rows, path_to};
use crate::ops::{counted, one_named, refused};
use crate::picture::{self, State, States, View, Word};

/// More than three lines nobody reads on a tile.
const LINES: usize = 3;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryParams {
    pub level: Level,
    #[serde(default, rename = "in")]
    pub under: Option<Said>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Building,
    Closet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Trouble {
    pub text: String,
    #[serde(rename = "ref")]
    pub of: Ref,
}

#[derive(Clone, Debug, Serialize)]
pub struct SummaryRow {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub id: String,
    pub name: String,
    pub path: Vec<PathPart>,
    pub worst: Tone,
    pub lines: Vec<Trouble>,
    pub devices: States,
}

/// Which places are one tile each.
///
/// A building is one, and so is a mast. A site is one only where nobody wrote
/// its buildings: a branch that is one room is a site and no building. A
/// closet is one, a rack that stands in none, and any other room that a switch
/// stands in.
fn is_a_tile(view: &View<'_>, of: &Ref, level: Level) -> bool {
    let Some(place) = view.place(of) else {
        return false;
    };
    let above = |fits: fn(PlaceKind) -> bool| {
        view.above(of)
            .iter()
            .any(|at| view.place(at).is_some_and(|place| fits(place.kind)))
    };
    match (level, place.kind) {
        (Level::Building, PlaceKind::Site | PlaceKind::Store) => {
            !above(|kind| kind.stands_alone() || kind == PlaceKind::Site)
                && !view.below(of).iter().any(|at| {
                    view.place(at).is_some_and(|place| {
                        place.kind.stands_alone() || place.kind == PlaceKind::Site
                    })
                })
        }
        (Level::Building, kind) => kind.stands_alone(),
        (Level::Closet, PlaceKind::Closet) => !above(|kind| kind == PlaceKind::Closet),
        (Level::Closet, PlaceKind::Rack) => {
            !above(|kind| matches!(kind, PlaceKind::Closet | PlaceKind::Rack))
        }
        (
            Level::Closet,
            PlaceKind::Room | PlaceKind::Area | PlaceKind::Floor | PlaceKind::Store,
        ) => {
            !above(|kind| kind == PlaceKind::Closet)
                && view
                    .records
                    .things(Some(of))
                    .iter()
                    .any(|thing| view.counts(thing) && view.kind(thing).does().forwards)
        }
        (Level::Closet, _) => false,
    }
}

pub fn summary(app: &App, params: &SummaryParams) -> AppResult<Rows<SummaryRow>> {
    let page = Page::of(params.limit, params.cursor.as_deref())?;
    let picture = picture::now(app)?;
    let view = picture.view();
    let now = now_ms();
    let places = in_order(&view);
    let tally = Tally::of(&view, &places, now);
    let under = match &params.under {
        Some(said) => Some(
            one_named(&view, said.as_str(), &[RefKind::Place])
                .map_err(|problem| refused(&problem))?,
        ),
        None => None,
    };
    let mut tiles: Vec<(usize, Ref)> = places
        .into_iter()
        .filter(|of| !view.is_closed(of) && is_a_tile(&view, of, params.level))
        .filter(|of| match &under {
            Some(under) => of == under || view.above(of).contains(under),
            // A lab is asked for by name and mixed with nothing.
            None => view.lab(of).is_none(),
        })
        .enumerate()
        .collect();
    tiles.sort_by_key(|(n, of)| {
        let states = tally.at(of);
        let bad = match states.worst() {
            Some(Tone::Bad) => 0,
            Some(Tone::Unknown) => 1,
            Some(_) => 2,
            None => 3,
        };
        (bad, Reverse(states.silent), Reverse(states.unknown), *n)
    });
    let (rows, next) = page.cut(&tiles, |(_, of)| of.to_string());
    Ok(Rows {
        rows: rows
            .iter()
            .map(|(_, of)| {
                let states = tally.at(of);
                SummaryRow {
                    id: of.id().to_owned(),
                    name: view.name(of),
                    path: path_to(&view, of),
                    worst: states.worst().unwrap_or(Tone::Quiet),
                    lines: lines(&view, of, states, now),
                    devices: states,
                    of: of.clone(),
                }
            })
            .collect(),
        next,
        total: tiles.len(),
    })
}

/// What is wrong there, the worst first: each by name while they are few.
fn lines(view: &View<'_>, of: &Ref, states: States, now: i64) -> Vec<Trouble> {
    if states.silent + states.unknown == 0 {
        return Vec::new();
    }
    let mut places = vec![of.clone()];
    places.extend(
        view.below(of)
            .into_iter()
            .filter(|place| !view.is_closed(place)),
    );
    let mut silent: Vec<(Option<i64>, String, Ref)> = Vec::new();
    let mut unknown: Vec<(String, Ref, State)> = Vec::new();
    for thing in places
        .iter()
        .flat_map(|place| view.records.things(Some(place)))
        .filter(|thing| view.counts(thing))
    {
        let state = view.state(thing, now);
        match state.word {
            Word::Silent => silent.push((state.since, view.name(thing), thing.clone())),
            Word::Unknown => unknown.push((view.name(thing), thing.clone(), state)),
            Word::Answers | Word::NotAsked => {}
        }
    }
    // The last to go first: that is what is new to whoever looks.
    silent.sort_by(|a, b| (b.0, &a.1).cmp(&(a.0, &b.1)));
    unknown.sort_by(|a, b| a.0.cmp(&b.0));
    let mut lines = Vec::new();
    let room = LINES - usize::from(!unknown.is_empty());
    let named = if silent.len() > room {
        room - 1
    } else {
        silent.len()
    };
    for (since, name, thing) in &silent[..named] {
        let since = since.map_or_else(String::new, |at| format!(" since {}", time(at, now)));
        lines.push(Trouble {
            text: format!("{name} does not answer{since}"),
            of: thing.clone(),
        });
    }
    if silent.len() > named {
        let more = silent.len() - named;
        lines.push(Trouble {
            text: format!(
                "{} {} not answer",
                if named == 0 {
                    counted(more, "device")
                } else {
                    format!("{more} more")
                },
                if more == 1 { "does" } else { "do" }
            ),
            of: of.clone(),
        });
    }
    match unknown.as_slice() {
        [] => {}
        [(name, thing, state)] => lines.push(Trouble {
            text: format!(
                "{name}: {}{}",
                state.why.as_deref().unwrap_or("it is not known how it is"),
                match (state.since, state.why.as_deref()) {
                    // "it has not been asked since" wants a time after it.
                    (Some(at), Some(why)) if why.ends_with("since") =>
                        format!(" {}", time(at, now)),
                    _ => String::new(),
                }
            ),
            of: thing.clone(),
        }),
        several => lines.push(Trouble {
            text: format!(
                "Of {} it is not known how they are",
                counted(several.len(), "device")
            ),
            of: of.clone(),
        }),
    }
    lines
}

/// "14:05" where that was today, else with the day.
fn time(at: i64, now: i64) -> String {
    let local = |at: i64| Local.timestamp_millis_opt(at).single();
    match (local(at), local(now)) {
        (Some(at), Some(now)) if at.date_naive() == now.date_naive() => {
            at.format("%H:%M").to_string()
        }
        (Some(at), _) => at.format("%-d %b %Y, %H:%M").to_string(),
        (None, _) => "an unknown time".into(),
    }
}
