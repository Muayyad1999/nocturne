//! Screen channels: what open Nocturne windows listen to
//! (`docs/dev/spec-local-alerts.md`, delivery 1).
//!
//! A screen channel sends nothing over the network, so what these tests read
//! is what the engine answers through `App::rpc` and the events it publishes:
//! which screen channels an announced alert names (`Alert.screens`), that
//! they are marked as sent, what `alerts.summary` counts, and the built-in
//! channel every installation gets from its first start.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::notifications::{MINUTES, listen, window};
use crate::db::{channel_secret_id, collections::CHANNELS};
use crate::model::{Alert, Channel, Severity};
use crate::notify::BUILTIN_SCREENS;
use crate::testing::{Harness, ManualClock};

/// What every refusal of a URL, a password, a mail server or a receiver on a
/// screen channel says.
const SENDS_NOTHING: &str = "a screen channel sends nothing over the network: it has no URL, password, mail server or receiver";

/// A harness on a clock the test steps by hand. Real time otherwise: some
/// of these tests have a webhook on loopback beside the screens.
async fn harness() -> (Harness, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(crate::testing::epoch()));
    let harness = Harness::with_clock(clock.clone()).await;
    (harness, clock)
}

/// A screen channel saved through the method, with `patch` merged into the
/// parameters; its id.
async fn screen_channel(harness: &Harness, name: &str, patch: Value) -> String {
    let mut params = json!({"name": name, "kind": "screen"});
    for (key, value) in patch.as_object().expect("an object") {
        params[key] = value.clone();
    }
    let saved = harness.rpc("notify.channels.save", params).await;
    saved["id"].as_str().expect("an id").to_string()
}

/// A webhook on loopback, and the listener that records what reaches it.
async fn webhook(harness: &Harness, name: &str) -> (String, super::notifications::Listener) {
    let listener = listen(vec![]).await;
    let saved = harness
        .rpc(
            "notify.channels.save",
            json!({"name": name, "kind": "webhook", "url": listener.url, "own_network": true}),
        )
        .await;
    (saved["id"].as_str().expect("an id").to_string(), listener)
}

async fn channels(harness: &Harness) -> Vec<Value> {
    harness
        .rpc("notify.channels.list", json!({}))
        .await
        .as_array()
        .expect("a list")
        .clone()
}

/// One channel as `notify.channels.list` answers it.
async fn channel(harness: &Harness, id: &str) -> Value {
    channels(harness)
        .await
        .into_iter()
        .find(|channel| channel["id"] == id)
        .unwrap_or_else(|| panic!("the channel `{id}` is listed"))
}

/// `alerts.raise` of a fresh alert under `key`; `extra` is merged in.
async fn raise(harness: &Harness, key: &str, severity: &str, extra: Value) -> Value {
    let mut params = json!({"severity": severity, "title": "Something", "dedup_key": key});
    for (name, value) in extra.as_object().expect("an object") {
        params[name] = value.clone();
    }
    harness.rpc("alerts.raise", params).await
}

async fn get(harness: &Harness, alert: &Value) -> Value {
    harness.rpc("alerts.get", json!({"id": alert["id"]})).await
}

/// An alert's `screens`, which is always there.
fn screens(alert: &Value) -> Vec<String> {
    alert["screens"]
        .as_array()
        .unwrap_or_else(|| panic!("an alert always says which screens it reached: {alert}"))
        .iter()
        .map(|id| id.as_str().expect("an id").to_string())
        .collect()
}

/// The refusal of a save: its words, and the field it names.
async fn refused(harness: &Harness, params: Value) -> (String, Value) {
    let error = harness
        .app
        .rpc("notify.channels.save", params.clone())
        .await
        .expect_err(&format!("{params} should be refused"));
    assert_eq!(error.code, "invalid", "{params}: {error}");
    let field = error
        .details
        .map(|details| details["field"].clone())
        .unwrap_or(Value::Null);
    (error.message, field)
}

fn vault(harness: &Harness, id: &str) -> Option<String> {
    harness
        .app
        .vault()
        .get(&channel_secret_id(id))
        .expect("the vault answers")
        .map(|secret| secret.to_string())
}

fn audit_entries(harness: &Harness, action: &str) -> Vec<nocturne_app::store::LogEntry> {
    audited(&harness.app, action)
}

fn audited(app: &nocturne_app::App, action: &str) -> Vec<nocturne_app::store::LogEntry> {
    app.store()
        .log_query(&nocturne_app::store::LogQuery {
            stream: Some("audit".into()),
            limit: Some(200),
            ..Default::default()
        })
        .expect("the log answers")
        .into_iter()
        .filter(|entry| entry.source == action)
        .collect()
}

/// Every event published since the last call, as (topic, payload).
fn drain(
    events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>,
) -> Vec<(String, Value)> {
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push((event.topic, event.payload));
    }
    seen
}

/// A device whose built-in device-down rule — the only rule left on —
/// fires: two polls that go unanswered, a minute apart.
async fn a_device_that_goes_down(harness: &Harness, clock: &ManualClock, address: &str) -> String {
    let device = harness
        .device(&format!("SW-{address}"), address, json!({}))
        .await;
    harness.probe.down(address);
    for _ in 0..2 {
        harness.poll_and_evaluate(&device).await;
        clock.advance(MINUTES);
    }
    device
}

/// The alert open about a device.
async fn open_about(harness: &Harness, device: &str) -> Value {
    harness
        .rpc("alerts.list", json!({"state": "open", "device_id": device}))
        .await
        .as_array()
        .expect("a list")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("an alert is open about {device}"))
}

// ------------------------------------------------------- the channel itself

