//! The one door in: every write, whoever asks for it, is a list of operations
//! through here.
//!
//! So there is one preview, one history, one Undo, one line in the audit trail
//! and one event. The contract is "One door for every write" in
//! `docs/dev/spec-physical.md`.

mod follow;
mod forget;
mod hash;
mod history;
mod prepare;
mod set;
pub mod shelf;
mod sites;
mod step;
mod types;
mod undo;
mod write;

use std::sync::Arc;

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppBuilder, AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Body, Row};
use nocturne_cabling::op::{MAX_OPS, Right};
use nocturne_cabling::rules::Code;
use serde_json::json;

pub use history::{HistoryPage, HistoryParams, HistoryRow};
pub use set::{SetParams, SetResult};
pub use sites::site_text;
pub(crate) use step::undone_by;
pub use step::{NAMED, Named};
pub use types::{
    Applied, AppliedOp, ApplyParams, Counts, Item, MovedRow, Request, SiteFill, Status, day,
};
pub use undo::{UndoParams, Undone};

pub(crate) use hash::{of_items as hash_of, of_text as hash_of_text};
pub(crate) use prepare::{Inner, Prepared, inner, places_put_into};

use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::{self, Picture, Pictures};
use crate::read::logins::{self, Login};
use crate::secret::Texts;
use step::{Answer, Detail, Head, SiteWrite, StepRow};
use write::{Refused, Sheet};

/// Everything the door keeps while the application runs.
#[derive(Default)]
pub struct Door {
    /// What was read from a text and waits to be written.
    pub shelf: shelf::Shelf,
    /// One step at a time.
    writing: tokio::sync::Mutex<()>,
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Door::default());
    builder.state(forget::One::default());
    out::add(
        builder,
        Mark {
            method: "places.apply",
            takes: Takes::ByOperation,
            reach: Reach::Thing,
            refs: &["ops[]", "reading.change[].ops[]"],
            assistant: Assistant::Never("a person writes down where things are, or says yes to it"),
        },
        |app: App, caller: Caller, params: ApplyParams| async move {
            let door = app.state::<Door>();
            let request = params.request(&door.shelf, &caller.who)?;
            let list = request.list.clone();
            let applied = apply(&app, &caller, request).await?;
            if let (Some((sheet, wanted)), Some(step)) = (list, applied.step) {
                door.shelf.written(&caller.who, &wanted.id, step);
                crate::read::was_written(&app, &caller, &sheet);
            }
            Ok(applied)
        },
    );
    out::add(
        builder,
        Mark {
            method: "places.undo",
            takes: Takes::One(Right::Document),
            reach: Reach::Thing,
            refs: &["only[]"],
            assistant: Assistant::Never("only a person takes back what a person wrote"),
        },
        |app: App, caller: Caller, params: UndoParams| async move {
            undo::undo(&app, &caller, params).await
        },
    );
    out::add(
        builder,
        Mark {
            method: "places.set",
            takes: Takes::One(Right::Document),
            reach: Reach::Thing,
            refs: &["things[]", "to"],
            assistant: Assistant::Never("a person writes down where things are, or says yes to it"),
        },
        |app: App, caller: Caller, params: SetParams| async move {
            set::set(&app, &caller, params).await
        },
    );
    out::add(
        builder,
        Mark {
            method: "places.history",
            takes: Takes::One(Right::See),
            reach: Reach::Narrow,
            refs: &["ref"],
            assistant: Assistant::Never("the history says who did what, and who sat where"),
        },
        |app: App, _: Caller, params: HistoryParams| async move { history::history(&app, params) },
    );
    out::add(
        builder,
        Mark {
            method: "places.forget",
            takes: Takes::One(Right::Arrange),
            reach: Reach::Thing,
            refs: &["ref"],
            assistant: Assistant::Never("what is forgotten is gone for good"),
        },
        |app: App, caller: Caller, params: forget::ForgetParams| async move {
            forget::forget(&app, &caller, params).await
        },
    );
    follow::init(builder);
}

/// Something that can be made into a step: of these records, and again of
/// others when somebody was quicker.
pub(crate) trait Make: Send + Sync {
    /// What the caller sent, as one word. A repeat of the same `once` with
    /// another one is no repeat.
    fn ops_hash(&self) -> &str;

    /// Work it out. An error means that nothing is written.
    fn make(&self, base: Picture) -> impl Future<Output = AppResult<Prepared>> + Send;
}

