//! Taking a step back: a step of its own.
//!
//! Row by row. What says the same as when the step was done is put back as it
//! was before; what somebody changed since stays, and so does what others hang
//! on by now. Both are named with who and why, and the rest can be taken back
//! without them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind, same_name};
use nocturne_cabling::model::{Body, How, Row, Secret};
use nocturne_cabling::rules::listing;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::prepare::{Prepared, moment};
use super::step::{self, Detail, SiteWrite};
use super::types::{Applied, AppliedOp, Status, day};
use super::{Make, hash, through};
use crate::ops::{self, SecretMove, counted, not_there};
use crate::out::Caller;
use crate::picture::{self, Draft, Picture, View};
use crate::settings;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoParams {
    pub step: i64,
    #[serde(default)]
    pub only: Option<Vec<Ref>>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(default)]
    pub once: Option<String>,
}

/// A row that stays as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptRow {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Undone {
    #[serde(flatten)]
    pub applied: Applied,
    #[serde(flatten)]
    pub found: Found,
}

/// What an Undo found out.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    pub title: String,
    pub kept: Vec<KeptRow>,
    /// What can be put back: to be sent as `only`.
    pub rest: Vec<Ref>,
    /// What nobody can put back.
    pub for_good: Vec<String>,
}

/// A step to be taken back.
struct TakeBack<'a> {
    app: &'a App,
    caller: &'a Caller,
    params: &'a UndoParams,
    ops_hash: String,
}

impl Make for TakeBack<'_> {
    fn ops_hash(&self) -> &str {
        &self.ops_hash
    }

    async fn make(&self, base: Picture) -> AppResult<Prepared> {
        let (mut prepared, found) =
            prepare(self.app, self.caller, base, self.params, &self.ops_hash)?;
        if let Some(shown) = &self.params.hash {
            hash::is_what_was_shown(self.app, shown, &prepared)?;
        }
        may_be_taken_back(self.params, &found)?;
        if let Value::Object(also) = serde_json::to_value(found)? {
            prepared.also = also;
        }
        Ok(prepared)
    }
}

pub async fn undo(app: &App, caller: &Caller, params: UndoParams) -> AppResult<Undone> {
    let ops_hash = hash::of_text(&format!("undo {} {:?}", params.step, params.only));
    if params.dry_run {
        let base = picture::now(app)?;
        let (prepared, found) = prepare(app, caller, base, &params, &ops_hash)?;
        return Ok(Undone {
            applied: prepared.answer,
            found,
        });
    }
    let step = TakeBack {
        app,
        caller,
        params: &params,
        ops_hash,
    };
    let (applied, prepared) = through(app, params.once.as_deref(), &step).await?;
    Ok(Undone {
        applied,
        found: serde_json::from_value(Value::Object(prepared.also))?,
    })
}

/// Rows that stay are said first, and taken for granted only when somebody
/// sends the others by name.
fn may_be_taken_back(params: &UndoParams, found: &Found) -> AppResult<()> {
    if found.kept.is_empty() {
        return Ok(());
    }
    let details = json!({"kept": found.kept, "rest": found.rest});
    if found.rest.is_empty() {
        return Err(AppError::conflict(format!(
            "Nothing of it can be taken back: {}",
            found.kept[0].why
        ))
        .with_details(details));
    }
    if params.only.is_none() {
        return Err(AppError::conflict(format!(
            "{} of it cannot be taken back: {}. The other {} can.",
            counted(found.kept.len(), "part"),
            found.kept[0].why,
            found.rest.len()
        ))
        .with_details(details));
    }
    Ok(())
}

