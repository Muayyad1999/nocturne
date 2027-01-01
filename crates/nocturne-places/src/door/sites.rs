//! The Site of the inventory: filled where it is empty, and what was written
//! here follows the place. What a person typed is never touched.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nocturne_app::{App, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind, fold, same_name};
use nocturne_cabling::model::{Body, PlaceKind};
use serde_json::{Value, json};

use super::step::SiteWrite;
use super::types::SiteFill;
use crate::ops::counted;
use crate::picture::{Draft, Picture, View};

/// What a step does to the inventory.
#[derive(Clone, Debug, Default)]
pub struct Sites {
    /// What was empty, by the text that would stand in it.
    pub fills: Vec<SiteFill>,
    pub writes: Vec<SiteWrite>,
    /// In words, for *What else will notice*.
    pub touches: Vec<String>,
}

/// What stands in the Site of something at this place: the nearest place of
/// kind *site*, else the building, the mast or the outdoor place it is in.
/// Never a floor. `None` where there is none of them.
pub fn site_text(view: &View<'_>, place: &Ref) -> Option<String> {
    let mut way = vec![place.clone()];
    way.extend(view.above(place));
    let kind = |of: &Ref| view.place(of).map(|place| place.kind);
    let at = way
        .iter()
        .find(|of| kind(of) == Some(PlaceKind::Site))
        .or_else(|| {
            way.iter()
                .find(|of| kind(of).is_some_and(PlaceKind::stands_alone))
        })?;
    let name = view.name(at);
    let side = view.lab(at);
    let another = |of: &Ref| {
        view.place(of).is_some_and(|place| {
            (place.kind == PlaceKind::Site || place.kind.stands_alone())
                && place.closed.is_none()
                && same_name(&place.rec.name, &name)
        }) && view.lab(of) == side
    };
    let is_only = !fold(&name)
        .keys()
        .flat_map(|key| view.records.called(key))
        .any(|of| of != at && of.is(RefKind::Place) && another(of));
    // "Main" of every branch would be one site to whoever selects by it.
    Some(match view.inside(at) {
        Some(parent) if !is_only => format!("{} / {name}", view.name(&parent)),
        _ => name,
    })
}

/// Whether a Site that is empty gets one.
pub struct Fill<'a> {
    /// As somebody said for this list.
    pub asked: Option<bool>,
    /// As the settings have it beforehand.
    pub ticked: bool,
    /// Devices the list put somewhere. They count as moved when somebody
    /// asked, also where they stood there already.
    pub named: &'a [Ref],
    /// Devices whose Site follows their place from now on, whatever somebody
    /// typed there: the one way to write over it, and only as the answer to a
    /// finding that shows both.
    pub over: &'a [Ref],
}

