//! A step into the tables, in one transaction.
//!
//! What was prepared was prepared on a picture. Before anything is written
//! the tables are asked whether they are still what that picture was, and
//! what must not happen twice is an index of theirs. So a mistake above here
//! ends as an error and never as a record that contradicts itself.

use nocturne_app::AppResult;
use nocturne_app::store::Store;
use nocturne_cabling::ident::Ref;
use nocturne_cabling::model::{Body, Who};
use rusqlite::{OptionalExtension, Transaction, params};

use super::forget::{self, Forgetting};
use super::step::{Detail, Head};
use crate::picture::{Change, Entry, Given, Register, slot_of};

/// Everything of one step, ready to be written.
pub struct Sheet<'a> {
    pub step: i64,
    /// The last step of the picture it was made from.
    pub made_on: i64,
    pub at: i64,
    pub stored_at: i64,
    pub by: &'a Who,
    pub title: &'a str,
    pub how: &'a str,
    pub ticket: Option<&'a str>,
    pub run: Option<&'a str>,
    pub once: Option<&'a str>,
    pub ops_hash: &'a str,
    pub undoes: Option<i64>,
    /// Steps whose *taken back by* changes with this one.
    pub undone: &'a [(i64, Option<i64>)],
    pub head: &'a Head,
    pub detail: &'a Detail,
    pub changes: &'a [Change],
    pub given: &'a [(Entry, Option<Given>)],
    pub about: &'a [(Ref, bool)],
    pub forgetting: Option<&'a Forgetting>,
}

/// Why nothing was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Somebody else wrote in between, into the same tables.
    Moved,
    /// A row is there that this version cannot read.
    Unreadable(String),
}

struct Record {
    kind: &'static str,
    id: String,
    before: Option<i64>,
    had_slot: bool,
    after: Option<(Option<String>, String)>,
}

/// Write it, or nothing.
pub fn write(store: &Store, sheet: &Sheet<'_>) -> AppResult<Result<(), Refused>> {
    // All of the work that needs no table is done before the lock is taken.
    let packed = sheet.detail.pack()?;
    let head = serde_json::to_string(sheet.head)?;
    let records: Vec<Record> = sheet
        .changes
        .iter()
        .map(|change| Record {
            kind: change.of.kind().word(),
            id: change.of.id().to_owned(),
            before: change.before.as_ref().map(|row| row.rev),
            had_slot: change
                .before
                .as_ref()
                .is_some_and(|row| slot_of(row).is_some()),
            after: change
                .after
                .as_ref()
                .map(|row| (slot_of(row), row.body.to_value().to_string())),
        })
        .collect();
    let mut refused = None;
    // What a step replaces may be a name that somebody wants forgotten one day,
    // and then it must not be found in the free room of the file.
    let done = store.scrubbed(|tx| {
        refused = moved(tx, sheet, &records)?;
        if refused.is_none() {
            write_records(tx, sheet.step, &records)?;
            write_ends(tx, sheet.changes)?;
            write_given(tx, sheet.given)?;
            write_step(tx, sheet, &head, &packed)?;
            if let Some(forgetting) = sheet.forgetting {
                forget::write(tx, forgetting)?;
            }
        }
        Ok(())
    });
    done.map(|()| refused.map_or(Ok(()), Err))
}

fn moved(
    tx: &Transaction<'_>,
    sheet: &Sheet<'_>,
    records: &[Record],
) -> rusqlite::Result<Option<Refused>> {
    let last: i64 = tx.query_row("SELECT COALESCE(MAX(id), 0) FROM places_step", [], |row| {
        row.get(0)
    })?;
    if last != sheet.made_on {
        return Ok(Some(Refused::Moved));
    }
    let mut rev = tx.prepare_cached("SELECT rev FROM places_record WHERE kind = ?1 AND id = ?2")?;
    for record in records {
        let there: Option<i64> = rev
            .query_row(params![record.kind, record.id], |row| row.get(0))
            .optional()?;
        if there != record.before {
            return Ok(Some(if record.before.is_none() {
                Refused::Unreadable(format!("{}:{}", record.kind, record.id))
            } else {
                Refused::Moved
            }));
        }
    }
    Ok(None)
}