fn prepare(
    app: &App,
    caller: &Caller,
    base: Picture,
    params: &UndoParams,
    ops_hash: &str,
) -> AppResult<(Prepared, Found)> {
    let store = app.store();
    let line = step::line(store, params.step)?
        .ok_or_else(|| not_there(format!("There is no step {}", params.step)))?;
    if let Some(why) = why_not(&line) {
        return Err(AppError::invalid(why));
    }
    let detail = step::detail(store, params.step)?
        .ok_or_else(|| AppError::invalid("What it changed is not kept any more"))?;
    let settings = Arc::new(settings::get(app)?);
    let moment = moment(caller, How::Typed, &settings);

    let only: Option<BTreeSet<&Ref>> = params.only.as_ref().map(|only| only.iter().collect());
    // Said, and not taken for "everything is as it was before".
    if let Some(only) = &only
        && !detail.rows.iter().any(|row| only.contains(&row.of))
    {
        return Err(not_there(format!(
            "Nothing that `only` names was changed in step {}",
            params.step
        )));
    }
    let mut found = Found::default();
    let mut kept: BTreeMap<Ref, KeptRow> = BTreeMap::new();
    let mut open: Vec<(Ref, Option<Body>)> = Vec::new();
    for row in &detail.rows {
        let is_wanted = only.as_ref().is_none_or(|only| only.contains(&row.of));
        let (before, after) = match (row.read(row.before.as_ref()), row.read(row.after.as_ref())) {
            (Ok(before), Ok(after)) => (before, after),
            (Err(why), _) | (_, Err(why)) => {
                kept.insert(
                    row.of.clone(),
                    stays(
                        &detail,
                        &row.of,
                        format!("this version cannot read what it was ({why})"),
                    ),
                );
                continue;
            }
        };
        let now = base.records.row(&row.of);
        let is = |body: &Option<Body>| match (now, body) {
            (Some(now), Some(body)) => now.body.says_the_same(body),
            (None, None) => true,
            _ => false,
        };
        if is(&before) || !is_wanted {
            continue;
        }
        if is(&after) {
            open.push((row.of.clone(), before));
        } else {
            kept.insert(
                row.of.clone(),
                changed(app, &detail, &row.of, now.is_some())?,
            );
        }
    }

    // Put back what can be, look whether it can stand, leave out what cannot,
    // and look again: a closet that stays keeps what is in it from going
    // elsewhere.
    let mut draft;
    let mut texts;
    loop {
        draft = Draft::of(&base);
        texts = TextsBack::of(&base, &open);
        for (of, before) in &open {
            let row = before.clone().map(|mut body| {
                if let Some(rec) = body.rec_mut() {
                    rec.secrets = texts.named.remove(of).unwrap_or_default();
                }
                let rev = base.records.row(of).map_or(0, |row| row.rev);
                Arc::new(Row {
                    of: of.clone(),
                    rev,
                    body,
                })
            });
            draft.put(of, row);
        }
        let mut stay: BTreeMap<Ref, KeptRow> = BTreeMap::new();
        for (of, before) in &open {
            if before.is_none()
                && let Some(why) = hangs_on_it(&base.view(), &draft, of)
            {
                stay.insert(of.clone(), stays(&detail, of, why));
            }
        }
        if stay.is_empty() {
            for wrong in ops::at_the_end(&draft, &base, &moment) {
                let own = wrong
                    .between
                    .iter()
                    .find(|of| open.iter().any(|(open, _)| open == *of));
                if let Some(of) = own {
                    stay.entry(of.clone())
                        .or_insert_with(|| stays(&detail, of, wrong.problem.text));
                }
            }
        }
        if stay.is_empty() {
            break;
        }
        open.retain(|(of, _)| !stay.contains_key(of));
        kept.extend(stay);
    }
    ops::retire_and_give(&mut draft, &base, &moment, true);
    if open.is_empty() && kept.is_empty() {
        return Err(AppError::invalid(
            "Nothing of it is left to take back: everything is as it was before",
        ));
    }

    let mut prepared = Prepared::of(base, draft, caller.who.clone(), moment.at);
    prepared.secrets = texts.moves;
    prepared.sites.writes = sites_back(&prepared, &detail);
    keep_sites_true(&mut prepared);
    // It is taken back as a whole once nothing of it is left.
    let is_whole = only.is_none_or(|only| detail.rows.iter().all(|row| only.contains(&row.of)));
    if kept.is_empty() && is_whole {
        let step = prepared.base.records.step + 1;
        prepared.undone.push((params.step, Some(step)));
        if let Some(undone) = line.undoes {
            // Taking back an Undo: what that one took back is there again.
            prepared.undone.push((undone, None));
        }
    }
    prepared.undoes = Some(params.step);
    prepared.action = "places.undo";
    prepared.title = format!("Took back: {}", line.title);
    prepared.answer.hash = hash::of(prepared.base.records.step, ops_hash, &prepared.changes);
    for change in &prepared.changes {
        let status = if change.before.is_none() {
            Status::New
        } else {
            Status::Changed
        };
        prepared.answer.counts.count(status);
        prepared.answer.ops.push(AppliedOp {
            i: prepared.answer.ops.len(),
            n: None,
            status,
            of: Some(change.of.clone()),
            problems: Vec::new(),
        });
    }
    found.rest = open.into_iter().map(|(of, _)| of).collect();
    found.kept = kept.into_values().collect();
    found.for_good = texts.lost;
    found.title.clone_from(&prepared.title);
    Ok((prepared, found))
}

