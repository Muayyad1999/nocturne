//! A camera that is none: for the lab, for this computer's own test, and for
//! every test of this crate.

mod dav;
mod door;
mod film;
#[cfg(any(test, feature = "testing"))]
pub mod h264;
#[cfg(any(test, feature = "testing"))]
pub mod h265;
pub mod jpeg;
pub(crate) mod pack;
pub mod picture;
mod server;

pub use door::{Guard, Lock, Verdict};
pub use server::{
    Answer, Camera, Coding, Fault, Large, Request, Setup, Stream, Streams, Then, Web,
};

#[cfg(test)]
pub(crate) mod strict;
#[cfg(test)]
mod tests;
