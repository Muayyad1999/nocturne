//! Counting up: `1-24`, `odd 1-24`, `Gi1/0/[1-24]`, `Floor [0-4]`.
//!
//! Every range is **counted before it is spelled out**, so
//! `[1-1000][1-1000][1-1000]` is refused and not tried.

mod order;
mod text;

pub use order::Order;
pub use text::{TooMany, count_names, names, ports};

/// The most one range may stand for: as many as a step may have operations.
pub const MOST: usize = crate::op::MAX_OPS;