#[tokio::test]
async fn a_fresh_installation_has_one_builtin_screen_channel_that_cannot_be_deleted() {
    let (harness, _clock) = harness().await;

    let listed = channels(&harness).await;
    assert_eq!(listed.len(), 1, "{listed:?}");
    let builtin = &listed[0];
    assert_eq!(
        (
            &builtin["id"],
            &builtin["name"],
            &builtin["kind"],
            &builtin["builtin"],
            &builtin["enabled"],
            &builtin["min_severity"],
        ),
        (
            &json!(BUILTIN_SCREENS),
            &json!("Nocturne screens"),
            &json!("screen"),
            &json!(true),
            &json!(true),
            &json!("high"),
        )
    );
    // A siren for critical and an alarm for high, critical repeating every
    // minute ten times in all, speech off, a system notification while the
    // window is away (Decision 2).
    assert_eq!(
        builtin["screen"],
        json!({
            "sounds": {"critical": "siren", "high": "alarm", "medium": "double",
                       "low": "chime", "info": "none"},
            "resolved": "chime", "repeat_every_s": 60, "repeat_max": 10,
            "repeat_min_severity": "critical", "speak": false,
            "include_device": false, "include_title": false,
            "system_notification": "away", "quiet": null,
        })
    );
    // Nothing of it is a secret, and nothing stops it.
    assert_eq!(
        (
            &builtin["has_secret"],
            &builtin["own_network"],
            &builtin["email"],
            &builtin["refused"],
            &builtin["last_error"],
        ),
        (
            &json!(false),
            &json!(false),
            &Value::Null,
            &Value::Null,
            &Value::Null
        )
    );
    assert_eq!(vault(&harness, BUILTIN_SCREENS), None);
    assert!(
        audit_entries(&harness, "alert.rule.screens_added").is_empty(),
        "a fresh installation has no rule that names channels, so nothing was added to one"
    );

    let error = harness
        .app
        .rpc("notify.channels.delete", json!({"id": BUILTIN_SCREENS}))
        .await
        .expect_err("the built-in channel is not deleted");
    assert_eq!(error.code, "forbidden");
    assert_eq!(
        error.message,
        "`Nocturne screens` is the built-in screen channel and cannot be deleted; switch it off instead"
    );

    // It can be renamed and switched off; `builtin` is not a parameter.
    let edited = harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen",
                   "enabled": false, "builtin": false}),
        )
        .await;
    assert_eq!(
        (&edited["name"], &edited["enabled"], &edited["builtin"]),
        (&json!("NOC wall"), &json!(false), &json!(true))
    );
    let error = harness
        .app
        .rpc("notify.channels.delete", json!({"id": BUILTIN_SCREENS}))
        .await
        .expect_err("switched off is still not deleted");
    assert_eq!(error.code, "forbidden");
    assert!(
        error
            .message
            .starts_with("`NOC wall` is the built-in screen channel"),
        "{error}"
    );
    assert_eq!(channels(&harness).await.len(), 1);
    assert!(
        audit_entries(&harness, "notify.channel.delete").is_empty(),
        "a refused delete is no deletion"
    );
}

#[tokio::test]
async fn a_screen_channel_needs_no_url_and_takes_no_address_password_or_kind_change() {
    let (harness, _clock) = harness().await;

    // No URL, no password, no server: a name is all it needs.
    let wall = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "Wall", "kind": "screen", "own_network": false}),
        )
        .await;
    let wall_id = wall["id"].as_str().unwrap().to_string();
    assert_eq!(
        (&wall["kind"], &wall["has_secret"], &wall["builtin"]),
        (&json!("screen"), &json!(false), &json!(false))
    );
    assert_eq!(
        wall["min_severity"], "high",
        "a new screen channel starts with the alerts worth getting up for"
    );
    assert_eq!(wall["screen"]["sounds"]["critical"], "siren");
    assert_eq!(
        vault(&harness, &wall_id),
        None,
        "nothing of it is in the vault"
    );
    assert!(channel(&harness, &wall_id).await["refused"].is_null());

    // The other kinds start where they always have.
    let hook = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hook", "kind": "webhook", "url": "https://hooks.example.net/T0/verysecrettoken",
                   "screen": null}),
        )
        .await;
    let hook_id = hook["id"].as_str().unwrap().to_string();
    assert_eq!(hook["min_severity"], "info");
    assert!(hook["screen"].is_null());
    let mail = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "mail", "kind": "email",
                   "email": {"host": "127.0.0.1", "port": 2525, "starttls": "never", "username": "",
                             "from": "nocturne@example.net", "to": ["noc@example.net"]}}),
        )
        .await;
    let mail_id = mail["id"].as_str().unwrap().to_string();

    let before = channels(&harness).await;

    // Anything that would send it somewhere, even empty, is refused and
    // named.
    for (params, field) in [
        (json!({"name": "x", "kind": "screen", "url": ""}), "url"),
        (
            json!({"name": "x", "kind": "screen", "url": "https://hooks.example.net/x"}),
            "url",
        ),
        (
            json!({"id": wall_id, "name": "Wall", "kind": "screen", "url": "https://hooks.example.net/x"}),
            "url",
        ),
        (
            json!({"name": "x", "kind": "screen", "password": ""}),
            "password",
        ),
        (
            json!({"name": "x", "kind": "screen", "password": "hunter2"}),
            "password",
        ),
        (
            json!({"name": "x", "kind": "screen",
                   "email": {"host": "smtp.example.net", "from": "a@example.net", "to": ["b@example.net"]}}),
            "email",
        ),
        (
            json!({"name": "x", "kind": "screen", "own_network": true}),
            "own_network",
        ),
    ] {
        let (message, named) = refused(&harness, params.clone()).await;
        assert_eq!(named, json!(field), "{params}: {message}");
        assert_eq!(message, SENDS_NOTHING, "{params}");
    }

    // Sounds and quiet hours are a screen channel's alone.
    for params in [
        json!({"id": hook_id, "name": "hook", "kind": "webhook", "screen": {}}),
        json!({"name": "x", "kind": "slack", "url": "https://hooks.example.net/y", "screen": {}}),
        json!({"id": mail_id, "name": "mail", "kind": "email", "screen": {"speak": true},
               "email": {"host": "127.0.0.1", "port": 2525, "starttls": "never",
                         "from": "nocturne@example.net", "to": ["noc@example.net"]}}),
    ] {
        let (message, named) = refused(&harness, params.clone()).await;
        assert_eq!(named, json!("screen"), "{params}: {message}");
        assert_eq!(
            message,
            "only a screen channel has sounds, repeats and quiet hours"
        );
    }

    // No kind change into or out of a screen channel: a new one is made.
    for (params, other) in [
        (
            json!({"id": wall_id, "name": "Wall", "kind": "webhook",
                   "url": "https://hooks.example.net/z", "own_network": false}),
            "webhook",
        ),
        (
            json!({"id": hook_id, "name": "hook", "kind": "screen"}),
            "webhook",
        ),
        (
            json!({"id": mail_id, "name": "mail", "kind": "screen"}),
            "email",
        ),
        (
            json!({"id": BUILTIN_SCREENS, "name": "Nocturne screens", "kind": "slack",
                   "url": "https://hooks.example.net/z"}),
            "slack",
        ),
    ] {
        let (message, named) = refused(&harness, params.clone()).await;
        assert_eq!(named, json!("kind"), "{params}: {message}");
        assert_eq!(
            message,
            format!(
                "make a new channel: a screen channel and a `{other}` channel have nothing in common"
            )
        );
    }

    // None of it wrote anything: not a channel, not a secret.
    assert_eq!(channels(&harness).await, before);
    assert_eq!(vault(&harness, &wall_id), None);
    assert_eq!(
        vault(&harness, &hook_id).as_deref(),
        Some("https://hooks.example.net/T0/verysecrettoken")
    );
}

