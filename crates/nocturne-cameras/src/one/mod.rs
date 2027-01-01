//! One camera: everything known about it, and from whom.

use nocturne_app::collect;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::Device;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppBuilder, profiles};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Interface, Kind as Table};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::{LastSeen, World};
use crate::list::{Row, Seen, walking};
use crate::model::{Camera, Kind};
use crate::place::{self, Place, Reading};
use crate::search;

#[derive(Debug, Deserialize)]
pub struct Params {
    pub device_id: String,
}

/// The names it goes by elsewhere, as they were seen. None of them is a place
/// or an order to rename it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Names {
    /// What it calls itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// What stands at its port on the switch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
}

/// Something that was read, from whom, and when.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Told {
    /// `answer`, `facts`, `port`.
    pub topic: &'static str,
    /// One of the nine words: `value`, `empty`, `timeout`, `not_asked` …
    pub word: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// Who said it, in words.
    pub from: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub value: Value,
    /// Why there is no value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LensRow {
    pub channel: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What is known of its streams: nothing until one was opened.
    pub streams: Vec<Value>,
    /// What this build can do with it.
    pub can: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Page {
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Neighbour {
    pub device_id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    /// No camera is named without where it hangs.
    #[serde(rename = "where")]
    pub place: String,
}

/// What the inventory keeps of it, as the form edits it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Kept {
    pub port: Option<u32>,
    pub notes: String,
    /// The building somebody wrote on the camera itself.
    pub site: String,
    pub watched: bool,
    pub credential_id: Option<String>,
    pub lab: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Serialize)]
pub struct One {
    pub camera: Camera,
    pub device: Kept,
    pub row: Row,
    /// What it is and how sure that is, where the build can tell.
    pub identity: Value,
    #[serde(rename = "where")]
    pub place: Place,
    pub reading: Reading,
    pub names: Names,
    pub readings: Vec<Told>,
    pub lenses: Vec<LensRow>,
    pub logins: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
    /// Before and after it, in the order somebody walks past them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Neighbour>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<Neighbour>,
    /// What the caller may do. Until there are people in the program: all of
    /// it.
    pub may: Vec<&'static str>,
}

const ALL_RIGHTS: [&str; 7] = [
    "see", "ask", "read", "arrange", "propose", "logins", "manage",
];

/// Ask a feature that may not be in this build.
async fn ask(app: &App, method: &str, params: Value) -> AppResult<Value> {
    match app.rpc(method, params).await {
        Err(err) if err.code == "unknown_method" => Ok(Value::Null),
        answer => answer,
    }
}

fn address_of_page(device: &Device, camera: &Camera) -> Option<Page> {
    if device.address.is_empty() {
        return None;
    }
    let host = if device.address.contains(':') {
        format!("[{}]", device.address)
    } else {
        device.address.clone()
    };
    let ports = camera.ports.clone().unwrap_or_default();
    let url = match (ports.https, ports.http) {
        (Some(port), _) => format!("https://{host}:{port}/"),
        (None, Some(port)) => format!("http://{host}:{port}/"),
        (None, None) => format!("http://{host}/"),
    };
    Some(Page { url })
}

/// What its switch says of the port it is on.
fn port_reading(
    app: &App,
    world: &World,
    on: Option<LastSeen>,
) -> AppResult<(Told, Option<String>)> {
    let missing = |word, why: &str| Told {
        topic: "port",
        word,
        at: None,
        from: "its switch".into(),
        value: Value::Null,
        why: Some(why.into()),
    };
    let Some(on) = on else {
        return Ok((
            missing("not_asked", "nobody knows on which port of a switch it is"),
            None,
        ));
    };
    let name = world
        .device(&on.switch_id)
        .map_or_else(String::new, |device| device.name.clone());
    let Some(stored) = collect::latest(app, &on.switch_id, Table::Interfaces)? else {
        return Ok((
            missing("not_asked", "the ports of its switch were never read"),
            None,
        ));
    };
    let Some(port) = stored
        .typed::<Interface>()
        .into_iter()
        .find(|interface| ifname::same(&interface.name, &on.port))
    else {
        return Ok((missing("empty", "its switch lists no such port"), None));
    };
    let description = Some(port.description.clone()).filter(|text| !text.is_empty());
    Ok((
        Told {
            topic: "port",
            word: "value",
            at: Some(stored.collected_at),
            from: place::line::on(&name, &on.port),
            value: json!({
                "link": port.oper_up,
                "switched_on": port.admin_up,
                "speed_bps": port.speed_bps,
                "duplex": port.duplex,
                "vlan": port.vlan,
                "in_errors": port.counters.in_errors,
                "out_errors": port.counters.out_errors,
            }),
            why: None,
        },
        description,
    ))
}

