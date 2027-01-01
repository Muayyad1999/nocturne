//! `POE-01 B`, `POE-02 B`, `POE-03 C`: a name, one blank, and a letter.
//!
//! That is how somebody writes forty switches into a telephone. It is also how
//! somebody names the two halves of a stack, and nothing in the text says which
//! of the two it is. So it is asked, once for the whole list, and the answer
//! holds for the next list that looks like it.

use std::collections::{BTreeMap, HashSet};

use crate::ident::{Ref, RefKind, fold};
use crate::model::PlaceKind;

use super::around::Around;
use super::asks::NONE;
use super::grid::{Grid, Line, Separator, without_bullet};
use super::layout::could_be_a_heading;
use super::lexicon::{Sense, core, place_name, senses};
use super::profile::is_bare;
use super::role::{About, Plain, Role};
use super::types::{Choices, Question};

/// What the question is called, and what its answer is remembered under. No
/// heading is ever kept with a blank in it.
pub(super) const ASK: &str = "behind the blank";
const BUILDING: &str = "building";

/// A list in which the question stands, and the answer there is by now.
pub(super) struct Behind {
    /// How many lines above the list say what it is about.
    pub titles: usize,
    remembered: Option<&'static str>,
    answer: Option<String>,
}

impl Behind {
    /// Whether the question stands in this list.
    pub fn of(grid: &Grid, around: &Around<'_>, choices: &Choices) -> Option<Behind> {
        let is_about_things = matches!(choices.about, None | Some(About::Things));
        if !is_about_things || choices.separator.is_some() {
            return None;
        }
        let titles = stands_in(grid, around)?;
        let remembered =
            (around.remembered)(Some(ASK), ASK).map(|role| match role.is(Plain::Building) {
                true => BUILDING,
                false => NONE,
            });
        let answer = choices
            .answers
            .get(ASK)
            .filter(|answer| [BUILDING, NONE].contains(&answer.as_str()))
            .cloned();
        Some(Behind {
            titles,
            remembered,
            answer,
        })
    }

    pub fn is_a_building(&self) -> bool {
        self.answer.as_deref().or(self.remembered) == Some(BUILDING)
    }

    pub fn question(&self) -> Question {
        let question = Question::new("Is what stands behind the blank the building?")
            .or(BUILDING, "Yes, the building")
            .or(NONE, "No, it belongs to the name");
        match self.remembered {
            Some(answer) => question.taken(answer),
            None => question,
        }
    }
}

/// What somebody answered, as it is kept for the next list.
pub fn said_of_the_blank(answers: &BTreeMap<String, String>) -> Option<(&'static str, Role)> {
    let plain = match answers.get(ASK)?.as_str() {
        BUILDING => Plain::Building,
        NONE => Plain::Name,
        _ => return None,
    };
    Some((ASK, plain.into()))
}

/// The name, and the letter or number behind its last blank.
fn in_two(line: &Line) -> Option<(&str, &str)> {
    let mut cells = line.filled();
    let (Some((_, text)), None) = (cells.next(), cells.next()) else {
        return None;
    };
    let (name, last) = without_bullet(text.trim()).rsplit_once(' ')?;
    let is_a_name = name.contains(char::is_alphabetic)
        && name.contains(|ch: char| ch.is_numeric() || matches!(ch, '-' | '_'))
        && !name.contains([',', ';', ':', '='])
        && place_name(text).is_none();
    (is_a_name && is_bare(last)).then_some((name, last))
}

/// Whether every line that is no title has this shape, and what stands behind
/// the blank comes again in the list or is a building there is. Answers with
/// how many titles there are.
fn stands_in(grid: &Grid, around: &Around<'_>) -> Option<usize> {
    if grid.separator != Separator::Line || grid.columns != 1 {
        return None;
    }
    // Above such a list stands what it is about, in words.
    let is_title = |line: &&Line| {
        line.filled()
            .all(|(_, text)| !text.contains(char::is_numeric) && in_two(line).is_none())
    };
    let titles = grid.lines.iter().take(3).take_while(is_title).count();
    let mut names = HashSet::new();
    let mut which = Vec::new();
    for line in &grid.lines[titles..] {
        // Twice the same name with another letter: the letter tells them
        // apart, and belongs to them.
        let Some((_, last)) = in_two(line).filter(|(name, _)| names.insert(fold(name).key)) else {
            return None;
        };
        which.push(core(last));
    }
    if which.len() < 2 {
        return None;
    }
    let different: HashSet<&String> = which.iter().collect();
    let comes_again = different.len() < which.len() || {
        let buildings = buildings(around);
        different.iter().all(|core| buildings.contains(*core))
    };
    comes_again.then_some(titles)
}

/// Which the buildings are that there are: `b` for *Building B*.
fn buildings(around: &Around<'_>) -> HashSet<String> {
    let name = |of: Ref| around.records.name(&of);
    around
        .records
        .all(RefKind::Place)
        .into_iter()
        .filter_map(|of| place_name(&name(of)))
        .filter(|name| name.kind == PlaceKind::Building)
        .map(|name| name.core)
        .collect()
}

/// The same list with the letter in a column of its own.
pub(super) fn apart(grid: &mut Grid) {
    for line in &mut grid.lines {
        let two = in_two(line)
            .or_else(|| headings(line))
            .map(|(name, last)| vec![name.trim_end().to_owned(), last.to_owned()]);
        if let Some(two) = two {
            line.cells = two;
        }
    }
    grid.columns = 2;
    grid.separator = Separator::Spaces;
}

/// `Switch Building` above them, and not `Switches campus`: the answer was that
/// the letters are buildings.
fn headings(line: &Line) -> Option<(&str, &str)> {
    let (_, text) = line.filled().next()?;
    let (one, other) = text.trim().split_once(' ')?;
    let is_heading = |text: &str| could_be_a_heading(text) && senses(text).sure;
    let says_which = senses(other);
    let is_building = says_which.place() == Some(PlaceKind::Building)
        || says_which.place().is_none() && says_which.has(Sense::AnyPlace);
    (is_heading(one) && is_heading(other) && is_building).then_some((one, other))
}
