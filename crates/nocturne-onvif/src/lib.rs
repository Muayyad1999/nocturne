//! The open standard of cameras and recorders, ONVIF: its questions written and
//! its answers read, over any pair of pipes.
//!
//! This crate opens no socket and keeps no login. Whoever uses it hands in a
//! [`Call`], which reaches the device whatever lies in between, and signs with
//! the one login it was given. In return it gets:
//!
//! * [`question`] and [`answer`]: every operation by its name, from values to
//!   the bytes the standard writes and back to values in our words. What an
//!   operation does to the device ([`Class`]) is held against what the caller
//!   is here for ([`Purpose`]) before there is anything that could be sent.
//! * [`Device`]: one device, asked where its services are, signed the way it
//!   wants and no other. It tells a wrong login from a wrong clock and from an
//!   account that may not do this, and stops after the first refused login.
//! * [`Sheet`]: everything that can be set, as one sheet in our words, and for
//!   a change the exact requests, in an order that keeps the way open, each an
//!   object of the device with one field changed.
//! * [`Dome`], [`FocusMotor`], [`Listening`], [`Recording`], [`Relay`]:
//!   steering, hearing and looking back.
//!
//! Two rules run through all of it. A write is sent once: when the answer does
//! not say whether it was done, that is [`Failure::Unknown`], and only reading
//! tells. And what a device did not say is not made up: every reading is a
//! value or one of the nine [`Word`]s for why there is none.
//!
//! It was built from the published standard and from answers of real devices
//! other projects recorded. **Not checked against a real camera.**
#![forbid(unsafe_code)]

mod address;
mod analytics;
mod answer;
mod ask;
mod call;
mod clock;
mod contact;
mod device;
mod events;
mod failure;
mod fault;
mod film;
pub mod http;
mod io;
mod media;
mod ns;
mod op;
mod ptz;
mod secrets;
mod session;
mod setup;
mod token;
mod words;
pub mod xml;

pub use address::{Address, Elsewhere};
pub use analytics::Rule;
pub use answer::tree;
pub use ask::{Args, Body, Field, Fill, MAX_ARGUMENT, Reference, Request, Sign, Unasked, question};
pub use call::{Call, DEVICE_SERVICE, NoAnswer, Now, Reached, Reply};
pub use clock::{Clock, Summer, Turn, Zone, read_lasting, read_moment};
pub use contact::{Contact, Door, ServiceAt, Wants, first_contact};
pub use device::{
    Abilities, Account, Facts, Interface, Upload, add_account, change_password, main_interface,
    remove_account,
};
pub use events::{Event, Heard, Listening, Marks, Names, What};
pub use failure::{Failure, Reading, Word};
pub use fault::{Fault, Kind};
pub use film::{Holdings, Recording, Search, Stretch, Track};
pub use io::{Input, Relay};
pub use media::{
    CodecLimits, Encoder, EncoderLimits, Lens, Profile, Span, Streams, Which, streams,
};
pub use op::{Class, Op, Purpose, Service};
pub use ptz::{Dome, FocusAt, FocusMotor, Place, Pointing, Preset, Push, Run, Speed};
pub use secrets::Secrets;
pub use session::Device;
pub use setup::{Fields, Found, Off, Proof, Sheet, Step, Target, WAYS, Way};
pub use token::Token;
pub use words::answer;
