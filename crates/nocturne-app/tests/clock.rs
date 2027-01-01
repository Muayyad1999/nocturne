//! The clock of a whole application, which is one per process: this file
//! holds one test, and everything in it happens one after the other. It does
//! without `nocturne_app::testing`, which is not there when this crate is
//! tested alone.

use nocturne_app::store::{LogQuery, Store};
use nocturne_app::{App, AppBuilder, AppConfig, clock, util};
use serde_json::{Value, json};

const DAY: i64 = 86_400_000;

fn said(app: &App, source: &str) -> Vec<String> {
    app.store()
        .log_query(&LogQuery {
            stream: Some("audit".into()),
            ..LogQuery::default()
        })
        .expect("the audit trail")
        .into_iter()
        .filter(|entry| entry.source == source)
        .map(|entry| entry.message)
        .collect()
}

/// The application in `dir`, once the one before has let go of it.
async fn opened(dir: &std::path::Path) -> App {
    for _ in 0..200 {
        if let Ok(mut builder) = AppBuilder::new(AppConfig::at(dir)) {
            nocturne_app::init(&mut builder);
            return builder.build();
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the data directory is still in use");
}

#[tokio::test]
async fn a_computer_that_says_a_year_has_gone_by_is_asked_about_once_and_believed_when_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let computer = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let closed = computer - 400 * DAY;
    // What a run writes down that ends with a clock it believes.
    Store::open(&dir.path().join("nocturne.db"))
        .unwrap()
        .kv_set(
            "clock",
            &json!({"now": closed, "sure": closed, "limit": 60 * DAY, "after_pause": true,
                    "doubt": null, "steady": 0, "seen": 0}),
        )
        .unwrap();
    let app = opened(dir.path()).await;

    let status = app.rpc("clock.status", Value::Null).await.unwrap();
    assert_eq!(status["doubt"], "ahead");
    assert_eq!(status["can_confirm"], true);
    assert!((status["computer"].as_i64().unwrap() - computer).abs() < 60_000);
    let counted = closed;
    assert!((status["counted"].as_i64().unwrap() - counted).abs() < 60_000);
    assert!(
        (util::now_ms() - counted).abs() < 60_000,
        "the application goes by its own count"
    );
    let deleting = clock::for_deleting().expect("a count");
    assert!(deleting <= counted + 60_000 - clock::SLACK_MS);

    // Said once, and not again at the next start.
    let entries = async |app: &App| {
        for _ in 0..100 {
            if !said(app, "clock.changed").is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        said(app, "clock.changed").len()
    };
    assert_eq!(entries(&app).await, 1);
    // The task that keeps an eye on the clock does not keep the application:
    // one that is dropped without being shut down lets go of its directory.
    drop(app);
    let app = opened(dir.path()).await;
    let status = app.rpc("clock.status", Value::Null).await.unwrap();
    assert_eq!(status["doubt"], "ahead", "still, after a start");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(entries(&app).await, 1);

    // What may not carry a date nobody is sure of is told why, and what to do.
    let refused = clock::believed().expect_err("a doubted clock");
    assert_eq!(refused.code, "conflict");
    assert_eq!(refused.details.unwrap()["clock"]["doubt"], "ahead");

    // Somebody saw another date than the computer says by now.
    let stale = app
        .rpc("clock.confirm", json!({"computer": computer - 5 * DAY}))
        .await
        .expect_err("a date that was not shown");
    assert_eq!(stale.code, "conflict");
    assert_eq!(clock::status().doubt, Some(clock::Doubt::Ahead));

    let mut events = app.subscribe();
    let seen = app.rpc("clock.status", Value::Null).await.unwrap();
    app.rpc("clock.confirm", json!({"computer": seen["computer"]}))
        .await
        .unwrap();
    assert!((util::now_ms() - computer).abs() < 60_000);
    assert!(clock::believed().is_ok());
    assert_eq!(said(&app, "clock.confirm").len(), 1);
    let changed = loop {
        let event = events.recv().await.unwrap();
        if event.topic == "clock.changed" {
            break event;
        }
    };
    assert_eq!(changed.payload["doubt"], Value::Null);

    drop(app);
    let app = opened(dir.path()).await;
    let status = app.rpc("clock.status", Value::Null).await.unwrap();
    assert_eq!(status["doubt"], Value::Null);
    assert_eq!(status["kept_longer_ms"], 0);
}
