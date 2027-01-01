//! One place, or any other record or device: `places.get`.

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Access, Basis, Contact};
use nocturne_cabling::op::Said;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::list::{Tally, in_order};
use super::{PathPart, PlaceRow, basis_of, path_to};
use crate::door::Named;
use crate::ops::{any_of, refused};
use crate::picture::{self, State, States, View};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetParams {
    #[serde(rename = "ref")]
    pub of: Said,
}

/// Something that holds here, and the place it was written on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Held {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<Named>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct HeldAccess {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<Held>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub card: Option<Held>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<Held>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rules: Option<Held>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breaker: Option<Held>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Held>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Holder,
    Deputy,
    Call,
    Owner,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HeldContact {
    #[serde(rename = "ref")]
    pub contact: Ref,
    pub role: Role,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<Named>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Coverage {
    pub devices: usize,
    /// Those with an answer to go by.
    pub asked: usize,
    pub states: States,
}

#[derive(Clone, Debug, Serialize)]
pub struct LastLook {
    pub at: i64,
    pub by: String,
}

/// A place a contact stands at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DoorOf {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    pub role: Role,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlacePage {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub kind: RefKind,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record: Option<Value>,
    pub path: Vec<PathPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<PlaceRow>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<HeldAccess>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<HeldContact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Coverage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_look: Option<LastLook>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doors: Option<Vec<DoorOf>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis: Option<Basis>,
}

pub fn get(app: &App, params: &GetParams) -> AppResult<PlacePage> {
    let picture = picture::now(app)?;
    let view = picture.view();
    let of = any_of(&view, params.of.as_str()).map_err(|problem| refused(&problem))?;
    let now = now_ms();
    let row = view.records.row(&of);
    let mut page = PlacePage {
        kind: of.kind(),
        name: view.name(&of),
        record: row.map(|row| row.to_value()),
        path: path_to(&view, &of),
        children: None,
        access: None,
        contacts: Vec::new(),
        coverage: None,
        last_look: row
            .and_then(|row| row.body.checked())
            .map(|checked| LastLook {
                at: checked.at,
                by: checked.by.name.clone(),
            }),
        state: None,
        doors: None,
        basis: Some(basis_of(&view, &of)),
        of: of.clone(),
    };
    match of.kind() {
        RefKind::Place => {
            let tally = Tally::of(&view, &in_order(&view), now);
            page.children = Some(
                view.children(Some(&of))
                    .iter()
                    .filter_map(|child| PlaceRow::of(&view, child, &tally))
                    .collect(),
            );
            let states = tally.at(&of);
            page.coverage = Some(Coverage {
                devices: states.all(),
                asked: states.answers + states.silent,
                states,
            });
        }
        RefKind::Gear => page.state = Some(view.state(&of, now)),
        RefKind::Port => {
            page.state = of.gear_of_port().map(|gear| view.state(&gear, now));
        }
        RefKind::Contact => page.doors = Some(doors(&view, &of)),
        _ => {}
    }
    if matches!(of.kind(), RefKind::Place | RefKind::Gear | RefKind::Port) {
        let (access, contacts) = what_holds(&view, &of);
        page.access = (access != HeldAccess::default()).then_some(access);
        page.contacts = contacts;
    }
    Ok(page)
}

/// How one gets there and whom to call: each from the nearest place that says
/// it. What is written on the building holds in its closets.
pub fn what_holds(view: &View<'_>, of: &Ref) -> (HeldAccess, Vec<HeldContact>) {
    let mut chain: Vec<Ref> = Vec::new();
    if of.is(RefKind::Place) {
        chain.push(of.clone());
    }
    chain.extend(view.above(of));
    let whose = |at: &Ref| (at != of).then(|| Named::of(view, at));
    let nearest = |field: fn(&Access) -> Option<&String>| {
        chain.iter().find_map(|at| {
            let text = field(view.place(at)?.access.as_ref()?)?;
            Some(Held {
                text: text.clone(),
                of: whose(at),
            })
        })
    };
    let access = HeldAccess {
        key: nearest(|access| access.key.as_ref()),
        card: nearest(|access| access.card.as_ref()),
        hours: nearest(|access| access.hours.as_ref()),
        rules: nearest(|access| access.rules.as_ref()),
        breaker: nearest(|access| access.breaker.as_ref()),
        light: nearest(|access| access.light.as_ref()),
    };
    let mut contacts = Vec::new();
    let mut add = |at: &Ref, contact: &Ref, role: Role| {
        if let Some(who) = contact_of(view, contact) {
            contacts.push(HeldContact {
                contact: contact.clone(),
                role,
                name: who.rec.name.clone(),
                phone: who.phone.clone(),
                private: who.private,
                of: whose(at),
            });
        }
    };
    for (role, field) in [
        (
            Role::Holder,
            (|access| access.holder.as_ref()) as fn(&Access) -> Option<&Ref>,
        ),
        (Role::Deputy, |access| access.deputy.as_ref()),
    ] {
        let found = chain
            .iter()
            .find_map(|at| Some((at, field(view.place(at)?.access.as_ref()?)?)));
        if let Some((at, contact)) = found {
            add(at, contact, role);
        }
    }
    let call = chain.iter().find_map(|at| {
        let call = &view.place(at)?.access.as_ref()?.call;
        (!call.is_empty()).then_some((at, call))
    });
    if let Some((at, call)) = call {
        for contact in call {
            add(at, contact, Role::Call);
        }
    }
    let owner = |at: &Ref| {
        let rec = view.records.row(at)?.body.rec()?;
        rec.owner.clone()
    };
    let own = (!of.is(RefKind::Place)).then_some(of);
    if let Some((at, contact)) = own
        .into_iter()
        .chain(&chain)
        .find_map(|at| Some((at, owner(at)?)))
    {
        add(at, &contact, Role::Owner);
    }
    (access, contacts)
}

fn contact_of<'a>(view: &View<'a>, of: &Ref) -> Option<&'a Contact> {
    view.records.row(of).and_then(|row| row.contact())
}

/// Everywhere a contact is named, in the order of the tree.
fn doors(view: &View<'_>, contact: &Ref) -> Vec<DoorOf> {
    let mut doors = Vec::new();
    for of in view.records.named_by(contact) {
        let Some(row) = view.records.row(of) else {
            continue;
        };
        let mut add = |role: Role, is_it: bool| {
            if is_it {
                doors.push(DoorOf {
                    of: of.clone(),
                    name: view.spelled_path(of),
                    role,
                });
            }
        };
        if let Some(access) = row.place().and_then(|place| place.access.as_ref()) {
            add(Role::Holder, access.holder.as_ref() == Some(contact));
            add(Role::Deputy, access.deputy.as_ref() == Some(contact));
            add(Role::Call, access.call.contains(contact));
        }
        let owner = row.body.rec().and_then(|rec| rec.owner.as_ref());
        add(Role::Owner, owner == Some(contact));
    }
    doors.sort_by(|a, b| (&a.name, a.role).cmp(&(&b.name, b.role)));
    doors
}
