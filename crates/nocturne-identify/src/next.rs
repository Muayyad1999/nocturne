//! The shortest step to what is still missing.
//!
//! "No model: it wants a login" and "no model: SNMP was not tried" are two
//! different evenings for the person who has to find out. Of everything that
//! would help, the step that costs least is named, and only one.

use crate::claims::Claims;
use crate::identity::{Do, Identity, Question, Said, Step, Word};
use crate::kind::Kind;
use crate::observation::{Observation, State};
use crate::packs::Packs;
use crate::say::{called, list};
use crate::spelling::quote;

pub(crate) fn step(packs: &Packs, identity: &Identity, all: &Claims<'_>) -> Option<Step> {
    let open = |said: &Said| said.word < Word::Sure || said.value.is_none();
    let mut missing = Vec::new();
    if open(&identity.kind) {
        missing.push(Question::Kind);
    }
    if open(&identity.brand) && open(&identity.builder) {
        missing.extend([Question::Brand, Question::Builder]);
    }
    if open(&identity.model) {
        missing.push(Question::Model);
    }
    if missing.is_empty() {
        return None;
    }
    let step = |what, text: String| {
        Some(Step {
            what,
            text,
            device_id: None,
        })
    };
    if identity.careful {
        // Only those that ask for the care: of "a printer or a controller"
        // nobody has to be careful with the printer.
        let names: Vec<String> = identity
            .kind
            .values()
            .iter()
            .filter_map(|kind| Kind::from_id(kind))
            .filter(|kind| kind.careful())
            .map(Kind::a)
            .collect();
        let looks = if names.is_empty() {
            "a machine or a building may depend on it".to_owned()
        } else {
            format!("it may be {}", list(&names, "or"))
        };
        return step(
            Do::SayWhatItIs,
            format!("Left alone, because {looks}. Say what it is, or allow questions to this one."),
        );
    }
    let would_help = |seen: &&&Observation| {
        missing
            .iter()
            .any(|question| packs.could_answer(&seen.field, *question))
    };
    let silent = |state: State| {
        all.silent
            .iter()
            .filter(|seen| seen.state == state)
            .find(would_help)
    };
    let why = |seen: &Observation| {
        seen.note
            .as_ref()
            .map(|note| format!(" ({})", quote(note, 160)))
            .unwrap_or_default()
    };
    if let Some(seen) = silent(State::NotAsked) {
        return step(
            Do::Ask,
            format!(
                "Ask it over {}, which nobody has done yet{}.",
                called(packs, seen),
                why(seen)
            ),
        );
    }
    if let Some(seen) = silent(State::NeedsLogin) {
        return step(
            Do::SignIn,
            format!(
                "Choose a login: {} wants one{}.",
                called(packs, seen),
                why(seen)
            ),
        );
    }
    if let Some(seen) = silent(State::Refused) {
        let text = if seen.login.is_some() {
            format!(
                "Choose another login: {} refused this one{}.",
                called(packs, seen),
                why(seen)
            )
        } else {
            format!(
                "Choose a login: {} said no without one{}.",
                called(packs, seen),
                why(seen)
            )
        };
        return step(Do::SignIn, text);
    }
    let seen = |source: &str| all.values.iter().find(|seen| seen.source() == source);
    if seen("http").is_some() {
        return step(
            Do::LookAtPage,
            "Open its page and look what it calls itself.".to_owned(),
        );
    }
    if let Some(port) = seen("port") {
        return step(
            Do::GoAndLook,
            format!("Go and look at it: it hangs on {}.", quote(&port.via, 80)),
        );
    }
    if seen("mac").is_some() {
        return step(
            Do::ReadSwitch,
            "Read the switch it hangs on: the port says where it is and whether it takes power."
                .to_owned(),
        );
    }
    step(
        Do::SayWhatItIs,
        "Say what it is, if you know it.".to_owned(),
    )
}
