//! `radio.links`: every link, what is no link and why, and what was not
//! read.

use nocturne_app::{App, AppError, AppResult};
use serde::Deserialize;

use crate::air::{Air, Device, Spot};
use crate::calls;
use crate::coverage;
use crate::ends::EndReads;
use crate::history;
use crate::links::{LinkRecord, MASTER, SLAVE};
use crate::model::{
    Control, Coverage, DeviceCoverage, EndBrief, LinkState, LinkSummary, LinksPage, ReachValue,
    ReadState, Sector, Unpaired,
};
use crate::order::{Natural, Place};
use crate::pairing::{Stand, Standing};
use crate::reach::Reaches;
use crate::state::{Hub, RadioState, Shown};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LinksParams {
    /// Links with an end at this site.
    site: Option<String>,
    /// Links with an end on this device: its id, its name or its address.
    device_id: Option<String>,
    control: Option<Control>,
    state: Option<LinkState>,
    /// Only links that are held or have something wrong with them.
    problem_only: bool,
    limit: Option<usize>,
    cursor: Option<String>,
}

fn given(text: &Option<String>) -> Option<&str> {
    text.as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// The devices a question is about.
struct Scope {
    site: Option<String>,
    device_id: Option<String>,
}

impl Scope {
    fn of(air: &Air, params: &LinksParams) -> AppResult<Scope> {
        let device_id = match given(&params.device_id) {
            Some(reference) => {
                let device = air
                    .find_device(reference)
                    .ok_or_else(|| AppError::not_found(format!("device `{reference}`")))?;
                Some(device.id.clone())
            }
            None => None,
        };
        Ok(Scope {
            site: given(&params.site).map(str::to_lowercase),
            device_id,
        })
    }

    fn holds(&self, device: &Device) -> bool {
        let here = |site: &String| {
            let of = device.site.as_deref();
            of.is_some_and(|of| of.to_lowercase() == *site)
        };
        self.site.as_ref().is_none_or(here)
            && self.device_id.as_ref().is_none_or(|id| *id == device.id)
    }

    /// A link is in it with either end. Asked about nothing in particular,
    /// so is one whose devices have all left the inventory.
    fn holds_link(&self, air: &Air, link: &LinkRecord) -> bool {
        (self.site.is_none() && self.device_id.is_none())
            || link
                .ends
                .iter()
                .filter_map(|end| end.device(air))
                .any(|device| self.holds(device))
    }
}

pub async fn links(app: &App, params: LinksParams) -> AppResult<LinksPage> {
    let limit = params.limit.unwrap_or(100).clamp(1, 500);
    let after = given(&params.cursor).map(Place::parse).transpose()?;
    let state = app.state::<RadioState>();
    let hub = state.current(app).await?;
    let air = &hub.air;
    let scope = Scope::of(air, &params)?;

    let mut rows: Vec<(Place, LinkSummary, [Option<(Spot, String)>; 2])> = hub
        .links()
        .filter(|(record, _)| scope.holds_link(air, record))
        .filter(|(_, shown)| params.control.is_none_or(|it| shown.link.control == it))
        .filter(|(_, shown)| params.state.is_none_or(|it| shown.link.state == it))
        .filter(|(_, shown)| !params.problem_only || has_a_problem(shown))
        .map(|(record, shown)| {
            let place = Place::of(&shown.link.name, &record.id);
            (place, summary(air, record, shown), whereabouts(air, record))
        })
        .filter(|(place, ..)| after.as_ref().is_none_or(|after| place > after))
        .collect();
    rows.sort_by(|(a, ..), (b, ..)| a.cmp(b));
    let more = rows.len() > limit;
    rows.truncate(limit);

    let mut devices: Vec<&Device> = air.devices.values().filter(|it| scope.holds(it)).collect();
    devices.sort_by_cached_key(|device| Natural::of(&device.name));
    let mut covered: Vec<DeviceCoverage> =
        devices.iter().map(|it| coverage::own(air, it)).collect();
    let not_point_to_point = sectors(&hub, &scope);
    let unpaired = unpaired(&hub, &scope);
    let mut gaps = hub.gaps();
    // The rest is asked of others, who can take their time: nobody waits
    // for them on this feature's account.
    drop(hub);

    match calls::monitored_coverage(app, scope.device_id.as_deref()).await {
        Ok(theirs) => {
            for entry in &mut covered {
                let of_it = theirs.iter().find(|it| it.device_id == entry.device_id);
                *entry = coverage::with_the_monitors(entry.clone(), of_it);
            }
        }
        // Of a device that is never asked nothing can be missing.
        Err(_) if covered.iter().all(|it| it.state == ReadState::Unsupported) => {}
        Err(gap) => gaps.push(format!(
            "why a radio was not read lately may be missing: {}",
            gap.sentence()
        )),
    }
    let spots: Vec<Option<(Spot, String)>> = rows
        .iter_mut()
        .flat_map(|(_, _, spots)| std::mem::take(spots))
        .collect();
    let (reaches, missed) = app.state::<Reaches>().of(app, &spots).await;
    gaps.extend(missed);
    let rows: Vec<LinkSummary> = rows
        .into_iter()
        .zip(reaches.chunks(2))
        .map(|((_, mut row, _), reach)| {
            (row.master.reach, row.slave.reach) = (reach[MASTER], reach[SLAVE]);
            row
        })
        .collect();
    let last = rows.last().filter(|_| more);
    Ok(LinksPage {
        next_cursor: last.map(|last| Place::after(&last.name, &last.id)),
        rows,
        not_point_to_point,
        unpaired,
        coverage: Coverage { devices: covered },
        gaps,
    })
}

fn has_a_problem(shown: &Shown) -> bool {
    shown.link.state == LinkState::Held || !shown.judged.problems.is_empty()
}

/// The radios of a link that something can be asked about, each with the
/// name of its device.
fn whereabouts(air: &Air, link: &LinkRecord) -> [Option<(Spot, String)>; 2] {
    link.ends.each_ref().map(|end| {
        let device = end.device(air)?;
        Some((end.spot()?, device.name.clone()))
    })
}

fn summary(air: &Air, record: &LinkRecord, shown: &Shown) -> LinkSummary {
    let reads = EndReads::both(air, record);
    let link = &shown.link;
    let [master, slave] = [MASTER, SLAVE].map(|end| {
        let (own, other) = (&reads[end], &reads[1 - end]);
        let signal = own.signal(other);
        let own_at = own.peers_at.or(own.radio_at);
        EndBrief {
            device_id: link.ends[end].device_id.clone(),
            device_name: record.ends[end].device_name.clone(),
            interface: link.ends[end].interface.clone(),
            mac: link.ends[end].mac.clone(),
            seen_as: link.ends[end].seen_as.clone(),
            manageable: link.ends[end].manageable,
            reach: ReachValue::Unknown,
            signal_dbm: signal.map(|(signal, _)| signal),
            snr_db: own.peer.and_then(|peer| peer.snr_db),
            quality_pct: own.quality(),
            read_at: signal.map_or(own_at, |(_, at)| at),
        }
    });
    let on = history::seen(air, record, shown.judged.connected);
    LinkSummary {
        id: link.id.clone(),
        name: link.name.clone(),
        control: link.control,
        state: link.state,
        held_by: link.held_by.clone(),
        master,
        slave,
        channel: on.as_ref().and_then(|on| on.channel),
        frequency_mhz: on.map(|on| on.frequency_mhz),
        one_sided: record.confirmed_at.is_none(),
        in_probation: false,
        last_evaluation: None,
        last_move: record.last_move.clone(),
        problems: shown.judged.problems.clone(),
        unverified: reads.iter().any(|reads| reads.unverified),
        lab: record.lab_id.is_some(),
    }
}

/// The radios that are no end of a link, in the order of their names.
fn standing<'a>(hub: &'a Hub, scope: &'a Scope) -> Vec<(&'a Device, &'a Stand)> {
    let mut stands: Vec<(&Device, &Stand)> = hub
        .stands
        .iter()
        .filter_map(|stand| Some((hub.air.device(&stand.spot.device_id)?, stand)))
        .filter(|(device, _)| scope.holds(device))
        .collect();
    stands.sort_by_cached_key(|(device, stand)| {
        (
            Natural::of(&device.name),
            Natural::of(&stand.spot.interface),
        )
    });
    stands
}

fn sectors(hub: &Hub, scope: &Scope) -> Vec<Sector> {
    standing(hub, scope)
        .into_iter()
        .filter_map(|(device, stand)| match stand.standing {
            Standing::Sector { stations } => Some(Sector {
                device_id: device.id.clone(),
                device_name: device.name.clone(),
                interface: stand.spot.interface.clone(),
                peers: stations,
            }),
            _ => None,
        })
        .collect()
}

fn unpaired(hub: &Hub, scope: &Scope) -> Vec<Unpaired> {
    standing(hub, scope)
        .into_iter()
        .filter_map(|(device, stand)| {
            let why = match &stand.standing {
                Standing::Sector { .. } => return None,
                Standing::Alone { why } => why.clone(),
                // Only while the feature is switched off: otherwise it is a
                // link already.
                Standing::Pair(pair) => format!(
                    "it serves {} and nobody else, and links are not made by themselves \
                     while the feature is switched off",
                    pair.ends[SLAVE].title(&hub.air)
                ),
            };
            Some(Unpaired {
                device_id: device.id.clone(),
                device_name: device.name.clone(),
                interface: stand.spot.interface.clone(),
                role: stand.role,
                why,
            })
        })
        .collect()
}