#[tokio::test]
async fn repeats_and_quiet_hours_out_of_range_are_refused_naming_the_field() {
    let (harness, _clock) = harness().await;
    let save = |screen: Value| {
        json!({"id": BUILTIN_SCREENS, "name": "Nocturne screens", "kind": "screen",
               "screen": screen})
    };
    let before = channel(&harness, BUILTIN_SCREENS).await;

    const REPEATS: &str = "repeat every 30 seconds to an hour, or not at all";
    const RINGS: &str = "a sound rings 1 to 100 times in all";
    const QUIET: &str =
        "quiet hours need a start and an end that differ, as HH:MM, and at least one day";
    let quiet = |from: &str, to: &str, days: Value| json!({"quiet": {"from": from, "to": to, "days": days}});
    for (screen, field, words) in [
        (json!({"repeat_every_s": 1}), "repeat_every_s", REPEATS),
        (json!({"repeat_every_s": 29}), "repeat_every_s", REPEATS),
        (json!({"repeat_every_s": 3601}), "repeat_every_s", REPEATS),
        (json!({"repeat_max": 0}), "repeat_max", RINGS),
        (json!({"repeat_max": 101}), "repeat_max", RINGS),
        (quiet("22:00", "22:00", json!(["fri"])), "quiet", QUIET),
        (quiet("24:00", "07:00", json!(["fri"])), "quiet", QUIET),
        (quiet("22:60", "07:00", json!(["fri"])), "quiet", QUIET),
        (quiet("7:00", "22:00", json!(["fri"])), "quiet", QUIET),
        (quiet("22:00", "07:00:00", json!(["fri"])), "quiet", QUIET),
        (quiet("22:00", "", json!(["fri"])), "quiet", QUIET),
        (quiet("22:00", "07:00", json!([])), "quiet", QUIET),
        (json!({"quiet": {}}), "quiet", QUIET),
    ] {
        let (message, named) = refused(&harness, save(screen.clone())).await;
        assert_eq!(named, json!(field), "{screen}: {message}");
        assert_eq!(message, words, "{screen}");
    }
    assert_eq!(
        channel(&harness, BUILTIN_SCREENS).await,
        before,
        "a refused save writes nothing"
    );

    // The edges are inside.
    for screen in [
        json!({"repeat_every_s": 0}),
        json!({"repeat_every_s": 30}),
        json!({"repeat_every_s": 3600}),
        json!({"repeat_max": 1}),
        json!({"repeat_max": 100}),
        quiet("00:00", "23:59", json!(["sun"])),
    ] {
        harness.rpc("notify.channels.save", save(screen)).await;
    }

    // Quiet days are stored in order, once each.
    let saved = harness
        .rpc(
            "notify.channels.save",
            save(json!({"speak": true, "repeat_max": 4,
                        "quiet": {"from": "22:00", "to": "07:00",
                                  "days": ["sun", "fri", "fri", "mon"], "keep": "critical"}})),
        )
        .await;
    assert_eq!(
        saved["screen"]["quiet"],
        json!({"from": "22:00", "to": "07:00", "days": ["mon", "fri", "sun"], "keep": "critical"})
    );

    // Left out, or null, `screen` keeps what is stored.
    for params in [
        json!({"id": BUILTIN_SCREENS, "name": "Wall", "kind": "screen"}),
        json!({"id": BUILTIN_SCREENS, "name": "Wall", "kind": "screen", "screen": null}),
    ] {
        let kept = harness.rpc("notify.channels.save", params).await;
        assert_eq!(kept["screen"], saved["screen"]);
    }
    // Given, it replaces what is stored whole: what it leaves out is the
    // default, not what was there.
    let replaced = harness
        .rpc("notify.channels.save", save(json!({"repeat_max": 7})))
        .await;
    assert_eq!(replaced["screen"]["repeat_max"], 7);
    assert_eq!(replaced["screen"]["speak"], false);
    assert!(replaced["screen"]["quiet"].is_null());
}

// ------------------------------------------------ which screens an alert reaches

#[tokio::test]
async fn an_announced_alert_names_the_screen_channels_its_notice_went_to_most_specific_first() {
    let (harness, _clock) = harness().await;
    // The built-in channel takes high and worse.
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "critical"})).await;
    let corridor = screen_channel(&harness, "corridor", json!({"min_severity": "critical"})).await;
    let desk = screen_channel(&harness, "night desk", json!({"min_severity": "high"})).await;
    let lobby = screen_channel(&harness, "Lobby", json!({"min_severity": "info"})).await;
    let off = screen_channel(
        &harness,
        "Aisle",
        json!({"min_severity": "info", "enabled": false}),
    )
    .await;
    // Two of one name, ignoring case: told apart by id.
    let mut twins = vec![
        screen_channel(&harness, "TWIN", json!({"min_severity": "medium"})).await,
        screen_channel(&harness, "twin", json!({"min_severity": "medium"})).await,
    ];
    twins.sort();

    let mut events = harness.app.subscribe();
    let alert = raise(&harness, "k1", "critical", json!({})).await;

    // The highest floor first; then by name ignoring case ("corridor" before
    // "Wall", "night desk" before "Nocturne screens"); then by id.
    let mut expected = vec![corridor, wall, desk, BUILTIN_SCREENS.to_string()];
    expected.extend(twins);
    expected.push(lobby);
    assert_eq!(screens(&alert), expected);
    assert!(
        !screens(&alert).contains(&off),
        "a channel switched off is not told"
    );

    // What the screens hear, and what anybody reads later, say the same.
    let announced: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter(|(topic, payload)| topic == "alerts.changed" && payload["notification"] == "firing")
        .map(|(_, payload)| payload["alert"].clone())
        .collect();
    assert_eq!(announced.len(), 1);
    assert_eq!(screens(&announced[0]), expected);
    assert_eq!(screens(&get(&harness, &alert).await), expected);
}

#[tokio::test]
async fn a_screen_channel_whose_floor_is_above_the_alert_is_not_among_its_screens() {
    let (harness, _clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "medium"})).await;

    let medium = raise(&harness, "k-medium", "medium", json!({})).await;
    assert_eq!(
        screens(&medium),
        [wall.as_str()],
        "the built-in channel starts at high"
    );
    let low = raise(&harness, "k-low", "low", json!({})).await;
    assert!(
        low["notified_at"].is_number(),
        "announced all the same: {low}"
    );
    assert!(screens(&low).is_empty(), "{low}");
    let high = raise(&harness, "k-high", "high", json!({})).await;
    assert_eq!(screens(&high), [BUILTIN_SCREENS.to_string(), wall]);
}

#[tokio::test]
async fn a_rule_that_names_only_a_webhook_reaches_no_screen() {
    let (harness, clock) = harness().await;
    let (hook, listener) = webhook(&harness, "hook").await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [hook]}),
        )
        .await;

    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let alert = open_about(&harness, &device).await;
    assert_eq!(alert["severity"], "critical");
    assert!(alert["notified_at"].is_number(), "{alert}");
    assert!(screens(&alert).is_empty(), "{alert}");
    assert_eq!(listener.events(1).await, ["firing"], "the webhook was told");
    assert!(channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_null());

    // The same rule naming no channel reaches every one, screens included.
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": []}),
        )
        .await;
    let other = a_device_that_goes_down(&harness, &clock, "10.0.0.2").await;
    assert_eq!(
        screens(&open_about(&harness, &other).await),
        [BUILTIN_SCREENS]
    );
}

