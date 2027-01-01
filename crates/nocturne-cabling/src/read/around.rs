//! The small view of the records that a list is compared with.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use crate::ident::{Form, Known, Names, Nearest, Ports, Ref, RefKind};
use crate::model::{GearKind, Row};

use super::cell::Day;
use super::role::Role;
use super::types::Field;

/// What the inventory says of a device. What it does not know is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub address: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
}

/// What a list has to know of the records beyond what a name means.
pub trait Records: Names {
    /// Everything of a kind that can be meant in a list: the real things for
    /// a real list, those of a lab for that lab.
    fn all(&self, kind: RefKind) -> Vec<Ref>;

    /// The cables of a thing.
    fn cables(&self, gear: &Ref) -> Vec<Ref>;

    /// The cables in one socket.
    fn in_socket(&self, port: &Ref) -> Vec<Ref>;

    /// What the inventory knows, where it is a device of it.
    fn device(&self, gear: &Ref) -> Option<Device>;

    /// What it is, by what was written or by what was found out.
    fn kind(&self, gear: &Ref) -> GearKind;

    /// One line that tells it from another of the same name: where it is, what
    /// it is.
    fn line(&self, of: &Ref) -> Option<String>;
}

/// What a list is read with.
pub struct Around<'a> {
    pub records: &'a dyn Records,
    /// The fields of one's own there are.
    pub fields: &'a [Field],
    /// What things are for, by id and name (Settings).
    pub uses: &'a [(String, String)],
    /// What a column of such a heading was taken as before, first with all
    /// headings of the table, then with this one alone.
    pub remembered: &'a dyn Fn(Option<&str>, &str) -> Option<Role>,
    /// The moment a day begins, where this runs.
    pub begins: &'a dyn Fn(Day) -> i64,
}

/// The records, with the nearest names worked out here: a list asks for far
/// more of them than a person does, and mostly for the same.
pub(super) struct Near<'a> {
    pub records: &'a dyn Records,
    forms: OnceCell<Vec<(Form, Known)>>,
    known: RefCell<HashMap<(String, Vec<RefKind>), Vec<Known>>>,
}

impl<'a> Near<'a> {
    pub fn of(records: &'a dyn Records) -> Near<'a> {
        Near {
            records,
            forms: OnceCell::new(),
            known: RefCell::new(HashMap::new()),
        }
    }

    /// Every name there is, once. Made when the first name leads to nothing.
    fn forms(&self) -> &[(Form, Known)] {
        self.forms.get_or_init(|| {
            [RefKind::Place, RefKind::Gear, RefKind::Contact]
                .into_iter()
                .flat_map(|kind| self.records.all(kind))
                .flat_map(|of| {
                    let name = self.records.name(&of);
                    let mut names = vec![name.clone()];
                    if let Some(row) = self.records.row(&of)
                        && let Some(rec) = row.body.rec()
                    {
                        names.extend(rec.aliases.iter().map(|alias| alias.name.clone()));
                        names.push(rec.name.clone());
                    }
                    names.sort();
                    names.dedup();
                    names
                        .into_iter()
                        .filter(|name| !name.is_empty())
                        .map(move |name| {
                            let known = Known {
                                of: of.clone(),
                                by: crate::ident::By::Name,
                                text: name.clone(),
                                until: None,
                                state: crate::model::GearState::InPlace,
                                closed: false,
                            };
                            (Form::of(&name), known)
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        })
    }
}

/// Whether one name can be the other, written wrong. In a list of switches
/// SW-B2 is no slip for SW-A2, nor Room 12 for Room 13: people count with
/// numbers and single letters, and mistype words.
fn is_a_slip(text: &str, name: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        let mut last = None;
        for ch in text.chars() {
            let sort = (ch.is_alphabetic(), ch.is_numeric());
            if sort == (false, false) {
                last = None;
                continue;
            }
            match words.last_mut().filter(|_| last == Some(sort)) {
                Some(word) => word.push(ch),
                None => words.push(ch.to_string()),
            }
            last = Some(sort);
        }
        words
            .iter()
            .map(|word| {
                let key = crate::ident::fold(word).key;
                match key.trim_start_matches('0') {
                    "" => key,
                    plain => plain.to_owned(),
                }
            })
            .collect()
    };
    let (one, other) = (words(text), words(name));
    let is_number = |word: &String| word.chars().all(char::is_numeric);
    let numbers = |words: &[String]| -> Vec<String> {
        words
            .iter()
            .filter(|word| is_number(word))
            .cloned()
            .collect()
    };
    if numbers(&one) != numbers(&other)
        || super::lexicon::is_below(text) != super::lexicon::is_below(name)
    {
        return false;
    }
    let long = |word: &str| word.chars().count() >= 4;
    if one.len() == other.len() {
        return one
            .iter()
            .zip(&other)
            .all(|(one, other)| one == other || long(one) && long(other));
    }
    // Written together or apart: then the letters as a whole count.
    let letters = |words: &[String]| -> String {
        words
            .iter()
            .filter(|word| !is_number(word))
            .cloned()
            .collect()
    };
    long(&letters(&one)) && long(&letters(&other))
}

impl Names for Near<'_> {
    fn called(&self, key: &str) -> Vec<Known> {
        self.records.called(key)
    }

    fn canonical(&self, of: &Ref) -> Option<Ref> {
        self.records.canonical(of)
    }

    fn row(&self, of: &Ref) -> Option<Arc<Row>> {
        self.records.row(of)
    }

    fn name(&self, of: &Ref) -> String {
        self.records.name(of)
    }

    fn inside(&self, of: &Ref) -> Option<Ref> {
        self.records.inside(of)
    }

    fn lab(&self, of: &Ref) -> Option<String> {
        self.records.lab(of)
    }

    fn ports(&self, gear: &Ref) -> Ports {
        self.records.ports(gear)
    }

    fn nearest(&self, text: &str, kinds: &[RefKind]) -> Vec<Known> {
        let key = (crate::ident::fold(text).key, kinds.to_vec());
        if let Some(known) = self.known.borrow().get(&key) {
            return known.clone();
        }
        let mut nearest = Nearest::to(Form::of(text));
        for (form, known) in self.forms() {
            if kinds.contains(&known.of.kind()) {
                nearest.offer(form, || known.clone());
            }
        }
        let mut found: Vec<Known> = Vec::new();
        for known in nearest.found() {
            if is_a_slip(text, &known.text) && !found.iter().any(|other| other.of == known.of) {
                found.push(known);
            }
        }
        self.known.borrow_mut().insert(key, found.clone());
        found
    }
}

#[cfg(test)]
mod tests {
    use super::is_a_slip;

    #[test]
    fn a_neighbour_in_a_numbered_row_is_no_slip() {
        for (text, name) in [
            ("SW-A2", "SW-B2"),
            ("SW-B1", "SW-B2"),
            ("Building D", "Building B"),
            ("Room 12", "Room 13"),
            ("CAM-101", "CAM-1010"),
            ("Floor -1", "Floor 1"),
        ] {
            assert!(!is_a_slip(text, name), "{text}, {name}");
        }
        for (text, name) in [
            ("SW-COER", "SW-CORE"),
            ("SWCOER", "SW-CORE"),
            ("Bilding B", "Building B"),
            ("Libary", "Library"),
            ("Omar Hadad", "Omar Haddad"),
            ("SW-CROE-02", "SW-CORE-2"),
        ] {
            assert!(is_a_slip(text, name), "{text}, {name}");
        }
    }
}
