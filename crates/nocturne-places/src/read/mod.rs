//! Text that becomes operations: `places.read`.
//!
//! Empty until its piece of D1 fills it. What it finds here:
//!
//! * **Names.** `crate::picture::now(&app)` is everything as it is at this
//!   moment, and its `view()` is a [`nocturne_cabling::ident::Names`]: the
//!   same the engine's tests make of a handful of rows
//!   (`nocturne_cabling::testing`).
//! * **The shelf.** The rows it makes go onto the shelf of the door
//!   ([`crate::door::shelf`]) and wait there for an hour; `places.apply
//!   {reading}` takes them down again, with what the person changed.
//! * **What the rows would do** is the door's to say, and nobody else's:
//!   [`crate::door::apply`] with a [`crate::door::Request`] that has `dry_run`
//!   and `how: import`. Each answer has the number `n` of its row.
//! * **The way out.** The method is registered through [`crate::out::add`],
//!   with its mark.

use nocturne_app::AppBuilder;

pub fn init(_builder: &mut AppBuilder) {}
