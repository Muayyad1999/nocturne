//! Video of cameras and recorders, without a codec.

#![forbid(unsafe_code)]

mod bits;
mod error;
pub mod h264;
pub mod h265;
mod media;
mod pictures;

#[cfg(any(test, feature = "camera"))]
pub mod camera;
#[cfg(test)]
mod testkit;

pub use error::Error;
pub use media::{Codec, Description, Kind, MAX_POINTS, MAX_UNIT, Unit};
