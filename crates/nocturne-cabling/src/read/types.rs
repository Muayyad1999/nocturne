//! What is sent with a text, and what is answered. The contract is "Text that
//! becomes operations" in `docs/dev/spec-physical.md`; the page of the paste
//! shows exactly this and works nothing out by itself.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ident::Ref;
use crate::model::{GearKind, PlaceKind};
use crate::op::Op;
use crate::range::Order;
use crate::rules::Problem;

use super::grid::Separator;
use super::role::{About, Role};

/// What a person said about a list. What is missing is guessed, and the guess
/// is in the answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choices {
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
    /// The place all of it is in.
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub within: Option<Ref>,
    /// What the things are, where nothing in the list says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<GearKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<Separator>,
    /// The number of the row with the headings; 0 for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<u32>,
    /// What a column is taken as, by its index from 0.
    pub columns: BTreeMap<u32, Role>,
    /// What a new place is, by its `key` in `will_make`.
    pub kinds: BTreeMap<String, PlaceKind>,
    /// Answers to questions, by their `ask`.
    pub answers: BTreeMap<String, String>,
    pub take: Take,
    /// Cells that were corrected.
    pub cells: Vec<Corrected>,
    /// Rows that stay as they are.
    pub leave: BTreeSet<u32>,
    /// For `connect`: how the ports of two ranges meet.
    pub order: Order,
}

/// "Take theirs": where the list and the record differ, the list is right.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Take {
    pub all: bool,
    pub columns: BTreeSet<u32>,
    pub rows: BTreeSet<u32>,
}

impl Take {
    pub fn takes(&self, n: u32, column: u32) -> bool {
        self.all || self.columns.contains(&column) || self.rows.contains(&n)
    }
}

/// A cell as a person corrected it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corrected {
    pub n: u32,
    pub column: u32,
    pub text: String,
}

/// A field of one's own, as a column could become one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub name: String,
    pub kind: FieldKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Date,
    Choice,
    Address,
    Person,
}

/// Why a column is taken as what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Because {
    /// Somebody said so for this list.
    You,
    /// Somebody said so for the last list with this heading.
    Remembered,
    Heading,
    Cells,
    /// Nothing says what it is.
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadColumn {
    pub index: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    #[serde(rename = "as")]
    pub role: Role,
    pub because: Because,
    /// The first texts in it that are not the same. None of a column that
    /// looks like a secret.
    pub sample: Vec<String>,
    /// How many rows have something in it.
    pub filled: u32,
    /// Why it is held back: "a password", "a door code". Such a column can
    /// only be one of `offers`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Role>,
    /// The field of one's own it could become; `field:<key>` once it exists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<Field>,
    /// Something worth knowing about it, in a sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// How many rows say something else than the record.
    pub differs: u32,
}

/// What an answer may be besides those that are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Free {
    /// `=` and a text that is read as if it had stood there.
    Text,
    /// The `Ref` of a place.
    Place,
    /// The `Ref` of a thing.
    Thing,
    /// A kind of thing: `kind:camera`.
    Kind,
}

/// One question for all rows alike.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Question {
    /// What the answer is sent back under. The same text asks under the same
    /// name each time it is read.
    pub ask: String,
    /// A sentence.
    pub text: String,
    /// The words of the list it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    pub answers: Vec<Answer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free: Option<Free>,
    /// What somebody answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// What is taken as long as nobody says otherwise. A question without
    /// this and without an answer is open, and its rows wait.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<String>,
    /// How many rows it is about, and the first of them.
    pub count: u32,
    pub rows: Vec<u32>,
}

