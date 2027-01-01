//! How the picture keeps up with everybody else.
//!
//! What happens to a device in the inventory (made, renamed, deleted) is taken
//! in **before the next question is answered**: whoever renamed a switch and
//! then types its new name must not be told that there is none. What devices
//! say comes in bursts, and follows half a second after the last event and
//! five after the first at the latest.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use nocturne_app::{App, AppResult, Event};
use nocturne_cabling::model::GearKind;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::time::Instant;

use super::Pictures;
use super::readings::Readings;

/// So long after the last event, …
const QUIET: Duration = Duration::from_millis(500);
/// … and so long after the first at the latest.
const LATEST: Duration = Duration::from_secs(5);
/// What the map takes a device for hardly ever changes, and asking it is work.
/// When every device has an answer it is asked no more often than this.
const KINDS_AGAIN: Duration = Duration::from_secs(60);

/// What was heard and has not been looked at.
#[derive(Default)]
pub(super) struct Heard {
    /// Devices the inventory changed: due now.
    inventory: BTreeSet<String>,
    /// Devices that said something: due in a moment.
    said: BTreeSet<String>,
    map: bool,
    /// Events were lost, so everything is read again.
    all: bool,
}

impl Heard {
    pub(super) fn hear(&mut self, event: &Event) {
        let one = || event.payload["device_id"].as_str().map(str::to_owned);
        match event.topic.as_str() {
            "devices.changed" => {
                let ids = event.payload["ids"].as_array().into_iter().flatten();
                self.inventory
                    .extend(ids.filter_map(|id| id.as_str().map(str::to_owned)));
            }
            "devices.state" | "collect.updated" => self.said.extend(one()),
            "topology.changed" => self.map = true,
            _ => {}
        }
    }

    pub(super) fn read_all_again(&mut self) {
        self.all = true;
    }

    /// Whether something waits for the quiet after a burst.
    fn waits(&self) -> bool {
        self.all || self.map || !self.said.is_empty()
    }
}

/// Everything the application has said until now, and what the inventory said
/// taken into the picture.
pub(super) fn catch_up(app: &App, pictures: &Pictures) -> AppResult<()> {
    let mut events = pictures.events.lock();
    let mut heard = pictures.heard.lock();
    if let Some(events) = events.as_mut() {
        loop {
            match events.try_recv() {
                Ok(event) => heard.hear(&event),
                Err(TryRecvError::Lagged(_)) => heard.all = true,
                Err(TryRecvError::Empty | TryRecvError::Closed) => break,
            }
        }
    }
    if heard.all {
        // Which device changed is lost, so nobody can be told apart from
        // nobody: all of them are read again before anybody is answered.
        let kinds = pictures.readings.read().kinds();
        let mut readings = Readings::all(app)?;
        readings.set_kinds(kinds);
        *pictures.readings.write() = readings.into();
        *heard = Heard {
            map: heard.map,
            ..Heard::default()
        };
    } else if !heard.inventory.is_empty() {
        // Forgotten only when it was read: a device that could not be would
        // else go by its old name until somebody touches it again.
        let mut readings = Readings::clone(&pictures.readings.read());
        readings.again(app, heard.inventory.iter().map(String::as_str))?;
        *pictures.readings.write() = readings.into();
        heard.inventory.clear();
    }
    Ok(())
}

/// Take in what the devices said.
fn take_in(app: &App, pictures: &Pictures) -> AppResult<()> {
    catch_up(app, pictures)?;
    // Under this lock from the copy to its return: a device renamed in between
    // would otherwise be put back as it was.
    let _events = pictures.events.lock();
    let said = std::mem::take(&mut pictures.heard.lock().said);
    if said.is_empty() {
        return Ok(());
    }
    let mut readings = Readings::clone(&pictures.readings.read());
    if let Err(err) = readings.again(app, said.iter().map(String::as_str)) {
        // It changed and nobody can say to what, so the next question reads it
        // or is refused, and is not answered with what was so before.
        pictures.heard.lock().inventory.extend(said);
        return Err(err);
    }
    *pictures.readings.write() = readings.into();
    Ok(())
}

/// What the map takes the devices for. Absent where there is no map.
async fn ask_the_map(app: &App) -> Option<HashMap<String, GearKind>> {
    #[derive(Deserialize)]
    struct Graph {
        nodes: Vec<Node>,
    }
    #[derive(Deserialize)]
    struct Node {
        device_id: Option<String>,
        #[serde(default)]
        kind: String,
    }
    let graph = match app
        .rpc("topology.get", json!({"include_endpoints": false}))
        .await
    {
        Ok(graph) => graph,
        Err(err) if err.code == "unknown_method" => return None,
        Err(err) => {
            tracing::warn!("what the map takes the devices for is not known: {err}");
            return None;
        }
    };
    let graph: Graph = match serde_json::from_value(graph) {
        Ok(graph) => graph,
        Err(err) => {
            tracing::warn!("the map answered in a form nobody here knows: {err}");
            return None;
        }
    };
    Some(
        graph
            .nodes
            .into_iter()
            .filter_map(|node| {
                let kind = match node.kind.as_str() {
                    "router" => GearKind::Router,
                    "switch" | "l3_switch" => GearKind::Switch,
                    "firewall" => GearKind::Firewall,
                    "access_point" => GearKind::AccessPoint,
                    "server" => GearKind::Server,
                    // A host may be anything, and "unknown" is no answer.
                    _ => GearKind::Unknown,
                };
                Some((node.device_id?, kind))
            })
            .collect(),
    )
}

/// Until the application ends.
pub(super) async fn follow(app: App) {
    let pictures = app.state::<Pictures>();
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    let mut asked: Option<Instant> = None;
    // When the map is asked again, because it changed too soon after the last
    // time.
    let mut again: Option<Instant> = None;
    pictures.heard.lock().map = true;
    loop {
        // Wait for something to happen, …
        if !pictures.heard.lock().waits() {
            let due = again.unwrap_or_else(|| Instant::now() + KINDS_AGAIN);
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep_until(due), if again.is_some() => {
                    pictures.heard.lock().map = true;
                    again = None;
                }
                event = events.recv() => match event {
                    Ok(event) if !matters(&event) => continue,
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                },
            }
        }
        // … and then for it to be over.
        let latest = Instant::now() + LATEST;
        let mut quiet = Instant::now() + QUIET;
        while Instant::now() < quiet.min(latest) {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep_until(quiet.min(latest)) => break,
                event = events.recv() => match event {
                    Ok(event) if !matters(&event) => {}
                    Ok(_) | Err(RecvError::Lagged(_)) => quiet = Instant::now() + QUIET,
                    Err(RecvError::Closed) => return,
                },
            }
        }
        if let Err(err) = take_in(&app, &pictures) {
            tracing::warn!("what devices said could not be taken in: {err}");
        }
        if !std::mem::take(&mut pictures.heard.lock().map) {
            continue;
        }
        let soonest = asked.map(|at| at + KINDS_AGAIN);
        if soonest.is_some_and(|at| at > Instant::now()) && !pictures.readings.read().lacks_kinds()
        {
            again = soonest;
            continue;
        }
        (asked, again) = (Some(Instant::now()), None);
        if let Some(kinds) = ask_the_map(&app).await {
            let _events = pictures.events.lock();
            let mut readings = Readings::clone(&pictures.readings.read());
            readings.set_kinds(kinds);
            *pictures.readings.write() = readings.into();
        }
    }
}

fn matters(event: &Event) -> bool {
    matches!(
        event.topic.as_str(),
        "devices.changed" | "devices.state" | "collect.updated" | "topology.changed"
    )
}
