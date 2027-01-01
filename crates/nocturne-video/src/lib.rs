//! Video of cameras and recorders, without a codec.

#![forbid(unsafe_code)]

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
