//! A start with a master password. Until somebody has typed it, nothing can
//! be asked over SNMP and nothing sent to a webhook. What must not happen in
//! those hours — a false alarm, a lost one — and what has to happen by
//! itself as soon as the vault is open.

use std::time::Duration;

use nocturne_app::inventory;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::notifications::{MINUTES, harness_with_a_channel, window};
use crate::checks::model::CheckStatus;
use crate::db::{channel_secret_id, collections};
use crate::held;
use crate::model::{AlertState, DeviceRecord};
use crate::notify::BUILTIN_SCREENS;
use crate::scheduler;
use crate::state::MonitorState;
use crate::testing::{AgentData, AgentIf, Harness, HostState};

const MASTER: &str = "correct horse battery";

/// What a start with a master password finds.
async fn lock(harness: &Harness) {
    harness
        .rpc("vault.set_password", json!({"new": MASTER}))
        .await;
    harness.rpc("vault.lock", json!({})).await;
}

async fn open(harness: &Harness) {
    harness
        .rpc("vault.unlock", json!({"password": MASTER}))
        .await;
}

fn agent() -> AgentData {
    AgentData {
        uptime_ticks: Some(100_000),
        counter64: true,
        interfaces: vec![AgentIf::up("Gi0/1", 1_000)],
        ..AgentData::default()
    }
}

fn record(harness: &Harness, device_id: &str) -> DeviceRecord {
    harness
        .app
        .store()
        .get(collections::DEVICES, device_id)
        .expect("the store answers")
        .expect("the device has been polled")
}

fn reachable(harness: &Harness, device_id: &str) -> Option<bool> {
    inventory::state_of(&harness.app, device_id)
        .expect("the device's state")
        .reachable
}

/// Let paused time pass in small steps, so that the scheduler's own tick is
/// seen.
async fn run_for(seconds: u64) {
    for _ in 0..(seconds * 4) {
        tokio::time::sleep(Duration::from_millis(250)).await;
        tokio::task::yield_now().await;
    }
}

// ----------------------------------------------------------------- devices

#[tokio::test(start_paused = true)]
async fn a_device_only_snmp_can_prove_is_not_down_because_the_vault_is_locked() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.only_rule("builtin.device_down").await;
    // It drops echoes, and nothing but SNMP is open on it.
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    harness.probe.down("10.0.0.1");
    assert!(harness.poll_and_evaluate(&id).await.ok, "SNMP proves it");

    lock(&harness).await;
    for _ in 0..5 {
        tokio::time::sleep(MINUTES).await;
        let poll = harness.poll_and_evaluate(&id).await;
        assert!(poll.unknown && !poll.ok && !poll.down, "{poll:?}");
        assert!(
            poll.error
                .as_deref()
                .is_some_and(|error| error.contains("vault is locked")),
            "it says why, not that an echo got no reply: {:?}",
            poll.error
        );
        assert_eq!(poll.measure("up", ""), None, "neither was seen");
    }
    assert_eq!(record(&harness, &id).failures, 0);
    assert_eq!(reachable(&harness, &id), None, "not known, and shown so");
    assert!(harness.all_alerts().is_empty(), "nobody is woken for it");
    let state = harness.app.state::<MonitorState>();
    assert_eq!(
        state.device(&id, |runtime| runtime.agent_silent),
        0,
        "its agent has not been silent: nobody asked it"
    );

    open(&harness).await;
    tokio::time::sleep(MINUTES).await;
    let poll = harness.poll_and_evaluate(&id).await;
    assert!(poll.ok && !poll.unknown, "{poll:?}");
    assert_eq!(reachable(&harness, &id), Some(true));
    assert!(harness.all_alerts().is_empty());
}

