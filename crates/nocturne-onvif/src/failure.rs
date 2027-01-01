//! What became of a question, in the nine words every reading of a device
//! has, and in full for whoever has to decide what to do next.

use serde::{Deserialize, Serialize};

use crate::address::{Address, Elsewhere};
use crate::ask::Unasked;
use crate::call::NoAnswer;
use crate::fault::{Fault, Kind};
use crate::op::{Op, Service};

/// The nine words for a reading. No two of them mean the same, and none is
/// ever turned into another: "it has none" is not "it did not answer".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    Value,
    /// It was asked, and there is none.
    Empty,
    /// It said no.
    Refused,
    /// It wants a login, and none was offered.
    NeedsLogin,
    Closed,
    Timeout,
    /// Always with a reason.
    NotAsked,
    /// It answered, and the answer cannot be used.
    Broken,
    /// This device has no such thing.
    NotSupported,
}

/// A value, or the word for why there is none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading<T> {
    pub word: Word,
    #[serde(default = "none", skip_serializing_if = "Option::is_none")]
    pub value: Option<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

fn none<T>() -> Option<T> {
    None
}

impl<T> Reading<T> {
    pub fn value(value: T) -> Reading<T> {
        Reading {
            word: Word::Value,
            value: Some(value),
            why: None,
        }
    }

    pub fn without(word: Word, why: impl Into<String>) -> Reading<T> {
        Reading {
            word,
            value: None,
            why: Some(why.into()),
        }
    }

    pub fn not_asked(why: impl Into<String>) -> Reading<T> {
        Reading::without(Word::NotAsked, why)
    }
}

impl<T> From<Result<T, Failure>> for Reading<T> {
    fn from(result: Result<T, Failure>) -> Reading<T> {
        match result {
            Ok(value) => Reading::value(value),
            Err(failure) => Reading::without(failure.word(), failure.to_string()),
        }
    }
}

/// Why there is no answer to a question.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Unasked(#[from] Unasked),
    #[error("this device has no {} service", .0.title())]
    NoService(Service),
    /// It has the service, and nothing behind it that could be asked.
    #[error("{0}")]
    Absent(String),
    /// The device wants a login, and none is known.
    #[error("the device asks for a login, and none may be used")]
    NoLogin,
    /// The device offers no way to sign in but sending the password itself.
    /// That takes a person's yes for this one device.
    #[error("the device wants the password in readable form, which a person has to allow")]
    OnlyBasic,
    /// The login was refused. Nothing more is signed with it.
    #[error("{}", refused_login(.said, *.sure))]
    Login {
        said: Fault,
        /// `false` when it may not have been the login, which was inside the
        /// message with the time: the device never told its clock, or that is
        /// somewhere else at every look.
        sure: bool,
        /// `true` when this same login was taken for something else before.
        /// The password was changed meanwhile, or the account may not do this.
        worked_before: bool,
    },
    /// The login is right, and this account may not do this.
    #[error("this account may not do this: \"{}\"", .said.said)]
    NotAllowed { said: Fault },
    /// The camera's clock was set while we were signed in, so a right login
    /// was refused. The new time is known now; asking again is up to the
    /// caller.
    #[error("the camera's clock was moved by {} s, so its refusal says nothing about the login", .moved_ms / 1000)]
    ClockMoved { moved_ms: i64 },
    /// A login was refused before, and this one is not tried again by itself.
    #[error("nothing is signed any more, because a login was refused: \"{}\"", .said.said)]
    Stopped { said: Fault },
    #[error(transparent)]
    Fault(Fault),
    /// Nothing usable came back from a question that only reads.
    #[error(transparent)]
    NoAnswer(NoAnswer),
    #[error(transparent)]
    Elsewhere(Elsewhere),
    /// The device answers at another door of its own, mostly the encrypted
    /// one. Nothing goes there by itself.
    #[error("the device sends everybody to {0}")]
    Moved(Address),
    /// A request that changes or moves something was sent, and what came back
    /// does not say whether it was done. Only reading tells; it is never sent
    /// a second time, by this way or by another.
    #[error("{op} was sent, and it is not known whether it was done: {why}")]
    Unknown { op: Op, word: Word, why: String },
}

fn refused_login(said: &Fault, sure: bool) -> String {
    let doubt = if sure {
        ""
    } else {
        ". It may be the camera's clock instead, which cannot be relied on"
    };
    format!("the device refused the login: \"{}\"{doubt}", said.said)
}

impl Failure {
    pub fn word(&self) -> Word {
        match self {
            Failure::Unasked(_)
            | Failure::Stopped { .. }
            | Failure::Elsewhere(_)
            | Failure::Moved(_) => Word::NotAsked,
            Failure::NoService(_) | Failure::Absent(_) => Word::NotSupported,
            Failure::NoLogin | Failure::OnlyBasic => Word::NeedsLogin,
            Failure::Login { .. } | Failure::NotAllowed { .. } | Failure::ClockMoved { .. } => {
                Word::Refused
            }
            Failure::Fault(fault) => match fault.kind {
                Kind::NeedsLogin => Word::NeedsLogin,
                Kind::NotSupported => Word::NotSupported,
                Kind::Refused => Word::Refused,
                Kind::Broken => Word::Broken,
            },
            Failure::NoAnswer(no) => no_answer(no),
            Failure::Unknown { word, .. } => *word,
        }
    }

    /// `true` when the device said that it does not have this, which is the
    /// one case in which another way may be tried.
    pub fn is_absent(&self) -> bool {
        self.word() == Word::NotSupported
    }

    /// `true` when nothing was changed for certain: the device was not asked,
    /// or it said no. Anything else after a change means: read, and never send
    /// it again.
    pub fn is_surely_not_done(&self) -> bool {
        !matches!(self, Failure::Unknown { .. })
    }
}

impl From<NoAnswer> for Failure {
    fn from(no: NoAnswer) -> Failure {
        match no {
            NoAnswer::NoLogin => Failure::NoLogin,
            NoAnswer::OnlyBasic => Failure::OnlyBasic,
            NoAnswer::Unasked(why) => Failure::Unasked(why),
            no => Failure::NoAnswer(no),
        }
    }
}

pub(crate) fn no_answer(no: &NoAnswer) -> Word {
    match no {
        NoAnswer::NotSent(_) | NoAnswer::Unasked(_) => Word::NotAsked,
        NoAnswer::NoLogin | NoAnswer::OnlyBasic => Word::NeedsLogin,
        NoAnswer::Closed => Word::Closed,
        NoAnswer::Timeout => Word::Timeout,
        NoAnswer::BrokenOff | NoAnswer::Garbled(_) => Word::Broken,
    }
}
