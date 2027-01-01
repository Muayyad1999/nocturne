//! MP4: a film in the camera's own coding that every player opens.
//!
//! A clip is written in pieces ([`Clip`]), one a second, so that a power cut
//! costs the last of them and not the film. Finishing gives it the one index
//! at the end that the simplest players want; [`finish`] does the same later
//! to a clip whose writer went away. [`Pieces`] is the same film for somebody
//! who watches while it is made. [`Film`] reads a film back, picture by
//! picture, ours or another's.
//!
//! The boxes are those of ISO/IEC 14496-12, -14 and -15.

mod boxes;
mod clip;
mod entry;
mod film;
mod index;
mod pieces;

pub use clip::{Clip, Made, Storage, finish};
pub use film::Film;
pub(crate) use film::MAX_FILE;
pub use pieces::{Pieces, Pushed, Start};

/// What can go wrong with a film file.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The disk refused, or the file is gone.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A film file cannot hold this coding.
    #[error("a film file cannot hold {0}")]
    NotKept(String),
    /// Not a film, or one that breaks off before its first picture.
    #[error("there is no film in this file")]
    Empty,
    /// It is a film, and nothing here reads what is in it.
    #[error("{0}")]
    NotRead(String),
}

#[cfg(test)]
mod tests;