/// Somebody presses "Poll now" and learns nothing: that is no success, and
/// no device that is down.
#[tokio::test(start_paused = true)]
async fn a_poll_asked_for_behind_the_lock_has_failed_and_names_the_vault() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.silence_rules().await;
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    harness.probe.down("10.0.0.1");
    assert!(harness.poll_and_evaluate(&id).await.ok, "SNMP proves it");
    lock(&harness).await;

    let started = harness
        .rpc("monitor.poll_now", json!({"device_id": id}))
        .await;
    let job = nocturne_app::jobs::wait(&harness.app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(job.state, nocturne_app::jobs::JobState::Failed);
    assert!(
        job.error
            .as_deref()
            .is_some_and(|error| error.contains("vault is locked")),
        "{:?}",
        job.error
    );
    assert_eq!(
        job.result,
        Some(json!({"polled": 1, "up": 0, "down": 0, "unknown": 1, "failed": 0}))
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_stops_answering_echoes_is_down_although_the_vault_is_locked() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.only_rule("builtin.device_down").await;
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    lock(&harness).await;
    let poll = harness.poll_and_evaluate(&id).await;
    assert!(
        poll.ok && !poll.unknown,
        "an echo is answered without the vault: {poll:?}"
    );
    assert_eq!(
        poll.sources.snmp.ok,
        Some(false),
        "and the rest is not read"
    );

    harness.probe.down("10.0.0.1");
    for expected in [false, true] {
        tokio::time::sleep(MINUTES).await;
        let poll = harness.poll_and_evaluate(&id).await;
        assert!(!poll.unknown, "it answered them a minute ago: {poll:?}");
        assert_eq!(poll.down, expected);
    }
    assert_eq!(reachable(&harness, &id), Some(false));
    assert_eq!(harness.open_alerts().len(), 1, "an outage is an outage");
}

#[tokio::test(start_paused = true)]
async fn a_firewall_here_and_a_locked_vault_together_are_no_outage() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.only_rule("builtin.device_down").await;
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    assert!(harness.poll_and_evaluate(&id).await.ok);

    // It answered echoes, but this machine sends none any more.
    lock(&harness).await;
    harness.probe.set(
        "10.0.0.1",
        HostState {
            error: Some("permission denied: a local firewall rule".into()),
            refused_here: true,
            tcp_up: false,
            ..HostState::default()
        },
    );
    for _ in 0..3 {
        tokio::time::sleep(MINUTES).await;
        let poll = harness.poll_and_evaluate(&id).await;
        assert!(poll.unknown && !poll.down, "{poll:?}");
    }
    assert!(harness.open_alerts().is_empty());
    assert_eq!(reachable(&harness, &id), None);

    open(&harness).await;
    tokio::time::sleep(MINUTES).await;
    assert_eq!(
        harness.poll_and_evaluate(&id).await.via.as_deref(),
        Some("snmp")
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_was_down_before_the_vault_was_locked_stays_down() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.only_rule("builtin.device_down").await;
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    harness.probe.down("10.0.0.1");
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.fail = Some("timed out".into());
    });
    for _ in 0..2 {
        harness.poll_and_evaluate(&id).await;
        tokio::time::sleep(MINUTES).await;
    }
    assert_eq!(harness.open_alerts().len(), 1);

    lock(&harness).await;
    let poll = harness.poll_and_evaluate(&id).await;
    assert!(poll.down, "nothing says that it is back: {poll:?}");
    assert_eq!(reachable(&harness, &id), Some(false));
    assert_eq!(harness.open_alerts().len(), 1);
}

/// It drops echoes by design and had missed one answer, or was down, when
/// somebody locked the vault. From then on nobody asks it anything it would
/// answer, so nothing more is found out about it, and nothing written down.
#[tokio::test(start_paused = true)]
async fn what_a_device_only_snmp_can_prove_was_when_the_vault_was_locked_it_stays() {
    for (missed, down) in [(1, false), (2, true)] {
        let harness = Harness::new().await;
        harness.with_snmp_credential("public").await;
        harness.only_rule("builtin.device_down").await;
        let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
        harness.probe.down("10.0.0.1");
        assert!(harness.poll_and_evaluate(&id).await.ok, "SNMP proves it");
        harness.snmp.edit("10.0.0.1:161", |agent| {
            agent.fail = Some("timed out".into());
        });
        for _ in 0..missed {
            tokio::time::sleep(MINUTES).await;
            harness.poll_and_evaluate(&id).await;
        }
        assert_eq!(record(&harness, &id).down, down);
        let alerts = harness.open_alerts().len();
        assert_eq!(alerts, usize::from(down));
        let written = harness.samples(&id, "up", "").len();

        lock(&harness).await;
        for _ in 0..5 {
            tokio::time::sleep(MINUTES).await;
            let poll = harness.poll_and_evaluate(&id).await;
            assert!(poll.unknown, "nobody asked it: {poll:?}");
            assert_eq!(poll.down, down, "{poll:?}");
        }
        assert_eq!(record(&harness, &id).failures, missed);
        assert_eq!(
            harness.samples(&id, "up", "").len(),
            written,
            "a night behind the lock is a hole in the report, not an outage"
        );
        assert_eq!(harness.all_alerts().len(), alerts);
        assert_eq!(reachable(&harness, &id), down.then_some(false));
    }
}

