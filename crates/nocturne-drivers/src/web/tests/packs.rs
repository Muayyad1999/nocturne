//! `packs.txt` is a copy of names that another crate has. Engines do not link
//! to each other, so the copy is held against the original wherever both are
//! in the tree.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_yaml_ng::Value as Yaml;

#[test]
fn the_names_of_the_packs_are_the_ones_the_identification_has() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../nocturne-identify");
    if !engine.exists() {
        println!("skipped: crates/nocturne-identify is not in this tree yet");
        return;
    }
    // From here on a file that is not there is a failure and no reason to skip.
    let read = |name: &str| std::fs::read_to_string(engine.join("data").join(name)).expect(name);
    let (makers, asks) = (read("makers.yaml"), read("asks.yaml"));
    let mut ours: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut finders: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut section = "";
    for line in include_str!("../packs.txt").lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            section = line;
            continue;
        }
        let mut names = line.split_whitespace().map(str::to_string);
        if section == "finders" {
            let finder = names.next().expect("a finder");
            finders.insert(finder, names.collect());
        } else {
            ours.entry(section).or_default().extend(names);
        }
    }

    let makers: Yaml = serde_yaml_ng::from_str(&makers).expect("YAML");
    let theirs: BTreeSet<String> = makers["makers"]
        .as_mapping()
        .map(|all| {
            all.keys()
                .filter_map(Yaml::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| {
            makers["makers"]
                .as_sequence()
                .expect("makers")
                .iter()
                .map(|maker| maker["id"].as_str().expect("an id").to_string())
                .collect()
        });
    pretty_assertions::assert_eq!(ours["makers"], theirs);

    let asks: Yaml = serde_yaml_ng::from_str(&asks).expect("YAML");
    let theirs: BTreeMap<String, BTreeSet<String>> = asks["finders"]
        .as_sequence()
        .expect("finders")
        .iter()
        .map(|finder| {
            let mut fields: BTreeSet<String> = finder["fields"]
                .as_mapping()
                .expect("fields")
                .keys()
                .filter_map(Yaml::as_str)
                .map(str::to_string)
                .collect();
            if finder.get("state").is_some() {
                fields.insert("maker.state".into());
            }
            (finder["id"].as_str().expect("an id").to_string(), fields)
        })
        .collect();
    pretty_assertions::assert_eq!(finders, theirs);
}