pub async fn get(app: &App, device_id: &str) -> AppResult<One> {
    let world = World::load(app)?;
    let known = world
        .row(device_id)
        .ok_or_else(|| AppError::not_found(format!("device `{device_id}`")))?;
    if Kind::of(&known.device).is_none() {
        return Err(
            AppError::invalid(format!("`{}` is not a camera", known.device.name))
                .with_details(json!({"device_id": device_id})),
        );
    }
    let places = place::of_all(app, &world).await?;
    let now = now_ms();
    search::opened(app, device_id);

    let mut all = Seen::all(&world, &places, now);
    all.sort_by(walking);
    let at = all
        .iter()
        .position(|seen| seen.row.device.id == device_id)
        .ok_or_else(|| AppError::not_found(format!("camera `{device_id}`")))?;
    let beside = |at: Option<usize>| {
        at.and_then(|at| all.get(at)).map(|seen| Neighbour {
            device_id: seen.row.device.id.clone(),
            name: seen.row.device.name.clone(),
            number: seen.camera.number,
            place: seen.place.shown.line.clone(),
        })
    };
    let (before, after) = (beside(at.checked_sub(1)), beside(at.checked_add(1)));
    let seen = all.swap_remove(at);
    let place = seen.place.clone();
    let device = &known.device;
    let camera = Camera {
        device_id: device.id.clone(),
        ..seen.camera.clone()
    };
    let row = seen.into_row(&world, now);

    let (answered, answer_word, why) = match (known.state.last_checked, known.state.reachable) {
        (None, _) | (_, None) => (None, "not_asked", Some(row.says.clone())),
        (at, Some(true)) => (at, "value", None),
        (at, Some(false)) => (at, "timeout", known.state.last_error.clone()),
    };
    let mut readings = vec![Told {
        topic: "answer",
        word: answer_word,
        at: answered,
        from: "this computer".into(),
        value: match answer_word {
            "value" => json!({"rtt_ms": known.state.rtt_ms}),
            _ => Value::Null,
        },
        why,
    }];
    readings.push(match (&known.state.facts, known.state.facts_at) {
        (Some(facts), at) => Told {
            topic: "facts",
            word: "value",
            at,
            from: "the camera itself".into(),
            value: serde_json::to_value(facts)?,
            why: None,
        },
        (None, _) => Told {
            topic: "facts",
            word: "not_asked",
            at: None,
            from: "the camera itself".into(),
            value: Value::Null,
            why: Some("nobody has signed in to it from here".into()),
        },
    });
    let on = place
        .shown
        .switch
        .as_ref()
        // On a box its port of the switch is the box's, and shared.
        .filter(|_| place.shown.on_box.is_none())
        .and_then(|port| {
            Some(LastSeen {
                switch_id: port.device_id.clone()?,
                port: port.port.clone()?,
                at: 0,
            })
        });
    let (port, description) = port_reading(app, &world, on)?;
    readings.push(port);

    let identity = ask(app, "identity.of", json!({"device_ids": [device_id]})).await?;
    let identity = identity.get(0).cloned().unwrap_or(Value::Null);
    let mut logins: Vec<Value> =
        match ask(app, "logins.state", json!({"device_ids": [device_id]})).await? {
            Value::Array(states) => states,
            _ => Vec::new(),
        };
    if logins.is_empty()
        && let Some(credential) = &device.credential_id
    {
        logins.push(json!({
            "device_id": device_id, "credential_id": credential, "list": "device",
            "word": "not_tried", "at": null, "tries": 0, "lock_from": "assumed",
        }));
    }

    let lenses = if camera.lenses.is_empty() {
        vec![LensRow {
            channel: 1,
            name: None,
            streams: Vec::new(),
            can: Vec::new(),
        }]
    } else {
        camera
            .lenses
            .iter()
            .map(|lens| LensRow {
                channel: lens.channel,
                name: lens.name.clone(),
                streams: Vec::new(),
                can: Vec::new(),
            })
            .collect()
    };
    let profile = [
        Some(device.profile.as_str()),
        known.state.detected_profile.as_deref(),
    ]
    .into_iter()
    .flatten()
    .find(|id| !id.is_empty())
    .and_then(|id| profiles::platform(app, id).ok())
    .map(|platform| Profile {
        id: platform.profile.id.clone(),
        name: platform.profile.name.clone(),
    });

    Ok(One {
        names: Names {
            device: known
                .state
                .facts
                .as_ref()
                .map(|facts| facts.hostname.clone())
                .filter(|name| !name.is_empty()),
            port: description,
        },
        page: address_of_page(device, &camera),
        device: Kept {
            port: device.port,
            notes: device.notes.clone(),
            site: device.site.clone(),
            watched: device.monitor.enabled,
            credential_id: device.credential_id.clone(),
            lab: device.lab.as_ref().map(|lab| lab.lab_id.clone()),
            created_at: device.created_at,
        },
        camera,
        row,
        identity,
        place,
        reading: places.reading,
        readings,
        lenses,
        logins,
        profile,
        before,
        after,
        may: ALL_RIGHTS.to_vec(),
    })
}

pub fn init(builder: &mut AppBuilder) {
    builder
        .router
        .add("cameras.get", |app: App, params: Params| async move {
            get(&app, &params.device_id).await
        });
}
