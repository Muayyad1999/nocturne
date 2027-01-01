//! Reading a line the way a network device's command line does.
//!
//! What a character means is in the profile (`policy.line`), because no two
//! vendors agree: `|` filters on one and is an operator on the next, `[` holds
//! a command of its own on a third, and a quotation that protects a `;` here
//! is two ordinary characters there. So a line is first read character by
//! character as *this* CLI reads it, and only then are the lists asked about
//! the pieces. A character the profile says nothing about means the worst it
//! means anywhere.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;

use super::spec::{LineSpec, Menus};
use super::{Classification, Part, Rules, change, compile, spaced_once};
use crate::typed::visible;

/// What some CLI somewhere acts on: these start another command, filter or
/// redirect what a command prints, work out a part of the line, or recall an
/// earlier one.
const SPECIAL: &str = ";&|<>`$()[]{}!";

/// Stands for a blank between two quotes while the patterns are tried, so
/// that `\s` is only ever the space between two words. It is no `\w` either.
pub(super) const QUOTED_BLANK: char = '\u{2423}';

/// Filters that only show less of the output wherever a CLI has them, and what
/// each may be given: what a type that names none gets, by their full names.
///
/// An unknown device may be a Linux machine, where what follows a `|` is a
/// program. There `find` deletes and writes what its options say, `last` and
/// `display` read and write files, and the others do not exist.
const FILTERS: &[(&str, &str)] = &[
    ("begin", SEARCH),
    ("count", ""),
    ("display", r"[a-z]\w*(?:\s+\w[\w\-]*)*"),
    ("except", SEARCH),
    ("exclude", SEARCH),
    ("find", r#"\w[\w.:]*|"\w[\w.:]*""#),
    ("grep", GREP),
    ("include", SEARCH),
    ("last", r"\d*"),
    ("match", SEARCH),
    ("no-more", ""),
    ("section", SEARCH),
];

/// A text to search for. Where a quotation protects a `|`, none with a blank
/// beside it: whether the quotation protects it on this device is not known,
/// and without blanks it means "or" on the ones where it does not.
const SEARCH: &str = r#"[^|]*|"[^"|]*(?:[^"|\s\x{2423}]\|[^"|\s\x{2423}][^"|]*)*""#;

/// What `grep` may be given where nothing says what it is: one pattern, and no
/// file. `-f` shows the whole block around a find on FortiOS, and names a file
/// of patterns on Linux. A shell takes `'-re.'` and `\-re.` for the option
/// they hold, which prints every file there is, so neither begins a pattern.
const GREP: &str = concat!(
    r#"(?:-[cinvw]+\s+)*(?:'?[^\s\-"'\\|][^\s|]*"#,
    r#"|"[^"|\-][^"|]*(?:[^"|\s\x{2423}]\|[^"|\s\x{2423}][^"|]*)*"|-f\s+[\w.\-]+)"#,
);

/// And the ones that write on some CLI, for a reason that says so.
const WRITING_FILTERS: &[&str] = &["append", "copy", "email", "file", "redirect", "save", "tee"];

#[derive(Clone, Debug)]
pub(super) struct Cli {
    plain: String,
    separators: String,
    /// Each quote, with what stays active between two of them.
    quotes: BTreeMap<char, String>,
    escape: Option<char>,
    path: Option<char>,
    menus: Menus,
    /// The word that may stand before a read, with the blank after it.
    lead: Option<Regex>,
    inside: Vec<Regex>,
    scripts: Vec<Regex>,
    filters: BTreeMap<String, Filter>,
    /// The profile says what follows a `|`, so nothing there is a command.
    knows_filters: bool,
    short_filters: bool,
}

#[derive(Clone, Debug, Default)]
struct Filter {
    takes: Option<Regex>,
    to_end: bool,
    exact: bool,
    does: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Outside quotes, and only text here.
    Text,
    /// Between two quotes that protect it.
    Quoted,
    /// A quote that opens or closes a quotation.
    Quote,
    /// The device acts on it.
    Live,
}

#[derive(Clone, Copy)]
struct Cell {
    at: usize,
    ch: char,
    kind: Kind,
    /// It stands in a quotation, whether that protects it or not.
    quoted: bool,
}

impl Cell {
    fn is_live(&self, ch: char) -> bool {
        self.kind == Kind::Live && self.ch == ch
    }

    fn is_blank(&self) -> bool {
        matches!(self.ch, ' ' | '\t')
    }
}

/// A line with what each of its characters is.
struct Scan<'a> {
    line: &'a str,
    cells: Vec<Cell>,
    /// The quote or the bracket that is still open at the end of the line.
    open: Option<char>,
}

impl<'a> Scan<'a> {
    /// The part of the line these cells stand for, as it was written.
    fn text(&self, cells: &[Cell]) -> &'a str {
        match (cells.first(), cells.last()) {
            (Some(first), Some(last)) => self.line[first.at..last.at + last.ch.len_utf8()].trim(),
            _ => "",
        }
    }
}