/// Why a step cannot be taken back at all.
pub(super) fn why_not(line: &step::Line) -> Option<String> {
    if let Some(by) = line.undone_by {
        return Some(format!("It was taken back by step {by}"));
    }
    if let Some(why) = &line.head.for_good {
        return Some(why.clone());
    }
    if !line.has_detail {
        return Some("It is older than what is kept to take steps back".into());
    }
    None
}

fn stays(detail: &Detail, of: &Ref, why: String) -> KeptRow {
    KeptRow {
        of: of.clone(),
        name: detail
            .names
            .get(of)
            .cloned()
            .unwrap_or_else(|| format!("a {}", of.kind().spoken())),
        why,
        by: None,
        at: None,
    }
}

/// "Sara changed it on 3 Mar 2026".
fn changed(app: &App, detail: &Detail, of: &Ref, is_there: bool) -> AppResult<KeptRow> {
    let mut row = stays(detail, of, String::new());
    let last = step::last_of(app.store(), of)?;
    let what = if is_there { "changed" } else { "removed" };
    row.why = match &last {
        Some(line) => format!("{} {what} {} on {}", line.by, row.name, day(line.stored_at)),
        None => format!("{} was {what} since", row.name),
    };
    row.by = last.as_ref().map(|line| line.by.clone());
    row.at = last.as_ref().map(|line| line.stored_at);
    Ok(row)
}

/// What came to be there since, on something this step had made.
///
/// `now` is for the names: in the draft it is gone already, and what hangs on
/// it may be called by it.
fn hangs_on_it(now: &View<'_>, draft: &Draft, of: &Ref) -> Option<String> {
    let records = draft.records();
    let mut on_it: Vec<String> = Vec::new();
    let mut is_one = false;
    let mut say = |count: usize, one: &str| {
        if count > 0 {
            on_it.push(counted(count, one));
        }
    };
    match of.kind() {
        RefKind::Place => {
            say(records.children(Some(of)).len(), "place");
            say(records.things(Some(of)).len(), "thing");
        }
        // A device of the inventory is there without a record.
        RefKind::Gear if of.device_id().is_none() => {
            say(records.cables(of).len(), "cable");
            say(records.ports(of).len(), "written port");
        }
        _ => {}
    }
    if of.device_id().is_none() {
        let named_by: Vec<String> = records
            .named_by(of)
            .iter()
            .filter(|who| records.row(who).is_some())
            .map(|who| now.name(who))
            .collect();
        if !named_by.is_empty() {
            is_one = on_it.is_empty() && named_by.len() == 1;
            on_it.push(listing(&named_by, 2));
        }
    }
    (!on_it.is_empty()).then(|| {
        format!(
            "{} on it since then",
            if is_one || (on_it.len() == 1 && on_it[0].starts_with("1 ")) {
                format!("{} is", on_it[0])
            } else {
                format!("{} are", listing(&on_it, 4))
            }
        )
    })
}

/// The codes and passwords of what is put back.
///
/// The history knows that there was one and never what it said. So a text
/// comes back only from where it still is: at the record itself, or at the
/// one a merge had given it to. A text that was replaced or taken away is in
/// no history, and nobody can put it back.
#[derive(Default)]
struct TextsBack {
    /// What each record names afterwards.
    named: HashMap<Ref, Vec<Secret>>,
    moves: Vec<SecretMove>,
    lost: Vec<String>,
}

