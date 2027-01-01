//! What the tests of this crate share: the whole devices of the packs as
//! observations, and a generator of chance that says the same every time.
#![allow(dead_code)]

use nocturne_identify::{Observation, Question};
use serde_yaml_ng::Value;

pub const NOW: i64 = 1_766_600_000_000;

/// Each whole device of the packs, by name.
pub fn devices() -> Vec<(String, Vec<Observation>)> {
    ["plan", "published"]
        .iter()
        .flat_map(|file| {
            let file = format!("{}/data/cases/{file}.yaml", env!("CARGO_MANIFEST_DIR"));
            let text = std::fs::read_to_string(file).unwrap();
            let sheet: Value = serde_yaml_ng::from_str(&text).unwrap();
            sheet["cases"].as_sequence().unwrap().clone()
        })
        .map(|case| {
            let login: Vec<&str> = case["login"]
                .as_sequence()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let seen = case["sees"]
                .as_mapping()
                .unwrap()
                .iter()
                .map(|(field, value)| {
                    let field = field.as_str().unwrap();
                    let value = serde_json::to_value(value).unwrap();
                    let seen = Observation::value(field, value, NOW, "192.0.2.31");
                    if login.contains(&field) {
                        seen.signed_in("cred_1")
                    } else {
                        seen
                    }
                })
                .collect();
            (case["name"].as_str().unwrap().to_owned(), seen)
        })
        .collect()
}

/// One thing seen now.
pub fn seen(field: &str, value: impl Into<serde_json::Value>) -> Observation {
    Observation::value(field, value, NOW, "192.0.2.31")
}

pub const PLAIN: &[Question] = &[
    Question::Kind,
    Question::Brand,
    Question::Builder,
    Question::Model,
    Question::Serial,
    Question::Firmware,
];

/// Numbers that look like chance and are the same in every run (splitmix64):
/// a failure somebody sees is a failure everybody can repeat.
pub struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }

    pub fn of<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.below(list.len())]
    }
}
