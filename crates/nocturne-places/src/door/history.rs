//! What was changed, by whom and when.

use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{Ref, RefKind};
use nocturne_cabling::model::{Who, WhoKind};
use nocturne_cabling::op::Said;
use rusqlite::params_from_iter;
use rusqlite::types::Value as Sql;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::step::{self, COLUMNS, Line, Named, StepRow};
use super::undo::why_not;
use crate::ops::{any_of, fields_that_differ, not_there, refused};
use crate::picture;
use crate::tree::Page;

/// Written this much later than it was done, both times are said.
const LATER: i64 = 60_000;
/// The most rows of one step that are answered.
const ROWS: usize = 2_000;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HistoryParams {
    #[serde(rename = "ref")]
    pub of: Option<Said>,
    pub step: Option<i64>,
    pub by: Option<String>,
    pub since: Option<i64>,
    pub kinds: Vec<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HistoryRow {
    pub step: i64,
    pub at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written_at: Option<i64>,
    pub by: Who,
    pub title: String,
    pub how: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    pub refs: Vec<Named>,
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undoes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undone_by: Option<i64>,
    pub can_undo: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HistoryChange {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Value>,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct HistoryPage {
    pub rows: Vec<HistoryRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<Vec<HistoryChange>>,
    /// How many more rows the step changed than are answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cut: Option<usize>,
}

impl From<Line> for HistoryRow {
    fn from(line: Line) -> HistoryRow {
        let why_not = why_not(&line);
        HistoryRow {
            step: line.id,
            at: line.at,
            written_at: (line.stored_at - line.at > LATER).then_some(line.stored_at),
            by: who(line.by_id, line.by),
            title: line.title,
            how: line.how,
            ticket: line.ticket,
            refs: line.head.refs,
            count: line.head.count,
            undoes: line.undoes,
            undone_by: line.undone_by,
            can_undo: why_not.is_none(),
            why_not,
        }
    }
}

/// As it was kept; who that is now is a question for somebody else.
fn who(id: String, name: String) -> Who {
    let kind = match id.as_str() {
        id if id == Who::here().id => WhoKind::Here,
        id if id == Who::nocturne().id => WhoKind::Nocturne,
        _ => WhoKind::Person,
    };
    Who { kind, id, name }
}

pub fn history(app: &App, params: HistoryParams) -> AppResult<HistoryPage> {
    if let Some(step) = params.step {
        return one(app, step);
    }
    let page = Page::of(params.limit, params.cursor.as_deref())?;
    let mut wheres: Vec<String> = Vec::new();
    let mut values: Vec<Sql> = Vec::new();
    let mut add = |clause: &str, value: Sql| {
        values.push(value);
        wheres.push(clause.replace('?', &format!("?{}", values.len())));
    };
    // The next page begins after the last step of this one, so that a step
    // written meanwhile does not push one out of sight.
    if let Some(before) = page.after() {
        add(
            "id < ?",
            Sql::Integer(i64::try_from(before).unwrap_or(i64::MAX)),
        );
    }
    if let Some(said) = &params.of {
        let of = whose(app, said)?;
        add(
            "id IN (SELECT step FROM places_step_ref WHERE ref = ?)",
            Sql::Text(of.to_string()),
        );
    }
    if let Some(by) = &params.by {
        add("by_id = ?", Sql::Text(by.clone()));
    }
    if let Some(since) = params.since {
        add("stored_at >= ?", Sql::Integer(since));
    }
    if !params.kinds.is_empty() {
        let mut any = Vec::new();
        for word in &params.kinds {
            let kind = RefKind::from_word(word)
                .ok_or_else(|| AppError::invalid(format!("`{word}` is not a kind of record")))?;
            values.push(Sql::Text(format!("{}:%", kind.word())));
            any.push(format!("ref LIKE ?{}", values.len()));
        }
        wheres.push(format!(
            "EXISTS (SELECT 1 FROM places_step_ref
                     WHERE step = places_step.id AND inside = 0 AND ({}))",
            any.join(" OR ")
        ));
    }
    let wheres = if wheres.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", wheres.join(" AND "))
    };
    let sql = format!(
        "SELECT {COLUMNS} FROM places_step {wheres} ORDER BY id DESC LIMIT {}",
        page.limit + 1
    );
    let mut lines: Vec<Line> = app.store().with(|conn| {
        conn.prepare(&sql)?
            .query_map(params_from_iter(values), Line::read)?
            .collect()
    })?;
    let more = lines.len() > page.limit;
    lines.truncate(page.limit);
    Ok(HistoryPage {
        next: more
            .then(|| lines.last().map(|line| line.id.to_string()))
            .flatten(),
        rows: lines.into_iter().map(HistoryRow::from).collect(),
        ..HistoryPage::default()
    })
}

/// Something that is there, by any name; something that is gone by its `Ref`,
/// or by a name the history still knows.
pub(super) fn whose(app: &App, said: &Said) -> AppResult<Ref> {
    let picture = picture::now(app)?;
    let missed = match any_of(&picture.view(), said.as_str()) {
        Ok(of) => return Ok(of),
        Err(problem) => problem,
    };
    if let Some(of) = Ref::parse(said.as_str())
        && step::last_of(app.store(), &of)?.is_some()
    {
        return Ok(of);
    }
    Err(refused(&missed))
}

fn one(app: &App, step: i64) -> AppResult<HistoryPage> {
    let line = step::line(app.store(), step)?
        .ok_or_else(|| not_there(format!("There is no step {step}")))?;
    let mut cut = None;
    let changes = step::detail(app.store(), step)?.map(|detail| {
        cut = detail.rows.len().checked_sub(ROWS).filter(|more| *more > 0);
        let names = detail.names;
        detail
            .rows
            .into_iter()
            .take(ROWS)
            .map(|row| change(row, &names))
            .collect()
    });
    Ok(HistoryPage {
        rows: vec![line.into()],
        next: None,
        changes,
        cut,
    })
}

fn change(row: StepRow, names: &std::collections::BTreeMap<Ref, String>) -> HistoryChange {
    let read = |value: &Option<Value>| row.read(value.as_ref()).ok().flatten();
    let fields = fields_that_differ(read(&row.before).as_ref(), read(&row.after).as_ref());
    // As every record is answered: with its `ref` and the step that wrote it.
    let whole = |value: Option<Value>| {
        value.map(|value| {
            let mut whole = Map::new();
            whole.insert("ref".into(), Value::String(row.of.to_string()));
            let rev = value
                .pointer("/src/step")
                .cloned()
                .unwrap_or(Value::from(0));
            whole.insert("rev".into(), rev);
            if let Value::Object(fields) = value {
                whole.extend(fields);
            }
            Value::Object(whole)
        })
    };
    HistoryChange {
        name: names
            .get(&row.of)
            .cloned()
            .unwrap_or_else(|| format!("a {}", row.of.kind().spoken())),
        fields,
        before: whole(row.before.clone()),
        after: whole(row.after.clone()),
        of: row.of,
    }
}
