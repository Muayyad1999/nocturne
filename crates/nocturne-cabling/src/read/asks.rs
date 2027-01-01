//! One question for all rows alike.
//!
//! A list is read from the beginning every time, with the answers that are
//! known by then. So a question is asked where its answer is needed, and what
//! was answered is simply found: nothing has to be taken back and put right.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ident::{Names, Ref, RefKind};

use super::types::{Answer, Free, Question};

/// So many rows a question names.
const ROWS: usize = 20;

pub(super) struct Asks<'a> {
    answers: &'a BTreeMap<String, String>,
    all: Vec<Question>,
    /// Every row that asks it, of which a question names only the first.
    rows: Vec<HashSet<u32>>,
    at: HashMap<String, usize>,
}

/// Words that an answer can be, everywhere the same.
pub(super) const NEW: &str = "new";
pub(super) const NONE: &str = "none";
pub(super) const ABOVE: &str = "above";
pub(super) const YES: &str = "yes";

impl Question {
    pub(super) fn new(text: impl Into<String>) -> Question {
        Question {
            ask: String::new(),
            text: text.into(),
            said: None,
            column: None,
            answers: Vec::new(),
            free: None,
            answer: None,
            taken: None,
            count: 0,
            rows: Vec::new(),
        }
    }

    #[must_use]
    pub(super) fn about(mut self, said: &str, column: Option<u32>) -> Question {
        self.said = Some(said.to_owned());
        self.column = column;
        self
    }

    #[must_use]
    pub(super) fn at(mut self, column: Option<u32>) -> Question {
        self.column = column;
        self
    }

    #[must_use]
    pub(super) fn or(self, answer: impl Into<String>, label: impl Into<String>) -> Question {
        self.or_in(answer, label, None)
    }

    #[must_use]
    pub(super) fn or_in(
        mut self,
        answer: impl Into<String>,
        label: impl Into<String>,
        line: Option<String>,
    ) -> Question {
        let answer = answer.into();
        if !self.answers.iter().any(|other| other.answer == answer) {
            self.answers.push(Answer {
                answer,
                label: label.into(),
                line,
            });
        }
        self
    }

    #[must_use]
    pub(super) fn free(mut self, free: Free) -> Question {
        self.free = Some(free);
        self
    }

    /// Taken until somebody says otherwise.
    #[must_use]
    pub(super) fn taken(mut self, answer: impl Into<String>) -> Question {
        self.taken = Some(answer.into());
        self
    }

    fn allows(&self, names: &dyn Names, answer: &str) -> bool {
        if self.answers.iter().any(|own| own.answer == answer) {
            return true;
        }
        let is_a = |kind| {
            Ref::parse(answer)
                .filter(|of| of.is(kind))
                .is_some_and(|of| names.canonical(&of).is_some())
        };
        match self.free {
            Some(Free::Text) => answer
                .strip_prefix('=')
                .is_some_and(|text| !text.is_empty()),
            Some(Free::Place) => {
                is_a(RefKind::Place)
                    || answer
                        .strip_prefix('=')
                        .is_some_and(|text| !text.trim().is_empty())
            }
            Some(Free::Thing) => {
                is_a(RefKind::Gear)
                    || answer
                        .strip_prefix('=')
                        .is_some_and(|text| !text.trim().is_empty())
            }
            Some(Free::Kind) => answer
                .strip_prefix("kind:")
                .is_some_and(|word| crate::model::GearKind::from_word(word).is_some()),
            None => false,
        }
    }
}

impl<'a> Asks<'a> {
    pub fn with(answers: &'a BTreeMap<String, String>) -> Asks<'a> {
        Asks {
            answers,
            all: Vec::new(),
            rows: Vec::new(),
            at: HashMap::new(),
        }
    }

    /// Ask for a row, and find what was answered or is taken. `None`: nobody
    /// has said, and the row waits.
    pub fn ask(
        &mut self,
        names: &dyn Names,
        key: &str,
        n: u32,
        make: impl FnOnce() -> Question,
    ) -> Option<String> {
        let at = match self.at.get(key) {
            Some(at) => *at,
            None => {
                let mut question = make();
                key.clone_into(&mut question.ask);
                // An answer from before that fits no longer is no answer: the
                // place it named is gone.
                question.answer = self
                    .answers
                    .get(key)
                    .filter(|answer| question.allows(names, answer))
                    .cloned();
                self.all.push(question);
                self.rows.push(HashSet::new());
                self.at.insert(key.to_owned(), self.all.len() - 1);
                self.all.len() - 1
            }
        };
        self.counts(at, n);
        let question = &self.all[at];
        question.answer.clone().or_else(|| question.taken.clone())
    }

    /// A question that was asked for another row is this row's too. Whether
    /// there is one.
    pub fn also(&mut self, key: &str, n: u32) -> bool {
        let at = self.at.get(key).copied();
        if let Some(at) = at {
            self.counts(at, n);
        }
        at.is_some()
    }

    fn counts(&mut self, at: usize, n: u32) {
        // Row 0 is no row: what was looked at ahead of all of them.
        if n == 0 || !self.rows[at].insert(n) {
            return;
        }
        let question = &mut self.all[at];
        question.count += 1;
        if question.rows.len() < ROWS {
            question.rows.push(n);
        }
    }

    /// Those that wait first, and of these the one with the most rows.
    pub fn done(self) -> Vec<Question> {
        let mut all = self.all;
        all.retain(|question| question.count > 0);
        all.sort_by_key(|question| {
            (
                !question.is_open(),
                question.answer.is_some(),
                std::cmp::Reverse(question.count),
            )
        });
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Handful;

    fn which() -> Question {
        Question::new("Which?")
            .or("a", "A")
            .or("b", "B")
            .free(Free::Place)
    }

    #[test]
    fn one_answer_serves_all_rows_alike() {
        let mut few = Handful::new();
        few.place("hq", "HQ", None);
        let answers = BTreeMap::from([
            ("one".to_owned(), "b".to_owned()),
            ("two".to_owned(), "place:gone".to_owned()),
            ("three".to_owned(), "place:hq".to_owned()),
        ]);
        let mut asks = Asks::with(&answers);
        for n in 1..=30 {
            assert_eq!(asks.ask(&few, "one", n, which).as_deref(), Some("b"));
            asks.also("one", n);
        }
        assert_eq!(asks.ask(&few, "two", 1, which), None, "it is there no more");
        assert_eq!(
            asks.ask(&few, "three", 2, which).as_deref(),
            Some("place:hq")
        );
        assert_eq!(
            asks.ask(&few, "four", 2, || which().taken("a")).as_deref(),
            Some("a")
        );
        assert_eq!(asks.ask(&few, "nobody", 0, which), None);
        let all = asks.done();
        assert_eq!(
            all.iter()
                .map(|question| question.ask.as_str())
                .collect::<Vec<_>>(),
            ["two", "four", "one", "three"],
            "the open one first; one that no row asks is none"
        );
        assert_eq!((all[2].count, all[2].rows.len()), (30, ROWS));
    }
}