#[tokio::test]
async fn an_alert_raised_with_its_own_list_reaches_only_the_screen_channels_on_it() {
    let (harness, _clock) = harness().await;
    let (hook, listener) = webhook(&harness, "hook").await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;

    // Naming channels means those and no others, for screens as for the
    // rest: the built-in channel takes every critical alert, and hears none
    // of these unless it is named.
    let only_hook = raise(&harness, "k1", "critical", json!({"notify": [hook]})).await;
    assert!(only_hook["notified_at"].is_number());
    assert!(screens(&only_hook).is_empty(), "{only_hook}");
    let only_wall = raise(&harness, "k2", "critical", json!({"notify": [wall]})).await;
    assert_eq!(screens(&only_wall), [wall.as_str()]);
    let named = raise(
        &harness,
        "k3",
        "critical",
        json!({"notify": [wall, hook, BUILTIN_SCREENS]}),
    )
    .await;
    assert_eq!(screens(&named), [BUILTIN_SCREENS.to_string(), wall.clone()]);
    // Left out: the usual routing, every screen channel that takes it.
    let usual = raise(&harness, "k4", "critical", json!({})).await;
    assert_eq!(screens(&usual), [BUILTIN_SCREENS.to_string(), wall]);

    assert_eq!(
        listener.events(3).await.len(),
        3,
        "the webhook heard the three that named it or nobody in particular"
    );
}

#[tokio::test]
async fn an_alert_raised_for_nobody_reaches_no_screen() {
    let (harness, clock) = harness().await;
    let mut events = harness.app.subscribe();
    let nobody = json!({"severity": "critical", "title": "Something", "dedup_key": "k1",
                        "notify": []});

    let raised = harness.rpc("alerts.raise", nobody.clone()).await;
    assert!(raised["notified_at"].is_null());
    assert!(screens(&raised).is_empty());
    // Not at the next sighting, nor at the scheduler's pass, nor at its end.
    clock.advance(MINUTES);
    let seen = harness.rpc("alerts.raise", nobody).await;
    assert_eq!(seen["count"], 2);
    assert!(
        crate::alerts::announce_owed(&harness.app, harness.now())
            .unwrap()
            .is_empty()
    );
    harness
        .rpc("alerts.clear", json!({"dedup_key": "k1"}))
        .await;
    let ended = get(&harness, &raised).await;
    assert_eq!(ended["state"], "resolved");
    assert!(screens(&ended).is_empty());

    assert!(channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_null());
    let marked: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter(|(topic, payload)| {
            topic == "monitor.status_changed" && payload["channel_id"] == BUILTIN_SCREENS
        })
        .map(|(_, payload)| payload)
        .collect();
    assert!(
        marked.is_empty(),
        "no screen channel was marked: {marked:?}"
    );
}

#[tokio::test]
async fn an_alert_held_back_by_a_maintenance_window_gets_its_screens_when_the_window_ends() {
    let (harness, clock) = harness().await;
    harness.only_rule("builtin.device_down").await;
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    let by_the_pass = raise(&harness, "k-pass", "critical", json!({})).await;
    let by_a_sighting = raise(&harness, "k-seen", "critical", json!({})).await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let the_rules = open_about(&harness, &device).await;
    for held in [&by_the_pass, &by_a_sighting, &the_rules] {
        assert_eq!(held["muted_by_maintenance"], true);
        assert!(held["notified_at"].is_null());
        assert!(
            screens(held).is_empty(),
            "nothing rings while the window holds the notice: {held}"
        );
    }
    // Made, and named by the rule, while the window is open: which screens
    // hear a notice is decided when it goes out, from the channels and the
    // rule as they are then.
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall]}),
        )
        .await;
    let everyone = [BUILTIN_SCREENS.to_string(), wall.clone()];

    clock.advance(61 * MINUTES);
    let mut events = harness.app.subscribe();
    // At a later sighting …
    let seen = raise(&harness, "k-seen", "critical", json!({})).await;
    assert_eq!(seen["notified_at"], json!(harness.now()));
    assert_eq!(screens(&seen), everyone);
    // … and at the scheduler's pass, for those nothing looks at again: one
    // raised for nobody in particular, and the rule's, which reaches the
    // rule's channels only.
    let mut paid: Vec<(String, Vec<String>)> =
        crate::alerts::announce_owed(&harness.app, harness.now())
            .unwrap()
            .into_iter()
            .map(|alert| (alert.dedup_key, alert.screens))
            .collect();
    paid.sort();
    let rules_key = the_rules["dedup_key"].as_str().unwrap().to_string();
    let mut expected = vec![
        ("k-pass".to_string(), everyone.to_vec()),
        (rules_key, vec![wall.clone()]),
    ];
    expected.sort();
    assert_eq!(paid, expected);
    assert_eq!(screens(&get(&harness, &by_the_pass).await), everyone);
    assert_eq!(screens(&get(&harness, &the_rules).await), [wall]);

    let announced = drain(&mut events)
        .into_iter()
        .filter(|(topic, payload)| topic == "alerts.changed" && payload["notification"] == "firing")
        .count();
    assert_eq!(announced, 3);
}

#[tokio::test]
async fn a_lab_alert_reaches_no_screen_until_notify_for_lab_is_on() {
    let (harness, _clock) = harness().await;
    let lab = harness
        .device(
            "LAB-R1",
            "",
            json!({"lab": {"lab_id": "lab1", "node": "R1"}}),
        )
        .await;
    let on_screens =
        || async { harness.rpc("alerts.summary", json!({})).await["on_screens"].clone() };

    let quiet = raise(&harness, "lab:1", "critical", json!({"device_id": lab})).await;
    assert_eq!(quiet["lab"], true);
    assert!(quiet["notified_at"].is_null());
    assert!(screens(&quiet).is_empty());
    // Naming the built-in channel is no way round it.
    let named = raise(
        &harness,
        "lab:2",
        "critical",
        json!({"device_id": lab, "notify": [BUILTIN_SCREENS]}),
    )
    .await;
    assert!(screens(&named).is_empty());
    assert!(
        crate::alerts::announce_owed(&harness.app, harness.now())
            .unwrap()
            .is_empty()
    );
    assert_eq!(on_screens().await, json!({"firing": 0, "worst": null}));

    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"notify_for_lab": true}}),
        )
        .await;
    let mut paid: Vec<(String, Vec<String>)> =
        crate::alerts::announce_owed(&harness.app, harness.now())
            .unwrap()
            .into_iter()
            .map(|alert| (alert.dedup_key, alert.screens))
            .collect();
    paid.sort();
    assert_eq!(
        paid,
        [
            ("lab:1".to_string(), vec![BUILTIN_SCREENS.to_string()]),
            ("lab:2".to_string(), vec![BUILTIN_SCREENS.to_string()])
        ]
    );
    let fresh = raise(&harness, "lab:3", "critical", json!({"device_id": lab})).await;
    assert_eq!(screens(&fresh), [BUILTIN_SCREENS]);
    assert_eq!(
        on_screens().await,
        json!({"firing": 3, "worst": "critical"})
    );
}

