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
/// How many lists of one person wait at once. The oldest of their own goes
/// first: nobody can push out what somebody else has not finished.
const OF_ONE: usize = 10;
/// What all lists together may take, in bytes: 256 MB. Ten thousand rows come
/// to less than twenty. Beyond it the person whose lists take the most gives
/// up their oldest.
const TOGETHER: usize = 256 * 1024 * 1024;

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
    /// What the inventory said then ([`crate::read::does_the_same`]).
    pub inventory: u64,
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
    /// What it takes in memory, near enough to be counted.
    fn weight(&self) -> usize {
        let ops = |ops: &[Op]| std::mem::size_of_val(ops);
        let rows: usize = self
            .rows
            .values()
            .map(|row| {
                size_of::<SheetRow>()
                    + ops(&row.ops)
                    + ops(&row.after)
                    + row.quote.as_ref().map_or(0, String::len)
            })
            .sum();
        // The words stand in the text, and once more in what is made of it.
        let words = self.paper.as_ref().map_or(0, |paper| paper.bytes()) * 2;
        rows + self.shared.len() * size_of::<Shared>() + words
    }

    /// Whether a text is somewhere in it: in the list as it was pasted, in
    /// what a person corrected, or in what was made of it.
    fn has(&self, has_it: impl Fn(&str) -> bool) -> bool {
        let in_the_paper = self.paper.as_deref().is_some_and(|paper| {
            let said = &paper.choices;
            has_it(&paper.text)
                || paper.name.as_deref().is_some_and(&has_it)
                || said.cells.iter().any(|cell| has_it(&cell.text))
                || said.answers.values().any(|answer| has_it(answer))
        });
        in_the_paper
            || self
                .rows
                .values()
                .any(|row| row.quote.as_deref().is_some_and(&has_it))
    }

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
    weight: usize,
    sheet: Arc<Sheet>,
}

#[derive(Default)]
pub struct Shelf {
    lists: Mutex<HashMap<String, Kept>>,
    /// Lists that went because a text in them was forgotten, whose they were
    /// and until when that is said.
    forgotten: Mutex<HashMap<String, (String, i64)>>,
}