/// It is polled every minute and logged in to every five. In four of the
/// five nothing is asked of it at all.
#[tokio::test(start_paused = true)]
async fn a_device_with_only_a_command_line_is_not_down_between_two_logins() {
    let harness = Harness::new().await;
    harness.only_rule("builtin.device_down").await;
    let id = harness
        .device(
            "SW1",
            "10.0.0.1",
            json!({"transport": "ssh", "monitor": {"icmp": false}}),
        )
        .await;
    // The login a moment ago found it well.
    let state = harness.app.state::<MonitorState>();
    let just_now = state.monotonic();
    state.device(&id, |runtime| runtime.last_cli_mono = Some(just_now));
    inventory::update_state(&harness.app, &id, |state| state.reachable = Some(true))
        .expect("the state is written");

    for _ in 0..4 {
        tokio::time::sleep(MINUTES).await;
        let poll = harness.poll_and_evaluate(&id).await;
        assert!(poll.unknown && !poll.down, "{poll:?}");
    }
    assert_eq!(record(&harness, &id).failures, 0);
    assert_eq!(
        reachable(&harness, &id),
        Some(true),
        "what the login found stands until the next one"
    );
    assert!(harness.samples(&id, "up", "").is_empty());
    assert!(harness.all_alerts().is_empty());
}

/// It died in the night. The first poll after the opening finds it silent,
/// which is not yet a verdict, and nothing anybody could call "up".
#[tokio::test(start_paused = true)]
async fn what_died_behind_the_lock_is_not_up_until_it_is_called_down() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    harness.probe.down("10.0.0.1");
    harness.poll(&id).await;
    lock(&harness).await;
    tokio::time::sleep(MINUTES).await;
    harness.poll(&id).await;
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.fail = Some("timed out".into());
    });

    open(&harness).await;
    for expected in [None, Some(false)] {
        tokio::time::sleep(MINUTES).await;
        harness.poll(&id).await;
        assert_eq!(reachable(&harness, &id), expected);
    }
}

/// Put into the inventory with a mistyped address, or before it was mounted.
/// It has never answered anybody, whatever the vault is.
#[tokio::test(start_paused = true)]
async fn a_device_that_never_answered_is_not_up_until_it_is_called_down() {
    let harness = Harness::new().await;
    let id = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.down("10.0.0.1");
    for expected in [None, Some(false)] {
        harness.poll(&id).await;
        assert_eq!(reachable(&harness, &id), expected);
        tokio::time::sleep(MINUTES).await;
    }
}

/// Echoes prove it while the vault is locked, and its agent is not asked. That
/// is not the agent having nothing to say, which is what a device is known by
/// that only a login can prove: silence between two logins says nothing of
/// that one. Of this one it is an outage.
#[tokio::test(start_paused = true)]
async fn an_agent_nobody_could_ask_has_not_fallen_silent() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.snmp.set("10.0.0.1:161", agent());
    let id = harness
        .device(
            "SW1",
            "10.0.0.1",
            json!({"transport": "ssh", "credential_id": harness.credential_id,
                   "monitor": {"snmp": true}}),
        )
        .await;
    harness.poll(&id).await;
    lock(&harness).await;
    tokio::time::sleep(MINUTES).await;
    let poll = harness.poll(&id).await;
    assert!(poll.ok && poll.sources.snmp.ok == Some(false), "{poll:?}");

    // Somebody has the echoes switched off, and the agent dies.
    harness
        .rpc(
            "devices.update",
            json!({"id": id, "monitor": {"enabled": true, "icmp": false, "snmp": true,
                                         "interval_s": 60}}),
        )
        .await;
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.fail = Some("timed out".into());
    });
    open(&harness).await;
    // No login is due for minutes.
    let state = harness.app.state::<MonitorState>();
    let just_now = state.monotonic();
    state.device(&id, |runtime| runtime.last_cli_mono = Some(just_now));
    for down in [false, true] {
        tokio::time::sleep(MINUTES).await;
        let poll = harness.poll(&id).await;
        assert!(!poll.unknown && poll.down == down, "{poll:?}");
    }
}

