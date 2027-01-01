//! A text that is to be gone: `places.forget`.
//!
//! An ordinary change leaves the old text in the history, where Undo finds
//! it. This one takes it out of the record **and** out of every step that was
//! ever written, with one sentence in its place, and cannot be taken back.
//!
//! The history is read outside the lock, because that is long; steps written
//! meanwhile are read inside it. Two of these at once would each write back
//! what the other just took out, so there is one at a time.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use nocturne_app::store::Store;
use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind, same_name};
use nocturne_cabling::model::{Body, End, How, Rec, Row, Src};
use nocturne_cabling::op::Said;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::prepare::{Prepared, moment};
use super::step::{Detail, Head};
use super::types::{Status, day};
use super::{AppliedOp, Make, hash, sites, through};
use crate::ops::{self, WAS_IN, is_a_person};
use crate::out::Caller;
use crate::picture::{self, Draft, Picture};
use crate::settings;

/// So many steps are read before somebody else gets at the database.
const AT_ONCE: i64 = 200;

/// The sentence that stands there instead begins with it, and ends with a day.
const REMOVED_ON: &str = "removed on ";

/// What of an answer is no text of anybody's. A place may be called "new", and
/// its answer would not be one any more without the word.
const NO_TEXTS: [&str; 6] = ["ref", "rest", "status", "level", "code", "hash"];

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgetParams {
    #[serde(rename = "ref")]
    pub of: Said,
    pub what: What,
}

/// Which of its texts.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum What {
    Name,
    Notes,
    Sits,
    /// One of a person's own fields, by its key.
    Field(String),
}

impl TryFrom<String> for What {
    type Error = String;

