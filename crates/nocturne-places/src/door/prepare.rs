//! A step, made and not yet written.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{How, Who};
use nocturne_cabling::op::{GearOp, MAX_OPS, Op, PlaceOp};
use nocturne_cabling::read::{Holder, Keep};
use nocturne_cabling::rules::{Code, Level, clean_name, clean_note};
use serde_json::{Map, Value, json};

use super::forget::Forgetting;
use super::sites::{self, Fill, Sites};
use super::step::{self, Sent, Why};
use super::types::{Applied, AppliedOp, Request, Status, day};
use super::{Make, hash, too_many};
use crate::ops::{self, Moment, Outcome, Ran, SecretMove};
use crate::out::Caller;
use crate::picture::{Change, Draft, Picture, View};
use crate::read;
use crate::read::logins::{self, Login};
use crate::secret::{self, Text};
use crate::settings::{self, PlacesSettings};

/// Everything a step will write, and what is answered.
pub(crate) struct Prepared {
    /// The records it was made from.
    pub base: Picture,
    pub draft: Draft,
    pub changes: Vec<Change>,
    pub title: String,
    pub how: How,
    pub by: Who,
    pub at: i64,
    pub sent: Option<Sent>,
    pub ticket: Option<String>,
    pub run: Option<String>,
    pub undoes: Option<i64>,
    /// Steps whose *taken back by* this one changes.
    pub undone: Vec<(i64, Option<i64>)>,
    pub quotes: HashMap<Ref, String>,
    pub whys: Vec<Why>,
    pub sites: Sites,
    /// Texts of the vault that go from one record to another, …
    pub secrets: Vec<SecretMove>,
    /// … and those that go into it with this step.
    pub texts: Vec<Text>,
    /// Logins of a list that go to Credentials with it.
    pub logins: Vec<Login>,
    /// Places that are part of another one now, and which.
    pub merged: Vec<(Ref, Ref)>,
    /// A text that goes from everywhere. What it stood in is then not kept
    /// with this step, for it would be there again.
    pub forgetting: Option<Forgetting>,
    /// Whom the step is about although nothing of them is different.
    pub about: Vec<Ref>,
    /// Why it cannot be taken back, if that is so from the beginning.
    pub for_good: Option<String>,
    /// Rows that are not what they were when the operations were made.
    pub moved: Vec<Ref>,
    /// Rows that keep one of them from being done, with the sentence about it.
    pub in_the_way: Vec<(Ref, String)>,
    /// The word in the audit trail.
    pub action: &'static str,
    pub answer: Applied,
    /// What else this method answers.
    pub also: Map<String, Value>,
}

impl Prepared {
    /// For whoever has the answer already.
    pub(super) fn answered(base: Picture, also: Map<String, Value>) -> Prepared {
        let draft = Draft::of(&base);
        Prepared {
            also,
            ..Prepared::of(base, draft, Who::nocturne(), now_ms())
        }
    }

    pub(super) fn of(base: Picture, draft: Draft, by: Who, at: i64) -> Prepared {
        Prepared {
            changes: draft.changes(),
            base,
            draft,
            title: String::new(),
            how: How::Typed,
            by,
            at,
            sent: None,
            ticket: None,
            run: None,
            undoes: None,
            undone: Vec::new(),
            quotes: HashMap::new(),
            whys: Vec::new(),
            sites: Sites::default(),
            secrets: Vec::new(),
            texts: Vec::new(),
            logins: Vec::new(),
            merged: Vec::new(),
            forgetting: None,
            about: Vec::new(),
            for_good: None,
            moved: Vec::new(),
            in_the_way: Vec::new(),
            action: "places.step",
            answer: Applied::default(),
            also: Map::new(),
        }
    }

    /// Only the preview of it.
    pub(super) fn shown(self) -> Applied {
        let mut answer = self.answer;
        for op in &mut answer.ops {
            // It would be called something else when it is made.
            if op.status == Status::New {
                op.of = None;
            }
        }
        answer
    }
}

impl Request {
    /// The parts of it that are texts and times.
    pub(super) fn checked(mut self) -> AppResult<Request> {
        if self.items.is_empty() && self.held.is_empty() {
            return Err(AppError::invalid("There is nothing to do: `ops` is empty"));
        }
        if self.items.len() > MAX_OPS {
            return Err(too_many(self.items.len()));
        }
        let line = |what: &str, text: &mut Option<String>| -> AppResult<()> {
            if let Some(text) = text {
                *text =
                    clean_name(what, text).map_err(|problem| AppError::invalid(problem.text))?;
            }
            Ok(())
        };
        line("the title", &mut self.title)?;
        line("the ticket", &mut self.ticket)?;
        line("the run", &mut self.run)?;
        if self
            .once
            .as_ref()
            .is_some_and(|once| once.trim().is_empty() || once.len() > 200)
        {
            return Err(AppError::invalid("`once` has 1 to 200 characters"));
        }
        for why in self.whys.values_mut() {
            *why =
                clean_note("the reason", why).map_err(|problem| AppError::invalid(problem.text))?;
        }
        if self.at.is_some_and(|at| at <= 0) || self.clock.is_some_and(|clock| clock <= 0) {
            return Err(AppError::invalid(
                "`at` and `clock` are milliseconds since 1970",
            ));
        }
        Ok(self)
    }

