//! Text that becomes operations: `places.read`.
//!
//! Empty until its piece of D1 fills it. The rows it makes go onto the shelf
//! of the door (`Door::shelf`, [`crate::door::shelf`]) and wait there for an
//! hour; `places.apply {reading}` takes them from it. What they would do is
//! the door's to say: [`crate::door::apply`] with `dry_run`. The method is
//! registered through [`crate::out::add`], with its mark.

use nocturne_app::AppBuilder;

pub fn init(_builder: &mut AppBuilder) {}
