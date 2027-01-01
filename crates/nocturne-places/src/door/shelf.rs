//! What was read from a text, kept for an hour.
//!
//! `places.read` makes rows out of a pasted list and puts them here
//! ([`Shelf::keep`]); `places.apply {reading}` takes them down again, so the
//! page sends back only what a person changed and never the whole list.
//!
//! In memory and nowhere else: a pasted list may have passwords in it, and
//! what was not written yet is nobody's record.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{AppError, AppResult};
use nocturne_cabling::model::Who;
use nocturne_cabling::op::{MAX_OPS, Op};
use nocturne_cabling::read::{Held, Reading, RowStatus, Shared, needed};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::Value;

use super::Item;
use crate::read::{Line, Paper};

/// How long a text that was read waits to be written.
pub const KEPT_MS: i64 = 3_600_000;
/// How many wait at once. The oldest goes first.
const AT_MOST: usize = 50;

/// One row of a text, and what it would do.
#[derive(Clone, Debug, Default)]
pub struct SheetRow {
    /// In the order they are to be done. One row may make several things.
    pub ops: Vec<Op>,
    /// What can only be done when the things of every row are there: a camera
    /// that hangs on a switch further down.
    pub after: Vec<Op>,
    /// What it needs of [`Sheet::shared`].
    pub needs: Vec<String>,
    /// The rows that make what this one names.
    pub rows: Vec<u32>,
    /// The words as they came in, kept beside what was made of them.
    pub quote: Option<String>,
    /// Texts that go to the vault and into no record.
    pub held: Vec<Held>,
}

/// The rows of a text by their number, those that are to be written.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub rows: BTreeMap<u32, SheetRow>,
    /// What several rows need, and the first of them that is written makes.
    pub shared: BTreeMap<String, Shared>,
    /// What it was read from, to read it again.
    pub paper: Option<Arc<Paper>>,
    /// The last step there was when it was read.
    pub step: i64,
    /// Rows the door stopped.
    pub without: HashSet<u32>,
    /// What the list of those that wait says of it.
    pub line: Option<Line>,
}

/// Everything a list would do, in the order it has to be done.
#[derive(Debug, Default)]
pub(crate) struct Items {
    pub items: Vec<Item>,
    pub held: Vec<(u32, Held)>,
}

impl Sheet {
    /// The rows of a reading that write something, but for those in `without`.
    pub fn of(reading: &Reading, without: &HashSet<u32>) -> Sheet {
        let rows = reading
            .rows
            .iter()
            .filter(|row| {
                matches!(row.status, RowStatus::New | RowStatus::Changed)
                    && !without.contains(&row.n)
            })
            .map(|row| {
                let row_of = SheetRow {
                    ops: row.ops.clone(),
                    after: row.after.clone(),
                    needs: row.needs.clone(),
                    rows: row.rows.clone(),
                    quote: row.quote.clone(),
                    held: row.held.clone(),
                };
                (row.n, row_of)
            })
            .collect();
        Sheet {
            rows,
            shared: reading.shared.clone(),
            ..Sheet::default()
        }
    }

    /// What it would do, with what the person changed and without what they
    /// left, each with the number and the words of its row.
    pub(crate) fn items(&self, wanted: &FromReading) -> AppResult<Items> {
        let mut rows: BTreeMap<u32, SheetRow> = self.rows.clone();
        for changed in &wanted.change {
            let row = rows.get_mut(&changed.n).ok_or_else(|| no_row(changed.n))?;
            row.ops = changed
                .ops
                .iter()
                .map(|op| Op::read(op.clone()))
                .collect::<Result<_, _>>()
                .map_err(|why| AppError::invalid(format!("Row {}: {why}", changed.n)))?;
            row.after.clear();
        }
        let leave: BTreeSet<u32> = wanted.leave.iter().copied().collect();
        for n in &leave {
            rows.remove(n).ok_or_else(|| no_row(*n))?;
        }
        for (n, row) in &rows {
            if let Some(gone) = row.rows.iter().find(|needed| leave.contains(needed)) {
                return Err(AppError::invalid(format!(
                    "Row {n} hangs on what row {gone} makes, and that one is left out. Leave \
                     both, or read the list again without row {gone}."
                )));
            }
        }
        let item = |n: u32, op: &Op, quote: &Option<String>| Item {
            op: op.clone(),
            row: Some(n),
            quote: quote.clone(),
        };
        let mut all = Items::default();
        let mut made: HashSet<&str> = HashSet::new();
        for (n, row) in &rows {
            for tmp in needed(&self.shared, &row.needs) {
                let Some((tmp, shared)) = self.shared.get_key_value(&tmp) else {
                    continue;
                };
                if made.insert(tmp) {
                    all.items.push(item(*n, &shared.op, &shared.quote));
                }
            }
            all.items
                .extend(row.ops.iter().map(|op| item(*n, op, &row.quote)));
        }
        for (n, row) in &rows {
            all.items
                .extend(row.after.iter().map(|op| item(*n, op, &row.quote)));
            all.held
                .extend(row.held.iter().map(|held| (*n, held.clone())));
        }
        if all.items.len() > MAX_OPS {
            return Err(AppError::invalid(format!(
                "This list does {} things at once, and {MAX_OPS} is the most for one step. Cut \
                 it in two.",
                all.items.len()
            )));
        }
        Ok(all)
    }
}