    /// When the work was done, by the clock here. A phone that is an hour
    /// ahead did not do it in the future.
    fn when(&self, now: i64) -> i64 {
        let Some(at) = self.at else { return now };
        let ahead = self.clock.map_or(0, |clock| now - clock);
        at.saturating_add(ahead).clamp(1, now)
    }
}

/// Work it out somewhere else than where everybody's questions are answered,
/// if it is long.
async fn work(base: &Picture, request: &Arc<Request>, moment: &Moment) -> AppResult<Ran> {
    if request.items.len() < 50 {
        return Ok(ops::run(base, &request.items, &request.whys, moment));
    }
    let (base, request, moment) = (base.clone(), request.clone(), moment.clone());
    tokio::task::spawn_blocking(move || ops::run(&base, &request.items, &request.whys, &moment))
        .await
        .map_err(|err| AppError::internal(format!("the list could not be worked through: {err}")))
}

/// A list of operations, on these records. `ops_hash` is of what was sent:
/// the operations themselves, or what they were made from.
pub(super) async fn list(
    app: &App,
    caller: &Caller,
    base: Picture,
    request: &Arc<Request>,
    ops_hash: &str,
) -> AppResult<Prepared> {
    read::does_the_same(app, caller, &base, request, ops_hash).await?;
    let settings = Arc::new(settings::get(app)?);
    let now = now_ms();
    let moment = Moment {
        at: request.when(now),
        who: caller.who.clone(),
        how: request.how,
        settings: settings.clone(),
        labs: labs(app, request).await,
    };
    let Ran {
        mut draft,
        mut outcomes,
        quotes,
    } = work(&base, request, &moment).await?;
    explain_what_is_gone(app, request, &mut outcomes)?;
    let (texts, logins) = held_back(app, request, &mut draft, &moment, &outcomes)?;
    let sites = sites::plan(
        app,
        &base,
        &mut draft,
        Fill {
            asked: request.fill_site,
            ticked: settings.fill_site,
            named: &put_somewhere(request, &outcomes),
            over: &request.site_over,
        },
    )
    .await?;
    let mut prepared = Prepared::of(base, draft, caller.who.clone(), moment.at);
    prepared.title = match &request.title {
        Some(title) => title.clone(),
        None => ops::title_of(
            &request.items,
            &outcomes,
            &prepared.changes,
            prepared.base.view(),
            prepared.draft.view(),
        ),
    };
    if prepared.title.is_empty() && !sites.writes.is_empty() {
        prepared.title = format!(
            "Filled the Site of {}",
            ops::counted(sites.writes.len(), "device")
        );
    }
    if prepared.title.is_empty() && !(texts.is_empty() && logins.is_empty()) {
        prepared.title = "Kept codes and passwords of a list".into();
    }
    only_filled(&sites, prepared.draft.view(), &mut outcomes);
    prepared.how = request.how;
    prepared.sent = request.at.map(|at| Sent {
        at,
        clock: request.clock,
    });
    prepared.ticket.clone_from(&request.ticket);
    prepared.run.clone_from(&request.run);
    prepared.quotes = quotes;
    prepared.whys = whys(&request.whys, &outcomes);
    prepared.secrets = outcomes
        .iter()
        .flat_map(|outcome| outcome.secrets.clone())
        .collect();
    prepared.moved = outcomes
        .iter()
        .flat_map(|outcome| outcome.moved.clone())
        .collect();
    prepared.in_the_way = outcomes
        .iter()
        .flat_map(|outcome| outcome.in_the_way.clone())
        .collect();
    prepared.merged = outcomes
        .iter()
        .filter_map(|outcome| outcome.merged.clone())
        .collect();
    let mut answer = Applied {
        hash: hash::of(prepared.base.records.step, ops_hash, &prepared.changes),
        sites: sites.fills.clone(),
        touches: sites.touches.clone(),
        ..Applied::default()
    };
    for (i, (outcome, item)) in outcomes.into_iter().zip(&request.items).enumerate() {
        answer.counts.count(outcome.status);
        answer.ops.push(AppliedOp {
            i,
            n: item.row,
            status: outcome.status,
            of: outcome.of.into_iter().next(),
            problems: outcome.problems,
        });
    }
    if !logins.is_empty() {
        answer.touches.push(format!(
            "{} to Credentials. Taking the step back leaves {} there.",
            match logins.len() {
                1 => "1 login goes".into(),
                all => format!("{all} logins go"),
            },
            if logins.len() == 1 { "it" } else { "them" }
        ));
        if prepared.changes.is_empty() && sites.writes.is_empty() {
            prepared.for_good = Some("The logins are in Credentials. Remove them there".into());
        }
    }
    prepared.texts = texts;
    prepared.logins = logins;
    prepared.sites = sites;
    prepared.answer = answer;
    Ok(prepared)
}

