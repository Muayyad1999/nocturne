//! Ask the map which ports hold an address: `locate.host`, one at a time.

use std::sync::Arc;

use nocturne_app::App;
use serde::Deserialize;
use serde_json::json;

use super::tables;

/// One port that has it, as the map found it.
#[derive(Clone, Debug, Deserialize)]
pub struct Sighting {
    pub device_id: String,
    pub interface: String,
    pub vlan: Option<u64>,
    pub seen_at: i64,
}

/// The lab an answer is about.
#[derive(Clone, Debug, Deserialize)]
pub struct InLab {
    pub lab_id: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Located {
    /// Nothing for the real network.
    #[serde(default)]
    pub network: Option<InLab>,
    pub mac: Option<String>,
    pub ip: Option<String>,
    pub vendor: Option<String>,
    pub locations: Vec<Sighting>,
}

/// What became of the question.
#[derive(Clone, Debug)]
pub enum Look {
    /// It has an address that can be looked for; the ports may be none.
    Found(Arc<Located>),
    /// No router knows which network card has the IP address.
    NoMac,
    /// The device says no address of its own to look for.
    NoAddress,
    /// This build has no map.
    NoMap,
    /// The map could not say, and why.
    Failed(String),
}

impl Look {
    fn of(answer: nocturne_app::AppResult<serde_json::Value>) -> Look {
        match answer {
            Ok(answer) => match serde_json::from_value(answer) {
                Ok(located) => Look::Found(Arc::new(located)),
                Err(err) => Look::Failed(format!("the map answered in an unknown form: {err}")),
            },
            Err(err) if err.code == "unknown_method" => Look::NoMap,
            Err(err) if err.code == "not_found" => {
                let step = err
                    .details
                    .as_ref()
                    .and_then(|details| details["step"].as_str());
                match step {
                    Some("arp") => Look::NoMac,
                    Some(_) => Look::NoAddress,
                    // It looked nowhere: there is no such lab.
                    None => Look::Failed(err.message),
                }
            }
            Err(err) => Look::Failed(err.message),
        }
    }
}

/// Which ports hold it. `what` is a MAC address, an IP address, or the name a
/// device has in the inventory.
pub async fn look(app: &App, what: &str, lab: Option<&str>) -> Look {
    let key = (what.to_owned(), lab.map(str::to_owned));
    let (turn, known) = tables::looked(app, &key);
    if let Some(known) = known {
        return known;
    }
    let mut params = json!({ "query": what });
    if let Some(lab) = lab {
        params["lab_id"] = json!(lab);
    }
    let look = Look::of(app.rpc("locate.host", params).await);
    if matches!(look, Look::Found(_) | Look::NoMac | Look::NoAddress) {
        tables::keep(app, turn, key, &look);
    }
    look
}
