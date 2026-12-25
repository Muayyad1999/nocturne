//! Port 2 before port 10, *Floor 9* before *Floor 10*.

use std::cmp::Ordering;

use super::fold;

/// A name as it is sorted: its letters and its numbers one after the other,
/// numbers by what they are worth. Made once a name, for `sort_by_cached_key`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InOrder {
    parts: Vec<Part>,
    /// Two names with the same parts are still in one order everywhere.
    text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    /// Without its leading zeros, and how many those were.
    Number(String, usize),
    Text(String),
}

impl Ord for Part {
    fn cmp(&self, other: &Part) -> Ordering {
        match (self, other) {
            // As text, a longer number is a greater one; so a serial number
            // of forty digits needs no arithmetic.
            (Part::Number(one, zeros), Part::Number(two, others)) => one
                .len()
                .cmp(&two.len())
                .then_with(|| one.cmp(two))
                .then_with(|| zeros.cmp(others)),
            (Part::Text(one), Part::Text(two)) => one.cmp(two),
            (Part::Number(..), Part::Text(_)) => Ordering::Less,
            (Part::Text(_), Part::Number(..)) => Ordering::Greater,
        }
    }
}

impl PartialOrd for Part {
    fn partial_cmp(&self, other: &Part) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The place of a name in a list a person reads.
pub fn in_order(text: &str) -> InOrder {
    let key = fold(text).key;
    let mut parts = Vec::new();
    let mut rest = key.as_str();
    while let Some(first) = rest.chars().next() {
        let number = first.is_ascii_digit();
        let end = rest
            .find(|ch: char| ch.is_ascii_digit() != number)
            .unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        rest = after;
        parts.push(if number {
            let worth = part.trim_start_matches('0');
            Part::Number(worth.to_owned(), part.len() - worth.len())
        } else {
            Part::Text(part.to_owned())
        });
    }
    InOrder {
        parts,
        text: text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn numbers_are_sorted_as_numbers_also_inside_names() {
        let sorted = |names: &[&str]| {
            let mut names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
            names.sort_by_cached_key(|name| in_order(name));
            names
        };
        assert_eq!(
            sorted(&["Gi1/0/10", "Gi1/0/2", "Gi2/0/1", "Gi1/0/1"]),
            ["Gi1/0/1", "Gi1/0/2", "Gi1/0/10", "Gi2/0/1"]
        );
        assert_eq!(
            sorted(&["Floor 10", "floor 9", "Floor 1", "Basement"]),
            ["Basement", "Floor 1", "floor 9", "Floor 10"]
        );
        assert_eq!(
            sorted(&["SW-B10", "sw b2", "SW-A"]),
            ["SW-A", "sw b2", "SW-B10"]
        );
        assert_eq!(
            sorted(&[
                "Room 007",
                "Room 7",
                "Room 99999999999999999999999",
                "Room 8"
            ]),
            [
                "Room 7",
                "Room 007",
                "Room 8",
                "Room 99999999999999999999999"
            ]
        );
        assert_eq!(sorted(&["2", "10", "a"]), ["2", "10", "a"]);
    }
}
