//! The detections decided from the audit trail: `unredacted_config_views`,
//! `secrets_changed`, `failed_unlocks`.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use nocturne_app::App;
use nocturne_app::store::{LogEntry, LogQuery};

use super::support::*;
use crate::catalogue::{FAILED_UNLOCKS, SECRETS_CHANGED, UNREDACTED_CONFIG_VIEWS};

/// What `nocturne-config/src/versions.rs` audits when a configuration is
/// shown with its secrets.
fn viewed(app: &App, device_id: &str) {
    app.audit(
        "config.view_unredacted",
        Some(device_id),
        "Viewed unredacted configuration of `SW1`",
        json!({"version_id": 7, "kind": "running"}),
    );
}

/// The ids of the audit entries of one action, oldest first.
fn audit_ids(app: &App, action: &str) -> Vec<i64> {
    let mut ids: Vec<i64> = app
        .store()
        .log_query(&LogQuery {
            stream: Some("audit".into()),
            ..LogQuery::default()
        })
        .unwrap()
        .into_iter()
        .filter(|entry| entry.source == action)
        .map(|entry| entry.id)
        .collect();
    ids.sort_unstable();
    ids
}

// ------------------------------------------------- unredacted_config_views

#[tokio::test]
async fn the_fifth_unredacted_view_in_ten_minutes_is_a_hit_naming_the_five_audit_entries() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    let sw1 = world.device("SW1", "10.0.0.1").await;
    let sw2 = world.device("SW2", "10.0.0.2").await;

    for _ in 0..4 {
        viewed(app, &sw1);
    }
    settle(app).await;
    assert_eq!(
        hits_of(app, UNREDACTED_CONFIG_VIEWS).await,
        Vec::<Value>::new()
    );

    viewed(app, &sw2);
    settle(app).await;
    let hits = hits_of(app, UNREDACTED_CONFIG_VIEWS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    let hit = &hits[0];
    assert_eq!(
        hit["title"],
        "5 unredacted configuration views in 10 minutes"
    );
    assert_eq!(hit["severity"], "medium");
    // It is about whoever is reading, not about a device.
    assert_eq!(hit.get("device_id"), None);
    let ids = audit_ids(app, "config.view_unredacted");
    assert_eq!(ids.len(), 5);
    let mut named: Vec<i64> = hit["evidence"]["audit_entry_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    named.sort_unstable();
    assert_eq!(named, ids);
    assert_eq!(hit["evidence"]["count"], 5);
    assert_eq!(hit["evidence"]["window_min"], 10);
    let mut devices = vec![json!(sw1), json!(sw2)];
    devices.sort_by_key(|id| id.as_str().unwrap().to_string());
    assert_eq!(hit["evidence"]["device_ids"], json!(devices));
    // There are no users, and the hit says so instead of leaving it out.
    assert_eq!(
        hit["evidence"]["who"],
        "Nocturne has one operator identity, not users, so this cannot say who."
    );
    assert_eq!(
        world
            .fakes
            .raised_with("detect:unredacted_config_views:-:views")
            .len(),
        1
    );
}

/// What `nocturne-automation` audits when a run is shown with its secrets: an
/// entry for each device, and again when the page asks for the comparison. As
/// `App::audit` writes and announces them, at a time of its own.
fn run_viewed(app: &App, run_id: &str, ago: i64) {
    for method in ["runner.get", "runner.compare"] {
        for device in ["a", "b", "c"] {
            let mut entry = LogEntry {
                id: 0,
                ts: now() - ago,
                stream: "audit".into(),
                device_id: Some(device.into()),
                severity: Some(6),
                source: "config.view_unredacted".into(),
                message: "Viewed unredacted output".into(),
                body: Some(json!({"run_id": run_id, "method": method})),
            };
            entry.id = app.store().log_append(&entry).unwrap();
            app.publish("audit.appended", &entry);
        }
    }
}

#[tokio::test]
async fn one_look_at_a_run_is_one_view_however_many_devices_it_covers() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    // Four looks, in twenty-four entries.
    for (run, minutes) in [("r1", 6), ("r2", 5), ("r3", 4), ("r4", 3)] {
        run_viewed(app, run, minutes * MINUTE);
    }
    settle(app).await;
    assert_eq!(
        hits_of(app, UNREDACTED_CONFIG_VIEWS).await,
        Vec::<Value>::new()
    );

    // The last of them again, minutes later, is a look of its own.
    run_viewed(app, "r4", 0);
    settle(app).await;
    let hits = hits_of(app, UNREDACTED_CONFIG_VIEWS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    let hit = &hits[0];
    assert_eq!(
        hit["title"],
        "5 unredacted configuration views in 10 minutes"
    );
    assert_eq!(hit["evidence"]["count"], 5);
    assert_eq!(hit["evidence"]["device_ids"], json!(["a", "b", "c"]));
    let named = hit["evidence"]["audit_entry_ids"].as_array().unwrap();
    assert_eq!(named.len(), 5, "an entry for each view: {named:?}");

    // What was left of that look, and four more, are four.
    run_viewed(app, "r4", 0);
    for run in ["r5", "r6", "r7", "r8"] {
        run_viewed(app, run, 0);
    }
    settle(app).await;
    assert_eq!(hits_of(app, UNREDACTED_CONFIG_VIEWS).await.len(), 1);
    run_viewed(app, "r9", 0);
    settle(app).await;
    assert_eq!(hits_of(app, UNREDACTED_CONFIG_VIEWS).await.len(), 2);
}

/// A run over the whole network: more entries than are read at once.
#[tokio::test]
async fn a_look_at_a_run_over_thousands_of_devices_hides_none_of_the_others() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    let sw1 = world.device("SW1", "10.0.0.1").await;
    for _ in 0..4 {
        viewed(app, &sw1);
    }
    let ts = now();
    app.store()
        .transaction(|conn| {
            let mut insert = conn.prepare(
                "INSERT INTO logs (ts, stream, device_id, severity, source, message, body)
                 VALUES (?1, 'audit', ?2, 6, 'config.view_unredacted', 'Viewed', ?3)",
            )?;
            for device in 0..6_000 {
                let body = r#"{"run_id":"all","method":"runner.get"}"#;
                insert.execute((ts, format!("d{device}"), body))?;
            }
            Ok(())
        })
        .unwrap();
    run_viewed(app, "all", 0);
    settle(app).await;
    let hits = hits_of(app, UNREDACTED_CONFIG_VIEWS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    let evidence = &hits[0]["evidence"];
    assert_eq!(evidence["count"], 5);
    assert_eq!(evidence["device_ids"].as_array().unwrap().len(), 50);
}

#[tokio::test]
async fn a_reported_run_of_views_is_not_reported_again_view_by_view() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    let sw1 = world.device("SW1", "10.0.0.1").await;

    for _ in 0..5 {
        viewed(app, &sw1);
    }
    settle(app).await;
    assert_eq!(hits_of(app, UNREDACTED_CONFIG_VIEWS).await.len(), 1);

    // The sixth to the ninth are the first four of the next five.
    for _ in 0..4 {
        viewed(app, &sw1);
    }
    settle(app).await;
    assert_eq!(hits_of(app, UNREDACTED_CONFIG_VIEWS).await.len(), 1);

    viewed(app, &sw1);
    settle(app).await;
    let hits = hits_of(app, UNREDACTED_CONFIG_VIEWS).await;
    assert_eq!(hits.len(), 2, "{hits:#?}");
    let ids = audit_ids(app, "config.view_unredacted");
    let mut second: Vec<i64> = hits[0]["evidence"]["audit_entry_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    second.sort_unstable();
    assert_eq!(second, ids[5..], "the second hit names the second five");
}

#[tokio::test]
async fn views_from_before_the_window_do_not_count_towards_it() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    let sw1 = world.device("SW1", "10.0.0.1").await;
    // Three views eleven minutes ago, as the audit trail stores them.
    for _ in 0..3 {
        app.store()
            .log_append(&LogEntry {
                id: 0,
                ts: now() - 11 * MINUTE,
                stream: "audit".into(),
                device_id: Some(sw1.clone()),
                severity: Some(6),
                source: "config.view_unredacted".into(),
                message: "Viewed unredacted configuration of `SW1`".into(),
                body: None,
            })
            .unwrap();
    }

    for _ in 0..4 {
        viewed(app, &sw1);
    }
    settle(app).await;

    assert_eq!(
        hits_of(app, UNREDACTED_CONFIG_VIEWS).await,
        Vec::<Value>::new()
    );
}

