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

use nocturne_app::inventory::{self, DeviceFilter};
use serde_json::{Value, json};

use super::listeners;
use super::notifications::{MINUTES, listen, window};
use crate::db::{
    channel_secret_id,
    collections::{CHANNELS, SCREENS},
};
use crate::model::{Alert, Channel, Severity};
use crate::notify::BUILTIN_SCREENS;
use crate::state::MonitorState;
use crate::testing::{Harness, HostState, ManualClock};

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

/// The next `count` alerts that end, as `alerts.changed` tells it. The event
/// task ends them, so they are waited for, with a deadline.
async fn ends(
    events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>,
    count: usize,
) -> Vec<Value> {
    let mut ended = Vec::new();
    while ended.len() < count {
        let event = tokio::time::timeout(Duration::from_secs(20), events.recv())
            .await
            .unwrap_or_else(|_| panic!("{count} alerts end, not only {ended:?}"))
            .expect("the bus");
        if event.topic == "alerts.changed" && event.payload["alert"]["state"] == "resolved" {
            ended.push(event.payload);
        }
    }
    ended
}

/// Count every device as polled just now. The clock stands still, so the
/// scheduler polls none of them after this: an evaluation closes what nothing
/// watches any more as well, and nobody would notice that what a test is
/// about had not.
fn no_poll_is_due(harness: &Harness) {
    let state = harness.app.state::<MonitorState>();
    let now = state.monotonic();
    for row in inventory::list(&harness.app, &DeviceFilter::default()).expect("the inventory") {
        state.device(&row.device.id, |runtime| runtime.last_poll_mono = Some(now));
    }
}

/// Start the scheduler's tasks, and come back once the look at everything
/// that a start begins with is over. It finds whatever a test changes before
/// then, and nobody would notice that the event about the change went
/// unheard.
///
/// The last thing it does is to say that checks stopped counting, if it came
/// across a device nobody monitors; so one is put there.
async fn start(harness: &Harness) {
    let unmonitored = harness
        .device("OFF", "10.0.0.99", json!({"monitor": {"enabled": false}}))
        .await;
    raise(
        harness,
        "off",
        "info",
        json!({"device_id": unmonitored, "notify": []}),
    )
    .await;
    no_poll_is_due(harness);
    let mut events = harness.app.subscribe();
    crate::scheduler::spawn(&harness.app);
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), events.recv())
            .await
            .expect("a start looks at everything something is open about")
            .expect("the bus");
        if event.topic == "monitor.status_changed" && event.payload["what"] == "checks" {
            return;
        }
    }
}