/// A list of operations.
struct List<'a> {
    app: &'a App,
    caller: &'a Caller,
    request: Arc<Request>,
    ops_hash: String,
}

impl Make for List<'_> {
    fn ops_hash(&self) -> &str {
        &self.ops_hash
    }

    async fn make(&self, base: Picture) -> AppResult<Prepared> {
        let prepared =
            prepare::list(self.app, self.caller, base, &self.request, &self.ops_hash).await?;
        may_be_written(self.app, &self.request, &prepared)?;
        Ok(prepared)
    }
}

/// Check a list of operations, and unless it is only to be shown, write it as
/// one step.
pub async fn apply(app: &App, caller: &Caller, request: Request) -> AppResult<Applied> {
    let request = Arc::new(request.checked()?);
    let ops_hash = hash::of_items(&request.items, &request.held);
    if request.dry_run {
        let base = picture::now(app)?;
        let prepared = prepare::list(app, caller, base, &request, &ops_hash).await?;
        return Ok(prepared.shown());
    }
    let once = request.once.clone();
    let list = List {
        app,
        caller,
        request,
        ops_hash,
    };
    let (applied, _) = through(app, once.as_deref(), &list).await?;
    Ok(applied)
}

/// So often a step is made again outside the lock because somebody was
/// quicker. After that it is made inside, where nobody is.
const AGAIN: usize = 3;

/// Make a step, and write it if nothing moved meanwhile.
///
/// Making it is the long part, and is done while others may write. If they
/// did, what was made is thrown away: it was made for records that are not
/// those any more.
pub(crate) async fn through<M: Make>(
    app: &App,
    once: Option<&str>,
    step: &M,
) -> AppResult<(Applied, Prepared)> {
    let answered = |app: &App| match once {
        Some(once) => step::answered(app.store(), once, step.ops_hash()),
        None => Ok(None),
    };
    let door = app.state::<Door>();
    let mut tries = 0;
    loop {
        if let Some(before) = answered(app)? {
            let base = picture::now(app)?;
            return Ok((before.applied, Prepared::answered(base, before.also)));
        }
        let mut prepared = step.make(picture::now(app)?).await?;
        let writing = door.writing.lock().await;
        // Whoever sent the same a moment ago may have been let in first.
        if let Some(before) = answered(app)? {
            prepared.also = before.also;
            return Ok((before.applied, prepared));
        }
        let now = picture::now(app)?;
        if now.records.step != prepared.base.records.step
            || !sites::read_as_before(&now, &prepared.sites.writes)
        {
            tries += 1;
            if tries < AGAIN {
                drop(writing);
                continue;
            }
            prepared = step.make(picture::now(app)?).await?;
        }
        let applied = commit(app, &mut prepared, once, step.ops_hash()).await?;
        drop(writing);
        return Ok((applied, prepared));
    }
}

/// Whether what was prepared is what was shown, and nothing in it is stopped.
fn may_be_written(app: &App, request: &Request, prepared: &Prepared) -> AppResult<()> {
    if let Some(shown) = &request.hash {
        hash::is_what_was_shown(app, shown, prepared)?;
    }
    if request.skip_stopped {
        return Ok(());
    }
    if !prepared.moved.is_empty() {
        return Err(changed_since(app, &prepared.moved, prepared)?);
    }
    let applied = &prepared.answer;
    let Some(first) = applied.first_stop() else {
        return Ok(());
    };
    let text = match (applied.counts.stopped, applied.ops.len()) {
        (_, 1) => first.text.clone(),
        (stopped, all) => format!(
            "{stopped} of {all} operations cannot be done, and nothing was written: {}",
            first.text
        ),
    };
    let is_gone = applied.ops.len() == 1 && first.code == Code::Changed;
    let err = if is_gone {
        AppError::conflict(text)
    } else {
        AppError::invalid(text)
    };
    Err(err.with_details(serde_json::to_value(applied)?))
}

/// `conflict`, with what, who and when.
pub(crate) fn changed_since(app: &App, moved: &[Ref], prepared: &Prepared) -> AppResult<AppError> {
    let rows = moved
        .iter()
        .map(|of| moved_row(app, of, prepared))
        .collect::<AppResult<Vec<_>>>()?;
    let who = rows
        .first()
        .map(|row| {
            let by = row.by.as_deref().unwrap_or("Somebody");
            match row.at {
                Some(at) => format!("{by} changed {} on {}", row.name, day(at)),
                None => format!("{by} changed {}", row.name),
            }
        })
        .unwrap_or_default();
    let more = match rows.len() {
        0 | 1 => String::new(),
        several => format!(", and {} more", several - 1),
    };
    Ok(
        AppError::conflict(format!("{who}{more}. Look at it again before you write."))
            .with_details(json!({ "rows": rows })),
    )
}

