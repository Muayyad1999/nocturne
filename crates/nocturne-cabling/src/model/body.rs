//! One row of the record, whatever it is about.

use serde_json::Value;

use crate::ident::{Ref, RefKind};

use super::{Cable, Checked, Contact, Decision, Gear, Place, Port, Rec, Remark, Src};

/// A record: what it is called, which step wrote it last, and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub of: Ref,
    /// The number of the step that wrote it last. Steps are numbered in the
    /// order they were written, so "changed since" is a comparison, and who
    /// changed it is one look into the history.
    pub rev: i64,
    pub body: Body,
}

/// What a record says. A new kind of record is one line in each match here.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Place(Place),
    Gear(Gear),
    Port(Port),
    Cable(Cable),
    Contact(Contact),
    Decision(Decision),
    Remark(Remark),
}

impl Body {
    /// The kinds of record this build can keep.
    pub const KINDS: [RefKind; 7] = [
        RefKind::Place,
        RefKind::Gear,
        RefKind::Port,
        RefKind::Cable,
        RefKind::Contact,
        RefKind::Decision,
        RefKind::Remark,
    ];

    /// Read a stored body. A kind this build does not know, and a body that
    /// does not fit its kind, are both an error that says so: such a row is
    /// left out and named, and never overwritten.
    pub fn read(kind: RefKind, text: &str) -> Result<Body, String> {
        fn to<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
            serde_json::from_str(text).map_err(|err| err.to_string())
        }
        Ok(match kind {
            RefKind::Place => Body::Place(to(text)?),
            RefKind::Gear => Body::Gear(to(text)?),
            RefKind::Port => Body::Port(to(text)?),
            RefKind::Cable => Body::Cable(to(text)?),
            RefKind::Contact => Body::Contact(to(text)?),
            RefKind::Decision => Body::Decision(to(text)?),
            RefKind::Remark => Body::Remark(to(text)?),
            RefKind::Photo | RefKind::Model | RefKind::Ticket => {
                return Err(format!("this version keeps no {}s", kind.word()));
            }
        })
    }

    pub fn kind(&self) -> RefKind {
        match self {
            Body::Place(_) => RefKind::Place,
            Body::Gear(_) => RefKind::Gear,
            Body::Port(_) => RefKind::Port,
            Body::Cable(_) => RefKind::Cable,
            Body::Contact(_) => RefKind::Contact,
            Body::Decision(_) => RefKind::Decision,
            Body::Remark(_) => RefKind::Remark,
        }
    }

    pub fn to_value(&self) -> Value {
        let value = match self {
            Body::Place(place) => serde_json::to_value(place),
            Body::Gear(gear) => serde_json::to_value(gear),
            Body::Port(port) => serde_json::to_value(port),
            Body::Cable(cable) => serde_json::to_value(cable),
            Body::Contact(contact) => serde_json::to_value(contact),
            Body::Decision(decision) => serde_json::to_value(decision),
            Body::Remark(remark) => serde_json::to_value(remark),
        };
        // Plain data with text for keys: there is nothing in it JSON refuses.
        value.unwrap_or(Value::Null)
    }

    /// The fields every record has; a port, a decision and a remark have only
    /// some of them.
    pub fn rec(&self) -> Option<&Rec> {
        match self {
            Body::Place(place) => Some(&place.rec),
            Body::Gear(gear) => Some(&gear.rec),
            Body::Cable(cable) => Some(&cable.rec),
            Body::Contact(contact) => Some(&contact.rec),
            Body::Port(_) | Body::Decision(_) | Body::Remark(_) => None,
        }
    }

    pub fn rec_mut(&mut self) -> Option<&mut Rec> {
        match self {
            Body::Place(place) => Some(&mut place.rec),
            Body::Gear(gear) => Some(&mut gear.rec),
            Body::Cable(cable) => Some(&mut cable.rec),
            Body::Contact(contact) => Some(&mut contact.rec),
            Body::Port(_) | Body::Decision(_) | Body::Remark(_) => None,
        }
    }

    pub fn src(&self) -> &Src {
        match self {
            Body::Place(place) => &place.rec.src,
            Body::Gear(gear) => &gear.rec.src,
            Body::Cable(cable) => &cable.rec.src,
            Body::Contact(contact) => &contact.rec.src,
            Body::Port(port) => &port.src,
            Body::Decision(decision) => &decision.src,
            Body::Remark(remark) => &remark.src,
        }
    }

    pub fn src_mut(&mut self) -> &mut Src {
        match self {
            Body::Place(place) => &mut place.rec.src,
            Body::Gear(gear) => &mut gear.rec.src,
            Body::Cable(cable) => &mut cable.rec.src,
            Body::Contact(contact) => &mut contact.rec.src,
            Body::Port(port) => &mut port.src,
            Body::Decision(decision) => &mut decision.src,
            Body::Remark(remark) => &mut remark.src,
        }
    }

    pub fn checked(&self) -> Option<&Checked> {
        match self {
            Body::Port(port) => port.checked.as_ref(),
            _ => self.rec().and_then(|rec| rec.checked.as_ref()),
        }
    }

    /// Whether two bodies say the same, whoever wrote them and when.
    pub fn says_the_same(&self, other: &Body) -> bool {
        let bare = |body: &Body| {
            let mut body = body.clone();
            *body.src_mut() = Src::default();
            body
        };
        bare(self) == bare(other)
    }
}