impl Default for Cli {
    fn default() -> Cli {
        Cli::new(&LineSpec::default()).expect("the strictest reading holds no pattern of its own")
    }
}

impl Cli {
    /// What the profile says, or everything that is wrong with it, by key.
    pub(super) fn new(spec: &LineSpec) -> Result<Cli, Vec<String>> {
        let mut problems = Vec::new();
        let one = |key: &str, text: &str, problems: &mut Vec<String>| {
            let mut chars = text.chars();
            match (chars.next(), chars.next()) {
                (only, None) => only,
                _ => {
                    problems.push(format!("line.{key}: `{text}` must be one character"));
                    None
                }
            }
        };
        let escape = one("escape", &spec.escape, &mut problems);
        let path = one("path", &spec.path, &mut problems);
        let mut quotes = BTreeMap::new();
        for (quote, active) in &spec.quotes {
            match one("quotes", quote, &mut problems) {
                Some(quote) => {
                    quotes.insert(quote, active.clone());
                }
                None if quote.is_empty() => {
                    problems.push("line.quotes: a quote must be one character".into());
                }
                None => {}
            }
        }
        spec.menus.problems("line.menus", &mut problems);
        if !spec.menus.is_empty() && path.is_none() {
            problems.push("line.menus: needs `line.path`, the character between two menus".into());
        }
        let lead = match spec.lead.as_str() {
            "" => None,
            pattern => match compile(&format!(r"^(?:{pattern})\s+"), false) {
                Ok(pattern) => Some(pattern),
                Err(err) => {
                    problems.push(format!("line.lead: {err}"));
                    None
                }
            },
        };
        let mut inside = Vec::new();
        for (index, pattern) in spec.inside.iter().enumerate() {
            match compile(&format!("^(?:{pattern})$"), false) {
                Ok(pattern) => inside.push(pattern),
                Err(err) => problems.push(format!("line.inside[{index}]: {err}")),
            }
        }
        let mut scripts = Vec::new();
        for (index, pattern) in spec.scripts.iter().enumerate() {
            match compile(pattern, false) {
                Ok(pattern) => scripts.push(pattern),
                Err(err) => problems.push(format!("line.scripts[{index}]: {err}")),
            }
        }
        let filters = match &spec.filters {
            None => {
                let reading = FILTERS.iter().map(|(name, takes)| {
                    let filter = Filter {
                        takes: compile(&format!("^(?:{takes})$"), false).ok(),
                        // The one that is a program everywhere.
                        exact: *name == "grep",
                        ..Filter::default()
                    };
                    (name.to_string(), filter)
                });
                let writing = WRITING_FILTERS.iter().map(|name| {
                    let filter = Filter {
                        does: Some("writes what the device prints somewhere".into()),
                        ..Filter::default()
                    };
                    (name.to_string(), filter)
                });
                reading.chain(writing).collect()
            }
            Some(filters) => {
                let mut known = BTreeMap::new();
                for (name, filter) in filters {
                    match Filter::new(filter) {
                        Ok(filter) => {
                            known.insert(name.to_ascii_lowercase(), filter);
                        }
                        Err(err) => problems.push(format!("line.filters.{name}: {err}")),
                    }
                }
                known
            }
        };
        if !problems.is_empty() {
            return Err(problems);
        }
        Ok(Cli {
            plain: spec.plain.clone(),
            separators: spec.separators.clone(),
            quotes,
            escape,
            path,
            menus: spec.menus.clone(),
            lead,
            inside,
            scripts,
            filters,
            knows_filters: spec.filters.is_some(),
            short_filters: spec.short_filters,
        })
    }

    /// Whether this CLI can read all of the line, with every part of it on a
    /// list; otherwise the first thing that stands against it.
    pub(super) fn read(&self, rules: &Rules, line: &str) -> Result<(), Classification> {
        self.read_as_written(rules, line)?;
        // A question mark asks for help as it is typed and leaves the line as
        // it was, so what runs is the line without it.
        if line.contains('?') {
            let kept = line.replace('?', "");
            if !kept.trim().is_empty() {
                self.read_as_written(rules, kept.trim())?;
            }
        }
        // A tab completes the word before it, and where nothing completes it
        // the next one is typed on to it: `sh<Tab>ell` may arrive as `shell`.
        if line.contains('\t') {
            let joined = line.replace('\t', "");
            if let Some(listed) = rules.listed(line, &self.forms(&joined)) {
                return Err(listed);
            }
        }
        Ok(())
    }

