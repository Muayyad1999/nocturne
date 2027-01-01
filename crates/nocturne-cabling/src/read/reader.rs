//! One reading: every row with its cells, its questions and its operations.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ident::{Names, Ref, RefKind, fold};
use crate::model::PlaceKind;
use crate::op::{ContactOp, GearOp, Op, SaveContact, Set};
use crate::rules::{Code, Problem, looks_like_a_secret};

use super::around::{Around, Near};
use super::asks::{ABOVE, Asks, NEW, NONE};
use super::cell::{DayOrder, Says, one_line, order_of_days, says};
use super::columns::Columns;
use super::grid::Grid;
use super::layout::{Layout, Section, Skip};
use super::line::{self, Part};
use super::others::Written;
use super::places::{Book, Got, Hint, Spot};
use super::role::{About, Plain, Role};
use super::things::Made;
use super::types::{
    Choices, Free, FromElsewhere, Held, Holder, Keep, Pair, Question, ReadCell, ReadRow, RowStatus,
    Shared, capital, count,
};

/// The longest text of a cell that is sent back. What is longer is a mistake
/// of the separator, and its beginning shows that.
const SHOWN: usize = 400;

pub(super) struct Reader<'a> {
    pub around: &'a Around<'a>,
    pub near: &'a Near<'a>,
    pub choices: &'a Choices,
    pub grid: &'a Grid,
    pub layout: &'a Layout,
    pub columns: &'a Columns,
    pub asks: Asks<'a>,
    pub book: Book<'a>,
    /// What is read for: the place all of it is in, and the lab that is in.
    pub within: Option<Spot>,
    pub lab: Option<String>,
    pub made: Made,
    /// People and things that several rows need.
    pub shared: BTreeMap<String, Shared>,
    people: HashMap<String, String>,
    /// What the row above said, by column.
    last: Vec<Option<String>>,
    /// Whether an empty cell of a column means the cell above.
    above: Vec<Option<Blank>>,
    days: HashMap<usize, Option<DayOrder>>,
    pub corrected: HashSet<(u32, usize)>,
    pub written: Written,
}

/// What empty cells of a column are taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blank {
    Empty,
    /// The cell was merged over several rows.
    Above,
    /// It could be both, and a person says which.
    Ask(Option<&'static str>),
}

/// A text of a row, and what it is.
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub cell: usize,
    pub column: u32,
    pub role: Role,
    pub text: String,
}

/// A row while it is being read.
#[derive(Clone, Debug, Default)]
pub(super) struct Work {
    pub n: u32,
    pub section: Option<usize>,
    pub cells: Vec<ReadCell>,
    pub items: Vec<Item>,
    /// Texts that are held back, by column. They go no further than to
    /// [`Held`].
    pub secrets: Vec<(u32, usize, String)>,
    pub asks: Vec<String>,
    pub waits: bool,
    pub problems: Vec<Problem>,
    pub pairs: Vec<Pair>,
    pub ops: Vec<Op>,
    pub after: Vec<Op>,
    pub needs: Vec<String>,
    pub held: Vec<Held>,
    /// It makes something of its own.
    pub new: bool,
    /// What becomes of it, in words.
    pub say: Vec<String>,
    /// The things of other rows it names, by what they will be called.
    pub names: Vec<String>,
}

impl Work {
    pub fn first(&self, plain: Plain) -> Option<&Item> {
        self.items.iter().find(|item| item.role.is(plain))
    }

    pub fn text(&self, plain: Plain) -> Option<&str> {
        self.first(plain).map(|item| item.text.as_str())
    }

    pub fn all(&self, plain: Plain) -> Vec<Item> {
        self.items
            .iter()
            .filter(|item| item.role.is(plain))
            .cloned()
            .collect()
    }

    pub fn wrong(&mut self, cell: usize, why: impl Into<String>) {
        if let Some(cell) = self.cells.get_mut(cell) {
            cell.problem.get_or_insert(why.into());
        }
    }

    pub fn means(&mut self, cell: usize, name: impl Into<String>, of: Option<Ref>) {
        let Some(cell) = self.cells.get_mut(cell) else {
            return;
        };
        let name = name.into();
        if cell.text.as_deref().map(str::trim) != Some(name.as_str()) {
            cell.means = Some(name);
        }
        cell.of = of.or(cell.of.take());
    }

