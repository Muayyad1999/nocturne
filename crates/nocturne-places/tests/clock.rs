//! Letting go of what an old step changed when the computer's clock has run
//! ahead. There is one clock in a process, so this file holds one test.

use std::path::Path;
use std::time::Duration;

use nocturne_app::testing::{builder_closed_for, confirm_clock};
use nocturne_app::{App, AppBuilder, AppConfig};
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;

fn with_places(mut builder: AppBuilder) -> App {
    nocturne_places::init(&mut builder);
    builder.build()
}

async fn restarted(app: App, dir: &Path) -> App {
    app.shutdown();
    drop(app);
    for _ in 0..400 {
        if let Ok(mut builder) = AppBuilder::new(AppConfig::at(dir)) {
            nocturne_app::init(&mut builder);
            return with_places(builder);
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the data directory is still in use");
}

async fn can_undo(app: &App) -> Value {
    let page = app.rpc("places.history", json!({})).await.unwrap();
    page["rows"][0]["can_undo"].clone()
}

#[tokio::test]
async fn a_computer_that_runs_ahead_takes_no_way_back_from_a_step() {
    let dir = tempfile::tempdir().unwrap();
    // The computer says that fifty days have gone by, which may be a holiday
    // and may be a wrong clock.
    let app = with_places(builder_closed_for(dir.path(), 50));
    app.rpc(
        "places.apply",
        json!({"ops": [{"op": "place.save", "kind": "building", "name": "Building B"}]}),
    )
    .await
    .unwrap();
    // Older than the 730 days it is kept for only by a clock nobody has confirmed.
    app.store()
        .with(|conn| {
            conn.execute(
                "UPDATE places_step SET stored_at = ?1, at = ?1",
                [nocturne_app::util::now_ms() - 740 * DAY],
            )
        })
        .unwrap();
    assert_eq!(can_undo(&app).await, true);

    // It is looked for at the start.
    let app = restarted(app, dir.path()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(can_undo(&app).await, true);

    confirm_clock(&app).await;
    let app = restarted(app, dir.path()).await;
    for _ in 0..200 {
        if can_undo(&app).await == false {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("what an old step changed is kept for good");
}
