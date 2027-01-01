//! The checks themselves: one function per entry in the catalogue.
//!
//! A check is a pure function of the [`World`], the settings and a
//! [`CheckReport`]. It has three jobs, and the third is the one that decides
//! whether this feature is worth having:
//!
//! 1. report what it found, with the evidence it decided from;
//! 2. mark every device it reached a verdict for ([`CheckReport::ok`]);
//! 3. mark every device it could *not* decide for, and why
//!    ([`CheckReport::skip`]) — never silence.
//!
//! Each check's own file carries, next to the code, the reasoning for every
//! look-alike it deliberately stays quiet about. Those comments are the
//! specification of the check; the tests next to them are the proof.

pub mod config;
pub mod fleet;
pub mod l2;
pub mod l3;
pub mod physical;
pub mod qos;
pub mod security;
mod segments;

use nocturne_drivers::model::Interface;

use crate::links::{self, End, Link};
use crate::report::CheckReport;
use crate::world::{DeviceData, World, canonical};

/// Both ends of a link, with the collected interface of each.
pub(crate) type Ends<'a> = (&'a DeviceData, &'a Interface, &'a DeviceData, &'a Interface);

pub(crate) const NO_INTERFACES: &str = "no interface data collected for one end of the link";
pub(crate) const PORT_NOT_COLLECTED: &str =
    "the port at one end of the link is not in that device's collected interfaces";
pub(crate) const NO_LINK: &str = "no link to another managed device";

/// Said by every check that goes by the samples of monitoring.
pub(crate) const STOPPED: &str = "the newest sample is older than the sustained period \
     (`thresholds.sustained_minutes`, at least 15 minutes): monitoring has stopped, the device \
     does not answer, or it is polled less often than that, so how it is now is not known";
pub(crate) const TOO_SHORT: &str = "measured too briefly since the last gap in the samples to tell \
     a state from a burst (fewer than five samples, or less than \
     `thresholds.sustained_minutes`)";

/// Resolve a link to the two interfaces it joins, or say why it cannot be.
pub(crate) fn link_ends<'a>(world: &'a World, link: &'a Link) -> Result<Ends<'a>, &'static str> {
    let (Some(a), Some(b)) = (
        world.device(&link.a.device_id),
        world.device(&link.b.device_id),
    ) else {
        // A device deleted between loading and now.
        return Err(NO_INTERFACES);
    };
    if a.interfaces.is_none() || b.interfaces.is_none() {
        return Err(NO_INTERFACES);
    }
    let (Some(a_port), Some(b_port)) = (
        a.interface(&link.a.interface),
        b.interface(&link.b.interface),
    ) else {
        return Err(PORT_NOT_COLLECTED);
    };
    Ok((a, a_port, b, b_port))
}

/// A finding about a port is held under the name its device gives the port.
fn port_of<'a>(world: &'a World, end: &'a End) -> &'a str {
    world
        .device(&end.device_id)
        .and_then(|data| data.interface(&end.interface))
        .map_or(end.interface.as_str(), |port| port.name.as_str())
}

/// Mark both ends of a link as not decidable — the two devices, and the two
/// ports: a switch whose other uplink was judged has still not been judged on
/// this one.
pub(crate) fn skip_link(
    world: &World,
    report: &mut CheckReport,
    link: &Link,
    reason: &'static str,
) {
    for end in [&link.a, &link.b] {
        report.skip(&end.device_id, reason);
        report.undecided(&end.device_id, port_of(world, end));
    }
}

/// Mark both ends of a link as decided for.
pub(crate) fn judge_link(world: &World, report: &mut CheckReport, link: &Link) {
    for end in [&link.a, &link.b] {
        report.ok(&end.device_id);
        report.judged(&end.device_id, port_of(world, end));
    }
}

/// The link has nothing this check could compare — a port that is no trunk
/// has no native VLAN — and that much is known. Not a verdict, but the end of
/// a finding from when it had.
pub(crate) fn nothing_on_link(
    world: &World,
    report: &mut CheckReport,
    link: &Link,
    reason: &'static str,
) {
    for end in [&link.a, &link.b] {
        report.skip(&end.device_id, reason);
        report.judged(&end.device_id, port_of(world, end));
    }
}

