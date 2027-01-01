//! A paper and the records, and what comes of them.

use std::collections::{HashMap, HashSet};

use nocturne_app::vault::VaultState;
use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{Names, fold};
use nocturne_cabling::model::{How, Who};
use nocturne_cabling::read::{self, Around, Day, Field, Held, Holder, InVault, Keep, Reading};
use nocturne_cabling::read::{FieldKind as Kind, RowStatus};
use nocturne_cabling::rules::Level;

use super::logins::There;
use super::paper::Paper;
use super::records::Now;
use super::remember;
use crate::door::shelf::{FromReading, Sheet};
use crate::door::{self, Applied, Request, Status};
use crate::out::Caller;
use crate::picture::Picture;
use crate::secret;
use crate::settings::{self, FieldKind};

/// The moment a day begins here. Where the clock is put forward at midnight
/// that day begins an hour later.
fn begins(day: Day) -> i64 {
    use chrono::{Duration, Local, NaiveDate, TimeZone};
    let midnight = NaiveDate::from_ymd_opt(day.year, day.month, day.day)
        .and_then(|day| day.and_hms_opt(0, 0, 0));
    midnight
        .and_then(|midnight| {
            (0..4).find_map(|hours| {
                Local
                    .from_local_datetime(&(midnight + Duration::hours(hours)))
                    .earliest()
            })
        })
        .map_or(0, |at| at.timestamp_millis())
}

/// Everything the engine is told besides the text.
pub(super) fn around<T>(
    app: &App,
    base: &Picture,
    who: &Who,
    paper: &Paper,
    work: impl FnOnce(&Around<'_>) -> AppResult<T>,
) -> AppResult<T> {
    let settings = settings::get(app)?;
    let fields: Vec<Field> = settings
        .fields
        .iter()
        .map(|field| Field {
            key: field.key.clone(),
            name: field.name.clone(),
            kind: match field.kind {
                FieldKind::Text => Kind::Text,
                FieldKind::Number => Kind::Number,
                FieldKind::Date => Kind::Date,
                FieldKind::Choice => Kind::Choice,
                FieldKind::Address => Kind::Address,
                FieldKind::Person => Kind::Person,
            },
            choices: field.choices.clone(),
        })
        .collect();
    let uses: Vec<(String, String)> = settings
        .uses
        .iter()
        .map(|one| (one.id.clone(), one.name.clone()))
        .collect();
    let tables = remember::of(app, who)?;
    let view = base.view();
    let records = Now {
        lab: paper.choices.within.as_ref().and_then(|at| view.lab(at)),
        view,
    };
    work(&Around {
        records: &records,
        fields: &fields,
        uses: &uses,
        remembered: &|headings, heading| remember::role(&tables, headings, heading),
        begins: &begins,
    })
}

/// Read it, and ask the vault about what is to go there.
fn read_paper(app: &App, base: &Picture, who: &Who, paper: &Paper) -> AppResult<Reading> {
    let mut reading = around(app, base, who, paper, |around| {
        read::read(&paper.text, &paper.choices, around).map_err(AppError::invalid)
    })?;
    if reading.rows.iter().all(|row| row.held.is_empty()) {
        return Ok(reading);
    }
    let view = base.view();
    let logins = There::now(app)?;
    let mut named: HashMap<(Holder, String), u32> = HashMap::new();
    let mut failed = None;
    let mut ask = |n: u32, held: &Held| -> AppResult<InVault> {
        match &held.to {
            Keep::Credentials { login } => {
                let login = login.as_deref().unwrap_or_default();
                Ok(if logins.has(login, &held.text) {
                    InVault::Same
                } else {
                    InVault::Goes
                })
            }
            Keep::Vault(name) => {
                let key = (held.of.clone(), fold(name).key);
                if let Some(first) = named.get(&key) {
                    return Ok(InVault::Cannot(format!(
                        "There is another “{name}” for it in row {first}."
                    )));
                }
                named.insert(key, n);
                match &held.of {
                    Holder::There(of) => secret::would_go(app, &view, of, name, &held.text),
                    Holder::New(_) => secret::fits(&held.text),
                }
            }
        }
    };
    reading.ask_the_vault(&paper.choices.take, |n, held| {
        ask(n, held).unwrap_or_else(|err| {
            failed.get_or_insert(err);
            InVault::Goes
        })
    });
    if let Some(err) = failed {
        return Err(err);
    }
    reading.count();
    Ok(reading)
}

/// A long list is read somewhere else than where everybody's questions are
/// answered.
pub(super) async fn read_on(
    app: &App,
    base: &Picture,
    who: &Who,
    paper: &Paper,
) -> AppResult<Reading> {
    let (app, base, who, paper) = (app.clone(), base.clone(), who.clone(), paper.clone());
    tokio::task::spawn_blocking(move || read_paper(&app, &base, &who, &paper))
        .await
        .map_err(|err| AppError::internal(format!("the list could not be read: {err}")))?
}

/// Have the door look at every row, and put what it says into the reading.
///
/// What it stops is taken out of the sheet, and the rest looked at once more:
/// so what is shown is what is written, without a word about skipping. The
/// answer is of the last look, and there is none where nothing is written.
pub(super) async fn ask_the_door(
    app: &App,
    caller: &Caller,
    reading: &mut Reading,
) -> AppResult<(Sheet, Option<Applied>)> {
    let mut without: HashSet<u32> = HashSet::new();
    loop {
        let sheet = Sheet {
            without: without.clone(),
            ..Sheet::of(reading, &without)
        };
        let all = sheet.items(&FromReading::default())?;
        if all.items.is_empty() && all.held.is_empty() {
            hear(reading, None);
            return Ok((sheet, None));
        }
        let request = Request {
            items: all.items,
            held: all.held,
            how: How::Import,
            dry_run: true,
            ..Request::default()
        };
        let applied = door::apply(app, caller, request).await?;
        let stopped: HashSet<u32> = applied
            .ops
            .iter()
            .filter(|op| op.status == Status::Stopped)
            .filter_map(|op| op.n)
            .collect();
        if stopped.is_empty() {
            hear(reading, Some(&applied));
            return Ok((sheet, Some(applied)));
        }
        for row in &mut reading.rows {
            if !stopped.contains(&row.n) {
                continue;
            }
            let problems = applied
                .ops
                .iter()
                .filter(|op| op.n == Some(row.n))
                .flat_map(|op| &op.problems);
            for problem in problems {
                if !row.problems.contains(problem) {
                    row.problems.push(problem.clone());
                }
            }
            row.status = RowStatus::Stopped;
            row.say = row
                .problems
                .iter()
                .find(|problem| problem.level != Level::Look)
                .map_or_else(|| "It cannot be written".into(), |it| it.text.clone());
        }
        without.extend(stopped);
    }
}

/// What the door found in the rows it would write.
fn hear(reading: &mut Reading, applied: Option<&Applied>) {
    let mut of: HashMap<u32, Vec<&door::AppliedOp>> = HashMap::new();
    for op in applied.iter().flat_map(|applied| &applied.ops) {
        if let Some(n) = op.n {
            of.entry(n).or_default().push(op);
        }
    }
    for row in &mut reading.rows {
        let Some(ops) = of.get(&row.n).filter(|_| row.status.writes()) else {
            continue;
        };
        for problem in ops.iter().flat_map(|op| &op.problems) {
            if !row.problems.contains(problem) {
                row.problems.push(problem.clone());
            }
        }
        if ops.iter().all(|op| op.status == Status::Same) {
            row.ops.clear();
            row.after.clear();
            row.settle();
        }
    }
    reading.count();
}

/// What a list is compared with besides the records: the devices of the
/// inventory with what they are found by. Two of these are only ever compared
/// with each other.
pub(super) fn inventory(base: &Picture) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    // They come in no order.
    base.readings.devices().fold(0, |all: u64, seen| {
        let mut one = DefaultHasher::new();
        (&seen.id, &seen.name, &seen.address, &seen.model).hash(&mut one);
        (&seen.serial, &seen.lab, seen.gone.is_some()).hash(&mut one);
        for name in seen.names() {
            name.text.hash(&mut one);
        }
        all.wrapping_add(one.finish())
    })
}

