//! What each row of a table is: headings, a title, a total, the name of what
//! follows, or something to be written.

use crate::ident::{Names, RefKind, fold};
use crate::model::PlaceKind;
use crate::rules::looks_like_a_secret;

use super::cell::{Mac, Says, macs, says};
use super::grid::{Grid, Line, Separator};
use super::lexicon::{self, place_name};

/// The headings, in one row or in two.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Header {
    pub n: u32,
    /// By column, as they stand there.
    pub cells: Vec<String>,
    /// With what stands above them over several columns: *Uplink* over
    /// *Switch* and *Port*.
    pub whole: Vec<String>,
}

/// A row that names what the rows below are in: `Building B`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Section {
    pub n: u32,
    /// Nothing where [`Section::secret`] says something.
    pub text: String,
    /// What the line reads like besides, `Building B PIN 4711`: then it is
    /// not taken as a name, and the rows below it are not written.
    pub secret: Option<&'static str>,
}

impl Section {
    pub fn of(n: u32, text: &str) -> Section {
        let secret = looks_like_a_secret(text);
        Section {
            n,
            text: if secret.is_some() {
                String::new()
            } else {
                text.to_owned()
            },
            secret,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Skip {
    Title,
    Headings,
    Total,
    Foot,
    Section,
}

impl Skip {
    pub fn why(self) -> &'static str {
        match self {
            Skip::Title => "Stands above the list",
            Skip::Headings => "The headings",
            Skip::Total => "A total, and no row of the list",
            Skip::Foot => "Stands below the list",
            Skip::Section => "Says where the rows below are",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    pub header: Option<Header>,
    /// What stands above the table.
    pub titles: Vec<String>,
    /// The rows to be written, and the [`Section`] they are in.
    pub rows: Vec<(usize, Option<usize>)>,
    pub sections: Vec<Section>,
    /// Lines that are no such row, and why.
    pub skipped: Vec<(usize, Skip)>,
}

/// The headings stand in one of the first rows, or nowhere.
const LOOKED_AT: usize = 15;

impl Layout {
    /// `header`: the number of the row somebody said, 0 for none.
    pub fn of(grid: &Grid, names: &dyn Names, header: Option<u32>) -> Layout {
        let lines = &grid.lines;
        let mut layout = Layout::default();
        let at = match header {
            Some(0) => None,
            Some(n) => lines.iter().position(|line| line.n == n),
            None => find_header(grid),
        };
        let mut first = 0;
        if let Some(at) = at {
            let mut cells = lines[at].cells.clone();
            // A column without a heading of its own can have one above it.
            cells.resize(grid.columns, String::new());
            let mut header = Header {
                n: lines[at].n,
                whole: cells.clone(),
                cells,
            };
            let groups = (at > 0 && header.n == lines[at - 1].n + 1)
                .then(|| groups(&lines[at - 1], &header.cells))
                .flatten();
            if let Some(groups) = &groups {
                for (cell, group) in header.whole.iter_mut().zip(groups) {
                    if let Some(group) = group {
                        *cell = format!("{group} {cell}").trim().to_owned();
                    }
                }
            }
            header.whole.iter_mut().for_each(without_a_value);
            for (i, line) in lines[..at].iter().enumerate() {
                if groups.is_some() && i + 1 == at {
                    layout.skipped.push((i, Skip::Headings));
                } else {
                    layout.titles.push(joined(line));
                    layout.skipped.push((i, Skip::Title));
                }
            }
            layout.skipped.push((at, Skip::Headings));
            layout.header = Some(header);
            first = at + 1;
        } else if header.is_none() {
            // A line of its own above a table without headings.
            first = lone_titles(grid, names);
            for (i, line) in lines[..first].iter().enumerate() {
                layout.titles.push(joined(line));
                layout.skipped.push((i, Skip::Title));
            }
        }
        layout.take_rows(grid, names, first);
        layout
    }

    fn take_rows(&mut self, grid: &Grid, names: &dyn Names, first: usize) {
        let lines = &grid.lines;
        let is_table = grid.columns > 1 && grid.separator != Separator::Line;
        let key = |line: &Line| -> Vec<String> {
            let mut key: Vec<String> = line.cells.iter().map(|cell| fold(cell).key).collect();
            key.resize(grid.columns, String::new());
            key
        };
        let headings = self.header.as_ref().map(|header| {
            header
                .cells
                .iter()
                .map(|cell| fold(cell).key)
                .collect::<Vec<_>>()
        });
        // Behind the last row that is as wide as a table, single lines are
        // remarks of whoever made it.
        let last_wide = lines
            .iter()
            .rposition(|line| line.filled().count() > 1)
            .unwrap_or(0);
        // A building alone in the column where every row has its building is
        // a row that says too little, and no heading for those below.
        let has_places: Vec<bool> = (0..grid.columns)
            .map(|column| {
                let cells = || {
                    lines[first..]
                        .iter()
                        .filter(|line| line.filled().count() > 1)
                        .filter_map(|line| line.cell(column))
                        .take(50)
                };
                let places = cells().filter(|cell| is_a_place(names, cell)).count();
                places > 0 && places * 2 >= cells().count()
            })
            .collect();
        // Where the building is merged over its switches, a switch stands alone
        // in its row, and the last one is as little a remark as the others.
        let is_usual: Vec<bool> = (0..grid.columns)
            .map(|column| {
                let wide = || {
                    lines[first..]
                        .iter()
                        .filter(|line| line.filled().count() > 1)
                };
                let filled = wide().filter(|line| line.cell(column).is_some()).count();
                filled > 0 && filled * 10 >= wide().count() * 8
            })
            .collect();
        let mut stood_alone = vec![false; grid.columns];
        let mut section = None;
        if !has_places.contains(&true)
            && let Some(above) = self.place_above(lines, names, first)
        {
            for (at, skip) in &mut self.skipped {
                if lines[*at].n == above.n {
                    if *skip == Skip::Title {
                        self.titles.pop();
                    }
                    *skip = Skip::Section;
                }
            }
            self.sections.push(above);
            section = Some(0);
        }
        for (i, line) in lines.iter().enumerate().skip(first) {
            if headings
                .as_ref()
                .is_some_and(|headings| key(line) == *headings)
            {
                self.skipped.push((i, Skip::Headings));
                continue;
            }
            if is_table && is_total(line) {
                self.skipped.push((i, Skip::Total));
                continue;
            }
            let mut filled = line.filled();
            let alone = filled.next().filter(|_| filled.next().is_none());
            if let Some((column, text)) = alone.filter(|_| is_table) {
                if is_a_place(names, text) && !(column > 0 && has_places[column]) {
                    let text = text.trim_end_matches(':').trim_end();
                    self.sections.push(Section::of(line.n, text));
                    section = Some(self.sections.len() - 1);
                    self.skipped.push((i, Skip::Section));
                    continue;
                }
                let is_sentence = text.split_whitespace().count() >= 4;
                let is_a_remark = is_sentence || !is_usual[column] || text.starts_with('*');
                let is_like_others = column > 0 && stood_alone[column];
                if i > last_wide && !is_like_others && is_a_remark {
                    self.skipped.push((i, Skip::Foot));
                    continue;
                }
                stood_alone[column] = true;
            }
            self.rows.push((i, section));
        }
        self.rows_after_all(grid);
    }

    /// `Building B` right above the headings is where the rows below them are,
    /// where no column says it: one table a building, the next with the same
    /// headings again. `Campus switches` is a title and no name of a place.
    fn place_above(&self, lines: &[Line], names: &dyn Names, first: usize) -> Option<Section> {
        let header = self.header.as_ref()?;
        let line = &lines[first.checked_sub(2)?];
        let says_where = header.whole.iter().any(|heading| {
            let senses = lexicon::senses(heading);
            senses.place().is_some() || senses.has(lexicon::Sense::AnyPlace)
        });
        let mut filled = line.filled();
        let (Some((_, text)), None) = (filled.next(), filled.next()) else {
            return None;
        };
        let text = text.trim_end_matches(':').trim_end();
        let is_known = fold(text)
            .keys()
            .any(|key| names.called(key).iter().any(|it| it.of.is(RefKind::Place)));
        // `Building B PIN 4711` says where as well, and a person has to part
        // the two.
        let says_which = place_name(text).is_some_and(|name| {
            super::profile::is_bare(&name.core) && is_a_place(names, text)
                || looks_like_a_secret(text).is_some()
        });
        (!says_where && (is_known || says_which)).then(|| Section::of(line.n, text))
    }

    /// The first lines of a list that says behind each name in which building
    /// it is: what it is about, and neither a switch called *Switches* nor a
    /// place all those buildings are in. A site there is stays one.
    pub fn are_titles(&mut self, grid: &Grid, names: &dyn Names, count: usize) {
        let is_a_site = |text: &str| {
            let text = fold(text.trim_end_matches(':'));
            text.keys().flat_map(|key| names.called(key)).any(|known| {
                let row = names.row(&known.of);
                row.and_then(|row| row.place().map(|place| place.kind)) == Some(PlaceKind::Site)
            })
        };
        for (at, line) in grid.lines.iter().enumerate().take(count) {
            let mut filled = line.filled();
            let (Some((_, text)), None) = (filled.next(), filled.next()) else {
                continue;
            };
            let is_settled = |(row, skip): &(usize, Skip)| {
                *row == at && matches!(skip, Skip::Title | Skip::Headings)
            };
            if is_a_site(text) || self.skipped.iter().any(is_settled) {
                continue;
            }
            self.rows.retain(|(row, _)| *row != at);
            self.skipped.retain(|(row, _)| *row != at);
            self.skipped.push((at, Skip::Title));
            self.titles.push(joined(line));
            for (_, section) in &mut self.rows {
                section.take_if(|section| self.sections[*section].n == line.n);
            }
        }
    }

    /// A building that stands where buildings stand, with no row below it, is
    /// no heading: somebody forgot the rest of that row.
    fn rows_after_all(&mut self, grid: &Grid) {
        let Self {
            rows,
            sections,
            skipped,
            ..
        } = self;
        skipped.retain(|(at, skip)| {
            let line = &grid.lines[*at];
            let is_first = line.cell(0).is_some();
            let has_rows = || {
                sections
                    .iter()
                    .position(|section| section.n == line.n)
                    .is_some_and(|own| rows.iter().any(|(_, section)| *section == Some(own)))
            };
            if *skip != Skip::Section || is_first || has_rows() {
                return true;
            }
            let after = rows.partition_point(|(row, _)| row < at);
            rows.insert(after, (*at, None));
            false
        });
    }
}

/// `Password: 4711` over a column: the heading is shown and remembered, and
/// what follows it must be neither.
fn without_a_value(heading: &mut String) {
    if looks_like_a_secret(heading).is_none() {
        return;
    }
    let word = heading.split([':', '=']).next().unwrap_or_default().trim();
    *heading = if looks_like_a_secret(word).is_none() {
        word.to_owned()
    } else {
        String::new()
    };
}

fn joined(line: &Line) -> String {
    line.filled()
        .map(|(_, cell)| super::cell::one_line(cell))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A line that names a place and nothing else. A name that a thing has too is
/// that thing's.
pub(super) fn is_a_place(names: &dyn Names, text: &str) -> bool {
    let text = text.trim_end_matches(':').trim();
    if text.is_empty() || text.chars().count() > 80 {
        return false;
    }
    let key = fold(text);
    let known: Vec<RefKind> = key
        .keys()
        .flat_map(|key| names.called(key))
        .map(|known| known.of.kind())
        .collect();
    if known.contains(&RefKind::Gear) {
        return false;
    }
    if known.contains(&RefKind::Place) {
        return true;
    }
    // `Building B - 12 switches` is one; a sentence that has the word is not,
    // and `CAM-7 in Building A` is about the camera.
    place_name(text).is_some()
        && text.split_whitespace().count() <= 5
        && !is_a_thing_in_a_place(names, text)
}

/// `CAM-7 in Building A`, `SW-1 Building B`: about the thing.
pub(super) fn is_a_thing_in_a_place(names: &dyn Names, text: &str) -> bool {
    let is_there = |name: &str| {
        let has = |key: &str| names.called(key).iter().any(|it| it.of.is(RefKind::Gear));
        fold(name).keys().any(has)
    };
    super::line::sentence(text, |rest| place_name(rest).is_some(), is_there)
        .is_some_and(|(name, _)| place_name(&name).is_none())
}

const TOTALS: &str = "total totals grandtotal subtotal sum summe gesamt gesamtsumme insgesamt \
                      zwischensumme totale somme suma المجموع الاجمالي اجمالي";

fn is_total(line: &Line) -> bool {
    let mut filled = line.filled();
    let Some((_, first)) = filled.next() else {
        return false;
    };
    // `Total: 38`, or the word and then nothing but numbers.
    let word = first
        .split(|ch: char| !ch.is_alphabetic())
        .find(|word| !word.is_empty())
        .map(|word| fold(word).key)
        .unwrap_or_default();
    let starts = TOTALS.split_whitespace().any(|total| total == word);
    let numbers_only = |text: &str| {
        text.chars()
            .all(|ch| ch.is_numeric() || matches!(ch, '.' | ',' | ' ' | ':' | '='))
    };
    // `SUM-1` and `Total2` are names: nobody writes a total without a gap.
    let is_called_so = first.split_whitespace().next().is_some_and(|word| {
        word.trim_end_matches([':', '='])
            .contains(|ch: char| ch.is_numeric())
            && !word.contains([':', '='])
    });
    starts
        && !is_called_so
        && first
            .split_whitespace()
            .skip(1)
            .all(|word| numbers_only(word) || word.chars().count() <= 8)
        && filled.all(|(_, cell)| numbers_only(cell))
}

/// Whether a cell could be the heading of a column at all.
pub(super) fn could_be_a_heading(cell: &str) -> bool {
    let letters = cell.chars().filter(|ch| ch.is_alphabetic()).count();
    let digits = cell.chars().filter(|ch| ch.is_numeric()).count();
    if letters == 0 && cell != "#" || cell.chars().count() > 60 {
        return false;
    }
    // `IPv4`, `Name 2`, but not `SW-B2` or `10.0.0.1`.
    let is_word_and_number = cell
        .rsplit_once(' ')
        .is_some_and(|(_, last)| last.chars().all(char::is_numeric));
    if digits > 0 && !(digits == 1 && (is_word_and_number || letters >= 3 && !cell.contains('-'))) {
        return false;
    }
    if says(cell) != Says::Something || macs(cell) != Mac::No {
        return false;
    }
    // `Building B` is a building; `Building name` is a heading. What ends in a
    // building, `SW-CORE Building B`, is one of the rows.
    let is_which = |text: &str| {
        place_name(text).is_some_and(|name| {
            name.core.chars().count() == 1 || name.core.chars().any(|ch| ch.is_ascii_digit())
        })
    };
    !cell
        .char_indices()
        .filter(|(at, ch)| *at == 0 || ch.is_whitespace())
        .any(|(at, _)| is_which(cell[at..].trim_start()))
}

/// The rows with the headings of two tables, one below the other, that have
/// not the same: the first would be taken for a title, or the second for more
/// rows of the first.
pub(super) fn two_tables(grid: &Grid) -> Option<(u32, u32)> {
    let lines = &grid.lines;
    let mut first: Option<&Line> = None;
    let mut has_rows = false;
    for (at, line) in lines.iter().enumerate() {
        let width = line.filled().count();
        if width < 2 {
            continue;
        }
        let is_header = at + 1 < lines.len()
            && line
                .filled()
                .all(|(_, cell)| could_be_a_heading(cell) && lexicon::senses(cell).sure);
        // A new table begins behind a gap, or below its own title.
        let begins = at
            .checked_sub(1)
            .map(|above| &lines[above])
            .is_none_or(|above| above.n + 1 < line.n || above.filled().count() == 1);
        match first {
            _ if !is_header => has_rows = first.is_some(),
            None => first = Some(line),
            Some(first) if has_rows && begins && !are_the_same(first, line) => {
                return Some((first.n, line.n));
            }
            Some(_) => {}
        }
    }
    None
}

/// `Building A`, `Building B`, `Building C` beside each other, and below each
/// what is in it.
pub(super) fn has_a_column_a_place(grid: &Grid) -> bool {
    let is_named = |cell: &str| place_name(cell).is_some_and(|name| !name.core.is_empty());
    let Some((first, rest)) = grid.lines.split_first() else {
        return false;
    };
    let below = || rest.iter().flat_map(Line::filled);
    let places = below().filter(|(_, cell)| is_named(cell)).count();
    first.filled().count() >= 2
        && first.filled().all(|(_, cell)| is_named(cell))
        && places * 5 <= below().count()
        && first
            .filled()
            .all(|(column, _)| rest.iter().any(|line| line.cell(column).is_some()))
}

fn find_header(grid: &Grid) -> Option<usize> {
    let lines = &grid.lines;
    let mut best: Option<(usize, usize)> = None;
    for (at, line) in lines.iter().take(LOOKED_AT).enumerate() {
        let filled: Vec<(usize, &str)> = line.filled().collect();
        if filled.is_empty() || at + 1 >= lines.len() {
            continue;
        }
        let possible = filled
            .iter()
            .filter(|(_, cell)| could_be_a_heading(cell))
            .count();
        // One cell that can be no heading may be a slip; two are data.
        if possible + 1 < filled.len() || possible * 3 < filled.len() * 2 {
            continue;
        }
        let known = filled
            .iter()
            .filter(|(_, cell)| could_be_a_heading(cell) && lexicon::senses(cell).sure)
            .count();
        let unlike = filled
            .iter()
            .filter(|(column, cell)| unlike_what_follows(lines, at, *column, cell))
            .count();
        let is_one = if filled.len() == 1 {
            // `Campus` with its buildings further in is the first of them, and
            // no word over them.
            let holds_the_next = lines[at + 1].indent > line.indent;
            grid.columns == 1 && known == 1 && unlike == 1 && !holds_the_next
        } else {
            known >= 2 && known * 2 >= filled.len()
                || known >= 1 && known + unlike >= 3
                || known >= 1 && unlike >= 1 && filled.len() <= 3
        };
        let is_better = best.is_none_or(|(before, score)| {
            // The same headings over the next block of rows are no better ones.
            known * 2 + unlike > score && !are_the_same(&lines[before], line)
        });
        if is_one && is_better {
            best = Some((at, known * 2 + unlike));
        }
    }
    best.map(|(at, _)| at)
}

fn are_the_same(one: &Line, other: &Line) -> bool {
    one.cells.len() == other.cells.len()
        && one
            .cells
            .iter()
            .zip(&other.cells)
            .all(|(one, other)| fold(one).key == fold(other).key)
}

/// Whether the cells below have digits where this one has none.
fn unlike_what_follows(lines: &[Line], at: usize, column: usize, cell: &str) -> bool {
    let has_digit = |text: &str| text.chars().any(|ch| ch.is_numeric());
    if has_digit(cell) {
        return false;
    }
    let below: Vec<&str> = lines[at + 1..]
        .iter()
        .filter_map(|line| line.cell(column))
        .take(20)
        .collect();
    let with = below.iter().filter(|cell| has_digit(cell)).count();
    !below.is_empty() && with * 10 >= below.len() * 7
}

/// What stands above headings over several columns, spread over them.
fn groups(above: &Line, headings: &[String]) -> Option<Vec<Option<String>>> {
    let filled: Vec<(usize, &str)> = above.filled().collect();
    let known = |cell: &str| could_be_a_heading(cell) && lexicon::senses(cell).sure;
    let headings_filled = headings.iter().filter(|cell| !cell.is_empty()).count();
    // A title stands above the first column, alone.
    let is_group = filled
        .iter()
        .any(|(column, cell)| *column > 0 && known(cell))
        && filled.iter().all(|(_, cell)| could_be_a_heading(cell))
        && filled.len() < headings_filled.max(2);
    if !is_group {
        return None;
    }
    let mut last: Option<String> = None;
    Some(
        (0..headings.len())
            .map(|column| {
                if let Some(cell) = above.cell(column) {
                    last = known(cell).then(|| cell.to_owned());
                }
                last.clone()
            })
            .collect(),
    )
}

/// How many lines at the top of a table without headings are titles: one
/// cell where the others have several, and no place, for that would be where
/// the rows below are.
fn lone_titles(grid: &Grid, names: &dyn Names) -> usize {
    if grid.columns < 2 {
        return 0;
    }
    let wide = grid
        .lines
        .iter()
        .filter(|line| line.filled().count() > 1)
        .count();
    if wide * 2 < grid.lines.len() {
        return 0;
    }
    grid.lines
        .iter()
        .take(5)
        .take_while(|line| {
            let mut filled = line.filled();
            match (filled.next(), filled.next()) {
                (Some((_, text)), None) => {
                    !is_a_place(names, text) && text.split_whitespace().count() >= 2
                }
                _ => false,
            }
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Handful;
    use pretty_assertions::assert_eq;

    fn seen(text: &str) -> String {
        let few = Handful::new();
        let grid = Grid::of(text, None).unwrap();
        let layout = Layout::of(&grid, &few, None);
        let n = |at: usize| grid.lines[at].n;
        let mut out = Vec::new();
        if let Some(header) = &layout.header {
            out.push(format!("header {}: {}", header.n, header.whole.join("|")));
        }
        out.extend(layout.titles.iter().map(|title| format!("title {title}")));
        out.extend(layout.sections.iter().map(|section| {
            let rows: Vec<String> = layout
                .rows
                .iter()
                .filter(|(_, at)| at.is_some_and(|at| layout.sections[at] == *section))
                .map(|(at, _)| n(*at).to_string())
                .collect();
            format!("{}: {}", section.text, rows.join(","))
        }));
        out.push(format!("{} rows", layout.rows.len()));
        out.extend(
            layout
                .skipped
                .iter()
                .filter(|(_, why)| matches!(why, Skip::Total | Skip::Foot))
                .map(|(at, why)| format!("{} {why:?}", n(*at))),
        );
        out.join("\n")
    }

    #[test]
    fn the_headings_are_found_where_they_stand() {
        assert_eq!(
            seen("Name;Building\nSW-1;B\nSW-2;C"),
            "header 1: Name|Building\n2 rows"
        );
        assert_eq!(
            seen("Switch list 2024;;\n;;\nHostname;Standort;Bemerkung\nSW-1;B;x\nSW-2;C;"),
            "header 3: Hostname|Standort|Bemerkung\ntitle Switch list 2024\n2 rows"
        );
        assert_eq!(seen("SW-1;Building B\nSW-2;Building C"), "2 rows");
        assert_eq!(
            seen("Building B;Floor 2;Room 204\nBuilding B;Floor 2;Room 205"),
            "2 rows",
            "places are no headings"
        );
        assert_eq!(seen("Switch\nSW-1\nSW-2"), "header 1: Switch\n2 rows");
        assert!(
            !seen("Campus\n  Building 1\n  Building 2").contains("header"),
            "what has others in it is no heading"
        );
        assert_eq!(seen("SW-1\nSW-2"), "2 rows");
        assert_eq!(
            seen("Name;Xyzzy\nSW-1;4\nSW-2;5"),
            "header 1: Name|Xyzzy\n2 rows"
        );
    }

    #[test]
    fn a_heading_over_several_columns_belongs_to_each() {
        assert_eq!(
            seen(
                ";Uplink;;Location;\nName;Switch;Port;Building;Room\nSW-1;SW-0;5;B;204\n\
                 SW-2;SW-0;6;B;205"
            ),
            "header 2: Name|Uplink Switch|Uplink Port|Location Building|Location Room\n2 rows"
        );
    }

    #[test]
    fn totals_remarks_and_headings_again_are_no_rows() {
        assert_eq!(
            seen(
                "Name;Ports\nSW-1;8\nName;Ports\nSW-2;16\nTotal;24\nPlease tell Bob about \
                 changes;"
            ),
            "header 1: Name|Ports\n2 rows\n5 Total\n6 Foot"
        );
        assert_eq!(
            seen("Name;Ports\nSUM-1;8\nTotal-2;8\nTotal: 2;16"),
            "header 1: Name|Ports\n2 rows\n4 Total",
            "a switch may be called so"
        );
    }

    #[test]
    fn a_line_with_a_place_is_where_the_next_ones_are() {
        assert_eq!(
            seen("Name;Ports\nBuilding B;\nSW-1;8\nSW-2;8\nBuilding C:;\nSW-3;8"),
            "header 1: Name|Ports\nBuilding B: 3,4\nBuilding C: 6\n3 rows"
        );
    }

    #[test]
    fn a_title_above_a_table_without_headings_is_one() {
        assert_eq!(
            seen("Our switches in summer\nSW-1;Building B\nSW-2;Building C\nSW-3;Building C"),
            "title Our switches in summer\n3 rows"
        );
    }
}