#[tokio::test]
async fn the_threshold_is_the_setting() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    let sw1 = world.device("SW1", "10.0.0.1").await;
    set(
        app,
        json!({"unredacted_views": {"count": 2, "window_min": 3}}),
    )
    .await;

    viewed(app, &sw1);
    viewed(app, &sw1);
    settle(app).await;

    let hits = hits_of(app, UNREDACTED_CONFIG_VIEWS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(
        hits[0]["title"],
        "2 unredacted configuration views in 3 minutes"
    );
}

#[tokio::test]
async fn without_the_config_feature_views_are_unavailable_with_the_reason() {
    let world = world(Build {
        config: false,
        ..Build::FULL
    })
    .await;
    let entry = listed(&world.app, UNREDACTED_CONFIG_VIEWS).await;
    assert_eq!(entry["available"], false);
    assert_eq!(
        entry["unavailable_reason"],
        "the config feature is not in this build, so nothing records an unredacted view"
    );
}

// --------------------------------------------------------- secrets_changed

#[tokio::test]
async fn changing_a_stored_credentials_secrets_and_deleting_it_are_hits_and_making_one_is_not() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    // The lab's own credential was made while the world was assembled, and
    // making a credential is somebody setting the application up.
    assert_eq!(hits_of(app, SECRETS_CHANGED).await, Vec::<Value>::new());

    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": "Campus", "username": "netops", "password": "TopSecret!"}),
        )
        .await
        .unwrap();
    // A note is edited: no secret moved.
    app.rpc(
        "credentials.update",
        json!({"id": credential["id"], "notes": "used by the access switches"}),
    )
    .await
    .unwrap();
    settle(app).await;
    assert_eq!(
        hits_of(app, SECRETS_CHANGED).await,
        Vec::<Value>::new(),
        "a new credential and an edited note are in the audit trail, not in the detections"
    );

    // The password forty switches log in with is swapped.
    app.rpc(
        "credentials.update",
        json!({"id": credential["id"], "password": "Swapped-Secret!"}),
    )
    .await
    .unwrap();
    app.rpc("credentials.delete", json!({"id": credential["id"]}))
        .await
        .unwrap();
    settle(app).await;

    let hits = hits_of(app, SECRETS_CHANGED).await;
    assert_eq!(hits.len(), 2, "{hits:#?}");
    let (deleted, saved) = (&hits[0], &hits[1]);
    assert_eq!(
        saved["title"],
        "The secrets of a stored credential were changed"
    );
    assert_eq!(deleted["title"], "A credential was deleted");
    for hit in [saved, deleted] {
        assert_eq!(hit["severity"], "info");
        assert_eq!(hit.get("device_id"), None);
    }
    // The lab's credential, Campus made, its note, then the swap.
    assert_eq!(
        saved["evidence"]["audit_entry_id"],
        json!(audit_ids(app, "credential.save")[3])
    );
    assert_eq!(
        deleted["evidence"]["audit_entry_id"],
        json!(audit_ids(app, "credential.delete")[0])
    );
    assert_eq!(saved["evidence"]["action"], "credential.save");
    // Nothing of the credential itself is in a hit, an alert or the stream.
    let everything = format!(
        "{hits:?} {:?} {:?}",
        world.fakes.raised.lock(),
        stored_events(app, SECRETS_CHANGED)
    );
    assert!(!everything.contains("TopSecret!"), "{everything}");
    assert!(!everything.contains("Swapped-Secret!"), "{everything}");
    assert_eq!(
        world
            .fakes
            .raised_with("detect:secrets_changed:-:credential_deleted")
            .len(),
        1
    );
}