/// Look at every device this list moves, or moves the place of, and write
/// into the draft what its record will remember.
pub async fn plan(
    app: &App,
    before: &Picture,
    draft: &mut Draft,
    fill: Fill<'_>,
) -> AppResult<Sites> {
    let mut sites = Sites::default();
    let mut texts: HashMap<Ref, Option<String>> = HashMap::new();
    // Devices that got another place, and those whose place was renamed or
    // moved with them in it.
    let mut moved: BTreeSet<Ref> = BTreeSet::new();
    let mut along: BTreeSet<Ref> = BTreeSet::new();
    if fill.asked == Some(true) {
        moved.extend(fill.named.iter().cloned());
    }
    moved.extend(fill.over.iter().cloned());
    for change in draft.changes() {
        match change.row().map(|row| &row.body) {
            Some(Body::Gear(_)) => {
                let place = |row: &Option<std::sync::Arc<nocturne_cabling::model::Row>>| {
                    row.as_ref()
                        .and_then(|row| row.gear().and_then(|gear| gear.place.clone()))
                };
                if place(&change.before) != place(&change.after) {
                    moved.insert(change.of.clone());
                }
            }
            Some(Body::Place(_)) if change.after.is_some() && change.before.is_some() => {
                let view = draft.view();
                let mut places = view.below(&change.of);
                places.push(change.of.clone());
                for place in &places {
                    along.extend(view.records.things(Some(place)).iter().cloned());
                }
            }
            _ => {}
        }
    }
    let mut empty: BTreeMap<String, Vec<(Ref, String)>> = BTreeMap::new();
    let mut going: BTreeMap<String, usize> = BTreeMap::new();
    let mut follow: BTreeMap<(String, String), usize> = BTreeMap::new();
    for of in moved.iter().chain(along.difference(&moved)) {
        let view = draft.view();
        let Some(device) = view.device(of).cloned() else {
            continue;
        };
        // What is in a lab or gone has no Site anybody selects by.
        if device.lab.is_some() || device.gone.is_some() {
            continue;
        }
        let mut gear = view.gear(of).cloned();
        let text = gear
            .as_ref()
            .and_then(|gear| gear.place.clone())
            .and_then(|place| {
                texts
                    .entry(place.clone())
                    .or_insert_with(|| site_text(&view, &place))
                    .clone()
            });
        let wrote = gear
            .as_ref()
            .and_then(|gear| gear.site.clone())
            .or_else(|| {
                // The record went, and with it what it remembered.
                before.view().gear(of).and_then(|gear| gear.site.clone())
            });
        let now = device.site.trim();
        let wrote = if fill.over.contains(of) && !now.is_empty() {
            Some(now.to_owned())
        } else {
            wrote
        };
        if moved.contains(of)
            && let Some(text) = &text
        {
            *going.entry(text.clone()).or_default() += 1;
        }
        let remembers = match &wrote {
            // It still reads as it was written here: it follows.
            Some(wrote) if wrote == now => {
                let text = text.clone().unwrap_or_default();
                if text != now {
                    *follow.entry((now.to_owned(), text.clone())).or_default() += 1;
                    sites.writes.push(SiteWrite {
                        device_id: device.id.clone(),
                        before: now.to_owned(),
                        after: text.clone(),
                    });
                }
                Some(text).filter(|text| !text.is_empty())
            }
            _ => {
                if now.is_empty()
                    && moved.contains(of)
                    && let Some(text) = text
                {
                    empty
                        .entry(text)
                        .or_default()
                        .push((of.clone(), device.id.clone()));
                }
                None
            }
        };
        if let Some(gear) = &mut gear
            && gear.site != remembers
        {
            gear.site = remembers;
            draft.write(of, Body::Gear(gear.clone()));
        }
    }
    let selects = who_selects(app, empty.keys().chain(follow.keys().map(|(from, _)| from))).await;
    for (text, devices) in empty {
        let others = selects.get(&text).cloned().unwrap_or_default();
        let fill = fill.asked.unwrap_or(fill.ticked && others.is_empty());
        for other in &others {
            sites.touches.push(format!("{other} by Site {text}"));
        }
        sites.fills.push(SiteFill {
            of: going.get(&text).copied().unwrap_or(devices.len()),
            devices: devices.len(),
            fill,
            text: text.clone(),
        });
        if !fill {
            continue;
        }
        for (of, device_id) in devices {
            if let Some(mut gear) = draft.view().gear(&of).cloned() {
                gear.site = Some(text.clone());
                draft.write(&of, Body::Gear(gear));
            }
            sites.writes.push(SiteWrite {
                device_id,
                before: String::new(),
                after: text.clone(),
            });
        }
    }
    for ((from, to), count) in follow {
        let to = if to.is_empty() { "nothing" } else { &to };
        sites.touches.push(format!(
            "The Site of {} goes from {from} to {to}{}",
            counted(count, "device"),
            if fill.over.is_empty() {
                ", because it was written here"
            } else {
                ""
            }
        ));
        for other in selects.get(&from).into_iter().flatten() {
            sites.touches.push(format!("{other} by Site {from}"));
        }
    }
    Ok(sites)
}

