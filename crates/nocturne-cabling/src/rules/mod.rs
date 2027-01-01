//! What stops an operation, what needs a reason, and what is only said.
//!
//! A rule is a plain function over what it is told; the door
//! (`nocturne-places`) finds the facts and asks. A [`Problem`] is a sentence
//! for a person, a word for a program ([`Code`]), and where there is a way
//! out of it, the operation that takes it.

mod cord;
mod explained;
mod marks;
mod name;
mod problem;
mod secret;

pub use cord::{CordFacts, FIXED_AT_MOST_MM, Glass, WAY_AT_MOST_MM, cord, way_too_long};
pub use explained::{
    Expected, Explained, Heard, Learnt, Medium, OnPort, explained, inherits, leads_on, medium,
};
pub use marks::{port_marks, touched, voltage};
pub use name::{clean_name, clean_note, listing};
pub use problem::{Candidate, Code, Level, Offer, Problem};
pub use secret::{heading_is_secret, looks_like_a_secret};
