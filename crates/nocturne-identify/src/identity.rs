//! What came out: a word of certainty on every part of it, and why.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How sure an answer is. There are no percentages, because nobody has
/// measured one; what a word stands for is written in [`crate::certainty`].
///
/// They compare as one would expect: `word >= Word::Likely`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    #[default]
    Unknown,
    Possible,
    Likely,
    Sure,
    Confirmed,
}

impl Word {
    /// For sorting and for exports: confirmed 4, unknown 0.
    pub fn rank(self) -> u8 {
        self as u8
    }

    /// The word itself.
    pub fn id(self) -> &'static str {
        match self {
            Word::Unknown => "unknown",
            Word::Possible => "possible",
            Word::Likely => "likely",
            Word::Sure => "sure",
            Word::Confirmed => "confirmed",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Word> {
        [
            Word::Unknown,
            Word::Possible,
            Word::Likely,
            Word::Sure,
            Word::Confirmed,
        ]
        .into_iter()
        .find(|word| word.id() == id)
    }
}

/// How much one observation says, from the strongest to the weakest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Strength {
    /// A person said so, or the device did after a login.
    A,
    /// It says so openly, or a device that manages it does.
    B,
    /// A trace that one firmware leaves.
    C,
    /// A public register: who a MAC block or an enterprise number belongs to.
    D,
    /// Habit: an open port, the shape of a name, power taken from a port.
    E,
}

impl Strength {
    /// Whether it can speak against an answer. A register and habits are only
    /// listed: a camera with a printer's port open is still a camera.
    pub fn excludes(self) -> bool {
        self <= Strength::C
    }

    pub(crate) fn from_id(id: &str) -> Option<Strength> {
        Some(match id {
            "A" => Strength::A,
            "B" => Strength::B,
            "C" => Strength::C,
            "D" => Strength::D,
            "E" => Strength::E,
            _ => return None,
        })
    }
}

macro_rules! families {
    ($($(#[$doc:meta])* $family:ident $id:literal;)*) => {
        /// Who is speaking. Everything one family says counts once, with its
        /// strongest sign: ten answers of one web server are one voice.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Family {
            $($(#[$doc])* $family,)*
        }

        impl Family {
            pub const ALL: &'static [Family] = &[$(Family::$family,)*];

            pub fn id(self) -> &'static str {
                match self { $(Family::$family => $id,)* }
            }

            pub(crate) fn from_id(id: &str) -> Option<Family> {
                Family::ALL.iter().copied().find(|family| family.id() == id)
            }
        }
    };
}

families! {
    Person "person";
    /// The maker's own search and interface.
    Maker "maker";
    Onvif "onvif";
    Rtsp "rtsp";
    Http "http";
    Tls "tls";
    /// Every greeting: SSH, Telnet, FTP.
    Ssh "ssh";
    Snmp "snmp";
    /// LLDP, CDP and the routers' own neighbour broadcast.
    Neighbour "neighbour";
    Mdns "mdns";
    Ssdp "ssdp";
    Wsd "wsd";
    Windows "windows";
    Print "print";
    Sip "sip";
    Dhcp "dhcp";
    Mac "mac";
    Name "name";
    /// What was found open.
    Ports "ports";
    /// The port of the switch it hangs on.
    Port "port";
    /// Another device's list.
    Told "told";
}

macro_rules! questions {
    ($($(#[$doc:meta])* $question:ident $id:literal;)*) => {
        /// What can be asked about a thing.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Question {
            $($(#[$doc])* $question,)*
        }

        impl Question {
            pub const ALL: &'static [Question] = &[$(Question::$question,)*];

            pub fn id(self) -> &'static str {
                match self { $(Question::$question => $id,)* }
            }

            pub(crate) fn from_id(id: &str) -> Option<Question> {
                Question::ALL.iter().copied().find(|question| question.id() == id)
            }
        }
    };
}

questions! {
    Kind "kind";
    /// Whose label is on the box: what a person calls it.
    Brand "brand";
    /// Whose firmware runs in it: how to talk to it.
    Builder "builder";
    Model "model";
    Serial "serial";
    Firmware "firmware";
    /// The name it gives itself.
    Label "label";
    /// Where it says it stands.
    PlaceTold "place_told";
}

impl Question {
    /// Who made it: answered with a maker's id.
    pub(crate) fn is_maker(self) -> bool {
        matches!(self, Question::Brand | Question::Builder)
    }

    /// Never worked out: only a person or the device itself can say them.
    pub(crate) fn is_only_told(self) -> bool {
        matches!(
            self,
            Question::Model | Question::Serial | Question::Firmware
        )
    }
}

/// What a thing is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    pub kind: Said,
    /// Whose label is on the box, as the id of a maker of the packs; a name
    /// the packs do not know stands as it was said. [`crate::Packs::name_of`]
    /// turns either into what a person reads.
    pub brand: Said,
    /// Whose firmware runs in it, in the same way.
    pub builder: Said,
    pub model: Said,
    pub serial: Said,
    pub firmware: Said,
    /// The name it gives itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Where it says it stands. Never a place by itself: whoever set it up may
    /// have moved it since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_told: Option<PlaceTold>,
    /// Leave it alone until a person allows more.
    pub careful: bool,
    pub not_asked: Vec<NotAsked>,
    /// The shortest step to what is still missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Step>,
    /// The version of the packs this was worked out with.
    pub pack: String,
}

impl Identity {
    /// The answer to one question. `None` for the two that carry no word of
    /// certainty, `label` and `place_told`.
    pub fn said(&self, question: Question) -> Option<&Said> {
        Some(match question {
            Question::Kind => &self.kind,
            Question::Brand => &self.brand,
            Question::Builder => &self.builder,
            Question::Model => &self.model,
            Question::Serial => &self.serial,
            Question::Firmware => &self.firmware,
            Question::Label | Question::PlaceTold => return None,
        })
    }
}

/// One answer: what, how sure, and why.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Said {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Instead of `value` when it is one of several and nothing tells which:
    /// "a camera or a recorder".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub or: Option<Vec<String>>,
    pub word: Word,
    /// What speaks for it, the strongest first. Under an answer nobody has,
    /// what was asked and did not say.
    pub why: Vec<Reason>,
    /// What does not fit. Of strength A to C it has lowered the word by one;
    /// D and E are only listed.
    pub against: Vec<Reason>,
    /// Set when a person said it: who and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<By>,
}

impl Said {
    /// The answers it leaves open: one, several, or none.
    pub fn values(&self) -> &[String] {
        match (&self.value, &self.or) {
            (Some(value), _) => std::slice::from_ref(value),
            (None, Some(several)) => several,
            (None, None) => &[],
        }
    }
}

/// Who said it, and when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct By {
    pub who: String,
    pub at: i64,
}

/// One reason for an answer or against it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    pub family: Family,
    /// Missing where nothing was said that could count: the thing did not
    /// answer, or it answered "General".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strength: Option<Strength>,
    /// The rule of the packs that made it, by the name it is switched off by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    pub field: String,
    /// What was seen, or the part of it that counts.
    pub value: Value,
    pub at: i64,
    pub via: String,
    /// The same in plain words. What a device wrote stands in it as text.
    pub says: String,
}