impl Row {
    pub fn place(&self) -> Option<&Place> {
        match &self.body {
            Body::Place(place) => Some(place),
            _ => None,
        }
    }

    pub fn gear(&self) -> Option<&Gear> {
        match &self.body {
            Body::Gear(gear) => Some(gear),
            _ => None,
        }
    }

    pub fn port(&self) -> Option<&Port> {
        match &self.body {
            Body::Port(port) => Some(port),
            _ => None,
        }
    }

    pub fn cable(&self) -> Option<&Cable> {
        match &self.body {
            Body::Cable(cable) => Some(cable),
            _ => None,
        }
    }

    pub fn contact(&self) -> Option<&Contact> {
        match &self.body {
            Body::Contact(contact) => Some(contact),
            _ => None,
        }
    }

    /// As it is answered: the body with `ref` and `rev` in front.
    pub fn to_value(&self) -> Value {
        let mut answer = serde_json::Map::new();
        answer.insert("ref".into(), Value::String(self.of.to_string()));
        answer.insert("rev".into(), Value::from(self.rev));
        if let Value::Object(body) = self.body.to_value() {
            answer.extend(body);
        }
        Value::Object(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Alias, GearKind, How, PlaceKind, Who};
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_body_keeps_what_a_newer_version_wrote_into_it() {
        let text = json!({
            "name": "Closet 2", "kind": "closet", "parent": "place:b",
            "src": {"how": "import", "by": {"kind": "here", "id": "here", "name": "This computer"}, "at": 5, "step": 9, "quote": "Closet  2"},
            "humidity": {"max": 60}
        })
        .to_string();
        let body = Body::read(RefKind::Place, &text).unwrap();
        let Body::Place(place) = &body else {
            panic!("a place")
        };
        assert_eq!(place.rec.name, "Closet 2");
        assert_eq!(
            place.rest,
            *json!({"humidity": {"max": 60}}).as_object().unwrap()
        );
        let again = body.to_value();
        assert_eq!(again["humidity"]["max"], 60);
        assert_eq!(again["src"]["quote"], "Closet  2");
        assert_eq!(
            again.get("rank"),
            None,
            "what is not known is absent, never 0 or empty"
        );
        assert_eq!(again.get("aliases"), None);
    }

    #[test]
    fn a_row_that_cannot_be_read_says_why() {
        assert!(
            Body::read(RefKind::Place, r#"{"kind": "castle"}"#)
                .unwrap_err()
                .contains("castle")
        );
        assert!(Body::read(RefKind::Gear, "{").is_err());
        assert!(
            Body::read(RefKind::Photo, "{}")
                .unwrap_err()
                .contains("photo")
        );
    }

    #[test]
    fn who_wrote_it_is_no_part_of_what_it_says() {
        let mut place = Place {
            kind: PlaceKind::Building,
            ..Place::default()
        };
        place.rec.name = "Building B".into();
        let one = Body::Place(place.clone());
        place.rec.src = Src {
            how: How::Import,
            by: Who::nocturne(),
            at: 7,
            step: 3,
            quote: None,
        };
        let other = Body::Place(place.clone());
        assert!(one.says_the_same(&other) && one != other);
        place.rec.aliases.push(Alias {
            name: "Old Mill".into(),
            until: None,
        });
        assert!(!one.says_the_same(&Body::Place(place)));
    }

    #[test]
    fn the_answer_has_its_name_and_its_number_in_front() {
        let row = Row {
            of: Ref::gear("x"),
            rev: 12,
            body: Body::Gear(Gear {
                kind: GearKind::UnmanagedSwitch,
                ports: Some("8p".into()),
                ..Gear::default()
            }),
        };
        let answer = row.to_value();
        assert_eq!(answer["ref"], "gear:x");
        assert_eq!(answer["rev"], 12);
        assert_eq!(answer["kind"], "unmanaged_switch");
        assert_eq!(answer.get("name"), None, "nobody wrote one");
        assert_eq!(answer.get("state"), None, "in place, as usual");
    }
}