/// What a list had that must be in no record: what is for the vault is named
/// beside its record here, and goes there when the step is written.
fn held_back(
    app: &App,
    request: &Request,
    draft: &mut Draft,
    moment: &Moment,
    outcomes: &[Outcome],
) -> AppResult<(Vec<Text>, Vec<Login>)> {
    if request.held.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut made: HashMap<&str, &Ref> = HashMap::new();
    let mut stopped: HashSet<u32> = HashSet::new();
    for (item, outcome) in request.items.iter().zip(outcomes) {
        if outcome.status == Status::Stopped {
            stopped.extend(item.row);
        } else if let (Some(tmp), Some(of)) = (ops::tmp_of(&item.op), outcome.of.first()) {
            made.insert(tmp, of);
        }
    }
    let mut texts = Vec::new();
    let mut logins = Vec::new();
    for (row, held) in &request.held {
        let of = match &held.of {
            Holder::There(of) => Some(of),
            Holder::New(tmp) => made.get(tmp.as_str()).copied(),
        };
        let Some(of) = of.filter(|_| !stopped.contains(row)) else {
            continue;
        };
        match &held.to {
            Keep::Vault(name) => {
                let text = secret::from_a_list(draft, moment, of, name, &held.text)
                    .map_err(|err| AppError::invalid(format!("Row {row}: {}", err.message)))?;
                texts.push(text);
            }
            Keep::Credentials { .. } => logins.push((draft.view().name(of), held.clone())),
        }
    }
    Ok((texts, logins::new_ones(app, &logins)?))
}

/// The devices that were put where they are now, whether or not they were
/// there before: whoever ticks *fill the Site* afterwards means those, too.
fn put_somewhere(request: &Request, outcomes: &[Outcome]) -> Vec<Ref> {
    request
        .items
        .iter()
        .zip(outcomes)
        .filter(|(item, outcome)| {
            outcome.status != Status::Stopped
                && match &item.op {
                    Op::Gear(GearOp::Put(_)) => true,
                    Op::Gear(GearOp::Save(op)) => op.set.get("place").is_some(),
                    _ => false,
                }
        })
        .flat_map(|(_, outcome)| outcome.of.iter().cloned())
        .collect()
}

/// Nothing that is written here is different, and the inventory is: that is
/// not *the same*, unless another operation of the list did it already.
fn only_filled(sites: &Sites, view: View<'_>, outcomes: &mut [Outcome]) {
    let mut filled: HashSet<Ref> = sites
        .writes
        .iter()
        .map(|write| view.thing_of(&write.device_id))
        .collect();
    for outcome in outcomes.iter() {
        if outcome.status != Status::Same {
            for of in &outcome.of {
                filled.remove(of);
            }
        }
    }
    for outcome in outcomes {
        if outcome.status == Status::Same && outcome.of.iter().any(|of| filled.remove(of)) {
            outcome.status = Status::Changed;
        }
    }
}

fn whys(given: &BTreeMap<usize, String>, outcomes: &[Outcome]) -> Vec<Why> {
    given
        .iter()
        .filter_map(|(i, why)| Some((*i, why, outcomes.get(*i)?)))
        .flat_map(|(i, why, outcome)| {
            outcome
                .problems
                .iter()
                .filter(|problem| problem.level == Level::Reason)
                .map(move |problem| Why {
                    i,
                    code: problem.code,
                    asked: problem.text.clone(),
                    why: why.clone(),
                })
        })
        .collect()
}

/// A `Ref` that leads nowhere was something once, and the history knows what
/// and who took it away.
fn explain_what_is_gone(app: &App, request: &Request, outcomes: &mut [Outcome]) -> AppResult<()> {
    let mut looked_up = 0;
    for outcome in outcomes.iter_mut() {
        for problem in &mut outcome.problems {
            let Some(of) = problem
                .said
                .as_deref()
                .filter(|_| problem.code == Code::NotFound)
                .and_then(Ref::parse)
            else {
                continue;
            };
            looked_up += 1;
            if looked_up > 50 {
                return Ok(());
            }
            let Some(line) = step::last_of(app.store(), &of)? else {
                continue;
            };
            let name = line
                .head
                .refs
                .iter()
                .find(|named| named.of == of)
                .map_or_else(
                    || format!("That {}", of.kind().spoken()),
                    |named| named.name.clone(),
                );
            problem.text = format!(
                "{name} is not there any more: {} on {} ({}).",
                line.by,
                day(line.stored_at),
                line.title
            );
            // A single edit of something that went meanwhile is a conflict,
            // like one of something that was changed.
            if request.items.len() == 1 {
                problem.code = Code::Changed;
            }
        }
    }
    Ok(())
}