/// At once for a person, and not all in the same second for the network.
#[tokio::test(start_paused = true)]
async fn a_hundred_devices_are_not_all_asked_in_the_second_the_vault_is_opened() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    harness.with_snmp_credential("public").await;
    for host in 1..=100 {
        let address = format!("10.0.0.{host}");
        let id = harness
            .snmp_device(&format!("SW{host}"), &address, agent())
            .await;
        harness.due_now(&id, 60);
    }
    lock(&harness).await;
    scheduler::spawn(&harness.app);
    run_for(5).await;
    assert!(harness.snmp.opened.lock().is_empty());

    open(&harness).await;
    run_for(2).await;
    let first = harness.snmp.opened.lock().len();
    assert!(
        (1..75).contains(&first),
        "{first} of them in two seconds, where five are allowed"
    );
    run_for(6).await;
    assert_eq!(harness.snmp.opened.lock().len(), 100, "each of them once");
    harness.app.shutdown();
}

/// Every device and check with an interval of an hour, so that only the
/// opening can be what brings them back in seconds.
#[tokio::test(start_paused = true)]
async fn what_was_not_asked_is_asked_as_soon_as_the_vault_is_open() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    harness.with_snmp_credential("public").await;
    let mut devices = Vec::new();
    for host in 1..=3 {
        let address = format!("10.0.0.{host}");
        harness.snmp.set(&format!("{address}:161"), agent());
        harness.probe.down(&address);
        let id = harness
            .device(
                &format!("SW{host}"),
                &address,
                json!({"credential_id": harness.credential_id,
                       "monitor": {"snmp": true, "interval_s": 3_600}}),
            )
            .await;
        harness.due_now(&id, 3_600);
        devices.push(id);
    }
    let check = harness
        .check_on(
            &devices[0],
            "agent",
            json!({"kind": "snmp"}),
            json!({"interval_s": 3_600}),
        )
        .await;
    harness.check_due_now(&check, 3_600);
    lock(&harness).await;
    scheduler::spawn(&harness.app);

    run_for(120).await;
    assert!(
        harness.snmp.opened.lock().is_empty(),
        "nothing can be asked"
    );
    let found = harness.check_state(&check);
    assert_eq!(found.status, CheckStatus::CannotRun);
    assert_eq!(found.code, "vault_locked");

    open(&harness).await;
    run_for(8).await;
    for (id, host) in devices.iter().zip(1..) {
        assert_eq!(
            reachable(&harness, id),
            Some(true),
            "SW{host} waits for the hour to end"
        );
    }
    assert_eq!(harness.check_state(&check).status, CheckStatus::Up);
    // And then it is the hour again, not the next second.
    let asked = harness.snmp.opened.lock().len();
    run_for(60).await;
    assert_eq!(harness.snmp.opened.lock().len(), asked);
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn a_check_behind_the_lock_is_not_an_alert_of_its_own() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    harness.only_rule("builtin.service_check_cannot_run").await;
    harness
        .rpc(
            "alerts.rules.save",
            json!({"id": "builtin.service_check_cannot_run", "enabled": true, "for_s": 0}),
        )
        .await;
    let id = harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    let check = harness
        .check_on(&id, "agent", json!({"kind": "snmp"}), json!({}))
        .await;
    lock(&harness).await;
    let recorded = harness.run_check(&check).await;
    assert_eq!(recorded.state.status, CheckStatus::CannotRun);
    assert_eq!(recorded.state.code, "vault_locked");
    assert!(
        harness.open_alerts().is_empty(),
        "the locked vault is one alert, not one for each check"
    );
}

// ----------------------------------------------------------------- notices

async fn raise(harness: &Harness, key: &str) -> Value {
    harness
        .rpc(
            "alerts.raise",
            json!({"severity": "high", "title": key, "dedup_key": key}),
        )
        .await
}

async fn the_channel(harness: &Harness) -> Value {
    harness.rpc("notify.channels.list", json!({})).await[0].clone()
}

