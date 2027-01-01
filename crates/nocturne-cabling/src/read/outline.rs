//! Lines that stand further from the edge the deeper they are.

use std::net::Ipv4Addr;

use crate::ident::{Names, RefKind, fold, split_path};
use crate::model::PlaceKind;

use super::grid::{Grid, Line, Separator, without_bullet};
use super::layout::{Layout, is_a_place};
use super::lexicon::{kind_by_name, place_name, thing_kind};

/// A line of an outline: how deep it is, and what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub depth: u32,
    pub text: String,
    /// What it is by what stands in it: `Head office` with buildings in it is
    /// a site, whatever its name sounds like.
    pub holds: Option<PlaceKind>,
}

/// Says of every line what the lines right below it make of it.
pub(super) fn by_what_is_in_it(entries: &mut [Entry]) {
    // From the end, so that what is in a line is known before the line is.
    let mut open: Vec<(u32, Option<PlaceKind>)> = Vec::new();
    for entry in entries.iter_mut().rev() {
        let mut holds = None;
        while let Some((_, kind)) = open.pop_if(|(depth, _)| *depth > entry.depth) {
            holds = match kind {
                Some(PlaceKind::Building) => Some(PlaceKind::Site),
                Some(PlaceKind::Floor) => holds.or(Some(PlaceKind::Building)),
                _ => holds,
            };
        }
        entry.holds = holds;
        let kind = place_name(&entry.text).map(|name| name.kind).or(holds);
        open.push((entry.depth, kind));
    }
}

/// `2.1 Floor 1`: what its number says about where it belongs.
fn numbered(text: &str) -> Option<(u32, &str)> {
    let (number, rest) = text.split_once(char::is_whitespace)?;
    let plain = number.trim_end_matches(['.', ')']);
    let parts: Vec<&str> = plain.split('.').collect();
    let is_number = parts
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    // `2 Floor` is no number before a name, `2. Floor` and `2.1 Floor` are.
    let is_marked = parts.len() > 1 || plain.len() < number.len();
    (is_number && is_marked && !rest.trim().is_empty())
        .then(|| (u32::try_from(parts.len()).unwrap_or(0), rest.trim()))
}

/// The lines of a list with one text in each.
pub(super) fn entries<'g>(lines: impl Iterator<Item = &'g Line> + Clone) -> Vec<Entry> {
    let text_of = |line: &'g Line| {
        line.filled()
            .next()
            .map(|(_, text)| without_bullet(text.trim()).trim())
            .unwrap_or_default()
    };
    // All of them have a number, or the numbers are names.
    // `10.0.2.2 Building A` under `10.0.2.1 Building A` is no such number: a
    // tree has something above its fourth level.
    let begins_with_an_address = |line: &'g Line| {
        let first = text_of(line).split_whitespace().next();
        first.is_some_and(|word| word.parse::<Ipv4Addr>().is_ok())
    };
    let by_number = lines.clone().count() > 1
        && lines.clone().all(|line| numbered(text_of(line)).is_some())
        && !lines.clone().all(begins_with_an_address);
    lines
        .map(|line| {
            let text = text_of(line);
            let (depth, text) = match numbered(text).filter(|_| by_number) {
                Some((depth, rest)) => (depth, rest),
                None => (line.indent, text),
            };
            Entry {
                depth,
                text: text.trim_end_matches(':').trim_end().to_owned(),
                holds: None,
            }
        })
        .collect()
}

/// Whether every row has one text, whatever column it stands in.
pub(super) fn is_single(grid: &Grid, layout: &Layout) -> bool {
    grid.separator == Separator::Line
        || layout.rows.len() > 1
            && layout
                .rows
                .iter()
                .all(|(at, _)| grid.lines[*at].filled().count() == 1)
}

/// What is a thing and no place, by what is written or by its name.
pub(super) fn is_a_thing(names: &dyn Names, text: &str) -> bool {
    let known = fold(text)
        .keys()
        .flat_map(|key| names.called(key))
        .any(|known| known.of.is(RefKind::Gear));
    known
        || place_name(text).is_none()
            && (kind_by_name(text).is_some() || thing_kind(text).is_some())
}

/// Whether a list of single lines is a list of places.
pub(super) fn is_one(grid: &Grid, layout: &Layout, names: &dyn Names) -> bool {
    if !is_single(grid, layout) {
        return false;
    }
    let lines = layout.rows.iter().map(|(at, _)| &grid.lines[*at]);
    let entries = entries(lines);
    if entries.is_empty() {
        return false;
    }
    let count =
        |holds: &dyn Fn(&Entry) -> bool| entries.iter().filter(|entry| holds(entry)).count();
    let things = count(&|entry| is_a_thing(names, &entry.text));
    let places = count(&|entry| {
        let parts = split_path(&entry.text);
        is_a_place(names, &entry.text)
            || parts.len() > 1 && parts.iter().any(|part| place_name(part).is_some())
    });
    let first = entries[0].depth;
    let is_indented = entries.iter().any(|entry| entry.depth > first);
    if things * 5 > entries.len() {
        return false;
    }
    places * 10 >= entries.len() * 6 || is_indented && places * 10 >= entries.len() * 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Handful;
    use pretty_assertions::assert_eq;

    fn read(text: &str) -> (Vec<Entry>, bool) {
        let names = Handful::new();
        let grid = Grid::of(text, None).unwrap();
        let layout = Layout::of(&grid, &names, None);
        let is_one = is_one(&grid, &layout, &names);
        let lines = layout.rows.iter().map(|(at, _)| &grid.lines[*at]);
        (entries(lines), is_one)
    }

    #[test]
    fn a_tree_is_told_from_a_list_of_switches() {
        for (text, places) in [
            ("Building A\n  Floor 1\n    Closet 1A\n  Floor 2", true),
            ("1. Building A\n1.1 Floor 1\n1.2 Floor 2\n2. Gym", true),
            ("- Library\n  - Ground floor\n  - Reading room", true),
            ("Building A / Floor 1\nBuilding A / Floor 2", true),
            ("SW-1\nSW-2\nSW-3", false),
            ("Building A\n  SW-1\n  SW-2\nBuilding B\n  SW-3", false),
        ] {
            assert_eq!(read(text).1, places, "{text}");
        }
    }

    #[test]
    fn numbers_before_the_names_say_how_deep() {
        let (entries, _) = read("1. Building A\n1.1 Floor 1\n1.1.1 Closet 1A\n2. Gym");
        let said: Vec<_> = entries
            .iter()
            .map(|entry| (entry.depth, entry.text.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                (1, "Building A"),
                (2, "Floor 1"),
                (3, "Closet 1A"),
                (1, "Gym")
            ]
        );
        // A house number is no such number.
        assert_eq!(
            read("12 Main Street\n14 Main Street").0[0].text,
            "12 Main Street"
        );
    }
}
