//! What is wrong, or worth saying, about one operation.

use serde::{Deserialize, Serialize};

use crate::ident::Ref;
use crate::op::Op;

/// What a problem does to the operation it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// It passes; this is only said.
    Look,
    /// It passes with a typed reason, which is kept with it.
    Reason,
    /// The record would contradict itself. Nothing of the list is written.
    Stop,
}

macro_rules! codes {
    ($($(#[$doc:meta])* $code:ident $level:ident;)*) => {
        /// Which problem it is. A closed list, because screens act on it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Code {
            $($(#[$doc])* $code,)*
        }

        impl Code {
            pub const ALL: &'static [Code] = &[$(Code::$code,)*];

            pub const fn level(self) -> Level {
                match self { $(Code::$code => Level::$level,)* }
            }
        }
    };
}

codes! {
    // --- What an operation names
    /// Nothing is called that.
    NotFound Stop;
    /// Several are, and none more than the others.
    Several Stop;
    /// The thing has no such port.
    NoSuchPort Stop;
    /// It is there and something else: a place where a thing is meant.
    NotThat Stop;
    /// It names what an operation makes that was itself stopped or left out.
    NeedsAnother Stop;
    /// A range of a million, or of nothing.
    Range Stop;
    // --- What it writes
    /// Only a name is needed, and it has none.
    NoName Stop;
    TooLong Stop;
    /// A value that does not fit its field.
    WrongValue Stop;
    /// This version cannot read what is written there, so it writes nothing
    /// over it.
    Unreadable Stop;
    /// It belongs to the inventory and is changed there.
    Inventory Stop;
    /// Somebody changed the row since.
    Changed Stop;
    // --- Places
    InItself Stop;
    SameName Stop;
    TooDeep Stop;
    /// Things or places are in it.
    HasContents Stop;
    /// Both places have a secret of that name, a door code for instance, and
    /// one of the two must go.
    Secrets Stop;
    /// A lab's thing in a real place, or the reverse.
    LabInReal Stop;
    // --- Codes and numbers
    CodeTaken Stop;
    CodeRetired Stop;
    NumberTaken Stop;
    NumberRetired Stop;
    // --- Things
    /// The inventory device is another thing already.
    DeviceTaken Stop;
    /// Cables or photographs hang on it.
    HangsOnIt Stop;
    /// What is to become of its cables was not said.
    SayCables Stop;
    // --- Cables
    SocketTaken Stop;
    /// Both ends in one socket.
    OneSocket Stop;
    /// Twenty-four ports here, twelve there.
    CountsDiffer Stop;
    /// A VLAN or a link group: nothing can be plugged into it.
    NoSocket Stop;
    /// Another plug than it was thought to have, or a line there is not.
    NoSuchLine Stop;

    // --- With a reason
    /// A supply of another voltage than the device takes.
    OtherVoltage Reason;

    // --- Only said
    SameNameElsewhere Look;
    /// Two things have that name, and this one was taken because it stands
    /// where the other does not.
    OthersToo Look;
    /// The device was never read, so nobody knows whether it has that port.
    PortNotRead Look;
    Reserved Look;
    Broken Look;
    Sleeper Look;
    KeepOff Look;
    /// Over 90 m in the wall, or over 100 m in all.
    TooFar Look;
    /// Multimode into single-mode.
    OtherGlass Look;
    /// Copper into a cage that needs a module.
    EmptyCage Look;
    /// It reads like a password or a door code.
    LooksSecret Look;
    /// It cannot be taken back.
    ForGood Look;
    /// What else goes with it: doors a contact stood at, cables taken out.
    AlsoGoes Look;
    /// The inventory no longer has the device.
    Gone Look;
}

/// A way out: what it is called, and what does it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub label: String,
    pub op: Op,
}

/// Something a typed name could have meant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    /// Where it is, or since when it is called otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub level: Level,
    pub code: Code,
    /// A sentence, for a person.
    pub text: String,
    /// The typed text it is about, so that one answer serves all rows alike:
    /// "No switch SW-COER. SW-CORE? Use for all 4 rows."
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    /// Names nearly like it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub near: Vec<Candidate>,
    /// What it could mean.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<Offer>,
}

impl Problem {
    pub fn new(code: Code, text: impl Into<String>) -> Problem {
        Problem {
            level: code.level(),
            code,
            text: text.into(),
            said: None,
            near: Vec::new(),
            candidates: Vec::new(),
            offers: Vec::new(),
        }
    }

    #[must_use]
    pub fn offer(mut self, label: impl Into<String>, op: Op) -> Problem {
        self.offers.push(Offer {
            label: label.into(),
            op,
        });
        self
    }

    pub fn stops(&self) -> bool {
        self.level == Level::Stop
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_on_the_wire_says_its_level_and_its_word() {
        let problem = Problem::new(Code::SocketTaken, "Panel A 9 has a cable.").offer(
            "Take the old one out",
            Op::read(serde_json::json!({"op": "cable.remove", "ref": "cable:x"})).unwrap(),
        );
        assert_eq!(
            serde_json::to_value(&problem).unwrap(),
            serde_json::json!({
                "level": "stop", "code": "socket_taken", "text": "Panel A 9 has a cable.",
                "offers": [{"label": "Take the old one out", "op": {"op": "cable.remove", "ref": "cable:x"}}]
            })
        );
        assert!(problem.stops());
        assert!(!Problem::new(Code::Reserved, "x").stops());
        assert!(Level::Look < Level::Reason && Level::Reason < Level::Stop);
    }
}