    fn try_from(text: String) -> Result<What, String> {
        match text.as_str() {
            "name" => Ok(What::Name),
            "notes" => Ok(What::Notes),
            "sits" => Ok(What::Sits),
            text => match text.strip_prefix("field:") {
                Some(key) if !key.is_empty() => Ok(What::Field(key.to_owned())),
                _ => Err(format!(
                    "`{text}` is not one of `name`, `notes`, `sits` and `field:<key>`"
                )),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Forgotten {
    pub instead: String,
    /// In how many steps of the history it was replaced.
    pub steps: usize,
    /// Where it still stands: the audit trail is never rewritten.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept_in: Vec<String>,
    /// How many pasted lists that wait to be written had it in them. They are
    /// gone, whoever pasted them: each has to be pasted again, without it.
    #[serde(skip_serializing_if = "is_none")]
    pub lists: usize,
}

fn is_none(count: &usize) -> bool {
    *count == 0
}

/// One step of the history as it reads from now on.
#[derive(Clone)]
pub(super) struct Rewritten {
    pub step: i64,
    pub title: String,
    pub head: String,
    pub body: Vec<u8>,
}

/// What a forgotten text changes besides the record: written in the same
/// transaction.
#[derive(Default)]
pub(crate) struct Forgetting {
    pub(super) steps: Vec<Rewritten>,
    /// Records that keep their step: only the words of an import, kept beside
    /// them, had the text in it, or the loose end of a cable.
    pub(super) rows: Vec<Arc<Row>>,
    /// What is gone, for the lists that wait on the shelf.
    texts: BTreeSet<String>,
}

/// One at a time.
#[derive(Default)]
pub(super) struct One(tokio::sync::Mutex<()>);

pub async fn forget(app: &App, caller: &Caller, params: ForgetParams) -> AppResult<Forgotten> {
    let one = app.state::<One>();
    let _one = one.0.lock().await;
    let what = params.what;
    let of = super::history::whose(app, &params.of)?;
    let instead = format!("{REMOVED_ON}{}", day(nocturne_app::util::now_ms()));

    // Every text that ever stood there. What stands there now may change
    // until it is written, and is asked for again then.
    let stood = {
        let (app, of, what) = (app.clone(), of.clone(), what.clone());
        blocking(move || every_text(&app, &of, &what)).await?
    };
    let erase = Arc::new(Erase {
        of: of.clone(),
        what: what.clone(),
        stood,
        instead: instead.clone(),
    });
    let read_until = picture::now(app)?.records.step;
    let read = {
        let (app, erase) = (app.clone(), erase.clone());
        blocking(move || erase.history(app.store(), 0, read_until)).await?
    };
    let gone = Gone {
        app,
        caller,
        ops_hash: hash::of_text(&format!("forget {of} {what:?}")),
        erase: (*erase).clone(),
        read,
        read_until,
    };
    let (_, prepared) = through(app, None, &gone).await?;
    let emptied = {
        let app = app.clone();
        blocking(move || app.store().empty_log()).await
    };
    match emptied {
        Ok(true) => {}
        // It is out of the record either way, and the log is emptied by the
        // next one that can.
        Ok(false) => tracing::warn!("another program reads the database: its log is still there"),
        Err(err) => tracing::warn!("the log of the database could not be emptied: {err}"),
    }
    let Forgetting { steps, texts, .. } = prepared.forgetting.unwrap_or_default();
    // A list that waits would bring it back when it is written. Those of
    // everybody are looked through, and they can be many megabytes.
    let lists = {
        let app = app.clone();
        let texts: Vec<String> = texts.iter().map(|one| one.to_lowercase()).collect();
        blocking(move || {
            Ok(app.state::<super::Door>().shelf.forget(|text| {
                let text = text.to_lowercase();
                texts.iter().any(|one| found_in(&text, None, one).is_some())
            }))
        })
        .await?
    };
    let titles = erase.what == What::Name && !is_a_person(&erase.of);
    Ok(Forgotten {
        instead,
        steps: steps.len(),
        kept_in: if titles && !steps.is_empty() {
            vec!["the audit trail, in the titles of what was done to it".into()]
        } else {
            Vec::new()
        },
        lists,
    })
}

/// A text on its way out.
struct Gone<'a> {
    app: &'a App,
    caller: &'a Caller,
    erase: Erase,
    /// What was read of the history before the lock was taken, and how far.
    read: Read,
    read_until: i64,
    ops_hash: String,
}

impl Make for Gone<'_> {
    fn ops_hash(&self) -> &str {
        &self.ops_hash
    }

    async fn make(&self, base: Picture) -> AppResult<Prepared> {
        let (of, what) = (&self.erase.of, &self.erase.what);
        let stood = every_text(self.app, of, what)?;
        if !stood.any {
            return Err(nothing_there(&base, of, what));
        }
        let erase = Erase {
            stood,
            ..self.erase.clone()
        };
        let (store, last) = (self.app.store(), base.records.step);
        let mut history = if erase.stood == self.read.stood {
            let mut history = self.read.history.clone();
            history.append(&mut erase.history(store, self.read_until, last)?.history);
            history
        } else {
            // Somebody wrote another one meanwhile: that one goes too.
            erase.history(store, 0, last)?.history
        };
        history.sort_by_key(|step| step.step);
        prepare(self.app, self.caller, base, &erase, history, &self.ops_hash).await
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| AppError::internal(format!("the history could not be read: {err}")))?
}

fn nothing_there(base: &Picture, of: &Ref, what: &What) -> AppError {
    let name = base.view().name(of);
    let is_devices = *what == What::Name && of.device_id().is_some();
    if is_devices {
        return AppError::invalid(format!(
            "{name} has its name from the inventory. Rename the device there"
        ));
    }
    let what = match what {
        What::Name => "a name of its own".to_owned(),
        What::Notes => "notes".to_owned(),
        What::Sits => "anybody who sits there".to_owned(),
        What::Field(key) => format!("anything in “{key}”"),
    };
    AppError::invalid(format!("{name} does not have {what}, and never had"))
}

async fn prepare(
    app: &App,
    caller: &Caller,
    base: Picture,
    erase: &Erase,
    steps: Vec<Rewritten>,
    ops_hash: &str,
) -> AppResult<Prepared> {
    let settings = Arc::new(settings::get(app)?);
    let moment = moment(caller, How::Typed, &settings);
    let mut draft = Draft::of(&base);
    if let Some(row) = base.records.row(&erase.of) {
        let mut body = row.body.clone();
        erase.in_body(&mut body);
        if let Body::Place(place) = &mut body {
            // Two rooms whose names were forgotten on one day are still two.
            let name = place.rec.name.clone();
            let mut n = 1;
            while base.view().place(&erase.of).is_some_and(|_| {
                let row = Row {
                    of: erase.of.clone(),
                    rev: 0,
                    body: Body::Place(place.clone()),
                };
                picture::slot_of(&row)
                    .is_some_and(|slot| base.records.slot(&slot).iter().any(|of| *of != erase.of))
            }) {
                n += 1;
                place.rec.name = format!("{name} ({n})");
            }
        }
        draft.write(&erase.of, body);
    }
    if let Some(wrong) = ops::at_the_end(&draft, &base, &moment).into_iter().next() {
        return Err(AppError::invalid(wrong.problem.text));
    }
    let sites = sites::plan(
        app,
        &base,
        &mut draft,
        sites::Fill {
            asked: Some(false),
            ticked: false,
            named: &[],
            over: &[],
        },
    )
    .await?;
    // The words of an import are kept with everything that was made of a row,
    // and the loose end of a cable says what it was plugged into.
    let rows = base
        .records
        .rows()
        .filter(|row| row.of != erase.of)
        .filter_map(|row| {
            let mut body = row.body.clone();
            let quote = &mut body.src_mut().quote;
            let has_it = quote.as_deref().is_some_and(|quote| erase.is_in(quote));
            if has_it {
                *quote = None;
            }
            (erase.at_loose_ends(&mut body) || has_it).then(|| {
                Arc::new(Row {
                    of: row.of.clone(),
                    rev: row.rev,
                    body,
                })
            })
        })
        .collect();
    let whose = if erase.what == What::Name || is_a_person(&erase.of) {
        format!("a {}", erase.of.kind().spoken())
    } else {
        erase.all_out(&draft.view().name(&erase.of))
    };
    let what = match &erase.what {
        What::Name => "the name".to_owned(),
        What::Notes => "the notes".to_owned(),
        What::Sits => "who sits there".to_owned(),
        What::Field(key) => format!("“{key}”"),
    };
    let mut prepared = Prepared::of(base, draft, caller.who.clone(), moment.at);
    prepared.sites = sites;
    prepared.title = format!("Forgot {what} of {whose}");
    prepared.action = "places.forget";
    prepared.for_good = Some("What is forgotten is gone for good".into());
    prepared.about = vec![erase.of.clone()];
    prepared.forgetting = Some(Forgetting {
        steps,
        rows,
        texts: erase.stood.texts.clone(),
    });
    prepared.answer.hash = hash::of(prepared.base.records.step, ops_hash, &prepared.changes);
    prepared.answer.counts.count(Status::Changed);
    prepared.answer.ops.push(AppliedOp {
        i: 0,
        n: None,
        status: Status::Changed,
        of: Some(erase.of.clone()),
        problems: Vec::new(),
    });
    Ok(prepared)
}

// --------------------------------------------------------------- the texts

/// What stood there once, now included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stood {
    /// Anything at all.
    any: bool,
    /// Each text, to be looked for in sentences. A number of an own field is
    /// none: the same number in an old title is another one.
    texts: BTreeSet<String>,
    /// The places it was put together with. Their names are further names of
    /// this one now, and their rows in the history have them as well.
    with: BTreeSet<Ref>,
}

impl Stood {
    fn add(&mut self, text: Option<&str>) {
        let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) else {
            return;
        };
        // What an earlier one left behind is no text of anybody's.
        if is_a_mark(text) {
            return;
        }
        self.any = true;
        // Nobody is called by one letter, and half of all sentences have it.
        if text.chars().count() > 1 {
            self.texts.insert(text.to_owned());
        }
    }

