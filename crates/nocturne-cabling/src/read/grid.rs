//! A text cut into rows and cells, whatever stands between them.

use serde::{Deserialize, Serialize};

/// The longest text that is read at once.
pub const MAX_BYTES: usize = 12 * 1024 * 1024;
/// More rows than this cannot be written in one step, so they are not shown
/// as if they could.
pub const MAX_ROWS: usize = crate::op::MAX_OPS;
pub const MAX_COLUMNS: usize = 200;

/// A quoted cell that goes on for longer than this was never meant as one:
/// somebody typed one quotation mark, as in `5" rack`.
const LINES_IN_A_CELL: usize = 100;
const BYTES_IN_A_CELL: usize = 100_000;

/// What stands between two cells of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Separator {
    Tab,
    Semicolon,
    Comma,
    Pipe,
    /// Two spaces or more: a table for the eye.
    Spaces,
    /// `SW-B2 -> Building B`
    Arrow,
    /// `SW-B2: Building B`
    Colon,
    /// `SW-B2 = Building B`
    Equals,
    /// `SW-B2 - Building B`
    Dash,
    /// Nothing: a row is one cell, and how far it stands from the edge may say
    /// what it belongs to.
    Line,
}

impl Separator {
    const ONE_LETTER: [(Separator, char); 4] = [
        (Separator::Tab, '\t'),
        (Separator::Semicolon, ';'),
        (Separator::Pipe, '|'),
        (Separator::Comma, ','),
    ];

    fn letter(self) -> Option<char> {
        Separator::ONE_LETTER
            .iter()
            .find(|(separator, _)| *separator == self)
            .map(|(_, letter)| *letter)
    }
}

/// One row with something in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// Its number as a spreadsheet counts: the title, the headings and the
    /// empty rows have one too.
    pub n: u32,
    /// How far from the edge it begins.
    pub indent: u32,
    pub cells: Vec<String>,
}

impl Line {
    /// The cell of a column, where something is in it.
    pub fn cell(&self, column: usize) -> Option<&str> {
        self.cells
            .get(column)
            .map(String::as_str)
            .filter(|cell| !cell.is_empty())
    }