    fn read_as_written(&self, rules: &Rules, line: &str) -> Result<(), Classification> {
        let scan = self.scan(line);
        let mut commands = 0;
        for cells in scan.cells.split(|cell| self.separates(cell)) {
            if scan.text(cells).is_empty() {
                continue;
            }
            commands += 1;
            let bar = cells.iter().position(|cell| cell.is_live('|'));
            let head = &cells[..bar.unwrap_or(cells.len())];
            if scan.text(head).is_empty() {
                return Err(change(format!(
                    "`{}` has no command before its `|`",
                    visible(scan.text(cells))
                )));
            }
            self.read_command(rules, &scan, head)?;
            if let Some(bar) = bar {
                self.read_filters(rules, &scan, &cells[bar + 1..])?;
            }
        }
        if commands == 0 {
            return Err(change(format!("`{}` holds no command", visible(line))));
        }
        if let Some(open) = scan.open {
            return Err(change(format!(
                "`{}` opens a `{open}` that is never closed, so the device would take the next \
                 command for a part of this one",
                visible(line)
            )));
        }
        if line.ends_with('\\') {
            return Err(change(format!(
                "`{}` ends in a `\\`, which makes the next command a part of this one",
                visible(line)
            )));
        }
        Ok(())
    }

    /// One command, up to its first filter.
    fn read_command(
        &self,
        rules: &Rules,
        scan: &Scan,
        cells: &[Cell],
    ) -> Result<(), Classification> {
        let text = scan.text(cells);
        if let Some(listed) = rules.listed(text, &self.forms(text)) {
            return Err(listed);
        }
        let view = self.view(rules, scan, cells, false)?;
        rules.read(text, &self.readings(view.trim()))
    }

    /// A command as the patterns of reads see it. They are all equal, and one
    /// of them on the list is enough.
    fn readings(&self, view: &str) -> Vec<String> {
        let view = match self.lead.as_ref().and_then(|lead| lead.find(view)) {
            Some(lead) => view[lead.end()..].trim_start(),
            None => view,
        };
        if let Some((menus, action)) = self.in_menu(view) {
            // Only this one: in it the action stands where a pattern can see
            // that it is the first word after the menus.
            let menus: String = menus.iter().map(|menu| format!("{menu}/")).collect();
            return vec![format!("/{menus} {action}")];
        }
        let mut readings = vec![view.to_string()];
        readings.extend(self.one_path(view));
        readings
    }

