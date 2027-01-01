//! A text from its first byte to its rows.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use crate::escape::csv_row;
use crate::ident::Names;
use crate::op::Op;
use crate::rules::{Code, Problem, looks_like_a_secret};

use super::around::{Around, Near};
use super::behind::Behind;
use super::columns::Columns;
use super::grid::{Grid, Line, MAX_COLUMNS, Separator, without_bullet};
use super::layout::{
    Layout, Section, Skip, could_be_a_heading, has_a_column_a_place, is_a_place, two_tables,
};
use super::outline::{self, entries};
use super::reader::{Item, Reader, Work, names_in, plain_row, shown};
use super::role::{About, Plain};
use super::types::{Choices, Named, ReadCell, ReadRow, Reading, RowStatus, Shared, count};

/// Read a text with what somebody has said about it by now. It is read from
/// the beginning every time: the same text and the same choices give the same
/// reading, as long as the records stay the same.
///
/// The error is a sentence for the person who sent it.
pub fn read(text: &str, choices: &Choices, around: &Around<'_>) -> Result<Reading, String> {
    read_all(text, choices, around).map(|(reading, ..)| reading)
}

fn read_all(
    text: &str,
    choices: &Choices,
    around: &Around<'_>,
) -> Result<(Reading, Grid, Layout), String> {
    let near = Near::of(around.records);
    if let Some(within) = &choices.within
        && near.canonical(within).is_none()
    {
        return Err("There is no such place any more. Choose another one.".into());
    }
    if is_for_programs(text) {
        return Err(
            "This is written for programs (JSON, or the source of a web page) and no list. Open it \
             where it comes from, mark the table there and copy it, or save it as CSV."
                .into(),
        );
    }
    let by_lines = matches!(
        choices.about,
        Some(About::Connect | About::Units | About::Rack)
    );
    let mut grid = if choices.about == Some(About::Units) {
        by_commas(text)?
    } else {
        Grid::of(
            text,
            if by_lines {
                Some(Separator::Line)
            } else {
                choices.separator
            },
        )?
    };
    if grid.lines.is_empty() {
        return Err("There is nothing in this text.".into());
    }
    if choices.about.is_none() && choices.header.is_none() && has_a_field_a_line(&grid) {
        return Err(
            "This text has one thing in several lines, a field in each: Switch: SW-1, and below \
             it Building: B. That cannot be read yet. Write one line for each thing and its fields \
             beside each other, with their names above them: Switch, Building, and below that \
             SW-1, B."
                .into(),
        );
    }
    if choices.about.is_none() && choices.header.is_none() && has_a_column_a_place(&grid) {
        return Err(
            "This text has a column for each place, with what is in it below. That cannot be read \
             yet. Write one line for each thing and its place beside it: SW-1, Building B."
                .into(),
        );
    }
    if !by_lines
        && choices.header.is_none()
        && let Some((first, other)) = two_tables(&grid)
    {
        return Err(format!(
            "There are two tables in this text: row {other} has other headings than row {first}. \
             Send them one after the other."
        ));
    }
    let behind = Behind::of(&grid, around, choices);
    if behind.as_ref().is_some_and(Behind::is_a_building) {
        super::behind::apart(&mut grid);
    }
    let corrected = correct(&mut grid, choices);
    let mut layout = if by_lines {
        Layout {
            rows: (0..grid.lines.len()).map(|at| (at, None)).collect(),
            ..Layout::default()
        }
    } else {
        Layout::of(&grid, &near, choices.header)
    };
    if matches!(choices.about, None | Some(About::Things)) {
        sections_in_lines(&grid, &mut layout, &near, choices.about.is_some());
    }
    if let Some(behind) = behind.as_ref().filter(|behind| behind.is_a_building()) {
        layout.are_titles(&grid, &near, behind.titles);
    }
    let columns = Columns::of(&grid, &layout, around, choices);
    if columns.about == About::Connect && !by_lines {
        let choices = Choices {
            about: Some(About::Connect),
            ..choices.clone()
        };
        return read_all(text, &choices, around);
    }

    let mut reader = Reader::new(around, &near, choices, &grid, &layout, &columns, corrected);
    let mut works: BTreeMap<usize, Work> = BTreeMap::new();
    let mut rows: BTreeMap<usize, ReadRow> = BTreeMap::new();
    let mut ready = Vec::new();
    let is_outline = is_outline(columns.about, &grid, &layout);
    let outline = if is_outline {
        outlined(&grid, &layout)
    } else {
        Vec::new()
    };
    let mut above = Vec::new();
    for (i, (line, section)) in layout.rows.iter().enumerate() {
        let (line, n) = (*line, grid.lines[*line].n);
        let is_left = choices.leave.contains(&n);
        let mut work = if by_lines {
            whole_line(&grid.lines[line], is_left)
        } else {
            reader.fill(line, *section, is_left)
        };
        if let Some(behind) = behind.as_ref().filter(|_| !is_left) {
            let make = || behind.question();
            let answer = reader.asks.ask(&near, super::behind::ASK, n, make);
            work.asked(None, super::behind::ASK);
            work.waits |= answer.is_none();
        }
        if is_left {
            if is_outline {
                super::others::leave(&outline[i], &mut above);
            }
            rows.insert(
                line,
                plain_row(n, RowStatus::Left, "You left it out", work.cells),
            );
            continue;
        }
        if is_outline && super::others::is_left_with(&outline[i], &mut above) {
            let say = "Left out with the line that it is in";
            rows.insert(line, plain_row(n, RowStatus::Left, say, work.cells));
            continue;
        }
        if work.problems.is_empty() {
            match columns.about {
                About::Things => {
                    ready.push((line, reader.who_of(work, line)));
                    continue;
                }
                About::Places if is_outline => {
                    reader.outline_row(&mut work, &outline[i], &mut above);
                }
                About::Places => reader.place_row(&mut work),
                About::Ports => reader.port_row(&mut work),
                About::Cables => reader.cable_row(&mut work),
                About::Jacks => reader.jack_row(&mut work),
                About::Racks => reader.rack_row(&mut work),
                About::Contacts => reader.contact_row(&mut work),
                About::Connect => reader.connect_line(&mut work),
                About::Units => reader.unit_line(&mut work),
                About::Rack => reader.rack_line(&mut work),
            }
        }
        works.insert(line, work);
    }
    // Every row's things are known before the first is written, so that a row
    // can hang on what stands further down.
    for (line, ready) in ready {
        works.insert(line, reader.things(ready));
    }

    let makes: HashMap<String, u32> = reader
        .made
        .things
        .iter()
        .filter(|(_, one)| one.n > 0)
        .map(|(tmp, one)| (tmp.clone(), one.n))
        .collect();
    for (line, mut work) in works {
        // Whoever is left with a secret and nothing it belongs to.
        for (_, cell, _) in std::mem::take(&mut work.secrets) {
            work.wrong(cell, "It is kept out: nothing says what it opens.");
        }
        let mut row = reader.done(work);
        row.rows = needs_rows(row.ops.iter().chain(&row.after), &makes, row.n);
        rows.insert(line, row);
    }
    for (line, skip) in &layout.skipped {
        rows.insert(*line, reader.skipped(*line, *skip));
    }
    let mut rows: Vec<ReadRow> = rows.into_values().collect();
    hang_together(&mut rows, &makes);

    let mut shared: BTreeMap<String, Shared> = std::mem::take(&mut reader.shared);
    shared.extend(
        reader
            .book
            .makers()
            .into_iter()
            .map(|maker| (maker.tmp.clone(), maker)),
    );
    let places = reader.book.shown();
    let questions = reader.asks.done();
    let mut reading = Reading {
        about: columns.about,
        separator: grid.separator,
        lines: count(grid.lines.len()),
        header: layout.header.as_ref().map(|header| header.n),
        titles: layout
            .titles
            .iter()
            .filter(|title| looks_like_a_secret(title).is_none())
            .map(|title| shown(title))
            .collect(),
        within: choices.within.as_ref().map(|of| Named {
            of: of.clone(),
            name: near.name(of),
        }),
        columns: if by_lines {
            Vec::new()
        } else {
            columns.shown(&grid, &layout)
        },
        questions,
        counts: BTreeMap::new(),
        differing: 0,
        will_make: Default::default(),
        rows,
        shared,
        places,
    };
    reading.count();
    Ok((reading, grid, layout))
}

