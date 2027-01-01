//! From the bytes of a list to its cells.

use nocturne_app::error::{AppError, AppResult};

/// More columns and lines than any list of cameras has. Every line is made as
/// wide as the widest, so one line of a million commas in a long file would
/// take all the memory there is.
const MOST_COLUMNS: usize = 200;
const MOST_LINES: usize = 20_000;

/// The lines that hold anything, each with its number in the list.
#[derive(Debug, Default, PartialEq)]
pub struct Table {
    pub lines: Vec<(usize, Vec<String>)>,
    pub width: usize,
    /// The column of the words that stand behind an address in a line without
    /// separators: what the camera looks at, or a login. Nobody can tell, so
    /// they are shown to nobody before a person says what they are.
    pub held: Option<usize>,
}

/// The text of a file. A letter that cannot be read is never guessed: a name
/// with a wrong letter in it would be printed on labels.
pub fn decode(bytes: &[u8]) -> AppResult<String> {
    // A workbook is a ZIP archive, an old one a compound document.
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(AppError::invalid(
            "this is a workbook, not a list. In the spreadsheet mark the cells and paste them \
             here, or save the sheet as \"CSV UTF-8\"",
        ));
    }
    let wide = |order: fn([u8; 2]) -> u16| -> AppResult<String> {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| order([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).map_err(|_| unreadable())
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return wide(u16::from_le_bytes);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return wide(u16::from_be_bytes);
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| unreadable())?;
    if text.contains('\0') {
        return Err(AppError::invalid(
            "this is not a list but another kind of file",
        ));
    }
    Ok(text.to_string())
}

fn unreadable() -> AppError {
    AppError::invalid(
        "some letters of this file cannot be read for certain. In the spreadsheet save it as \
         \"CSV UTF-8\", or mark the cells and paste them here",
    )
}

/// Take a text apart into lines and cells.
pub fn table(text: &str) -> AppResult<Table> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().peekable();
    // A spreadsheet's own way to say which sign stands between two cells.
    let (told, skip) = match lines.peek().and_then(|line| line.strip_prefix("sep=")) {
        Some(sign) => (sign.bytes().next(), 1),
        None => (None, 0),
    };
    let between = told.or_else(|| separator(text).filter(|_| !words_only(text)));
    let mut table = Table::default();
    match between {
        Some(between) => {
            let body: &str = if skip == 1 {
                text.split_once('\n').map_or("", |(_, rest)| rest)
            } else {
                text
            };
            let mut reader = csv::ReaderBuilder::new()
                .delimiter(between)
                .has_headers(false)
                .flexible(true)
                .from_reader(body.as_bytes());
            for record in reader.records() {
                let record = record.map_err(|err| {
                    AppError::invalid(format!(
                        "line {} of the list cannot be taken apart",
                        err.position().map_or(0, |at| at.line())
                    ))
                })?;
                let line = record
                    .position()
                    .map_or(0, |at| usize::try_from(at.line()).unwrap_or(0))
                    + skip;
                if record.len() > MOST_COLUMNS {
                    return Err(AppError::invalid(format!(
                        "line {line} of the list has {} cells; a list has {MOST_COLUMNS} columns \
                         at most",
                        record.len()
                    )));
                }
                push(
                    &mut table,
                    line,
                    record.iter().map(str::to_string).collect(),
                )?;
            }
        }
        None => {
            for (at, line) in text.lines().enumerate() {
                push(&mut table, at + 1, loose(line))?;
            }
            table.held = (table.width > BEHIND).then_some(BEHIND);
        }
    }
    if table.lines.is_empty() {
        return Err(AppError::invalid("there is nothing in this list"));
    }
    for (_, cells) in &mut table.lines {
        cells.resize(table.width, String::new());
    }
    Ok(table)
}

fn push(table: &mut Table, line: usize, cells: Vec<String>) -> AppResult<()> {
    if cells.iter().all(|cell| cell.trim().is_empty()) {
        return Ok(());
    }
    if table.lines.len() == MOST_LINES {
        return Err(AppError::invalid(format!(
            "the list has more than {MOST_LINES} lines"
        )));
    }
    table.width = table.width.max(cells.len());
    table.lines.push((line, cells));
    Ok(())
}

/// The sign between two cells: the one that is in most lines, and among
/// several the one that makes the same number of cells in most of them.
fn separator(text: &str) -> Option<u8> {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(50)
        .collect();
    let mut best: Option<(usize, u8)> = None;
    for sign in *b"\t;,|" {
        let counts: Vec<usize> = lines
            .iter()
            .map(|line| line.bytes().filter(|byte| *byte == sign).count())
            .collect();
        let usual = *counts.iter().max().unwrap_or(&0);
        if usual == 0 {
            continue;
        }
        let even = counts.iter().filter(|count| **count == usual).count();
        let some = counts.iter().filter(|count| **count > 0).count();
        // One comma in one name of a list of names is not a table.
        if some * 2 < lines.len() {
            continue;
        }
        let weight = some + even;
        if best.is_none_or(|(known, _)| weight > known) {
            best = Some((weight, sign));
        }
    }
    best.map(|(_, sign)| sign)
}