/// Wait until no alert about a device is on record any more.
async fn nothing_on_record_about(harness: &Harness, device: &str) {
    let deadline = listeners::soon();
    while harness
        .all_alerts()
        .iter()
        .any(|alert| alert.device_id.as_deref() == Some(device))
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the alerts of the deleted device are still on record: {:?}",
            harness.all_alerts()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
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

/// A device that is up, with an hourly check of a service behind it that is
/// not: run once, and seen by the service-down rule if that is on.
async fn a_service_that_is_down(harness: &Harness, address: &str) -> String {
    let device = harness
        .device(&format!("SW-{address}"), address, json!({}))
        .await;
    harness.probe.down("10.0.0.80");
    let check = harness
        .check_on(
            &device,
            "web",
            json!({"kind": "icmp"}),
            json!({"host": "10.0.0.80", "interval_s": 3_600}),
        )
        .await;
    harness.run_check(&check).await;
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
    let (harness, clock) = harness().await;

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
    clock.advance(5 * MINUTES);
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
    assert_eq!(
        (&edited["created_at"], &edited["updated_at"]),
        (&builtin["created_at"], &json!(harness.now())),
        "an edit is not a new channel"
    );
    // "Why did nothing ring last night" is answered by the audit trail.
    let saves = audit_entries(&harness, "notify.channel.save");
    assert_eq!(saves.len(), 1);
    assert_eq!(
        saves[0].message,
        "Saved the notification channel `NOC wall`"
    );
    assert_eq!(
        saves[0].body,
        Some(
            json!({"id": BUILTIN_SCREENS, "kind": "screen", "enabled": false,
                   "min_severity": "high", "own_network": false, "screen": edited["screen"]})
        )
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
async fn an_edit_of_a_screen_channel_keeps_what_it_does_not_mention() {
    // Renaming the channel somebody switched off for the night must not have
    // it ring again, nor ring for less or for more than it was set to.
    let (harness, _clock) = harness().await;
    let wall = screen_channel(
        &harness,
        "Wall",
        json!({"enabled": false, "min_severity": "low",
               "screen": {"repeat_every_s": 300, "speak": true}}),
    )
    .await;
    let mut expected = channel(&harness, &wall).await;
    assert_eq!(
        (&expected["enabled"], &expected["min_severity"]),
        (&json!(false), &json!("low"))
    );
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": wall, "name": "Wall, left", "kind": "screen"}),
        )
        .await;
    let renamed = channel(&harness, &wall).await;
    expected["name"] = json!("Wall, left");
    expected["updated_at"] = renamed["updated_at"].clone();
    assert_eq!(renamed, expected);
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
    // Below the built-in channel's floor for now. It gets worse meanwhile, and
    // what counts is how bad it is when the notice goes out.
    let by_a_sighting = raise(&harness, "k-seen", "medium", json!({})).await;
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
    // As a database from before this version holds them, with no `screens` at
    // all: one that was announced, and one a snooze was still holding back.
    let now = harness.now();
    let store = |id: &str, key: &str, notified_at: Option<i64>, snoozed_until: Option<i64>| {
        let mut body = serde_json::to_value(Alert {
            id: id.into(),
            dedup_key: key.into(),
            rule_name: "raised by hand".into(),
            title: "Something".into(),
            severity: Severity::Critical,
            started_at: now - 600_000,
            last_seen_at: now - 60_000,
            count: 3,
            notified_at,
            snoozed_until,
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
                     VALUES (?1, ?2, 'firing', 4, NULL, ?3, ?4, ?5)",
                    rusqlite::params![id, key, now - 600_000, now - 60_000, body.to_string()],
                )
            })
            .unwrap();
    };
    store("old", "k1", Some(now - 600_000), None);
    store("held", "k2", None, Some(now + 30_000));

    let old = harness.rpc("alerts.get", json!({"id": "old"})).await;
    assert_eq!(old["screens"], json!([]));
    assert!(
        crate::alerts::announce_owed(&harness.app, now)
            .unwrap()
            .is_empty()
    );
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

    // Nobody had been told of the other, so it is news now, on the screens
    // as everywhere.
    let paid = crate::alerts::announce_owed(&harness.app, harness.now()).unwrap();
    assert_eq!(paid.len(), 1);
    assert_eq!(
        (&*paid[0].id, &*paid[0].screens),
        ("held", &[BUILTIN_SCREENS.to_string()][..])
    );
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
        .get(SCREENS, BUILTIN_SCREENS)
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
        .get(SCREENS, BUILTIN_SCREENS)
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
async fn a_screen_channel_sends_nothing_even_with_a_url_in_the_vault_under_its_id() {
    // No method can put one there. But "everything that is not e-mail" is how
    // the kinds were told apart before there were screens, and a place that
    // still did it that way would find a URL here, and post the alert to it.
    let (harness, clock) = harness().await;
    let listener = listen(vec![]).await;
    let key = channel_secret_id(BUILTIN_SCREENS);
    harness.app.vault().put(&key, &listener.url).unwrap();
    let mut events = harness.app.subscribe();

    let raised = raise(&harness, "k1", "critical", json!({})).await;
    assert_eq!(screens(&raised), [BUILTIN_SCREENS]);
    clock.advance(MINUTES);
    harness
        .rpc("alerts.resolve", json!({"id": raised["id"]}))
        .await;
    harness
        .rpc("notify.channels.test", json!({"id": BUILTIN_SCREENS}))
        .await;
    let stored: Channel = harness
        .app
        .store()
        .get(SCREENS, BUILTIN_SCREENS)
        .unwrap()
        .unwrap();
    crate::notify::deliver(
        &harness.app,
        &stored,
        &crate::notify::test_alert(harness.now()),
        crate::notify::Stage::Firing,
    )
    .await
    .expect("there is nothing to fail at");
    assert!(listener.events_after_a_pause().await.is_empty());

    // Nor is the URL looked at: a webhook with this one would be listed as
    // refused, for being http:// and not marked as on the person's network.
    let listed = channel(&harness, BUILTIN_SCREENS).await;
    assert!(listed["refused"].is_null() && listed["last_error"].is_null());
    let saved = harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen"}),
        )
        .await;
    assert_eq!(saved["has_secret"], false);
    assert_eq!(vault(&harness, BUILTIN_SCREENS), Some(listener.url.clone()));
    // What was published, the audit entries among it, says nothing of it.
    let published = drain(&mut events);
    assert!(published.iter().any(|(topic, _)| topic == "audit.appended"));
    for (topic, payload) in published {
        assert!(
            !payload.to_string().contains(&listener.url),
            "{topic}: {payload}"
        );
    }
}

#[tokio::test]
async fn acknowledging_silences_every_screen_and_the_end_still_reaches_those_that_rang() {
    let (harness, clock) = harness().await;
    let raised = raise(&harness, "k1", "critical", json!({})).await;
    assert_eq!(screens(&raised), [BUILTIN_SCREENS]);
    let rang_at = json!(harness.now());
    let mut events = harness.app.subscribe();
    let changes = |events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>| {
        drain(events)
            .into_iter()
            .filter(|(topic, _)| topic == "alerts.changed")
            .map(|(_, payload)| {
                json!([
                    payload["alert"]["state"],
                    payload["notification"],
                    payload["alert"]["screens"]
                ])
            })
            .collect::<Vec<Value>>()
    };

    // What every screen stops on: the alert as it is now, and no notice.
    clock.advance(MINUTES);
    let acked = harness
        .rpc(
            "alerts.ack",
            json!({"id": raised["id"], "note": "on my way"}),
        )
        .await;
    assert_eq!(screens(&acked), [BUILTIN_SCREENS]);
    assert_eq!(
        changes(&mut events),
        [json!(["acknowledged", null, [BUILTIN_SCREENS]])]
    );
    assert_eq!(
        harness.rpc("alerts.summary", json!({})).await["on_screens"],
        json!({"firing": 0, "worst": null})
    );
    assert_eq!(
        channel(&harness, BUILTIN_SCREENS).await["last_sent_at"],
        rang_at,
        "an acknowledgement is not a notice"
    );

    clock.advance(MINUTES);
    harness
        .rpc("alerts.resolve", json!({"id": raised["id"]}))
        .await;
    assert_eq!(
        changes(&mut events),
        [json!(["resolved", "resolved", [BUILTIN_SCREENS]])]
    );
    assert_eq!(
        channel(&harness, BUILTIN_SCREENS).await["last_sent_at"],
        json!(harness.now())
    );

    // Taken on while a window was holding it back, it never rings: not when
    // the window ends, and not at its own end.
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    let held = raise(&harness, "k2", "critical", json!({})).await;
    harness.rpc("alerts.ack", json!({"id": held["id"]})).await;
    clock.advance(61 * MINUTES);
    raise(&harness, "k2", "critical", json!({})).await;
    assert!(
        crate::alerts::announce_owed(&harness.app, harness.now())
            .unwrap()
            .is_empty()
    );
    harness
        .rpc("alerts.resolve", json!({"id": held["id"]}))
        .await;
    assert!(screens(&get(&harness, &held).await).is_empty());
    assert!(
        changes(&mut events)
            .iter()
            .all(|change| change[1].is_null() && change[2] == json!([])),
        "nobody was told of it"
    );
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

#[tokio::test]
async fn deleting_a_device_ends_what_was_ringing_about_it_for_everybody_who_was_told() {
    // A switch is taken out: it goes down, the siren starts, and whoever is
    // at it deletes the device. The alert goes with the device; without a
    // word, every screen would ring on about a row that is no longer there
    // to acknowledge, and the chat keep an incident that never ends.
    let (harness, clock) = harness().await;
    let (hook, hears) = webhook(&harness, "hook").await;
    // Not a channel of the rule's, so nothing of its alert is for it.
    let (_, somebody_else_hears) = webhook(&harness, "somebody else").await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [hook, BUILTIN_SCREENS]}),
        )
        .await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let the_rules = open_about(&harness, &device).await;
    let another_features = raise(
        &harness,
        "logs:r1:SW1:Gi0/3",
        "critical",
        json!({"device_id": device}),
    )
    .await;
    // Acknowledged, so nobody is rung by it any more, and still open.
    harness
        .rpc("alerts.ack", json!({"id": another_features["id"]}))
        .await;
    // Never announced, so its end is no news either.
    let nobodys = raise(
        &harness,
        "k-nobody",
        "critical",
        json!({"device_id": device, "notify": []}),
    )
    .await;
    let elsewhere = raise(&harness, "k-elsewhere", "critical", json!({})).await;
    // Another device, deleted in the same go.
    let second = harness.device("SW2", "10.0.0.2", json!({})).await;
    let the_seconds = raise(
        &harness,
        "k-second",
        "critical",
        json!({"device_id": second, "notify": [BUILTIN_SCREENS]}),
    )
    .await;
    assert_eq!(hears.events(3).await, ["firing"; 3]);
    start(&harness).await;
    let mut events = harness.app.subscribe();

    harness
        .rpc("devices.delete", json!({"ids": [device, second]}))
        .await;
    let ended = ends(&mut events, 4).await;
    for end in &ended {
        assert_eq!(end["alert"]["resolved_at"], json!(harness.now()));
        assert_eq!(
            end["alert"]["detail"],
            "The device was deleted, so this is no longer being watched."
        );
    }
    let of = |alert: &Value| {
        ended
            .iter()
            .find(|end| end["alert"]["id"] == alert["id"])
            .map(|end| (end["notification"].clone(), end["alert"]["screens"].clone()))
            .unwrap_or_else(|| panic!("{alert} ends: {ended:?}"))
    };
    let told = (json!("resolved"), json!([BUILTIN_SCREENS]));
    assert_eq!(of(&the_rules), told);
    assert_eq!(of(&another_features), told);
    assert_eq!(of(&the_seconds), told);
    assert_eq!(of(&nobodys), (Value::Null, json!([])));
    assert_eq!(
        hears.events(5).await,
        ["firing", "firing", "firing", "resolved", "resolved"]
    );
    assert_eq!(somebody_else_hears.events(3).await.len(), 3);
    assert_eq!(
        somebody_else_hears.events_after_a_pause().await,
        ["firing", "firing", "resolved"],
        "the end of the rule's alert is no news to who never heard of it"
    );

    // And then they are gone, with the device; what is about something else
    // rings on.
    nothing_on_record_about(&harness, &device).await;
    nothing_on_record_about(&harness, &second).await;
    assert_eq!(get(&harness, &elsewhere).await["state"], "firing");
    assert_eq!(
        harness.rpc("alerts.summary", json!({})).await["on_screens"],
        json!({"firing": 1, "worst": "critical"})
    );
    harness.app.shutdown();
}

