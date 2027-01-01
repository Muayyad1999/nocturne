//! Text that becomes operations: `places.read`, `places.read.rest` and
//! `places.readings`.
//!
//! A pasted list, one line or a file becomes rows with their questions, and
//! nothing is written. What the rows mean is the engine's to say
//! (`nocturne_cabling::read`); whether they can be written is the door's, who
//! is asked with a dry run like anybody else. What is to be written waits an
//! hour on the shelf ([`crate::door::shelf`]), and `places.apply {reading}`
//! takes it from there: one list, one step.

pub(crate) mod logins;
mod make;
mod paper;
mod records;
mod remember;

use std::collections::BTreeMap;
use std::sync::Arc;

use nocturne_app::{App, AppBuilder, AppResult};
use nocturne_cabling::op::Right;
use nocturne_cabling::read::{
    About, Choices, OTHERS, Plain, ReadRow, Reading, RowStatus, Signature, rest_as_csv,
    said_of_the_blank, signature,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::door::shelf::{Sheet, Waiting};
use crate::door::{self, Door, SiteFill};
use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture;
use crate::tree::Rows;

pub(crate) use make::does_the_same;
pub use paper::Paper;

const NEVER: Assistant =
    Assistant::Never("a list may have passwords in it, and a person says yes to what it does");

/// As many rows at once as a page shows without being asked for more.
const A_PAGE: usize = 500;

pub fn init(builder: &mut AppBuilder) {
    builder.state(remember::Lock::default());
    out::add(
        builder,
        Mark {
            method: "places.read",
            takes: Takes::One(Right::Document),
            reach: Reach::Thing,
            refs: &["in"],
            assistant: NEVER,
        },
        |app: App, caller: Caller, params: Map<String, Value>| async move {
            read(&app, &caller, params).await
        },
    );
    out::add(
        builder,
        Mark {
            method: "places.read.rest",
            takes: Takes::One(Right::Document),
            reach: Reach::Own,
            refs: &[],
            assistant: NEVER,
        },
        |app: App, caller: Caller, params: RestParams| async move { rest(&app, &caller, params).await },
    );
    out::add(
        builder,
        Mark {
            method: "places.readings",
            takes: Takes::One(Right::Document),
            reach: Reach::Own,
            refs: &[],
            assistant: NEVER,
        },
        |app: App, caller: Caller, params: ReadingsParams| async move {
            readings(&app, &caller, params)
        },
    );
}

/// What of the rows is answered.
#[derive(Default)]
struct Page {
    show: Option<Vec<RowStatus>>,
    offset: usize,
    limit: Option<usize>,
}

/// A list, read.
#[derive(Serialize)]
struct Answer {
    /// What is sent back, to `places.read` with what else a person says and
    /// to `places.apply` when it is right.
    id: String,
    until: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<FileRead>,
    #[serde(flatten)]
    reading: Reading,
    /// How many rows there are of those that were asked for.
    total: usize,
    /// What a column can be taken as.
    menu: Vec<Group>,
    /// Everything that was said so far.
    choices: Choices,
    /// Of what would be written, for `places.apply`; missing where that is
    /// nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sites: Vec<SiteFill>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    touches: Vec<String>,
    /// Something of it goes to the vault, and that has to be unlocked first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    vault_locked: bool,
    /// The step it was written with, in whole or in part.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<i64>,
    /// The step that took it back.
    #[serde(skip_serializing_if = "Option::is_none")]
    undone_by: Option<i64>,
}

/// How the bytes of a file were understood.
#[derive(Serialize)]
struct FileRead {
    encoding: &'static str,
    /// The bytes do not say in which script they are; `others` can be chosen.
    doubtful: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    others: Vec<Encoding>,
}

#[derive(Serialize)]
struct Encoding {
    encoding: &'static str,
    label: &'static str,
}

#[derive(Serialize)]
struct Group {
    /// The heading in the menu. Empty for what stands above all of them.
    group: &'static str,
    columns: Vec<Choice>,
}

#[derive(Serialize)]
struct Choice {
    #[serde(rename = "as")]
    word: String,
    label: String,
}

fn menu(about: About, fields: &[(String, String)]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut add = |group: &'static str, word: String, label: String| {
        let choice = Choice { word, label };
        match groups.iter_mut().find(|one| one.group == group) {
            Some(one) => one.columns.push(choice),
            None => groups.push(Group {
                group,
                columns: vec![choice],
            }),
        }
    };
    let mut is_held = false;
    for plain in about.menu() {
        add(plain.group(), plain.word().into(), plain.label().into());
        is_held |= plain == Plain::Credentials;
    }
    if is_held {
        let group = Plain::Credentials.group();
        add(
            group,
            "vault".into(),
            "Code or password, to the vault".into(),
        );
        for (key, name) in fields {
            add("Your own fields", format!("field:{key}"), name.clone());
        }
    }
    groups
}

