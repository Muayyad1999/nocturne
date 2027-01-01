//! References and names: what a record is called, and what somebody meant.
//!
//! A [`Ref`] is exact. Everything a person types is looked up ([`resolve`]):
//! case, accents, umlauts, dashes and spaces do not matter, an exact spelling
//! wins, a current name beats an old one, a thing in place beats a retired
//! one, and only two of the same rank are a question.

mod fold;
mod kind;
mod mac;
mod names;
mod near;
mod order;
mod port;
mod reference;
mod resolve;
mod sockets;

pub use fold::{Folded, door_name, fold, same_name};
pub(crate) use fold::{in_ascii, is_invisible};
pub use kind::guess_kind;
pub use mac::mac;
pub use names::{By, Known, Names, PortName, Ports};
pub use near::{Form, Nearest};
pub use order::{InOrder, in_order};
pub use port::{PortMiss, find_port, is_bundle, is_virtual, port_key, port_number};
pub use reference::{PortParts, Ref, RefKind, Side};
pub use resolve::{
    Found, Miss, PlacePath, PortsOf, Wanted, find, find_path, find_ports, split_path,
};
pub use sockets::{Socket, Sockets};