    pub fn filled(&self) -> impl Iterator<Item = (usize, &str)> {
        self.cells
            .iter()
            .enumerate()
            .map(|(at, cell)| (at, cell.as_str()))
            .filter(|(_, cell)| !cell.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub separator: Separator,
    /// Without the empty ones, which still count in [`Line::n`].
    pub lines: Vec<Line>,
    pub columns: usize,
}

impl Grid {
    /// Cut a text up. `wanted` is a separator somebody chose.
    pub fn of(text: &str, wanted: Option<Separator>) -> Result<Grid, String> {
        if text.len() > MAX_BYTES {
            return Err(format!(
                "This text has {} MB; {} is the most that is read at once.",
                text.len().div_ceil(1024 * 1024),
                MAX_BYTES / (1024 * 1024)
            ));
        }
        let mut text = without_stamps(&plain_lines(text)).replace('\u{2212}', "-");
        if matches!(wanted, None | Some(Separator::Comma)) && parts_with_arabic(&text, '،') {
            text = text.replace('،', ",");
        }
        if matches!(wanted, None | Some(Separator::Semicolon)) && parts_with_arabic(&text, '؛') {
            text = text.replace('؛', ";");
        }
        let (said, text) = said_separator(&text);
        let separator = wanted.or(said).unwrap_or_else(|| guess(text));
        let mut rows = match separator.letter() {
            Some(letter) => Cutter::rows(text, letter),
            None => by_words(text, separator),
        };
        if separator == Separator::Pipe {
            rows.iter_mut().for_each(|(_, cells)| undraw(cells));
        }
        let mut lines: Vec<Line> = Vec::with_capacity(rows.len());
        for (at, (indent, cells)) in rows.into_iter().enumerate() {
            let mut cells: Vec<String> = cells.iter().map(|cell| tidy(cell)).collect();
            while cells.last().is_some_and(String::is_empty) {
                cells.pop();
            }
            if cells.is_empty() {
                continue;
            }
            if lines.len() == MAX_ROWS {
                return Err(format!(
                    "This list has more than {MAX_ROWS} rows, and one step cannot write more. \
                     Send it in parts."
                ));
            }
            lines.push(Line {
                n: u32::try_from(at + 1).unwrap_or(u32::MAX),
                indent,
                cells,
            });
        }
        without_marks(&mut lines, separator);
        let columns = lines.iter().map(|line| line.cells.len()).max().unwrap_or(0);
        if columns > MAX_COLUMNS {
            return Err(format!(
                "This list has {columns} columns; {MAX_COLUMNS} is the most. Is something else \
                 between its cells?"
            ));
        }
        Ok(Grid {
            separator,
            lines,
            columns,
        })
    }
}

/// One kind of line end, and none of the marks a file begins with.
fn plain_lines(text: &str) -> String {
    text.trim_start_matches('\u{FEFF}')
        .replace("\r\n", "\n")
        .replace(['\r', '\u{2028}', '\u{2029}', '\u{85}'], "\n")
        // What a spreadsheet puts for a line break inside a cell.
        .replace(['\u{B}', '\u{C}'], " ")
}

/// `سويتش 1، مبنى 3`: the comma or the semicolon of an Arabic keyboard, where
/// no other parts the cells. In a single remark it stays what it is.
fn parts_with_arabic(text: &str, sign: char) -> bool {
    let lines = || {
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .take(300)
    };
    let with = lines().filter(|line| line.contains(sign)).count();
    with > 0
        && with * 100 >= lines().count() * 60
        && !lines().any(|line| line.contains([',', ';', '\t', '|']))
}

/// `sep=;` on the first line, as spreadsheets write it. They do not count it
/// as a row, so neither do we.
fn said_separator(text: &str) -> (Option<Separator>, &str) {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let first = first.trim_matches(['"', ' ']);
    let letter = first
        .get(..4)
        .filter(|head| head.eq_ignore_ascii_case("sep="))
        .and_then(|_| first[4..].chars().next());
    let separator = letter.and_then(|letter| {
        Separator::ONE_LETTER
            .iter()
            .find(|(_, own)| *own == letter)
            .map(|(separator, _)| *separator)
    });
    match separator {
        Some(separator) => (Some(separator), rest),
        None => (None, text),
    }
}

/// What stands between the cells of most lines.
fn guess(text: &str) -> Separator {
    let sample: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(300)
        .collect();
    let share = |holds: &dyn Fn(&str) -> bool| {
        let count = sample.iter().filter(|line| holds(line)).count();
        count * 100 / sample.len().max(1)
    };
    // A tab in front of a line is how far it stands from the edge, and one
    // behind it an empty cell; only between two texts it parts cells.
    if share(&|line| line.trim().contains('\t')) >= 30 {
        return Separator::Tab;
    }
    for (separator, letter, least) in [
        (Separator::Semicolon, ';', 50),
        (Separator::Pipe, '|', 50),
        (Separator::Comma, ',', 60),
    ] {
        if share(&|line| parts_with(line, letter)) >= least {
            // `Building B: SW-1, SW-2, SW-3`: what is in it stands behind the
            // sign, and the commas are between the switches.
            let holds = |sign| share(&|line| names_what_holds(line, sign, letter)) >= 60;
            return [Separator::Arrow, Separator::Equals, Separator::Colon]
                .into_iter()
                .find(|sign| holds(*sign))
                .unwrap_or(separator);
        }
    }
    for separator in [
        Separator::Spaces,
        Separator::Arrow,
        Separator::Equals,
        Separator::Colon,
        Separator::Dash,
    ] {
        let parts = |line: &str| first_gap(without_bullet(line.trim()), separator).is_some();
        // A short list with what it is about above it. ` - ` stands in names,
        // too, and a tree has its building above its floors.
        let but_the_title = separator != Separator::Dash
            && matches!(sample.as_slice(), [title, rest @ ..]
                if rest.len() >= 2 && !parts(title) && rest.iter().all(|line| parts(line)));
        if share(&parts) >= 80 || but_the_title {
            return separator;
        }
    }
    Separator::Line
}

/// Whether the name of a place and a sign stand before the first letter that
/// parts cells.
fn names_what_holds(line: &str, sign: Separator, letter: char) -> bool {
    let line = without_bullet(line.trim());
    let head = &line[..line.find(letter).unwrap_or(line.len())];
    first_gap(head, sign).is_some_and(|(at, _)| {
        super::lexicon::place_name(&head[..at]).is_some_and(|name| !name.core.is_empty())
    })
}

/// What a chat puts in front of a message when it is copied, who wrote it and
/// when: `[14:22, 01/03/2026] Omar: ` and `01/03/2026, 14:22 - Omar: `.
fn without_stamps(text: &str) -> String {
    if !text.contains("] ") && !text.contains(" - ") {
        return text.to_owned();
    }
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| behind_a_stamp(line).unwrap_or(line))
        .collect();
    lines.join("\n")
}

fn behind_a_stamp(line: &str) -> Option<&str> {
    let begin =
        line.trim_start_matches(|ch: char| ch.is_whitespace() || crate::ident::is_invisible(ch));
    let (stamp, rest) = match begin.strip_prefix('[') {
        Some(inside) => inside.split_once("] ")?,
        None => begin.split_once(" - ")?,
    };
    let digits = |text: &str| text.chars().filter(|ch| ch.is_numeric()).count();
    // A day and a time of day, and nothing else but `PM`.
    let is_a_stamp = stamp.chars().count() <= 30
        && stamp.contains(':')
        && stamp.contains([',', ' ', '،'])
        && stamp.contains(['/', '.', '-'])
        && digits(stamp) >= 6
        && stamp.chars().filter(|ch| ch.is_alphabetic()).count() <= 4;
    if !is_a_stamp {
        return None;
    }
    let (who, said) = rest.split_once(": ")?;
    (who.chars().count() <= 60).then(|| said.trim_start())
}

/// Whether a letter parts cells in this line: outside quotation marks, and
/// not as in `1,5` or `1,3,7`.
fn parts_with(line: &str, letter: char) -> bool {
    let mut quoted = false;
    for (at, ch) in line.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        } else if ch == letter && !quoted {
            let (before, behind) = (&line[..at], &line[at + ch.len_utf8()..]);
            let in_a_number = letter == ','
                && behind.starts_with(|ch: char| ch.is_ascii_digit())
                && ends_in_a_number(before);
            if !in_a_number {
                return true;
            }
        }
    }
    false
}