#[tokio::test]
async fn the_master_password_being_set_or_changed_is_information_and_removed_is_high() {
    let world = world_on_disk(Build::FULL).await;
    let app = &world.app;

    app.rpc("vault.set_password", json!({"new": "correct horse"}))
        .await
        .unwrap();
    app.rpc(
        "vault.set_password",
        json!({"current": "correct horse", "new": "battery staple"}),
    )
    .await
    .unwrap();
    app.rpc(
        "vault.set_password",
        json!({"current": "battery staple", "remove": true}),
    )
    .await
    .unwrap();
    // There is none left: asking again removes nothing and reports nothing.
    app.rpc("vault.set_password", json!({"remove": true}))
        .await
        .unwrap();
    settle(app).await;

    let said: Vec<(String, String)> = hits_of(app, SECRETS_CHANGED)
        .await
        .iter()
        .rev()
        .filter(|hit| hit["evidence"]["action"] == "vault.set_password")
        .map(|hit| {
            (
                hit["title"].as_str().unwrap().to_string(),
                hit["severity"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            (
                "The vault's master password was set".to_string(),
                "info".to_string()
            ),
            (
                "The vault's master password was changed".to_string(),
                "info".to_string()
            ),
            (
                "The vault's master password was removed".to_string(),
                "high".to_string()
            ),
        ]
    );
    // One alert for each kind of change, so none is shown under the title
    // of another.
    for (key, severity) in [("set", "info"), ("changed", "info"), ("removed", "high")] {
        let raised = world
            .fakes
            .raised_with(&format!("detect:secrets_changed:-:master_password_{key}"));
        assert_eq!(raised.len(), 1, "{key}");
        assert_eq!(raised[0]["severity"], severity, "{key}");
    }
}

#[tokio::test]
async fn a_removed_master_password_is_an_alert_of_its_own_not_a_count_on_the_one_that_said_set() {
    let world = world_on_disk(Build::FULL).await;
    let app = &world.app;

    // Set, and nobody resolves an alert that only says so.
    app.rpc("vault.set_password", json!({"new": "correct horse"}))
        .await
        .unwrap();
    app.rpc(
        "vault.set_password",
        json!({"current": "correct horse", "remove": true}),
    )
    .await
    .unwrap();
    settle(app).await;

    // The alert list keeps an open alert's title and sends one notice per
    // alert: a removal raised under the key of the open "set" alert would
    // read "was set" and tell nobody.
    let raised: Vec<(String, String, String)> = world
        .fakes
        .raised
        .lock()
        .iter()
        .filter(|params| {
            params["title"]
                .as_str()
                .unwrap()
                .contains("master password")
        })
        .map(|params| {
            (
                params["dedup_key"].as_str().unwrap().to_string(),
                params["title"].as_str().unwrap().to_string(),
                params["severity"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(raised.len(), 2, "{raised:#?}");
    assert_eq!(raised[1].1, "The vault's master password was removed");
    assert_eq!(raised[1].2, "high");
    assert_ne!(
        raised[1].0, raised[0].0,
        "the removal is not folded into the alert that said the password was set"
    );
}

// ---------------------------------------------------------- failed_unlocks

#[tokio::test]
async fn the_fifth_wrong_vault_password_in_five_minutes_is_a_hit_and_none_of_them_is_in_it() {
    let world = world_on_disk(Build::FULL).await;
    let app = &world.app;
    app.rpc("vault.set_password", json!({"new": "correct horse"}))
        .await
        .unwrap();
    app.rpc("vault.lock", Value::Null).await.unwrap();

    let guess = |n: usize| format!("guess-number-{n}-xyzzy");
    for n in 0..4 {
        app.rpc("vault.unlock", json!({"password": guess(n)}))
            .await
            .unwrap_err();
    }
    settle(app).await;
    assert_eq!(hits_of(app, FAILED_UNLOCKS).await, Vec::<Value>::new());

    app.rpc("vault.unlock", json!({"password": guess(4)}))
        .await
        .unwrap_err();
    settle(app).await;
    let hits = hits_of(app, FAILED_UNLOCKS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    let hit = &hits[0];
    assert_eq!(hit["title"], "5 wrong vault passwords in 5 minutes");
    assert_eq!(hit["severity"], "high");
    assert_eq!(hit["evidence"]["what"], "vault");
    assert_eq!(hit["evidence"]["count"], 5);
    let mut named: Vec<i64> = hit["evidence"]["audit_entry_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    named.sort_unstable();
    assert_eq!(named, audit_ids(app, "vault.wrong_password"));
    assert_eq!(
        world
            .fakes
            .raised_with("detect:failed_unlocks:-:vault")
            .len(),
        1
    );

    // The sixth is the first of the next five.
    app.rpc("vault.unlock", json!({"password": guess(5)}))
        .await
        .unwrap_err();
    settle(app).await;
    assert_eq!(hits_of(app, FAILED_UNLOCKS).await.len(), 1);

    // What was tried is nowhere: not in the hit, the alert or the stream.
    let everything = format!(
        "{:?} {:?} {:?}",
        hits_of(app, FAILED_UNLOCKS).await,
        world.fakes.raised.lock(),
        stored_events(app, FAILED_UNLOCKS)
    );
    assert!(!everything.contains("xyzzy"), "{everything}");
}

/// What `nocturne-server/src/auth.rs` audits for a minute of refused
/// requests.
fn refused(app: &App, bad_token: u64, missing_token: u64, from: &[&str]) {
    let count = bad_token + missing_token;
    app.audit(
        "server.token_refused",
        None,
        format!(
            "Refused {count} requests to the server within a minute: {bad_token} with a wrong access token, {missing_token} with none"
        ),
        json!({
            "count": count, "bad_token": bad_token, "missing_token": missing_token,
            "from": from, "more_sources": false, "window_s": 60,
        }),
    );
}

#[tokio::test]
async fn requests_with_a_wrong_token_add_up_across_minutes_and_ones_with_none_do_not_count() {
    let world = world(Build::FULL).await;
    let app = &world.app;

    // A scanner without a token, however busy, is not a guess.
    refused(app, 0, 400, &["198.51.100.4"]);
    refused(app, 2, 7, &["203.0.113.9"]);
    settle(app).await;
    assert_eq!(hits_of(app, FAILED_UNLOCKS).await, Vec::<Value>::new());

    refused(app, 3, 0, &["203.0.113.9", "203.0.113.10"]);
    settle(app).await;
    let hits = hits_of(app, FAILED_UNLOCKS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    let hit = &hits[0];
    assert_eq!(
        hit["title"],
        "5 requests to the server with a wrong access token in 5 minutes"
    );
    assert_eq!(hit["severity"], "high");
    assert_eq!(hit["evidence"]["what"], "server");
    assert_eq!(hit["evidence"]["count"], 5);
    assert_eq!(
        hit["evidence"]["from"],
        json!(["203.0.113.10", "203.0.113.9"])
    );
    // The two entries that carried guesses are named; the scanner's is not.
    let ids = audit_ids(app, "server.token_refused");
    let mut named: Vec<i64> = hit["evidence"]["audit_entry_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    named.sort_unstable();
    assert_eq!(named, ids[1..]);
    assert_eq!(
        world
            .fakes
            .raised_with("detect:failed_unlocks:-:server")
            .len(),
        1
    );
}

#[tokio::test]
async fn wrong_passwords_and_wrong_tokens_are_counted_apart() {
    let world = world(Build::FULL).await;
    let app = &world.app;

    // Four of each: nine failures, and neither kind has reached five.
    refused(app, 4, 0, &["203.0.113.9"]);
    for _ in 0..4 {
        // What the core audits for a wrong master password
        // (`nocturne-app/src/system.rs`).
        app.audit(
            "vault.wrong_password",
            None,
            "Refused a wrong password for the credential vault",
            json!({"method": "vault.unlock"}),
        );
    }
    settle(app).await;
    assert_eq!(hits_of(app, FAILED_UNLOCKS).await, Vec::<Value>::new());

    // One more token, and only the tokens are reported.
    refused(app, 1, 0, &["203.0.113.9"]);
    settle(app).await;
    let hits = hits_of(app, FAILED_UNLOCKS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(hits[0]["evidence"]["what"], "server");

    // A hit for the tokens has not used up the passwords.
    app.audit(
        "vault.wrong_password",
        None,
        "Refused a wrong password for the credential vault",
        json!({"method": "vault.unlock"}),
    );
    settle(app).await;
    let hits = hits_of(app, FAILED_UNLOCKS).await;
    assert_eq!(hits.len(), 2, "{hits:#?}");
    assert_eq!(hits[0]["evidence"]["what"], "vault");
    assert_eq!(hits[0]["evidence"]["count"], 5);
}

#[tokio::test]
async fn wrong_passwords_already_reported_are_not_counted_again_behind_a_hundred_server_hits() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    set(
        app,
        json!({"failed_unlocks": {"count": 5, "window_min": 1440}}),
    )
    .await;
    let wrong_password = || {
        app.audit(
            "vault.wrong_password",
            None,
            "Refused a wrong password for the credential vault",
            json!({"method": "vault.unlock"}),
        )
    };
    let by_kind = |hits: &[Value], what: &str| -> usize {
        hits.iter()
            .filter(|hit| hit["evidence"]["what"] == what)
            .count()
    };

    for _ in 0..5 {
        wrong_password();
    }
    settle(app).await;
    let hits = recent(app, json!({"id": FAILED_UNLOCKS, "limit": 1000})).await;
    assert_eq!(by_kind(&hits, "vault"), 1, "{hits:#?}");

    // A day-long window and a scanner guessing tokens all day: a hundred
    // and one server hits, every one of them newer than the vault's. Each
    // minute's entry is judged before the next is written, as a minute
    // apart they would be.
    for _ in 0..101 {
        refused(app, 5, 0, &["203.0.113.9"]);
        settle(app).await;
    }
    let hits = recent(app, json!({"id": FAILED_UNLOCKS, "limit": 1000})).await;
    assert_eq!(by_kind(&hits, "server"), 101);

    // One more wrong password is the first of the next five, not the sixth
    // of the five already reported.
    wrong_password();
    settle(app).await;
    let hits = recent(app, json!({"id": FAILED_UNLOCKS, "limit": 1000})).await;
    let vault: Vec<&Value> = hits
        .iter()
        .filter(|hit| hit["evidence"]["what"] == "vault")
        .collect();
    assert_eq!(vault.len(), 1, "{vault:#?}");
}

// ----------------------------------------------- unredacted_terminal_views

const TERMINAL_VIEWS: &str = "unredacted_terminal_views";

/// What the terminal feature audits for a read with the secrets showing:
/// a session's scrollback (`nocturne-terminal/src/api.rs`, `snapshot`) or a
/// page of a session log (`src/logs.rs`, `read`).
fn read_unredacted(app: &App, device_id: Option<&str>, from_log: bool) {
    let (what, detail) = if from_log {
        (
            "session log",
            json!({"source": "log", "name": "SW1-20261203.log", "offset": 0, "bytes": 4096}),
        )
    } else {
        (
            "terminal output",
            json!({"source": "snapshot", "session_id": "s1", "title": "SW1", "lines": 40}),
        )
    };
    app.audit(
        "terminal.view_unredacted",
        device_id,
        format!("Viewed unredacted {what} of `SW1`"),
        detail,
    );
}

#[tokio::test]
async fn the_fifth_unredacted_terminal_read_in_ten_minutes_is_a_hit_of_its_own() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    let sw1 = world.device("SW1", "10.0.0.1").await;

    // Four of each: eight reads with the secrets showing, and neither kind
    // has reached five.
    for n in 0..4 {
        viewed(app, &sw1);
        read_unredacted(app, Some(&sw1), n % 2 == 1);
    }
    settle(app).await;
    assert_eq!(hits_of(app, TERMINAL_VIEWS).await, Vec::<Value>::new());
    assert_eq!(
        hits_of(app, UNREDACTED_CONFIG_VIEWS).await,
        Vec::<Value>::new()
    );

    // A session opened to an address the inventory does not have.
    read_unredacted(app, None, true);
    settle(app).await;
    let hits = hits_of(app, TERMINAL_VIEWS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    let hit = &hits[0];
    assert_eq!(hit["title"], "5 unredacted terminal views in 10 minutes");
    assert_eq!(hit["severity"], "medium");
    assert_eq!(hit.get("device_id"), None);
    assert_eq!(hit["evidence"]["action"], "terminal.view_unredacted");
    assert_eq!(hit["evidence"]["count"], 5);
    assert_eq!(hit["evidence"]["window_min"], 10);
    assert_eq!(hit["evidence"]["device_ids"], json!([sw1]));
    let mut named: Vec<i64> = hit["evidence"]["audit_entry_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    named.sort_unstable();
    assert_eq!(named, audit_ids(app, "terminal.view_unredacted"));
    assert_eq!(
        hit["evidence"]["who"],
        "Nocturne has one operator identity, not users, so this cannot say who."
    );
    assert_eq!(
        world
            .fakes
            .raised_with("detect:unredacted_terminal_views:-:views")
            .len(),
        1
    );
    // The configuration views are counted on their own: still four.
    assert_eq!(
        hits_of(app, UNREDACTED_CONFIG_VIEWS).await,
        Vec::<Value>::new()
    );
}

#[tokio::test]
async fn terminal_reads_are_held_to_the_same_threshold_setting_as_configuration_views() {
    let world = world(Build::FULL).await;
    let app = &world.app;
    set(
        app,
        json!({"unredacted_views": {"count": 2, "window_min": 3}}),
    )
    .await;

    read_unredacted(app, None, false);
    read_unredacted(app, None, true);
    settle(app).await;

    let hits = hits_of(app, TERMINAL_VIEWS).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(hits[0]["title"], "2 unredacted terminal views in 3 minutes");

    // Switched off, it is silent, and the configuration views are not.
    app.rpc(
        "detections.set_enabled",
        json!({"id": TERMINAL_VIEWS, "enabled": false}),
    )
    .await
    .unwrap();
    read_unredacted(app, None, false);
    read_unredacted(app, None, true);
    settle(app).await;
    assert_eq!(hits_of(app, TERMINAL_VIEWS).await.len(), 1);
}

#[tokio::test]
async fn without_the_terminal_feature_terminal_reads_are_unavailable_with_the_reason() {
    let world = world(Build {
        terminal: false,
        ..Build::FULL
    })
    .await;
    let app = &world.app;
    let entry = listed(app, TERMINAL_VIEWS).await;
    assert_eq!(entry["available"], false);
    assert_eq!(
        entry["unavailable_reason"],
        "the terminal feature is not in this build, so nothing records an unredacted read of a terminal or a session log"
    );
    // Whatever writes the entries, an unavailable detection does not judge them.
    for _ in 0..5 {
        read_unredacted(app, None, false);
    }
    settle(app).await;
    assert_eq!(hits_of(app, TERMINAL_VIEWS).await, Vec::<Value>::new());
}

#[tokio::test]
async fn the_audit_detections_need_nothing_but_the_core() {
    let world = world(Build::CORE).await;
    let app = &world.app;
    for id in [SECRETS_CHANGED, FAILED_UNLOCKS] {
        let entry = listed(app, id).await;
        assert_eq!(entry["available"], true, "{id}");
    }
    // A swapped password is reported even here; it just raises no alert.
    app.rpc(
        "credentials.update",
        json!({"id": world.lab.credential_id, "password": "another-Secret!"}),
    )
    .await
    .unwrap();
    settle(app).await;
    let hits = hits_of(app, SECRETS_CHANGED).await;
    assert_eq!(hits.len(), 1, "{hits:#?}");
    assert_eq!(hits[0].get("alert_id"), None);
}
