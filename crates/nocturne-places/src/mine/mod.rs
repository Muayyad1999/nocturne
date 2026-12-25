//! What each person keeps for themselves: `places.mine`.
//!
//! Favourites, saved views and what a screen was showing are nobody else's
//! business and no records: they are in no history, and no export.

use std::collections::BTreeMap;

use nocturne_app::{App, AppBuilder, AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Who, WhoKind};
use nocturne_cabling::op::{Right, Said};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::door::{Prepared, places_put_into};
use crate::ops::{one_named, refused};
use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::{self, View};

/// Everybody's, by the `id` of a [`Who`].
const KEPT_IN: &str = "places.mine";
/// As many as fit into a menu without looking for one.
const RECENT: usize = 10;
const FAVOURITES: usize = 200;
/// What the screens of one person may keep in all.
const MOST_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mine {
    /// With a star, in the order the person gave them.
    pub favourites: Vec<Ref>,
    /// Where something was put last, the latest first.
    pub recent: Vec<Ref>,
    pub views: Map<String, Value>,
    pub shows: Map<String, Value>,
}

type Everybody = BTreeMap<String, Mine>;

/// One at a time: two windows of one person write into one text.
#[derive(Default)]
struct Lock(Mutex<()>);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MineParams {
    #[serde(default)]
    set: Option<MineSet>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MineSet {
    favourites: Option<Vec<Said>>,
    views: Option<Map<String, Value>>,
    shows: Option<Map<String, Value>>,
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Lock::default());
    out::add(
        builder,
        Mark {
            method: "places.mine",
            takes: Takes::One(Right::See),
            reach: Reach::Own,
            refs: &["set.favourites[]"],
            assistant: Assistant::Never("it is what a person's own screens show"),
        },
        |app: App, caller: Caller, params: MineParams| async move { mine(&app, &caller, params) },
    );
}

/// Read, change, write, as nobody else does.
fn change(app: &App, change: impl FnOnce(&mut Everybody) -> AppResult<()>) -> AppResult<Everybody> {
    let lock = app.state::<Lock>();
    let _one = lock.0.lock();
    let mut everybody: Everybody = app.store().kv_get(KEPT_IN)?.unwrap_or_default();
    let before = everybody.clone();
    change(&mut everybody)?;
    if everybody != before {
        app.store().kv_set(KEPT_IN, &everybody)?;
    }
    Ok(everybody)
}

fn mine(app: &App, caller: &Caller, params: MineParams) -> AppResult<Mine> {
    let picture = picture::now(app)?;
    let view = picture.view();
    let id = &caller.who.id;
    let everybody = match params.set {
        None => app.store().kv_get(KEPT_IN)?.unwrap_or_default(),
        Some(set) => change(app, |everybody| {
            let mine = everybody.entry(id.clone()).or_default();
            if let Some(favourites) = &set.favourites {
                mine.favourites = starred(&view, favourites)?;
            }
            merge(&mut mine.views, set.views);
            merge(&mut mine.shows, set.shows);
            let bytes = serde_json::to_string(mine)?.len();
            if bytes > MOST_BYTES {
                return Err(AppError::invalid(format!(
                    "Saved views and what the screens show come to {} KB, and {} is the most",
                    bytes / 1024,
                    MOST_BYTES / 1024
                )));
            }
            Ok(())
        })?,
    };
    let mut mine = everybody.get(id).cloned().unwrap_or_default();
    // What is gone is not shown. It is still kept: an Undo may bring it back.
    mine.favourites.retain(|of| view.canonical(of).is_some());
    mine.recent
        .retain(|of| view.place(of).is_some_and(|place| place.closed.is_none()));
    Ok(mine)
}

fn starred(view: &View<'_>, said: &[Said]) -> AppResult<Vec<Ref>> {
    let mut favourites: Vec<Ref> = Vec::with_capacity(said.len());
    for said in said {
        let of = one_named(view, said.as_str(), &[RefKind::Place])
            .map_err(|problem| refused(&problem))?;
        if !favourites.contains(&of) {
            favourites.push(of);
        }
    }
    if favourites.len() > FAVOURITES {
        return Err(AppError::invalid(format!(
            "{} favourites are more than {FAVOURITES}",
            favourites.len()
        )));
    }
    Ok(favourites)
}

fn merge(kept: &mut Map<String, Value>, set: Option<Map<String, Value>>) {
    for (name, value) in set.into_iter().flatten() {
        if value.is_null() {
            kept.remove(&name);
        } else {
            kept.insert(name, value);
        }
    }
}

/// After a step: where whoever wrote it put something is at hand next time,
/// and a star on a place that is part of another one by now is on that one.
pub(crate) fn follow(app: &App, who: &Who, prepared: &Prepared) {
    let places = if who.kind == WhoKind::Nocturne {
        Vec::new()
    } else {
        places_put_into(prepared)
    };
    if places.is_empty() && prepared.merged.is_empty() {
        return;
    }
    let done = change(app, |everybody| {
        for (gone, stays) in &prepared.merged {
            for mine in everybody.values_mut() {
                for list in [&mut mine.favourites, &mut mine.recent] {
                    let there = list.contains(stays);
                    if there {
                        list.retain(|of| of != gone);
                    } else {
                        for of in list.iter_mut().filter(|of| *of == gone) {
                            of.clone_from(stays);
                        }
                    }
                }
            }
        }
        if !places.is_empty() {
            let recent = &mut everybody.entry(who.id.clone()).or_default().recent;
            recent.retain(|of| !places.contains(of));
            recent.splice(0..0, places);
            recent.truncate(RECENT);
        }
        Ok(())
    });
    if let Err(err) = done {
        // The step is written; this is only what a menu offers first.
        tracing::warn!("the last places somebody used were not kept: {err}");
    }
}