/// Whether the last word of a text is a number that a comma can go on with:
/// the `1` of `1,5`, the `1-4` of `1-4,7`, the `Gi1/0/1` of `Gi1/0/1,3`. Not
/// the name in `SW-1,204`, nor the address in `10.0.0.5,24`.
fn ends_in_a_number(text: &str) -> bool {
    let word = text
        .rsplit([' ', '\t', ',', ';', '"'])
        .next()
        .unwrap_or_default();
    let number = word.trim_start_matches(|ch: char| ch.is_ascii_alphabetic());
    let is_port = number.len() == word.len() || number.contains('/');
    is_port
        && number.ends_with(|ch: char| ch.is_ascii_digit())
        && number.matches('.').count() < 2
        && number
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '/' | '-' | '.'))
}

/// Where the first gap of a line is, and how long.
fn first_gap(line: &str, separator: Separator) -> Option<(usize, usize)> {
    let words: &[&str] = match separator {
        Separator::Spaces => {
            let at = line.find("  ")?;
            let len = line[at..].len() - line[at..].trim_start_matches(' ').len();
            return Some((at, len));
        }
        Separator::Arrow => &[
            " <-> ", " --> ", " -> ", " => ", " → ", " ⇒ ", " ↔ ", "->", "→",
        ],
        Separator::Equals => &[" = ", "="],
        Separator::Colon => &[": ", ":\t"],
        Separator::Dash => &[" - ", " – ", " — "],
        _ => return None,
    };
    words
        .iter()
        .filter_map(|word| line.find(word).map(|at| (at, word.len())))
        .min_by_key(|(at, len)| (*at, usize::MAX - len))
        .filter(|(at, _)| *at > 0)
}

fn by_words(text: &str, separator: Separator) -> Vec<(u32, Vec<String>)> {
    text.split('\n')
        .map(|line| {
            let indent = indent_of(line);
            let mut rest = line.trim();
            let mut cells = Vec::new();
            while let Some((at, len)) = first_gap(rest, separator) {
                cells.push(rest[..at].to_owned());
                rest = rest[at + len..].trim_start();
                // `a: b: c` is a name and a remark with a colon in it, while a
                // table for the eye has as many gaps as it has columns.
                if !matches!(separator, Separator::Spaces | Separator::Arrow) {
                    break;
                }
            }
            cells.push(rest.to_owned());
            (indent, cells)
        })
        .collect()
}

