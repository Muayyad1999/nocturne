//! Forty things to one place: `places.set`.
//!
//! The same door with less to say. The way down to the place may be typed and
//! made as one goes, and something may be named by its MAC address alone: a
//! camera in a table of addresses is no device yet, and has a building all
//! the same.

use std::sync::Arc;

use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{self, Miss, Ref, RefKind, Wanted};
use nocturne_cabling::model::{GearKind, Nowhere, PlaceKind};
use nocturne_cabling::op::{GearOp, MAX_OPS, Op, PlaceOp, PutGear, Said, SaveGear, SavePlace, Set};
use nocturne_cabling::rules::Level;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::prepare::{self, Prepared};
use super::types::{Applied, Counts, Item, Request, Status};
use super::{Make, hash, may_be_written, through, too_many};
use crate::out::Caller;
use crate::picture::{self, Change, Picture, View};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetParams {
    /// Read one by one, so a wrong one is named by its number.
    pub things: Vec<Value>,
    pub to: Value,
    #[serde(default)]
    pub create: Value,
    #[serde(default)]
    pub fill_site: Option<bool>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(default)]
    pub once: Option<String>,
}

/// A level of the way down that was not there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Ref>,
    pub name: String,
    pub kind: PlaceKind,
}

#[derive(Clone, Debug, Serialize)]
pub struct SetResult {
    #[serde(flatten)]
    pub applied: Applied,
    pub made: Vec<Made>,
    pub sites_filled: usize,
    /// How many things have a building because of it. Missing until somebody
    /// can say so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind: Option<usize>,
}

enum Thing {
    Said(Said),
    Mac(ByMac),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ByMac {
    mac: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<GearKind>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToNowhere {
    nowhere: Nowhere,
}

enum To {
    Place(String),
    Nowhere(Nowhere),
}

enum Create {
    /// What is missing is a problem.
    No,
    /// Of the kind that its name and what it is in make likely.
    Guess,
    /// Of these kinds, from the top.
    As(Vec<PlaceKind>),
}

/// What was asked, understood as far as that needs no records.
struct Asked {
    things: Vec<Thing>,
    to: To,
    create: Create,
}

fn read<T: DeserializeOwned>(what: &str, value: &Value) -> AppResult<T> {
    T::deserialize(value).map_err(|err| AppError::invalid(format!("{what}: {err}")))
}

impl Asked {
    fn read(params: &SetParams) -> AppResult<Asked> {
        if params.things.is_empty() {
            return Err(AppError::invalid("Nothing is named: `things` is empty"));
        }
        if params.things.len() > MAX_OPS {
            return Err(too_many(params.things.len()));
        }
        let things = params
            .things
            .iter()
            .enumerate()
            .map(|(i, thing)| match thing {
                Value::String(text) => Ok(Thing::Said(text.as_str().into())),
                Value::Object(_) => read(&format!("Thing {}", i + 1), thing).map(Thing::Mac),
                _ => Err(AppError::invalid(format!(
                    "Thing {}: a name or a `ref` is meant, or `{{\"mac\": …}}`",
                    i + 1
                ))),
            })
            .collect::<AppResult<_>>()?;
        let to = match &params.to {
            Value::String(text) => To::Place(text.clone()),
            Value::Object(_) => To::Nowhere(read::<ToNowhere>("`to`", &params.to)?.nowhere),
            _ => {
                return Err(AppError::invalid(
                    "`to` is a place, or `{\"nowhere\": …}` for something that has none",
                ));
            }
        };
        let create = match &params.create {
            Value::Null | Value::Bool(false) => Create::No,
            Value::Bool(true) => Create::Guess,
            kinds => Create::As(read("`create`", kinds)?),
        };
        Ok(Asked { things, to, create })
    }

    /// The same as operations: first what is missing of the way, then one for
    /// each thing. Answers with how many the first are.
    fn items(&self, view: &View<'_>) -> AppResult<(Vec<Item>, usize)> {
        let mut items = Vec::with_capacity(self.things.len() + 2);
        let (place, nowhere) = match &self.to {
            To::Nowhere(nowhere) => (None, Some(*nowhere)),
            To::Place(text) => (Some(self.way(view, text, &mut items)?), None),
        };
        let made = items.len();
        for thing in &self.things {
            let put = |of: Said| {
                Op::Gear(GearOp::Put(PutGear {
                    of,
                    rev: None,
                    place: place.clone(),
                    at: None,
                    nowhere,
                }))
            };
            let op = match thing {
                Thing::Said(said) => put(said.clone()),
                Thing::Mac(by) => {
                    match ident::find(view, &by.mac, Wanted::of(&[RefKind::Gear])) {
                        // Two with one address: the operation says so.
                        Ok(_) | Err(Miss::Several { .. }) => put(by.mac.as_str().into()),
                        Err(_) => Op::Gear(GearOp::Save(new_thing(by, place.as_ref(), nowhere))),
                    }
                }
            };
            items.push(op.into());
        }
        Ok((items, made))
    }

    /// The place, with what is missing of it to be made first.
    fn way(&self, view: &View<'_>, text: &str, items: &mut Vec<Item>) -> AppResult<Said> {
        let as_said = Ok(text.into());
        if matches!(self.create, Create::No) {
            return as_said;
        }
        // What cannot be made sense of is said by the operations themselves.
        let Ok(path) = ident::find_path(view, text, Wanted::of(&[RefKind::Place])) else {
            return as_said;
        };
        if let Create::As(kinds) = &self.create
            && !path.missing.is_empty()
            && kinds.len() != path.missing.len()
        {
            return Err(AppError::invalid(format!(
                "`create` names {} kinds, and {} levels are missing: {}",
                kinds.len(),
                path.missing.len(),
                path.missing.join(" / ")
            )));
        }
        let mut parent: Option<Said> = path.found.map(|found| found.of.into());
        for (level, name) in path.missing.iter().enumerate() {
            let tmp = format!("level{level}");
            let kind = match &self.create {
                Create::As(kinds) => Some(json!(kinds[level])),
                Create::Guess | Create::No => None,
            };
            let set = Set::new()
                .with("name", name.as_str())
                .with_some("parent", parent.map(|parent| parent.0))
                .with_some("kind", kind);
            items.push(
                Op::Place(PlaceOp::Save(SavePlace {
                    tmp: Some(tmp.clone()),
                    set,
                    ..SavePlace::default()
                }))
                .into(),
            );
            parent = Some(format!("tmp:{tmp}").into());
        }
        Ok(parent.unwrap_or_else(|| text.into()))
    }
}

/// Something that so far is only an address in a table.
fn new_thing(by: &ByMac, place: Option<&Said>, nowhere: Option<Nowhere>) -> SaveGear {
    // What is none is said by the operation.
    let mac = ident::mac(&by.mac).unwrap_or_else(|| by.mac.trim().to_owned());
    let name = by.name.clone().unwrap_or_else(|| mac.clone());
    SaveGear {
        set: Set::new()
            .with("name", name)
            .with("macs", vec![mac])
            .with_some("kind", by.kind.map(|kind| json!(kind)))
            .with_some("place", place.map(|place| place.0.clone()))
            .with_some("nowhere", nowhere.map(|nowhere| json!(nowhere))),
        ..SaveGear::default()
    }
}

/// Several things for one place.
struct Several<'a> {
    app: &'a App,
    caller: &'a Caller,
    asked: Asked,
    request: Request,
    ops_hash: String,
}

impl Several<'_> {
    async fn prepare(&self, base: Picture) -> AppResult<Prepared> {
        let (items, made) = self.asked.items(&base.view())?;
        let request = Request {
            items,
            ..self.request.clone()
        };
        let request = Arc::new(request.checked()?);
        let mut prepared =
            prepare::list(self.app, self.caller, base, &request, &self.ops_hash).await?;
        only_the_things(&mut prepared.answer, made);
        Ok(prepared)
    }
}

