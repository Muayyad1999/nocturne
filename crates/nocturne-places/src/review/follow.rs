//! Tells everybody when there is more or less to look at.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use nocturne_app::{App, AppBuilder, AppResult, util};
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, sleep, sleep_until};

use super::{find, resting};
use crate::picture;

/// So long after the last event of a burst, …
const QUIET: Duration = Duration::from_millis(500);
/// … and so long after the first at the latest.
const LATEST: Duration = Duration::from_secs(5);
/// What was put off comes back by itself.
const LOOK_AGAIN: Duration = Duration::from_secs(600);

const NOT_KNOWN: &str = "what there is to review could not be worked out";

/// What is open, with the places it is about.
type Open = BTreeMap<String, Vec<String>>;

pub(super) fn init(builder: &mut AppBuilder) {
    builder.on_start(|app| {
        // Subscribed here and not in the task: what happens until it first
        // runs is waited for, not missed.
        let events = app.subscribe();
        // And from what was so then: a difference that comes before the first
        // look would else be taken for one that had always been there.
        let before = open(app)
            .inspect_err(|err| tracing::warn!("{NOT_KNOWN}: {err}"))
            .ok();
        app.spawn("places.review", follow(app.clone(), events, before));
    });
}

fn open(app: &App) -> AppResult<Open> {
    let picture = picture::now(app)?;
    let view = picture.view();
    let now = util::now_ms();
    Ok(find::all(&view)
        .into_iter()
        .filter(|found| resting(&view, &found.key, now).is_none())
        .map(|found| {
            let places = found.places(&view);
            let ids = places.iter().map(|of| of.id().to_owned()).collect();
            (found.key, ids)
        })
        .collect())
}

async fn follow(
    app: App,
    mut events: tokio::sync::broadcast::Receiver<nocturne_app::Event>,
    mut before: Option<Open>,
) {
    let shutdown = app.shutdown_token();
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = sleep(LOOK_AGAIN) => {}
            event = events.recv() => match event {
                Ok(event) if !matters(&event.topic) => continue,
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
        }
        let latest = Instant::now() + LATEST;
        let mut quiet = Instant::now() + QUIET;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = sleep_until(quiet.min(latest)) => break,
                event = events.recv() => match event {
                    Ok(event) if !matters(&event.topic) => {}
                    Ok(_) | Err(RecvError::Lagged(_)) => quiet = Instant::now() + QUIET,
                    Err(RecvError::Closed) => return,
                },
            }
        }
        let now = match open(&app) {
            Ok(open) => open,
            Err(err) => {
                tracing::warn!("{NOT_KNOWN}: {err}");
                continue;
            }
        };
        // Not known before is not the same as nothing before.
        if before.as_ref() != Some(&now) {
            app.publish(
                "review.changed",
                &json!({ "place_ids": touched(before.as_ref(), &now) }),
            );
        }
        before = Some(now);
    }
}

fn touched(before: Option<&Open>, now: &Open) -> BTreeSet<String> {
    let empty = Open::new();
    let before = before.unwrap_or(&empty);
    let differs = |one: &Open, other: &Open| -> Vec<String> {
        one.iter()
            .filter(|(key, places)| other.get(*key) != Some(*places))
            .flat_map(|(_, places)| places.clone())
            .collect()
    };
    let mut touched: BTreeSet<String> = differs(before, now).into_iter().collect();
    touched.extend(differs(now, before));
    touched
}

fn matters(topic: &str) -> bool {
    matches!(topic, "places.changed" | "devices.changed")
}