/// How far a line stands from the edge. A tab counts as four spaces, and so
/// does whatever stands there instead of nothing.
fn indent_of(line: &str) -> u32 {
    let mut indent = 0;
    for ch in line.chars() {
        match ch {
            '\t' => indent += 4,
            _ if ch.is_whitespace() => indent += 1,
            _ => break,
        }
    }
    indent
}

/// Take away what stands before every line and belongs to none: the mark of a
/// list, or 1., 2., 3. down the page.
fn without_marks(lines: &mut [Line], separator: Separator) {
    let marked = lines
        .iter()
        .filter(|line| without_bullet(&line.cells[0]).len() < line.cells[0].len())
        .count();
    if marked > 0 && (separator == Separator::Line || marked * 10 >= lines.len() * 8) {
        for line in lines.iter_mut() {
            line.cells[0] = without_bullet(&line.cells[0]).to_owned();
        }
    }
    let rest_of = |(at, line): (usize, &Line)| -> Option<String> {
        let (number, rest) = line.cells[0].split_once([' ', '\t'])?;
        let plain = number.strip_suffix(['.', ')'])?;
        // `1. OG`, `2. OG` are floors, and counted as well.
        let is_floor = super::lexicon::place_name(&line.cells[0])
            .is_some_and(|name| name.kind == crate::model::PlaceKind::Floor);
        (plain.parse() == Ok(at + 1) && !is_floor).then(|| rest.trim().to_owned())
    };
    if lines.len() < 2 {
        return;
    }
    let all: Option<Vec<String>> = lines.iter().enumerate().map(rest_of).collect();
    for (line, rest) in lines.iter_mut().zip(all.into_iter().flatten()) {
        line.cells[0] = rest;
    }
}

/// `- Floor 2` and `• Floor 2` are Floor 2.
pub(super) fn without_bullet(line: &str) -> &str {
    let mut chars = line.chars();
    match (chars.next(), chars.next()) {
        (
            Some('-' | '*' | '+' | '•' | '◦' | '▪' | '–' | '—' | '·' | '○' | '●' | '■' | '►' | '>'),
            Some(gap),
        ) if gap.is_whitespace() => chars.as_str().trim_start(),
        _ => line,
    }
}

/// `| a | b |` has two cells, and `|---|---|` none.
fn undraw(cells: &mut Vec<String>) {
    let is_rule = |cell: &String| {
        cell.trim()
            .chars()
            .all(|ch| matches!(ch, '-' | '=' | '+' | ':' | ' '))
    };
    if cells.iter().all(is_rule) {
        cells.clear();
        return;
    }
    if cells.first().is_some_and(|cell| cell.trim().is_empty()) {
        cells.remove(0);
    }
}

/// A cell as it was meant: without the spaces around it, without what
/// spreadsheets put in front of a text that looks like a number.
fn tidy(cell: &str) -> String {
    let cell = cell.trim_matches(|ch: char| ch.is_whitespace() || crate::ident::is_invisible(ch));
    let formula = cell
        .strip_prefix("=\"")
        .and_then(|cell| cell.strip_suffix('"'));
    if let Some(text) = formula {
        return text.trim().to_owned();
    }
    match cell.strip_prefix('\'') {
        // What a CSV of ours has in front of a text that a spreadsheet would
        // calculate, and what a person types there for the same reason.
        Some(rest) if rest.starts_with(['=', '+', '-', '@', '\t', '\'']) => rest.to_owned(),
        Some(rest) if rest.starts_with(|ch: char| ch.is_ascii_digit()) => rest.to_owned(),
        _ => cell.to_owned(),
    }
}

/// Cuts a text with one letter between its cells.
struct Cutter<'a> {
    text: &'a str,
    at: usize,
    letter: char,
    /// Up to here no quotation mark ends a cell that begins with one. Without
    /// this a text of nothing but quotation marks is looked through from each
    /// of them.
    hopeless: usize,
}

enum Ends {
    Cell,
    Row,
    Text,
}