/// `[{"name": "SW-1"}]` or `<table><tr>`: cut at its commas it would make the
/// strangest buildings.
fn is_for_programs(text: &str) -> bool {
    let text = text.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{FEFF}');
    let after = |sign: char| text.strip_prefix(sign).map(str::trim_start);
    after('[').is_some_and(|rest| rest.starts_with(['{', '"']))
        || after('{').is_some_and(|rest| rest.starts_with('"'))
        || after('<').is_some_and(|rest| {
            // What a page or the source of a table begins with. A name may have
            // any other sign in it, and is plain text.
            let tag: String = rest
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '!' | '?'))
                .collect();
            let begins_a_page = matches!(
                tag.to_lowercase().as_str(),
                "!doctype" | "!" | "?xml" | "html" | "head" | "meta" | "body" | "div" | "table"
            );
            begins_a_page && text.contains("</")
        })
}

/// `Switch: SW-1`, `Building: B`, `Ports: 8`, and then the next switch: the
/// words that stand over columns elsewhere stand in front of the lines. Read
/// as a table it would make a building called "Ports".
fn has_a_field_a_line(grid: &Grid) -> bool {
    if grid.columns != 2 || grid.lines.len() < 3 {
        return false;
    }
    let mut fields: HashMap<String, u32> = HashMap::new();
    for line in &grid.lines {
        let (Some(field), value) = (line.cell(0), line.cell(1)) else {
            return false;
        };
        // "Switch 1" is which, and not what.
        let is_field = !field.contains(char::is_numeric)
            && could_be_a_heading(field)
            && super::lexicon::senses(field).sure;
        let is_value = value
            .is_none_or(|value| !could_be_a_heading(value) || !super::lexicon::senses(value).sure);
        if !is_field || !is_value {
            return false;
        }
        *fields.entry(crate::ident::fold(field).key).or_default() += 1;
    }
    fields.len() >= 2
}