fn moved_row(app: &App, of: &Ref, prepared: &Prepared) -> AppResult<MovedRow> {
    let view = prepared.base.view();
    let last = step::last_of(app.store(), of)?;
    let name = match (view.canonical(of), &last) {
        (Some(_), _) | (None, None) => view.name(of),
        (None, Some(line)) => line
            .head
            .refs
            .iter()
            .find(|named| named.of == *of)
            .map_or_else(|| view.name(of), |named| named.name.clone()),
    };
    Ok(MovedRow {
        of: of.clone(),
        name,
        by: last.as_ref().map(|line| line.by.clone()),
        at: last.as_ref().map(|line| line.stored_at),
        step: last.as_ref().map(|line| line.id),
    })
}

/// Write what was prepared. The caller holds the lock.
async fn commit(
    app: &App,
    prepared: &mut Prepared,
    once: Option<&str>,
    ops_hash: &str,
) -> AppResult<Applied> {
    let mut applied = prepared.answer.clone();
    if prepared.changes.is_empty()
        && prepared.sites.writes.is_empty()
        && prepared.forgetting.is_none()
        && prepared.logins.is_empty()
    {
        // Nothing says anything else than before: that is no step.
        return Ok(applied);
    }
    let step = prepared.base.records.step + 1;
    applied.step = Some(step);
    sign(prepared, step);
    let new = std::mem::take(&mut prepared.texts);
    let texts = Texts::of(app, new, &prepared.secrets, &prepared.changes)?;
    let (before, after) = (prepared.base.view(), prepared.draft.view());
    let answer = once.map(|_| Answer {
        applied: applied.clone(),
        also: prepared.also.clone(),
    });
    let (detail, head) = kept(prepared, answer);
    let about = step::about(&prepared.about, &prepared.changes, before, after);
    let how = serde_json::to_value(prepared.how)?;
    let given = prepared.draft.changes_given();
    let sheet = Sheet {
        step,
        made_on: prepared.base.records.step,
        at: prepared.at,
        stored_at: now_ms(),
        by: &prepared.by,
        title: &prepared.title,
        how: how.as_str().unwrap_or("typed"),
        ticket: prepared.ticket.as_deref(),
        run: prepared.run.as_deref(),
        once,
        ops_hash,
        undoes: prepared.undoes,
        undone: &prepared.undone,
        head: &head,
        detail: &detail,
        changes: &prepared.changes,
        given: &given,
        about: &about,
        forgetting: prepared.forgetting.as_ref(),
    };
    with_the_others(
        app,
        &prepared.sites.writes,
        &texts,
        &prepared.logins,
        &sheet,
    )
    .await?;

    let mut records = prepared.draft.finished(step, &prepared.changes);
    for row in prepared.forgetting.iter().flat_map(|all| &all.rows) {
        records.put(&row.of, Some(row.clone()));
    }
    app.state::<Pictures>().replace(records);
    texts.clear(app);
    tell(app, prepared, step, &head);
    Ok(applied)
}

/// Every row says from now on which step wrote it, and what it was made from.
fn sign(prepared: &mut Prepared, step: i64) {
    for change in &mut prepared.changes {
        let Some(row) = &change.after else { continue };
        let mut body = row.body.clone();
        let src = body.src_mut();
        src.how = prepared.how;
        src.by = prepared.by.clone();
        src.at = prepared.at;
        src.step = step;
        if let Some(quote) = prepared.quotes.get(&change.of) {
            src.quote = Some(quote.clone());
        }
        change.after = Some(Arc::new(Row {
            of: change.of.clone(),
            rev: step,
            body,
        }));
    }
}