/// Let lists go until the rest may stay. Never `new`, which is being looked
/// at: a list that somebody has just pasted is not gone at once.
fn make_room(shelf: &mut HashMap<String, Kept>, new: &str, together: usize) {
    let oldest_of = |shelf: &HashMap<String, Kept>, who: &str| {
        shelf
            .iter()
            .filter(|(id, kept)| kept.of == who && *id != new)
            .min_by_key(|(id, kept)| (kept.until, (*id).clone()))
            .map(|(id, _)| id.clone())
    };
    let Some(who) = shelf.get(new).map(|kept| kept.of.clone()) else {
        return;
    };
    while shelf.values().filter(|kept| kept.of == who).count() > OF_ONE {
        let Some(oldest) = oldest_of(shelf, &who) else {
            break;
        };
        shelf.remove(&oldest);
    }
    while shelf.values().map(|kept| kept.weight).sum::<usize>() > together {
        let mut of_each: BTreeMap<&str, usize> = BTreeMap::new();
        for (id, kept) in &*shelf {
            // Whoever has nothing but the new one has nothing to give.
            if id != new {
                *of_each.entry(&kept.of).or_insert(0) += kept.weight;
            }
        }
        if let Some(own) = of_each.get_mut(who.as_str()) {
            *own += shelf.get(new).map_or(0, |kept| kept.weight);
        }
        let most = of_each.into_iter().max_by_key(|(_, weight)| *weight);
        let Some(oldest) = most.and_then(|(who, _)| oldest_of(shelf, who)) else {
            break;
        };
        shelf.remove(&oldest);
    }
}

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
        let mut shelf = self.lists.lock();
        shelf.retain(|_, kept| kept.until > now);
        let until = now + KEPT_MS;
        let kept = Kept {
            of: who.id.clone(),
            at: now,
            until,
            step: None,
            weight: sheet.weight(),
            sheet: Arc::new(sheet),
        };
        shelf.insert(id.clone(), kept);
        make_room(&mut shelf, &id, TOGETHER);
        (id, until)
    }

    /// The same sheet with other rows in it: a column was read as something
    /// else. Its hour begins again.
    pub fn replace(&self, who: &Who, id: &str, sheet: Sheet) -> AppResult<i64> {
        let mut shelf = self.lists.lock();
        let kept = shelf
            .get_mut(id)
            .filter(|kept| kept.of == who.id)
            .ok_or_else(|| self.why_gone(who, id))?;
        kept.weight = sheet.weight();
        kept.sheet = Arc::new(sheet);
        kept.until = now_ms() + KEPT_MS;
        let until = kept.until;
        make_room(&mut shelf, id, TOGETHER);
        Ok(until)
    }

    pub fn get(&self, who: &Who, id: &str) -> AppResult<Waiting> {
        let now = now_ms();
        let mut shelf = self.lists.lock();
        shelf.retain(|_, kept| kept.until > now);
        shelf
            .get(id)
            .filter(|kept| kept.of == who.id)
            .map(|kept| kept.waiting(id))
            .ok_or_else(|| self.why_gone(who, id))
    }

    /// Let every list go in which a text is that is to be gone from
    /// everywhere, whoever pasted it. Answers with how many those were.
    pub(crate) fn forget(&self, has_it: impl Fn(&str) -> bool) -> usize {
        // Looking through eight megabytes keeps nobody else from their list.
        let all: Vec<(String, Arc<Sheet>)> = self
            .lists
            .lock()
            .iter()
            .map(|(id, kept)| (id.clone(), kept.sheet.clone()))
            .collect();
        let with: Vec<String> = all
            .into_iter()
            .filter(|(_, sheet)| sheet.has(&has_it))
            .map(|(id, _)| id)
            .collect();
        // Never both locks here: whoever asks for a list has the first one
        // when they ask for the second.
        let gone: Vec<(String, Kept)> = {
            let mut lists = self.lists.lock();
            with.into_iter()
                .filter_map(|id| lists.remove_entry(&id))
                .collect()
        };
        let now = now_ms();
        let count = gone.len();
        let mut forgotten = self.forgotten.lock();
        forgotten.retain(|_, (_, until)| *until > now);
        forgotten.extend(
            gone.into_iter()
                .map(|(id, kept)| (id, (kept.of, now + KEPT_MS))),
        );
        count
    }

    /// Why there is no such list, for the person who pasted it.
    fn why_gone(&self, who: &Who, id: &str) -> AppError {
        match self.forgotten.lock().get(id) {
            Some((of, _)) if *of == who.id => AppError::conflict(
                "This list had a text in it that has been forgotten since, so the list was let \
                 go. Paste it again without that text.",
            ),
            _ => gone(),
        }
    }

    /// Those of one person, the latest first.
    pub fn waiting(&self, who: &Who) -> Vec<Waiting> {
        let now = now_ms();
        let mut shelf = self.lists.lock();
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
        if let Some(kept) = self
            .lists
            .lock()
            .get_mut(id)
            .filter(|kept| kept.of == who.id)
        {
            kept.step = Some(step);
        }
    }

    pub fn drop(&self, who: &Who, id: &str) -> AppResult<()> {
        let mut shelf = self.lists.lock();
        if shelf.get(id).is_none_or(|kept| kept.of != who.id) {
            return Err(self.why_gone(who, id));
        }
        shelf.remove(id);
        Ok(())
    }

    /// As if so much time had gone by.
    #[doc(hidden)]
    pub fn age(&self, ms: i64) {
        for kept in self.lists.lock().values_mut() {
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
    fn a_list_with_a_forgotten_text_is_gone_and_only_its_owner_hears_why() {
        let shelf = Shelf::default();
        let (ana, ben) = (who("ana"), who("ben"));
        let with = |quote: &str| Sheet {
            rows: BTreeMap::from([(
                1,
                SheetRow {
                    quote: Some(quote.into()),
                    ..SheetRow::default()
                },
            )]),
            ..Sheet::default()
        };
        let (gone_one, _) = shelf.keep(&ana, with("PC of Eve;Building B"));
        let (stays, _) = shelf.keep(&ben, with("SW-1;Building B"));
        assert_eq!(shelf.forget(|text| text.contains("Eve")), 1);
        assert_eq!(shelf.forget(|text| text.contains("Eve")), 0);
        let why = |of: &Who| shelf.get(of, &gone_one).unwrap_err().message;
        assert!(why(&ana).contains("Paste it again"), "{}", why(&ana));
        assert_eq!(why(&ben), gone().message);
        assert!(shelf.get(&ben, &stays).is_ok());
        assert!(shelf.replace(&ana, &gone_one, with("SW-2")).is_err());
    }

    #[test]
    fn a_list_somebody_is_working_on_has_its_hour_before_it_again() {
        let shelf = Shelf::default();
        let ana = who("ana");
        let (id, _) = shelf.keep(&ana, Sheet::default());
        shelf.age(KEPT_MS * 3 / 4);
        shelf.replace(&ana, &id, Sheet::default()).unwrap();
        shelf.age(KEPT_MS * 3 / 4);
        assert!(shelf.get(&ana, &id).is_ok(), "the answer began it anew");
        shelf.age(KEPT_MS / 2);
        assert!(shelf.get(&ana, &id).is_err());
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

    /// An hour later the network may be another one, and the page says so.
    #[test]
    fn what_was_read_is_gone_after_its_hour() {
        let shelf = Shelf::default();
        let ana = who("ana");
        let (id, until) = shelf.keep(&ana, Sheet::default());
        assert!((now_ms()..=now_ms() + KEPT_MS).contains(&until));
        assert!(shelf.get(&ana, &id).is_ok());
        shelf.age(KEPT_MS + 1);
        for err in [
            shelf.get(&ana, &id).map(|_| ()),
            shelf.replace(&ana, &id, Sheet::default()).map(|_| ()),
        ] {
            assert_eq!(err.expect_err("its hour is over").code, "not_found");
        }
        assert!(shelf.waiting(&ana).is_empty());
    }

    #[test]
    fn a_shelf_that_is_full_lets_the_oldest_of_the_same_person_go() {
        let shelf = Shelf::default();
        let (ana, ben) = (who("ana"), who("ben"));
        let (of_ben, _) = shelf.keep(&ben, Sheet::default());
        shelf.age(1_000);
        let (first, _) = shelf.keep(&ana, Sheet::default());
        shelf.age(1_000);
        for _ in 0..OF_ONE {
            shelf.keep(&ana, Sheet::default());
        }
        assert!(shelf.get(&ana, &first).is_err());
        assert_eq!(shelf.waiting(&ana).len(), OF_ONE);
        assert!(shelf.get(&ben, &of_ben).is_ok(), "older, and not hers");
    }

    #[test]
    fn whoever_takes_the_most_room_gives_up_their_oldest() {
        let kept = |of: &str, until: i64, weight: usize| Kept {
            of: of.into(),
            at: 0,
            until,
            step: None,
            weight,
            sheet: Arc::default(),
        };
        let names = |shelf: &HashMap<String, Kept>| {
            let mut all: Vec<String> = shelf.keys().cloned().collect();
            all.sort();
            all.join(" ")
        };
        let mut shelf = HashMap::from([
            ("a1".to_owned(), kept("ana", 3, 30)),
            ("a2".to_owned(), kept("ana", 4, 30)),
            ("b1".to_owned(), kept("ben", 1, 20)),
            ("b2".to_owned(), kept("ben", 5, 20)),
        ]);
        make_room(&mut shelf, "b2", 100);
        assert_eq!(names(&shelf), "a1 a2 b1 b2", "there is room");
        make_room(&mut shelf, "b2", 75);
        assert_eq!(names(&shelf), "a2 b1 b2");
        make_room(&mut shelf, "b2", 35);
        assert_eq!(names(&shelf), "b2", "what was just pasted stays");
        make_room(&mut shelf, "b2", 5);
        assert_eq!(names(&shelf), "b2");
    }

    #[test]
    fn a_list_weighs_more_with_every_row() {
        let mut sheet = Sheet::default();
        let empty = sheet.weight();
        sheet.rows.insert(1, SheetRow::default());
        assert!(sheet.weight() > empty);
    }
}