    /// The row asks this; `cell` is where the question stands.
    pub fn asked(&mut self, cell: Option<usize>, ask: &str) {
        if !self.asks.iter().any(|other| other == ask) {
            self.asks.push(ask.to_owned());
        }
        if let Some(cell) = cell.and_then(|cell| self.cells.get_mut(cell)) {
            cell.ask.get_or_insert_with(|| ask.to_owned());
        }
    }

    /// Nothing of the row can be written, and why.
    pub fn stop(&mut self, code: Code, why: impl Into<String>) {
        self.problems.push(Problem::new(code, why));
    }

    pub fn needs(&mut self, needs: Vec<String>) {
        for tmp in needs {
            if !self.needs.contains(&tmp) {
                self.needs.push(tmp);
            }
        }
    }
}

/// How a value of the list stands beside the one that is there.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Beside {
    /// Nothing is there.
    Empty,
    Same,
    Other(String),
}

impl<'a> Reader<'a> {
    #[allow(clippy::too_many_arguments)] // each is made once, in `read`
    pub fn new(
        around: &'a Around<'a>,
        near: &'a Near<'a>,
        choices: &'a Choices,
        grid: &'a Grid,
        layout: &'a Layout,
        columns: &'a Columns,
        corrected: HashSet<(u32, usize)>,
    ) -> Reader<'a> {
        let lab = choices
            .within
            .as_ref()
            .and_then(|within| around.records.lab(within));
        let mut reader = Reader {
            around,
            near,
            choices,
            grid,
            layout,
            columns,
            asks: Asks::with(&choices.answers),
            book: Book::new(around, near, choices, lab.clone()),
            within: choices.within.clone().map(Spot::There),
            lab,
            made: Made::default(),
            shared: BTreeMap::new(),
            people: HashMap::new(),
            last: vec![None; grid.columns],
            above: vec![None; grid.columns],
            days: HashMap::new(),
            corrected,
            written: Written::default(),
        };
        for column in 0..grid.columns {
            reader.above[column] = reader.blank(column);
        }
        reader
    }

    fn role(&self, column: usize) -> &'a Role {
        &self.columns.all[column].role
    }

    /// Columns in which a cell merged over several rows is usual: where
    /// something is, and what the row is about.
    fn blank(&self, column: usize) -> Option<Blank> {
        let plain = self.role(column).plain()?;
        let about = self.columns.about;
        let is_place = plain.place().is_some() || plain == Plain::Place;
        let with_port = |port: Plain| self.columns.all.iter().any(|other| other.role.is(port));
        // Without it the row says nothing at all.
        let must = match plain {
            Plain::Thing => about == About::Ports,
            Plain::From => about == About::Cables && with_port(Plain::FromPort),
            Plain::To => about == About::Cables && with_port(Plain::ToPort),
            Plain::Panel => with_port(Plain::PanelPort),
            Plain::HangsOn => with_port(Plain::HangsOnPort),
            _ => false,
        };
        if !must && !is_place {
            return None;
        }
        let cells: Vec<Option<&str>> = self
            .layout
            .rows
            .iter()
            .map(|(at, _)| self.grid.lines[*at].cell(column))
            .collect();
        let blank = cells.iter().filter(|cell| cell.is_none()).count();
        if blank == 0 || cells.first().is_none_or(Option::is_none) {
            return None;
        }
        if must {
            return Some(Blank::Above);
        }
        // Somebody who writes the building twice in a row leaves it out where
        // it is not known.
        let repeats = cells.windows(2).any(|two| match two {
            [Some(one), Some(other)] => fold(one).key == fold(other).key,
            _ => false,
        });
        if repeats {
            return Some(Blank::Empty);
        }
        if about == About::Places {
            return Some(Blank::Above);
        }
        let distinct: HashSet<String> = cells.iter().flatten().map(|cell| fold(cell).key).collect();
        let taken = (distinct.len() > 1 && blank * 2 >= cells.len()).then_some(ABOVE);
        Some(Blank::Ask(taken))
    }

    /// Whether this row says something of its own further up: with another
    /// building the floor above is not meant.
    fn says_higher(&self, line: usize, column: usize) -> bool {
        let rank = |column: usize| self.role(column).plain().and_then(Plain::place);
        let Some(own) = rank(column) else {
            return false;
        };
        (0..self.grid.columns).any(|other| {
            rank(other).is_some_and(|kind| kind < own)
                && self.grid.lines[line].cell(other).is_some()
        })
    }

    /// Whether anything stands further down in this row: `;;Closet 1B`.
    fn says_lower(&self, line: usize, column: usize) -> bool {
        let rank = |column: usize| match self.role(column).plain() {
            Some(Plain::Name) => Some(PlaceKind::Rack),
            plain => plain.and_then(Plain::place),
        };
        let Some(own) = rank(column) else {
            return true;
        };
        (0..self.grid.columns).any(|other| {
            other != column
                && rank(other).is_some_and(|kind| kind > own)
                && self.grid.lines[line].cell(other).is_some()
        })
    }

    /// The cells of a row with what they say, whatever they say it with.
    /// `is_left`: somebody left the row out, so it asks nothing; but what it
    /// says is still what the row below means by "ditto".
    pub fn fill(&mut self, line: usize, section: Option<usize>, is_left: bool) -> Work {
        let n = self.grid.lines[line].n;
        let mut work = Work {
            n: if is_left { 0 } else { n },
            section,
            ..Work::default()
        };
        for column in 0..self.grid.columns {
            let raw = self.grid.lines[line].cell(column);
            let index = count(column);
            let held = self.columns.all[column].is_held();
            let mut cell = ReadCell {
                column: index,
                text: raw.map(shown),
                ..ReadCell::default()
            };
            if self.corrected.contains(&(n, column)) {
                cell.from = Some(FromElsewhere::You);
            }
            let value = match raw.map(says) {
                None => match self.blank_here(line, column, &mut work) {
                    true => {
                        let above = self.last[column].clone();
                        if above.is_some() {
                            cell.from = Some(FromElsewhere::Above);
                        }
                        above
                    }
                    false => None,
                },
                Some(Says::Nothing) => None,
                Some(Says::AsAbove) => {
                    cell.from = Some(FromElsewhere::Above);
                    let above = self.last[column].clone();
                    if above.is_none() {
                        cell.problem = Some("Nothing stands above it.".into());
                    }
                    above
                }
                Some(Says::Error) => {
                    cell.problem =
                        Some("The spreadsheet had an error here when this was copied.".into());
                    None
                }
                Some(Says::Something) => raw.map(str::to_owned),
            };
            self.last[column].clone_from(&value);
            if raw.is_none() && value.is_none() && cell.problem.is_none() {
                continue;
            }
            let at = work.cells.len();
            if held {
                cell.text = None;
                cell.held = true;
                work.cells.push(cell);
                if let Some(value) = value {
                    work.secrets.push((index, at, value));
                }
                continue;
            }
            if cell.from == Some(FromElsewhere::Above)
                && let Some(value) = &value
            {
                cell.means = Some(shown(value));
            }
            work.cells.push(cell);
            let Some(value) = value else { continue };
            if let Some(question) = &self.columns.all[column].either {
                let ask = format!("number:{column}");
                let make = || question.clone();
                let answer = self.asks.ask(self.near, &ask, work.n, make);
                work.asked(Some(at), &ask);
                work.waits |= answer.is_none();
            }
            let role = self.role(column).clone();
            self.take(&mut work, at, index, role, value);
        }
        work
    }

    fn blank_here(&mut self, line: usize, column: usize, work: &mut Work) -> bool {
        let Some(blank) = self.above[column] else {
            return false;
        };
        if self.last[column].is_none() || self.says_higher(line, column) {
            return false;
        }
        match blank {
            Blank::Empty => false,
            Blank::Above if self.columns.about == About::Places => self.says_lower(line, column),
            Blank::Above => true,
            Blank::Ask(taken) => {
                let ask = format!("blank:{column}");
                let heading = self.columns.all[column].heading.clone();
                let answer = self.asks.ask(self.near, &ask, work.n, || {
                    let what = heading.map_or_else(
                        || format!("column {}", column + 1),
                        |heading| format!("“{heading}”"),
                    );
                    let question = Question::new(format!(
                        "Some rows say nothing under {what}. Is it the same as in the row above?"
                    ))
                    .or(ABOVE, "The same as above")
                    .or(NONE, "It is not known")
                    .at(Some(count(column)));
                    match taken {
                        Some(taken) => question.taken(taken),
                        None => question,
                    }
                });
                work.asked(None, &ask);
                work.waits |= answer.is_none();
                answer.as_deref() == Some(ABOVE)
            }
        }
    }

    /// A text of a cell becomes an item, unless it reads like a secret.
    fn take(&mut self, work: &mut Work, at: usize, column: u32, role: Role, value: String) {
        let never = matches!(
            role.plain(),
            Some(Plain::Mac | Plain::Address | Plain::Serial | Plain::Colour | Plain::Length)
        );
        if !never
            && let Some(what) = looks_like_a_secret(&value)
            && !self.is_no_secret(work, at, column, &role, what, &value)
        {
            return;
        }
        if role == Role::LEAVE {
            return;
        }
        // `8 port PoE` under *Type* says how many ports as well.
        if role.is(Plain::Kind)
            && !self
                .columns
                .all
                .iter()
                .any(|column| column.role.is(Plain::Ports))
            && super::profile::says_how_many(&value)
        {
            work.items.push(Item {
                cell: at,
                column,
                role: Plain::Ports.into(),
                text: value.clone(),
            });
            if super::lexicon::thing_kind(&value).is_none() {
                work.cells[at].role = Some(Plain::Ports.into());
                return;
            }
        }
        // A heading over a single column says nothing about what else stands in
        // its lines: `Switches:`, and below it `SW-1 Building B`.
        let headless = (self.layout.header.is_none() || self.grid.columns == 1)
            && !self.choices.columns.contains_key(&column)
            && self.columns.about == About::Things;
        if headless && self.take_apart(work, at, column, &role, &value) {
            return;
        }
        work.items.push(Item {
            cell: at,
            column,
            role,
            text: value,
        });
    }

    /// "PIN 4711" in a remark. `true`: somebody said that it is no secret.
    fn is_no_secret(
        &mut self,
        work: &mut Work,
        at: usize,
        column: u32,
        role: &Role,
        what: &str,
        value: &str,
    ) -> bool {
        let ask = format!("held:{column}");
        let answer = if *role == Role::LEAVE {
            Some(NONE.to_owned())
        } else {
            let answer = self.asks.ask(self.near, &ask, work.n, || {
                Question::new(format!(
                    "Some cells read like {what}. They are not written into the record, where \
                     everybody reads them. What is to become of them?"
                ))
                .or(NONE, "Leave these cells out")
                .or("vault", "Keep them in the vault")
                .or("text", "They are no secrets, write them down")
                .at(Some(column))
                .taken(NONE)
            });
            work.asked(Some(at), &ask);
            answer
        };
        if answer.as_deref() == Some("text") {
            return true;
        }
        let cell = &mut work.cells[at];
        cell.text = None;
        cell.means = None;
        cell.held = true;
        if answer.as_deref() == Some("vault") {
            work.secrets.push((column, at, value.to_owned()));
        }
        false
    }

    /// Without headings a cell can say itself what it is: "in Building C",
    /// "hangs on SW-CORE Gi1/0/5", or all of it in one sentence.
    fn take_apart(
        &mut self,
        work: &mut Work,
        at: usize,
        column: u32,
        role: &Role,
        value: &str,
    ) -> bool {
        let near = self.near;
        let is_a_place = |text: &str| super::layout::is_a_place(near, text);
        let known = |text: &str| {
            fold(text).keys().any(|key| {
                near.called(key)
                    .iter()
                    .any(|known| known.of.is(RefKind::Gear))
            })
        };
        if role.is(Plain::Name) {
            if known(value) {
                return false;
            }
            let (name, said) = line::sentence(value, is_a_place, known)
                .unwrap_or_else(|| (value.to_owned(), Vec::new()));
            let (name, mut parts) = line::without_addresses(&name);
            parts.extend(said);
            if parts.is_empty() || name.is_empty() && parts.len() == 1 {
                // Only a name. A column of nothing but addresses is no column
                // of names, so one alone is left as it is.
                return false;
            }
            if !name.is_empty() {
                work.items.push(Item {
                    cell: at,
                    column,
                    role: Plain::Name.into(),
                    text: name.clone(),
                });
                work.cells[at].means = Some(name);
            }
            for part in parts {
                let cell = work.cells.len();
                work.cells.push(ReadCell {
                    column,
                    ..ReadCell::default()
                });
                let unheard = match &part {
                    Part::Address(text) | Part::Mac(text) => {
                        let text = super::things::without_length(text).to_owned();
                        (!known(&text)).then_some(text)
                    }
                    _ => None,
                };
                part_of(work, cell, column, part);
                if let Some(text) = unheard {
                    work.cells[cell].means = Some(format!(
                        "{text}, by which nothing is found: it is not written"
                    ));
                }
            }
            return true;
        }
        let Some(part) = line::part(value, is_a_place) else {
            return false;
        };
        // "Switch" under what hangs on what is a name there.
        if matches!(part, Part::Kind(_))
            && !matches!(
                role.plain(),
                Some(Plain::Notes | Plain::Place | Plain::Model)
            )
        {
            return false;
        }
        part_of(work, at, column, part);
        true
    }

    /// Where the row says something is, from the section it stands in down to
    /// the rack.
    pub fn place_of(&mut self, work: &mut Work) -> Got<Spot> {
        self.place_but(work, None)
    }

    /// The same without the column of its own name.
    pub fn place_but(&mut self, work: &mut Work, without: Option<usize>) -> Got<Spot> {
        let mut at = self.within.clone();
        let mut said = false;
        if let Some(section) = work.section {
            let Section { n, text, secret } = self.layout.sections[section].clone();
            if let Some(what) = secret {
                return Got::Not(format!(
                    "Row {n} says where this is, and reads like {what} as well. Write only the \
                     name of the place there."
                ));
            }
            let (got, asked) =
                self.book
                    .way(&mut self.asks, work.n, at.as_ref(), &text, Hint::default());
            for ask in &asked {
                work.asked(None, ask);
            }
            match got {
                Got::Is(spot) => {
                    at = Some(spot);
                    said = true;
                }
                Got::Nothing => {}
                other => return other,
            }
        }
        for plain in [
            Plain::Site,
            Plain::Building,
            Plain::Floor,
            Plain::Place,
            Plain::Room,
            Plain::Closet,
            Plain::Rack,
        ] {
            let items: Vec<Item> = work
                .items
                .iter()
                .filter(|item| item.role.is(plain) && Some(item.cell) != without)
                .cloned()
                .collect();
            for item in items {
                let heading = self.columns.all[item.column as usize].heading.as_deref();
                let hint = Hint {
                    kind: plain.place(),
                    heading,
                    column: Some(item.column),
                    holds: None,
                };
                // A sentence is no name: "above the door of the library".
                if plain == Plain::Place && said && self.is_a_spot(&item.text) {
                    self.retake(work, item.cell, Plain::Spot);
                    continue;
                }
                let (got, asked) =
                    self.book
                        .way(&mut self.asks, work.n, at.as_ref(), &item.text, hint);
                for ask in &asked {
                    work.asked(Some(item.cell), ask);
                }
                match got {
                    Got::Is(spot) => {
                        let of = match &spot {
                            Spot::There(of) => Some(of.clone()),
                            Spot::New(_) => None,
                        };
                        work.means(item.cell, self.book.name(&spot), of);
                        at = Some(spot);
                        said = true;
                    }
                    Got::Nothing => {}
                    Got::Not(why) => {
                        work.wrong(item.cell, why.clone());
                        return Got::Not(why);
                    }
                    Got::Waits => return Got::Waits,
                }
            }
        }
        at.map_or(Got::Nothing, Got::Is)
    }

    fn is_a_spot(&self, text: &str) -> bool {
        text.split_whitespace().count() >= 5
            && !text.contains('/')
            && !super::layout::is_a_place(self.near, text)
            && super::lexicon::levels(text).is_none()
    }

    /// A cell is taken as something else than its column.
    pub fn retake(&self, work: &mut Work, cell: usize, plain: Plain) {
        for item in &mut work.items {
            if item.cell == cell {
                item.role = plain.into();
            }
        }
        work.cells[cell].role = Some(plain.into());
    }

    /// Put a value beside what is there: whether it is to be written.
    pub fn beside(&mut self, work: &mut Work, item: &Item, now: Beside) -> bool {
        match now {
            Beside::Empty => true,
            Beside::Same => false,
            Beside::Other(there) => {
                let taken = self.choices.take.takes(work.n, item.column);
                let cell = &mut work.cells[item.cell];
                cell.there = Some(shown(&there));
                cell.taken = taken;
                taken
            }
        }
    }

    /// A person by name: one that is there, or one the list makes.
    pub fn person(&mut self, work: &mut Work, item: &Item, phone: Option<&str>) -> Got<String> {
        let text = one_line(&item.text);
        let key = fold(&text).key;
        if key.is_empty() {
            return Got::Nothing;
        }
        if let Some(tmp) = self.people.get(&key) {
            work.needs(vec![tmp.clone()]);
            return Got::Is(format!("tmp:{tmp}"));
        }
        let wanted = crate::ident::Wanted::of(&[RefKind::Contact]);
        if let Ok(found) = crate::ident::find(self.near, &text, wanted) {
            work.means(
                item.cell,
                self.around.records.name(&found.of),
                Some(found.of.clone()),
            );
            return Got::Is(found.of.to_string());
        }
        let near: Vec<Ref> = self
            .near
            .nearest(&text, &[RefKind::Contact])
            .into_iter()
            .map(|known| known.of)
            .collect();
        if !near.is_empty() {
            let ask = format!("person:{key}");
            let records = self.around.records;
            let answer = self.asks.ask(self.near, &ask, work.n, || {
                near.iter()
                    .fold(
                        Question::new(format!("Nobody is called “{text}”. Is it one of these?"))
                            .about(&text, Some(item.column)),
                        |question, of| {
                            question.or_in(of.to_string(), records.name(of), records.line(of))
                        },
                    )
                    .or(NEW, format!("A new contact, “{text}”"))
            });
            work.asked(Some(item.cell), &ask);
            match answer.as_deref() {
                None => return Got::Waits,
                Some(NEW) => {}
                Some(of) => return Got::Is(of.to_owned()),
            }
        }
        let tmp = format!("c{}", self.people.len() + 1);
        self.people.insert(key, tmp.clone());
        self.shared.insert(
            tmp.clone(),
            Shared {
                tmp: tmp.clone(),
                op: Op::Contact(ContactOp::Save(SaveContact {
                    tmp: Some(tmp.clone()),
                    set: Set::new()
                        .with("name", text.as_str())
                        .with_some("phone", phone),
                    ..SaveContact::default()
                })),
                needs: Vec::new(),
                quote: Some(text),
            },
        );
        work.needs(vec![tmp.clone()]);
        Got::Is(format!("tmp:{tmp}"))
    }

    /// A date, in the order the whole column is written in.
    pub fn day(&mut self, work: &mut Work, item: &Item) -> Option<i64> {
        let column = item.column as usize;
        if let Some(day) = super::cell::day(&item.text, None) {
            return Some((self.around.begins)(day));
        }
        let order = match self.days.get(&column) {
            Some(order) => *order,
            None => {
                let cells = self
                    .layout
                    .rows
                    .iter()
                    .filter_map(|(at, _)| self.grid.lines[*at].cell(column));
                let order = order_of_days(cells);
                self.days.insert(column, order);
                order
            }
        };
        let either = super::cell::day(&item.text, Some(DayOrder::DayFirst));
        let Some(either) = either else {
            work.wrong(item.cell, "This is no date that can be read.");
            return None;
        };
        if let Some(order) = order {
            let day = super::cell::day(&item.text, Some(order));
            return day.map(|day| (self.around.begins)(day));
        }
        let ask = format!("days:{column}");
        let other = super::cell::day(&item.text, Some(DayOrder::MonthFirst));
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            let said =
                |day: super::cell::Day| format!("{}-{:02}-{:02}", day.year, day.month, day.day);
            Question::new(format!(
                "Dates like {} can be read two ways. Which comes first?",
                one_line(&item.text)
            ))
            .or_in("day_first", "The day", Some(said(either)))
            .or_in("month_first", "The month", other.map(said))
            .at(Some(item.column))
        });
        work.asked(Some(item.cell), &ask);
        match answer.as_deref() {
            Some("day_first") => Some((self.around.begins)(either)),
            Some(_) => other.map(|day| (self.around.begins)(day)),
            None => {
                work.waits = true;
                None
            }
        }
    }

    /// The secrets of a row go to whatever the row is about.
    pub fn hold(&self, work: &mut Work, of: &Holder) {
        let login = work
            .text(Plain::Login)
            .map(one_line)
            .filter(|login| !login.is_empty());
        for (column, _, text) in std::mem::take(&mut work.secrets) {
            let role = self.role(column as usize);
            // `admin/hunter2` is who and with what, and only the second is the
            // password.
            let is_pair =
                role.is(Plain::Credentials) && self.columns.all[column as usize].has_logins;
            let pair = is_pair
                .then(|| super::profile::user_and_word(&text))
                .flatten()
                .map(|(user, word)| (user.to_owned(), word.to_owned()));
            let (login, text) = match pair {
                Some((user, word)) => (Some(user), word),
                None => (login.clone(), text),
            };
            let to = match role {
                Role::Vault(name) => Keep::Vault(name.clone()),
                Role::Plain(Plain::Credentials) => Keep::Credentials { login },
                // A column of remarks with a secret in one of them, which
                // somebody wants in the vault.
                Role::Plain(Plain::Leave) => continue,
                Role::Plain(_) | Role::Field(_) => {
                    let heading = self.columns.all[column as usize].heading.as_deref();
                    Keep::Vault(
                        heading
                            .map(|heading| {
                                let name: String = heading.chars().take(40).collect();
                                name.trim().to_owned()
                            })
                            .filter(|name| !name.is_empty())
                            .unwrap_or_else(|| "From a list".to_owned()),
                    )
                }
            };
            work.held.push(Held {
                column,
                text: text.trim().to_owned(),
                to,
                of: of.clone(),
            });
        }
    }

    /// The words of a row as the record keeps them: of the columns that are
    /// taken, and never of one that is held back.
    fn quote(work: &Work) -> Option<String> {
        let mut quote = String::new();
        let mut seen = HashSet::new();
        for item in &work.items {
            if item.role == Role::LEAVE || !seen.insert(item.cell) {
                continue;
            }
            let Some(text) = work.cells[item.cell].text.as_deref() else {
                continue;
            };
            if !quote.is_empty() {
                quote.push_str(" · ");
            }
            quote.push_str(&one_line(text));
        }
        let quote: String = quote.chars().take(1_000).collect();
        (!quote.is_empty()).then_some(quote)
    }

    pub fn done(&self, work: Work) -> ReadRow {
        let quote = Self::quote(&work);
        let says_nothing = work.items.is_empty()
            && work.secrets.is_empty()
            && work
                .cells
                .iter()
                .all(|cell| cell.problem.is_none() && !cell.held);
        let differs = work.cells.iter().any(ReadCell::stays);
        let writes = !(work.ops.is_empty() && work.after.is_empty() && work.held.is_empty());
        // `SW-1 Building B password hunter2` in one cell: held back as a whole,
        // and "nothing new" would say that it had been read.
        let is_held_whole = work.items.is_empty()
            && !writes
            && work.cells.iter().any(|cell| cell.held)
            && work
                .cells
                .iter()
                .all(|cell| cell.held || cell.text.is_none());
        let status = if work.waits {
            RowStatus::Ask
        } else if is_held_whole || work.problems.iter().any(Problem::stops) {
            RowStatus::Stopped
        } else if says_nothing {
            RowStatus::Skipped
        } else if work.new {
            RowStatus::New
        } else if writes {
            RowStatus::Changed
        } else if differs {
            RowStatus::Differs
        } else {
            RowStatus::Same
        };
        let say = match status {
            RowStatus::Ask => "Waits for an answer".into(),
            RowStatus::Stopped => work
                .problems
                .iter()
                .find(|problem| problem.stops())
                .map_or_else(
                    || {
                        "It reads like a password or a code, and is not taken. Write it without \
                         that."
                            .into()
                    },
                    |problem| problem.text.clone(),
                ),
            RowStatus::Skipped => "Nothing in it is taken".into(),
            RowStatus::Same if work.say.is_empty() => "Nothing new".into(),
            RowStatus::Differs if work.say.is_empty() => "Something else is written".into(),
            _ => capital(&joined(&work.say)),
        };
        let mut row = ReadRow {
            n: work.n,
            status,
            say,
            cells: work.cells,
            asks: work.asks,
            problems: work.problems,
            pairs: work.pairs,
            ops: Vec::new(),
            after: Vec::new(),
            needs: Vec::new(),
            quote,
            held: Vec::new(),
            rows: Vec::new(),
        };
        if status.writes() {
            row.ops = work.ops;
            row.after = work.after;
            row.needs = work.needs;
            row.held = work.held;
        }
        row
    }

    /// A line that is no row of the list, and why.
    pub fn skipped(&self, line: usize, skip: Skip) -> ReadRow {
        let held = self.columns.all.iter().map(|column| column.is_held());
        let cells = self.grid.lines[line]
            .filled()
            .map(|(column, text)| {
                let is_held = looks_like_a_secret(text).is_some()
                    || skip != Skip::Headings && held.clone().nth(column).unwrap_or(false);
                ReadCell {
                    column: count(column),
                    text: (!is_held).then(|| shown(text)),
                    held: is_held,
                    ..ReadCell::default()
                }
            })
            .collect();
        plain_row(
            self.grid.lines[line].n,
            RowStatus::Skipped,
            skip.why(),
            cells,
        )
    }
}