/// What is kept of a step: the part that can be taken back, and the line.
fn kept(prepared: &Prepared, answer: Option<Answer>) -> (Detail, Head) {
    let (before, after) = (prepared.base.view(), prepared.draft.view());
    let names = step::names(&prepared.about, &prepared.changes, before, after);
    let of = prepared.changes.iter().map(|change| &change.of);
    let mut refs: Vec<Named> = Vec::new();
    for of in of.chain(&prepared.about).take(NAMED) {
        if refs.iter().all(|named| named.of != *of) {
            refs.push(Named {
                of: of.clone(),
                name: names.get(of).cloned().unwrap_or_else(|| after.name(of)),
            });
        }
    }
    let head = Head {
        count: prepared.changes.len().max(refs.len()),
        refs,
        for_good: prepared.for_good.clone(),
    };
    let detail = Detail {
        rows: if prepared.forgetting.is_some() {
            Vec::new()
        } else {
            prepared.changes.iter().map(StepRow::of).collect()
        },
        names,
        // Nothing of a step that forgets is ever taken back, and the Site it
        // goes from has the name that was forgotten.
        sites: if prepared.forgetting.is_some() {
            Vec::new()
        } else {
            prepared.sites.writes.clone()
        },
        whys: prepared.whys.clone(),
        sent: prepared.sent,
        answer,
    };
    (detail, head)
}

/// The step, and what others keep of it. The inventory and the vault first: if
/// one of them refuses there is no step; and if the step fails, what they were
/// told is taken back.
async fn with_the_others(
    app: &App,
    writes: &[SiteWrite],
    texts: &Texts,
    logins: &[Login],
    sheet: &Sheet<'_>,
) -> AppResult<()> {
    if let Err(err) = sites::into_the_inventory(app, writes).await {
        sites::take_back(app, writes).await;
        return Err(err);
    }
    let was = match texts.put(app) {
        Ok(was) => was,
        Err(err) => {
            sites::take_back(app, writes).await;
            return Err(err);
        }
    };
    let made = match logins::make(app, logins) {
        Ok(made) => made,
        Err(err) => {
            Texts::take_back(app, was);
            sites::take_back(app, writes).await;
            return Err(err);
        }
    };
    let err = match write::write(app.store(), sheet) {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(refused)) => why_refused(app, &refused),
        Err(err) => err,
    };
    logins::unmake(app, &made);
    Texts::take_back(app, was);
    sites::take_back(app, writes).await;
    Err(err)
}

fn why_refused(app: &App, refused: &Refused) -> AppError {
    match refused {
        Refused::Unreadable(of) => AppError::conflict(format!(
            "{of} is written in a form this version cannot read, and is never overwritten"
        )),
        Refused::Moved => {
            // Another program wrote into the same tables: this one goes on from
            // what is there now.
            if let Err(err) = picture::reload(app) {
                tracing::error!("the records of places cannot be read again: {err}");
            }
            AppError::conflict(
                "The records were changed from outside meanwhile. Look at it again before you \
                 write.",
            )
        }
    }
}

/// The history has it; now the audit trail, and whoever is looking.
fn tell(app: &App, prepared: &Prepared, step: i64, head: &Head) {
    let refs: Vec<&Ref> = head.refs.iter().map(|named| &named.of).collect();
    let mut detail = json!({ "step": step, "refs": refs, "count": head.count });
    if let Some(undoes) = prepared.undoes {
        detail["undoes"] = json!(undoes);
    }
    app.audit(prepared.action, None, prepared.title.clone(), detail);
    let (mut devices, mut places) = (Vec::new(), Vec::new());
    let mut more = head.count > head.refs.len();
    let mut add = |all: &mut Vec<String>, id: String| {
        if all.contains(&id) {
        } else if all.len() < NAMED {
            all.push(id);
        } else {
            more = true;
        }
    };
    for change in &prepared.changes {
        for (row, view) in [
            (&change.before, prepared.base.view()),
            (&change.after, prepared.draft.view()),
        ] {
            let Some(row) = row else { continue };
            let things = match &row.body {
                Body::Cable(cable) => cable.things(),
                Body::Gear(_) => vec![row.of.clone()],
                Body::Port(_) => row.of.gear_of_port().into_iter().collect(),
                _ => Vec::new(),
            };
            for thing in &things {
                if let Some(id) = view.device_id(thing) {
                    add(&mut devices, id.to_owned());
                }
                if let Some(place) = view.inside(thing) {
                    add(&mut places, place.id().to_owned());
                }
            }
            if row.of.is(RefKind::Place) {
                add(&mut places, row.of.id().to_owned());
            }
        }
    }
    app.publish(
        "places.changed",
        &json!({
            "step": step,
            "refs": refs,
            "device_ids": devices,
            "place_ids": places,
            "more": more,
        }),
    );
    crate::mine::follow(app, &prepared.by, prepared);
}

fn too_many(count: usize) -> AppError {
    AppError::invalid(format!(
        "{count} operations are more than the {MAX_OPS} one step may have; send them in several"
    ))
}
