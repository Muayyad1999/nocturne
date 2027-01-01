//! One function a format, for every text that goes into it, whatever its
//! origin: typed, imported, a device's own name, what a neighbour announced.
//!
//! Nothing here asks whether a text is dangerous. It is written so that it
//! cannot be anything but text, and [`HOSTILE`] is run through all of them.

mod formats;
mod hostile;

pub use formats::{csv_cell, csv_row, html, ics, json_in_script, on_a_device, svg, wifi, zpl};
pub use hostile::HOSTILE;
