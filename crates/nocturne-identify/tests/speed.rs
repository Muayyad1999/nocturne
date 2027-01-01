//! How long it takes. Only a release build is held to a time, because only it
//! is what people run; a debug build goes through the same steps with less.

mod common;

use std::time::{Duration, Instant};

use common::{NOW, devices};
use nocturne_identify::Packs;

/// Things that are identified again when a pack changes.
const THINGS: usize = if cfg!(debug_assertions) { 200 } else { 20_000 };

fn held_to(what: &str, took: Duration, limit: Duration) {
    println!("{what}: {took:?}");
    if !cfg!(debug_assertions) {
        assert!(took < limit, "{what} took {took:?}, and may take {limit:?}");
    }
}

#[test]
fn a_whole_network_is_identified_again_within_a_second() {
    let start = Instant::now();
    let packs = Packs::built_in();
    held_to("reading the packs", start.elapsed(), Duration::from_secs(1));

    // No two things are quite alike, so nothing is saved by having seen one.
    let mut things = Vec::new();
    for (at, (_, seen)) in devices().iter().cycle().take(THINGS).enumerate() {
        let mut seen = seen.clone();
        seen.push(common::seen("dhcp.host_name", format!("thing-{at}")));
        seen.push(common::seen(
            "http.title",
            format!("{at} - Login to the device"),
        ));
        things.push(seen);
    }
    // The first one pays for the automatons, which are made when needed.
    let start = Instant::now();
    packs.identify(&things[0], NOW);
    held_to("the first", start.elapsed(), Duration::from_secs(1));

    let mut longest = Duration::ZERO;
    let start = Instant::now();
    for seen in &things {
        let one = Instant::now();
        let identity = packs.identify(seen, NOW);
        longest = longest.max(one.elapsed());
        assert!(!identity.pack.is_empty());
    }
    held_to("all of them", start.elapsed(), Duration::from_secs(1));
    println!("the longest single one: {longest:?}");
}
