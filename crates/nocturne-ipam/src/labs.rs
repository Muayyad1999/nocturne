//! Labs come and go, and what was only ever seen in one goes with it.
//!
//! A lab's addresses live in a namespace of their own, named after the lab's
//! id. That id is not a name: a heading that says `x3yf9qk2` tells nobody
//! whose blocks these are. What a lab is called is noted here while the lab is
//! there to ask, because afterwards nobody knows.
//!
//! When a lab is deleted, its discovered blocks and VLANs, the sightings and
//! the history go too: they were readings of machines that never existed
//! outside it. What a person documented for it stays, and says whose it was.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::inventory::{self, DeviceFilter};
use nocturne_app::{App, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::model::{LabName, Prefix, Source, VlanRecord};
use crate::{collected, conflicts, db, holders, prefixes, sync, taken};

/// What each lab is called, as a document an id.
const LABS: &str = "ipam.labs";

const PREFIX: &str = "lab:";

/// The namespace of a lab.
pub fn scope_of(lab_id: &str) -> String {
    format!("{PREFIX}{lab_id}")
}

/// The names of the labs, for the rows of a screen.
#[derive(Clone, Debug, Default)]
pub struct Labs(BTreeMap<String, LabName>);

impl Labs {
    pub fn load(app: &App) -> AppResult<Labs> {
        Ok(Labs(
            app.store()
                .list::<LabName>(LABS)?
                .into_iter()
                .map(|lab| (lab.id.clone(), lab))
                .collect(),
        ))
    }

    /// The lab of a namespace, or of a site that is one; `None` for the real
    /// network.
    pub fn of(&self, scope: &str) -> Option<LabName> {
        let id = scope.strip_prefix(PREFIX)?;
        Some(self.0.get(id).cloned().unwrap_or_else(|| LabName {
            id: id.to_string(),
            name: None,
            gone: false,
        }))
    }

    /// How a sentence calls it: "the lab Branch test". Never by its id.
    pub fn called(&self, scope: &str) -> Option<String> {
        let lab = self.of(scope)?;
        Some(match lab.name {
            Some(name) => format!("the lab {name}"),
            None if lab.gone => "a lab that was deleted".to_string(),
            None => "a lab".to_string(),
        })
    }
}

/// How a sentence calls the site of a block or VLAN: its name, or its lab's.
pub fn site_called(app: &App, site: &str) -> AppResult<String> {
    Ok(Labs::load(app)?
        .called(site)
        .unwrap_or_else(|| site.to_string()))
}

#[derive(Debug, Deserialize)]
struct Listed {
    id: String,
    #[serde(default)]
    name: String,
}

/// The labs there are.
#[derive(Debug, Default)]
pub struct There {
    pub ids: BTreeSet<String>,
    /// One is new, or is called something else than the last time.
    pub renamed: bool,
}

/// Ask what labs there are, and note what they are called.
///
/// `None` when nobody can say: without the feature that keeps the labs, a lab
/// that cannot be found is not a lab that is gone.
pub async fn look(app: &App) -> Option<There> {
    let answer = app.rpc("labs.list", json!({})).await.ok()?;
    let labs: Vec<Listed> = serde_json::from_value(answer).ok()?;
    let mut there = There::default();
    let known = Labs::load(app).unwrap_or_default();
    for lab in labs {
        let name = LabName {
            id: lab.id.clone(),
            name: (!lab.name.trim().is_empty()).then(|| lab.name.trim().to_string()),
            gone: false,
        };
        if known.0.get(&lab.id) != Some(&name) {
            there.renamed = true;
            if let Err(err) = app.store().put(LABS, &lab.id, &name) {
                tracing::debug!(%err, "ipam: a lab's name was not noted");
            }
        }
        there.ids.insert(lab.id);
    }
    Some(there)
}

/// What went with a lab.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cleared {
    pub prefixes: u32,
    pub vlans: u32,
    pub sightings: u32,
    /// Documented blocks, addresses and VLANs that stay.
    pub kept: u32,
}