    /// The menus a command goes through, by their full names, and what is done
    /// there. `None` where the profile does not say what the menus are.
    fn in_menu<'t>(&self, text: &'t str) -> Option<(Vec<String>, &'t str)> {
        let slash = self.path.filter(|_| !self.menus.is_empty())?;
        let mut menus = Vec::new();
        let mut here = &self.menus;
        let mut rest = text.strip_prefix(slash).unwrap_or(text).trim_start();
        loop {
            let end = rest
                .find(|ch: char| ch == slash || ch.is_whitespace())
                .unwrap_or(rest.len());
            let Some((name, below)) = here.find(&rest[..end]).filter(|_| end > 0) else {
                return Some((menus, rest));
            };
            menus.push(name);
            here = below;
            let after = &rest[end..];
            // `/ip address/print` goes on; in `/ip address /system reboot` the
            // second slash starts over at the root.
            rest = match after.strip_prefix(slash) {
                Some(after) => after,
                None => after.trim_start(),
            };
        }
    }

    /// The command as the patterns see it: a blank between two quotes is not
    /// the space between two words, and `[…]` stands for a command in square
    /// brackets that may be there.
    fn view(
        &self,
        rules: &Rules,
        scan: &Scan,
        cells: &[Cell],
        search: bool,
    ) -> Result<String, Classification> {
        self.view_until(rules, scan, cells, &mut 0, None, search)
    }

    /// The same up to the end of the bracket that stands at `opened`.
    fn view_until(
        &self,
        rules: &Rules,
        scan: &Scan,
        cells: &[Cell],
        index: &mut usize,
        opened: Option<usize>,
        search: bool,
    ) -> Result<String, Classification> {
        let mut view = String::new();
        while let Some(cell) = cells.get(*index) {
            *index += 1;
            match cell.kind {
                Kind::Quoted if cell.is_blank() => view.push(QUOTED_BLANK),
                Kind::Text | Kind::Quoted | Kind::Quote => view.push(cell.ch),
                Kind::Live if cell.ch == ']' && opened.is_some() => return Ok(view),
                Kind::Live if cell.ch == '[' && !self.inside.is_empty() => {
                    let start = *index;
                    let inner =
                        self.view_until(rules, scan, cells, index, Some(start - 1), search)?;
                    let readings = self.readings(inner.trim());
                    let written = scan.text(&cells[start..*index - 1]);
                    if let Some(remark) = rules.remark(written, &readings) {
                        return Err(remark);
                    }
                    if !self
                        .inside
                        .iter()
                        .any(|allowed| readings.iter().any(|reading| allowed.is_match(reading)))
                    {
                        return Err(change(format!(
                            "`[{}]` is a command the device runs before the rest of the line, and \
                             it is none that a read may hold",
                            visible(written)
                        )));
                    }
                    view.push_str("[]");
                }
                Kind::Live => return Err(self.acts_on(cell.ch, scan.text(cells), search)),
            }
        }
        match opened {
            Some(at) => Err(self.acts_on(cells[at].ch, scan.text(cells), search)),
            None => Ok(view),
        }
    }

    /// Everything after the first `|`.
    fn read_filters(
        &self,
        rules: &Rules,
        scan: &Scan,
        cells: &[Cell],
    ) -> Result<(), Classification> {
        let mut rest = cells;
        // What to write instead, if the text after the `|` was meant as
        // another text to search for.
        let mut hint = None;
        loop {
            let start = rest
                .iter()
                .position(|cell| !cell.is_blank())
                .unwrap_or(rest.len());
            let named = &rest[start..];
            let end = named
                .iter()
                .position(|cell| cell.is_blank() || cell.kind == Kind::Live)
                .unwrap_or(named.len());
            let piece = &named[..named
                .iter()
                .position(|cell| cell.is_live('|'))
                .unwrap_or(named.len())];
            let written = scan.text(piece);
            if end == 0 {
                return Err(match named.first() {
                    Some(cell) if cell.ch != '|' => {
                        self.acts_on(cell.ch, &format!("| {written}"), true)
                    }
                    _ => change(format!("nothing follows a `|` in `{}`", visible(scan.line))),
                });
            }
            let name = scan.text(&named[..end]);
            let filter = self.reading_filter(name, written, hint.as_deref())?;
            let after = &named[end..];
            let (own, next) = if filter.to_end {
                self.search(scan, after)?
            } else {
                match after.iter().position(|cell| cell.is_live('|')) {
                    Some(bar) => (&after[..bar], Some(&after[bar + 1..])),
                    None => (after, None),
                }
            };
            let taken: Vec<Cell> = own
                .iter()
                // The ones left in a search mean "or".
                .map(|cell| match cell.is_live('|') {
                    true => Cell {
                        kind: Kind::Text,
                        ..*cell
                    },
                    false => *cell,
                })
                .collect();
            let view = self.view(rules, scan, &taken, true)?;
            if let Some(takes) = &filter.takes
                && !takes.is_match(view.trim())
            {
                let instead = match self.protecting('|') {
                    Some(quote) if written.contains('\'') && !self.quotes.contains_key(&'\'') => {
                        format!("; put the pattern between `{quote}`, not between `'`")
                    }
                    _ => String::new(),
                };
                return Err(change(format!(
                    "`| {}` gives `{name}` something it may not have in a read{instead}",
                    visible(written)
                )));
            }
            match next {
                Some(next) => rest = next,
                None => return Ok(()),
            }
            hint = match (filter.to_end, self.protecting('|')) {
                (true, _) => Some("leave out the blank before the `|`".to_string()),
                (false, Some(quote)) => Some(format!(
                    "put the pattern between quotation marks: `{quote}…|…{quote}`"
                )),
                (false, None) => None,
            };
        }
    }

    /// Where a search pattern that runs to the end of the line ends all the
    /// same. In it a `|` means "or", but a CLI that takes several filters
    /// reads a `|` after a blank as the next one, and whatever could be a
    /// filter that writes is taken for it wherever it stands.
    fn search<'c>(
        &self,
        scan: &Scan,
        cells: &'c [Cell],
    ) -> Result<(&'c [Cell], Option<&'c [Cell]>), Classification> {
        for (bar, _) in cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.is_live('|'))
        {
            let after = &cells[bar + 1..];
            if after.iter().all(Cell::is_blank) {
                return Err(change(format!(
                    "nothing follows a `|` in `{}`",
                    visible(scan.line)
                )));
            }
            if bar == 0 || cells[bar - 1].is_blank() {
                return Ok((&cells[..bar], Some(after)));
            }
            let mut words = scan
                .text(
                    &after[..after
                        .iter()
                        .position(|cell| cell.is_live('|'))
                        .unwrap_or(after.len())],
                )
                .split_whitespace();
            if let (Some(name), Some(_)) = (words.next(), words.next())
                && let Some((full, does)) = self.does(name)
            {
                let piece = scan.text(after);
                return Err(change(format!(
                    "a device could take `|{}` for the filter `{full}`, which {does}; write `.` \
                     for the blank in it if it is text to search for",
                    visible(piece)
                )));
            }
        }
        Ok((cells, None))
    }

    /// The filter of this name, in full or in a short form that means it
    /// alone, unless it does more than filter.
    fn reading_filter(
        &self,
        name: &str,
        written: &str,
        hint: Option<&str>,
    ) -> Result<&Filter, Classification> {
        let word = name.to_ascii_lowercase();
        let known = self.known(&word);
        let refuse = |why: String| Err(change(why));
        match known.as_slice() {
            [(full, filter)] => match (&filter.does, **full == word) {
                (None, true) => Ok(filter),
                (None, false) if self.short_filters => Ok(filter),
                (None, false) => refuse(format!(
                    "`| {name}` looks like short for `| {full}`, but whether this device type \
                     takes short forms is not known: write it out"
                )),
                (Some(does), true) => refuse(format!("`| {}` {does}", visible(written))),
                (Some(does), false) if self.short_filters => refuse(format!(
                    "`| {name}` is short for `| {full}` on this device, which {does}"
                )),
                (Some(does), false) => refuse(format!(
                    "`| {name}` may be short for `| {full}` on this device, which {does}"
                )),
            },
            [] => {
                let reading: Vec<String> = self
                    .filters
                    .iter()
                    .filter(|(_, filter)| filter.does.is_none())
                    .map(|(name, _)| format!("`{name}`"))
                    .collect();
                let mut why = match reading.is_empty() {
                    true => format!(
                        "`| {}` is not a read: this device type has no filters after a `|`",
                        visible(written)
                    ),
                    false => format!(
                        "`| {}` is not one of the filters that may stand in a read on this \
                         device type ({})",
                        visible(written),
                        reading.join(", ")
                    ),
                };
                if let Some(hint) = hint {
                    why.push_str(&format!("; to search for either of two texts, {hint}"));
                }
                refuse(why)
            }
            several => refuse(format!(
                "`| {name}` could be short for {} on this device: write it out",
                several
                    .iter()
                    .map(|(full, _)| format!("`{full}`"))
                    .collect::<Vec<_>>()
                    .join(" or ")
            )),
        }
    }

    /// The filters a name can mean: the one of exactly this name, or all that
    /// begin with it.
    fn known(&self, word: &str) -> Vec<(&String, &Filter)> {
        if let Some(exact) = self.filters.get_key_value(word) {
            return vec![exact];
        }
        self.filters
            .iter()
            .filter(|(full, filter)| !filter.exact && full.starts_with(word))
            .collect()
    }

    /// The filter a name can mean that does more than filter.
    fn does(&self, name: &str) -> Option<(&str, &str)> {
        self.known(&name.to_ascii_lowercase())
            .into_iter()
            .find_map(|(full, filter)| Some((full.as_str(), filter.does.as_deref()?)))
    }

    /// The quote between two of which this character is only text.
    fn protecting(&self, ch: char) -> Option<char> {
        self.quotes
            .iter()
            .find(|(_, active)| !active.contains(ch))
            .map(|(quote, _)| *quote)
    }

    fn separates(&self, cell: &Cell) -> bool {
        cell.kind == Kind::Live && self.separators.contains(cell.ch)
    }

    /// Why a line with this character in it is not a read, and what would be.
    fn acts_on(&self, ch: char, text: &str, search: bool) -> Classification {
        let what = match ch {
            '>' => "`>` writes what the device prints to a file",
            '<' => "`<` reads what follows it as a file",
            ';' => "`;` starts another command on some devices",
            '&' => "`&` starts another command on some devices",
            '`' => "what stands between two backquotes is run as a command on some devices",
            '$' => "`$` puts a variable or the output of another command into the line",
            '!' => "`!` recalls an earlier command on some devices",
            '[' | ']' => "what stands in `[ ]` is run as a command on some devices",
            '(' | ')' => {
                "what stands in `( )` is worked out by some devices before the command runs"
            }
            '{' | '}' => "what stands in `{ }` is run as a script on some devices",
            _ => "the device acts on a character of it",
        };
        let instead = match self.protecting(ch) {
            // Between quotes some CLIs search for the quotes as well.
            _ if search => "; to search for the character itself, write `.` in its place".into(),
            Some(quote) => {
                format!("; put the text between two `{quote}` if the character is a part of it")
            }
            None => String::new(),
        };
        change(format!("`{}`: {what}{instead}", visible(text)))
    }

    /// The other ways to write the same command: with one blank where there
    /// are several, and with the path written in words.
    fn forms(&self, text: &str) -> Vec<String> {
        let spaced = spaced_once(text);
        let mut forms = vec![text.to_string()];
        forms.extend(self.one_path(&spaced));
        if self.path.is_some_and(|slash| spaced.contains(slash)) {
            forms.extend(self.one_path(&spaced).map(|path| spaced_once(&path)));
        }
        // `/sys reb` as `/system reb`.
        if let Some((menus, action)) = self.in_menu(&spaced)
            && !menus.is_empty()
        {
            forms.push(format!("/{} {action}", menus.join(" ")));
        }
        forms.push(spaced);
        forms.dedup();
        forms
    }

    /// `/ip/address/print` and `/ ip address print` as `/ip address print`:
    /// the leading words of a path are the same with slashes and with blanks.
    fn one_path(&self, text: &str) -> Option<String> {
        let slash = self.path?;
        let mut words: Vec<&str> = Vec::new();
        let mut rest = text;
        loop {
            let trimmed = rest.trim_start();
            let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
            let word = &trimmed[..end];
            // A slash that begins a word starts over at the root, so what
            // stands before it is not a part of this path.
            let goes_on = !word.is_empty()
                && (rest.len() == text.len() || !word.starts_with(slash))
                && word
                    .chars()
                    .all(|ch| ch == slash || ch.is_alphanumeric() || matches!(ch, '-' | '_'));
            if !goes_on {
                break;
            }
            words.extend(word.split(slash).filter(|part| !part.is_empty()));
            rest = &trimmed[end..];
        }
        if words.is_empty() {
            return None;
        }
        let root = if text.starts_with(slash) { "/" } else { "" };
        Some(format!("{root}{}{rest}", words.join(" ")))
    }

    /// Every piece of the line the device could run by itself, for the lists
    /// of what takes it down. This is asked only about a line that is no read,
    /// so where the two readings of a character differ, both are taken. A
    /// line of configuration is asked about here as well, and a description
    /// may hold any character: only what really starts a command counts.
    pub(super) fn parts(&self, line: &str) -> Vec<Part> {
        let mut parts = self.parts_of(line);
        // A script can write a script that writes a script. Nobody who means
        // well goes further.
        let mut lines = vec![line.to_string()];
        for _ in 0..3 {
            let mut written = Vec::new();
            let mut menu = String::new();
            for (text, had_escapes) in lines.iter().flat_map(|line| self.kept(line)) {
                parts.extend(self.parts_of(&text));
                for command in self.in_entered_menu(&text, &mut menu) {
                    parts.extend(self.parts_of(&command));
                }
                // Otherwise what it writes stands in this line as it is, and
                // was found there.
                if had_escapes {
                    written.push(text);
                }
            }
            lines = written;
        }
        parts
    }

    /// The character that makes the next one plain text. At the end of a line
    /// that is the Enter key, and the command goes on.
    pub(super) fn escape(&self) -> Option<char> {
        self.escape
    }

    /// `/user` by itself enters that menu, and what follows without a slash is
    /// done there: in the same line, in braces or in the next line. These are
    /// the commands with the menu written out.
    pub(super) fn in_entered_menu(&self, line: &str, menu: &mut String) -> Vec<String> {
        let mut commands = Vec::new();
        let Some(slash) = self.path.filter(|_| !self.menus.is_empty()) else {
            return commands;
        };
        let scan = self.scan(line);
        let ends = |cell: &Cell| {
            !cell.quoted && (self.separates(cell) || matches!(cell.ch, '{' | '}' | '[' | ']'))
        };
        for piece in scan.cells.split(ends) {
            let text = scan.text(piece);
            if text.is_empty() {
                continue;
            }
            let rooted = text.starts_with([slash, ':']);
            let mut whole = match rooted {
                true => text.to_string(),
                false => format!("{menu} {text}").trim_start().to_string(),
            };
            // `..` by itself is the way up, and at the root there is no more.
            if text.split([' ', '\t', slash]).any(|word| word == "..") {
                whole = self.without_steps_up(&whole).unwrap_or(slash.into());
            }
            match self.in_menu(&whole) {
                Some((menus, "")) => *menu = format!("{slash}{}", menus.join(" ")),
                _ if !rooted && !menu.is_empty() => commands.push(whole),
                _ => {}
            }
        }
        commands
    }

    /// The lines of every text in this one that the device keeps and runs
    /// later, each with whether the text was written with escapes.
    fn kept(&self, line: &str) -> Vec<(String, bool)> {
        let mut found = Vec::new();
        for pattern in &self.scripts {
            for before in pattern.find_iter(line) {
                let text = &line[before.end()..];
                // Without a quotation mark nothing says where it ends. The
                // lists look at the first words, and a pasted line may be a
                // megabyte of these.
                let open = text.starts_with(|ch| self.quotes.contains_key(&ch));
                let text = match text.char_indices().nth(200) {
                    Some((end, _)) if !open => &text[..end],
                    _ => text,
                };
                let mut lines = vec![String::new()];
                let mut had_escapes = false;
                let mut chars = text.chars().peekable();
                let quote = chars.next_if(|ch| self.quotes.contains_key(ch));
                while let Some(ch) = chars.next() {
                    if Some(ch) == quote {
                        break;
                    }
                    let ch = match chars.peek() {
                        Some(next) if quote.is_some() && Some(ch) == self.escape => {
                            let next = *next;
                            chars.next();
                            had_escapes = true;
                            match next {
                                'n' | 'r' => '\n',
                                't' | '_' => ' ',
                                other => other,
                            }
                        }
                        _ => ch,
                    };
                    match ch {
                        '\n' => lines.push(String::new()),
                        ch => lines.last_mut().expect("there is always one").push(ch),
                    }
                }
                let lines = lines.into_iter().filter(|line| !line.trim().is_empty());
                found.extend(lines.map(|line| (line, had_escapes)));
            }
        }
        found
    }

    fn parts_of(&self, line: &str) -> Vec<Part> {
        let mut parts = Vec::new();
        let mut readings = vec![line.to_string()];
        // Help and completion take these keys out of the line as it is typed.
        for vanishes in ['?', '\t'] {
            if line.contains(vanishes) {
                readings.push(line.replace(vanishes, ""));
            }
        }
        for reading in &readings {
            let scan = self.scan(reading);
            // Nobody writes `&&` for an "and", so where `&` is no plain text
            // two of them count even beside separators that were declared.
            let doubled: BTreeSet<usize> = scan
                .cells
                .windows(2)
                .filter(|pair| pair.iter().all(|cell| cell.is_live('&')))
                .flat_map(|pair| [pair[0].at, pair[1].at])
                .collect();
            let outer = |cell: &Cell| {
                !cell.quoted
                    && match self.separators.is_empty() {
                        true => cell.is_live(';') || cell.is_live('&'),
                        false => self.separates(cell) || doubled.contains(&cell.at),
                    }
            };
            for command in scan.cells.split(outer) {
                parts.extend(self.rooted(&scan, command));
                if self.knows_filters {
                    let bar = command.iter().position(|cell| cell.is_live('|'));
                    parts.push(
                        scan.text(&command[..bar.unwrap_or(command.len())])
                            .to_string(),
                    );
                    parts.extend(nested(&scan, command));
                } else {
                    for piece in self.between_filters(&scan, command) {
                        parts.push(scan.text(piece).to_string());
                        parts.extend(nested(&scan, piece));
                    }
                }
            }
        }
        if self.path.is_some() {
            let climbed: Vec<String> = parts
                .iter()
                .filter(|part| part.contains(".."))
                .filter_map(|part| self.without_steps_up(part))
                .collect();
            parts.extend(climbed);
        }
        parts
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(|part| Part {
                forms: self.written_forms(&part),
                written: part,
            })
            .collect()
    }

    /// The command and its filters apart, with the `|` that mean "or" in a
    /// search left where they are.
    fn between_filters<'c>(&self, scan: &Scan, cells: &'c [Cell]) -> Vec<&'c [Cell]> {
        let mut pieces = Vec::new();
        let mut start = 0;
        let mut searching = false;
        for (bar, _) in cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| cell.is_live('|'))
        {
            if searching && bar > start && !cells[bar - 1].is_blank() {
                continue;
            }
            pieces.push(&cells[start..bar]);
            start = bar + 1;
            let name = scan
                .text(&cells[start..])
                .split(|ch: char| ch.is_whitespace() || ch == '|')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            searching = match self.known(&name).as_slice() {
                [(_, filter)] => filter.to_end,
                _ => false,
            };
        }
        pieces.push(&cells[start..]);
        pieces
    }

    /// What a word that begins with a slash begins: the path starts over at the
    /// root there. In a quotation it is only text.
    fn rooted(&self, scan: &Scan, cells: &[Cell]) -> Vec<String> {
        let Some(slash) = self.path else {
            return Vec::new();
        };
        (1..cells.len())
            .filter(|at| !cells[*at].quoted && cells[*at].ch == slash && cells[at - 1].is_blank())
            // The lists look at the first words. A pasted line of a megabyte
            // may hold a slash in every second place.
            .map(|at| scan.text(&cells[at..cells.len().min(at + 200)]).to_string())
            .collect()
    }

    /// `/ip address .. .. system reboot` as `/system reboot`.
    fn without_steps_up(&self, text: &str) -> Option<String> {
        let slash = self.path?;
        let spaced = text.replace(slash, " ");
        let mut words: Vec<&str> = Vec::new();
        for word in spaced.split_whitespace() {
            if word == ".." {
                words.pop();
            } else {
                words.push(word);
            }
        }
        (!words.is_empty()).then(|| format!("/{}", words.join(" ")))
    }

    /// The forms a piece is tried in on the lists of what takes a device down.
    fn written_forms(&self, piece: &str) -> Vec<String> {
        let mut forms = self.forms(piece);
        // `"reload"` is the command too, and a quotation may be all that is
        // left of a line cut at a key press.
        if piece.contains(['"', '\'']) {
            forms.extend(self.forms(piece.replace(['"', '\''], "").trim()));
        }
        forms
    }

    fn special(&self, ch: char) -> bool {
        (SPECIAL.contains(ch) || self.separators.contains(ch)) && !self.plain.contains(ch)
    }

    /// What each character of the line is to this device.
    fn scan<'a>(&self, line: &'a str) -> Scan<'a> {
        enum Within {
            Quotes(char),
            /// Text the device works out, up to this character.
            Code(char),
        }
        let chars: Vec<(usize, char)> = line.char_indices().collect();
        let mut cells: Vec<Cell> = Vec::with_capacity(chars.len());
        let mut within: Vec<Within> = Vec::new();
        // Set by whatever could make another reader of this line see the
        // quotations elsewhere: from there on they protect nothing.
        let mut doubted = false;
        let mut unmatched: Option<char> = None;
        let mut index = 0;
        while let Some(&(at, ch)) = chars.get(index) {
            let next = chars.get(index + 1).map(|(_, ch)| *ch);
            index += 1;
            let mut kind = Kind::Text;
            let mut works_out: Option<char> = None;
            let quoted = matches!(within.last(), Some(Within::Quotes(_)));
            match within.last() {
                Some(Within::Quotes(open)) => {
                    let open = *open;
                    kind = Kind::Quoted;
                    if Some(ch) == self.escape && next.is_some() {
                        cells.push(Cell {
                            at,
                            ch,
                            kind,
                            quoted,
                        });
                        let (at, ch) = chars[index];
                        cells.push(Cell {
                            at,
                            ch,
                            kind,
                            quoted,
                        });
                        index += 1;
                        continue;
                    }
                    if ch == open {
                        within.pop();
                        kind = Kind::Quote;
                    } else if self.quotes[&open].contains(ch) && acts(ch, next, Some(open)) {
                        kind = Kind::Live;
                        works_out = match ch {
                            '`' => Some('`'),
                            '$' => next.and_then(closing),
                            _ => None,
                        };
                    } else if ch == '\\' && next == Some(open) {
                        doubted = true;
                    }
                }
                Some(Within::Code(close)) if ch == *close => {
                    within.pop();
                    kind = Kind::Live;
                }
                _ => {
                    let previous = cells.last().map(|cell| cell.ch);
                    if self.quotes.contains_key(&ch) && !doubted && opens_a_quotation(previous) {
                        within.push(Within::Quotes(ch));
                        kind = Kind::Quote;
                    } else if self.special(ch) && acts(ch, next, None) {
                        kind = Kind::Live;
                        works_out = match ch {
                            '`' => Some('`'),
                            '$' => next.and_then(closing),
                            _ => closing(ch),
                        };
                    } else if matches!(ch, '"' | '\'' | '\\') && !self.plain.contains(ch) {
                        doubted = true;
                        if ch != '\\' {
                            unmatched = match unmatched {
                                Some(open) if open == ch => None,
                                Some(open) => Some(open),
                                None => Some(ch),
                            };
                        }
                    }
                }
            }
            cells.push(Cell {
                at,
                ch,
                kind,
                quoted,
            });
            if let Some(close) = works_out {
                if ch == '$' {
                    // The bracket after it belongs to it, whatever the
                    // bracket means by itself.
                    let (at, ch) = chars[index];
                    cells.push(Cell {
                        at,
                        ch,
                        kind: Kind::Live,
                        quoted,
                    });
                    index += 1;
                }
                within.push(Within::Code(close));
            }
        }
        let open = match within.last() {
            Some(Within::Quotes(open)) => Some(*open),
            Some(Within::Code(close)) => Some(opening(*close)),
            None => unmatched,
        };
        Scan { line, cells, open }
    }
}

