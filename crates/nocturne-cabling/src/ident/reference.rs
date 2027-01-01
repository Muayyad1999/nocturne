//! What a record is called by every method and in every other record.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// What a [`Ref`] leads to. The word before the colon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RefKind {
    Place,
    Gear,
    Port,
    Cable,
    Contact,
    Photo,
    Model,
    Ticket,
    /// What a person decided about a finding; its id is the finding's key.
    Decision,
    /// "This is not right": a line somebody left for Review.
    Remark,
}

impl RefKind {
    pub const ALL: [RefKind; 10] = [
        RefKind::Place,
        RefKind::Gear,
        RefKind::Port,
        RefKind::Cable,
        RefKind::Contact,
        RefKind::Photo,
        RefKind::Model,
        RefKind::Ticket,
        RefKind::Decision,
        RefKind::Remark,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            RefKind::Place => "place",
            RefKind::Gear => "gear",
            RefKind::Port => "port",
            RefKind::Cable => "cable",
            RefKind::Contact => "contact",
            RefKind::Photo => "photo",
            RefKind::Model => "model",
            RefKind::Ticket => "ticket",
            RefKind::Decision => "decision",
            RefKind::Remark => "remark",
        }
    }

    /// What a person calls it, in a sentence.
    pub const fn spoken(self) -> &'static str {
        match self {
            RefKind::Gear => "thing",
            other => other.word(),
        }
    }

    pub fn from_word(word: &str) -> Option<RefKind> {
        RefKind::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// One side of a port. A switch has fronts only; a panel's port has both, and
/// a cable in each.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Front,
    Rear,
}

impl Side {
    pub const fn letter(self) -> char {
        match self {
            Side::Front => 'f',
            Side::Rear => 'r',
        }
    }

    pub const fn other(self) -> Side {
        match self {
            Side::Front => Side::Rear,
            Side::Rear => Side::Front,
        }
    }
}

/// `place:<id>`, `gear:<id>`, `cable:<id>`, `contact:<id>` …, and
/// `port:<gear id>|f|<key>` (`r` for the rear).
///
/// A text that has been checked to be one. What a person types ("SW-B2 7") is
/// no `Ref` until it was looked up ([`super::resolve`]).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ref(Arc<str>);

/// The longest an id may be. A port's holds the name a device gives it.
const MAX: usize = 400;

/// The parts of a port's [`Ref`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortParts<'a> {
    /// The id of the thing it belongs to, without `gear:`.
    pub gear: &'a str,
    pub side: Side,
    pub key: &'a str,
}

impl Ref {
    /// The `Ref` a text spells out, or `None` where it is something else: a
    /// name, an address, a code.
    pub fn parse(text: &str) -> Option<Ref> {
        let (word, id) = text.split_once(':')?;
        let kind = RefKind::from_word(word)?;
        if id.is_empty() || id.len() > MAX || id.chars().any(char::is_control) {
            return None;
        }
        if kind == RefKind::Port {
            split_port(id)?;
        }
        Some(Ref(text.into()))
    }

    /// `kind:id`, for an id this application made itself.
    pub fn new(kind: RefKind, id: &str) -> Ref {
        Ref(format!("{}:{id}", kind.word()).into())
    }

    pub fn place(id: &str) -> Ref {
        Ref::new(RefKind::Place, id)
    }

    pub fn gear(id: &str) -> Ref {
        Ref::new(RefKind::Gear, id)
    }

    /// The thing an inventory device is, whether or not anybody wrote
    /// anything about it. Any feature can compute it, and it stays valid.
    pub fn device(device_id: &str) -> Ref {
        Ref(format!("gear:dev:{device_id}").into())
    }