/// What the channel was sent: the stage and the alert, in order.
async fn sent(listener: &super::notifications::Listener, count: usize) -> Vec<(String, String)> {
    let events = listener.events(count).await;
    listener
        .requests()
        .iter()
        .zip(events)
        .map(|((_, body), event)| {
            (
                event,
                body["alert"]["title"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

fn told(stage: &str, title: &str) -> (String, String) {
    (stage.to_string(), title.to_string())
}

#[tokio::test]
async fn a_notice_for_a_channel_behind_the_lock_is_sent_once_the_vault_is_opened() {
    let (harness, clock, listener) = harness_with_a_channel().await;
    scheduler::spawn(&harness.app);
    lock(&harness).await;
    raise(&harness, "first").await;
    clock.advance(MINUTES);
    raise(&harness, "second").await;
    assert!(listener.events_after_a_pause().await.is_empty());

    let channel = the_channel(&harness).await;
    assert_eq!(channel["locked"], json!(true), "{channel:#}");
    assert_eq!(channel["held"], json!(2));
    assert!(
        channel["last_error"].is_null(),
        "the channel has not failed, nobody tried it: {channel:#}"
    );

    // Nobody presses anything but Unlock.
    open(&harness).await;
    assert_eq!(
        sent(&listener, 2).await,
        [told("firing", "first"), told("firing", "second")],
        "the oldest first"
    );
    assert_eq!(listener.events_after_a_pause().await.len(), 2, "once each");
    let channel = the_channel(&harness).await;
    assert_eq!(channel["locked"], json!(false), "{channel:#}");
    assert_eq!(channel["held"], json!(0));

    // Announced, so its end is announced too.
    harness
        .rpc("alerts.clear", json!({"dedup_key": "first"}))
        .await;
    assert_eq!(sent(&listener, 3).await[2], told("resolved", "first"));
    harness.app.shutdown();
}

#[tokio::test]
async fn what_was_over_or_taken_on_before_the_vault_was_opened_is_not_announced() {
    let (harness, _clock, listener) = harness_with_a_channel().await;
    raise(&harness, "told before").await;
    assert_eq!(sent(&listener, 1).await, [told("firing", "told before")]);

    lock(&harness).await;
    let taken = raise(&harness, "taken on").await;
    raise(&harness, "over").await;
    raise(&harness, "still true").await;
    assert_eq!(the_channel(&harness).await["held"], json!(3));
    harness
        .rpc("alerts.ack", json!({"id": taken["id"], "note": "on it"}))
        .await;
    for key in ["over", "told before"] {
        harness.rpc("alerts.clear", json!({"dedup_key": key})).await;
    }
    assert_eq!(
        the_channel(&harness).await["held"],
        json!(2),
        "the end of what it was told of, and what is still true"
    );

    open(&harness).await;
    held::release(&harness.app).expect("what waits is read");
    let mut after = sent(&listener, 3).await.split_off(1);
    after.sort();
    assert_eq!(
        after,
        [
            told("firing", "still true"),
            told("resolved", "told before"),
        ]
    );
    assert_eq!(listener.events_after_a_pause().await.len(), 3);
}

/// Somebody works on it, so nobody has to be told any more. But then nobody
/// behind the lock has to be told either that it is over.
#[tokio::test]
async fn a_channel_that_never_heard_of_an_outage_does_not_hear_of_its_end() {
    let (harness, _clock, listener) = harness_with_a_channel().await;
    lock(&harness).await;
    for key in ["taken on", "still at it"] {
        let alert = raise(&harness, key).await;
        harness.rpc("alerts.ack", json!({"id": alert["id"]})).await;
    }
    assert_eq!(
        the_channel(&harness).await["held"],
        json!(0),
        "nothing would be sent if the vault were opened now"
    );
    open(&harness).await;
    // Passes as the scheduler makes them, before and after it is over.
    let pass = async || {
        held::release(&harness.app).expect("what waits is read");
        assert!(listener.events_after_a_pause().await.is_empty());
    };
    pass().await;
    harness
        .rpc("alerts.clear", json!({"dedup_key": "taken on"}))
        .await;
    pass().await;
    assert_eq!(
        harness
            .app
            .store()
            .list::<Value>(collections::HELD)
            .expect("the store answers")
            .len(),
        1,
        "what is over is not kept"
    );
}

/// Somebody opens the vault and switches the channel off, or has it told of
/// worse only, before its turn has come. Nothing is sent to it, and nothing
/// promised; as it was again, it hears what is still true.
#[tokio::test]
async fn a_channel_switched_off_with_a_notice_waiting_is_sent_nothing_until_it_is_on_again() {
    for (off, on) in [
        (json!({"enabled": false}), json!({"enabled": true})),
        (
            json!({"min_severity": "critical"}),
            json!({"min_severity": "info"}),
        ),
    ] {
        let (harness, _clock, listener) = harness_with_a_channel().await;
        lock(&harness).await;
        raise(&harness, "outage").await;
        open(&harness).await;
        let id = the_channel(&harness).await["id"].clone();
        let save = async |patch: &Value| {
            let mut channel = json!({"id": id, "name": "hook", "kind": "webhook",
                                     "own_network": true});
            let patch = patch.as_object().expect("an object").clone();
            channel.as_object_mut().expect("an object").extend(patch);
            harness.rpc("notify.channels.save", channel).await;
        };
        assert_eq!(the_channel(&harness).await["held"], json!(1));
        save(&off).await;
        assert_eq!(the_channel(&harness).await["held"], json!(0), "{off}");
        held::release(&harness.app).expect("what waits is read");
        assert!(listener.events_after_a_pause().await.is_empty(), "{off}");

        save(&on).await;
        held::release(&harness.app).expect("what waits is read");
        assert_eq!(sent(&listener, 1).await, [told("firing", "outage")], "{on}");
    }
}

/// A request a receiver has, and has not answered yet.
async fn request(receiver: &TcpListener) -> (TcpStream, Value) {
    let (mut stream, _) = receiver.accept().await.expect("a request");
    let mut read = Vec::new();
    loop {
        let mut chunk = [0u8; 4096];
        let got = stream.read(&mut chunk).await.expect("the request");
        assert!(got > 0, "it ended early");
        read.extend_from_slice(&chunk[..got]);
        // A body that is not all there yet is no JSON.
        if let Some((_, body)) = String::from_utf8_lossy(&read).split_once("\r\n\r\n")
            && let Ok(body) = serde_json::from_str(body)
        {
            return (stream, body);
        }
    }
}

async fn answer(mut request: TcpStream, status: u16) {
    let answer = format!("HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    request
        .write_all(answer.as_bytes())
        .await
        .expect("answered");
}

/// A receiver that takes its time. The passes go on meanwhile, and none of
/// them sends it the rest of the night next to what it has not answered yet.
#[tokio::test]
async fn what_waited_goes_to_a_channel_one_after_the_other() {
    let (harness, _clock, _) = harness_with_a_channel().await;
    let receiver = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = receiver.local_addr().expect("its address");
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": the_channel(&harness).await["id"], "name": "hook", "kind": "webhook",
                   "url": format!("http://{address}/hook"), "own_network": true}),
        )
        .await;
    lock(&harness).await;
    raise(&harness, "first").await;
    raise(&harness, "second").await;
    open(&harness).await;

    held::release(&harness.app).expect("what waits is read");
    let (asked, _) = request(&receiver).await;
    for _ in 0..3 {
        held::release(&harness.app).expect("what waits is read");
    }
    let early = tokio::time::timeout(Duration::from_millis(500), receiver.accept()).await;
    assert!(early.is_err(), "it has not answered the first yet");
    answer(asked, 200).await;
    let (asked, _) = request(&receiver).await;
    answer(asked, 200).await;
}

/// Somebody locks the vault while a receiver that is in trouble is being
/// asked: first with a notice of that moment, then with one that had waited.
/// What stands in the way of the next attempt is the lock, and neither is
/// given up on.
#[tokio::test]
async fn a_notice_still_being_tried_when_the_vault_is_locked_is_kept() {
    let (harness, _clock, _) = harness_with_a_channel().await;
    let receiver = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = receiver.local_addr().expect("its address");
    harness
        .rpc(
            "notify.channels.save",
            json!({"id": the_channel(&harness).await["id"], "name": "hook", "kind": "webhook",
                   "url": format!("http://{address}/hook"), "own_network": true}),
        )
        .await;
    harness
        .rpc("vault.set_password", json!({"new": MASTER}))
        .await;
    let app = harness.app.clone();
    // What the scheduler does every few seconds.
    let passes = tokio::spawn(async move {
        loop {
            held::release(&app).expect("what waits is read");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    let channel_with = async |held: usize| -> Value {
        for _ in 0..500 {
            let channel = the_channel(&harness).await;
            if channel["held"] == json!(held) {
                return channel;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{held} notices were never kept");
    };

    raise(&harness, "outage").await;
    for _ in 0..2 {
        let (asked, notice) = request(&receiver).await;
        assert_eq!(notice["alert"]["title"], json!("outage"));
        harness.rpc("vault.lock", json!({})).await;
        answer(asked, 503).await;
        let channel = channel_with(1).await;
        assert!(channel["last_error"].is_null(), "{channel:#}");
        open(&harness).await;
    }
    let (asked, notice) = request(&receiver).await;
    assert_eq!(notice["event"], json!("firing"));
    answer(asked, 200).await;
    channel_with(0).await;
    passes.abort();
}

#[tokio::test]
async fn a_notice_that_waited_for_the_vault_waits_for_a_maintenance_window_too() {
    let (harness, clock, listener) = harness_with_a_channel().await;
    lock(&harness).await;
    raise(&harness, "during the night").await;
    window(&harness, Duration::ZERO, 60 * MINUTES).await;
    open(&harness).await;
    held::release(&harness.app).expect("what waits is read");
    assert!(listener.events_after_a_pause().await.is_empty());

    clock.advance(61 * MINUTES);
    held::release(&harness.app).expect("what waits is read");
    assert_eq!(
        sent(&listener, 1).await,
        [told("firing", "during the night")]
    );
}

#[tokio::test]
async fn a_test_of_a_channel_behind_the_lock_says_so_at_once() {
    let (harness, _clock, listener) = harness_with_a_channel().await;
    lock(&harness).await;
    let channel = the_channel(&harness).await;
    let refused = harness
        .app
        .rpc("notify.channels.test", json!({"id": channel["id"]}))
        .await
        .expect_err("its URL cannot be read");
    assert!(refused.is_vault_locked(), "{refused:?}");
    assert!(listener.events_after_a_pause().await.is_empty());
    assert!(
        the_channel(&harness).await["last_error"].is_null(),
        "nothing is written down against a channel nobody tried"
    );
}

#[tokio::test]
async fn a_screen_rings_behind_the_lock_whatever_the_vault_has_under_its_id() {
    // No method puts a secret there; taken for the channel's own, it would
    // keep the one alarm that needs none waiting for the master password.
    let harness = Harness::new().await;
    harness
        .app
        .vault()
        .put(
            &channel_secret_id(BUILTIN_SCREENS),
            "https://hooks.example.net/x",
        )
        .unwrap();
    lock(&harness).await;
    let alert = harness
        .rpc(
            "alerts.raise",
            json!({"severity": "critical", "title": "Something", "dedup_key": "k1"}),
        )
        .await;
    assert_eq!(alert["screens"], json!([BUILTIN_SCREENS]));
    let channel = the_channel(&harness).await;
    assert_eq!(channel["id"], BUILTIN_SCREENS);
    assert_eq!(
        (&channel["locked"], &channel["held"], &channel["refused"]),
        (&json!(false), &json!(0), &Value::Null)
    );
    harness
        .rpc("notify.channels.test", json!({"id": BUILTIN_SCREENS}))
        .await;
}

#[tokio::test]
async fn a_secret_that_cannot_be_read_is_said_of_its_channel_and_not_of_the_list() {
    let (harness, _clock, _listener) = harness_with_a_channel().await;
    harness
        .rpc(
            "notify.channels.save",
            json!({"name": "mail", "kind": "email", "password": "a mail password",
                   "email": {"host": "mail.example.net", "port": 587, "starttls": "required",
                             "username": "nocturne", "from": "nocturne@example.net",
                             "to": ["noc@example.net"]}}),
        )
        .await;
    harness
        .app
        .store()
        .with(|conn| conn.execute("UPDATE secrets SET ciphertext = x'00'", []))
        .unwrap();
    let listed = harness.rpc("notify.channels.list", json!({})).await;
    let of = |name: &str| {
        listed
            .as_array()
            .and_then(|all| all.iter().find(|channel| channel["name"] == name))
            .unwrap_or_else(|| panic!("{name} is listed: {listed}"))
    };
    for name in ["hook", "mail"] {
        assert_eq!(of(name)["locked"], false);
        let why = of(name)["refused"].as_str().expect("it says why");
        assert!(why.contains("cannot be decrypted"), "{why}");
    }
    assert_eq!(of("Nocturne screens")["refused"], Value::Null);
}

// ------------------------------------------------------------ the one alert

#[tokio::test(start_paused = true)]
async fn a_vault_left_locked_is_one_alert_and_its_opening_ends_it() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    harness.with_snmp_credential("public").await;
    for host in 1..=2 {
        let address = format!("10.0.0.{host}");
        harness
            .snmp_device(&format!("SW{host}"), &address, agent())
            .await;
    }
    lock(&harness).await;
    held::watch(&harness.app).expect("looked at");
    tokio::time::sleep(9 * MINUTES).await;
    held::watch(&harness.app).expect("looked at");
    assert!(
        harness.open_alerts().is_empty(),
        "the minutes before the password wake nobody"
    );

    for _ in 0..4 {
        tokio::time::sleep(2 * MINUTES).await;
        held::watch(&harness.app).expect("looked at");
    }
    let alerts = harness.open_alerts();
    assert_eq!(alerts.len(), 1, "{alerts:#?}");
    assert_eq!(alerts[0].title, "The vault is locked");
    assert_eq!(alerts[0].count, 1, "one locking, seen once");
    assert!(
        alerts[0].detail.contains("2 devices are not read"),
        "{}",
        alerts[0].detail
    );

    // Somebody who knows closes it. It is not raised again every 15 s.
    harness
        .rpc("alerts.resolve", json!({"id": alerts[0].id}))
        .await;
    tokio::time::sleep(MINUTES).await;
    held::watch(&harness.app).expect("looked at");
    assert!(harness.open_alerts().is_empty(), "they have been told");

    // The next locking is another matter, also when it was opened and locked
    // again between two looks, and the opening ends it.
    open(&harness).await;
    harness.rpc("vault.lock", json!({})).await;
    held::watch(&harness.app).expect("looked at");
    tokio::time::sleep(11 * MINUTES).await;
    held::watch(&harness.app).expect("looked at");
    assert_eq!(harness.open_alerts().len(), 1);
    open(&harness).await;
    held::watch(&harness.app).expect("looked at");
    assert!(harness.open_alerts().is_empty());
    assert!(
        harness
            .all_alerts()
            .iter()
            .all(|alert| alert.state == AlertState::Resolved)
    );
}

/// The test above looks when it wants to. Here nobody does anything but lock
/// and unlock.
#[tokio::test(start_paused = true)]
async fn the_alert_for_a_locked_vault_comes_and_goes_by_itself() {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    harness.with_snmp_credential("public").await;
    harness.snmp_device("SW1", "10.0.0.1", agent()).await;
    lock(&harness).await;
    scheduler::spawn(&harness.app);
    run_for(9 * 60).await;
    assert!(harness.open_alerts().is_empty());
    run_for(2 * 60).await;
    assert_eq!(harness.open_alerts().len(), 1);
    open(&harness).await;
    run_for(2).await;
    assert!(harness.open_alerts().is_empty(), "within seconds");
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn nothing_is_said_of_a_locked_vault_that_nothing_waits_for() {
    let harness = Harness::new().await;
    // Only echoes, and those need no password.
    harness.device("SW1", "10.0.0.1", json!({})).await;
    lock(&harness).await;
    held::watch(&harness.app).expect("looked at");
    tokio::time::sleep(30 * MINUTES).await;
    held::watch(&harness.app).expect("looked at");
    assert!(harness.all_alerts().is_empty());
    let status = harness.rpc("monitor.status", json!({})).await;
    assert_eq!(status["problems"], json!([]), "{status:#}");
}

/// The rules leave a check behind the lock to the one alert, so whatever a
/// check waits for has to be in it.
#[tokio::test(start_paused = true)]
async fn what_waits_for_the_vault_is_what_somebody_watches_with_a_secret() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    let id = harness
        .device(
            "SW1",
            "10.0.0.1",
            json!({"transport": "none", "credential_id": harness.credential_id}),
        )
        .await;
    lock(&harness).await;
    let waits = || {
        held::Blind::of(&harness.app)
            .expect("the store answers")
            .devices
    };
    assert_eq!(waits(), 0, "it is pinged, and that needs no password");

    let check = harness
        .check_on(&id, "agent", json!({"kind": "snmp"}), json!({}))
        .await;
    assert_eq!(harness.run_check(&check).await.state.code, "vault_locked");
    assert_eq!(waits(), 1, "one object is asked of its agent");

    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"enabled": false}}),
        )
        .await;
    assert_eq!(waits(), 0, "nothing is read, locked or not");
}

#[tokio::test(start_paused = true)]
async fn the_status_names_the_one_cause_and_not_every_device_it_is_the_cause_for() {
    let harness = Harness::new().await;
    harness.with_snmp_credential("public").await;
    for host in 1..=3 {
        let address = format!("10.0.0.{host}");
        harness
            .snmp_device(&format!("SW{host}"), &address, agent())
            .await;
    }
    lock(&harness).await;
    let status = harness.rpc("monitor.status", json!({})).await;
    let problems = status["problems"].as_array().expect("problems");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert_eq!(problems[0]["kind"], json!("vault_locked"));
    assert_eq!(problems[0]["count"], json!(3));
    assert!(
        problems[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("3 devices are not read")),
        "{problems:#?}"
    );
}