impl Cleared {
    pub fn is_nothing(&self) -> bool {
        self.prefixes == 0 && self.vlans == 0 && self.sightings == 0
    }
}

/// The name a lab's devices carried: they are called `<lab>/<node>`.
fn name_from_devices(blocks: &[Prefix]) -> Option<String> {
    blocks
        .iter()
        .flat_map(|block| &block.discovered_from)
        .find_map(|sighting| sighting.device.rsplit_once('/'))
        .map(|(lab, _)| lab.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// Take away what was only ever seen in a lab that is gone. Answers with what
/// it was called and what went with it.
pub fn forget(app: &App, lab_id: &str) -> AppResult<(LabName, Cleared)> {
    // A sync that is still working through the lab's tables would write the
    // blocks again behind this.
    sync::alone(app, || forget_alone(app, lab_id))
}

fn forget_alone(app: &App, lab_id: &str) -> AppResult<(LabName, Cleared)> {
    let store = app.store();
    let scope = scope_of(lab_id);
    let mut cleared = Cleared::default();
    let blocks: Vec<Prefix> = store
        .list::<Prefix>(db::PREFIXES)?
        .into_iter()
        .filter(|block| block.site.as_deref() == Some(scope.as_str()))
        .collect();
    let known: Option<LabName> = store.get(LABS, lab_id)?;
    let name = known
        .and_then(|lab| lab.name)
        .or_else(|| name_from_devices(&blocks));
    for block in &blocks {
        if block.source == Source::Discovered {
            // Through the same door as a person's delete, so that a record
            // filed in the block is filed in the one around it, or in none.
            prefixes::delete(app, &block.id)?;
            cleared.prefixes += 1;
        } else {
            cleared.kept += 1;
        }
    }
    for vlan in store.list::<VlanRecord>(db::VLANS)? {
        if vlan.site.as_deref() != Some(scope.as_str()) {
            continue;
        }
        if vlan.source == Source::Discovered {
            store.delete(db::VLANS, &vlan.id)?;
            cleared.vlans += 1;
        } else {
            cleared.kept += 1;
        }
    }
    let sightings = db::forget_scope(store, &scope)?;
    let stays = holders::forget_scope(store, &scope)?;
    cleared.sightings = u32::try_from(sightings.max(stays)).unwrap_or(u32::MAX);
    taken::forget_scope(store, &scope)?;
    conflicts::forget_scope(store, &scope)?;
    cleared.kept += u32::try_from(db::count_records_of(store, &scope)?).unwrap_or(u32::MAX);
    let lab = LabName {
        id: lab_id.to_string(),
        name,
        gone: true,
    };
    if cleared.kept > 0 {
        // Somebody will read what stays and ask whose it was.
        store.put(LABS, lab_id, &lab)?;
    } else {
        store.delete(LABS, lab_id)?;
    }
    Ok((lab, cleared))
}

/// The labs something is kept for: blocks, VLANs, records or sightings.
fn kept_for(app: &App) -> AppResult<BTreeSet<String>> {
    let store = app.store();
    let mut scopes: BTreeSet<String> = db::scopes(store)?.into_iter().collect();
    scopes.extend(holders::scopes(store)?);
    scopes.extend(
        store
            .list::<Prefix>(db::PREFIXES)?
            .into_iter()
            .filter_map(|block| block.site),
    );
    scopes.extend(
        store
            .list::<VlanRecord>(db::VLANS)?
            .into_iter()
            .filter_map(|vlan| vlan.site),
    );
    Ok(scopes
        .iter()
        .filter_map(|scope| scope.strip_prefix(PREFIX))
        .map(str::to_string)
        .collect())
}

/// Take away what labs left behind that went while nobody was listening: an
/// older version never did, and an application that is closed does not hear.
///
/// Only a lab that the list of labs does not have **and** that no device of
/// the inventory belongs to is gone.
pub async fn sweep(app: &App) -> AppResult<Vec<(LabName, Cleared)>> {
    let Some(there) = look(app).await else {
        return Ok(Vec::new());
    };
    let with_devices: BTreeSet<String> = inventory::list(app, &DeviceFilter::default())?
        .into_iter()
        .filter_map(|row| collected::network_of(&row.device))
        .collect();
    let labs = Labs::load(app)?;
    let mut gone = Vec::new();
    for lab_id in kept_for(app)? {
        if there.ids.contains(&lab_id) || with_devices.contains(&lab_id) {
            continue;
        }
        let before = labs.0.get(&lab_id).is_some_and(|lab| lab.gone);
        let (lab, cleared) = forget(app, &lab_id)?;
        if cleared.is_nothing() && before {
            // Only what a person documented is left, and that was settled at
            // an earlier start.
            continue;
        }
        gone.push((lab, cleared));
    }
    Ok(gone)
}

/// One line for the audit trail.
pub fn told(lab: &LabName, cleared: &Cleared) -> String {
    let mut parts = Vec::new();
    let mut part = |count: u32, one: &str, many: &str| {
        if count > 0 {
            parts.push(format!("{count} {}", if count == 1 { one } else { many }));
        }
    };
    part(cleared.prefixes, "discovered block", "discovered blocks");
    part(cleared.vlans, "discovered VLAN", "discovered VLANs");
    part(cleared.sightings, "sighting", "sightings");
    let what = if parts.is_empty() {
        "Nothing was only seen in it".to_string()
    } else {
        format!("Removed {}", parts.join(", "))
    };
    let whose = match &lab.name {
        Some(name) => format!("the lab {name}, which was deleted"),
        None => "a lab that was deleted".to_string(),
    };
    let kept = match cleared.kept {
        0 => String::new(),
        1 => "; one documented entry stays".to_string(),
        count => format!("; {count} documented entries stay"),
    };
    format!("{what} of {whose}{kept}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Sighting;

    #[test]
    fn a_lab_is_called_by_its_name_and_never_by_its_id() {
        let mut labs = Labs::default();
        assert_eq!(labs.of(""), None, "the real network is no lab");
        assert_eq!(labs.of("Building A"), None);
        labs.0.insert(
            "x3yf9q".into(),
            LabName {
                id: "x3yf9q".into(),
                name: Some("Branch test".into()),
                gone: true,
            },
        );
        assert_eq!(
            labs.called("lab:x3yf9q").as_deref(),
            Some("the lab Branch test")
        );
        // One that nobody could name is not called by its id either.
        let unknown = labs.called("lab:zzz").unwrap();
        assert!(!unknown.contains("zzz"), "{unknown}");
    }

    #[test]
    fn a_lab_that_left_only_its_blocks_is_named_after_its_devices() {
        let block = |device: &str| Prefix {
            discovered_from: vec![Sighting {
                device: device.into(),
                ..Sighting::default()
            }],
            ..Prefix::default()
        };
        assert_eq!(
            name_from_devices(&[block("Branch / HQ/DS1")]).as_deref(),
            Some("Branch / HQ"),
            "a slash in the lab's own name is part of it"
        );
        assert_eq!(name_from_devices(&[block("DS1")]), None, "no lab in it");
        assert_eq!(name_from_devices(&[]), None);
    }

    #[test]
    fn what_went_with_a_lab_is_told_in_words() {
        let lab = LabName {
            id: "x3yf9q".into(),
            name: Some("Branch test".into()),
            gone: true,
        };
        let told = told(
            &lab,
            &Cleared {
                prefixes: 10,
                vlans: 1,
                sightings: 42,
                kept: 1,
            },
        );
        assert_eq!(
            told,
            "Removed 10 discovered blocks, 1 discovered VLAN, 42 sightings of the lab Branch test, \
             which was deleted; one documented entry stays"
        );
    }
}
