//! The bundled packs, and what is refused.

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;

use nocturne_identify::{Packs, packs};

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
}

#[test]
fn every_pack_passes_its_own_examples_and_whole_devices() {
    if let Err(refused) = packs::load(data()) {
        panic!("{refused}");
    }
}

/// A registered name is compared whole, so one that the registry does not have
/// names nobody, and nobody would notice.
#[test]
fn every_registered_name_of_a_maker_stands_in_the_registry() {
    let path = data().join("../../nocturne-tools/data/oui.tsv.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    let registry: HashSet<String> = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split('\t').nth(1))
        .map(str::to_lowercase)
        .collect();
    assert!(registry.len() > 10_000, "the registry was read");
    let packs = Packs::built_in();
    let missing: Vec<String> = packs
        .makers()
        .flat_map(|maker| maker.mac.iter().map(move |name| (maker, name)))
        .filter(|(_, name)| !registry.contains(&name.to_lowercase()))
        .map(|(maker, name)| format!("{}: {name}", maker.id))
        .collect();
    assert!(missing.is_empty(), "not in the registry: {missing:#?}");
}
