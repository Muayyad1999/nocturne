//! What a place is, guessed from what it is called.

use crate::model::PlaceKind;

use super::fold;

/// Words that name a kind, folded. The beginning of a word counts, so
/// `Gebäudeteil` is a building too.
const WORDS: &[(&str, PlaceKind)] = &[
    ("site", PlaceKind::Site),
    ("campus", PlaceKind::Site),
    ("branch", PlaceKind::Site),
    ("standort", PlaceKind::Site),
    ("headquarter", PlaceKind::Site),
    ("building", PlaceKind::Building),
    ("bldg", PlaceKind::Building),
    ("gebaude", PlaceKind::Building),
    ("gebaeude", PlaceKind::Building),
    ("haus", PlaceKind::Building),
    ("house", PlaceKind::Building),
    ("block", PlaceKind::Building),
    ("tower", PlaceKind::Building),
    ("warehouse", PlaceKind::Building),
    ("hall", PlaceKind::Building),
    ("halle", PlaceKind::Building),
    ("floor", PlaceKind::Floor),
    ("level", PlaceKind::Floor),
    ("etage", PlaceKind::Floor),
    ("stock", PlaceKind::Floor),
    ("basement", PlaceKind::Floor),
    ("attic", PlaceKind::Floor),
    ("roof", PlaceKind::Floor),
    ("closet", PlaceKind::Closet),
    ("idf", PlaceKind::Closet),
    ("mdf", PlaceKind::Closet),
    ("comms", PlaceKind::Closet),
    ("telecom", PlaceKind::Closet),
    ("verteiler", PlaceKind::Closet),
    ("server", PlaceKind::Closet),
    ("rack", PlaceKind::Rack),
    ("cabinet", PlaceKind::Rack),
    ("schrank", PlaceKind::Rack),
    ("mast", PlaceKind::Mast),
    ("pole", PlaceKind::Mast),
    ("antenna", PlaceKind::Mast),
    ("store", PlaceKind::Store),
    ("storage", PlaceKind::Store),
    ("lager", PlaceKind::Store),
    ("spares", PlaceKind::Store),
    ("gate", PlaceKind::Outdoor),
    ("yard", PlaceKind::Outdoor),
    ("parking", PlaceKind::Outdoor),
    ("garden", PlaceKind::Outdoor),
    ("street", PlaceKind::Outdoor),
    ("room", PlaceKind::Room),
    ("office", PlaceKind::Room),
    ("raum", PlaceKind::Room),
    ("zimmer", PlaceKind::Room),
    ("lab", PlaceKind::Room),
    ("lobby", PlaceKind::Room),
    ("corridor", PlaceKind::Area),
    ("area", PlaceKind::Area),
    ("zone", PlaceKind::Area),
    ("wing", PlaceKind::Area),
];

/// The kind a new place most likely is: by a word in its name, else what
/// usually stands under `parent`. A guess, shown before it is written and
/// changed with one key.
pub fn guess_kind(name: &str, parent: Option<PlaceKind>) -> PlaceKind {
    let words: Vec<String> = name
        .split(|ch: char| !ch.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(|word| fold(word).key)
        .collect();
    let by_word = |exact: bool| {
        words.iter().find_map(|word| {
            WORDS
                .iter()
                .find(|(known, _)| {
                    if exact {
                        word == known
                    } else {
                        known.len() >= 4 && word.starts_with(known)
                    }
                })
                .map(|(_, kind)| *kind)
        })
    };
    if let Some(kind) = by_word(true).or_else(|| by_word(false)) {
        return kind;
    }
    match parent {
        None => PlaceKind::Building,
        Some(PlaceKind::Site) => PlaceKind::Building,
        Some(PlaceKind::Building) => PlaceKind::Floor,
        Some(PlaceKind::Closet | PlaceKind::Store) => PlaceKind::Rack,
        Some(PlaceKind::Mast | PlaceKind::Outdoor) => PlaceKind::Area,
        Some(PlaceKind::Floor | PlaceKind::Room | PlaceKind::Area | PlaceKind::Rack) => {
            PlaceKind::Room
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_what_the_place_is() {
        for (name, kind) in [
            ("Building D", PlaceKind::Building),
            ("Gebäude 4", PlaceKind::Building),
            ("Gebaeudeteil Nord", PlaceKind::Building),
            ("Floor 1", PlaceKind::Floor),
            ("2nd floor", PlaceKind::Floor),
            ("Closet 2A", PlaceKind::Closet),
            ("Server room", PlaceKind::Closet),
            ("Store room", PlaceKind::Store),
            ("Rack 1", PlaceKind::Rack),
            ("Branch 014", PlaceKind::Site),
            ("Room 114", PlaceKind::Room),
            ("Warehouse", PlaceKind::Building),
        ] {
            assert_eq!(guess_kind(name, None), kind, "{name}");
        }
        assert_eq!(
            guess_kind("A", None),
            PlaceKind::Building,
            "at the top: a building"
        );
        assert_eq!(guess_kind("2", Some(PlaceKind::Building)), PlaceKind::Floor);
        assert_eq!(guess_kind("114", Some(PlaceKind::Floor)), PlaceKind::Room);
        assert_eq!(guess_kind("1", Some(PlaceKind::Closet)), PlaceKind::Rack);
    }
}
