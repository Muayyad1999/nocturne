//! draft
#![forbid(unsafe_code)]

mod address;
mod answer;
mod ask;
mod call;
mod clock;
mod contact;
mod device;
mod failure;
mod fault;
pub mod http;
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
pub use answer::tree;
pub use ask::{Args, Body, Field, Fill, MAX_ARGUMENT, Reference, Request, Sign, Unasked, question};
pub use call::{Call, DEVICE_SERVICE, NoAnswer, Now, Reached, Reply};
pub use clock::{Clock, Summer, Turn, Zone, read_lasting, read_moment};
pub use contact::{Contact, Door, ServiceAt, Wants, first_contact};
pub use device::{
    Abilities, Account, Facts, Interface, Upload, add_account, change_password, main_interface,
    remove_account,
};
pub use failure::{Failure, Reading, Word};
pub use fault::{Fault, Kind};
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