#[tokio::test]
async fn switching_a_rule_off_ends_what_rings_because_of_it_for_everybody_who_was_told() {
    // Two switches are down, the siren goes, and whoever wants it quiet
    // switches the rule off. Nothing looks at its alerts after that: left
    // open, they would ring on every screen until somebody had found and
    // closed each of them.
    let (harness, clock) = harness().await;
    let (hook, hears) = webhook(&harness, "hook").await;
    // Not a channel of the rule's, so nothing of its alerts is for it.
    let (_, somebody_else_hears) = webhook(&harness, "somebody else").await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [hook, BUILTIN_SCREENS]}),
        )
        .await;
    let mut devices = Vec::new();
    let mut of_the_rule = Vec::new();
    for address in ["10.0.0.1", "10.0.0.2"] {
        let device = a_device_that_goes_down(&harness, &clock, address).await;
        of_the_rule.push(open_about(&harness, &device).await["id"].clone());
        devices.push(device);
    }
    // What a log rule found on one of them is not the rule's to end.
    let another_features = raise(
        &harness,
        "logs:r1:SW1:Gi0/3",
        "critical",
        json!({"device_id": devices[0]}),
    )
    .await;
    assert_eq!(hears.events(3).await, ["firing"; 3]);
    assert_eq!(
        harness.rpc("alerts.summary", json!({})).await["on_screens"],
        json!({"firing": 3, "worst": "critical"})
    );
    start(&harness).await;
    let mut events = harness.app.subscribe();

    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "enabled": false}),
        )
        .await;

    let mut ended = ends(&mut events, 2).await;
    ended.sort_by_key(|end| of_the_rule.iter().position(|id| *id == end["alert"]["id"]));
    for (end, id) in ended.iter().zip(&of_the_rule) {
        assert_eq!(end["alert"]["id"], *id);
        assert_eq!(
            end["alert"]["detail"],
            "The alert rule was switched off, so this is no longer being watched."
        );
        assert_eq!(end["notification"], "resolved");
        assert_eq!(end["alert"]["screens"], json!([BUILTIN_SCREENS]));
    }
    assert_eq!(
        hears.events(5).await,
        ["firing", "firing", "firing", "resolved", "resolved"]
    );
    assert_eq!(
        somebody_else_hears.events_after_a_pause().await,
        ["firing"],
        "the end of the rule's alerts is no news to who never heard of them"
    );
    assert_eq!(get(&harness, &another_features).await["state"], "firing");
    assert_eq!(
        harness.rpc("alerts.summary", json!({})).await["on_screens"],
        json!({"firing": 1, "worst": "critical"})
    );
    harness.app.shutdown();
}

#[tokio::test]
async fn deleting_a_rule_ends_what_rings_because_of_it_for_whoever_the_rule_told() {
    // Who that is was written in the rule, and the rule is gone by the time
    // its alert ends. Here that is not before the next start: until then
    // this application runs without its scheduler.
    let (harness, clock) = harness().await;
    let (hook, hears) = webhook(&harness, "hook").await;
    let (_, somebody_else_hears) = webhook(&harness, "somebody else").await;
    harness.silence_rules().await;
    // One that names its channels, and one that names none and so tells all.
    let mut rules = Vec::new();
    for (name, notify) in [
        ("Mine", json!([hook, BUILTIN_SCREENS])),
        ("Everybody's", json!([])),
    ] {
        rules.push(
            harness
                .rpc(
                    "alerts.rules.save",
                    json!({"name": name, "condition": {"type": "device_down"},
                           "severity": "critical", "notify": notify}),
                )
                .await,
        );
    }
    a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    // Somebody is looking after the second one already. What is open about it
    // is open all the same, and its end is news to the same people.
    let looked_after = a_device_that_goes_down(&harness, &clock, "10.0.0.2").await;
    for alert in harness.open_alerts() {
        if alert.device_id.as_ref() == Some(&looked_after) {
            harness.rpc("alerts.ack", json!({"id": alert.id})).await;
        }
    }
    assert_eq!(hears.events(4).await, ["firing"; 4]);
    assert_eq!(somebody_else_hears.events(2).await, ["firing", "firing"]);

    for rule in &rules {
        harness
            .rpc("alerts.rules.delete", json!({"id": rule["id"]}))
            .await;
    }
    let open = harness.open_alerts();
    assert_eq!(open.len(), 4, "nothing has looked yet: {open:?}");
    for alert in &open {
        assert_eq!(alert.screens, [BUILTIN_SCREENS], "{alert:?}");
    }
    no_poll_is_due(&harness);
    let mut events = harness.app.subscribe();
    crate::scheduler::spawn(&harness.app);

    for ended in ends(&mut events, 4).await {
        assert_eq!(
            ended["alert"]["detail"],
            "The alert rule was deleted, so this is no longer being watched."
        );
        assert_eq!(ended["notification"], "resolved");
    }
    let told = hears.events(8).await;
    assert_eq!(told[..4], ["firing"; 4]);
    assert_eq!(told[4..], ["resolved"; 4]);
    somebody_else_hears.events(4).await;
    assert_eq!(
        somebody_else_hears.events_after_a_pause().await,
        ["firing", "firing", "resolved", "resolved"],
        "of the rule that told everybody, and nothing of the other"
    );
    harness.app.shutdown();
}