impl Make for Several<'_> {
    fn ops_hash(&self) -> &str {
        &self.ops_hash
    }

    async fn make(&self, base: Picture) -> AppResult<Prepared> {
        let mut prepared = self.prepare(base).await?;
        may_be_written(self.app, &self.request, &prepared)?;
        let made = json!(what_was_made(&prepared.changes));
        prepared.also.insert("made".into(), made);
        Ok(prepared)
    }
}

pub async fn set(app: &App, caller: &Caller, params: SetParams) -> AppResult<SetResult> {
    let asked = Asked::read(&params)?;
    let ops_hash = hash::of_text(
        &json!({
            "set": params.things,
            "to": params.to,
            "create": params.create,
            "fill_site": params.fill_site,
        })
        .to_string(),
    );
    let request = Request {
        dry_run: params.dry_run,
        hash: params.hash.clone(),
        once: params.once.clone(),
        fill_site: params.fill_site,
        ..Request::default()
    };
    let several = Several {
        app,
        caller,
        asked,
        request,
        ops_hash,
    };
    if params.dry_run {
        let prepared = several.prepare(picture::now(app)?).await?;
        let mut made = what_was_made(&prepared.changes);
        for level in &mut made {
            level.of = None;
        }
        return Ok(answer(prepared.shown(), made));
    }
    let (applied, prepared) = through(app, params.once.as_deref(), &several).await?;
    let made = prepared.also.get("made").cloned().unwrap_or_default();
    let made: Option<Vec<Made>> = serde_json::from_value(made)?;
    Ok(answer(applied, made.unwrap_or_default()))
}

fn answer(applied: Applied, made: Vec<Made>) -> SetResult {
    SetResult {
        sites_filled: applied
            .sites
            .iter()
            .filter(|site| site.fill)
            .map(|site| site.devices)
            .sum(),
        made,
        behind: None,
        applied,
    }
}

/// `ops` answers for `things`, one each and in their order. What is wrong with
/// the way there is wrong for all of them.
fn only_the_things(answer: &mut Applied, made: usize) {
    let levels: Vec<_> = answer.ops.drain(..made.min(answer.ops.len())).collect();
    let stopped = levels.iter().find(|op| op.status == Status::Stopped);
    let said: Vec<_> = levels
        .iter()
        .flat_map(|op| &op.problems)
        .filter(|problem| problem.level == Level::Look)
        .cloned()
        .collect();
    answer.counts = Counts::default();
    for (i, op) in answer.ops.iter_mut().enumerate() {
        op.i = i;
        if let Some(stopped) = stopped {
            op.problems.clone_from(&stopped.problems);
        } else if i == 0 {
            op.problems.extend(said.iter().cloned());
        }
        answer.counts.count(op.status);
    }
}

fn what_was_made(changes: &[Change]) -> Vec<Made> {
    changes
        .iter()
        .filter(|change| change.before.is_none())
        .filter_map(|change| {
            let place = change.after.as_ref()?.place()?;
            Some(Made {
                of: Some(change.of.clone()),
                name: place.rec.name.clone(),
                kind: place.kind,
            })
        })
        .collect()
}