impl Cutter<'_> {
    fn rows(text: &str, letter: char) -> Vec<(u32, Vec<String>)> {
        let mut cutter = Cutter {
            text,
            at: 0,
            letter,
            hopeless: 0,
        };
        let mut rows = Vec::new();
        loop {
            let mut cells = Vec::new();
            let more = loop {
                let (cell, ends) = cutter.cell();
                cells.push(cell);
                match ends {
                    Ends::Cell => {}
                    Ends::Row => break true,
                    Ends::Text => break false,
                }
            };
            let indent = cells
                .iter()
                .position(|cell| !cell.trim().is_empty())
                .unwrap_or(0);
            rows.push((u32::try_from(indent).unwrap_or(0) * 4, cells));
            if !more {
                return rows;
            }
        }
    }

    fn cell(&mut self) -> (String, Ends) {
        let rest = &self.text[self.at..];
        let gap = rest.len() - rest.trim_start_matches(' ').len();
        if rest[gap..].starts_with('"') && self.at + gap >= self.hopeless {
            let start = self.at + gap + 1;
            match quoted(&self.text[start..], self.letter) {
                Ok((cell, used, ends)) => {
                    self.at = start + used;
                    return (cell, ends);
                }
                Err(looked) => self.hopeless = start + looked,
            }
        }
        match rest.find([self.letter, '\n']) {
            Some(at) => {
                let ends = if rest[at..].starts_with('\n') {
                    Ends::Row
                } else {
                    Ends::Cell
                };
                self.at += at + 1;
                (rest[..at].to_owned(), ends)
            }
            None => {
                self.at = self.text.len();
                (rest.to_owned(), Ends::Text)
            }
        }
    }
}