/// Whether most lines are a camera with blanks between its words, `Gate 3
/// 192.0.2.14 admin se;cret`. What looks like a separator there is a sign of a
/// password, and cutting at it would make a name of the half before it.
fn words_only(text: &str) -> bool {
    let (mut all, mut of_words) = (0, 0);
    for line in text.lines().filter(|line| !line.trim().is_empty()).take(50) {
        all += 1;
        let words = !line.contains('\t')
            && line.split([';', ',', '|']).any(|cell| {
                let mut words = cell.split_whitespace();
                words.clone().count() > 2 && words.any(is_address)
            });
        of_words += usize::from(words);
    }
    of_words * 2 > all
}

fn is_address(word: &str) -> bool {
    word.contains("://")
        || word.parse::<std::net::IpAddr>().is_ok()
        // `192.0.2.14:8000`
        || word.parse::<std::net::SocketAddr>().is_ok()
}

/// Where [`loose`] puts what stands behind the address.
const BEHIND: usize = 3;

/// A line without separators: `Gate 3  192.0.2.14`, `192.0.2.14`, `Gate 3`.
/// What stands before the address is the name. What stands behind it never is:
/// people write the login there.
fn loose(line: &str) -> Vec<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let is_mac = |word: &&str| crate::model::mac(word).is_some();
    let address = words.iter().position(|word| is_address(word));
    let mac = words.iter().position(is_mac);
    let split = address.or(mac).unwrap_or(words.len());
    let but = |from: usize, to: usize| -> String {
        let rest = (from..to).filter(|at| Some(*at) != address && Some(*at) != mac);
        rest.map(|at| words[at]).collect::<Vec<_>>().join(" ")
    };
    let word = |at: Option<usize>| at.map_or_else(String::new, |at| words[at].to_string());
    let mut cells = vec![but(0, split), word(address), word(mac)];
    let behind = but(split, words.len());
    if !behind.is_empty() {
        cells.push(behind);
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn cells(text: &str) -> Vec<Vec<String>> {
        table(text)
            .unwrap()
            .lines
            .into_iter()
            .map(|(_, cells)| cells)
            .collect()
    }

    #[test]
    fn cells_are_found_whatever_stands_between_them() {
        let wanted = vec![
            vec!["Gate, north", "192.0.2.14"],
            vec!["Yard", "192.0.2.15"],
        ];
        for text in [
            "Gate, north\t192.0.2.14\nYard\t192.0.2.15\n",
            "\"Gate, north\",192.0.2.14\nYard,192.0.2.15",
            "sep=;\r\nGate, north;192.0.2.14\r\n\r\nYard;192.0.2.15\r\n",
        ] {
            assert_eq!(cells(text), wanted, "{text:?}");
        }
        assert_eq!(
            cells("Gate 3  192.0.2.14\n192.0.2.15\nYard 3c:ef:8c:00:4f:21"),
            [
                ["Gate 3", "192.0.2.14", ""],
                ["", "192.0.2.15", ""],
                ["Yard", "", "3c:ef:8c:00:4f:21"]
            ]
        );
    }

    /// A word about an address in the title of a table does not make a table
    /// of it that is not taken apart.
    #[test]
    fn a_table_with_an_address_in_its_title_is_still_a_table() {
        let text = "Cameras of 192.0.2.0 and the yard\nName;IP\nGate;192.0.2.14\n";
        assert_eq!(cells(text)[2], ["Gate", "192.0.2.14"]);
    }

    #[test]
    fn a_list_wider_or_longer_than_any_list_is_refused_and_not_laid_out() {
        let wide = format!("a,b\n{}\n", ",".repeat(1_000_000));
        let why = table(&wide).unwrap_err().message;
        assert!(why.starts_with("line 2 of the list has 1000001"), "{why}");
        let long = "a,b\n".repeat(MOST_LINES + 1);
        assert!(table(&long).unwrap_err().message.contains("20000 lines"));
        assert_eq!(table(&long[4..]).unwrap().lines.len(), MOST_LINES);
    }

    #[test]
    fn letters_that_cannot_be_read_for_certain_are_not_guessed() {
        assert_eq!(decode("Tür".as_bytes()).unwrap(), "Tür");
        assert_eq!(decode(b"\xEF\xBB\xBFGate").unwrap(), "Gate");
        assert_eq!(decode(b"\xFF\xFEG\0a\0").unwrap(), "Ga");
        // `Tür` as an old Windows code page writes it.
        assert!(decode(b"T\xFCr").unwrap_err().message.contains("CSV UTF-8"));
        assert!(
            decode(b"PK\x03\x04rest")
                .unwrap_err()
                .message
                .contains("workbook")
        );
    }
}
