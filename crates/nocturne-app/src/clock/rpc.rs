//! `clock.status`, `clock.confirm`, and the task that says so when the
//! computer's clock stops or starts being believed.

use std::time::Duration;

use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;

use super::{Doubt, Ended, KEY, Saved, Status, day_text, save, status, with_count};
use crate::app::{App, AppBuilder, NoParams, WeakApp};
use crate::error::AppResult;

/// How often the doubt is compared with the one that was announced.
const LOOK: Duration = Duration::from_secs(5);
/// Every how many looks the count is written down: once a minute. What a
/// crash costs is that minute, and the pause covers it.
const LOOKS_PER_SAVE: u32 = 12;

/// The doubt that was last announced, so that each is said once and not again
/// at every start.
struct Said(Mutex<Option<Doubt>>);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmParams {
    /// What `clock.status` said the computer's clock says, when the person
    /// was asked about it.
    computer: i64,
}

pub(crate) fn init(builder: &mut AppBuilder) {
    let said = builder
        .store()
        .kv_get::<Saved>(KEY)
        .ok()
        .flatten()
        .and_then(|saved| saved.doubt);
    builder.state(Said(Mutex::new(said)));

    builder
        .router
        .add("clock.status", |_app: App, _: NoParams| async move {
            Ok(status())
        });
    builder.router.add(
        "clock.confirm",
        |app: App, params: ConfirmParams| async move { confirm(&app, params.computer) },
    );

    builder.on_start(|app| {
        // An application is also put together outside a runtime, by tests
        // that only call into it. Nobody is there then to be told anything.
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        // Not the application itself: one that is dropped without being shut
        // down has to let go of its data directory.
        app.spawn("clock", watch(app.downgrade()));
    });
}

fn confirm(app: &App, computer: i64) -> AppResult<Status> {
    let said = app.state::<Said>();
    // Held throughout, so that the task does not announce as the computer's
    // doing what a person has just done.
    let mut said = said.0.lock();
    let before = status();
    let now = with_count(|count, wall, mono| count.confirm(computer, wall, mono))?;
    *said = None;
    let gone_by = match before.counted {
        Some(counted) => format!(
            "Nocturne goes by the computer's clock, {}; by the time it had counted itself it was {}",
            day_text(now.computer),
            day_text(counted)
        ),
        None => format!(
            "Nocturne goes by the computer's clock, {}",
            day_text(now.computer)
        ),
    };
    app.audit(
        "clock.confirm",
        None,
        gone_by,
        json!({"before": before, "after": now}),
    );
    keep(app);
    app.publish("clock.changed", &now);
    Ok(now)
}

async fn watch(app: WeakApp) {
    let mut looks = 0;
    loop {
        match app.upgrade() {
            Some(app) => look(&app, looks % LOOKS_PER_SAVE == 0),
            None => return,
        }
        looks = looks.wrapping_add(1);
        tokio::time::sleep(LOOK).await;
    }
}

/// Say what has changed since the last look, and write the count down when
/// something has or it is time to.
fn look(app: &App, save_now: bool) {
    let said = app.state::<Said>();
    let mut said = said.0.lock();
    let now = status();
    let changed = *said != now.doubt;
    if changed {
        *said = now.doubt;
        app.audit("clock.changed", None, in_words(&now), json!({"clock": now}));
        app.publish("clock.changed", &now);
    }
    if changed || save_now {
        keep(app);
    }
}

fn in_words(now: &Status) -> String {
    let computer = day_text(now.computer);
    match (now.doubt, now.counted) {
        (Some(_), Some(counted)) => format!(
            "The computer's clock says {computer}, and by the time Nocturne has counted itself it \
             is {}. Nocturne goes by its own count until the clock is put right or somebody \
             confirms it",
            day_text(counted)
        ),
        (Some(_), None) => format!(
            "The computer's clock says {computer}, which cannot be right. Nocturne has no other \
             time to go by yet"
        ),
        (None, _) if with_count(|count, _, _| count.ended) == Some(Ended::Settled) => format!(
            "The computer's clock has run evenly for three days: Nocturne goes by it again, and \
             it is {computer}"
        ),
        (None, _) => {
            format!("The computer's clock is believed again: it says {computer}")
        }
    }
}

/// Nothing is written down for an application that keeps its data in memory.
fn keep(app: &App) {
    if app.data_dir().is_none() {
        return;
    }
    if let Err(err) = save(app.store()) {
        tracing::error!(%err, "the time Nocturne has counted could not be written down");
    }
}