#[tokio::test]
async fn the_screens_of_an_announced_alert_do_not_follow_later_edits_of_its_rule_or_channel() {
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall, BUILTIN_SCREENS]}),
        )
        .await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let alert = open_about(&harness, &device).await;
    let heard = [BUILTIN_SCREENS.to_string(), wall.clone()];
    assert_eq!(screens(&alert), heard);

    // Everything that would choose differently now: the rule names nobody
    // in particular and is no longer critical, the wall takes only critical
    // alerts, the built-in channel is off, and a new channel takes all.
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [], "severity": "medium"}),
        )
        .await;
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": wall, "name": "Wall", "kind": "screen", "min_severity": "critical"}),
        )
        .await;
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "Nocturne screens", "kind": "screen",
                   "enabled": false}),
        )
        .await;
    let corridor = screen_channel(&harness, "Corridor", json!({"min_severity": "info"})).await;

    // Seen again, at the rule's new severity: who heard it stays.
    harness.poll_and_evaluate(&device).await;
    let seen = get(&harness, &alert).await;
    assert_eq!(seen["severity"], "medium");
    assert_eq!(seen["count"], 2);
    assert_eq!(screens(&seen), heard);

    // Its end reaches the screens that heard its beginning, and no other.
    clock.advance(MINUTES);
    harness.probe.up("10.0.0.1");
    harness.poll_and_evaluate(&device).await;
    let resolved = get(&harness, &alert).await;
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(screens(&resolved), heard);
    let resolved_at = json!(harness.now());
    assert_eq!(channel(&harness, &wall).await["last_sent_at"], resolved_at);
    assert_eq!(
        channel(&harness, BUILTIN_SCREENS).await["last_sent_at"],
        resolved_at
    );
    assert!(channel(&harness, &corridor).await["last_sent_at"].is_null());
}

#[tokio::test]
async fn an_alert_announced_before_this_version_rings_on_no_screen() {
    let (harness, clock) = harness().await;
    // As a database from before this version holds one: announced, and
    // with no `screens` at all.
    let now = harness.now();
    let mut body = serde_json::to_value(Alert {
        id: "old".into(),
        dedup_key: "k1".into(),
        rule_name: "raised by hand".into(),
        title: "Something".into(),
        severity: Severity::Critical,
        started_at: now - 600_000,
        last_seen_at: now - 60_000,
        count: 3,
        notified_at: Some(now - 600_000),
        ..Alert::default()
    })
    .unwrap();
    body.as_object_mut().unwrap().remove("screens");
    harness
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO monitor_alerts
                 (id, dedup_key, state, severity, device_id, started_at, last_seen_at, body)
                 VALUES ('old', 'k1', 'firing', 4, NULL, ?1, ?2, ?3)",
                rusqlite::params![now - 600_000, now - 60_000, body.to_string()],
            )
        })
        .unwrap();

    let old = harness.rpc("alerts.get", json!({"id": "old"})).await;
    assert_eq!(old["screens"], json!([]));
    assert_eq!(
        harness.rpc("alerts.summary", json!({})).await["on_screens"],
        json!({"firing": 0, "worst": null}),
        "an upgrade rings nothing that is already open"
    );

    // Seen again it is the alert that was announced then, and nothing new
    // rings for it; nor does its end.
    clock.advance(MINUTES);
    let seen = raise(&harness, "k1", "critical", json!({})).await;
    assert_eq!((&seen["id"], &seen["count"]), (&json!("old"), &json!(4)));
    assert!(screens(&seen).is_empty());
    let resolved = harness.rpc("alerts.resolve", json!({"id": "old"})).await;
    assert_eq!(resolved["state"], "resolved");
    assert!(screens(&resolved).is_empty());
    // The resolved notice goes to its audience, which takes in the built-in
    // channel; given time to arrive, it would have been marked by now.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_null());
}

// ------------------------------------------------------- sent, and tested

#[tokio::test]
async fn a_screen_channel_is_marked_sent_for_both_notices_without_a_delivery_or_a_retry() {
    let (harness, clock) = harness().await;
    let mut events = harness.app.subscribe();

    let raised = raise(&harness, "k1", "critical", json!({})).await;
    // Read straight from the store, before anything else could run: marked
    // in place, not left to a task.
    let stored: Channel = harness
        .app
        .store()
        .get(CHANNELS, BUILTIN_SCREENS)
        .unwrap()
        .unwrap();
    assert_eq!(stored.last_sent_at, Some(harness.now()));
    assert_eq!(stored.last_error, None);

    clock.advance(5 * MINUTES);
    harness
        .rpc("alerts.resolve", json!({"id": raised["id"]}))
        .await;
    let stored: Channel = harness
        .app
        .store()
        .get(CHANNELS, BUILTIN_SCREENS)
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.last_sent_at,
        Some(harness.now()),
        "the resolved notice too"
    );
    // Long enough for a delivery a task had been given to come back and
    // be recorded a second time.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let listed = channel(&harness, BUILTIN_SCREENS).await;
    assert!(listed["last_error"].is_null() && listed["refused"].is_null());
    let marks: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter(|(topic, payload)| {
            topic == "monitor.status_changed" && payload["channel_id"] == BUILTIN_SCREENS
        })
        .map(|(_, payload)| payload)
        .collect();
    let sent = json!({"what": "channel", "channel_id": BUILTIN_SCREENS, "ok": true});
    assert_eq!(marks, [sent.clone(), sent]);

    // Nothing was delivered, so nothing failed and nothing was retried: the
    // event log has nothing about the channel, and the vault nothing of it.
    let logged = harness
        .app
        .store()
        .log_query(&nocturne_app::store::LogQuery {
            stream: Some("event".into()),
            limit: Some(500),
            ..Default::default()
        })
        .unwrap();
    assert!(
        !logged
            .iter()
            .any(|entry| entry.message.contains("Nocturne screens")),
        "{logged:?}"
    );
    assert_eq!(vault(&harness, BUILTIN_SCREENS), None);
}