/// Which labs there are, if this list says that a place is one.
async fn labs(app: &App, request: &Request) -> Option<Arc<HashSet<String>>> {
    let says_so = request.items.iter().any(
        |item| matches!(&item.op, Op::Place(PlaceOp::Save(op)) if op.set.get("lab_id").is_some()),
    );
    if !says_so {
        return None;
    }
    let list = match app.rpc("labs.list", json!({})).await {
        Ok(list) => list,
        Err(err) => {
            if err.code != "unknown_method" {
                tracing::warn!("which labs there are is not known: {err}");
            }
            return None;
        }
    };
    let labs = list.as_array()?;
    Some(Arc::new(
        labs.iter()
            .filter_map(|lab| lab["id"].as_str().map(str::to_owned))
            .collect(),
    ))
}

/// A step that is no list of operations: a password that was kept, a text
/// that was forgotten, a lab that is gone. It goes through the same door, is
/// in the same history and takes the same lock.
///
/// `change` writes into the draft, and says in the [`Prepared`] what else
/// there is to say.
pub(crate) async fn inner<F>(
    app: &App,
    caller: &Caller,
    change: F,
) -> AppResult<(Applied, Prepared)>
where
    F: Fn(&mut Draft, &Moment) -> AppResult<Inner> + Send + Sync,
{
    let own = Own {
        caller,
        settings: Arc::new(settings::get(app)?),
        change,
    };
    super::through(app, None, &own).await
}

struct Own<'a, F> {
    caller: &'a Caller,
    settings: Arc<PlacesSettings>,
    change: F,
}

impl<F> Make for Own<'_, F>
where
    F: Fn(&mut Draft, &Moment) -> AppResult<Inner> + Send + Sync,
{
    fn ops_hash(&self) -> &str {
        ""
    }

    async fn make(&self, base: Picture) -> AppResult<Prepared> {
        let moment = moment(self.caller, How::Typed, &self.settings);
        let mut draft = Draft::of(&base);
        let said = (self.change)(&mut draft, &moment)?;
        if let Some(wrong) = ops::at_the_end(&draft, &base, &moment).into_iter().next() {
            return Err(AppError::invalid(wrong.problem.text));
        }
        ops::retire_and_give(&mut draft, &base, &moment, false);
        let mut prepared = Prepared::of(base, draft, self.caller.who.clone(), moment.at);
        prepared.title = said.title;
        prepared.for_good = said.for_good;
        prepared.texts = said.texts;
        prepared.answer.hash = hash::of(
            prepared.base.records.step,
            &hash::of_text(&prepared.title),
            &prepared.changes,
        );
        for change in &prepared.changes {
            prepared.answer.counts.count(Status::Changed);
            prepared.answer.ops.push(AppliedOp {
                i: prepared.answer.ops.len(),
                n: None,
                status: Status::Changed,
                of: Some(change.of.clone()),
                problems: Vec::new(),
            });
        }
        Ok(prepared)
    }
}

/// What a step of our own says of itself.
#[derive(Default)]
pub(crate) struct Inner {
    pub title: String,
    pub for_good: Option<String>,
    /// For the vault.
    pub texts: Vec<Text>,
}

pub(super) fn moment(caller: &Caller, how: How, settings: &Arc<PlacesSettings>) -> Moment {
    Moment {
        at: now_ms(),
        who: caller.who.clone(),
        how,
        settings: settings.clone(),
        labs: None,
    }
}

/// The places something was put into, the last one first.
pub(crate) fn places_put_into(prepared: &Prepared) -> Vec<Ref> {
    let after = prepared.draft.view();
    let mut places = Vec::new();
    for change in prepared.changes.iter().rev() {
        let (Some(row), true) = (&change.after, change.of.is(RefKind::Gear)) else {
            continue;
        };
        let was = change
            .before
            .as_ref()
            .and_then(|row| row.gear()?.place.clone());
        let now = row.gear().and_then(|gear| gear.place.clone());
        if let Some(place) = now
            && Some(&place) != was.as_ref()
            && after.canonical(&place).is_some()
            && !places.contains(&place)
        {
            places.push(place);
        }
    }
    places
}