    fn add_own(&mut self, value: Option<&Value>) {
        match value {
            None | Some(Value::Null) => {}
            Some(Value::String(text)) => self.add(Some(text)),
            Some(_) => self.any = true,
        }
    }
}

fn every_text(app: &App, of: &Ref, what: &What) -> AppResult<Stood> {
    let mut texts = Stood::default();
    let base = picture::now(app)?;
    if let Some(row) = base.records.row(of) {
        texts_in(&row.body, what, &mut texts);
    }
    let (mut open, mut others) = (vec![of.clone()], Stood::default());
    while let Some(one) = open.pop() {
        for step in steps_of(app, &one)? {
            let Some(detail) = super::step::detail(app.store(), step)? else {
                continue;
            };
            let mut after = None;
            for row in detail.rows.iter().filter(|row| row.of == one) {
                let read = |body| row.read(body).ok().flatten();
                for body in [read(row.before.as_ref()), read(row.after.as_ref())] {
                    if let Some(body) = &body {
                        texts_in(body, what, &mut texts);
                    }
                    after = body;
                }
            }
            if *what != What::Name {
                continue;
            }
            for gone in after.iter().flat_map(|body| became_part_of(body, &detail)) {
                if let Some(row) = base.records.row(&gone) {
                    // The merge was taken back: it is a place of its own
                    // again, and its names are its own.
                    texts_in(&row.body, what, &mut others);
                } else if gone != *of && texts.with.insert(gone.clone()) {
                    open.push(gone);
                }
            }
        }
    }
    texts.texts.retain(|text| !others.texts.contains(text));
    Ok(texts)
}

