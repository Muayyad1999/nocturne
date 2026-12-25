//! The operations: everything that can be done to the records.
//!
//! The contract is "One door for every write" in `docs/dev/spec-physical.md`.
//! An operation is an object with the word `op`; `place.save`, `gear.put` and
//! so on. What does what lies in one file a family, and a family that comes
//! with a later delivery is there from the start with nothing in it, so
//! filling it touches no shared file.
//!
//! What an operation names ([`Said`]) may be typed: a [`Ref`], `tmp:x` for
//! what an earlier operation of the same list makes, a name, an address, a
//! code. What it writes ([`Set`]) is merged into what is there: a field that
//! is not named stays, `null` empties it, an object is merged key by key, a
//! list is replaced whole.

mod cable;
mod contact;
mod decide;
mod gear;
mod photo;
mod place;
mod plan;
mod port;
mod said;
mod set;
mod stamp;
mod stock;
mod swap;

use std::fmt;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

pub use cable::{CableOp, Connect, MoveEnd, OnTaken, RemoveCable, SaveCable, Which};
pub use contact::{ContactOp, RemoveContact, SaveContact};
pub use decide::{AddRemark, DecideOn, RemarkOp, SettleOp};
pub use gear::{Cables, GearOp, PutGear, RemoveGear, RetireGear, SaveGear};
pub use photo::PhotoOp;
pub use place::{Contents, MergePlaces, MovePlace, PlaceOp, RemovePlace, SavePlace, WhichOne};
pub use plan::PlanOp;
pub use port::{PortOp, WritePorts};
pub use said::{OutOfSight, Said, Side};
pub use set::{Set, Settable, Wrong};
pub use stamp::StampOp;
pub use stock::StockOp;
pub use swap::SwapOp;

/// The most operations one step may have.
pub const MAX_OPS: usize = 20_000;

/// What a person must be allowed to do for something, at every thing it
/// touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    /// Look.
    See,
    /// Be there: tick, note, test, photograph, see whom to call.
    Field,
    /// Write, settle, undo.
    Document,
    /// Merge, remove for good, forget, change the settings.
    Arrange,
}

