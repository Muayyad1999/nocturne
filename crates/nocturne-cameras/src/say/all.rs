//! What is not known, counted. Every camera is in one of these numbers and in
//! one only, every number is a filter, and every group ends in what makes it
//! smaller.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{count, listed};
use crate::model::{Camera, State};
use crate::place::{Offer, Reading, Where, Word, line};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Building and the exact port.
    Exact,
    /// Alone on a port: directly, or through something nobody can read.
    Alone,
    /// On a box, its port there not known or doubted.
    Box,
    /// The port is known, and nobody has written in which building it is.
    NoBuilding,
    /// On a port with others, and nobody has named what is there.
    Behind,
    Recorder,
    Wireless,
    /// On one of several ports, or behind a switch that was read without it.
    Unclear,
    Last,
    /// The network says nothing; a person wrote the building.
    Written,
    Unseen,
    NoMac,
    NotRead,
    /// Spare, not mounted, retired: nowhere to be found, and not missing.
    Away,
}

/// The one group a camera is in.
pub fn group_of(camera: &Camera, place: &Where) -> Group {
    if camera.state != State::InUse {
        return Group::Away;
    }
    let written = place
        .building
        .as_ref()
        .is_some_and(|building| building.from == "written");
    let known = place.building.is_some();
    match place.word {
        Word::Port | Word::Shared | Word::BoxPort | Word::Box | Word::OneOf
            if !known || written =>
        {
            Group::NoBuilding
        }
        Word::Port | Word::Shared | Word::BoxPort if place.exact => Group::Exact,
        Word::Port | Word::Shared => Group::Alone,
        Word::BoxPort | Word::Box | Word::OneOf => Group::Box,
        Word::Behind => Group::Behind,
        Word::Through | Word::Recorder => Group::Recorder,
        Word::Air | Word::Wifi => Group::Wireless,
        Word::Conflict | Word::BehindSwitch | Word::Which => Group::Unclear,
        Word::Last => Group::Last,
        _ if written => Group::Written,
        Word::Placed | Word::Itself if known => Group::Written,
        Word::NoMac | Word::Placed | Word::Itself => Group::NoMac,
        Word::NotRead | Word::Asking => Group::NotRead,
        Word::Never => Group::Unseen,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Counted {
    pub group: Group,
    pub count: usize,
    /// As a part of the sentence: `9 are behind SW-CORE Gi1/0/8 …`.
    pub text: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fix: Vec<Offer>,
}

/// The line on top of the list, and its parts.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Coverage {
    pub total: usize,
    /// Cameras with switch and building, and those with the exact port.
    pub placed: usize,
    pub exact: usize,
    /// The first sentence alone, for where the groups stand beside it.
    pub head: String,
    pub text: String,
    pub groups: Vec<Counted>,
}

/// Count them. `cameras` are those the line is about: cameras, not recorders.
pub fn coverage<'a>(
    cameras: impl Iterator<Item = (&'a Camera, &'a Where)>,
    reading: &Reading,
) -> Coverage {
    let mut counts: BTreeMap<Group, usize> = BTreeMap::new();
    // The port behind which most of them are: naming it repairs them all.
    let mut behind: BTreeMap<String, (usize, Option<Offer>)> = BTreeMap::new();
    let mut total = 0;
    for (camera, place) in cameras {
        total += 1;
        let group = group_of(camera, place);
        *counts.entry(group).or_default() += 1;
        if group == Group::Behind
            && let Some(switch) = &place.switch
        {
            let port = line::at(&switch.name, switch.port.as_deref());
            let entry = behind.entry(port).or_default();
            entry.0 += 1;
            entry.1 = entry.1.take().or_else(|| place.offers.first().cloned());
        }
    }
    let of = |group: Group| counts.get(&group).copied().unwrap_or_default();
    let exact = of(Group::Exact);
    let placed = exact + of(Group::Alone) + of(Group::Box);

    let mut groups = Vec::new();
    for (&group, &n) in &counts {
        let are = if n == 1 { "is" } else { "are" };
        let hang = if n == 1 { "hangs" } else { "hang" };
        let have = if n == 1 { "has" } else { "have" };
        let mut fix = Vec::new();
        let text = match group {
            Group::Exact => format!("{n} {have} building and exact port"),
            Group::Alone => {
                format!("{n} {hang} on a port directly or through something nobody can read")
            }
            Group::Box => format!("{n} {are} on a box, the port not known or in doubt"),
            Group::NoBuilding => {
                fix.push(Offer::go("Write the buildings", "/cameras/first"));
                format!("{n} {hang} on a switch whose building nobody has written")
            }
            Group::Behind => {
                let mut ports: Vec<(&String, &(usize, Option<Offer>))> = behind.iter().collect();
                ports.sort_by_key(|(name, (count, _))| (std::cmp::Reverse(*count), *name));
                fix.extend(ports.iter().filter_map(|(port, (count, offer))| {
                    offer.as_ref().map(|offer| Offer {
                        label: format!("Name {port} ({count})"),
                        does: offer.does.clone(),
                        beside: None,
                    })
                }));
                match ports.as_slice() {
                    [(port, _)] => {
                        format!("{n} {are} behind {port}, which nobody has named yet")
                    }
                    _ => format!(
                        "{n} {are} behind {} nobody has named yet",
                        count(ports.len(), "port", "ports")
                    ),
                }
            }
            Group::Recorder => format!("{n} {are} reached through a recorder only"),
            Group::Wireless => format!("{n} {are} on a radio link or the wireless"),
            Group::Unclear => {
                let them = if n == 1 { "it" } else { "them" };
                format!("{n} {are} on one of several ports, or behind a switch read without {them}")
            }
            Group::Last => format!("{n} {are} not seen now; their last port is known"),
            Group::Written => format!("{n} {have} only the building somebody wrote"),
            Group::Unseen => {
                fix.extend(reading.not_read.first().map(|switch| {
                    Offer::go(
                        format!("Why {}?", switch.name),
                        format!("/devices/{}", switch.device_id),
                    )
                }));
                format!("{n} {are} in no table of a switch")
            }
            Group::NoMac => {
                let of = if n == 1 { "its" } else { "their" };
                format!("{n} {have} no MAC address of {of} own to be looked for by")
            }
            Group::NotRead if reading.of == 0 => {
                fix.push(Offer::go("Add the switches", "/cameras/first"));
                format!("{n} {have} no place, because no switch here can say it")
            }
            Group::NotRead => {
                fix.push(Offer::go("Read the switches", "/cameras/first"));
                if reading.asking {
                    format!("{n} {are} being looked for")
                } else {
                    format!("{n} {have} no place, because no switch has been read yet")
                }
            }
            Group::Away => format!("{n} {are} spare, not mounted or retired"),
        };
        groups.push(Counted {
            group,
            count: n,
            text,
            fix,
        });
    }

    let mut text = format!("{}: ", count(total, "camera", "cameras"));
    if total == 0 {
        text = "No cameras yet.".into();
    } else if placed > 0 {
        text.push_str(&format!(
            "{placed} {} switch and building, {exact} of them the exact port as well.",
            if placed == 1 { "has" } else { "have" }
        ));
    } else {
        text.push_str("none has switch and building yet.");
    }
    let rest: Vec<String> = groups
        .iter()
        .filter(|counted| counted.group != Group::Exact)
        .map(|counted| counted.text.clone())
        .collect();
    let head = text.clone();
    if !rest.is_empty() {
        text.push_str(&format!(" {}.", listed(&rest)));
    }
    Coverage {
        total,
        placed,
        exact,
        head,
        text,
        groups,
    }
}