/// Every step that changed a record and still says what it changed.
fn steps_of(app: &App, of: &Ref) -> AppResult<Vec<i64>> {
    app.store().with(|conn| {
        conn.prepare(
            "SELECT step FROM places_step_ref
             JOIN places_step ON places_step.id = step
             WHERE ref = ?1 AND inside = 0 AND body IS NOT NULL",
        )?
        .query_map(params![of.as_str()], |row| row.get(0))?
        .collect()
    })
}

/// The places that went in this step and whose names this one has since.
fn became_part_of(after: &Body, detail: &Detail) -> Vec<Ref> {
    let Body::Place(stays) = after else {
        return Vec::new();
    };
    detail
        .rows
        .iter()
        .filter(|row| row.of.is(RefKind::Place) && row.after.is_none())
        .filter(|row| {
            let went = row.read(row.before.as_ref()).ok().flatten();
            went.as_ref().and_then(Body::rec).is_some_and(|went| {
                let aliases = &stays.rec.aliases;
                aliases.iter().any(|one| same_name(&one.name, &went.name))
            })
        })
        .map(|row| row.of.clone())
        .collect()
}

fn texts_in(body: &Body, what: &What, texts: &mut Stood) {
    match (what, body.rec(), body) {
        (What::Name, Some(rec), _) => {
            texts.add(Some(&rec.name));
            for alias in &rec.aliases {
                texts.add(Some(&alias.name));
            }
        }
        (What::Notes, Some(rec), _) => texts.add(rec.notes.as_deref()),
        (What::Notes, None, Body::Port(port)) => texts.add(port.notes.as_deref()),
        (What::Sits, _, Body::Port(port)) => texts.add(port.sits.as_deref()),
        (What::Field(key), Some(rec), _) => texts.add_own(rec.fields.get(key)),
        (What::Field(key), None, Body::Port(port)) => texts.add_own(port.fields.get(key)),
        _ => {}
    }
}

/// "removed on 25 Dec 2026", as it is written here.
fn is_a_mark(text: &str) -> bool {
    text.strip_prefix(REMOVED_ON).is_some_and(|day| {
        let day = day.split(" (").next().unwrap_or(day);
        chrono::NaiveDate::parse_from_str(day, "%d %b %Y").is_ok()
    })
}

/// What is to be taken out, and what stands there instead.
#[derive(Clone)]
struct Erase {
    of: Ref,
    what: What,
    stood: Stood,
    instead: String,
}

/// What was read of the history, and for which texts.
struct Read {
    stood: Stood,
    history: Vec<Rewritten>,
}

impl Erase {
    /// Itself, or a place that is part of it by now.
    fn is_of(&self, of: &Ref) -> bool {
        *of == self.of || self.stood.with.contains(of)
    }

