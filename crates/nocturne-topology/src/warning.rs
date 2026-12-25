//! What a drawing could not work out, and which devices it is about.

use std::collections::BTreeSet;

/// A sentence for a person, with the devices it concerns.
///
/// The devices are kept beside the text and never looked for in it: `SW1` is
/// in every sentence about `SW10`, and the real `DS1` in every one about a
/// lab's `Campus/DS1`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Warning {
    pub text: String,
    about: About,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum About {
    /// Every device in the drawing is short of the same thing.
    Everything,
    /// These devices, by id. None at all when it is about something else.
    Devices(BTreeSet<String>),
}

impl Warning {
    /// Something that is true of every device alike, like a feature that did
    /// not answer.
    pub fn of_everything(text: String) -> Warning {
        Warning {
            text,
            about: About::Everything,
        }
    }

    pub fn about<'a>(devices: impl IntoIterator<Item = &'a String>, text: String) -> Warning {
        Warning {
            text,
            about: About::Devices(devices.into_iter().cloned().collect()),
        }
    }

    pub fn concerns(&self, device_id: &str) -> bool {
        match &self.about {
            About::Everything => true,
            About::Devices(devices) => devices.contains(device_id),
        }
    }

    /// The same warning, saying which lab it is about. For a drawing with more
    /// than one network in it: the real one is what is meant without a word.
    pub fn in_lab(self, name: &str) -> Warning {
        Warning {
            text: format!("in the lab {name}: {}", self.text),
            about: self.about,
        }
    }
}