/// Whether a list that was read a while ago still does the same.
///
/// It was compared with the records and the inventory of that moment. If
/// somebody wrote something since, or a device came to the inventory or was
/// called otherwise, it is read again, silently: two windows with the same
/// list would else write every thing of it twice, and a switch that was found
/// in the meantime would stand there a second time as a box of its own.
pub(crate) async fn does_the_same(
    app: &App,
    caller: &Caller,
    base: &Picture,
    request: &Request,
    ops_hash: &str,
) -> AppResult<()> {
    let Some((sheet, wanted)) = &request.list else {
        return Ok(());
    };
    let Some(paper) = &sheet.paper else {
        return Ok(());
    };
    if base.records.step == sheet.step && inventory(base) == sheet.inventory {
        return Ok(());
    }
    let reading = read_on(app, base, &caller.who, paper).await?;
    let now = Sheet::of(&reading, &sheet.without)
        .items(wanted)
        .map(|all| door::hash_of(&all.items, &all.held));
    if now.is_ok_and(|now| now == ops_hash) {
        return Ok(());
    }
    Err(AppError::conflict(
        "Something was written since this list was read, or the inventory has changed, and the \
         list would do something else now. Look at it again before you write.",
    ))
}

/// Whether what is behind a lock keeps the list from being written.
pub(super) fn waits_for_the_vault(app: &App, sheet: &Sheet) -> bool {
    app.vault().state() == VaultState::Locked && sheet.rows.values().any(|row| !row.held.is_empty())
}