/// The rest of a cell after its first quotation mark, how long it is with
/// what ends it, and what does. `Err` with how far one looked in vain.
fn quoted(text: &str, letter: char) -> Result<(String, usize, Ends), usize> {
    let mut cell = String::new();
    let mut lines = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if lines > LINES_IN_A_CELL || at > BYTES_IN_A_CELL {
            return Err(at);
        }
        if ch != '"' {
            lines += usize::from(ch == '\n');
            cell.push(ch);
            continue;
        }
        if chars.peek().is_some_and(|(_, next)| *next == '"') {
            chars.next();
            cell.push('"');
            continue;
        }
        let rest = &text[at + 1..];
        let gap = rest.len() - rest.trim_start_matches(' ').len();
        let used = at + 1 + gap;
        match rest[gap..].chars().next() {
            None => return Ok((cell, used, Ends::Text)),
            Some('\n') => return Ok((cell, used + 1, Ends::Row)),
            Some(next) if next == letter => return Ok((cell, used + 1, Ends::Cell)),
            // One that ends nothing is part of the text: `the "old" rack`.
            Some(_) => cell.push('"'),
        }
    }
    Err(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn cut(text: &str) -> (Separator, Vec<String>) {
        let grid = Grid::of(text, None).unwrap();
        let rows = grid
            .lines
            .iter()
            .map(|line| format!("{}: {}", line.n, line.cells.join(" | ")))
            .collect();
        (grid.separator, rows)
    }

    #[test]
    fn whatever_stands_between_the_cells_is_found() {
        for (text, separator) in [
            ("SW-1\tBuilding B\nSW-2\tBuilding C", Separator::Tab),
            (
                "SW-1;Building B;1,5\nSW-2;Building C;2,5",
                Separator::Semicolon,
            ),
            ("SW-1,Building B\nSW-2,Building C", Separator::Comma),
            ("SW-1 | Building B\nSW-2 | Building C", Separator::Pipe),
            ("SW-1    Building B\nSW-22   Building C", Separator::Spaces),
            ("SW-1 -> Building B\nSW-2 → Building C", Separator::Arrow),
            ("SW-1: Building B\nSW-2: Building C", Separator::Colon),
            ("SW-1 = Building B\nSW-2 = Building C", Separator::Equals),
            ("SW-1 - Building B\nSW-2 – Building C", Separator::Dash),
        ] {
            let (found, rows) = cut(text);
            assert_eq!(found, separator, "{text}");
            assert!(rows[0].starts_with("1: SW-1 | Building B"), "{rows:?}");
        }
        assert_eq!(cut("Building B\nBuilding C").0, Separator::Line);
        assert_eq!(cut("sep=,\na,b;c\n").1, ["1: a | b;c"], "said on top");
        assert_eq!(
            cut("Panel A 1,3,7\nPanel B 1,5").0,
            Separator::Line,
            "a comma in a number parts nothing"
        );
        assert_eq!(
            cut("SW-1,204\nSW-2,205").1,
            ["1: SW-1 | 204", "2: SW-2 | 205"],
            "the number of a name ends before the comma"
        );
        assert_eq!(cut("10.0.0.5,24\n10.0.0.6,24").0, Separator::Comma);
        assert_eq!(
            cut("Gi1/0/1,3 uplinks\nGi1/0/5,7 uplinks").0,
            Separator::Line
        );
        assert_eq!(
            cut("Attic\nSW-1 = B\nSW-2 = C").1,
            ["1: Attic", "2: SW-1 | B", "3: SW-2 | C"],
            "a title over a short list"
        );
        assert_eq!(cut("سويتش ١، مبنى ٣\nسويتش ٢، مبنى ٤").0, Separator::Comma);
        assert_eq!(
            cut("SW-1;أ، ب\nSW-2;ج").1[0],
            "1: SW-1 | أ، ب",
            "an Arabic comma in a cell is text"
        );
        assert_eq!(
            cut("00:11:22:33:44:55\n10:11:22:33:44:66").0,
            Separator::Line
        );
    }

    #[test]
    fn a_row_has_the_number_a_spreadsheet_shows() {
        let text = "Switches\r\n\r\nName;Remark\r\nSW-1;\"two\r\nlines\"\r\n\r\nSW-2;x\r\n";
        assert_eq!(
            cut(text).1,
            [
                "1: Switches",
                "3: Name | Remark",
                "4: SW-1 | two\nlines",
                "6: SW-2 | x"
            ]
        );
    }

    #[test]
    fn a_quotation_mark_is_not_always_one_of_the_table() {
        assert_eq!(
            cut("19\" rack;B\nthe \"old\" one;C\n\"with ; in it\";D\n\"a \"\"b\"\"\";E").1,
            [
                "1: 19\" rack | B",
                "2: the \"old\" one | C",
                "3: with ; in it | D",
                "4: a \"b\" | E"
            ]
        );
        // One that is never closed does not swallow the rest of the list.
        assert_eq!(
            cut("\"5 inch;B\nSW-2;C\nSW-3;D").1,
            ["1: \"5 inch | B", "2: SW-2 | C", "3: SW-3 | D"]
        );
    }

    #[test]
    fn a_text_of_nothing_but_quotation_marks_is_read_in_no_time() {
        let started = std::time::Instant::now();
        let text = ";\"a".repeat(1_000_000 / 3);
        // Far too many columns, which is said; that it is said soon matters.
        assert!(Grid::of(&text, Some(Separator::Semicolon)).is_err());
        let lines = "\"a;\"b\n".repeat(19_000);
        Grid::of(&lines, None).unwrap();
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }

    #[test]
    fn what_a_spreadsheet_or_a_wiki_puts_around_a_cell_goes() {
        assert_eq!(
            cut("| Name | Place |\n|------|:-----:|\n| SW-1 | B |\n| SW-2 |  |").1,
            ["1: Name | Place", "3: SW-1 | B", "4: SW-2"]
        );
        assert_eq!(
            cut("=\"00123\";'=cmd()\n'00124;\u{a0}B\u{200b}\n").1,
            ["1: 00123 | =cmd()", "2: 00124 | B"]
        );
        assert_eq!(
            cut("O'Neill;'quoted' word\nx;y").1[0],
            "1: O'Neill | 'quoted' word"
        );
    }

    #[test]
    fn how_far_a_line_stands_from_the_edge_is_kept() {
        let indents = |text: &str| -> Vec<u32> {
            Grid::of(text, None)
                .unwrap()
                .lines
                .iter()
                .map(|line| line.indent)
                .collect()
        };
        assert_eq!(indents("HQ\n  Building B\n    Floor 2\n  C"), [0, 2, 4, 2]);
        assert_eq!(indents("HQ\n\tBuilding B\n\t\tFloor 2"), [0, 4, 8]);
        assert_eq!(
            indents("HQ\t\t\n\tBuilding B\t\n\t\tFloor 2"),
            [0, 4, 8],
            "copied from a spreadsheet with a column a level"
        );
    }

    #[test]
    fn too_much_is_refused_in_words() {
        let many = "a;b\n".repeat(MAX_ROWS + 1);
        assert!(Grid::of(&many, None).unwrap_err().contains("20000 rows"));
        let long = "x".repeat(MAX_BYTES + 1);
        assert!(Grid::of(&long, None).unwrap_err().contains("12"));
        assert_eq!(Grid::of("", None).unwrap().lines.len(), 0);
    }
}