impl Question {
    pub fn is_open(&self) -> bool {
        self.answer.is_none() && self.taken.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Answer {
    pub answer: String,
    pub label: String,
    /// Where it is, what else is known of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// What becomes of a row. The first that applies, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    /// It waits for an answer, or for a row that does.
    Ask,
    /// The record would contradict itself; its `problems` say how.
    Stopped,
    New,
    Changed,
    /// It says something else than the record, which stays.
    Differs,
    Same,
    /// A person left it out.
    Left,
    /// It is no row of the table: a title, a total, the headings again.
    Skipped,
}

impl RowStatus {
    pub const ALL: [RowStatus; 8] = [
        RowStatus::Ask,
        RowStatus::Stopped,
        RowStatus::New,
        RowStatus::Changed,
        RowStatus::Differs,
        RowStatus::Same,
        RowStatus::Left,
        RowStatus::Skipped,
    ];

    /// Whether anything of it will be written.
    pub const fn writes(self) -> bool {
        matches!(self, RowStatus::New | RowStatus::Changed)
    }
}

/// Where a cell has its value from, when it is not its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromElsewhere {
    /// The row above: "ditto", or a cell that was merged over several rows.
    Above,
    /// A person corrected it.
    You,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ReadCell {
    pub column: u32,
    /// As it was written. Missing where it is held back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What it was understood as, where that is not the text itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub means: Option<String>,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Ref>,
    /// Taken as something else than its column: "in Building C".
    #[serde(rename = "as", skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<FromElsewhere>,
    /// What the record says, where that differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub there: Option<String>,
    /// It differs, and the list is taken.
    #[serde(skip_serializing_if = "crate::model::off")]
    pub taken: bool,
    /// It reads like a secret; its text went no further than the server.
    #[serde(skip_serializing_if = "crate::model::off")]
    pub held: bool,
    /// The question it waits for, or was answered by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<String>,
    /// What is wrong with it, in a sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// A text of the list that must not be in a record: where it goes instead.
#[derive(Clone, PartialEq, Eq)]
pub struct Held {
    pub column: u32,
    pub text: String,
    pub to: Keep,
    /// What it is the secret of: the row's thing or place.
    pub of: Holder,
}

/// Never with its text, wherever it is printed.
impl std::fmt::Debug for Held {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Held")
            .field("column", &self.column)
            .field("to", &self.to)
            .field("of", &self.of)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    /// Beside the record, under this name.
    Vault(String),
    /// As a login of its own, with the user name of the row.
    Credentials { login: Option<String> },
}

/// A record by its `Ref`, or by the name the operations of the list give it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Holder {
    There(Ref),
    New(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadRow {
    /// Its number as a spreadsheet counts.
    pub n: u32,
    pub status: RowStatus,
    /// What becomes of it, in one line.
    pub say: String,
    pub cells: Vec<ReadCell>,
    /// Every question it waits for, or was read with the answer of.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<String>,
    /// What the door says of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
    /// For a line that connects ranges: which port meets which.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<Pair>,
    /// What it does, …
    #[serde(skip)]
    pub ops: Vec<Op>,
    /// … what it does once every row's things are there, …
    #[serde(skip)]
    pub after: Vec<Op>,
    /// … and what it needs of what several rows need, by [`Shared::tmp`].
    #[serde(skip)]
    pub needs: Vec<String>,
    /// The words as they came in, of the columns that are taken.
    #[serde(skip)]
    pub quote: Option<String>,
    #[serde(skip)]
    pub held: Vec<Held>,
    /// The rows that make what this one names. Without them it cannot be
    /// written.
    #[serde(skip)]
    pub rows: Vec<u32>,
}

/// Two sockets that are connected, and what is in the way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pair {
    pub a: String,
    pub b: String,
    /// What is in one of them now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<String>,
}

/// Something several rows need, a new building for one. It is made for the
/// first of them that is written, and not at all when none is.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    pub tmp: String,
    pub op: Op,
    /// What this needs itself: a floor its building.
    pub needs: Vec<String>,
    pub quote: Option<String>,
}

/// A place that will be made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NewPlace {
    /// For `kinds`: to say that it is something else.
    pub key: String,
    pub name: String,
    pub kind: PlaceKind,
    /// Nothing says so but its name or what it is in.
    pub guessed: bool,
    /// What it will be in: `HQ / Building B`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// The `key` of the new place it will be in, for a tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub depth: u32,
    /// How many rows are in it or below it, and the first.
    pub rows: u32,
    pub first: u32,
}

/// Things that will be made, by what they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NewThings {
    pub kind: GearKind,
    pub label: &'static str,
    pub count: u32,
    /// The first of them.
    pub names: Vec<String>,
}

/// Texts that go to the vault, by what they will be called there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NewSecrets {
    #[serde(rename = "as")]
    pub role: Role,
    pub count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WillMake {
    pub places: Vec<NewPlace>,
    pub things: Vec<NewThings>,
    pub cables: u32,
    pub contacts: u32,
    /// Ports that get something written on them.
    pub ports: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<NewSecrets>,
}

/// A record, for a chip on the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Named {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
}

/// A text, read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reading {
    #[serde(rename = "as")]
    pub about: About,
    pub separator: Separator,
    /// How many lines have something in them, whatever became of them.
    pub lines: u32,
    /// The number of the row with the headings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<u32>,
    /// What stands above the table.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<String>,
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub within: Option<Named>,
    pub columns: Vec<ReadColumn>,
    pub questions: Vec<Question>,
    pub counts: BTreeMap<RowStatus, u32>,
    /// Rows in which something differs from the record and stays, whatever
    /// else becomes of them.
    pub differing: u32,
    pub will_make: WillMake,
    /// In the order of the list.
    pub rows: Vec<ReadRow>,
    #[serde(skip)]
    pub shared: BTreeMap<String, Shared>,
    /// Every new place the list names, by its `tmp`, whether or not a row
    /// that needs it is written.
    #[serde(skip)]
    pub places: Vec<(String, NewPlace)>,
}