#[tokio::test]
async fn testing_a_screen_channel_publishes_one_test_event_and_is_audited() {
    let (harness, clock) = harness().await;
    let mut events = harness.app.subscribe();

    let answer = harness
        .rpc("notify.channels.test", json!({"id": BUILTIN_SCREENS}))
        .await;
    assert_eq!(answer, json!({"sent": true, "attempts": 1}));
    let published = drain(&mut events);
    let tested: Vec<&Value> = published
        .iter()
        .filter(|(topic, _)| topic == "notify.screen_tested")
        .map(|(_, payload)| payload)
        .collect();
    assert_eq!(
        tested,
        [&json!({"channel_id": BUILTIN_SCREENS, "name": "Nocturne screens"})]
    );
    assert!(
        published
            .iter()
            .any(|(topic, payload)| topic == "monitor.status_changed"
                && *payload
                    == json!({"what": "channel", "channel_id": BUILTIN_SCREENS, "ok": true})),
        "recorded as sent like any test: {published:?}"
    );
    assert!(
        !published.iter().any(|(topic, _)| topic == "alerts.changed"),
        "a test raises no alert"
    );
    assert_eq!(
        channel(&harness, BUILTIN_SCREENS).await["last_sent_at"],
        json!(harness.now())
    );
    let audited = audit_entries(&harness, "notify.channel.test");
    assert_eq!(audited.len(), 1);
    assert_eq!(
        audited[0].message,
        "Sent a test to every screen listening to `Nocturne screens`"
    );
    assert_eq!(
        audited[0].body,
        Some(json!({"id": BUILTIN_SCREENS, "ok": true, "refused": false}))
    );

    // Switched off, it is tested all the same, under the name it has now.
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen", "enabled": false}),
        )
        .await;
    clock.advance(MINUTES);
    drain(&mut events);
    let answer = harness
        .rpc("notify.channels.test", json!({"id": BUILTIN_SCREENS}))
        .await;
    assert_eq!(answer, json!({"sent": true, "attempts": 1}));
    let tested: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter(|(topic, _)| topic == "notify.screen_tested")
        .map(|(_, payload)| payload)
        .collect();
    assert_eq!(
        tested,
        [json!({"channel_id": BUILTIN_SCREENS, "name": "NOC wall"})]
    );
    assert_eq!(audit_entries(&harness, "notify.channel.test").len(), 2);
    assert!(
        harness
            .rpc("alerts.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
}

// ------------------------------------------------------------- the summary

#[tokio::test]
async fn the_summary_counts_firing_alerts_on_enabled_screen_channels_snoozed_or_not() {
    let (harness, _clock) = harness().await;
    let summary = || async { harness.rpc("alerts.summary", json!({})).await };
    assert_eq!(
        summary().await["on_screens"],
        json!({"firing": 0, "worst": null})
    );

    let critical = raise(&harness, "k-critical", "critical", json!({})).await;
    let high = raise(&harness, "k-high", "high", json!({})).await;
    let medium = raise(&harness, "k-medium", "medium", json!({})).await;
    let nobody = raise(&harness, "k-nobody", "critical", json!({"notify": []})).await;
    let acked = raise(&harness, "k-acked", "critical", json!({})).await;
    assert_eq!(screens(&critical), [BUILTIN_SCREENS]);
    assert_eq!(screens(&high), [BUILTIN_SCREENS]);
    assert!(screens(&medium).is_empty(), "below the built-in floor");
    assert!(screens(&nobody).is_empty());
    harness.rpc("alerts.ack", json!({"id": acked["id"]})).await;
    // A snooze silences; it does not answer.
    harness
        .rpc("alerts.snooze", json!({"id": high["id"], "minutes": 30}))
        .await;

    let answer = summary().await;
    assert_eq!(answer["open"], 5);
    assert_eq!(
        answer["on_screens"],
        json!({"firing": 2, "worst": "critical"})
    );

    // A channel that takes medium alerts rings for those announced since.
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    let later = raise(&harness, "k-later", "medium", json!({})).await;
    assert_eq!(screens(&later), [wall.as_str()]);
    assert_eq!(
        summary().await["on_screens"],
        json!({"firing": 3, "worst": "critical"})
    );

    // Switched off, the built-in channel's alerts leave the count at once.
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "Nocturne screens", "kind": "screen",
                   "enabled": false}),
        )
        .await;
    assert_eq!(
        summary().await["on_screens"],
        json!({"firing": 1, "worst": "medium"})
    );
    // Deleted, a channel rings nothing.
    harness
        .rpc("notify.channels.delete", json!({"id": wall}))
        .await;
    let answer = summary().await;
    assert_eq!(answer["on_screens"], json!({"firing": 0, "worst": null}));
    assert_eq!(
        answer["open"], 6,
        "the count is of what rings, not of what is open"
    );
}

// --------------------------------------------------- the first start of this version

#[tokio::test]
async fn the_first_start_adds_the_builtin_channel_to_rules_that_name_channels_once_and_audits_it() {
    let (harness, _clock) = harness().await;
    // A webhook nothing is sent to here: no alert is raised.
    let hook = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hook", "kind": "webhook", "url": "https://hooks.example.net/T0/x"}),
        )
        .await["id"]
        .clone();
    for (rule, notify) in [
        ("builtin.device_down", json!([hook])),
        ("builtin.uplink_down", json!([hook])),
        // From an earlier start that was cut short after this rule.
        ("builtin.cpu_high", json!([hook, BUILTIN_SCREENS])),
    ] {
        harness
            .rpc("alerts.rules.save", json!({"id": rule, "notify": notify}))
            .await;
    }
    // As a database from before this version: no built-in channel.
    harness
        .app
        .store()
        .delete(CHANNELS, BUILTIN_SCREENS)
        .unwrap();
    let mut events = harness.app.subscribe();

    crate::notify::ensure_builtin_screens(&harness.app).unwrap();

    let notify_of = |rules: &Value, id: &str| {
        rules
            .as_array()
            .unwrap()
            .iter()
            .find(|rule| rule["id"] == id)
            .unwrap_or_else(|| panic!("the rule `{id}`"))["notify"]
            .clone()
    };
    let rules = harness.rpc("alerts.rules.list", json!({})).await;
    assert_eq!(
        notify_of(&rules, "builtin.device_down"),
        json!([hook, BUILTIN_SCREENS])
    );
    assert_eq!(
        notify_of(&rules, "builtin.uplink_down"),
        json!([hook, BUILTIN_SCREENS])
    );
    assert_eq!(
        notify_of(&rules, "builtin.cpu_high"),
        json!([hook, BUILTIN_SCREENS]),
        "named already: once is enough"
    );
    assert_eq!(
        notify_of(&rules, "builtin.memory_high"),
        json!([]),
        "names no channel, so reaches every one already"
    );
    let builtin = channel(&harness, BUILTIN_SCREENS).await;
    assert_eq!(
        (&builtin["kind"], &builtin["builtin"], &builtin["enabled"]),
        (&json!("screen"), &json!(true), &json!(true))
    );

    let audited = audit_entries(&harness, "alert.rule.screens_added");
    assert_eq!(audited.len(), 1);
    assert_eq!(
        audited[0].message,
        "Added the built-in screen channel to 2 alert rules that name their own channels, so that the desktop keeps showing what it showed"
    );
    assert_eq!(
        audited[0].body,
        Some(json!({"rule_ids": ["builtin.device_down", "builtin.uplink_down"]}))
    );
    let changed: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter(|(topic, _)| topic == "monitor.status_changed")
        .map(|(_, payload)| payload)
        .collect();
    assert_eq!(
        changed,
        [
            json!({"what": "rules"}),
            json!({"what": "channel", "channel_id": BUILTIN_SCREENS})
        ],
        "the rules first, the channel last"
    );

    // Once: a person takes the channel off a rule, and the next start
    // leaves it off and writes nothing.
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [hook]}),
        )
        .await;
    crate::notify::ensure_builtin_screens(&harness.app).unwrap();
    let rules = harness.rpc("alerts.rules.list", json!({})).await;
    assert_eq!(notify_of(&rules, "builtin.device_down"), json!([hook]));
    assert_eq!(audit_entries(&harness, "alert.rule.screens_added").len(), 1);
}

