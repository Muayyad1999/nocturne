//! A camera's stream, asked for over RTSP 1.0 (RFC 2326).

pub(crate) mod message;
pub(crate) mod wire;

mod link;
mod reader;
mod session;
mod talk;

pub use session::{
    Ask, Counts, Frames, From, KeepAlive, Manners, Media, Play, Session, Track, TrackState, Tracks,
    open,
};