/// Whether its lines are places that stand in one another.
fn is_outline(about: About, grid: &Grid, layout: &Layout) -> bool {
    about == About::Places
        && outline::is_single(grid, layout)
        && (layout.header.is_none() || layout.rows.iter().any(|(at, _)| grid.lines[*at].indent > 0))
}

/// The rows of a list that are not written, as a table to go on with in a
/// spreadsheet: as they came, with what is open beside each. Nothing that
/// reads like a secret is in it; that stands in the list it came from.
///
/// `open`: those rows, and what is open in each ([`Reading::open`]).
pub fn rest_as_csv(
    text: &str,
    choices: &Choices,
    around: &Around<'_>,
    open: &BTreeMap<u32, String>,
) -> Result<String, String> {
    let (reading, grid, layout) = read_all(text, choices, around)?;
    let sections: HashMap<usize, &str> = layout
        .rows
        .iter()
        .filter_map(|(line, section)| Some((*line, layout.sections[(*section)?].text.as_str())))
        .collect();
    let at: HashMap<u32, usize> = grid
        .lines
        .iter()
        .enumerate()
        .map(|(at, line)| (line.n, at))
        .collect();
    // A few lines of a tree say nothing without those they stand in.
    let ways = if is_outline(reading.about, &grid, &layout) {
        ways_down(&grid, &layout)
    } else {
        HashMap::new()
    };
    let mut headings: Vec<String> = (0..grid.columns)
        .map(|column| {
            reading
                .columns
                .get(column)
                .and_then(|column| column.heading.clone())
                .unwrap_or_else(|| format!("Column {}", column + 1))
        })
        .collect();
    if !sections.is_empty() {
        headings.push("Place".into());
    }
    if !ways.is_empty() {
        headings = vec!["Place".into()];
    }
    headings.push("What is open".into());
    let mut out = csv_row(&headings);
    for row in &reading.rows {
        let (Some(why), Some(line)) = (open.get(&row.n), at.get(&row.n).copied()) else {
            continue;
        };
        let mut cells: Vec<String> = (0..grid.columns)
            .map(|column| {
                let of_column = || {
                    row.cells
                        .iter()
                        .filter(|cell| cell.column as usize == column)
                };
                if of_column().any(|cell| cell.held) {
                    return String::new();
                }
                // "As above" says nothing once the row above is gone.
                let above = of_column()
                    .find(|cell| cell.from == Some(super::types::FromElsewhere::Above))
                    .and_then(|cell| cell.means.clone());
                above
                    .unwrap_or_else(|| grid.lines[line].cell(column).unwrap_or_default().to_owned())
            })
            .collect();
        if !sections.is_empty() {
            cells.push(sections.get(&line).copied().unwrap_or_default().to_owned());
        }
        if let Some(way) = ways.get(&line) {
            let is_held = row.cells.iter().any(|cell| cell.held);
            cells = vec![if is_held { String::new() } else { way.clone() }];
        }
        cells.push(why.clone());
        out.push_str(&csv_row(&cells));
    }
    Ok(out)
}