#[tokio::test]
async fn nothing_is_raised_about_a_device_that_was_deleted_while_it_was_evaluated() {
    // A poll that was under way when the switch was deleted has seen it down
    // twice, and gets to its alert after the alerts of the switch have been
    // forgotten. Nothing looks at the switch again, so an alert raised now
    // would ring on every screen until somebody closed it by hand.
    let (harness, _clock) = harness().await;
    let (_, hears) = webhook(&harness, "hook").await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    let about_it = crate::alerts::AlertSpec {
        dedup_key: crate::rules::dedup_key("builtin.device_down", &device, None),
        rule_id: Some("builtin.device_down".into()),
        rule_name: "Device down".into(),
        device_id: Some(device.clone()),
        severity: Severity::Critical,
        title: "SW1 is not answering".into(),
        ..Default::default()
    };
    harness
        .rpc("devices.delete", json!({"ids": [device]}))
        .await;
    crate::alerts::forget_device(&harness.app, &device, harness.now()).unwrap();
    let mut events = harness.app.subscribe();

    let refused = crate::alerts::fire(&harness.app, &about_it, harness.now())
        .expect_err("there is no device for this to be true of");
    assert_eq!(refused.code, "not_found");
    assert!(refused.message.contains(&device), "{refused}");
    assert!(
        harness.all_alerts().is_empty(),
        "{:?}",
        harness.all_alerts()
    );
    assert!(drain(&mut events).is_empty(), "and nobody is told anything");
    assert!(hears.events_after_a_pause().await.is_empty());

    // About a device that is there, the same call raises.
    let another = harness.device("SW2", "10.0.0.2", json!({})).await;
    let (raised, new) = crate::alerts::fire(
        &harness.app,
        &crate::alerts::AlertSpec {
            dedup_key: crate::rules::dedup_key("builtin.device_down", &another, None),
            device_id: Some(another),
            ..about_it
        },
        harness.now(),
    )
    .unwrap();
    assert!(new);
    assert_eq!(raised.screens, [BUILTIN_SCREENS]);
}

#[tokio::test]
async fn a_deletion_pushed_off_the_bus_still_ends_what_rings_about_the_device() {
    // The bus keeps so many events and no more. While a large site's alerts
    // are being ended, or a switch prints its whole configuration into a
    // terminal, the next deletion can be gone from it before anybody here
    // has read it.
    let (harness, _clock) = harness().await;
    let mut devices = Vec::new();
    let mut alerts = Vec::new();
    for (name, address) in [("SW1", "10.0.0.1"), ("SW2", "10.0.0.2")] {
        let device = harness.device(name, address, json!({})).await;
        alerts.push(raise(&harness, name, "critical", json!({"device_id": device})).await);
        devices.push(device);
    }
    start(&harness).await;
    let mut events = harness.app.subscribe();

    // All of it without letting anybody else run in between, on a runtime
    // of one thread: the deletion, and then more than the bus keeps.
    inventory::delete(&harness.app, &devices[..1]).unwrap();
    let mut behind = harness.app.subscribe();
    while !matches!(
        behind.try_recv(),
        Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_))
    ) {
        for _ in 0..1_000 {
            harness.app.publish("terminal.data", &json!({"data": "!"}));
        }
    }

    nothing_on_record_about(&harness, &devices[0]).await;
    assert_eq!(get(&harness, &alerts[1]).await["state"], "firing");
    // Ended, and not only gone.
    let mut ended = Vec::new();
    loop {
        match events.try_recv() {
            Ok(event) if event.topic == "alerts.changed" => ended.push((
                event.payload["alert"]["dedup_key"].clone(),
                event.payload["notification"].clone(),
            )),
            Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(_) => break,
        }
    }
    assert_eq!(ended, [(json!("SW1"), json!("resolved"))]);
    harness.app.shutdown();
}

#[tokio::test]
async fn one_alert_that_cannot_be_read_does_not_keep_a_deleted_devices_alerts() {
    let (harness, _clock) = harness().await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    raise(&harness, "k1", "critical", json!({"device_id": device})).await;
    let later = raise(&harness, "k2", "critical", json!({"device_id": device})).await;
    let store = harness.app.store();
    // As a build with one more severity than this one would leave it.
    store
        .with(|conn| {
            conn.execute(
                "UPDATE monitor_alerts SET body = json_set(body, '$.severity', 'disaster')
                 WHERE id = ?1",
                [later["id"].as_str().unwrap()],
            )
        })
        .unwrap();
    crate::alerts::forget_device(&harness.app, &device, harness.now()).unwrap();
    let left: i64 = store
        .with(|conn| conn.query_row("SELECT COUNT(*) FROM monitor_alerts", [], |row| row.get(0)))
        .unwrap();
    assert_eq!(left, 0);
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

#[tokio::test]
async fn the_summary_counts_every_open_alert_however_many_there_are() {
    // A site goes dark: more alerts than any list of them holds. The oldest
    // is the critical one, which is the one a list cut to the newest loses.
    let (harness, _clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    let now = harness.now();
    let alert = |n: i64| Alert {
        id: format!("a{n:05}"),
        dedup_key: format!("k{n}"),
        rule_name: "a storm".into(),
        title: format!("Something {n}"),
        severity: if n == 0 {
            Severity::Critical
        } else {
            Severity::Low
        },
        state: if n == 1 {
            crate::model::AlertState::Acknowledged
        } else {
            crate::model::AlertState::Firing
        },
        started_at: now - 10_000 + n,
        last_seen_at: now,
        count: 1,
        notified_at: Some(now),
        screens: vec![wall.clone()],
        ..Alert::default()
    };
    harness
        .app
        .store()
        .transaction(|tx| {
            for n in 0..2_600 {
                let alert = alert(n);
                tx.execute(
                    "INSERT INTO monitor_alerts
                     (id, dedup_key, state, severity, device_id, started_at, last_seen_at, body)
                     VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7)",
                    rusqlite::params![
                        alert.id,
                        alert.dedup_key,
                        alert.state.as_str(),
                        alert.severity.rank(),
                        alert.started_at,
                        alert.last_seen_at,
                        serde_json::to_string(&alert).unwrap()
                    ],
                )?;
            }
            Ok(())
        })
        .unwrap();

    let summary = harness.rpc("alerts.summary", json!({})).await;
    assert_eq!(summary["open"], 2_600);
    assert_eq!(summary["by_severity"], json!({"critical": 1, "low": 2_599}));
    assert_eq!(summary["newest"]["id"], "a02599");
    assert_eq!(
        summary["on_screens"],
        json!({"firing": 2_599, "worst": "critical"}),
        "all but the one somebody has acknowledged"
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
        .delete(SCREENS, BUILTIN_SCREENS)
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
            .get::<Channel>(SCREENS, &wall)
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
    let (named, named_hears) = webhook(&harness, "named").await;
    let (_, other_hears) = webhook(&harness, "other").await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall, named]}),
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
        "of the screens the rule names the wall alone; the built-in channel is not told"
    );
    assert!(channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_null());
    // Of the webhooks too, the one the rule names and no other.
    assert_eq!(named_hears.events(1).await, ["firing"]);
    assert!(other_hears.events_after_a_pause().await.is_empty());
}

