//! What is said about a cable: too far, the wrong glass, a cage without a
//! module.

use crate::ident::Socket;
use crate::model::CableKind;

use super::{Code, Problem};

/// The most a cable in the wall may have.
pub const FIXED_AT_MOST_MM: u64 = 90_000;
/// The most between two devices, cords and all.
pub const WAY_AT_MOST_MM: u64 = 100_000;

/// The two sorts of glass that do not go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glass {
    Multi,
    Single,
}

impl Glass {
    /// What a type of cable is made of: `om3`, `OS2`. `None` for copper and
    /// for what nobody wrote.
    pub fn of(cable_type: &str) -> Option<Glass> {
        let word = cable_type.trim().to_ascii_lowercase();
        if word.starts_with("om") || word.starts_with("multi") {
            Some(Glass::Multi)
        } else if word.starts_with("os") || word.starts_with("single") {
            Some(Glass::Single)
        } else {
            None
        }
    }
}

/// Whether a type of cable is copper with a plug of eight wires.
fn is_copper(cable_type: &str) -> bool {
    let word = cable_type.trim().to_ascii_lowercase();
    word.starts_with("cat") || word == "copper" || word == "utp" || word == "stp"
}

/// What is known of a cable that is being plugged in.
#[derive(Clone, Copy, Debug, Default)]
pub struct CordFacts<'a> {
    pub kind: CableKind,
    pub cable_type: Option<&'a str>,
    pub length_mm: Option<u32>,
    /// The names and the sockets of its ends, where they are known.
    pub sockets: &'a [(&'a str, Socket)],
    /// The types of the cables it meets inside a panel.
    pub meets: &'a [(&'a str, &'a str)],
}

/// What is worth saying about it. Nothing here stops anything.
pub fn cord(facts: CordFacts<'_>) -> Vec<Problem> {
    let mut said = Vec::new();
    if facts.kind == CableKind::Fixed
        && let Some(length) = facts.length_mm.map(u64::from)
        && length > FIXED_AT_MOST_MM
        && facts.cable_type.is_none_or(is_copper)
    {
        said.push(Problem::new(
            Code::TooFar,
            format!(
                "{} m in the wall; copper carries 90 m there.",
                metres(length)
            ),
        ));
    }
    let Some(cable_type) = facts.cable_type else {
        return said;
    };
    if is_copper(cable_type) {
        for (name, socket) in facts.sockets {
            if matches!(socket, Socket::Sfp | Socket::SfpPlus | Socket::Qsfp) {
                said.push(Problem::new(
                    Code::EmptyCage,
                    format!("{name} is a cage: a copper cord needs a module in it."),
                ));
            }
        }
    }
    if let Some(glass) = Glass::of(cable_type) {
        for (name, other) in facts.meets {
            if Glass::of(other).is_some_and(|other| other != glass) {
                said.push(Problem::new(
                    Code::OtherGlass,
                    format!("{name} is {other}, and this one is {cable_type}: multimode and single-mode do not go together."),
                ));
            }
        }
    }
    said
}

/// All cables of one way together.
pub fn way_too_long(total_mm: u64) -> Option<Problem> {
    (total_mm > WAY_AT_MOST_MM).then(|| {
        Problem::new(
            Code::TooFar,
            format!(
                "{} m from end to end; copper carries 100 m.",
                metres(total_mm)
            ),
        )
    })
}

fn metres(mm: u64) -> u64 {
    mm.div_ceil(1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(facts: CordFacts<'_>) -> Vec<Code> {
        cord(facts)
            .into_iter()
            .map(|problem| problem.code)
            .collect()
    }

    #[test]
    fn what_cannot_work_is_said_and_never_stopped() {
        let fixed = CordFacts {
            kind: CableKind::Fixed,
            length_mm: Some(94_500),
            ..CordFacts::default()
        };
        assert_eq!(
            cord(fixed)[0].text,
            "95 m in the wall; copper carries 90 m there."
        );
        assert_eq!(
            codes(CordFacts {
                cable_type: Some("os2"),
                ..fixed
            }),
            [],
            "glass goes further"
        );
        assert_eq!(
            codes(CordFacts {
                kind: CableKind::Cord,
                ..fixed
            }),
            []
        );

        let cages = [("SW-B2 49", Socket::Sfp), ("Panel A 9", Socket::Copper)];
        let copper = CordFacts {
            cable_type: Some("cat6a"),
            sockets: &cages,
            ..CordFacts::default()
        };
        assert_eq!(codes(copper), [Code::EmptyCage]);
        assert_eq!(
            codes(CordFacts {
                cable_type: Some("om4"),
                ..copper
            }),
            []
        );
        assert_eq!(
            codes(CordFacts {
                cable_type: None,
                ..copper
            }),
            [],
            "not known is not copper"
        );

        let meets = [("the cable behind Panel F 3", "OS2")];
        let glass = CordFacts {
            cable_type: Some("om4"),
            meets: &meets,
            ..CordFacts::default()
        };
        assert_eq!(codes(glass), [Code::OtherGlass]);
        assert_eq!(
            codes(CordFacts {
                cable_type: Some("os2"),
                ..glass
            }),
            []
        );
        assert!(way_too_long(100_000).is_none());
        assert_eq!(way_too_long(100_001).unwrap().code, Code::TooFar);
    }
}