/// Of the parameters those that are about the answer.
fn page(params: &mut Map<String, Value>) -> AppResult<Page> {
    fn take<T: serde::de::DeserializeOwned>(
        params: &mut Map<String, Value>,
        name: &str,
    ) -> AppResult<Option<T>> {
        match params.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => serde_json::from_value(value).map(Some).map_err(|err| {
                nocturne_app::AppError::invalid(format!("`{name}` is not what it has to be: {err}"))
            }),
        }
    }
    Ok(Page {
        show: take(params, "show")?,
        offset: take(params, "offset")?.unwrap_or_default(),
        limit: take(params, "limit")?,
    })
}

async fn read(app: &App, caller: &Caller, mut params: Map<String, Value>) -> AppResult<Answer> {
    let page = page(&mut params)?;
    let mut said = paper::Said::of(params)?;
    let shelf = &app.state::<Door>().shelf;
    // A list and an id together: the same place on the shelf, and everything
    // about the list said anew.
    let before = match &said.id {
        Some(id) => Some(shelf.get(&caller.who, id)?),
        None => None,
    };
    let old = before.as_ref().and_then(|one| one.sheet.paper.clone());
    let has_list = said.has_list();
    let base = picture::now(app)?;
    said.find_the_place(&base.view())?;
    let paper = said.paper(old.as_deref())?;
    let mut reading = make::read_on(app, &base, &caller.who, &paper).await?;
    let (sheet, applied) = make::ask_the_door(app, caller, &mut reading).await?;
    let vault_locked = make::waits_for_the_vault(app, &sheet);
    let paper = Arc::new(paper);
    let sheet = Sheet {
        paper: Some(paper.clone()),
        step: base.records.step,
        inventory: make::inventory(&base),
        line: Some(Line::of(&paper, &reading)),
        ..sheet
    };
    let (id, until) = match &before {
        Some(one) => (one.id.clone(), shelf.replace(&caller.who, &one.id, sheet)?),
        None => shelf.keep(&caller.who, sheet),
    };
    let rows = std::mem::take(&mut reading.rows);
    let wanted = |row: &ReadRow| {
        page.show
            .as_ref()
            .is_none_or(|show| show.contains(&row.status))
    };
    let held: Vec<u32> = reading
        .columns
        .iter()
        .filter(|column| column.secret.is_some() || column.role.is_secret())
        .map(|column| column.index)
        .collect();
    let all: Vec<ReadRow> = rows.into_iter().filter(wanted).collect();
    let total = all.len();
    reading.rows = all
        .into_iter()
        .skip(page.offset)
        .take(page.limit.unwrap_or(A_PAGE))
        .collect();
    let mut choices = paper.choices.clone();
    // What somebody typed into a cell of a password is a password.
    choices.cells.retain(|cell| {
        !held.contains(&cell.column)
            && nocturne_cabling::rules::looks_like_a_secret(&cell.text).is_none()
    });
    let fields: Vec<(String, String)> = crate::settings::get(app)?
        .fields
        .into_iter()
        .map(|field| (field.key, field.name))
        .collect();
    let (hash, sites, touches) = applied.map_or((None, Vec::new(), Vec::new()), |applied| {
        (Some(applied.hash), applied.sites, applied.touches)
    });
    let step = before.filter(|_| !has_list).and_then(|one| one.step);
    Ok(Answer {
        id,
        until,
        name: paper.name.clone(),
        file: paper.encoding.map(|(encoding, doubtful)| FileRead {
            encoding,
            doubtful,
            others: OTHERS
                .iter()
                .filter(|_| doubtful)
                .map(|(encoding, label)| Encoding { encoding, label })
                .collect(),
        }),
        menu: menu(reading.about, &fields),
        reading,
        total,
        choices,
        hash,
        sites,
        touches,
        vault_locked,
        step,
        undone_by: taken_back(app, step)?,
    })
}

// ------------------------------------------------------- what is not written

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestParams {
    id: String,
    /// Rows that could be written and were not.
    #[serde(default)]
    leave: Vec<u32>,
}

#[derive(Serialize)]
struct Rest {
    /// What the file is to be called.
    name: String,
    csv: String,
    rows: usize,
}