/// The lines of a tree, each with what it stands in: `Building A / Floor 1`.
fn ways_down(grid: &Grid, layout: &Layout) -> HashMap<usize, String> {
    let mut open: Vec<(u32, String)> = Vec::new();
    layout
        .rows
        .iter()
        .zip(outlined(grid, layout))
        .map(|((line, _), entry)| {
            open.retain(|(depth, _)| *depth < entry.depth);
            let text = if looks_like_a_secret(&entry.text).is_some() {
                String::new()
            } else {
                entry.text
            };
            open.push((entry.depth, text));
            let way: Vec<&str> = open.iter().map(|(_, text)| text.as_str()).collect();
            (*line, way.join(" / "))
        })
        .collect()
}

/// What a column was taken as, for the next list with the same headings. Only
/// what a person said, never what was guessed.
pub fn signature(text: &str, choices: &Choices, around: &Around<'_>) -> Option<Signature> {
    let grid = Grid::of(text, choices.separator).ok()?;
    let near = Near::of(around.records);
    let layout = Layout::of(&grid, &near, choices.header);
    let header = layout.header.as_ref()?;
    // Somebody can say that a row with a password in it has the headings; what
    // is remembered is no place for that.
    let key = |cell: &str| {
        let is_secret =
            super::profile::is_like_a_password(cell) || looks_like_a_secret(cell).is_some();
        if is_secret {
            return String::new();
        }
        crate::ident::fold(&super::cell::one_line(cell)).key
    };
    Some(Signature {
        whole: header
            .whole
            .iter()
            .map(|cell| key(cell))
            .collect::<Vec<_>>()
            .join("|"),
        headings: header.whole.iter().map(|cell| key(cell)).collect(),
    })
}

/// The headings of a table as they are remembered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    pub whole: String,
    pub headings: Vec<String>,
}

/// `SW-B1 42, SW-B2 41, Panel A 40`: a row for each, whatever parts them.
fn by_commas(text: &str) -> Result<Grid, String> {
    let mut grid = Grid::of(text, Some(Separator::Line))?;
    let mut lines = Vec::new();
    for line in &grid.lines {
        for part in line
            .cells
            .iter()
            .flat_map(|cell| cell.split([',', ';', '\t']))
        {
            let part = part.trim();
            if !part.is_empty() {
                lines.push(Line {
                    n: count(lines.len() + 1),
                    indent: 0,
                    cells: vec![part.to_owned()],
                });
            }
        }
    }
    grid.lines = lines;
    grid.columns = 1;
    Ok(grid)
}

/// Put in what a person corrected, as if it had stood there.
fn correct(grid: &mut Grid, choices: &Choices) -> HashSet<(u32, usize)> {
    let at: HashMap<u32, usize> = grid
        .lines
        .iter()
        .enumerate()
        .map(|(at, line)| (line.n, at))
        .collect();
    let mut corrected = HashSet::new();
    for cell in &choices.cells {
        let column = cell.column as usize;
        let Some(line) = at.get(&cell.n).map(|at| &mut grid.lines[*at]) else {
            continue;
        };
        if column >= MAX_COLUMNS {
            continue;
        }
        if line.cells.len() <= column {
            line.cells.resize(column + 1, String::new());
        }
        cell.text.trim().clone_into(&mut line.cells[column]);
        grid.columns = grid.columns.max(column + 1);
        corrected.insert((cell.n, column));
    }
    corrected
}

/// `Building B:` and under it the switches that are in it, a line each.
fn sections_in_lines(grid: &Grid, layout: &mut Layout, near: &Near<'_>, is_said: bool) {
    if !outline::is_single(grid, layout) || !is_said && outline::is_one(grid, layout, near) {
        return;
    }
    let entries = outlined(grid, layout);
    let is_place: Vec<bool> = entries
        .iter()
        .map(|entry| is_a_place(near, &entry.text))
        .collect();
    if !is_place.contains(&true) || !is_place.contains(&false) {
        return;
    }
    let mut open: Vec<(u32, String)> = Vec::new();
    let mut rows = Vec::new();
    let mut section = None;
    for (((line, _), entry), is_place) in layout.rows.iter().zip(&entries).zip(is_place) {
        let before = open.len();
        open.retain(|(depth, _)| {
            if is_place {
                *depth < entry.depth
            } else {
                *depth <= entry.depth
            }
        });
        if is_place {
            open.push((entry.depth, entry.text.clone()));
            layout.skipped.push((*line, Skip::Section));
        }
        if is_place || open.len() != before {
            let path: Vec<&str> = open.iter().map(|(_, text)| text.as_str()).collect();
            section = (!path.is_empty()).then(|| {
                let n = grid.lines[*line].n;
                layout.sections.push(Section::of(n, &path.join(" / ")));
                layout.sections.len() - 1
            });
        }
        if !is_place {
            rows.push((*line, section));
        }
    }
    layout.rows = rows;
}