impl TextsBack {
    fn of(base: &Picture, open: &[(Ref, Option<Body>)]) -> TextsBack {
        let mut back = TextsBack::default();
        let now = |of: &Ref| {
            let rec = base.records.row(of).and_then(|row| row.body.rec());
            rec.map(|rec| rec.secrets.as_slice()).unwrap_or_default()
        };
        let then = |before: &Option<Body>| -> Vec<Secret> {
            let rec = before.as_ref().and_then(Body::rec);
            rec.map(|rec| rec.secrets.clone()).unwrap_or_default()
        };
        let mut left: Vec<(&Ref, Secret)> = Vec::new();
        for (of, before) in open {
            let named = back.named.entry(of.clone()).or_default();
            for secret in then(before) {
                if now(of).contains(&secret) {
                    named.push(secret);
                } else {
                    left.push((of, secret));
                }
            }
        }
        for (of, secret) in left {
            let elsewhere = open.iter().find_map(|(other, before)| {
                let there = now(other)
                    .iter()
                    .find(|there| there.is_the_text_of(&secret))
                    .filter(|there| other != of && !then(before).contains(there))?;
                Some((other, there))
            });
            let Some((other, there)) = elsewhere else {
                let name = base.view().canonical(of).map_or_else(
                    || {
                        let rec = open
                            .iter()
                            .find(|(open, _)| open == of)
                            .and_then(|(_, before)| before.as_ref()?.rec());
                        rec.map(|rec| rec.name.clone()).unwrap_or_default()
                    },
                    |of| base.view().name(&of),
                );
                back.lost.push(format!("“{}” of {name}", secret.name));
                continue;
            };
            back.moves.push(SecretMove {
                from: other.clone(),
                from_name: there.name.clone(),
                to: of.clone(),
                to_name: secret.name.clone(),
            });
            back.named.entry(of.clone()).or_default().push(secret);
        }
        // What was written there since stays, unless it is what just went
        // back to where it had come from.
        for (of, before) in open {
            let named = back.named.entry(of.clone()).or_default();
            for secret in then(before) {
                let later = now(of)
                    .iter()
                    .find(|now| same_name(&now.name, &secret.name))
                    .filter(|_| named.iter().all(|one| !same_name(&one.name, &secret.name)))
                    .filter(|now| {
                        !back
                            .moves
                            .iter()
                            .any(|step| step.from == *of && step.from_name == now.name)
                    });
                named.extend(later.cloned());
            }
        }
        // One the step brought goes again, and its text with it.
        for (of, _) in open {
            let stays = back.named.get(of).map(Vec::as_slice).unwrap_or_default();
            let goes = now(of).iter().filter(|now| {
                !stays.contains(now)
                    && !back
                        .moves
                        .iter()
                        .any(|step| step.from == *of && step.from_name == now.name)
            });
            let lost: Vec<String> = goes
                .map(|secret| format!("“{}” of {}", secret.name, base.view().name(of)))
                .filter(|text| !back.lost.contains(text))
                .collect();
            back.lost.extend(lost);
        }
        back
    }
}

/// What the step wrote into the inventory, where it still reads like that.
fn sites_back(prepared: &Prepared, detail: &Detail) -> Vec<SiteWrite> {
    let view = prepared.draft.view();
    detail
        .sites
        .iter()
        .filter(|write| {
            let of = view.thing_of(&write.device_id);
            prepared.changes.iter().any(|change| change.of == of)
                && view
                    .readings
                    .device(&write.device_id)
                    .is_some_and(|device| device.gone.is_none() && device.site == write.after)
        })
        .map(|write| SiteWrite {
            device_id: write.device_id.clone(),
            before: write.after.clone(),
            after: write.before.clone(),
        })
        .collect()
}

/// A record remembers a Site as written here only while it will read so.
fn keep_sites_true(prepared: &mut Prepared) {
    let writes = prepared.sites.writes.clone();
    for change in prepared.draft.changes() {
        let Some(gear) = change.after.as_ref().and_then(|row| row.gear()) else {
            continue;
        };
        let Some(site) = &gear.site else { continue };
        let view = prepared.draft.view();
        let reads = view.device(&change.of).map(|device| {
            writes
                .iter()
                .find(|write| write.device_id == device.id)
                .map_or_else(|| device.site.clone(), |write| write.after.clone())
        });
        if reads.as_ref() != Some(site) {
            let mut gear = gear.clone();
            gear.site = None;
            prepared.draft.write(&change.of, Body::Gear(gear));
        }
    }
    prepared.changes = prepared.draft.changes();
}
