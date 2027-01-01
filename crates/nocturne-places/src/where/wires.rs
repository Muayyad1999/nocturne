//! What somebody wrote that hangs on a port, as far as nobody can read it: a
//! box, the boxes behind it, a radio link, an access point.

use std::collections::BTreeSet;

use nocturne_cabling::ident::{Names, Ref};
use nocturne_cabling::model::{CableKind, GearKind, GearState};
use nocturne_cabling::rules::leads_on;

use crate::picture::View;
use crate::tree::hangs::{carries_network, far};

/// More boxes in a row than anybody has, and an end for a list that was
/// written by a slip.
const MOST: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct Wired {
    /// Boxes, each after the one it hangs on.
    pub boxes: Vec<Ref>,
    pub radios: Vec<Ref>,
    pub access_points: Vec<Ref>,
    /// Switches of the inventory that can be read.
    pub switches: Vec<Ref>,
    /// Everything else, and only what is plugged into the port itself.
    pub others: Vec<Ref>,
}

/// Whether nobody can ask it which address is on which of its ports, and it
/// hands on the traffic of several all the same.
pub fn is_box(view: &View<'_>, gear: &Ref) -> bool {
    let kind = view.kind(gear);
    kind == GearKind::UnmanagedSwitch
        || leads_on(kind)
            && kind != GearKind::RadioBridge
            && view.device(gear).is_none_or(|device| !device.readable)
}

/// From one thing to what is at the other ends of its cables, or of those in
/// one of its ports.
fn across(view: &View<'_>, gear: &Ref, port: Option<&Ref>) -> Vec<(Ref, CableKind)> {
    let mut found = Vec::new();
    let cables = match port {
        Some(port) => view.records.in_socket(port),
        None => view.records.cables(gear),
    };
    for of in cables {
        let Some(cable) = view.cable(of).filter(|cable| carries_network(cable.kind)) else {
            continue;
        };
        for (n, letter, near) in cable.ends() {
            let from_here = match port {
                Some(port) => near.port() == Some(port),
                None => near.gear().as_ref() == Some(gear),
            };
            let there = from_here
                .then(|| far(view, of, n, letter)?.gear())
                .flatten()
                .filter(|there| there != gear);
            if let Some(there) = there {
                found.push((there, cable.kind));
            }
        }
    }
    found
}

/// What is written on a port of a switch, through every box behind it.
pub fn on_port(view: &View<'_>, port: &Ref) -> Wired {
    let mut wired = Wired::default();
    let Some(switch) = port.gear_of_port() else {
        return wired;
    };
    let mut met: BTreeSet<Ref> = BTreeSet::from([switch.clone()]);
    let mut open: Vec<Ref> = Vec::new();
    for (of, _) in across(view, &switch, Some(port)) {
        sort_in(view, &mut wired, &mut met, &mut open, of, true);
    }
    while let Some(at) = open.pop() {
        for (of, _) in across(view, &at, None) {
            sort_in(view, &mut wired, &mut met, &mut open, of, false);
        }
    }
    wired
}

fn sort_in(
    view: &View<'_>,
    wired: &mut Wired,
    met: &mut BTreeSet<Ref>,
    open: &mut Vec<Ref>,
    of: Ref,
    first: bool,
) {
    let taken_out = view
        .gear(&of)
        .is_some_and(|gear| gear.state != GearState::InPlace);
    if taken_out || met.len() > MOST || !met.insert(of.clone()) {
        return;
    }
    let kind = view.kind(&of);
    if kind == GearKind::RadioBridge {
        wired.radios.push(of);
    } else if is_box(view, &of) {
        open.push(of.clone());
        wired.boxes.push(of);
    } else if kind == GearKind::AccessPoint {
        wired.access_points.push(of);
    } else if leads_on(kind) {
        wired.switches.push(of);
    } else if kind == GearKind::MediaConverter {
        // It hands on everything, and has no ports to be on.
        open.push(of);
    } else if first {
        wired.others.push(of);
    }
}

/// The radio at the other end of the link, where somebody wrote it.
pub fn far_radio(view: &View<'_>, radio: &Ref) -> Option<Ref> {
    let mut others = across(view, radio, None)
        .into_iter()
        .filter(|(of, kind)| *kind == CableKind::Radio && view.kind(of) == GearKind::RadioBridge)
        .map(|(of, _)| of);
    let other = others.next()?;
    // One that talks to several has no other side.
    others.next().is_none().then_some(other)
}

/// On which of these boxes somebody wrote it, and into which port of it.
pub fn written_on(view: &View<'_>, thing: &Ref, boxes: &[Ref]) -> Option<(Ref, Option<Ref>, Ref)> {
    let mut found = None;
    for of in view.records.cables(thing) {
        let Some(cable) = view.cable(of).filter(|cable| carries_network(cable.kind)) else {
            continue;
        };
        for (n, letter, near) in cable.ends() {
            if near.gear().as_ref() != Some(thing) {
                continue;
            }
            let Some(there) = far(view, of, n, letter) else {
                continue;
            };
            let Some(gear) = there.gear().filter(|gear| boxes.contains(gear)) else {
                continue;
            };
            let port = there.port().cloned();
            if port.is_some() || found.is_none() {
                found = Some((gear, port, of.clone()));
            }
        }
    }
    found
}
