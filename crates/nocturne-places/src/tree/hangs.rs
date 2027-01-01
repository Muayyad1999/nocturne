//! What a thing hangs on, as far as somebody wrote its cables down: for a
//! column of another list, where one line has to do.
//!
//! A cable has two ends and no direction. Which of the two hangs on the other
//! is said where it follows from what they are, or from the end at which the
//! port was written; where it does not, the answer says `either`, and nobody
//! is told that a core switch hangs on an access switch.

use nocturne_cabling::ident::{Names, Ref};
use nocturne_cabling::model::{Basis, CableKind, End, GearKind};
use serde::Serialize;

use super::basis_of;
use crate::picture::View;

/// How many panels and jacks a way is followed through. More than a building
/// has in a row, and an end for a ring that somebody wrote by mistake.
const PANELS: usize = 16;

/// Which of the two hangs on the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    Up,
    /// There is a cable between them, and nothing says which one is above.
    Either,
}

#[derive(Clone, Debug, Serialize)]
pub struct HangsOn {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    pub way: Way,
    /// How many other things it hangs on besides.
    #[serde(skip_serializing_if = "is_none")]
    pub more: usize,
    pub basis: Basis,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde hands a reference over
fn is_none(more: &usize) -> bool {
    *more == 0
}

/// Cords that carry no network: a switch does not hang on its console server.
pub(crate) fn carries_network(kind: CableKind) -> bool {
    !matches!(
        kind,
        CableKind::Power | CableKind::Console | CableKind::Stack
    )
}

/// The end at which something that answers, or hands on, stands: through
/// every panel and jack between. `None` where it ends in one of them.
pub(crate) fn far(view: &View<'_>, first: &Ref, near: u32, letter: char) -> Option<End> {
    let mut end = view.cable(first)?.across(near, letter)?.clone();
    let mut cable = first.clone();
    for _ in 0..PANELS {
        let gear = end.gear()?;
        // What neither answers nor hands on is on the way, not at its end.
        if view.kind(&gear).does().electronics || view.device_id(&gear).is_some() {
            return Some(end);
        }
        let goes_on = view.through(end.port()?)?;
        let next = view
            .records
            .in_socket(&goes_on)
            .iter()
            .find(|of| **of != cable)?;
        let written = view.cable(next)?;
        let (n, letter, _) = written
            .ends()
            .find(|(_, _, end)| end.port() == Some(&goes_on))?;
        end = written.across(n, letter)?.clone();
        cable = next.clone();
    }
    None
}

/// Whether the one at `near` hangs on the one at `far`. `None`: it is the
/// other way round, or neither hands anything on.
fn way(view: &View<'_>, near: &End, far: &End) -> Option<Way> {
    let (own, other) = (view.kind(&near.gear()?), view.kind(&far.gear()?));
    let ends_here = |kind: GearKind| kind.does().end;
    if ends_here(other) {
        return None;
    }
    if !other.does().forwards && other != GearKind::Unknown {
        return None;
    }
    if ends_here(own) {
        return Some(Way::Up);
    }
    // At the edge of a network, whatever it hands on to others.
    let edge = |kind: GearKind| {
        matches!(
            kind,
            GearKind::UnmanagedSwitch | GearKind::AccessPoint | GearKind::RadioBridge
        )
    };
    let hands_on = |kind: GearKind| kind.does().forwards && !edge(kind);
    // What is not known to hand anything on hangs on what does.
    let below = |kind: GearKind| !kind.does().forwards;
    match () {
        () if hands_on(other) && (edge(own) || below(own)) => Some(Way::Up),
        () if hands_on(own) && (edge(other) || below(other)) => None,
        // Two of a kind: who wrote "ATTIC-B on SW-1 5" named the port of the
        // one it hangs on, and did not know that of the other.
        () => match (near.port().is_some(), far.port().is_some()) {
            (false, true) => Some(Way::Up),
            (true, false) => None,
            _ => Some(Way::Either),
        },
    }
}

/// What a thing hangs on: the surest first, with the port where it is known.
pub fn hangs_on(view: &View<'_>, gear: &Ref) -> Option<HangsOn> {
    let mut all: Vec<(Way, String, Option<String>, Ref, Ref)> = Vec::new();
    for of in view.records.cables(gear) {
        let Some(cable) = view.cable(of).filter(|cable| carries_network(cable.kind)) else {
            continue;
        };
        for (n, letter, near) in cable.ends() {
            if near.gear().as_ref() != Some(gear) {
                continue;
            }
            let Some(far) = far(view, of, n, letter) else {
                continue;
            };
            let (Some(way), Some(other)) = (way(view, near, &far), far.gear()) else {
                continue;
            };
            if other != *gear {
                let port = far.port().and_then(|port| view.port_shown(port));
                all.push((way, view.name(&other), port, other, of.clone()));
            }
        }
    }
    all.sort();
    // Two cords to the same switch are one thing it hangs on.
    let mut others: Vec<&Ref> = all.iter().map(|(_, _, _, other, _)| other).collect();
    others.sort();
    others.dedup();
    let more = others.len().saturating_sub(1);
    let (way, name, port, other, cable) = all.into_iter().next()?;
    Some(HangsOn {
        of: other,
        name,
        port,
        way,
        more,
        basis: basis_of(view, &cable),
    })
}