    /// A port of `gear`.
    pub fn port(gear: &Ref, side: Side, key: &str) -> Ref {
        Ref(format!("port:{}|{}|{key}", gear.id(), side.letter()).into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn kind(&self) -> RefKind {
        // Checked when it was made, so the word is always one of ours.
        self.0
            .split_once(':')
            .and_then(|(word, _)| RefKind::from_word(word))
            .unwrap_or(RefKind::Gear)
    }

    /// What stands after the first colon.
    pub fn id(&self) -> &str {
        self.0.split_once(':').map_or("", |(_, id)| id)
    }

    pub fn is(&self, kind: RefKind) -> bool {
        self.kind() == kind
    }

    /// The inventory device this thing is by its name: `gear:dev:<id>`, and
    /// `gear:dev:<id>#<serial>` for one member of its stack.
    pub fn device_id(&self) -> Option<&str> {
        let id = self.0.strip_prefix("gear:dev:")?;
        Some(id.split_once('#').map_or(id, |(device, _)| device))
    }

    pub fn port_parts(&self) -> Option<PortParts<'_>> {
        split_port(self.0.strip_prefix("port:")?)
    }

    /// The thing a port belongs to.
    pub fn gear_of_port(&self) -> Option<Ref> {
        self.port_parts().map(|port| Ref::gear(port.gear))
    }

    /// The same port seen from its other side.
    pub fn other_side(&self) -> Option<Ref> {
        let port = self.port_parts()?;
        Some(Ref::port(
            &Ref::gear(port.gear),
            port.side.other(),
            port.key,
        ))
    }
}

fn split_port(id: &str) -> Option<PortParts<'_>> {
    let mut parts = id.splitn(3, '|');
    let (gear, side, key) = (parts.next()?, parts.next()?, parts.next()?);
    let side = match side {
        "f" => Side::Front,
        "r" => Side::Rear,
        _ => return None,
    };
    (!gear.is_empty() && !key.is_empty()).then_some(PortParts { gear, side, key })
}

impl fmt::Display for Ref {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Debug for Ref {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl AsRef<str> for Ref {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Serialize for Ref {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl Serialize for RefKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.word())
    }
}

impl<'de> Deserialize<'de> for Ref {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Ref, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        Ref::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "`{text}` is not the name of a record (`place:…`, `gear:…`, `port:…`)"
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ref_says_what_it_leads_to_and_everything_else_is_none() {
        let device = Ref::device("abc");
        assert_eq!(device.as_str(), "gear:dev:abc");
        assert_eq!(device.kind(), RefKind::Gear);
        assert_eq!(device.device_id(), Some("abc"));
        let member = Ref::parse("gear:dev:abc#FOC123").unwrap();
        assert_eq!(member.device_id(), Some("abc"), "one member of its stack");
        assert_eq!(Ref::gear("abc").device_id(), None, "made by hand");

        for text in [
            "",
            "SW-B2",
            "gear:",
            "10.1.1.1",
            "nothing:abc",
            "port:x|f",
            "port:x|q|1",
            "place:a\nb",
        ] {
            assert_eq!(Ref::parse(text), None, "{text:?}");
        }
        for kind in RefKind::ALL {
            let made = if kind == RefKind::Port {
                Ref::port(&Ref::gear("g"), Side::Rear, "7")
            } else {
                Ref::new(kind, "x")
            };
            assert_eq!(Ref::parse(made.as_str()), Some(made.clone()));
            assert_eq!(made.kind(), kind);
        }
    }

    #[test]
    fn a_port_keeps_whatever_its_device_calls_it() {
        let gear = Ref::device("abc");
        let port = Ref::port(&gear, Side::Front, "odd|name 1/0/5");
        let parts = port.port_parts().unwrap();
        assert_eq!(
            (parts.gear, parts.side, parts.key),
            ("dev:abc", Side::Front, "odd|name 1/0/5")
        );
        assert_eq!(port.gear_of_port(), Some(gear));
        assert_eq!(
            port.other_side().unwrap().as_str(),
            "port:dev:abc|r|odd|name 1/0/5"
        );
        assert_eq!(port.other_side().unwrap().other_side(), Some(port));
    }

    #[test]
    fn a_stored_ref_that_is_none_is_refused_by_name() {
        let refused = serde_json::from_str::<Ref>("\"SW-B2 7\"")
            .unwrap_err()
            .to_string();
        assert!(refused.contains("SW-B2 7"), "{refused}");
        assert_eq!(
            serde_json::from_str::<Ref>("\"place:a\"").unwrap(),
            Ref::place("a")
        );
    }
}