/// A row nothing becomes of.
pub(super) fn plain_row(n: u32, status: RowStatus, say: &str, cells: Vec<ReadCell>) -> ReadRow {
    ReadRow {
        n,
        status,
        say: say.to_owned(),
        cells,
        asks: Vec::new(),
        problems: Vec::new(),
        pairs: Vec::new(),
        ops: Vec::new(),
        after: Vec::new(),
        needs: Vec::new(),
        quote: None,
        held: Vec::new(),
        rows: Vec::new(),
    }
}

fn part_of(work: &mut Work, at: usize, column: u32, part: Part) {
    let (plain, text) = match part {
        Part::In(text) => (Plain::Place, text),
        Part::HangsOn(text) => (Plain::HangsOn, text),
        Part::Ports(text) => (Plain::Ports, text),
        Part::Kind(kind) => (Plain::Kind, kind.label().to_owned()),
        Part::Address(text) => (Plain::Address, text),
        Part::Mac(text) => (Plain::Mac, text),
    };
    let cell = &mut work.cells[at];
    cell.role = Some(plain.into());
    if cell.text.as_deref() != Some(text.as_str()) {
        cell.means = Some(text.clone());
    }
    work.items.push(Item {
        cell: at,
        column,
        role: plain.into(),
        text,
    });
}