/// The rows with something open, as a table to go on with in a spreadsheet.
async fn rest(app: &App, caller: &Caller, params: RestParams) -> AppResult<Rest> {
    let waiting = app.state::<Door>().shelf.get(&caller.who, &params.id)?;
    let (Some(paper), Some(line)) = (waiting.sheet.paper.clone(), &waiting.sheet.line) else {
        return Err(nocturne_app::AppError::invalid(
            "It was not read from a text",
        ));
    };
    let mut open = line.open.clone();
    for n in params.leave {
        open.entry(n).or_insert_with(|| "Left out".into());
    }
    let called = paper.name.as_deref().unwrap_or("List");
    let stem = called.rsplit_once('.').map_or(called, |(stem, _)| stem);
    let name = format!("{stem} - still open.csv");
    let rows = open.len();
    let base = picture::now(app)?;
    let (app, who) = (app.clone(), caller.who.clone());
    let csv = tokio::task::spawn_blocking(move || {
        make::around(&app, &base, &who, &paper, |around| {
            rest_as_csv(&paper.text, &paper.choices, around, &open)
                .map_err(nocturne_app::AppError::invalid)
        })
    })
    .await
    .map_err(|err| {
        nocturne_app::AppError::internal(format!("the table could not be made: {err}"))
    })??;
    Ok(Rest { name, csv, rows })
}

// ------------------------------------------------------------- what waits

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadingsParams {
    /// Forget this one.
    #[serde(default)]
    drop: Option<String>,
}

/// What the list of those that wait says of one.
#[derive(Clone, Debug)]
pub struct Line {
    about: About,
    lines: u32,
    /// The first words in it that are no secret, to know it again.
    begins: String,
    counts: BTreeMap<RowStatus, u32>,
    /// The rows that are not written, and what is open in each.
    open: BTreeMap<u32, String>,
}

impl Line {
    fn of(paper: &Paper, reading: &Reading) -> Line {
        let first = reading
            .rows
            .iter()
            .find(|row| row.status != RowStatus::Skipped)
            .map(|row| {
                let cells: Vec<&str> = row
                    .cells
                    .iter()
                    .filter_map(|cell| cell.text.as_deref())
                    .collect();
                cells.join(" · ")
            });
        let begins = paper
            .name
            .clone()
            .or_else(|| reading.titles.first().cloned())
            .or(first)
            .unwrap_or_default();
        Line {
            about: reading.about,
            lines: reading.lines,
            begins: begins.chars().take(80).collect(),
            counts: reading.counts.clone(),
            open: reading.open(),
        }
    }
}

#[derive(Serialize)]
struct WaitingRow {
    id: String,
    /// When it was pasted, and until when it waits.
    at: i64,
    until: i64,
    #[serde(rename = "as")]
    about: About,
    begins: String,
    lines: u32,
    counts: BTreeMap<RowStatus, u32>,
    /// The step that wrote the rest of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<i64>,
    /// The step that took that one back.
    #[serde(skip_serializing_if = "Option::is_none")]
    undone_by: Option<i64>,
}

/// Those that are not written yet, and those of which something is open.
fn readings(app: &App, caller: &Caller, params: ReadingsParams) -> AppResult<Rows<WaitingRow>> {
    let shelf = &app.state::<Door>().shelf;
    if let Some(id) = &params.drop {
        shelf.drop(&caller.who, id)?;
    }
    let row = |one: Waiting| {
        let line = one.sheet.line.as_ref()?;
        if one.step.is_some() && line.open.is_empty() {
            return None;
        }
        Some(taken_back(app, one.step).map(|undone_by| WaitingRow {
            id: one.id,
            at: one.at,
            until: one.until,
            about: line.about,
            begins: line.begins.clone(),
            lines: line.lines,
            counts: line.counts.clone(),
            step: one.step,
            undone_by,
        }))
    };
    let rows = shelf.waiting(&caller.who).into_iter();
    Ok(Rows::all(rows.filter_map(row).collect::<AppResult<_>>()?))
}

/// Which step took back the one a list was written with.
fn taken_back(app: &App, step: Option<i64>) -> AppResult<Option<i64>> {
    step.map_or(Ok(None), |step| door::undone_by(app.store(), step))
}

/// It is a step now. What was said of its columns holds for the next list
/// with these headings.
pub(crate) fn was_written(app: &App, caller: &Caller, sheet: &Sheet) {
    let Some(paper) = sheet.paper.as_deref() else {
        return;
    };
    if let Some((heading, role)) = said_of_the_blank(&paper.choices.answers) {
        // Such a list has no headings, so it stands for all of its kind.
        let signature = Signature {
            whole: heading.to_owned(),
            headings: vec![heading.to_owned()],
        };
        let chosen = BTreeMap::from([(0, role)]);
        if let Err(err) = remember::keep(app, &caller.who, &signature, &chosen) {
            tracing::warn!("what was said of the blank in a list was not kept: {err}");
        }
    }
    if paper.choices.columns.is_empty() {
        return;
    }
    let kept = picture::now(app).and_then(|base| {
        let signature = make::around(app, &base, &caller.who, paper, |around| {
            Ok(signature(&paper.text, &paper.choices, around))
        })?;
        match signature {
            Some(signature) => remember::keep(app, &caller.who, &signature, &paper.choices.columns),
            None => Ok(()),
        }
    });
    if let Err(err) = kept {
        // The step is written; this only spares a click next time.
        tracing::warn!("what was said of the columns of a list was not kept: {err}");
    }
}
