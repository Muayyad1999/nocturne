//! RouterOS: a configuration is menus that hold items, not lines of text.
//!
//! An item has properties, some menus go by the order of their items, some
//! items are always there and only ever set, and properties name other items.
//! Everything that is worked out for a router goes by that:
//!
//! * [`read`] reads an export, or what a person typed, into items, and keeps
//!   and names what it cannot read;
//! * [`menus`] is what is known of each menu, which is data (`menus.yaml`);
//! * [`value`] is how values are read, compared and written;
//! * [`state`] is a configuration that commands can be played on, which is how
//!   the result of a change is predicted;
//! * [`work`] works out the commands from one configuration to another, and
//!   what differs between two.

pub mod menus;
pub mod read;
pub mod state;
pub mod value;
pub mod work;

pub use state::Config;
pub use work::{Differences, Mode, Way, differences, work_out};
