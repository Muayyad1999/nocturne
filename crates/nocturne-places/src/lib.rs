//! Where everything is: buildings, closets, racks, ports and cables, whatever
//! is plugged into them, and whether that is still true.
//!
//! Specification: `docs/dev/spec-physical.md`; in short
//! `docs/dev/features/places.md`. The records, the operations and every rule
//! about them are the engine `nocturne-cabling`; here is what an engine must
//! not have: the application, a database, a clock.
//!
//! Three kinds of fact, never mixed:
//!
//! | | written by | lives in | changed by |
//! |---|---|---|---|
//! | **written** | a person | `places_record` | [`door`], and nothing else |
//! | **seen** | a device | collected documents, `places_seen_*` | the next reading |
//! | **follows** | arithmetic over both | nowhere | either |
//!
//! * [`door`] is the only way a record changes, whoever asks: one preview, one
//!   history, one Undo, one line in the audit trail and one event.
//! * [`picture`] answers every question from memory. Its half with the records
//!   is replaced inside the door's lock, after the commit and before the
//!   answer, so whoever wrote something finds it there.
//! * [`out`] is the only way an answer leaves: a method is registered through
//!   it, with the right it takes and which of its parameters name records, and
//!   what this caller may not see is taken out there and said.

#![forbid(unsafe_code)]

use nocturne_app::AppBuilder;

// What the others stand on.
pub mod door;
pub mod ops;
pub mod out;
pub mod picture;
pub mod settings;

// D1: the tree, a place, whom to call, where something is, Review
pub mod contacts;
pub mod mine;
pub mod read;
pub mod review;
pub mod search;
pub mod secret;
pub mod tree;
pub mod r#where;
// D3: what was seen, boxes, the card, what leads where
pub mod card;
pub mod leads;
pub mod seen;
pub mod unmanaged;
// D4: the port test, and what vanished together
pub mod porttest;
pub mod vanished;
// D5: cables, their ways, what they are for
pub mod cables;
pub mod practice;
pub mod proposals;
pub mod replace;
pub mod trace;
pub mod uses;
// D6: racks, and what models there are
pub mod models;
pub mod racks;
// D7: photographs and floor plans
pub mod photos;
pub mod plans;
// D8: written beside seen
pub mod differences;
pub mod ring;
pub mod truth;
pub mod walks;
// D9: codes and labels
pub mod codes;
pub mod labels;
// D10: in and out
pub mod export;
pub mod import;
pub mod patterns;
pub mod remote;
pub mod reports;
// D11: tickets
pub mod tickets;
// D12: in the closet
pub mod onsite;
// D13: a technician without an account, the sign on the door
pub mod sign;
pub mod visit;
// D15: act on a port
pub mod actions;
// D16: power, and what still fits
pub mod power;
pub mod room;
// D17: strands and splices
pub mod fibre;
// D18: reads for you
pub mod suggest;

/// What every module registers. One line a module, there from the start, so a
/// delivery fills its folder and nobody touches this list.
const MODULES: &[fn(&mut AppBuilder)] = &[
    settings::init,
    picture::init,
    out::init,
    ops::init,
    door::init,
    // D1
    tree::init,
    contacts::init,
    secret::init,
    mine::init,
    read::init,
    r#where::init,
    search::init,
    review::init,
    // D3
    seen::init,
    unmanaged::init,
    card::init,
    leads::init,
    // D4
    porttest::init,
    vanished::init,
    // D5
    cables::init,
    trace::init,
    uses::init,
    proposals::init,
    replace::init,
    practice::init,
    // D6
    racks::init,
    models::init,
    // D7
    photos::init,
    plans::init,
    // D8
    differences::init,
    truth::init,
    walks::init,
    ring::init,
    // D9
    codes::init,
    labels::init,
    // D10
    import::init,
    remote::init,
    export::init,
    reports::init,
    patterns::init,
    // D11
    tickets::init,
    // D12
    onsite::init,
    // D13
    visit::init,
    sign::init,
    // D15
    actions::init,
    // D16
    power::init,
    room::init,
    // D17
    fibre::init,
    // D18
    suggest::init,
];

/// Register everything this feature has.
pub fn init(builder: &mut AppBuilder) {
    for module in MODULES {
        module(builder);
    }
}
