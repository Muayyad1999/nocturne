//! The bundled packs, and what is refused.

use std::path::Path;

use nocturne_identify::packs;

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data"))
}

#[test]
fn every_pack_passes_its_own_examples_and_whole_devices() {
    if let Err(refused) = packs::load(data()) {
        panic!("{refused}");
    }
}
