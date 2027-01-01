//! Video of cameras and recorders, without a codec.

#![forbid(unsafe_code)]

// Nothing that goes out of the house sends H.264 or H.265 until the owner has
// decided what that takes in patent licences. What goes out is built for
// release, so such a build with the writers in it does not come to be, whoever
// switched the feature on.
#[cfg(all(feature = "testing", not(any(test, debug_assertions))))]
compile_error!("the feature `testing` of nocturne-video is for tests and never for a release");

mod address;
mod bits;
mod clock;
pub mod dav;
mod error;
pub mod h264;
pub mod h265;
pub mod jpeg;
mod media;
mod metadata;
pub mod mp4;
mod pictures;
mod rtp;
mod rtsp;
mod sdp;
pub mod sound;
mod unpack;

#[cfg(any(test, feature = "camera"))]
pub mod camera;
#[cfg(test)]
mod fuzz;
#[cfg(test)]
mod judges;
#[cfg(test)]
mod testkit;

pub use address::{Address, BadAddress};
pub use error::Error;
pub use media::{Codec, Description, Kind, MAX_POINTS, MAX_UNIT, Unit};
pub use nocturne_transport::digest::{Basic, Login};
pub use rtsp::{
    Ask, Counts, Frames, From, KeepAlive, Manners, Media, Play, Session, Track, TrackState, Tracks,
    open,
};
