//! Every camera and recorder in one list, with its number, its name, and the
//! switch, port and building it hangs on.
//!
//! Specification: `docs/dev/spec-cameras.md` (conventions:
//! `docs/dev/features/README.md`).
//!
//! A camera is a device of the inventory whose `role` is `camera`,
//! `recorder`, `encoder` or `intercom`; there is no second list. What a
//! person writes about it that no other device has (its number, what it looks
//! at, which box it hangs on) is a [`model::Camera`] beside that device.
//! **Where it is, is never written here**: [`place`] asks for it each time, so
//! that one corrected building corrects every camera behind that switch.
//!
//! Nothing in this crate signs in to a camera, and nothing in it changes one.
//!
//! One folder a module, one module a delivery's piece of work, so that no two
//! of them edit the same file. Those whose delivery has not been built yet
//! register nothing.

pub mod accounts;
pub mod add;
pub mod arming;
pub mod ask;
pub mod attach;
pub mod back;
pub mod bridge;
pub mod cases;
pub mod changed;
pub mod clips;
pub mod clocks;
pub mod cones;
pub mod copies;
pub mod cost;
pub mod coverage;
pub mod db;
pub mod differs;
pub mod disk;
pub mod events;
pub mod film;
pub mod firmware;
pub mod guards;
pub mod handout;
pub mod health;
pub mod history;
pub mod holding;
pub mod house;
pub mod import;
pub mod inbox;
pub mod joins;
pub mod lamps;
pub mod list;
pub mod load;
pub mod many;
pub mod marks;
pub mod model;
pub mod moves;
pub mod names;
pub mod night;
pub mod one;
pub mod onsite;
pub mod open;
pub mod papers;
pub mod patterns;
pub mod place;
pub mod reach;
pub mod read;
pub mod recorded;
pub mod recorders;
pub mod reference;
pub mod remedies;
pub mod replace;
pub mod rounds;
pub mod rules;
pub mod save;
pub mod say;
pub mod search;
pub mod settings;
pub mod setup;
pub mod sheet;
pub mod signin;
pub mod standing;
pub mod steer;
pub mod still;
pub mod talk;
pub mod templates;
pub mod tours;
pub mod uses;
pub mod usual;
pub mod views;
pub mod visit_sheet;
pub mod watch;
pub mod watched;
pub mod why;
pub mod witness;
pub mod words;
pub mod wrong;

/// Register this feature's settings, tables, RPC methods and watcher.
pub fn init(builder: &mut nocturne_app::AppBuilder) {
    // First: every other module reads the records.
    db::init(builder);
    changed::init(builder);
    place::init(builder);
    search::init(builder);
    say::init(builder);
    list::init(builder);
    one::init(builder);
    save::init(builder);
    add::init(builder);
    import::init(builder);

    signin::init(builder);
    read::init(builder);
    still::init(builder);
    holding::init(builder);
    words::init(builder);
    lamps::init(builder);
    coverage::init(builder);
    open::init(builder);
    moves::init(builder);
    names::init(builder);
    history::init(builder);
    why::init(builder);
    recorders::init(builder);
    attach::init(builder);
    guards::init(builder);
    differs::init(builder);
    load::init(builder);
    watch::init(builder);
    watched::init(builder);
    witness::init(builder);
    usual::init(builder);
    clocks::init(builder);
    health::init(builder);
    visit_sheet::init(builder);
    settings::init(builder);
    copies::init(builder);
    remedies::init(builder);
    cost::init(builder);
    views::init(builder);
    tours::init(builder);
    back::init(builder);
    recorded::init(builder);
    clips::init(builder);
    marks::init(builder);
    cases::init(builder);
    handout::init(builder);
    film::init(builder);
    disk::init(builder);
    many::init(builder);
    templates::init(builder);
    joins::init(builder);
    setup::init(builder);
    replace::init(builder);
    reference::init(builder);
    night::init(builder);
    reach::init(builder);
    bridge::init(builder);
    events::init(builder);
    inbox::init(builder);
    rules::init(builder);
    arming::init(builder);
    wrong::init(builder);
    ask::init(builder);
    steer::init(builder);
    talk::init(builder);
    uses::init(builder);
    firmware::init(builder);
    house::init(builder);
    accounts::init(builder);
    sheet::init(builder);
    patterns::init(builder);
    onsite::init(builder);
    rounds::init(builder);
    cones::init(builder);
    papers::init(builder);
    standing::init(builder);
}
