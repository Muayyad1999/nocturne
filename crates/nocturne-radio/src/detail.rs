//! `radio.link.get`: one link, its two ends as last read, how each is
//! reached and which rungs of the ladder are done.

use nocturne_app::{App, AppResult};
use serde_json::Value;

use crate::air::{Air, Spot};
use crate::calls::{self, Gap};
use crate::coverage;
use crate::ends::EndReads;
use crate::ladder::{self, Known};
use crate::links::{LinkRecord, MASTER, SLAVE};
use crate::model::{DeviceCoverage, EndStatus, LinkDetail, Reach, ReadState};
use crate::reach::{self, Asking, Reaches};
use crate::state::RadioState;

/// What is asked of others about one end.
struct Asked {
    /// Its radio, when that can be asked about.
    spot: Option<Spot>,
    /// `<device> <interface>`, or its name or address.
    title: String,
    /// Why nothing can be asked about it.
    without: Option<String>,
    covered: Option<DeviceCoverage>,
}

impl Asked {
    fn of(air: &Air, link: &LinkRecord, end: usize) -> Asked {
        let record = &link.ends[end];
        let device = record.device(air);
        let spot = device.and_then(|_| record.spot());
        let place = record.place(air);
        let without = match (&device, &spot) {
            (None, _) => Some(format!("{place} is not in the inventory")),
            (Some(_), None) => Some(format!(
                "which of the radios of {place} it is, is not known"
            )),
            (Some(_), Some(_)) => None,
        };
        Asked {
            spot,
            title: record.title(air),
            without,
            covered: device.map(|device| coverage::own(air, device)),
        }
    }
}

pub async fn link(app: &App, id: &str) -> AppResult<LinkDetail> {
    let state = app.state::<RadioState>();
    let hub = state.current(app).await?;
    let (record, shown) = hub.link(id)?;
    let air = &hub.air;
    let mut ends = {
        let reads = EndReads::both(air, record);
        [MASTER, SLAVE].map(|end| EndStatus {
            end: shown.link.ends[end].clone(),
            radio: reads[end].radio.cloned(),
            peer: reads[end].peer.cloned(),
            read_at: reads[end].radio_at,
            peers_read_at: reads[end].peers_at,
            read_error: None,
            not_available: Vec::new(),
            unverified: reads[end].unverified,
        })
    };
    let asked = [MASTER, SLAVE].map(|end| Asked::of(air, record, end));
    let link = shown.link.clone();
    let mut gaps = hub.gaps();
    // The rest is asked of others, who can take their time.
    drop(hub);

    let mut missed: Vec<(&str, Gap)> = Vec::new();
    for (status, asked) in ends.iter_mut().zip(&asked) {
        status.read_error = read_error(asked.covered.as_ref());
        let (Some(spot), Some(covered)) = (&asked.spot, &asked.covered) else {
            continue;
        };
        if missed.iter().any(|(_, gap)| gap.is_lasting()) {
            continue;
        }
        match calls::monitored_radio(app, &spot.device_id, &spot.interface).await {
            Ok(monitored) => {
                let of_it = monitored
                    .rows
                    .into_iter()
                    .find(|row| row.device_id == spot.device_id && row.interface == spot.interface);
                status.not_available = of_it.map(|row| row.not_available).unwrap_or_default();
                let devices = monitored.coverage.devices;
                let theirs = devices.iter().find(|it| it.device_id == spot.device_id);
                let covered = coverage::with_the_monitors(covered.clone(), theirs);
                status.read_error = read_error(Some(&covered));
            }
            Err(gap) => missed.push((&asked.title, gap)),
        }
    }
    gaps.extend(missed.iter().map(|(title, gap)| {
        let about = if gap.is_lasting() {
            "these radios"
        } else {
            title
        };
        format!(
            "what the monitor knows of {about} is missing: {}",
            gap.sentence()
        )
    }));

    let mut asking = Asking::default();
    let reach = [
        how_reached(app, &mut asking, &asked[MASTER]).await,
        how_reached(app, &mut asking, &asked[SLAVE]).await,
    ];

    let (proofs, silent) = proofs(app, &asked).await;
    if let Some(why) = &silent {
        gaps.push(format!(
            "what has been tested and moved on these radios is not known: {why}"
        ));
    }
    let [proofs_of_master, proofs_of_slave] = proofs;
    let known = Known {
        master: asked[MASTER]
            .spot
            .as_ref()
            .map(|_| asked[MASTER].title.clone()),
        master_place: asked[MASTER].title.clone(),
        read: ends.iter().any(|end| end.radio.is_some()),
        of_master: proofs_of_master,
        of_slave: proofs_of_slave,
        silent,
    };
    Ok(LinkDetail {
        link,
        ladder: ladder::rungs(&known),
        ends,
        reach,
        evaluation: None,
        proofs: [known.of_master, known.of_slave].concat(),
        gaps,
    })
}

/// Why the latest attempt to read an end brought nothing.
fn read_error(covered: Option<&DeviceCoverage>) -> Option<String> {
    let covered = covered?;
    let why = covered.error.clone();
    match covered.state {
        ReadState::Failed => {
            Some(why.unwrap_or_else(|| "it does not say what went wrong".to_string()))
        }
        ReadState::Held => {
            Some(why.unwrap_or_else(|| "a radio change is being applied".to_string()))
        }
        _ => None,
    }
}

async fn how_reached(app: &App, asking: &mut Asking, asked: &Asked) -> Reach {
    let Some(spot) = &asked.spot else {
        let why = asked.without.clone();
        return reach::unknown(why.unwrap_or_else(|| "its radio is not known".to_string()));
    };
    match asking.reach(app, spot).await {
        Ok(reach) => {
            app.state::<Reaches>().keep(spot, reach.reach).await;
            reach
        }
        Err(gap) => reach::unknown(gap.sentence()),
    }
}

/// The change engine's records about the two radios, or why there are none.
async fn proofs(app: &App, asked: &[Asked; 2]) -> ([Vec<Value>; 2], Option<String>) {
    let mut proofs = [Vec::new(), Vec::new()];
    for (end, asked) in asked.iter().enumerate() {
        let Some(spot) = &asked.spot else { continue };
        match calls::proofs(app, &spot.device_id, &spot.interface).await {
            Ok(found) => proofs[end] = found,
            Err(gap) => return ([Vec::new(), Vec::new()], Some(gap.sentence())),
        }
    }
    (proofs, None)
}
