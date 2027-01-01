//! The switches and boxes everything else follows from: which of them can be
//! read, and in which building each of them is.
//!
//! "Your switches" on the first page. Somebody who fills in this one column
//! has placed every camera there is, and no camera had to be asked.

use std::collections::HashMap;

use nocturne_app::error::AppResult;
use nocturne_app::model::Transport;
use nocturne_app::{App, AppBuilder};
use serde::{Deserialize, Serialize};

use super::{ask, of_all};
use crate::db::World;
use crate::model::Kind;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub device_id: String,
    pub name: String,
    /// `switch` where it can be asked, `box` where it cannot.
    pub what: &'static str,
    /// Empty where nobody has written it.
    pub building: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// How many cameras hang on it, as far as is known.
    pub cameras: usize,
    /// When its table of addresses was read last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_at: Option<i64>,
    /// What it said when it refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Whether an entry of the vault is set for it.
    pub login: bool,
    pub lab: bool,
}

pub async fn switches(app: &App) -> AppResult<Vec<Row>> {
    let world = World::load(app)?;
    let places = of_all(app, &world).await?;
    let mut cameras: HashMap<&str, usize> = HashMap::new();
    for row in world.cameras() {
        let Some(place) = places.of.get(&row.device.id) else {
            continue;
        };
        // On its box where there is one, as in the tree beside the list.
        if let Some(id) = [&place.shown.on_box, &place.shown.switch]
            .into_iter()
            .flatten()
            .find_map(|port| port.device_id.as_deref())
        {
            *cameras.entry(id).or_default() += 1;
        }
    }
    let read: HashMap<String, Option<i64>> = ask::switches(app, &world)?
        .into_iter()
        .map(|switch| (switch.device_id, switch.read_at))
        .collect();
    let mut rows: Vec<Row> = world
        .rows
        .iter()
        .filter(|row| Kind::of(&row.device).is_none())
        .filter_map(|row| {
            let device = &row.device;
            let read_at = read.get(&device.id);
            let what = match read_at {
                Some(_) => "switch",
                None if device.transport == Transport::None
                    && (device.role == "switch" || cameras.contains_key(device.id.as_str())) =>
                {
                    "box"
                }
                // Somebody wrote down that it is one. Its type is found out
                // when it is first read, and its building is asked for today.
                None if device.role == "switch" => "switch",
                None => return None,
            };
            let read_at = read_at.copied().flatten();
            Some(Row {
                device_id: device.id.clone(),
                name: device.name.clone(),
                what,
                building: device.site.clone(),
                address: Some(device.address.clone()).filter(|address| !address.is_empty()),
                cameras: cameras.get(device.id.as_str()).copied().unwrap_or_default(),
                read_at,
                // An old refusal beside a table that was read is no news.
                why: row.state.last_error.clone().filter(|_| read_at.is_none()),
                login: device.credential_id.is_some(),
                lab: device.lab.is_some(),
            })
        })
        .collect();
    rows.sort_by_key(|row| (row.what == "box", row.name.to_lowercase()));
    Ok(rows)
}

pub fn init(builder: &mut AppBuilder) {
    builder
        .router
        .add("cameras.switches", |app: App, _: Params| async move {
            switches(&app).await
        });
}
