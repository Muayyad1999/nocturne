//! What the door does by itself: a lab that is deleted takes along what was
//! written about it, a device its codes and passwords, and what a step changed
//! goes when its time is over.
//!
//! Each of the first two is a step like any other, by *Nocturne*, in the
//! history and in the audit trail.

use std::collections::BTreeSet;
use std::time::Duration;

use nocturne_app::{App, AppBuilder, AppResult, clock};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::Body;
use nocturne_cabling::rules::listing;
use rusqlite::params;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use super::prepare::{Inner, inner};
use crate::ops::counted;
use crate::out::Caller;
use crate::picture::{self, Draft, View};
use crate::settings;

const A_DAY: Duration = Duration::from_secs(86_400);

pub(super) fn init(builder: &mut AppBuilder) {
    builder.on_start(|app| {
        // Subscribed here and not in the task: what happens until it first
        // runs is waited for, not missed.
        let events = app.subscribe();
        app.spawn("places.door", follow(app.clone(), events));
    });
}

async fn follow(app: App, mut events: tokio::sync::broadcast::Receiver<nocturne_app::Event>) {
    let shutdown = app.shutdown_token();
    let mut daily = tokio::time::interval(A_DAY);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            // The first time at once: what happened while nobody was here.
            _ = daily.tick() => {
                clear_up(&app).await;
                said("old steps", let_go(&app));
            }
            event = events.recv() => match event {
                Ok(event) => match (event.topic.as_str(), &event.payload) {
                    ("labs.changed", what) if what["reason"] == "deleted" => clear_up(&app).await,
                    ("devices.changed", what) if what["change"] == "deleted" => {
                        said("the codes of a deleted device", secrets_of_the_gone(&app).await);
                    }
                    _ => {}
                },
                Err(RecvError::Lagged(_)) => clear_up(&app).await,
                Err(RecvError::Closed) => return,
            },
        }
    }
}

async fn clear_up(app: &App) {
    said(
        "what belongs to a deleted lab",
        labs_that_are_gone(app).await,
    );
    said(
        "the codes of a deleted device",
        secrets_of_the_gone(app).await,
    );
}

fn said(what: &str, done: AppResult<()>) {
    if let Err(err) = done {
        tracing::warn!("{what} could not be cleared away: {err}");
    }
}

/// Everything on the side of a lab that is not there any more. Who else would
/// ever open it: nobody can put the lab back.
async fn labs_that_are_gone(app: &App) -> AppResult<()> {
    // Which labs something is written about is asked first, and then which
    // there are: one that is made in between is in the second list only, and
    // the other way round it would be taken for gone.
    let named: BTreeSet<String> = {
        let picture = picture::now(app)?;
        let view = picture.view();
        let named = view.records.rows().filter_map(|row| view.lab(&row.of));
        named.collect()
    };
    let labs = match app.rpc("labs.list", json!({})).await {
        Ok(labs) => labs,
        // Without the feature nobody can say that a lab is gone.
        Err(err) if err.code == "unknown_method" => return Ok(()),
        // One lab that cannot be read fails the whole list, and that is what
        // is needed here: with that lab left out of it, it would be taken for
        // deleted, and everything written about it would go for good.
        Err(err) => return Err(err),
    };
    let Some(labs) = labs.as_array() else {
        return Ok(());
    };
    let there: BTreeSet<&str> = labs.iter().filter_map(|lab| lab["id"].as_str()).collect();
    let labs_gone: BTreeSet<&str> = named
        .iter()
        .map(String::as_str)
        .filter(|lab| !there.contains(lab))
        .collect();
    if labs_gone.is_empty() {
        return Ok(());
    }
    let gone = |view: &View<'_>| -> Vec<Ref> {
        let mut gone: Vec<Ref> = view
            .records
            .rows()
            .filter(|row| {
                view.lab(&row.of)
                    .is_some_and(|lab| labs_gone.contains(lab.as_str()))
            })
            .map(|row| row.of.clone())
            .collect();
        gone.sort();
        gone
    };
    inner(app, &Caller::nocturne(), |draft: &mut Draft, _| {
        let gone = gone(&draft.view());
        let count = |kind: RefKind| gone.iter().filter(|of| of.is(kind)).count();
        let parts: Vec<String> = [
            (RefKind::Place, "place"),
            (RefKind::Gear, "thing"),
            (RefKind::Cable, "cable"),
        ]
        .into_iter()
        .filter(|(kind, _)| count(*kind) > 0)
        .map(|(kind, one)| counted(count(kind), one))
        .collect();
        for of in &gone {
            draft.remove(of);
        }
        Ok(Inner {
            title: if parts.is_empty() {
                "Removed what was written about a lab that was deleted".into()
            } else {
                format!("Removed {} of a lab that was deleted", listing(&parts, 3))
            },
            for_good: Some("The lab it was in is gone".into()),
            ..Inner::default()
        })
    })
    .await
    .map(|_| ())
}

/// A printer that is gone needs no PIN. What else somebody wrote about it
/// stays: that is what one looks for when it is gone.
async fn secrets_of_the_gone(app: &App) -> AppResult<()> {
    let gone = |view: &View<'_>| -> Vec<Ref> {
        let mut gone: Vec<Ref> = view
            .records
            .rows()
            .filter(|row| row.gear().is_some_and(|gear| !gear.rec.secrets.is_empty()))
            .filter(|row| {
                view.device(&row.of)
                    .is_some_and(|device| device.gone.is_some())
            })
            .map(|row| row.of.clone())
            .collect();
        gone.sort();
        gone
    };
    if gone(&picture::now(app)?.view()).is_empty() {
        return Ok(());
    }
    inner(app, &Caller::nocturne(), |draft: &mut Draft, _| {
        let gone = gone(&draft.view());
        let names: Vec<String> = gone.iter().map(|of| draft.view().name(of)).collect();
        for of in &gone {
            let Some(mut gear) = draft.view().gear(of).cloned() else {
                continue;
            };
            gear.rec.secrets.clear();
            if gear.is_blank() {
                draft.remove(of);
            } else {
                draft.write(of, Body::Gear(gear));
            }
        }
        Ok(Inner {
            title: format!(
                "Removed the codes and passwords of {}, deleted from the inventory",
                listing(&names, 4)
            ),
            for_good: Some("What stood there is gone for good".into()),
            ..Inner::default()
        })
    })
    .await
    .map(|_| ())
}

/// The line of a step stays for ever. What it changed goes after the time the
/// settings say; it can no longer be taken back then, and says so.
fn let_go(app: &App) -> AppResult<()> {
    let days = settings::get(app)?.keep_steps_days;
    // Not by the computer's clock, which can be wrong by years.
    let Some(by) = clock::for_deleting() else {
        return Ok(());
    };
    let before = by - i64::from(days) * 86_400_000;
    app.store().scrubbed(|tx| {
        tx.execute(
            "UPDATE places_step SET body = NULL WHERE stored_at < ?1 AND body IS NOT NULL",
            params![before],
        )
    })?;
    Ok(())
}
