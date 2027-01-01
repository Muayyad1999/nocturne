//! `cameras.changed`: one event for everything that makes a list of cameras
//! wrong, gathered for half a second.
//!
//! A building corrected on one switch concerns every camera behind it, and a
//! list pasted in makes forty devices one after the other. A page that read
//! itself again for each of them would do nothing else.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use nocturne_app::error::AppResult;
use nocturne_app::{App, AppBuilder, Event};
use parking_lot::Mutex;
use serde_json::json;
use tokio::sync::Notify;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::time::Instant;

use crate::model::Kind;
use crate::{db, place};

/// How long changes are gathered before they are told.
pub const GATHER: Duration = Duration::from_millis(500);
/// Monitoring reads the ports of every switch again all day. Two hundred
/// switches are one reading every second and a half, each of them may concern
/// any camera, and a page that asked for the whole list each time would do
/// nothing else. Such a reading seldom moves a camera, so it may wait this
/// long; a table of addresses, which a person asks for, does not.
pub const PORTS_WAIT: Duration = Duration::from_secs(15);
/// More than these in one event, and it says `more` instead of who.
pub const MOST_IDS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Record,
    State,
    Where,
}

impl What {
    fn as_str(self) -> &'static str {
        match self {
            What::Record => "record",
            What::State => "state",
            What::Where => "where",
        }
    }
}

#[derive(Default)]
struct Gathered {
    ids: BTreeSet<String>,
    what: BTreeSet<What>,
    /// Cameras are concerned that are not named here.
    more: bool,
}

#[derive(Default)]
pub struct Gather {
    gathered: Mutex<Gathered>,
    wake: Notify,
    ports: Mutex<Ports>,
}

/// What became of the last ports that were read.
#[derive(Default)]
struct Ports {
    told: Option<Instant>,
    /// Somebody waits already, and tells for all that come meanwhile.
    waiting: bool,
}

/// Ports were read again: told at once after a quiet time, else with all that
/// come until the wait is over.
fn ports_were_read(app: &App) {
    let wait = {
        let gather = app.state::<Gather>();
        let mut ports = gather.ports.lock();
        if ports.waiting {
            return;
        }
        let wait = ports
            .told
            .and_then(|told| PORTS_WAIT.checked_sub(told.elapsed()))
            .filter(|wait| !wait.is_zero());
        match wait {
            None => ports.told = Some(Instant::now()),
            Some(_) => ports.waiting = true,
        }
        wait
    };
    let Some(wait) = wait else {
        tell(app, &[], What::Where);
        return;
    };
    app.spawn("cameras.ports", {
        let app = app.clone();
        async move {
            tokio::time::sleep(wait).await;
            {
                let gather = app.state::<Gather>();
                let mut ports = gather.ports.lock();
                ports.told = Some(Instant::now());
                ports.waiting = false;
            }
            tell(&app, &[], What::Where);
        }
    });
}

/// Say that something about these cameras is not as it was. No ids: some of
/// them, and nobody knows which without asking.
pub fn tell(app: &App, ids: &[String], what: What) {
    let gather = app.state::<Gather>();
    {
        let mut gathered = gather.gathered.lock();
        gathered.what.insert(what);
        gathered.more |= ids.is_empty();
        for id in ids {
            if gathered.ids.len() >= MOST_IDS {
                gathered.more = true;
                break;
            }
            gathered.ids.insert(id.clone());
        }
    }
    gather.wake.notify_one();
}

async fn teller(app: App) {
    let gather = app.state::<Gather>();
    loop {
        gather.wake.notified().await;
        tokio::time::sleep(GATHER).await;
        let gathered = std::mem::take(&mut *gather.gathered.lock());
        if gathered.what.is_empty() {
            continue;
        }
        let what: Vec<&str> = gathered.what.iter().map(|what| what.as_str()).collect();
        app.publish(
            "cameras.changed",
            &json!({"device_ids": gathered.ids, "what": what, "more": gathered.more}),
        );
    }
}

fn ids_of(event: &Event) -> Vec<String> {
    event.payload["ids"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// What an event of somebody else means for the cameras.
fn heard(app: &App, event: &Event, answering: &mut HashMap<String, Option<bool>>) -> AppResult<()> {
    match event.topic.as_str() {
        "devices.changed" => {
            let ids = ids_of(event);
            let change = event.payload["change"].as_str().unwrap_or_default();
            if change == "deleted" {
                db::forget(app, &ids)?;
                for id in &ids {
                    answering.remove(id);
                }
                place::throw_away(app);
                tell(app, &ids, What::Record);
                // What hung on a box that is gone hangs nowhere now.
                tell(app, &[], What::Where);
                return Ok(());
            }
            if change == "created" {
                place::throw_away(app);
            }
            let (mut cameras, mut others) = (Vec::new(), false);
            for id in ids {
                match nocturne_app::inventory::get(app, &id) {
                    Ok(device) if Kind::of(&device).is_some() => cameras.push(id),
                    Ok(_) => others = true,
                    // Gone again before this was read.
                    Err(_) => {}
                }
            }
            if !cameras.is_empty() {
                tell(app, &cameras, What::Record);
            }
            // A switch has another name or another building: every camera
            // behind it is concerned, and who that is, is the question.
            if others {
                tell(app, &[], What::Where);
            }
        }
        "devices.state" => {
            let Some(id) = event.payload["device_id"].as_str() else {
                return Ok(());
            };
            let now = event.payload["reachable"].as_bool();
            // One a poll and device; only a change of the answer is news.
            if answering.insert(id.to_string(), now) != Some(now)
                && nocturne_app::inventory::get(app, id)
                    .is_ok_and(|device| Kind::of(&device).is_some())
            {
                tell(app, &[id.to_string()], What::State);
            }
        }
        "collect.updated" => {
            let has = |wanted: &[&str]| {
                event.payload["kinds"]
                    .as_array()
                    .is_some_and(|kinds| wanted.iter().any(|one| kinds.iter().any(|k| k == one)))
            };
            if has(&["mac_table", "arp", "neighbors"]) {
                place::throw_away(app);
                tell(app, &[], What::Where);
            } else if has(&["interfaces"]) {
                place::throw_away(app);
                ports_were_read(app);
            }
        }
        // Somebody moved a box on a drawing; nothing hangs elsewhere for it.
        "topology.changed" if event.payload["reason"] == "view" => {}
        "topology.changed" | "places.changed" | "places.where_changed" => {
            place::throw_away(app);
            tell(app, &[], What::Where);
        }
        "settings.changed" if event.payload["section"] == "topology" => {
            place::throw_away(app);
            tell(app, &[], What::Where);
        }
        _ => {}
    }
    Ok(())
}

async fn listener(app: App, mut events: Receiver<Event>) {
    let mut answering = HashMap::new();
    loop {
        match events.recv().await {
            Ok(event) => {
                if let Err(err) = heard(&app, &event, &mut answering) {
                    tracing::warn!(%err, topic = %event.topic, "the cameras could not follow a change");
                }
            }
            Err(RecvError::Lagged(_)) => {
                place::throw_away(&app);
                tell(&app, &[], What::Record);
                tell(&app, &[], What::Where);
                tell(&app, &[], What::State);
            }
            Err(RecvError::Closed) => return,
        }
    }
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Gather::default());
    builder.on_start(|app| {
        let events = app.subscribe();
        app.spawn("cameras.listener", listener(app.clone(), events));
        app.spawn("cameras.teller", teller(app.clone()));
    });
}