macro_rules! families {
    ($($(#[$doc:meta])* $family:ident($of:ty) $head:literal;)*) => {
        /// One operation, by its family.
        #[derive(Clone, Debug, PartialEq)]
        pub enum Op {
            $($(#[$doc])* $family($of),)*
        }

        impl Op {
            /// Every word this build knows.
            pub fn words() -> Vec<&'static str> {
                let mut words = Vec::new();
                $(words.extend_from_slice(<$of as Family>::WORDS);)*
                words
            }

            /// The operation's own word: `gear.put`.
            pub fn word(&self) -> &'static str {
                match self { $(Op::$family(op) => op.word(),)* }
            }

            /// What one must be allowed to do for it.
            pub fn right(&self) -> Right {
                match self { $(Op::$family(op) => op.right(),)* }
            }

            /// Read one operation. The error is a sentence that names what is
            /// wrong with it, and never repeats what somebody wrote in it.
            pub fn read(value: Value) -> Result<Op, String> {
                let word = value
                    .get("op")
                    .and_then(Value::as_str)
                    .ok_or("an operation needs its word, for instance `\"op\": \"gear.put\"`")?
                    .to_owned();
                $(
                    if <$of as Family>::WORDS.contains(&word.as_str()) {
                        let op: $of = serde_json::from_value(value)
                            .map_err(|err| format!("`{word}`: {err}"))?;
                        op.check().map_err(|why| format!("`{word}`: {why}"))?;
                        return Ok(Op::$family(op));
                    }
                )*
                let family = word.split('.').next().unwrap_or_default();
                Err(match family {
                    $($head if <$of as Family>::WORDS.is_empty() => {
                        format!("`{word}` comes with a later version")
                    })*
                    _ => format!("there is no operation `{word}`; there is {}", Op::words().join(", ")),
                })
            }

            fn to_value(&self) -> Value {
                match self {
                    $(Op::$family(op) => serde_json::to_value(op),)*
                }
                // Plain data with text for keys: nothing in it JSON refuses.
                .unwrap_or(Value::Null)
            }
        }
    };
}

families! {
    /// Sites, buildings, rooms, racks.
    Place(PlaceOp) "place";
    /// People to call.
    Contact(ContactOp) "contact";
    /// Things: where they are, what they are.
    Gear(GearOp) "gear";
    Port(PortOp) "port";
    Cable(CableOp) "cable";
    /// Findings a person decided about.
    Settle(SettleOp) "decide";
    /// "This is not right."
    Remark(RemarkOp) "remark";
    /// D5: another box in a thing's place, two records that are one thing, a
    /// panel into a link.
    Swap(SwapOp) "swap";
    /// D7.
    Photo(PhotoOp) "photo";
    /// D7: a floor plan and its pins.
    Plan(PlanOp) "plan";
    /// D8: somebody stood there and looked.
    Stamp(StampOp) "stamp";
    /// D11: cords and modules in a store.
    Stock(StockOp) "stock";
}

/// What a family of operations answers about itself. A later one is in here
/// with no words, and gets them with its delivery.
pub trait Family: Serialize + DeserializeOwned {
    const WORDS: &'static [&'static str];

    fn word(&self) -> &'static str;

    fn right(&self) -> Right;

    /// What can be told from the operation alone, before anything is looked
    /// up: a field there is not, both ways of naming a thing at once.
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

impl Serialize for Op {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Op {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Op, D::Error> {
        Op::read(Value::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for Right {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Right::See => "see",
            Right::Field => "field",
            Right::Document => "document",
            Right::Arrange => "arrange",
        })
    }
}

/// Naming a record that is there and one that is yet to be made are two
/// different things, and one operation does one of them.
fn one_of(of: &Option<Said>, tmp: &Option<String>) -> Result<(), String> {
    match (of, tmp) {
        (Some(_), Some(_)) => Err(
            "give `ref` for something that is there, or `tmp` for something new, not both".into(),
        ),
        (_, Some(tmp)) if tmp.trim().is_empty() || tmp.len() > 200 => {
            Err("`tmp` is a short name of your own, for instance `b1`".into())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn every_operation_of_the_first_delivery_reads_and_writes_as_it_was() {
        let all = [
            json!({"op": "place.save", "tmp": "b", "kind": "building", "name": "Building B", "parent": "tmp:hq", "before": "Building C"}),
            json!({"op": "place.save", "ref": "place:x", "rev": 4, "short": null, "access": {"holder": "Bob", "key": "K-12"}}),
            json!({"op": "place.move", "ref": "Closet 2", "to": "HQ / Building B", "before": "Closet 3"}),
            json!({"op": "place.move", "ref": "Closet 2", "to": null}),
            json!({"op": "place.merge", "keep": "place:a", "drop": "place:b", "secrets": {"Door code": "keep"}}),
            json!({"op": "place.remove", "ref": "place:a", "contents": "lift"}),
            json!({"op": "contact.save", "tmp": "bob", "name": "Bob", "phone": "+43 1 234"}),
            json!({"op": "contact.remove", "ref": "contact:x"}),
            json!({"op": "gear.save", "tmp": "attic", "name": "ATTIC-B", "kind": "unmanaged_switch", "ports": "8p", "place": "Building C"}),
            json!({"op": "gear.put", "ref": "SW-B2", "place": "Closet 2A", "at": {"spot": "above the door"}}),
            json!({"op": "gear.put", "ref": "VM-1", "nowhere": "virtual"}),
            json!({"op": "gear.retire", "ref": "SW-B2", "cables": "take_out"}),
            json!({"op": "gear.remove", "ref": "gear:x"}),
            json!({"op": "port.write", "ports": ["SW-B2 7", "SW-B2 [9-12]"], "set": {"label": "Lift", "mark": null}}),
            json!({"op": "cable.connect", "a": "SW-CORE Gi1/0/5", "b": "ATTIC-B", "cable": {"kind": "fixed"}}),
            json!({"op": "cable.connect", "a": ["SW-B2 1", "SW-B2 2"], "b": {"place": "Building C", "text": "through the ceiling"}, "on_taken": "move", "order": "reversed"}),
            json!({"op": "cable.save", "ref": "cable:x", "look": {"colour": "blue"}}),
            json!({"op": "cable.move_end", "ref": "cable:x", "end": "b", "to": "Panel A 9", "line": 3}),
            json!({"op": "cable.remove", "ref": "cable:x", "whole_run": true}),
            json!({"op": "decide", "key": "k", "do": "ignore", "why": "comes on Monday", "until": 9}),
            json!({"op": "remark.add", "of": "Panel A 12", "text": "nothing is in it"}),
        ];
        for value in all {
            let op = Op::read(value.clone()).unwrap_or_else(|why| panic!("{value}: {why}"));
            assert_eq!(serde_json::to_value(&op).unwrap(), value, "{}", op.word());
            assert_eq!(op.word(), value["op"]);
        }
    }

    #[test]
    fn every_word_a_family_names_is_read_by_it() {
        for word in Op::words() {
            // Every operation lacks something here, and says what: it is not
            // told that there is no such operation.
            if let Err(why) = Op::read(json!({"op": word})) {
                assert!(!why.contains("there is no operation"), "{word}: {why}");
            }
        }
        assert_eq!(Op::words().len(), 17);
    }

    #[test]
    fn a_wrong_operation_says_what_is_wrong_with_it() {
        let why = |value| Op::read(value).unwrap_err();
        assert!(why(json!({"ref": "x"})).contains("needs its word"));
        assert!(
            why(json!({"op": "gear.explode"})).contains("there is no operation `gear.explode`")
        );
        assert!(why(json!({"op": "photo.save", "of": []})).contains("later version"));
        let field = why(json!({"op": "gear.save", "tmp": "x", "colour": "blue"}));
        assert!(
            field.contains("`colour`") && field.contains("model"),
            "{field}"
        );
        assert!(why(json!({"op": "gear.put"})).contains("ref"));
        assert!(why(json!({"op": "place.save", "ref": "a", "tmp": "b"})).contains("not both"));
        assert!(
            why(json!({"op": "place.save", "ref": "a", "src": {}})).contains("`src`"),
            "not anybody's to write"
        );
        assert!(
            why(json!({"op": "place.remove", "ref": "a", "content": "lift"})).contains("content")
        );
    }

    #[test]
    fn what_removes_or_merges_takes_the_higher_right() {
        let right = |value| Op::read(value).unwrap().right();
        assert_eq!(
            right(json!({"op": "place.save", "tmp": "a", "name": "B"})),
            Right::Document
        );
        assert_eq!(
            right(json!({"op": "place.remove", "ref": "a"})),
            Right::Arrange
        );
        assert_eq!(
            right(json!({"op": "gear.remove", "ref": "a"})),
            Right::Arrange
        );
        assert_eq!(
            right(json!({"op": "remark.add", "of": "a", "text": "b"})),
            Right::Field
        );
        assert!(Right::See < Right::Field && Right::Document < Right::Arrange);
    }
}