    /// Every step from after one to another that has it somewhere, as it
    /// reads without.
    fn history(&self, store: &Store, after: i64, until: i64) -> AppResult<Read> {
        let mut history = Vec::new();
        let mut from = after;
        while from < until {
            let to = until.min(from + AT_ONCE);
            let steps: Vec<(i64, String, String, Vec<u8>)> = store.with(|conn| {
                conn.prepare_cached(
                    "SELECT id, title, head, body FROM places_step
                     WHERE id > ?1 AND id <= ?2 AND body IS NOT NULL",
                )?
                .query_map(params![from, to], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?
                .collect()
            })?;
            for (step, title, head, body) in steps {
                history.extend(self.step(step, title, &head, &body)?);
            }
            from = to;
        }
        // The line of a step stays when what it changed is no longer kept,
        // and has a title and names all the same.
        if self.what == What::Name {
            history.extend(self.lines_only(store, after, until)?);
        }
        Ok(Read {
            stood: self.stood.clone(),
            history,
        })
    }

    fn lines_only(&self, store: &Store, after: i64, until: i64) -> AppResult<Vec<Rewritten>> {
        let lines: Vec<(i64, String, String)> = store.with(|conn| {
            conn.prepare(
                "SELECT id, title, head FROM places_step
                 WHERE id > ?1 AND id <= ?2 AND body IS NULL",
            )?
            .query_map(params![after, until], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect()
        })?;
        let mut rewritten = Vec::new();
        for (step, title, head) in lines {
            // Not only its own name there: a cable without a number is called
            // by what it connects, and a remark by what it is about.
            let was: Head = serde_json::from_str(&head).unwrap_or_default();
            let mut line = was.clone();
            self.in_head(&mut line);
            let without = self.all_out(&title);
            if without != title || line != was {
                rewritten.push(Rewritten {
                    step,
                    title: without,
                    head: serde_json::to_string(&line)?,
                    body: Vec::new(),
                });
            }
        }
        Ok(rewritten)
    }

    fn step(
        &self,
        step: i64,
        title: String,
        head: &str,
        body: &[u8],
    ) -> AppResult<Option<Rewritten>> {
        let mut detail = Detail::unpack(body)?;
        let mut line: Head = serde_json::from_str(head).unwrap_or_default();
        let before = (title.clone(), line.clone(), detail.clone());
        for row in &mut detail.rows {
            let of = row.of.clone();
            for body in [&mut row.before, &mut row.after].into_iter().flatten() {
                if self.is_of(&of) {
                    self.in_json(body);
                }
                self.quote_in(body);
                self.site_in(body);
                self.loose_ends_in(body);
            }
        }
        for why in &mut detail.whys {
            why.why = self.all_out(&why.why);
            why.asked = self.all_out(&why.asked);
        }
        if let Some(answer) = detail.answer.take() {
            let mut value = serde_json::to_value(&answer)?;
            self.in_every_text(&mut value);
            detail.answer = serde_json::from_value(value).ok();
        }
        if self.what == What::Name {
            // The Site of what stood in it was filled with its name.
            for write in &mut detail.sites {
                write.before = self.all_out(&write.before);
                write.after = self.all_out(&write.after);
            }
            for (of, name) in &mut detail.names {
                *name = if self.is_of(of) {
                    self.instead.clone()
                } else {
                    // "SW-B2 7" is the name of a port, and has that of its
                    // switch in it.
                    self.all_out(name)
                };
            }
            self.in_head(&mut line);
        }
        let title = self.all_out(&title);
        if before == (title.clone(), line.clone(), detail.clone()) {
            return Ok(None);
        }
        Ok(Some(Rewritten {
            step,
            title,
            head: serde_json::to_string(&line)?,
            body: detail.pack()?,
        }))
    }

    fn in_head(&self, head: &mut Head) {
        if self.what != What::Name {
            return;
        }
        for named in &mut head.refs {
            named.name = if self.is_of(&named.of) {
                self.instead.clone()
            } else {
                self.all_out(&named.name)
            };
        }
    }

    /// In the record as it is now. Its import's words go in any case: nobody
    /// can say what of them is the text and what is not.
    fn in_body(&self, body: &mut Body) {
        let instead = || Some(self.instead.clone());
        if let Some(rec) = body.rec_mut() {
            self.in_rec(rec);
        } else if let Body::Port(port) = body {
            match &self.what {
                What::Notes if port.notes.is_some() => port.notes = instead(),
                What::Sits if port.sits.is_some() => port.sits = instead(),
                What::Field(key) => self.in_field(&mut port.fields, key),
                _ => {}
            }
        }
        let src: &mut Src = body.src_mut();
        src.quote = None;
    }

    fn in_rec(&self, rec: &mut Rec) {
        match &self.what {
            What::Name => {
                if !rec.name.is_empty() {
                    rec.name.clone_from(&self.instead);
                }
                rec.aliases.clear();
            }
            What::Notes if rec.notes.is_some() => rec.notes = Some(self.instead.clone()),
            What::Field(key) => self.in_field(&mut rec.fields, key),
            _ => {}
        }
    }

    fn in_field(&self, fields: &mut nocturne_cabling::model::Fields, key: &str) {
        match fields.get_mut(key) {
            Some(Value::String(text)) => text.clone_from(&self.instead),
            // A date or a number has no room for a sentence.
            Some(_) => {
                fields.remove(key);
            }
            None => {}
        }
    }

    /// The same in a row of the history, which may be older than this version
    /// and is changed as the plain data it is.
    fn in_json(&self, body: &mut Value) {
        let Some(fields) = body.as_object_mut() else {
            return;
        };
        let mark = Value::String(self.instead.clone());
        match &self.what {
            What::Name => {
                if fields.contains_key("name") {
                    fields.insert("name".into(), mark);
                }
                fields.remove("aliases");
            }
            What::Notes | What::Sits => {
                let field = if self.what == What::Notes {
                    "notes"
                } else {
                    "sits"
                };
                if fields.contains_key(field) {
                    fields.insert(field.into(), mark);
                }
            }
            What::Field(key) => {
                if let Some(own) = fields.get_mut("fields").and_then(Value::as_object_mut)
                    && own.contains_key(key)
                {
                    own.insert(key.clone(), mark);
                }
            }
        }
        if let Some(src) = fields.get_mut("src").and_then(Value::as_object_mut) {
            src.remove("quote");
        }
    }

    fn quote_in(&self, body: &mut Value) {
        let Some(src) = body.get_mut("src").and_then(Value::as_object_mut) else {
            return;
        };
        let has_it = src
            .get("quote")
            .and_then(Value::as_str)
            .is_some_and(|quote| self.is_in(quote));
        if has_it {
            src.remove("quote");
        }
    }

    /// What a device's record remembers of the Site that was written for it.
    fn site_in(&self, body: &mut Value) {
        if self.what == What::Name
            && let Some(Value::String(site)) = body.get_mut("site")
        {
            *site = self.all_out(site);
        }
    }

    /// The sentence that *out of service* leaves at the end of a cable. What a
    /// person typed there is theirs, and stays.
    fn at_loose_ends(&self, body: &mut Body) -> bool {
        let Body::Cable(cable) = body else {
            return false;
        };
        let mut had_it = false;
        for line in &mut cable.lines {
            for end in [&mut line.a, &mut line.b].into_iter().flatten() {
                if let End::Text { text, .. } = end {
                    had_it |= self.at_loose_end(text);
                }
            }
        }
        had_it
    }

    fn at_loose_end(&self, text: &mut String) -> bool {
        let has_it = self.what == What::Name && text.starts_with(WAS_IN) && self.is_in(text);
        if has_it {
            *text = self.all_out(text);
        }
        has_it
    }

    /// The same in a row of the history.
    fn loose_ends_in(&self, body: &mut Value) {
        let lines = body.get_mut("lines").and_then(Value::as_array_mut);
        for line in lines.into_iter().flatten() {
            for end in ["a", "b"] {
                let text = line.get_mut(end).and_then(|end| end.get_mut("text"));
                if let Some(Value::String(text)) = text {
                    self.at_loose_end(text);
                }
            }
        }
    }

    fn in_every_text(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.all_out(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.in_every_text(item)),
            Value::Object(fields) => fields
                .iter_mut()
                .filter(|(key, _)| !NO_TEXTS.contains(&key.as_str()))
                .for_each(|(_, value)| self.in_every_text(value)),
            _ => {}
        }
    }

    fn is_in(&self, text: &str) -> bool {
        !self.found(text).is_empty()
    }

    /// A sentence without any of them.
    fn all_out(&self, text: &str) -> String {
        let mut without = String::with_capacity(text.len());
        let mut from = 0;
        for part in self.found(text) {
            without.push_str(&text[from..part.start]);
            without.push_str(&self.instead);
            from = part.end;
        }
        without.push_str(&text[from..]);
        without
    }

    /// Where any of them stands. Two that overlap are one: with "PC" gone out
    /// of "PC Ann Miller", nothing would find the rest of it. What an earlier
    /// one left behind is no text of anybody's, also when somebody is called
    /// "May".
    fn found(&self, text: &str) -> Vec<Range<usize>> {
        let mut found: Vec<Range<usize>> = Vec::new();
        for one in &self.stood.texts {
            let mut from = 0;
            while let Some(at) = found_in(&text[from..], text[..from].chars().next_back(), one) {
                let start = from + at;
                from = start + one.len();
                found.push(start..from);
            }
        }
        if found.is_empty() {
            return found;
        }
        let marks = marks_in(text);
        found.retain(|part| {
            !marks
                .iter()
                .any(|mark| mark.start <= part.start && part.end <= mark.end)
        });
        found.sort_by_key(|part| part.start);
        let mut apart: Vec<Range<usize>> = Vec::new();
        for part in found {
            match apart.last_mut() {
                Some(last) if part.start < last.end => last.end = last.end.max(part.end),
                _ => apart.push(part),
            }
        }
        apart
    }
}

/// Every "removed on 25 Dec 2026" in a text.
fn marks_in(text: &str) -> Vec<Range<usize>> {
    let mut marks = Vec::new();
    for (start, _) in text.match_indices(REMOVED_ON) {
        // The day has two digits or one.
        let day = start + REMOVED_ON.len();
        let end = ["25 Dec 2026", "5 Dec 2026"]
            .iter()
            .map(|like| day + like.len())
            .find(|end| text.get(start..*end).is_some_and(is_a_mark));
        marks.extend(end.map(|end| start..end));
    }
    marks
}

/// Where it stands as words of its own: `Ann` is not in `Annex`. `before` is
/// what stands in front of the text, which may be the rest of a longer one.
fn found_in(text: &str, before: Option<char>, one: &str) -> Option<usize> {
    let word = |ch: Option<char>| ch.is_some_and(char::is_alphanumeric);
    let mut from = 0;
    while let Some(at) = text[from..].find(one) {
        let (start, end) = (from + at, from + at + one.len());
        let before = text[..start].chars().next_back().or(before);
        let after = text[end..].chars().next();
        let inside = (word(before) && word(one.chars().next()))
            || (word(after) && word(one.chars().next_back()));
        if !inside {
            return Some(start);
        }
        from = start + one.chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Write the history as it reads from now on, in the transaction of the step
/// that forgets.
pub(super) fn write(
    tx: &rusqlite::Transaction<'_>,
    forgetting: &Forgetting,
) -> rusqlite::Result<()> {
    for step in &forgetting.steps {
        let there: Option<bool> = tx
            .query_row(
                "SELECT body IS NOT NULL FROM places_step WHERE id = ?1",
                params![step.step],
                |row| row.get(0),
            )
            .optional()?;
        // Its rows may have come to the end of their time meanwhile.
        let body = (there == Some(true)).then_some(&step.body);
        tx.prepare_cached("UPDATE places_step SET title = ?2, head = ?3, body = ?4 WHERE id = ?1")?
            .execute(params![step.step, step.title, step.head, body])?;
    }
    for row in &forgetting.rows {
        tx.prepare_cached("UPDATE places_record SET body = ?3 WHERE kind = ?1 AND id = ?2")?
            .execute(params![
                row.of.kind().word(),
                row.of.id(),
                row.body.to_value().to_string()
            ])?;
    }
    Ok(())
}