/// One that waits, for the list of them.
#[derive(Clone, Debug)]
pub struct Waiting {
    pub id: String,
    pub at: i64,
    pub until: i64,
    /// The step it was written with.
    pub step: Option<i64>,
    pub sheet: Arc<Sheet>,
}

struct Kept {
    /// A list is its own person's: it may have in it what nobody else is to
    /// see, and two people with two lists do not get in each other's way.
    of: String,
    at: i64,
    until: i64,
    step: Option<i64>,
    sheet: Arc<Sheet>,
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
    pub fn keep(&self, who: &Who, sheet: Sheet) -> (String, i64) {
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
        let kept = Kept {
            of: who.id.clone(),
            at: now,
            until,
            step: None,
            sheet: Arc::new(sheet),
        };
        shelf.insert(id.clone(), kept);
        (id, until)
    }

    /// The same sheet with other rows in it: a column was read as something
    /// else. Its hour begins again.
    pub fn replace(&self, who: &Who, id: &str, sheet: Sheet) -> AppResult<i64> {
        let mut shelf = self.0.lock();
        let kept = shelf
            .get_mut(id)
            .filter(|kept| kept.of == who.id)
            .ok_or_else(gone)?;
        kept.sheet = Arc::new(sheet);
        kept.until = now_ms() + KEPT_MS;
        Ok(kept.until)
    }

    pub fn get(&self, who: &Who, id: &str) -> AppResult<Waiting> {
        let now = now_ms();
        let mut shelf = self.0.lock();
        shelf.retain(|_, kept| kept.until > now);
        shelf
            .get(id)
            .filter(|kept| kept.of == who.id)
            .map(|kept| kept.waiting(id))
            .ok_or_else(gone)
    }

    /// Those of one person, the latest first.
    pub fn waiting(&self, who: &Who) -> Vec<Waiting> {
        let now = now_ms();
        let mut shelf = self.0.lock();
        shelf.retain(|_, kept| kept.until > now);
        let mut all: Vec<Waiting> = shelf
            .iter()
            .filter(|(_, kept)| kept.of == who.id)
            .map(|(id, kept)| kept.waiting(id))
            .collect();
        all.sort_by(|one, other| (other.at, &other.id).cmp(&(one.at, &one.id)));
        all
    }

    /// It is written. It stays for its hour: what was left of it can still be
    /// taken along, or answered.
    pub(crate) fn written(&self, who: &Who, id: &str, step: i64) {
        if let Some(kept) = self.0.lock().get_mut(id).filter(|kept| kept.of == who.id) {
            kept.step = Some(step);
        }
    }

    pub fn drop(&self, who: &Who, id: &str) -> AppResult<()> {
        let mut shelf = self.0.lock();
        if shelf.get(id).is_none_or(|kept| kept.of != who.id) {
            return Err(gone());
        }
        shelf.remove(id);
        Ok(())
    }

    /// As if so much time had gone by.
    #[doc(hidden)]
    pub fn age(&self, ms: i64) {
        for kept in self.0.lock().values_mut() {
            kept.until -= ms;
        }
    }
}

impl Kept {
    fn waiting(&self, id: &str) -> Waiting {
        Waiting {
            id: id.to_owned(),
            at: self.at,
            until: self.until,
            step: self.step,
            sheet: self.sheet.clone(),
        }
    }
}

fn gone() -> AppError {
    AppError::not_found("What was read, which is kept for an hour,")
}

fn no_row(n: u32) -> AppError {
    AppError::invalid(format!(
        "there is no row {n} that would be written in what was read"
    ))
}

#[cfg(test)]
mod tests {
    use nocturne_cabling::model::WhoKind;

    use super::*;

    fn who(id: &str) -> Who {
        Who {
            kind: WhoKind::Person,
            id: id.into(),
            name: id.to_uppercase(),
        }
    }

    #[test]
    fn nobody_reaches_the_list_of_somebody_else() {
        let shelf = Shelf::default();
        let (ana, ben) = (who("ana"), who("ben"));
        let (id, _) = shelf.keep(&ana, Sheet::default());
        for refused in [
            shelf.get(&ben, &id).map(|_| ()),
            shelf.replace(&ben, &id, Sheet::default()).map(|_| ()),
            shelf.drop(&ben, &id),
        ] {
            // In the words of one that is not there: that it is says too much.
            assert_eq!(refused.unwrap_err().message, gone().message);
        }
        shelf.written(&ben, &id, 7);
        assert!(shelf.waiting(&ben).is_empty());
        assert_eq!(shelf.get(&ana, &id).unwrap().step, None);
        assert_eq!(shelf.waiting(&ana).len(), 1);
    }

    #[test]
    fn a_shelf_that_is_full_lets_the_oldest_go() {
        let shelf = Shelf::default();
        let ana = who("ana");
        let (first, _) = shelf.keep(&ana, Sheet::default());
        shelf.age(1_000);
        for _ in 0..AT_MOST {
            shelf.keep(&ana, Sheet::default());
        }
        assert!(shelf.get(&ana, &first).is_err());
        assert_eq!(shelf.waiting(&ana).len(), AT_MOST);
    }
}