/// Where a thing says it stands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaceTold {
    pub text: String,
    pub at: i64,
    pub via: String,
}

/// A source nobody asked, and why not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotAsked {
    pub source: String,
    pub why: String,
}

/// What to do next, in one step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    #[serde(rename = "do")]
    pub what: Do,
    pub text: String,
    /// Another device to do it on: the switch to read. Filled in by whoever
    /// knows devices, never here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

/// The kinds of step, the shortest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
    Ask,
    SignIn,
    LookAtPage,
    ReadSwitch,
    GoAndLook,
    SayWhatItIs,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn words_sort_as_four_three_two_one_nought() {
        let ranks: Vec<u8> = [
            Word::Confirmed,
            Word::Sure,
            Word::Likely,
            Word::Possible,
            Word::Unknown,
        ]
        .into_iter()
        .map(Word::rank)
        .collect();
        assert_eq!(ranks, [4, 3, 2, 1, 0]);
        assert!(Word::Sure > Word::Likely);
    }

    #[test]
    fn the_families_are_those_of_the_specification() {
        let words: Vec<&str> = Family::ALL.iter().map(|family| family.id()).collect();
        assert_eq!(
            words.join(" "),
            "person maker onvif rtsp http tls ssh snmp neighbour mdns ssdp wsd windows print sip dhcp mac name \
             ports port told"
        );
        for family in Family::ALL {
            assert_eq!(serde_json::to_value(family).unwrap(), json!(family.id()));
        }
    }

    #[test]
    fn an_answer_on_the_wire_has_the_words_of_the_contract() {
        let said = Said {
            value: Some("camera".to_owned()),
            word: Word::Confirmed,
            by: Some(By {
                who: "Sara".to_owned(),
                at: 7,
            }),
            ..Said::default()
        };
        assert_eq!(
            serde_json::to_value(&said).unwrap(),
            json!({"value": "camera", "word": "confirmed", "why": [], "against": [], "by": {"who": "Sara", "at": 7}})
        );
        let step = Step {
            what: Do::SignIn,
            text: "Sign in".to_owned(),
            device_id: None,
        };
        assert_eq!(
            serde_json::to_value(&step).unwrap(),
            json!({"do": "sign_in", "text": "Sign in"})
        );
    }
}
