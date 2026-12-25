//! How a thing is, in one of four words.
//!
//! *Answers* and *silent* are said only of what somebody asks. A thing nobody
//! asks is *not asked*, which is neither good nor bad; one that is asked and
//! has not been heard about lately is *unknown*, with the reason.

use nocturne_cabling::ident::Ref;
use nocturne_cabling::model::Tone;
use serde::Serialize;

use super::view::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    Answers,
    Silent,
    NotAsked,
    Unknown,
}

impl Word {
    pub fn tone(self) -> Tone {
        match self {
            Word::Answers => Tone::Ok,
            Word::Silent => Tone::Bad,
            Word::NotAsked => Tone::Quiet,
            Word::Unknown => Tone::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct State {
    pub word: Word,
    /// Since when, as far as that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// An answer is good for three rounds, and for three minutes at least.
const ROUNDS: i64 = 3;
const AT_LEAST: i64 = 180_000;

impl View<'_> {
    pub fn state(&self, of: &Ref, now: i64) -> State {
        let state = |word: Word, since: Option<i64>, why: Option<&str>| State {
            word,
            since,
            why: why.map(str::to_owned),
        };
        let Some(device) = self.device(of) else {
            return state(Word::NotAsked, None, Some("nobody can ask it"));
        };
        if device.gone.is_some() {
            return state(
                Word::Unknown,
                device.gone,
                Some("it is gone from the inventory"),
            );
        }
        if !device.asked {
            return state(Word::NotAsked, None, Some("it is not monitored"));
        }
        let Some(reachable) = device.state.reachable else {
            return state(Word::Unknown, None, Some("it has not been asked yet"));
        };
        let old = device
            .state
            .last_checked
            .is_none_or(|at| now - at > (device.every * ROUNDS).max(AT_LEAST));
        if old {
            return state(
                Word::Unknown,
                device.state.last_checked,
                Some("it has not been asked since"),
            );
        }
        if reachable {
            state(Word::Answers, None, None)
        } else {
            State {
                word: Word::Silent,
                since: device.state.last_seen,
                why: device.state.last_error.clone(),
            }
        }
    }
}

/// How many are how.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct States {
    pub answers: usize,
    pub silent: usize,
    pub not_asked: usize,
    pub unknown: usize,
}

impl States {
    pub fn count(&mut self, word: Word) {
        *match word {
            Word::Answers => &mut self.answers,
            Word::Silent => &mut self.silent,
            Word::NotAsked => &mut self.not_asked,
            Word::Unknown => &mut self.unknown,
        } += 1;
    }

    pub fn add(&mut self, other: States) {
        self.answers += other.answers;
        self.silent += other.silent;
        self.not_asked += other.not_asked;
        self.unknown += other.unknown;
    }

    pub fn all(&self) -> usize {
        self.answers + self.silent + self.not_asked + self.unknown
    }

    /// The worst of them; nothing where none is asked.
    pub fn worst(&self) -> Option<Tone> {
        [
            (self.silent, Tone::Bad),
            (self.unknown, Tone::Unknown),
            (self.answers, Tone::Ok),
        ]
        .into_iter()
        .find(|(count, _)| *count > 0)
        .map(|(_, tone)| tone)
    }
}