#[tokio::test]
async fn a_start_that_finds_the_builtin_channel_changes_no_rule() {
    let (harness, _clock) = harness().await;
    let hook = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hook", "kind": "webhook", "url": "https://hooks.example.net/T0/x"}),
        )
        .await["id"]
        .clone();
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [hook]}),
        )
        .await;
    // What a person made of the channel since.
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen",
                   "enabled": false, "min_severity": "critical"}),
        )
        .await;
    let rules = harness.rpc("alerts.rules.list", json!({})).await;
    let builtin = channel(&harness, BUILTIN_SCREENS).await;
    let mut events = harness.app.subscribe();

    crate::notify::ensure_builtin_screens(&harness.app).unwrap();

    assert_eq!(harness.rpc("alerts.rules.list", json!({})).await, rules);
    assert_eq!(channel(&harness, BUILTIN_SCREENS).await, builtin);
    assert!(audit_entries(&harness, "alert.rule.screens_added").is_empty());
    assert!(
        drain(&mut events).is_empty(),
        "nothing changed, nothing to say"
    );
}

#[tokio::test]
async fn deleting_a_screen_channel_leaves_the_alerts_that_rang_on_it_as_they_were() {
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    let alert = raise(&harness, "k1", "critical", json!({})).await;
    let heard = [BUILTIN_SCREENS.to_string(), wall.clone()];
    assert_eq!(screens(&alert), heard);

    harness
        .rpc("notify.channels.delete", json!({"id": wall}))
        .await;
    assert_eq!(screens(&get(&harness, &alert).await), heard);
    let mut events = harness.app.subscribe();

    // Its end skips what is gone and marks what is not.
    clock.advance(MINUTES);
    let resolved = harness
        .rpc("alerts.resolve", json!({"id": alert["id"]}))
        .await;
    assert_eq!(screens(&resolved), heard);
    assert!(
        harness
            .app
            .store()
            .get::<Channel>(CHANNELS, &wall)
            .unwrap()
            .is_none(),
        "a deleted channel is not written back by its mark"
    );
    let marked: Vec<Value> = drain(&mut events)
        .into_iter()
        .filter(|(topic, _)| topic == "monitor.status_changed")
        .map(|(_, payload)| payload["channel_id"].clone())
        .collect();
    assert_eq!(marked, [json!(BUILTIN_SCREENS)]);
    assert_eq!(
        channel(&harness, BUILTIN_SCREENS).await["last_sent_at"],
        json!(harness.now())
    );
}

// ------------------------------------------- whose channels a raise announces to

#[tokio::test]
async fn a_raise_that_announces_a_rules_alert_tells_the_rules_channels_and_no_others() {
    // The rule's alert is held back by a window; once the window is over, a
    // feature raising under its key about its device is the look that
    // announces it. That raise names no rule, and may not change who the
    // rule's alert is told to: the rule's channels decide, as they do at
    // the scheduler's pass.
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall]}),
        )
        .await;
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let held = open_about(&harness, &device).await;
    assert!(held["notified_at"].is_null(), "{held}");

    clock.advance(60 * MINUTES);
    let seen = harness
        .rpc(
            "alerts.raise",
            json!({"device_id": device, "severity": "critical", "title": "Device down",
                   "dedup_key": held["dedup_key"]}),
        )
        .await;
    assert_eq!(seen["id"], held["id"]);
    assert_eq!(seen["notified_at"], json!(harness.now()));
    assert_eq!(
        screens(&seen),
        [wall],
        "the rule names the wall alone; the built-in channel is not told"
    );
    assert!(channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_null());
}

// ------------------------------------------- nothing waits for itself

/// Every way a notice goes out or an alert ends, on one harness: what each
/// notice reached, and what `alerts.summary` counts afterwards.
async fn every_path_that_chooses_or_marks_screens() -> Value {
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall]}),
        )
        .await;

    let at_once = raise(&harness, "k-at-once", "critical", json!({})).await;
    // Held back by a window, then paid by a later sighting, by a raise under
    // a rule's key, and by the scheduler's pass — which pays a rule's alert
    // and one raised by hand. Both a rule's alerts read that rule's channels.
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    raise(&harness, "k-seen", "critical", json!({})).await;
    raise(&harness, "k-pass", "critical", json!({})).await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let the_rules = open_about(&harness, &device).await;
    let quiet_device = a_device_that_goes_down(&harness, &clock, "10.0.0.2").await;
    let the_pass_pays = open_about(&harness, &quiet_device).await;
    clock.advance(61 * MINUTES);
    let seen = raise(&harness, "k-seen", "critical", json!({})).await;
    let rule_seen = harness
        .rpc(
            "alerts.raise",
            json!({"device_id": device, "severity": "critical", "title": "Device down",
                   "dedup_key": the_rules["dedup_key"]}),
        )
        .await;
    let mut paid: Vec<Value> = crate::alerts::announce_owed(&harness.app, harness.now())
        .expect("the scheduler's pass")
        .into_iter()
        .map(|alert| {
            let key = if alert.id == the_pass_pays["id"] {
                "the rule's".to_string()
            } else {
                alert.dedup_key
            };
            json!({"key": key, "screens": alert.screens})
        })
        .collect();
    paid.sort_by_key(|paid| paid["key"].to_string());
    // Ended by hand, cleared, and by the rule: each marks the screens that
    // heard it.
    harness
        .rpc("alerts.resolve", json!({"id": at_once["id"]}))
        .await;
    harness
        .rpc("alerts.clear", json!({"dedup_key": "k-seen"}))
        .await;
    clock.advance(MINUTES);
    harness.probe.up("10.0.0.1");
    harness.poll_and_evaluate(&device).await;
    let ended = get(&harness, &the_rules).await;

    json!({
        "wall": wall,
        "at_once": screens(&at_once),
        "seen": screens(&seen),
        "rule_seen": screens(&rule_seen),
        "paid": paid,
        "rule_ended": ended["state"],
        "wall_last_sent_at": channel(&harness, &wall).await["last_sent_at"],
        "now": harness.now(),
        "on_screens": harness.rpc("alerts.summary", json!({})).await["on_screens"],
    })
}

