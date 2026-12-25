//! A camera that is none: for the lab, for this computer's own test, and for
//! every test of this crate.

#[cfg(any(test, feature = "camera-h26x"))]
pub mod h264;
#[cfg(any(test, feature = "camera-h26x"))]
pub mod h265;
pub mod picture;

#[cfg(test)]
mod strict;
#[cfg(test)]
mod tests;