impl Filter {
    fn new(spec: &super::spec::FilterSpec) -> Result<Filter, String> {
        let does = spec.does.as_deref().map(str::trim);
        if does.is_some_and(str::is_empty) {
            return Err("`does` must say what the filter does".into());
        }
        if does.is_some() && (spec.takes.is_some() || spec.to_end) {
            return Err(
                "a filter with `does` never stands in a read, so it takes no other key".into(),
            );
        }
        let takes = spec
            .takes
            .as_deref()
            .map(|pattern| compile(&format!("^(?:{pattern})$"), false))
            .transpose()?;
        Ok(Filter {
            takes,
            to_end: spec.to_end,
            exact: spec.exact,
            does: does.map(str::to_string),
        })
    }
}

/// What stands in brackets or between backquotes, and around them. A `(`
/// counts only after a `$`: by itself it holds a value, and the description
/// `uplink (test circuit)` holds no `test`.
fn nested(scan: &Scan, cells: &[Cell]) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for (index, cell) in cells.iter().enumerate() {
        let cuts = cell.kind == Kind::Live
            && match cell.ch {
                '[' | ']' | '{' | '}' | '`' | ')' => true,
                '(' => index > 0 && cells[index - 1].is_live('$'),
                _ => false,
            };
        if cuts {
            pieces.push(scan.text(&cells[start..index]).to_string());
            start = index + 1;
        }
    }
    pieces.push(scan.text(&cells[start..]).to_string());
    pieces
}

/// A `$` that ends a word ends a search pattern; anywhere else it puts
/// something into the line. Every other special character acts by itself.
fn acts(ch: char, next: Option<char>, quote: Option<char>) -> bool {
    ch != '$'
        || match next {
            None | Some(' ' | '\t' | '|' | ')') => false,
            next => quote.is_none() || next != quote,
        }
}

/// Whether a quote after this character begins a quotation. In the middle of
/// a word it may as well be an inch mark.
fn opens_a_quotation(previous: Option<char>) -> bool {
    previous.is_none_or(|ch| ch.is_whitespace() || "=~<>!,;|([{".contains(ch))
}

fn closing(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

fn opening(close: char) -> char {
    match close {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        other => other,
    }
}
