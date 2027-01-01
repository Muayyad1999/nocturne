//! A name to propose when a thing is added.

use crate::identity::{Identity, Question, Said, Word};
use crate::kind::Kind;
use crate::packs::Packs;

/// How many letters of a number tell two boxes apart on a shelf and can still
/// be read off a label.
const TAIL: usize = 4;

impl Identity {
    /// The name it gives itself; else what it is and the end of its serial
    /// number, "Camera …1234", or of its MAC address. Nothing when there is
    /// neither: an invented name would look like one somebody gave.
    pub fn proposed_name(&self, packs: &Packs, mac: Option<&str>) -> Option<String> {
        if let Some(label) = &self.label {
            return Some(label.clone());
        }
        let number = self.serial.value.as_deref().or(mac)?;
        let letters: Vec<char> = number.chars().filter(|one| one.is_alphanumeric()).collect();
        let tail: String = letters[letters.len().saturating_sub(TAIL)..]
            .iter()
            .collect();
        if tail.is_empty() {
            return None;
        }
        Some(format!(
            "{} …{}",
            self.in_a_word(packs),
            tail.to_uppercase()
        ))
    }

    /// "Camera"; "Dahua device" where the kind is open, and "Device" where
    /// everything is.
    fn in_a_word(&self, packs: &Packs) -> String {
        if let Some(kind) = self.kind.value.as_deref().and_then(Kind::from_id)
            && self.kind.word >= Word::Likely
            && kind != Kind::Unknown
        {
            let name = kind.name();
            let mut letters = name.chars();
            return letters.next().map_or(String::new(), |first| {
                first.to_uppercase().chain(letters).collect()
            });
        }
        let maker = |said: &Said| {
            let value = said.value.clone()?;
            (said.word >= Word::Likely).then_some(value)
        };
        match maker(&self.brand).or_else(|| maker(&self.builder)) {
            Some(maker) => format!("{} device", packs.name_of(Question::Brand, &maker)),
            None => "Device".to_owned(),
        }
    }
}
