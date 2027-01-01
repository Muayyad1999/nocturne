//! Two people who reach for one alert see each other (`alerts.ack {seen}`).

use std::sync::Arc;

use nocturne_app::AppError;
use serde_json::{Value, json};

use crate::testing::Harness;

async fn raised(harness: &Harness, key: &str) -> String {
    let alert = harness
        .rpc(
            "alerts.raise",
            json!({"severity": "critical", "title": "Core switch is not answering",
                   "dedup_key": key}),
        )
        .await;
    alert["id"].as_str().expect("an id").to_string()
}

async fn refused(harness: &Harness, params: Value) -> AppError {
    harness
        .app
        .rpc("alerts.ack", params)
        .await
        .expect_err("the acknowledgement is refused")
}

/// What the audit trail holds under `action`, oldest first: the details.
fn audited(harness: &Harness, action: &str) -> Vec<Value> {
    let mut entries: Vec<_> = harness
        .app
        .store()
        .log_query(&nocturne_app::store::LogQuery {
            stream: Some("audit".into()),
            limit: Some(1_000),
            ..Default::default()
        })
        .expect("the log answers")
        .into_iter()
        .filter(|entry| entry.source == action)
        .collect();
    entries.sort_by_key(|entry| entry.id);
    entries
        .into_iter()
        .map(|entry| entry.body.expect("an audit entry has details"))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_two_people_who_acknowledge_one_alert_at_once_one_is_told_about_the_other() {
    let harness = Harness::new().await;
    // How far two callers overlap is up to the machine: more than one round.
    const ROUNDS: usize = 40;
    for round in 0..ROUNDS {
        let id = raised(&harness, &format!("core:{round}")).await;
        let gate = Arc::new(tokio::sync::Barrier::new(2));
        let mut callers = Vec::new();
        for (author, note) in [("Sara", "on my way"), ("Omar", "looking at it")] {
            let (app, gate, id) = (harness.app.clone(), gate.clone(), id.clone());
            callers.push(tokio::spawn(async move {
                gate.wait().await;
                let answer = app
                    .rpc(
                        "alerts.ack",
                        json!({"id": id, "author": author, "note": note, "seen": null}),
                    )
                    .await;
                (author, note, answer)
            }));
        }
        let mut taken = Vec::new();
        let mut told = Vec::new();
        for caller in callers {
            let (author, note, answer) = caller.await.expect("no caller panicked");
            match answer {
                Ok(alert) => taken.push((author, note, alert)),
                Err(err) => told.push((author, err)),
            }
        }
        assert_eq!((taken.len(), told.len()), (1, 1), "{taken:?} {told:?}");
        let (author, note, alert) = &taken[0];
        assert_eq!(alert["acked_by"], *author);
        let (second, err) = &told[0];
        assert_ne!(second, author);
        assert_eq!(err.code, "conflict");
        assert_eq!(
            err.details,
            Some(json!({"by": author, "at": alert["acked_at"], "note": note}))
        );
        assert!(err.message.contains(author), "{}", err.message);

        // The first one's stands.
        let now = harness.rpc("alerts.get", json!({"id": id})).await;
        assert_eq!(&now, alert);
    }
    assert_eq!(audited(&harness, "alert.ack").len(), ROUNDS);
    assert_eq!(audited(&harness, "alert.ack_refused").len(), ROUNDS);
}

#[tokio::test(start_paused = true)]
async fn whoever_has_seen_the_first_acknowledgement_can_put_theirs_on_top_and_the_trail_keeps_both()
{
    let harness = Harness::new().await;
    let id = raised(&harness, "core").await;
    let first = harness
        .rpc(
            "alerts.ack",
            json!({"id": id, "author": "  Sara ", "note": "on my way", "seen": null}),
        )
        .await;
    assert_eq!(first["acked_by"], "Sara");

    let error = refused(
        &harness,
        json!({"id": id, "author": "Omar", "note": "in the closet now", "seen": null}),
    )
    .await;
    let stands = error.details.expect("whose stands");
    assert_eq!(
        stands,
        json!({"by": "Sara", "at": first["acked_at"], "note": "on my way"})
    );
    assert_eq!(
        audited(&harness, "alert.ack_refused"),
        [
            json!({"alert_id": id, "note": "in the closet now", "author": "Omar",
                "stands": stands})
        ]
    );

    // No time has passed on this clock, and still the two can be told apart.
    let on_top = harness
        .rpc(
            "alerts.ack",
            json!({"id": id, "author": "Omar", "note": "in the closet now",
                   "seen": {"at": stands["at"]}}),
        )
        .await;
    assert_eq!(
        (&on_top["acked_by"], &on_top["ack_note"]),
        (&json!("Omar"), &json!("in the closet now"))
    );
    assert!(on_top["acked_at"].as_i64() > first["acked_at"].as_i64());
    let trail = audited(&harness, "alert.ack");
    assert_eq!(trail.len(), 2);
    assert_eq!(trail[0].get("instead_of"), None);
    assert_eq!(
        trail[1]["instead_of"], stands,
        "what it replaced is kept nowhere else"
    );

    // Somebody who last saw Sara's is told about Omar's.
    let error = refused(
        &harness,
        json!({"id": id, "note": "me too", "seen": {"at": first["acked_at"]}}),
    )
    .await;
    assert_eq!(error.details.unwrap()["by"], "Omar");
}

#[tokio::test]
async fn a_script_that_does_not_say_what_it_saw_acknowledges_as_it_always_did() {
    let harness = Harness::new().await;
    let id = raised(&harness, "core").await;
    for note in ["first", "second"] {
        let alert = harness
            .rpc("alerts.ack", json!({"id": id, "note": note}))
            .await;
        assert_eq!(alert["ack_note"], note);
        assert_eq!(alert["acked_by"], Value::Null, "nobody said who it was");
    }
    // Somebody is not nobody: a name given before is not kept for the next one.
    harness
        .rpc("alerts.ack", json!({"id": id, "author": "Sara"}))
        .await;
    let blank = harness
        .rpc("alerts.ack", json!({"id": id, "author": "  "}))
        .await;
    assert_eq!(blank["acked_by"], Value::Null);
    let error = refused(&harness, json!({"id": id, "seen": null})).await;
    assert!(error.message.contains("somebody"), "{}", error.message);

    // A `seen` that says nothing is a mistake in the call, not "nothing seen".
    let error = refused(&harness, json!({"id": id, "seen": {}})).await;
    assert_eq!(error.code, "invalid");

    // Over is over, whatever was seen, and nobody is named for it.
    harness.rpc("alerts.resolve", json!({"id": id})).await;
    let error = refused(&harness, json!({"id": id, "seen": null})).await;
    assert_eq!((error.code, error.details), ("conflict", None));
}

#[tokio::test]
async fn a_name_or_a_note_that_is_too_long_is_refused_by_its_field_and_nothing_is_kept_of_it() {
    let harness = Harness::new().await;
    for (method, field, max) in [
        ("alerts.ack", "author", 64),
        ("alerts.ack", "note", 2_000),
        ("alerts.resolve", "note", 2_000),
    ] {
        let id = raised(&harness, &format!("{method}:{field}")).await;
        // Characters, not bytes: a name in Arabic is as long as it looks.
        let mut params = json!({"id": id});
        // What is kept is what counts, blanks at its end as well.
        params[field] = json!("\u{639}".repeat(max) + " ");
        let error = harness.app.rpc(method, params.clone()).await.unwrap_err();
        assert_eq!(
            (error.code, error.details),
            ("invalid", Some(json!({"field": field}))),
            "{method}"
        );
        let alert = harness.rpc("alerts.get", json!({"id": id})).await;
        assert_eq!(alert["state"], "firing", "{method} {field}");
        params[field] = json!("\u{639}".repeat(max));
        harness.rpc(method, params).await;
    }
}
