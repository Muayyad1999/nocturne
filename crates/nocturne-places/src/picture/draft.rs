//! The next picture, while a list is being worked through.
//!
//! A copy of the records in which every operation has already happened, so the
//! second one sees what the first one did, and what is shown is what is
//! written. It is thrown away, or it becomes the picture.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use nocturne_cabling::ident::Ref;
use nocturne_cabling::model::{Body, Row};

use super::Picture;
use super::readings::Readings;
use super::records::{Entry, Given, Records};
use super::view::{Patience, View};

pub struct Draft {
    records: Records,
    readings: Arc<Readings>,
    patience: Patience,
    /// Every row that was touched as it was before the list, in the order they
    /// were touched first.
    before: HashMap<Ref, Option<Arc<Row>>>,
    touched: Vec<Ref>,
    given_before: HashMap<Entry, Option<Given>>,
    /// What to put back, the last first, when an operation is stopped.
    log: Vec<Undo>,
}

enum Undo {
    Row(Ref, Option<Arc<Row>>),
    Given(Entry, Option<Given>),
}

/// A point to go back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark(usize);

/// One row that is different after a list.
#[derive(Clone, Debug)]
pub struct Change {
    pub of: Ref,
    pub before: Option<Arc<Row>>,
    pub after: Option<Arc<Row>>,
}

impl Change {
    /// Whichever is there, the later first.
    pub fn row(&self) -> Option<&Arc<Row>> {
        self.after.as_ref().or(self.before.as_ref())
    }
}

impl Draft {
    pub fn of(picture: &Picture) -> Draft {
        Draft {
            records: Records::clone(&picture.records),
            readings: picture.readings.clone(),
            patience: Patience::default(),
            before: HashMap::new(),
            touched: Vec::new(),
            given_before: HashMap::new(),
            log: Vec::new(),
        }
    }

    pub fn view(&self) -> View<'_> {
        View {
            records: &self.records,
            readings: &self.readings,
            patience: &self.patience,
        }
    }

    pub fn records(&self) -> &Records {
        &self.records
    }

    /// Write what a record says from now on. Its `rev` stays that of the step
    /// that wrote it, until this one is written.
    pub fn write(&mut self, of: &Ref, body: Body) {
        let rev = self.records.row(of).map_or(0, |row| row.rev);
        let row = Row {
            of: of.clone(),
            rev,
            body,
        };
        self.put(of, Some(Arc::new(row)));
    }

    pub fn remove(&mut self, of: &Ref) {
        if self.records.row(of).is_some() {
            self.put(of, None);
        }
    }

    /// A row as it is, or as it was once: Undo puts the old one back.
    pub fn put(&mut self, of: &Ref, row: Option<Arc<Row>>) {
        let old = self.records.put(of, row);
        if !self.before.contains_key(of) {
            self.before.insert(of.clone(), old.clone());
            self.touched.push(of.clone());
        }
        self.log.push(Undo::Row(of.clone(), old));
    }

    /// Give a code or a number, retire it, or take back that it was given.
    pub fn give(&mut self, entry: Entry, given: Option<Given>) {
        let old = self.records.give(entry.clone(), given);
        self.given_before
            .entry(entry.clone())
            .or_insert_with(|| old.clone());
        self.log.push(Undo::Given(entry, old));
    }

    pub fn mark(&self) -> Mark {
        Mark(self.log.len())
    }

    /// The rows that were put since then, the first one first, each once.
    pub fn since(&self, mark: Mark) -> Vec<Ref> {
        let mut seen = HashSet::new();
        let mut since: Vec<Ref> = Vec::new();
        for undo in &self.log[mark.0..] {
            if let Undo::Row(of, _) = undo
                && seen.insert(of)
            {
                since.push(of.clone());
            }
        }
        since
    }

    /// The rows that say something else than they did then, and whether each was
    /// there.
    pub fn differs_since(&self, mark: Mark) -> Vec<(Ref, bool)> {
        let mut seen = HashSet::new();
        let mut differ = Vec::new();
        for undo in &self.log[mark.0..] {
            let Undo::Row(of, was) = undo else { continue };
            if !seen.insert(of) {
                continue;
            }
            let same = match (was, self.records.row(of)) {
                (Some(was), Some(now)) => was.body.says_the_same(&now.body),
                (None, None) => true,
                _ => false,
            };
            if !same {
                differ.push((of.clone(), was.is_some()));
            }
        }
        differ
    }

    /// As if nothing had been done since then.
    pub fn back_to(&mut self, mark: Mark) {
        while self.log.len() > mark.0 {
            match self.log.pop() {
                Some(Undo::Row(of, row)) => {
                    self.records.put(&of, row);
                }
                Some(Undo::Given(entry, given)) => {
                    self.records.give(entry, given);
                }
                None => break,
            }
        }
    }

    /// What a row was before the list, where it was touched.
    pub fn was(&self, of: &Ref) -> Option<&Arc<Row>> {
        match self.before.get(of) {
            Some(before) => before.as_ref(),
            None => self.records.row(of),
        }
    }

    /// Every row that says something else than before, in the order in which
    /// they were touched.
    pub fn changes(&self) -> Vec<Change> {
        self.touched
            .iter()
            .filter_map(|of| {
                let before = self.before.get(of)?.clone();
                let after = self.records.row(of).cloned();
                let same = match (&before, &after) {
                    (Some(before), Some(after)) => {
                        Arc::ptr_eq(before, after) || before.body.says_the_same(&after.body)
                    }
                    (None, None) => true,
                    _ => false,
                };
                (!same).then(|| Change {
                    of: of.clone(),
                    before,
                    after,
                })
            })
            .collect()
    }

    /// Every code and number that is given differently than before.
    pub fn changes_given(&self) -> Vec<(Entry, Option<Given>)> {
        self.given_before
            .iter()
            .filter_map(|(entry, before)| {
                let after = self.records.given(entry).cloned();
                (after != *before).then(|| (entry.clone(), after))
            })
            .collect()
    }

    /// Everything a list has done, as the next picture: the rows as they were
    /// written, and those that say what they said before as they were.
    pub fn finished(&self, step: i64, written: &[Change]) -> Records {
        let mut records = self.records.clone();
        for change in written {
            records.put(&change.of, change.after.clone());
        }
        for of in &self.touched {
            let differs = match (self.before.get(of), self.records.row(of)) {
                (Some(Some(before)), Some(now)) => !before.body.says_the_same(&now.body),
                (Some(None), None) => false,
                _ => true,
            };
            if !differs && let Some(before) = self.before.get(of) {
                records.put(of, before.clone());
            }
        }
        records.step = step;
        records
    }
}