/// What a row does, one after the other, and what it does four times once.
fn joined(all: &[String]) -> String {
    let mut parts: Vec<(&str, u32)> = Vec::new();
    for say in all {
        match parts.iter_mut().find(|(other, _)| other == say) {
            Some((_, times)) => *times += 1,
            None => parts.push((say, 1)),
        }
    }
    let parts: Vec<String> = parts
        .into_iter()
        .map(|(say, times)| match times {
            1 => say.to_owned(),
            times => format!("{times} × {say}"),
        })
        .collect();
    parts.join(", ")
}

/// A text as it is sent back.
pub(super) fn shown(text: &str) -> String {
    match text.char_indices().nth(SHOWN) {
        None => text.to_owned(),
        Some((at, _)) => format!("{}…", &text[..at]),
    }
}

/// Every text in an operation that names what the list makes: `g12`, `p3`.
pub(super) fn names_in(op: &Op) -> Vec<String> {
    fn walk(value: &serde_json::Value, all: &mut Vec<String>) {
        match value {
            serde_json::Value::String(text) => {
                if let Some(rest) = text.strip_prefix("tmp:") {
                    all.push(rest.split_whitespace().next().unwrap_or(rest).to_owned());
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, all)),
            serde_json::Value::Object(fields) => {
                fields.values().for_each(|value| walk(value, all));
            }
            _ => {}
        }
    }
    let mut all = Vec::new();
    match op {
        // The usual ones without writing them out first.
        Op::Gear(GearOp::Put(put)) => {
            all.extend(
                [Some(&put.of), put.place.as_ref()]
                    .into_iter()
                    .flatten()
                    .filter_map(|said| said.tmp().map(str::to_owned)),
            );
        }
        _ => {
            if let Ok(value) = serde_json::to_value(op) {
                walk(&value, &mut all);
            }
        }
    }
    all
}

/// What is asked where nothing says what a name means.
pub(super) fn free_thing(question: Question) -> Question {
    question.free(Free::Thing)
}