impl Reading {
    /// Count the rows again: the door had a say in them.
    pub fn count(&mut self) {
        self.will_make = super::tally::will_make(self);
        self.counts = RowStatus::ALL.iter().map(|status| (*status, 0)).collect();
        for row in &self.rows {
            *self.counts.entry(row.status).or_default() += 1;
        }
        self.differing = count(self.rows.iter().filter(|row| row.differs()).count());
        for column in &mut self.columns {
            column.differs = count(
                self.rows
                    .iter()
                    .filter(|row| {
                        row.cells
                            .iter()
                            .any(|cell| cell.column == column.index && cell.stays())
                    })
                    .count(),
            );
        }
    }
}

/// What the vault says of a text that is to go there. The engine has none to
/// look into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InVault {
    /// Nothing like it is there.
    Goes,
    /// That text is there already.
    Same,
    /// Another one is, called so; it stays, unless the list is taken.
    Other,
    /// It cannot go there, and why.
    Cannot(String),
}

impl Reading {
    /// Ask the vault about every text that is held back and has somewhere to
    /// go, and say in its row what becomes of it.
    pub fn ask_the_vault(&mut self, take: &Take, mut ask: impl FnMut(u32, &Held) -> InVault) {
        for row in &mut self.rows {
            if row.held.is_empty() {
                continue;
            }
            for held in std::mem::take(&mut row.held) {
                let answer = ask(row.n, &held);
                let cell = row.cells.iter_mut().find(|cell| cell.column == held.column);
                let goes = match answer {
                    InVault::Goes => true,
                    InVault::Same => false,
                    InVault::Other => {
                        let taken = take.takes(row.n, held.column);
                        if let Some(cell) = cell {
                            cell.there = Some("another one".into());
                            cell.taken = taken;
                        }
                        taken
                    }
                    InVault::Cannot(why) => {
                        if let Some(cell) = cell {
                            cell.problem = Some(why);
                        }
                        false
                    }
                };
                if goes {
                    let what = match &held.to {
                        Keep::Vault(name) => format!("“{name}” goes to the vault"),
                        Keep::Credentials { .. } => "its login goes to Credentials".into(),
                    };
                    if row.status == RowStatus::New || !row.ops.is_empty() {
                        row.say = format!("{}, {what}", row.say);
                    } else {
                        row.say = capital(&what);
                    }
                    row.held.push(held);
                }
            }
            row.settle();
        }
    }

    /// The rows that are not written as the list stands, and what is open in
    /// each, in a sentence.
    pub fn open(&self) -> BTreeMap<u32, String> {
        let question = |ask: &String| {
            self.questions
                .iter()
                .find(|question| question.ask == *ask && question.is_open())
        };
        self.rows
            .iter()
            .filter(|row| {
                matches!(
                    row.status,
                    RowStatus::Ask | RowStatus::Stopped | RowStatus::Left
                )
            })
            .map(|row| {
                let mut why: Vec<String> = row
                    .asks
                    .iter()
                    .filter_map(question)
                    .map(|question| question.text.clone())
                    .collect();
                if why.is_empty() {
                    why.push(row.say.clone());
                }
                why.extend(row.cells.iter().filter_map(|cell| cell.problem.clone()));
                (row.n, why.join(" "))
            })
            .collect()
    }
}

/// A sentence begins with a capital; a name that it begins with stays.
pub(super) fn capital(text: &str) -> String {
    let first = text.split_whitespace().next().unwrap_or_default();
    if first.is_empty() || !first.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return text.to_owned();
    }
    format!("{}{}", first[..1].to_ascii_uppercase(), &text[1..])
}

impl ReadCell {
    /// It differs from the record, and the record stays.
    pub fn stays(&self) -> bool {
        self.there.is_some() && !self.taken
    }
}

impl ReadRow {
    pub fn differs(&self) -> bool {
        self.cells.iter().any(ReadCell::stays)
    }

    /// Nothing of it is written after all: then it is the same, or differs.
    pub fn settle(&mut self) {
        let writes = !(self.ops.is_empty() && self.after.is_empty() && self.held.is_empty());
        if writes || !self.status.writes() {
            return;
        }
        (self.status, self.say) = if self.differs() {
            (RowStatus::Differs, "Something else is written".into())
        } else {
            (RowStatus::Same, "Nothing new".into())
        };
    }
}

pub(super) fn count(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// A value for a field of an operation.
pub(super) fn text(text: impl Into<String>) -> Value {
    Value::String(text.into())
}
