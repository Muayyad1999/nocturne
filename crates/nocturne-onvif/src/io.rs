//! The screws at the back of a camera: what comes in from a door contact, and
//! the relays that go out to a lamp, a barrier or a siren.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::ask::{Args, Request, Unasked, question};
use crate::clock::read_lasting;
use crate::failure::Failure;
use crate::op::{Op, Purpose};
use crate::session::Device;
use crate::xml::Element;

/// A relay in the device. What hangs on it nobody but a person knows, and
/// whether it is on only its event tells: the standard has no question for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relay {
    pub token: String,
    /// It goes back by itself after this long; `None` for one that stays as it
    /// was put.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub falls_back_s: Option<f64>,
    /// Without power its contact is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rests_open: Option<bool>,
}

fn rests_open(word: Option<&str>) -> Option<bool> {
    match word?.to_ascii_lowercase().as_str() {
        "open" => Some(true),
        "closed" => Some(false),
        _ => None,
    }
}

pub(crate) fn relays(answer: &Element) -> Vec<Relay> {
    answer
        .each("RelayOutputs")
        .filter_map(|relay| {
            let once = relay.said("Properties/Mode") == Some("Monostable");
            Some(Relay {
                token: relay.attribute("token")?.to_owned(),
                falls_back_s: relay
                    .said("Properties/DelayTime")
                    .filter(|_| once)
                    .and_then(read_lasting)
                    .filter(|time| *time > Duration::ZERO)
                    .map(|time| time.as_secs_f64()),
                rests_open: rests_open(relay.said("Properties/IdleState")),
            })
        })
        .collect()
}

/// A contact that is watched. Its state comes as an event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Input {
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rests_open: Option<bool>,
}

pub(crate) fn inputs(answer: &Element) -> Vec<Input> {
    answer
        .each("DigitalInputs")
        .filter_map(|input| {
            Some(Input {
                token: input.attribute("token")?.to_owned(),
                rests_open: rests_open(input.attribute("IdleState")),
            })
        })
        .collect()
}

impl Relay {
    /// Puts it on or off now. Whoever sends this has asked a person for a
    /// reason first: it may be a gate.
    pub fn switch(&self, on: bool) -> Result<Request, Unasked> {
        let args = Args::none()
            .with("relay", self.token.as_str())
            .with("on", on);
        question(Op::SetRelayOutputState, &args, Purpose::Use, None)
    }
}

impl Device {
    pub async fn relays(&self) -> Result<Vec<Relay>, Failure> {
        let answer = self
            .answer(Op::GetRelayOutputs, Args::none(), Purpose::Read)
            .await?;
        Ok(relays(&answer))
    }

    pub async fn inputs(&self) -> Result<Vec<Input>, Failure> {
        let answer = self
            .answer(Op::GetDigitalInputs, Args::none(), Purpose::Read)
            .await?;
        Ok(inputs(&answer))
    }
}