#[tokio::test]
async fn a_notice_paid_without_a_new_sighting_goes_to_the_rules_channels_too() {
    // A check that runs once an hour found the service down inside the
    // window. The device's first poll after it measures nothing new about
    // the service, and is still the look that pays the notice.
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness.only_rule("builtin.service_check_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.service_check_down", "notify": [wall]}),
        )
        .await;
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    let device = a_service_that_is_down(&harness, "10.0.0.1").await;
    let held = open_about(&harness, &device).await;
    assert!(held["notified_at"].is_null(), "{held}");
    assert!(screens(&held).is_empty(), "{held}");

    clock.advance(61 * MINUTES);
    harness.poll_and_evaluate(&device).await;
    let told = get(&harness, &held).await;
    assert_eq!(told["count"], 1, "nothing new was measured: {told}");
    assert_eq!(told["notified_at"], json!(harness.now()));
    assert_eq!(screens(&told), [wall], "{told}");
    assert!(channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_null());
}

#[tokio::test]
async fn an_alert_raised_by_hand_under_a_rules_key_ends_for_everybody_who_heard_it_begin() {
    // The other way round: the alert is no rule's, and everybody was told of
    // it. The rule whose key it has looks at the device, finds it answering
    // and closes the alert. That end is for those who heard the beginning,
    // not for the channels the rule names.
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    let (named, named_hears) = webhook(&harness, "named").await;
    let (_, other_hears) = webhook(&harness, "other").await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall, named]}),
        )
        .await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    let raised = raise(
        &harness,
        &format!("rule:builtin.device_down:{device}:"),
        "critical",
        json!({"device_id": device}),
    )
    .await;
    assert_eq!(
        screens(&raised),
        [BUILTIN_SCREENS.to_string(), wall],
        "raised for nobody in particular"
    );

    clock.advance(MINUTES);
    harness.poll_and_evaluate(&device).await;
    let ended = get(&harness, &raised).await;
    assert_eq!(ended["state"], "resolved");
    assert_eq!(ended["detail"], "The device is answering again.");
    assert_eq!(named_hears.events(2).await, ["firing", "resolved"]);
    assert_eq!(other_hears.events(2).await, ["firing", "resolved"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_that_changes_hands_during_a_raise_never_lends_one_alert_the_others_audience() {
    // Whose alert is open under the key is read before the transaction that
    // announces it, and by then it can be another one: the rule raised its
    // own a moment ago, or closed it. A rule's alert is told to the rule's
    // channels, one raised by hand to everybody, whichever way the two fall.
    let (harness, _clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness.only_rule("builtin.device_down").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.device_down", "notify": [wall]}),
        )
        .await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    // The rule looks inside the window, so that its alert is held back and
    // the raise, after the window, is what announces it.
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    let inside = harness.now();
    let after = inside + 61 * 60_000;
    let spec = |round: u32, rule: Option<&str>| crate::alerts::AlertSpec {
        dedup_key: format!("rule:builtin.device_down:{device}:{round}"),
        rule_id: rule.map(str::to_string),
        rule_name: rule.unwrap_or("raised by hand").into(),
        device_id: Some(device.clone()),
        severity: Severity::Critical,
        title: "Device down".into(),
        notify: rule.map(|_| wall.clone()).into_iter().collect(),
        ..Default::default()
    };
    // Both sides start each round together and go over it several times, so
    // that every step of the one meets every step of the other.
    const ROUNDS: u32 = 300;
    let together = Arc::new(std::sync::Barrier::new(2));
    let the_rule = tokio::task::spawn_blocking({
        let (app, together) = (harness.app.clone(), together.clone());
        let specs: Vec<_> = (0..ROUNDS)
            .map(|round| spec(round, Some("builtin.device_down")))
            .collect();
        // An error is kept for the end: a side that stopped at one would
        // leave the other waiting at the barrier.
        move || {
            let mut errors = Vec::new();
            for spec in specs {
                together.wait();
                for _ in 0..6 {
                    errors.extend(crate::alerts::fire(&app, &spec, inside).err());
                    errors.extend(
                        crate::alerts::resolve_key(
                            &app,
                            &spec.dedup_key,
                            inside,
                            None,
                            None,
                            &spec.notify,
                        )
                        .err(),
                    );
                }
            }
            errors
        }
    });
    let by_hand = tokio::task::spawn_blocking({
        let app = harness.app.clone();
        let specs: Vec<_> = (0..ROUNDS).map(|round| spec(round, None)).collect();
        move || {
            let mut errors = Vec::new();
            for spec in specs {
                together.wait();
                for _ in 0..6 {
                    errors.extend(crate::alerts::fire(&app, &spec, after).err());
                }
            }
            errors
        }
    });
    let mut errors = the_rule.await.unwrap();
    errors.extend(by_hand.await.unwrap());
    assert!(errors.is_empty(), "{errors:?}");

    let everybody = [BUILTIN_SCREENS.to_string(), wall.clone()];
    let mut wrong = Vec::new();
    for alert in crate::alerts::list(
        &harness.app,
        &crate::alerts::AlertQuery {
            limit: Some(2_000),
            ..Default::default()
        },
    )
    .unwrap()
    {
        let right = match (&alert.rule_id, alert.notified_at) {
            (_, None) => alert.screens.is_empty(),
            (Some(_), Some(_)) => alert.screens == [wall.clone()],
            (None, Some(_)) => alert.screens == everybody,
        };
        if !right {
            wrong.push((alert.rule_name, alert.screens));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} notices went to the other alert's audience, the first: {:?}",
        wrong.len(),
        wrong[0]
    );
}

// ------------------------------------------- nothing waits for itself

/// Every way a notice goes out or an alert ends, on one harness: what each
/// notice reached, and what `alerts.summary` counts afterwards.
async fn every_path_that_chooses_or_marks_screens() -> Value {
    let (harness, clock) = harness().await;
    let wall = screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness.only_rule("builtin.device_down").await;
    for rule in ["builtin.device_down", "builtin.service_check_down"] {
        harness
            .rpc(
                "alerts.rules.save",
                json!({"id": rule, "enabled": true, "notify": [wall]}),
            )
            .await;
    }

    let at_once = raise(&harness, "k-at-once", "critical", json!({})).await;
    // Held back by a window, then paid by a later sighting, by a raise under
    // a rule's key, by an evaluation of a check that has not run again, and
    // by the scheduler's pass — which pays a rule's alert and one raised by
    // hand. Every alert of a rule reads that rule's channels.
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    raise(&harness, "k-seen", "critical", json!({})).await;
    raise(&harness, "k-pass", "critical", json!({})).await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let the_rules = open_about(&harness, &device).await;
    let quiet_device = a_device_that_goes_down(&harness, &clock, "10.0.0.2").await;
    let the_pass_pays = open_about(&harness, &quiet_device).await;
    let checked = a_service_that_is_down(&harness, "10.0.0.3").await;
    let the_checks = open_about(&harness, &checked).await;
    clock.advance(61 * MINUTES);
    harness.poll_and_evaluate(&checked).await;
    let evaluated = get(&harness, &the_checks).await;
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
        "evaluated": {"count": evaluated["count"], "screens": screens(&evaluated)},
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
        reached["evaluated"],
        json!({"count": 1, "screens": [wall]}),
        "paid by an evaluation that sighted nothing new: {reached}"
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
        json!({"firing": 3, "worst": "critical"}),
        "what the pass and the evaluation paid still rings: {reached}"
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
    builder.state(MonitorState::fake(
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
    app.store().delete(SCREENS, BUILTIN_SCREENS).unwrap();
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

#[tokio::test]
async fn what_the_application_closed_too_soon_to_end_is_ended_at_the_next_start() {
    // Somebody deletes a switch, switches off the monitoring of another and
    // a rule, and closes the application. This application starts without
    // its scheduler, which is one that closed before it got to any of it.
    let directory = tempfile::tempdir().unwrap();
    let app = start_at(directory.path());
    let mut devices = Vec::new();
    for (name, address) in [
        ("SW1", "10.0.0.1"),
        ("SW2", "10.0.0.2"),
        ("SW3", "10.0.0.3"),
        ("SW4", "10.0.0.4"),
    ] {
        let device = call(
            &app,
            "devices.create",
            json!({"name": name, "address": address, "transport": "none",
                   "monitor": {"enabled": true, "icmp": true, "snmp": false, "interval_s": 60}}),
        )
        .await["id"]
            .as_str()
            .expect("an id")
            .to_string();
        // One of a rule's, and one that is not the rules' to close.
        let about = |rule: Option<&str>| crate::alerts::AlertSpec {
            dedup_key: format!("{}:{name}", rule.unwrap_or("by hand")),
            rule_id: rule.map(str::to_string),
            rule_name: rule.unwrap_or("by hand").to_string(),
            device_id: Some(device.clone()),
            severity: Severity::Critical,
            title: "Something".into(),
            ..Default::default()
        };
        let now = crate::testing::epoch();
        crate::alerts::fire(&app, &about(Some("builtin.device_down")), now).unwrap();
        crate::alerts::fire(&app, &about(None), now).unwrap();
        if name == "SW3" {
            crate::alerts::fire(&app, &about(Some("builtin.uplink_down")), now).unwrap();
        }
        devices.push(device);
    }
    let [deleted, unmonitored, watched, unreadable] = &devices[..] else {
        unreachable!("four devices were made");
    };
    call(&app, "devices.delete", json!({"ids": [deleted]})).await;
    call(
        &app,
        "devices.update",
        json!({"id": unmonitored, "monitor": {"enabled": false, "icmp": true, "snmp": false, "interval_s": 60}}),
    )
    .await;
    call(
        &app,
        "alerts.rules.save",
        json!({"id": "builtin.uplink_down", "enabled": false}),
    )
    .await;
    // And one is as a later version might have stored it, which says nothing
    // about whether it is still there.
    app.store()
        .with(|conn| {
            conn.execute(
                "UPDATE docs SET body = json_set(body, '$.transport', 'pigeon')
                 WHERE collection = ?1 AND id = ?2",
                [
                    nocturne_app::model::collections::DEVICES,
                    unreadable.as_str(),
                ],
            )
        })
        .unwrap();
    assert_ne!(
        inventory::get(&app, unreadable).unwrap_err().code,
        "not_found"
    );
    stop(app).await;

    let app = start_at(directory.path());
    let open = || async {
        let mut open: Vec<String> = call(&app, "alerts.list", json!({"state": "open"}))
            .await
            .as_array()
            .expect("a list")
            .iter()
            .map(|alert| alert["dedup_key"].as_str().expect("a key").to_string())
            .collect();
        open.sort();
        open
    };
    assert_eq!(open().await.len(), 9, "nothing has looked at them yet");
    let mut events = app.subscribe();
    crate::scheduler::spawn(&app);
    let deadline = listeners::soon();
    while open().await.len() > 5 {
        assert!(
            std::time::Instant::now() < deadline,
            "still open: {:?}",
            open().await
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        open().await,
        [
            "builtin.device_down:SW3",
            "builtin.device_down:SW4",
            "by hand:SW2",
            "by hand:SW3",
            "by hand:SW4"
        ],
        "ended: all about the deleted switch, what the rules said about the one nobody watches, and what the rule that is off said"
    );
    let mut told: Vec<(Value, Value)> = drain(&mut events)
        .into_iter()
        .filter(|(topic, _)| topic == "alerts.changed")
        .map(|(_, payload)| {
            (
                payload["alert"]["device_id"].clone(),
                payload["notification"].clone(),
            )
        })
        .collect();
    told.sort_by_key(|(device, _)| device.to_string());
    let mut expected = vec![
        (json!(deleted), json!("resolved")),
        (json!(deleted), json!("resolved")),
        (json!(unmonitored), json!("resolved")),
        (json!(watched), json!("resolved")),
    ];
    expected.sort_by_key(|(device, _)| device.to_string());
    assert_eq!(told, expected, "whoever was told of them hears their end");
    stop(app).await;
}

#[tokio::test]
async fn a_start_cut_short_among_the_rules_is_finished_by_the_next_and_leaves_none_unaudited() {
    let (harness, _clock) = harness().await;
    let hook = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hook", "kind": "webhook", "url": "https://hooks.example.net/T0/x"}),
        )
        .await["id"]
        .clone();
    let named = ["builtin.device_down", "builtin.uplink_down"];
    for rule in named {
        harness
            .rpc("alerts.rules.save", json!({"id": rule, "notify": [hook]}))
            .await;
    }
    let store = harness.app.store();
    store.delete(SCREENS, BUILTIN_SCREENS).unwrap();
    let joined = || async {
        let mut joined: Vec<String> = harness
            .rpc("alerts.rules.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|rule| rule["notify"] == json!([hook, BUILTIN_SCREENS]))
            .map(|rule| rule["id"].as_str().unwrap().to_string())
            .collect();
        joined.sort();
        joined
    };
    let audited = || -> Vec<Value> {
        audit_entries(&harness, "alert.rule.screens_added")
            .into_iter()
            .flat_map(|entry| {
                entry.body.expect("which rules")["rule_ids"]
                    .as_array()
                    .expect("a list")
                    .clone()
            })
            .collect()
    };

    // The start stops after the first of the two rules, where a power cut
    // would leave it.
    store
        .with(|conn| {
            conn.execute_batch(
                "CREATE TRIGGER cut_short BEFORE UPDATE ON docs
                 WHEN NEW.collection = 'monitor_rules'
                  AND (SELECT COUNT(*) FROM docs WHERE collection = 'monitor_rules'
                        AND instr(body, 'builtin.screens')) = 1
                 BEGIN SELECT RAISE(ABORT, 'cut short'); END;",
            )
        })
        .unwrap();
    crate::notify::ensure_builtin_screens(&harness.app).expect_err("the start is cut short");
    let changed = joined().await;
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert!(
        audited().contains(&json!(changed[0])),
        "`{}` was changed and no audit entry names it",
        changed[0]
    );
    assert!(
        store
            .get::<Channel>(SCREENS, BUILTIN_SCREENS)
            .unwrap()
            .is_none(),
        "the channel says that the step is done, so it is not there yet"
    );

    store
        .with(|conn| conn.execute_batch("DROP TRIGGER cut_short"))
        .unwrap();
    crate::notify::ensure_builtin_screens(&harness.app).unwrap();
    assert_eq!(joined().await, named, "each of them once");
    let entries: Vec<(String, Value)> = audit_entries(&harness, "alert.rule.screens_added")
        .into_iter()
        .map(|entry| (entry.message, entry.body.expect("which rules")))
        .collect();
    let left = named.iter().find(|rule| **rule != changed[0]);
    assert_eq!(
        entries,
        [
            (
                "Added the built-in screen channel to 1 alert rule that names its own channels, so that the desktop keeps showing what it showed".to_string(),
                json!({"rule_ids": [left]})
            ),
            (
                "Added the built-in screen channel to 2 alert rules that name their own channels, so that the desktop keeps showing what it showed".to_string(),
                json!({"rule_ids": named})
            ),
        ],
        "newest first: what the second start still had to add, and what the first set out to"
    );
    assert_eq!(channel(&harness, BUILTIN_SCREENS).await["builtin"], true);
}

// ------------------------------------------ builds that do not know each other

#[tokio::test]
async fn a_build_from_before_screen_channels_can_still_read_every_channel_it_knows() {
    // Both editions open one data folder and are updated apart. A document a
    // build cannot read is the whole list it cannot read, and with the list
    // go its webhooks and its mail: so nothing of a kind it does not know may
    // be where it looks. This is what it reads of a channel, and where.
    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum KindThen {
        Webhook,
        Slack,
        Teams,
        Discord,
        Email,
    }
    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct ChannelThen {
        name: String,
        kind: KindThen,
    }
    let (harness, clock) = harness().await;
    let (_, _hears) = webhook(&harness, "hook").await;
    harness
        .rpc(
            "notify.channels.save",
            json!({"name": "mail", "kind": "email",
                   "email": {"host": "127.0.0.1", "port": 9, "starttls": "never", "username": "",
                             "from": "nocturne@example.net", "to": ["noc@example.net"]}}),
        )
        .await;

    // Everything that writes a screen channel: the first start, a save of a
    // new one and of the built-in one, a mark, a test.
    screen_channel(&harness, "Wall", json!({"min_severity": "info"})).await;
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen"}),
        )
        .await;
    let raised = raise(&harness, "k1", "critical", json!({})).await;
    clock.advance(MINUTES);
    harness
        .rpc("alerts.resolve", json!({"id": raised["id"]}))
        .await;
    harness
        .rpc("notify.channels.test", json!({"id": BUILTIN_SCREENS}))
        .await;

    let mut read: Vec<ChannelThen> = harness
        .app
        .store()
        .list("monitor_channels")
        .expect("every channel there is of a kind it knows");
    read.sort_by(|a, b| a.name.cmp(&b.name));
    let then = |name: &str, kind: KindThen| ChannelThen {
        name: name.into(),
        kind,
    };
    assert_eq!(
        read,
        [
            then("hook", KindThen::Webhook),
            then("mail", KindThen::Email)
        ]
    );
    // And this build lists them all, by name.
    let names: Vec<Value> = channels(&harness)
        .await
        .iter()
        .map(|channel| channel["name"].clone())
        .collect();
    assert_eq!(names, ["hook", "mail", "NOC wall", "Wall"]);
}

#[tokio::test]
async fn channels_a_later_build_wrote_cost_only_their_own_notices_and_never_an_alert() {
    let (harness, clock) = harness().await;
    let (hook, hook_hears) = webhook(&harness, "hook").await;
    harness.only_rule("builtin.device_down").await;
    let before = raise(&harness, "k-before", "critical", json!({})).await;
    assert_eq!(screens(&before), [BUILTIN_SCREENS]);
    // A sound this build does not know, stored by a later one.
    let store = harness.app.store();
    store
        .put(
            SCREENS,
            "later",
            &json!({"id": "later", "name": "Gong", "kind": "screen", "enabled": true,
                    "screen": {"resolved": "gong"}}),
        )
        .unwrap();

    // The alerts are recorded, by hand, for one channel by name, by a rule
    // and at the scheduler's pass, and the webhook is told of each. No screen
    // is, and none is named.
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    let held = raise(&harness, "k-held", "critical", json!({})).await;
    clock.advance(61 * MINUTES);
    let paid = crate::alerts::announce_owed(&harness.app, harness.now()).unwrap();
    assert_eq!(paid.len(), 1, "{paid:?}");
    let by_hand = raise(&harness, "k-hand", "critical", json!({})).await;
    let by_name = raise(&harness, "k-name", "critical", json!({"notify": [hook]})).await;
    let device = a_device_that_goes_down(&harness, &clock, "10.0.0.1").await;
    let the_rules = open_about(&harness, &device).await;
    for alert in [&get(&harness, &held).await, &by_hand, &by_name, &the_rules] {
        assert_eq!(alert["state"], "firing");
        assert!(alert["notified_at"].is_number(), "{alert}");
        assert!(screens(alert).is_empty(), "{alert}");
    }
    assert_eq!(hook_hears.events(5).await, ["firing"; 5]);
    // What is open is counted all the same, and what rang before still does.
    let summary = harness.rpc("alerts.summary", json!({})).await;
    assert_eq!(summary["open"], 5);
    assert_eq!(
        summary["on_screens"],
        json!({"firing": 1, "worst": "critical"})
    );
    // An id is unknown when no channel has it, not when one cannot be read.
    let params =
        |ids: Value| json!({"title": "t", "severity": "low", "dedup_key": "k-ids", "notify": ids});
    harness
        .app
        .rpc("alerts.raise", params(json!([hook, "later"])))
        .await
        .expect("both are there");
    let unknown = harness
        .app
        .rpc("alerts.raise", params(json!([hook, "later", "nowhere"])))
        .await
        .expect_err("one is not");
    assert_eq!(unknown.code, "not_found");
    assert!(unknown.message.contains("nowhere"), "{unknown}");
    store.delete(SCREENS, "later").unwrap();

    // The other way round, a kind this build does not know among those that
    // send something: the screens ring all the same.
    store
        .put(
            CHANNELS,
            "later",
            &json!({"id": "later", "name": "Pager", "kind": "pager", "enabled": true}),
        )
        .unwrap();
    let rang = raise(&harness, "k-rang", "critical", json!({})).await;
    assert_eq!(screens(&rang), [BUILTIN_SCREENS]);
    let by_name = raise(
        &harness,
        "k-rang-by-name",
        "critical",
        json!({"notify": [BUILTIN_SCREENS]}),
    )
    .await;
    assert_eq!(screens(&by_name), [BUILTIN_SCREENS]);
    assert_eq!(
        harness.rpc("alerts.summary", json!({})).await["on_screens"],
        json!({"firing": 3, "worst": "critical"})
    );
}

#[tokio::test]
async fn a_locked_vault_takes_nothing_from_the_screens() {
    // With a master password the vault is locked after every start until
    // somebody has entered it: after the machine updated itself at three in
    // the morning, say, on the wall that is watched at night. A screen
    // channel has no secret, so its alarm is not to wait for one.
    let directory = tempfile::tempdir().unwrap();
    let app = start_at(directory.path());
    let mail = |name: &str, username: &str| {
        json!({"name": name, "kind": "email",
               "email": {"host": "mail.example.net", "port": 587, "starttls": "required",
                         "username": username, "from": "nocturne@example.net",
                         "to": ["noc@example.net"]}})
    };
    let mut with_a_log_in = mail("mail with a log-in", "nocturne");
    with_a_log_in["password"] = json!("a mail password");
    let mut ids = Vec::new();
    for params in [
        json!({"name": "hook", "kind": "webhook", "url": "https://hooks.example.net/T0/B1/x"}),
        with_a_log_in,
        mail("mail without one", ""),
    ] {
        ids.push(call(&app, "notify.channels.save", params).await["id"].clone());
    }
    call(
        &app,
        "vault.set_password",
        json!({"new": "a master password"}),
    )
    .await;
    stop(app).await;

    let app = start_at(directory.path());
    assert_eq!(
        call(&app, "vault.state", json!({})).await["state"],
        "locked"
    );
    // An alert is raised and says which screens it rings on; those can still
    // read what they are to play, and a person can still change it.
    let alert = call(
        &app,
        "alerts.raise",
        json!({"severity": "critical", "title": "Something", "dedup_key": "k1",
               "notify": [BUILTIN_SCREENS]}),
    )
    .await;
    assert_eq!(screens(&alert), [BUILTIN_SCREENS]);
    let wall = call(
        &app,
        "notify.channels.save",
        json!({"name": "Wall", "kind": "screen", "screen": {"speak": true}}),
    )
    .await["id"]
        .clone();
    let listed = call(&app, "notify.channels.list", json!({})).await;
    let listed = listed.as_array().expect("a list");
    let of = |id: &Value| {
        listed
            .iter()
            .find(|channel| channel["id"] == *id)
            .unwrap_or_else(|| panic!("{id} is listed: {listed:?}"))
    };
    assert_eq!(listed.len(), 5);
    assert_eq!(of(&wall)["screen"]["speak"], true);
    assert_eq!(
        of(&json!(BUILTIN_SCREENS))["screen"]["sounds"]["critical"],
        "siren"
    );
    call(&app, "notify.channels.test", json!({"id": BUILTIN_SCREENS})).await;

    // Of the others, each says for itself whether it waits for the vault, and
    // one that needs nothing from it does not.
    assert_eq!(of(&wall)["locked"], false);
    assert_eq!(of(&json!(BUILTIN_SCREENS))["locked"], false);
    let locked: Vec<&Value> = ids.iter().map(|id| &of(id)["locked"]).collect();
    assert_eq!(locked, [true, true, false]);
    for channel in listed {
        assert_eq!(channel["refused"], Value::Null, "{channel}");
    }

    call(
        &app,
        "vault.unlock",
        json!({"password": "a master password"}),
    )
    .await;
    let listed = call(&app, "notify.channels.list", json!({})).await;
    for channel in listed.as_array().expect("a list") {
        assert_eq!(channel["refused"], Value::Null, "{channel}");
        assert_eq!(channel["locked"], false, "{channel}");
    }
    stop(app).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn marking_a_screen_channel_as_sent_never_undoes_what_a_person_just_did_to_it() {
    // The moment somebody switches a channel off is the middle of a storm,
    // when every alert marks it as sent. A mark made by reading the channel,
    // changing it and writing it back switched it on again when the save
    // landed in between — one time in six — and brought a deleted one back.
    /// The storm is over when the test is, however that ends: a runtime
    /// waits for a blocking task, and a test that failed would hang.
    struct Over(Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Over {
        fn drop(&mut self) {
            self.0.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let (harness, _clock) = harness().await;
    let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let the_end = Over(over.clone());
    let storm = tokio::task::spawn_blocking({
        let app = harness.app.clone();
        let now = harness.now();
        move || {
            let mut raised = 0_u64;
            while !over.load(std::sync::atomic::Ordering::Relaxed) {
                raised += 1;
                let spec = crate::alerts::AlertSpec {
                    dedup_key: format!("storm:{raised}"),
                    rule_name: "a storm".into(),
                    severity: Severity::Critical,
                    title: "Something".into(),
                    ..Default::default()
                };
                crate::alerts::fire(&app, &spec, now).expect("the alert is raised");
            }
        }
    });
    // Long enough for the storm to be marking the channel, or for a mark
    // that was under way to have landed.
    let a_moment = || tokio::time::sleep(Duration::from_millis(3));

    let mut undone = Vec::new();
    for round in 0..100 {
        harness
            .rpc(
                "notify.channels.save",
                json!({"id": BUILTIN_SCREENS, "name": "Nocturne screens", "kind": "screen",
                       "enabled": true}),
            )
            .await;
        let wall = screen_channel(&harness, "Wall", json!({})).await;
        a_moment().await;
        harness
            .rpc(
                "notify.channels.save",
                json!({"id": BUILTIN_SCREENS, "name": "NOC wall", "kind": "screen",
                       "enabled": false}),
            )
            .await;
        harness
            .rpc("notify.channels.delete", json!({"id": wall}))
            .await;
        a_moment().await;
        let left: Vec<Value> = channels(&harness)
            .await
            .iter()
            .map(|channel| json!([channel["id"], channel["name"], channel["enabled"]]))
            .collect();
        if left != [json!([BUILTIN_SCREENS, "NOC wall", false])] {
            undone.push(json!({"round": round, "left": left}));
            harness.app.store().delete(SCREENS, &wall).unwrap();
        }
    }
    drop(the_end);
    storm.await.expect("the storm ends");
    assert!(
        undone.is_empty(),
        "undone in {} rounds of 100, the first: {}",
        undone.len(),
        undone[0]
    );
    assert!(
        channel(&harness, BUILTIN_SCREENS).await["last_sent_at"].is_number(),
        "and the storm did mark it"
    );
}

/// The screens count the repeats from `notified_at`, and take a notice dated
/// two minutes ago for one they missed, which makes no sound. Dated when the
/// poll set out, the alert of a switch too busy to answer quickly — the one
/// most likely to have something to say — would have arrived in silence.
#[tokio::test(start_paused = true)]
async fn an_alert_found_by_a_slow_poll_is_dated_when_its_notice_goes_out() {
    let harness = Harness::new().await;
    harness.only_rule("none").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "Slow", "severity": "high", "for_s": 0,
                   "condition": {"type": "threshold", "metric": "icmp.rtt_ms",
                                 "op": "gt", "value": 100.0}}),
        )
        .await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.set(
        "10.0.0.1",
        HostState {
            rtt_ms: 900.0,
            delay: Duration::from_secs(180),
            ..HostState::default()
        },
    );

    let set_out = harness.now();
    harness.poll_and_evaluate(&device).await;

    assert!(harness.now() - set_out >= 180_000, "the poll took a while");
    let alert = harness.open_alerts().remove(0);
    assert_eq!(alert.screens, [BUILTIN_SCREENS]);
    assert_eq!(alert.notified_at, Some(harness.now()));
    assert_eq!(
        alert.started_at, set_out,
        "the problem is as old as the poll"
    );
}