/// Whoever picks devices by the text of their Site, asked by name; a part of
/// the application that is not there selects nothing.
const WHO: &[(&str, &str)] = &[
    ("alerts.rules.list", "alert rule"),
    ("maintenance.list", "maintenance window"),
    ("logs.rules.list", "log rule"),
    ("compliance.policies.list", "compliance policy"),
    ("playbooks.list", "playbook"),
    ("schedules.list", "schedule"),
    ("triggers.list", "trigger"),
    ("topology.views", "map view"),
];

/// For each text, who selects by it: "2 alert rules select".
async fn who_selects(
    app: &App,
    texts: impl Iterator<Item = &String>,
) -> BTreeMap<String, Vec<String>> {
    let texts: BTreeSet<&String> = texts.collect();
    let mut selects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if texts.is_empty() {
        return selects;
    }
    for (method, one) in WHO {
        let list = match app.rpc(method, json!({})).await {
            Ok(list) => list,
            Err(err) if err.code == "unknown_method" => continue,
            Err(err) => {
                tracing::warn!("{method} does not say who selects by a Site: {err}");
                continue;
            }
        };
        let rows = match &list {
            Value::Array(rows) => rows.as_slice(),
            Value::Object(fields) => fields
                .values()
                .find_map(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default(),
            _ => &[],
        };
        for text in &texts {
            let count = rows.iter().filter(|row| names_site(row, text)).count();
            if count > 0 {
                selects.entry((*text).clone()).or_default().push(format!(
                    "{} {}",
                    counted(count, one),
                    if count == 1 { "selects" } else { "select" }
                ));
            }
        }
    }
    selects
}

/// Whether anywhere in it a `site` or one of its `sites` is this text. They
/// all compare without regard to case.
fn names_site(value: &Value, text: &str) -> bool {
    let is_it = |value: &Value| {
        value
            .as_str()
            .is_some_and(|site| site.trim().eq_ignore_ascii_case(text))
    };
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| match key.as_str() {
            "site" => is_it(value),
            "sites" => value
                .as_array()
                .is_some_and(|sites| sites.iter().any(is_it)),
            _ => names_site(value, text),
        }),
        Value::Array(items) => items.iter().any(|item| names_site(item, text)),
        _ => false,
    }
}

/// Write them into the inventory, all with one text in one go. The first that
/// is refused ends it.
pub async fn into_the_inventory(app: &App, writes: &[SiteWrite]) -> AppResult<()> {
    for (text, ids) in by_text(writes) {
        one_text(app, text, &ids).await?;
    }
    Ok(())
}

/// Put back what was there before, when the step fails after all. What cannot
/// be put back keeps none of the others from it.
pub async fn take_back(app: &App, writes: &[SiteWrite]) {
    for (text, ids) in by_text(&back(writes)) {
        if let Err(err) = one_text(app, text, &ids).await {
            tracing::error!("a Site that was written for a step that failed stays: {err}");
        }
    }
}

fn by_text(writes: &[SiteWrite]) -> BTreeMap<&str, Vec<&str>> {
    let mut by_text: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for write in writes {
        by_text
            .entry(&write.after)
            .or_default()
            .push(&write.device_id);
    }
    by_text
}

async fn one_text(app: &App, text: &str, ids: &[&str]) -> AppResult<()> {
    app.rpc("devices.bulk_update", json!({"ids": ids, "site": text}))
        .await?;
    Ok(())
}

/// Whether each of them still reads as it did when it was decided to write
/// it. Somebody may have typed one meanwhile, and theirs stays.
pub fn read_as_before(now: &Picture, writes: &[SiteWrite]) -> bool {
    writes.iter().all(|write| {
        now.readings
            .device(&write.device_id)
            .is_some_and(|device| device.site.trim() == write.before.trim())
    })
}

/// The same, the other way round.
fn back(writes: &[SiteWrite]) -> Vec<SiteWrite> {
    writes
        .iter()
        .map(|write| SiteWrite {
            device_id: write.device_id.clone(),
            before: write.after.clone(),
            after: write.before.clone(),
        })
        .collect()
}