fn outlined(grid: &Grid, layout: &Layout) -> Vec<outline::Entry> {
    let mut entries = entries(layout.rows.iter().map(|(at, _)| &grid.lines[*at]));
    // In a table with one text a row, its column says how deep it is.
    if grid.columns > 1 {
        for ((at, _), entry) in layout.rows.iter().zip(&mut entries) {
            let column = grid.lines[*at].filled().next().map_or(0, |(at, _)| at);
            entry.depth = count(column);
        }
    }
    outline::by_what_is_in_it(&mut entries);
    entries
}

/// A line that is read as one, without columns.
fn whole_line(line: &Line, is_left: bool) -> Work {
    let text = line.cells.join(" ");
    let text = without_bullet(text.trim()).trim();
    let mut work = Work {
        n: if is_left { 0 } else { line.n },
        cells: vec![ReadCell {
            text: Some(shown(text)),
            ..ReadCell::default()
        }],
        ..Work::default()
    };
    if let Some(what) = looks_like_a_secret(text) {
        work.cells[0].text = None;
        work.cells[0].held = true;
        work.stop(
            Code::WrongValue,
            format!("It reads like {what}. Write that into the vault, and not into this line."),
        );
        return work;
    }
    work.items.push(Item {
        cell: 0,
        column: 0,
        role: Plain::Name.into(),
        text: text.to_owned(),
    });
    work
}

fn needs_rows<'o>(
    ops: impl Iterator<Item = &'o Op>,
    makes: &HashMap<String, u32>,
    own: u32,
) -> Vec<u32> {
    let mut rows: Vec<u32> = ops
        .flat_map(names_in)
        .filter_map(|tmp| makes.get(&tmp).copied())
        .filter(|n| *n != own)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

/// A row that names what another one makes waits with it, and is stopped
/// where that one is.
fn hang_together(rows: &mut [ReadRow], makes: &HashMap<String, u32>) {
    // Whom a row takes along, so that a long chain is gone through once and
    // not once for each of its rows.
    let mut hang_on: HashMap<u32, Vec<usize>> = HashMap::new();
    for (at, row) in rows.iter().enumerate() {
        for n in &row.rows {
            hang_on.entry(*n).or_default().push(at);
        }
    }
    let mut status: HashMap<u32, RowStatus> = rows.iter().map(|row| (row.n, row.status)).collect();
    let is_missing_row = |status: &HashMap<u32, RowStatus>, n: &u32| {
        status.get(n).is_none_or(|status| !status.writes())
    };
    let mut open: VecDeque<usize> = (0..rows.len()).collect();
    while let Some(at) = open.pop_front() {
        let row = &mut rows[at];
        if !row.status.writes() {
            continue;
        }
        let missing: Vec<u32> = row
            .rows
            .iter()
            .copied()
            .filter(|n| is_missing_row(&status, n))
            .collect();
        let Some(first) = missing.first().copied() else {
            continue;
        };
        if let Some(waits) = missing
            .iter()
            .find(|n| status.get(n) == Some(&RowStatus::Ask))
        {
            row.status = RowStatus::Ask;
            row.say = format!("Waits for row {waits}");
            row.writes_nothing();
        } else {
            let is_missing = |op: &Op| {
                needs_rows(std::iter::once(op), makes, row.n)
                    .iter()
                    .any(|n| missing.contains(n))
            };
            let stays = !row.ops.is_empty() && !row.ops.iter().any(is_missing);
            let why = format!("Row {first} is not written, and this one needs it.");
            if stays {
                // The thing is written; only what hangs on the other is not.
                row.after.retain(|op| !is_missing(op));
                row.rows = needs_rows(row.ops.iter().chain(&row.after), makes, row.n);
                row.say = format!("{}, without its cable: row {first} is not written", row.say);
                continue;
            }
            row.status = RowStatus::Stopped;
            row.say.clone_from(&why);
            row.problems.push(Problem::new(Code::NotFound, why));
            row.writes_nothing();
        }
        status.insert(row.n, row.status);
        open.extend(hang_on.get(&row.n).into_iter().flatten());
    }
}

impl ReadRow {
    pub(super) fn writes_nothing(&mut self) {
        self.ops.clear();
        self.after.clear();
        self.needs.clear();
        self.held.clear();
        self.rows.clear();
    }
}
