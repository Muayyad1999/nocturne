//! What was read from a text, kept for an hour.
//!
//! `places.read` makes rows out of a pasted list and puts them here
//! ([`Shelf::keep`]); `places.apply {reading}` takes them down again, so the
//! page sends back only what a person changed and never the whole list.

use std::collections::{BTreeMap, HashMap};

use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{AppError, AppResult};
use nocturne_cabling::op::{MAX_OPS, Op};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::Value;

use super::Item;

/// How long a text that was read waits to be written.
pub const KEPT_MS: i64 = 3_600_000;
/// How many wait at once. The oldest goes first.
const AT_MOST: usize = 50;

/// One row of a text, and what it would do.
#[derive(Clone, Debug, Default)]
pub struct SheetRow {
    /// In the order they are to be done. One row may make several things.
    pub ops: Vec<Op>,
    /// The words as they came in, kept beside what was made of them.
    pub quote: Option<String>,
}

/// The rows of a text by their number.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub rows: BTreeMap<u32, SheetRow>,
}

struct Kept {
    sheet: Sheet,
    until: i64,
}

#[derive(Default)]
pub struct Shelf(Mutex<HashMap<String, Kept>>);

/// The rows of a reading that a person changed or left out.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FromReading {
    pub id: String,
    #[serde(default)]
    pub change: Vec<ChangedRow>,
    #[serde(default)]
    pub leave: Vec<u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangedRow {
    pub n: u32,
    pub ops: Vec<Value>,
}

impl Shelf {
    /// Keep what was read, and until when. The id is what the page sends back.
    pub fn keep(&self, sheet: Sheet) -> (String, i64) {
        let id = new_id();
        let now = now_ms();
        let mut shelf = self.0.lock();
        shelf.retain(|_, kept| kept.until > now);
        while shelf.len() >= AT_MOST {
            let Some(oldest) = shelf
                .iter()
                .min_by_key(|(_, kept)| kept.until)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            shelf.remove(&oldest);
        }
        let until = now + KEPT_MS;
        shelf.insert(id.clone(), Kept { sheet, until });
        (id, until)
    }

    /// The same sheet with other rows in it: a column was read as something
    /// else. Its hour begins again.
    pub fn replace(&self, id: &str, sheet: Sheet) -> AppResult<i64> {
        let mut shelf = self.0.lock();
        let kept = shelf.get_mut(id).ok_or_else(gone)?;
        kept.sheet = sheet;
        kept.until = now_ms() + KEPT_MS;
        Ok(kept.until)
    }

    pub fn get(&self, id: &str) -> AppResult<Sheet> {
        let shelf = self.0.lock();
        match shelf.get(id) {
            Some(kept) if kept.until > now_ms() => Ok(kept.sheet.clone()),
            _ => Err(gone()),
        }
    }

    /// Its operations, with what the person changed and without what they
    /// left, each with the number and the words of its row.
    pub(super) fn items(&self, wanted: &FromReading) -> AppResult<Vec<Item>> {
        let mut sheet = self.get(&wanted.id)?;
        for changed in &wanted.change {
            let row = sheet
                .rows
                .get_mut(&changed.n)
                .ok_or_else(|| no_row(changed.n))?;
            row.ops = changed
                .ops
                .iter()
                .map(|op| Op::read(op.clone()))
                .collect::<Result<_, _>>()
                .map_err(|why| AppError::invalid(format!("Row {}: {why}", changed.n)))?;
        }
        for n in &wanted.leave {
            sheet.rows.remove(n).ok_or_else(|| no_row(*n))?;
        }
        let items: Vec<Item> = sheet
            .rows
            .into_iter()
            .flat_map(|(n, row)| {
                let quote = row.quote;
                row.ops.into_iter().map(move |op| Item {
                    op,
                    row: Some(n),
                    quote: quote.clone(),
                })
            })
            .collect();
        if items.len() > MAX_OPS {
            return Err(super::too_many(items.len()));
        }
        Ok(items)
    }
}

fn gone() -> AppError {
    AppError::not_found("What was read, which is kept for an hour,")
}

fn no_row(n: u32) -> AppError {
    AppError::invalid(format!("there is no row {n} in what was read"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// An hour later the network may be another one, and the page says so.
    #[test]
    fn what_was_read_is_gone_after_its_hour() {
        let shelf = Shelf::default();
        let (id, until) = shelf.keep(Sheet::default());
        assert!((now_ms()..=now_ms() + KEPT_MS).contains(&until));
        assert!(shelf.get(&id).is_ok());
        let wanted = FromReading {
            id: id.clone(),
            ..FromReading::default()
        };
        shelf.0.lock().get_mut(&id).expect("it is there").until = now_ms() - 1;
        for err in [
            shelf.get(&id).expect_err("its hour is over"),
            shelf.items(&wanted).expect_err("and nothing is written"),
        ] {
            assert_eq!(err.code, "not_found", "{err}");
        }
    }
}