/// As [`skip_rest`], for the checks that compare the two ends of a link: a
/// device whose neighbours were read and that has no link is one with nothing
/// to compare, and a finding about a link it had is over.
pub(crate) fn no_link_for_the_rest(world: &World, report: &mut CheckReport) {
    hold_unnamed_links(world, report);
    for data in world.targets() {
        if data.neighbors.is_some() {
            report.nothing(data.id(), NO_LINK);
        } else {
            report.skip(data.id(), NO_LINK);
        }
    }
}

/// A link is left out where nobody can say which device is at its other end:
/// the far switch was entered a second time, and two entries answer to the
/// name. The cable is where it was, and so is what was wrong with it. A
/// finding whose port still has the same neighbour is held, whatever was
/// decided about the other links of its device.
fn hold_unnamed_links(world: &World, report: &mut CheckReport) {
    for data in world.targets() {
        for held in world.held(report.check, data.id()) {
            let port = canonical(&held.subject);
            let linked = world.links.iter().any(|link| {
                link.ends_from(data.id())
                    .is_some_and(|(near, _)| canonical(&near.interface) == port)
            });
            let same_neighbor = || {
                data.neighbors_of(&held.subject).any(|neighbor| {
                    held.related
                        .iter()
                        .filter_map(|id| world.device(id))
                        .any(|far| links::names(neighbor, far))
                })
            };
            if !linked && same_neighbor() {
                report.undecided(data.id(), &held.subject);
            }
        }
    }
}

/// Checks whose findings are about a port, by the name the device gives it…
const ABOUT_PORTS: [&str; 10] = [
    "duplex_mismatch",
    "half_duplex_uplink",
    "speed_mismatch",
    "mtu_mismatch",
    "interface_errors",
    "err_disabled",
    "down_uplink",
    "native_vlan_mismatch",
    "trunk_vlan_mismatch",
    "subnet_mask_mismatch",
];
/// …and the two that may have it from monitoring or from a log line, where a
/// port can go by a name the device's own listing does not use.
const ABOUT_MEASURED_PORTS: [&str; 2] = ["interface_flapping", "high_utilisation"];

/// A finding about a port that its device does not list any more is over: the
/// module was pulled, the tunnel was deleted, the stack member went home.
///
/// Not at the first listing without it. One that was cut short reads like a
/// switch with fewer ports, and "it is over" about trouble that goes on is the
/// worst thing an alert can say. The next listing settles it.
pub(crate) fn ports_gone(world: &World, report: &mut CheckReport) {
    let measured = ABOUT_MEASURED_PORTS.contains(&report.check);
    if !measured && !ABOUT_PORTS.contains(&report.check) {
        return;
    }
    for data in world.targets() {
        // An empty listing is a device that did not say, not one without ports.
        let Some(listing) = data
            .interfaces
            .as_ref()
            .filter(|read| !read.rows.is_empty())
        else {
            continue;
        };
        for held in world.held(report.check, data.id()) {
            if data.interface(&held.subject).is_some() {
                continue;
            }
            match held.missing_at {
                Some(since) if since < listing.at => report.over(
                    &held.id,
                    format!(
                        "{} is not among the interfaces of {} any more",
                        held.subject,
                        data.name()
                    ),
                ),
                Some(since) => report.missing(&held.id, since),
                // Never listed by this name, as far as anybody knows.
                None if measured && data.previous_interface(&held.subject).is_none() => {}
                None => report.missing(&held.id, listing.at),
            }
        }
    }
}

/// Every target device the check neither decided for nor explained is
/// explained now. Called at the end of a check so that the coverage report
/// accounts for every device, every time.
pub(crate) fn skip_rest(world: &World, report: &mut CheckReport, reason: &'static str) {
    let ids: Vec<String> = world.targets().map(|data| data.id().to_string()).collect();
    for id in ids {
        report.skip(&id, reason);
    }
}

/// The device of a pair that owns a finding about both: the lower id, so that
/// the finding keeps its identity whichever end a scan starts from.
pub(crate) fn owner<'a>(one: &'a str, other: &'a str) -> (&'a str, &'a str) {
    if one <= other {
        (one, other)
    } else {
        (other, one)
    }
}