fn write_records(tx: &Transaction<'_>, step: i64, records: &[Record]) -> rusqlite::Result<()> {
    // First of all nobody has a name any more, and then each has its own: two
    // closets can change names in one step.
    let mut clear =
        tx.prepare_cached("UPDATE places_record SET slot = NULL WHERE kind = ?1 AND id = ?2")?;
    for record in records.iter().filter(|record| record.had_slot) {
        clear.execute(params![record.kind, record.id])?;
    }
    let mut delete = tx.prepare_cached("DELETE FROM places_record WHERE kind = ?1 AND id = ?2")?;
    let mut write = tx.prepare_cached(
        "INSERT INTO places_record (kind, id, rev, slot, body) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (kind, id) DO UPDATE SET
             rev = excluded.rev, slot = excluded.slot, body = excluded.body",
    )?;
    for record in records {
        match &record.after {
            Some((slot, body)) => {
                write.execute(params![record.kind, record.id, step, slot, body])?;
            }
            None => {
                delete.execute(params![record.kind, record.id])?;
            }
        }
    }
    Ok(())
}

fn write_ends(tx: &Transaction<'_>, changes: &[Change]) -> rusqlite::Result<()> {
    let is_cable = |change: &&Change| {
        change
            .row()
            .is_some_and(|row| matches!(row.body, Body::Cable(_)))
    };
    let mut take_out = tx.prepare_cached("DELETE FROM places_end WHERE cable = ?1")?;
    for change in changes.iter().filter(is_cable) {
        if change.before.is_some() {
            take_out.execute(params![change.of.as_str()])?;
        }
    }
    let mut plug_in = tx.prepare_cached(
        "INSERT INTO places_end (socket, cable, line, side) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for change in changes {
        let Some(cable) = change.after.as_ref().and_then(|row| row.cable()) else {
            continue;
        };
        for (line, side, end) in cable.ends() {
            if let Some(port) = end.port() {
                plug_in.execute(params![
                    port.as_str(),
                    change.of.as_str(),
                    line,
                    side.to_string()
                ])?;
            }
        }
    }
    Ok(())
}

fn write_given(tx: &Transaction<'_>, given: &[(Entry, Option<Given>)]) -> rusqlite::Result<()> {
    for (entry, given) in given {
        let (table, column, whose) = match entry.register {
            Register::Code => ("places_code", "code", "ref"),
            Register::Number => ("places_number", "number", "cable"),
        };
        match given {
            Some(given) => tx
                .prepare_cached(&format!(
                    "INSERT INTO {table} (side, {column}, {whose}, until) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (side, {column}) DO UPDATE SET
                         {whose} = excluded.{whose}, until = excluded.until"
                ))?
                .execute(params![
                    entry.side,
                    entry.text,
                    given.of.as_str(),
                    given.until
                ])?,
            None => tx
                .prepare_cached(&format!(
                    "DELETE FROM {table} WHERE side = ?1 AND {column} = ?2"
                ))?
                .execute(params![entry.side, entry.text])?,
        };
    }
    Ok(())
}

fn write_step(
    tx: &Transaction<'_>,
    sheet: &Sheet<'_>,
    head: &str,
    packed: &[u8],
) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO places_step
             (id, at, stored_at, by_id, by, title, how, ticket, run, once, ops_hash, undoes,
              head, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            sheet.step,
            sheet.at,
            sheet.stored_at,
            sheet.by.id,
            sheet.by.name,
            sheet.title,
            sheet.how,
            sheet.ticket,
            sheet.run,
            sheet.once,
            sheet.ops_hash,
            sheet.undoes,
            head,
            packed,
        ],
    )?;
    for (step, by) in sheet.undone {
        tx.execute(
            "UPDATE places_step SET undone_by = ?2 WHERE id = ?1",
            params![step, by],
        )?;
    }
    let mut about = tx.prepare_cached(
        "INSERT OR IGNORE INTO places_step_ref (ref, step, inside) VALUES (?1, ?2, ?3)",
    )?;
    for (of, inside) in sheet.about {
        about.execute(params![of.as_str(), sheet.step, inside])?;
    }
    Ok(())
}
