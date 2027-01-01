//! The sentence about one camera: state and since when, where, what next.
//!
//! As far as this delivery knows it: whether it answers, and where it is. Why
//! it is dark comes with the delivery that can tell.

use nocturne_app::model::{DeviceRow, Transport};
use serde::Serialize;

use super::time::when;
use crate::model::{Camera, Kind, State as Use};
use crate::place::{Place, Word as Where};

/// The first words of the sentence. No screen has others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    Answers,
    Silent,
    /// Marked so by a person: spare, not mounted, retired.
    Off,
    NotAsked,
}

impl Word {
    pub const ALL: [Word; 4] = [Word::Answers, Word::Silent, Word::Off, Word::NotAsked];

    pub fn as_str(self) -> &'static str {
        match self {
            Word::Answers => "answers",
            Word::Silent => "silent",
            Word::Off => "off",
            Word::NotAsked => "not_asked",
        }
    }

    pub fn tone(self) -> &'static str {
        match self {
            Word::Answers => "ok",
            Word::Silent => "bad",
            Word::Off => "off",
            Word::NotAsked => "unknown",
        }
    }
}

/// How a camera is, in the fields of a row.
#[derive(Clone, Debug)]
pub struct State {
    pub word: Word,
    /// Since when it is so, as far as anybody can tell.
    pub since: Option<i64>,
    /// When it was last asked.
    pub at: Option<i64>,
    /// `Silent since 17:42`.
    pub says: String,
}

pub fn state(row: &DeviceRow, camera: &Camera, now: i64) -> State {
    let said = |word, since, says: String| State {
        word,
        since,
        at: row.state.last_checked,
        says,
    };
    let marked = match camera.state {
        Use::InUse => None,
        Use::Spare => Some("Spare"),
        Use::NotMounted => Some("Not mounted"),
        Use::Retired => Some("Retired"),
    };
    if let Some(marked) = marked {
        return said(Word::Off, camera.state_at, marked.into());
    }
    if camera.through.is_some() {
        return said(
            Word::NotAsked,
            None,
            "Not asked: only its recorder reaches it".into(),
        );
    }
    if row.device.address.is_empty() && row.device.transport != Transport::Sim {
        return said(Word::NotAsked, None, "Not asked: no address written".into());
    }
    if !row.device.monitor.enabled {
        return said(
            Word::NotAsked,
            None,
            "Not asked: watching is switched off for it".into(),
        );
    }
    match row.state.reachable {
        None => said(Word::NotAsked, None, "Not asked yet".into()),
        Some(true) => said(
            Word::Answers,
            None,
            match row.state.last_checked {
                Some(at) => format!("Answers, asked {}", when(at, now)),
                None => "Answers".into(),
            },
        ),
        // The last answer is what is known. When the first question stayed
        // without one is not written down anywhere yet.
        Some(false) => match row.state.last_seen {
            Some(at) => said(
                Word::Silent,
                Some(at),
                format!("Silent, last answer {}", when(at, now)),
            ),
            None => said(Word::Silent, None, "Silent, and never answered".into()),
        },
    }
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Camera => "Camera",
        Kind::Recorder => "Recorder",
        Kind::Encoder => "Encoder",
        Kind::Intercom => "Intercom",
    }
}

/// `Camera 14, Gate 3`; only the name where that already says the number.
pub fn called(name: &str, kind: Kind, number: Option<u32>) -> String {
    match number {
        Some(number)
            if !name
                .split(|c: char| !c.is_ascii_digit())
                .any(|digits| digits.parse() == Ok(number)) =>
        {
            format!("{} {number}, {name}", kind_name(kind))
        }
        _ => name.to_string(),
    }
}

/// The whole sentence, as it is copied into a ticket.
pub fn sentence(
    row: &DeviceRow,
    camera: &Camera,
    state: &State,
    place: &Place,
    now: i64,
) -> String {
    let kind = Kind::of(&row.device).unwrap_or_default();
    let name = called(&row.device.name, kind, camera.number);
    let first = match state.word {
        Word::Answers => match state.at {
            Some(at) => format!("{name} answers, asked {}.", when(at, now)),
            None => format!("{name} answers."),
        },
        Word::Silent => match state.since {
            Some(at) => format!("{name} is silent, its last answer came {}.", when(at, now)),
            None => format!("{name} is silent and has never answered."),
        },
        Word::Off | Word::NotAsked => {
            let mut says = state.says.clone();
            if let Some(first) = says.get_mut(0..1) {
                first.make_ascii_lowercase();
            }
            format!("{name}: {says}.")
        }
    };
    let next = match place.shown.word {
        Where::Never
        | Where::NotRead
        | Where::NoMac
        | Where::Conflict
        | Where::BehindSwitch
        | Where::Behind => place
            .shown
            .offers
            .first()
            .map(|offer| format!(" Next: {}.", lowered(offer.label.trim_end_matches('?')))),
        _ => None,
    };
    format!("{first} {}{}", place.text, next.unwrap_or_default())
}

/// `Read SW-9` inside a sentence. A name at its beginning keeps its letter.
fn lowered(label: &str) -> String {
    let mut words = label.splitn(2, ' ');
    let first = words.next().unwrap_or_default();
    let rest = words
        .next()
        .map(|rest| format!(" {rest}"))
        .unwrap_or_default();
    let plain = first.chars().skip(1).all(|c| c.is_ascii_lowercase());
    format!(
        "{}{rest}",
        if plain {
            first.to_ascii_lowercase()
        } else {
            first.to_string()
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_says_its_number_is_not_given_it_twice() {
        assert_eq!(
            called("Gate 3", Kind::Camera, Some(14)),
            "Camera 14, Gate 3"
        );
        assert_eq!(called("Camera 14", Kind::Camera, Some(14)), "Camera 14");
        assert_eq!(
            called("CAM-014 Gate", Kind::Camera, Some(14)),
            "CAM-014 Gate"
        );
        assert_eq!(
            called("Gate 141", Kind::Camera, Some(14)),
            "Camera 14, Gate 141"
        );
        assert_eq!(called("NVR-2", Kind::Recorder, None), "NVR-2");
    }

    /// Silent is not off: nobody knows that it has no power.
    #[test]
    fn a_silent_camera_is_never_called_off_and_an_unasked_one_never_silent() {
        let mut row = DeviceRow {
            device: nocturne_app::model::Device {
                name: "Gate".into(),
                address: "192.0.2.14".into(),
                role: "camera".into(),
                ..Default::default()
            },
            state: Default::default(),
        };
        let camera = Camera::default();
        let now = 1_796_400_000_000;
        assert_eq!(state(&row, &camera, now).word, Word::NotAsked);
        row.state.reachable = Some(false);
        let silent = state(&row, &camera, now);
        assert_eq!(silent.word, Word::Silent);
        assert_eq!(silent.says, "Silent, and never answered");
        row.state.last_seen = Some(now - 60_000);
        assert_eq!(state(&row, &camera, now).since, Some(now - 60_000));
        row.device.monitor.enabled = false;
        let unwatched = state(&row, &camera, now);
        assert_eq!(unwatched.word, Word::NotAsked, "an old answer is no answer");
        let spare = Camera {
            state: Use::Spare,
            ..Camera::default()
        };
        row.device.monitor.enabled = true;
        assert_eq!(state(&row, &spare, now).word, Word::Off);
    }
}