/// An alert's screens are chosen from channels and rules that live in the
/// same store as the alert, behind its one connection and a lock that is not
/// re-entrant. Read from inside the transaction that announces the alert,
/// they would not fail: the read would wait for the transaction and the
/// transaction for the read, for ever, and a test waiting with them would
/// hang rather than fail. So the paths run on a thread of their own, and this
/// test gives up on them after a minute — on a busy machine they take a few
/// seconds — and says why.
#[test]
fn every_notice_reads_its_channels_before_the_alert_transaction_and_never_waits_for_itself() {
    let (finished, outcome) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let _ = finished.send(runtime.block_on(every_path_that_chooses_or_marks_screens()));
    });
    let reached = match outcome.recv_timeout(Duration::from_secs(60)) {
        Ok(reached) => reached,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!(
            "announcing, paying and ending alerts did not finish in a minute: a read of the store \
             inside an alert's transaction waits for that transaction"
        ),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            panic!("the paths stopped before the end: the panic above says where")
        }
    };

    let wall = reached["wall"].clone();
    let everyone = json!([BUILTIN_SCREENS, wall]);
    assert_eq!(reached["at_once"], everyone, "{reached}");
    assert_eq!(reached["seen"], everyone, "{reached}");
    assert_eq!(
        reached["rule_seen"],
        json!([wall]),
        "the rule's own channels: {reached}"
    );
    assert_eq!(
        reached["paid"],
        json!([
            {"key": "k-pass", "screens": everyone},
            {"key": "the rule's", "screens": [wall]},
        ]),
        "{reached}"
    );
    assert_eq!(reached["rule_ended"], "resolved", "{reached}");
    assert_eq!(
        reached["wall_last_sent_at"], reached["now"],
        "the rule's end marked the wall: {reached}"
    );
    assert_eq!(
        reached["on_screens"],
        json!({"firing": 2, "worst": "critical"}),
        "what the pass paid still rings: {reached}"
    );
}

// ------------------------------------------------------- a real restart

/// An application on `dir`, started as the desktop and the server start one —
/// the core's modules, then this feature's starters — with fake probes and
/// no scheduler, so that a second start on the same directory is a restart.
fn start_at(dir: &std::path::Path) -> nocturne_app::App {
    let mut builder = nocturne_app::AppBuilder::new(nocturne_app::AppConfig::at(dir))
        .expect("an application on disk");
    nocturne_app::init(&mut builder);
    crate::init(&mut builder);
    builder.state(crate::state::MonitorState::fake(
        Arc::new(ManualClock::new(crate::testing::epoch())),
        Arc::new(crate::testing::FakeProbe::default()),
        Arc::new(crate::testing::FakeSnmp::default()),
    ));
    builder.build()
}

async fn stop(app: nocturne_app::App) {
    app.shutdown();
    drop(app);
    // Shutting down is asynchronous: the background tasks let go of the data
    // directory on their next turn, and the next start waits for it on a
    // blocking sleep that would keep them from having one.
    tokio::time::sleep(Duration::from_millis(100)).await;
}

async fn call(app: &nocturne_app::App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err}"))
}

/// The channels marked built in, as `notify.channels.list` answers them.
async fn builtin_channels(app: &nocturne_app::App) -> Vec<Value> {
    call(app, "notify.channels.list", json!({}))
        .await
        .as_array()
        .expect("a list")
        .iter()
        .filter(|channel| channel["builtin"] == true)
        .cloned()
        .collect()
}

async fn rule_channels(app: &nocturne_app::App, rule: &str) -> Value {
    call(app, "alerts.rules.list", json!({}))
        .await
        .as_array()
        .expect("a list")
        .iter()
        .find(|listed| listed["id"] == rule)
        .unwrap_or_else(|| panic!("the rule `{rule}`"))["notify"]
        .clone()
}

#[tokio::test]
async fn restarting_never_adds_the_builtin_channel_twice_nor_joins_a_rule_to_it_again() {
    let directory = tempfile::tempdir().unwrap();

    // A fresh installation gets the channel, and names no rule to join.
    let app = start_at(directory.path());
    assert_eq!(builtin_channels(&app).await.len(), 1);
    assert!(audited(&app, "alert.rule.screens_added").is_empty());
    // Made into a database from before this version: rules that name a
    // webhook, and no built-in channel.
    let hook = call(
        &app,
        "notify.channels.save",
        json!({"name": "hook", "kind": "webhook", "url": "https://hooks.example.net/T0/x"}),
    )
    .await["id"]
        .clone();
    for rule in ["builtin.device_down", "builtin.uplink_down"] {
        call(
            &app,
            "alerts.rules.save",
            json!({"id": rule, "notify": [hook]}),
        )
        .await;
    }
    app.store().delete(CHANNELS, BUILTIN_SCREENS).unwrap();
    stop(app).await;

    // The first start of this version joins it to both, audited once.
    let app = start_at(directory.path());
    let joined = json!([hook, BUILTIN_SCREENS]);
    assert_eq!(rule_channels(&app, "builtin.device_down").await, joined);
    assert_eq!(rule_channels(&app, "builtin.uplink_down").await, joined);
    assert_eq!(audited(&app, "alert.rule.screens_added").len(), 1);
    // What a person makes of it since: renamed, switched off, kept for
    // critical alerts, and taken off one rule.
    call(
        &app,
        "notify.channels.save",
        json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen",
               "enabled": false, "min_severity": "critical"}),
    )
    .await;
    call(
        &app,
        "alerts.rules.save",
        json!({"id": "builtin.device_down", "notify": [hook]}),
    )
    .await;
    stop(app).await;

    // Every later start finds it as the person left it, and changes nothing.
    for _ in 0..2 {
        let app = start_at(directory.path());
        let builtin = builtin_channels(&app).await;
        assert_eq!(builtin.len(), 1, "{builtin:?}");
        assert_eq!(
            (
                &builtin[0]["id"],
                &builtin[0]["name"],
                &builtin[0]["enabled"],
                &builtin[0]["min_severity"]
            ),
            (
                &json!(BUILTIN_SCREENS),
                &json!("NOC wall"),
                &json!(false),
                &json!("critical")
            )
        );
        assert_eq!(
            rule_channels(&app, "builtin.device_down").await,
            json!([hook])
        );
        assert_eq!(rule_channels(&app, "builtin.uplink_down").await, joined);
        assert_eq!(audited(&app, "alert.rule.screens_added").len(), 1);
        let error = app
            .rpc("notify.channels.delete", json!({"id": BUILTIN_SCREENS}))
            .await
            .expect_err("the built-in channel is not deleted");
        assert_eq!(error.code, "forbidden");
        stop(app).await;
    }
}
