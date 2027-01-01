//! Where a notification may go, and where it may not.
//!
//! A webhook URL is usually the receiver's token (Slack, Teams, Discord, most
//! generic receivers), and an e-mail channel holds a mail account's password.
//! These tests are about the paths along which either could reach somebody
//! nobody meant to give it to: a proxy the environment names, a redirect,
//! plain `http://`, a log-in on a session that is not encrypted, an answer
//! that quotes the URL back, a kind change that hands a URL to a mail
//! server. Each listener here is on loopback and records what reached it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::listeners;
use super::notifications::{Answer, answering, listen, smtp_relay};
use crate::db::{channel_secret_id, collections::CHANNELS};
use crate::model::{Alert, Channel, ChannelKind, EmailSettings, Severity};
use crate::notify::{self, Stage};
use crate::testing::{Harness, ManualClock};

fn alert() -> Alert {
    Alert {
        id: "a1".into(),
        rule_name: "Device down".into(),
        severity: Severity::Critical,
        title: "Device down — CORE1".into(),
        dedup_key: "rule:builtin.device_down:dev1:".into(),
        ..Alert::default()
    }
}

fn stored(harness: &Harness, id: &Value) -> Channel {
    harness
        .app
        .store()
        .get(CHANNELS, id.as_str().expect("an id"))
        .expect("the store answers")
        .expect("the channel is stored")
}

fn vault(harness: &Harness, id: &Value) -> Option<String> {
    harness
        .app
        .vault()
        .get(&channel_secret_id(id.as_str().expect("an id")))
        .expect("the vault answers")
        .map(|secret| secret.to_string())
}

/// The refusal of a save, with the field it is about.
async fn refused(harness: &Harness, params: Value) -> (String, Option<Value>) {
    let error = harness
        .app
        .rpc("notify.channels.save", params.clone())
        .await
        .expect_err(&format!("{params} should be refused"));
    assert_eq!(error.code, "invalid", "{params}: {error}");
    (
        error.message,
        error.details.map(|details| details["field"].clone()),
    )
}

// ------------------------------------------------------------------ proxy

/// Set in the environment of the process
/// `a_webhook_goes_straight_to_its_receiver_whatever_proxy_the_environment_names`
/// starts this binary in.
const BEHIND_A_PROXY: &str = "NOCTURNE_TEST_MONITOR_BEHIND_A_PROXY";

// The environment is the process's, and changing it under tests that run
// side by side is not something a test may do, so the proxy variables are
// set for a process of their own: this binary, started again to run
// `behind_a_proxy` alone. This one plays the proxy, and notes who comes to
// it.
#[test]
fn a_webhook_goes_straight_to_its_receiver_whatever_proxy_the_environment_names() {
    use std::io::Read;
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
    proxy
        .set_nonblocking(true)
        .expect("a listener that does not wait");
    let address = format!("http://{}", proxy.local_addr().expect("an address"));
    let scratch = tempfile::tempdir().expect("a temporary directory");
    let printed = scratch.path().join("output");
    let output = std::fs::File::create(&printed).expect("a file for the output");
    let mut child = std::process::Command::new(std::env::current_exe().expect("this binary"))
        .args([
            "--exact",
            "tests::delivery::behind_a_proxy",
            "--include-ignored",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(BEHIND_A_PROXY, "1")
        .env("HTTP_PROXY", &address)
        .env("http_proxy", &address)
        .env("HTTPS_PROXY", &address)
        .env("https_proxy", &address)
        .env("ALL_PROXY", &address)
        .env("all_proxy", &address)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .stdout(output.try_clone().expect("the file, twice"))
        .stderr(output)
        .spawn()
        .expect("this binary starts again");
    let mut asked = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(120);
    let status = loop {
        while let Ok((mut stream, _)) = proxy.accept() {
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut first = [0u8; 512];
            let read = stream.read(&mut first).unwrap_or(0);
            asked.push(
                String::from_utf8_lossy(&first[..read])
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string(),
            );
        }
        if let Some(status) = child.try_wait().expect("the child can be waited for") {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the channels behind the proxy never finished");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let printed = std::fs::read_to_string(&printed).unwrap_or_default();
    assert!(
        asked.is_empty(),
        "a webhook went to a proxy nobody configured for it, and told it where it was going: {asked:?}\n{printed}"
    );
    assert!(
        status.success(),
        "the channels behind the proxy did not deliver ({status}):\n{printed}"
    );
}

#[tokio::test]
#[ignore = "started by a_webhook_goes_straight_to_its_receiver_whatever_proxy_the_environment_names, in a process whose environment names a proxy"]
async fn behind_a_proxy() {
    if std::env::var_os(BEHIND_A_PROXY).is_none() {
        return;
    }
    let harness = Harness::new().await;

    // Over http://, where a proxy is handed the whole URL, token and all.
    let listener = listen(vec![]).await;
    let plain = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "lan", "kind": "webhook", "url": listener.url, "own_network": true}),
        )
        .await;
    let sent = harness
        .rpc("notify.channels.test", json!({"id": plain["id"]}))
        .await;
    assert_eq!(sent["sent"], true, "{sent}");
    assert_eq!(listener.requests()[0].0, "/hooks/T000/B111/verysecrettoken");

    // Over https://, where a proxy is asked to CONNECT to the receiver. The
    // receiver here closes every connection, so the delivery fails at the
    // handshake: what matters is where it went, which the parent sees.
    let closing = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = closing.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = closing.accept().await {
            drop(stream);
        }
    });
    let secure = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hosted", "kind": "slack",
                   "url": format!("https://127.0.0.1:{port}/services/T0/B0/hidden")}),
        )
        .await;
    let _ = notify::deliver(
        &harness.app,
        &stored(&harness, &secure["id"]),
        &alert(),
        Stage::Firing,
    )
    .await;
}

/// Nothing an RPC can do makes the client fail to build, so this asks the
/// function that builds it. The library's default client, which used to
/// stand in for one that could not be built, follows the proxy the
/// environment names and up to ten redirects.
#[test]
fn a_webhook_client_that_cannot_be_built_is_not_replaced_by_one_that_uses_a_proxy() {
    let _ = crate::crypto_provider();
    // A TLS configuration of a kind the library does not know is a builder
    // that refuses to build.
    let unbuildable = reqwest::Client::builder().tls_backend_preconfigured(());
    assert!(
        notify::webhook_client(unbuildable).is_none(),
        "no client, so the delivery fails and says so"
    );
    assert!(notify::webhook_client(reqwest::Client::builder()).is_some());
}

// --------------------------------------------------------------- redirects

#[tokio::test]
async fn a_redirect_is_not_followed_and_the_test_says_where_it_pointed() {
    let harness = Harness::new().await;
    // Where the receiver points: it would take anything it was sent.
    let elsewhere = listen(vec![]).await;
    let moved = format!("{}/moved", elsewhere.url);
    let redirect = Answer {
        status: 307,
        headers: vec![("Location".into(), moved.clone())],
        // Receivers repeat the new address in the body as often as not.
        body: format!("Moved to {moved}"),
    };
    let hook = answering(vec![redirect.clone(), redirect.clone(), redirect]).await;
    let channel = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "moved", "kind": "slack", "url": hook.url, "own_network": true}),
        )
        .await;

    let error = harness
        .app
        .rpc("notify.channels.test", json!({"id": channel["id"]}))
        .await
        .expect_err("a redirect is not a delivery");
    assert_eq!(error.code, "unavailable");
    for words in ["HTTP 307", "redirect", "127.0.0.1", "not followed"] {
        assert!(error.message.contains(words), "{words}: {error}");
    }
    assert!(
        !error.message.contains("verysecrettoken") && !error.message.contains("/moved"),
        "the host it pointed to, never the address: {error}"
    );
    assert!(
        elsewhere.requests().is_empty(),
        "the alert went to the URL that was given and nowhere else: {:?}",
        elsewhere.requests()
    );
    assert_eq!(
        hook.requests().len(),
        3,
        "each attempt went to the receiver"
    );
    let recorded = stored(&harness, &channel["id"])
        .last_error
        .unwrap_or_default();
    assert!(recorded.contains("HTTP 307"), "{recorded}");
    assert!(!recorded.contains("verysecrettoken"), "{recorded}");
}

// ---------------------------------------------------------- plain http://

#[tokio::test]
async fn a_webhook_over_plain_http_is_refused_unless_its_receiver_is_on_your_own_network() {
    let harness = Harness::new().await;

    let (message, field) = refused(
        &harness,
        json!({"name": "lan", "kind": "webhook",
               "url": "http://192.0.2.7:8080/hooks/verysecrettoken"}),
    )
    .await;
    assert_eq!(field, Some(json!("url")), "{message}");
    assert!(
        message.contains("http://") && message.contains("own network"),
        "{message}"
    );
    assert!(
        !message.contains("verysecrettoken") && !message.contains("192.0.2.7"),
        "a refusal never repeats the URL: {message}"
    );

    // A user name or a password in an http:// URL goes in the clear on any
    // network, the person's own included.
    for url in [
        "http://noc:secret-pw@192.0.2.7/hook",
        "http://noc@192.0.2.7/hook",
    ] {
        let (message, field) = refused(
            &harness,
            json!({"name": "lan", "kind": "webhook", "url": url, "own_network": true}),
        )
        .await;
        assert_eq!(field, Some(json!("url")), "{message}");
        assert!(message.contains("user name or password"), "{message}");
        assert!(!message.contains("secret-pw"), "{message}");
    }
    // Every installation has the built-in screen channel from its first
    // start; what is compared is everything else.
    let stored: Vec<Value> = harness
        .rpc("notify.channels.list", json!({}))
        .await
        .as_array()
        .expect("a list")
        .iter()
        .filter(|channel| channel["id"] != notify::BUILTIN_SCREENS)
        .cloned()
        .collect();
    assert_eq!(stored, Vec::<Value>::new(), "a refused save stores nothing");

    // Marked as being on the person's own network, it is kept, and says so.
    let lan = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "lan", "kind": "webhook",
                   "url": "http://192.0.2.7:8080/hooks/verysecrettoken", "own_network": true}),
        )
        .await;
    assert_eq!(lan["own_network"], true);
    // https:// needs no such mark.
    let hosted = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hosted", "kind": "slack",
                   "url": "https://hooks.example.net/services/T0/B0/verysecrettoken"}),
        )
        .await;
    assert_eq!(hosted["own_network"], false);

    // Taking the mark away while the stored URL is http:// is refused like
    // giving the URL without it, and changes nothing.
    let (message, field) = refused(
        &harness,
        json!({"id": lan["id"], "name": "renamed", "kind": "webhook", "own_network": false}),
    )
    .await;
    assert_eq!(field, Some(json!("url")), "{message}");
    let kept: Value = harness
        .app
        .store()
        .get(CHANNELS, lan["id"].as_str().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(
        (&kept["name"], &kept["own_network"]),
        (&json!("lan"), &json!(true))
    );
    assert_eq!(
        vault(&harness, &lan["id"]).as_deref(),
        Some("http://192.0.2.7:8080/hooks/verysecrettoken")
    );
    // And a new http:// URL given to the https:// channel is refused without
    // overwriting the URL it has.
    refused(
        &harness,
        json!({"id": hosted["id"], "name": "hosted", "kind": "slack",
               "url": "http://192.0.2.7/elsewhere"}),
    )
    .await;
    assert_eq!(
        vault(&harness, &hosted["id"]).as_deref(),
        Some("https://hooks.example.net/services/T0/B0/verysecrettoken")
    );
}

#[tokio::test]
async fn a_url_is_trimmed_when_saved_and_one_stored_untrimmed_before_still_works() {
    let harness = Harness::new().await;
    let saved = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hosted", "kind": "slack",
                   "url": "  https://hooks.example.net/services/T0/B0/x \n"}),
        )
        .await;
    assert_eq!(
        vault(&harness, &saved["id"]).as_deref(),
        Some("https://hooks.example.net/services/T0/B0/x")
    );
    let (message, field) = refused(
        &harness,
        json!({"name": "typo", "kind": "slack", "url": "https://hooks.example.net/services/T0 /B0"}),
    )
    .await;
    assert_eq!(field, Some(json!("url")), "{message}");

    // Saves used to keep what was pasted, a newline included, and the URL
    // parser has always ignored it. Such a channel keeps working.
    let listener = listen(vec![]).await;
    harness
        .app
        .vault()
        .put(&channel_secret_id("old"), &format!("{}\n", listener.url))
        .unwrap();
    let old = Channel {
        id: "old".into(),
        name: "old LAN hook".into(),
        kind: ChannelKind::Webhook,
        enabled: true,
        own_network: true,
        has_secret: true,
        ..Channel::default()
    };
    harness.app.store().put(CHANNELS, "old", &old).unwrap();
    let sent = harness
        .rpc("notify.channels.test", json!({"id": "old"}))
        .await;
    assert_eq!(sent["sent"], true, "{sent}");
    assert_eq!(listener.requests().len(), 1);
}

/// A channel saved before the rule existed: a webhook over http:// that
/// nobody marked as being on their own network.
fn stored_before_the_rule(harness: &Harness, id: &str, url: &str) {
    harness
        .app
        .vault()
        .put(&channel_secret_id(id), url)
        .expect("the vault takes it");
    let mut document = serde_json::to_value(Channel {
        id: id.into(),
        name: "old LAN hook".into(),
        kind: ChannelKind::Webhook,
        enabled: true,
        min_severity: Severity::Info,
        has_secret: true,
        ..Channel::default()
    })
    .expect("a document");
    document
        .as_object_mut()
        .expect("an object")
        .remove("own_network");
    harness
        .app
        .store()
        .put(CHANNELS, id, &document)
        .expect("the store takes it");
}

#[tokio::test]
async fn a_channel_stored_before_the_rule_is_not_sent_to_and_its_test_and_each_delivery_say_why() {
    let harness = Harness::new().await;
    let listener = listen(vec![]).await;
    stored_before_the_rule(&harness, "old", &listener.url);

    let error = harness
        .app
        .rpc("notify.channels.test", json!({"id": "old"}))
        .await
        .expect_err("nothing may be sent");
    assert_eq!(error.code, "unavailable");
    assert!(error.message.starts_with("nothing was sent"), "{error}");
    assert!(
        error.message.contains("http://") && error.message.contains("own network"),
        "{error}"
    );
    assert!(!error.message.contains("verysecrettoken"), "{error}");

    // Each delivery the same: nothing goes out, and the channel says why.
    harness
        .rpc(
            "alerts.raise",
            json!({"severity": "critical", "title": "Something", "dedup_key": "k1"}),
        )
        .await;
    let mut logged = Vec::new();
    for _ in 0..250 {
        logged = harness
            .app
            .store()
            .log_query(&nocturne_app::store::LogQuery {
                limit: Some(500),
                ..Default::default()
            })
            .unwrap()
            .into_iter()
            .filter(|entry| entry.stream == "event")
            .map(|entry| entry.message)
            .filter(|message| message.contains("old LAN hook"))
            .collect::<Vec<_>>();
        if logged.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(logged.len(), 2, "the test and the alert: {logged:?}");
    for message in &logged {
        assert!(message.starts_with("Nothing was sent to"), "{message}");
        assert!(message.contains("own network"), "{message}");
        assert!(!message.contains("verysecrettoken"), "{message}");
    }
    // The audit trail does not say a test message went out either.
    let audited: Vec<String> = harness
        .app
        .store()
        .log_query(&nocturne_app::store::LogQuery {
            limit: Some(500),
            ..Default::default()
        })
        .unwrap()
        .into_iter()
        .filter(|entry| entry.stream == "audit" && entry.source == "notify.channel.test")
        .map(|entry| entry.message)
        .collect();
    assert_eq!(
        audited,
        ["A test message to `old LAN hook` was not sent"],
        "{audited:?}"
    );
    let channel = stored(&harness, &json!("old"));
    assert!(
        channel
            .last_error
            .as_deref()
            .is_some_and(|error| error.starts_with("nothing was sent")),
        "{channel:?}"
    );
    assert!(listener.requests().is_empty(), "{:?}", listener.requests());
}

/// A channel as `notify.channels.list` answers it.
async fn listed(harness: &Harness, id: &str) -> Value {
    harness
        .rpc("notify.channels.list", json!({}))
        .await
        .as_array()
        .expect("a list")
        .iter()
        .find(|channel| channel["id"] == id)
        .cloned()
        .expect("the channel is listed")
}

/// What a person sees of such a channel after an upgrade, before any alert
/// is lost, and what they do about it: open it, tick the box and save,
/// without typing the URL again — the form never shows it and sends none.
/// Saves used to keep a pasted URL as it was, a newline included, so the
/// stored URL may end in one.
#[tokio::test]
async fn a_channel_stored_before_the_rule_sends_again_once_its_receiver_is_marked_as_on_your_own_network()
 {
    let harness = Harness::new().await;
    for (id, ending) in [("old", ""), ("pasted", "\n")] {
        let listener = listen(vec![]).await;
        stored_before_the_rule(&harness, id, &format!("{}{ending}", listener.url));

        // The list says it sends nothing, and what to do, before anything
        // was tried.
        let before = listed(&harness, id).await;
        let refused = before["refused"].as_str().unwrap_or_default();
        assert!(
            refused.contains("http://") && refused.contains("own network"),
            "{id}: {before}"
        );
        assert!(!refused.contains("verysecrettoken"), "{id}: {before}");
        harness
            .app
            .rpc("notify.channels.test", json!({"id": id}))
            .await
            .expect_err("nothing may be sent yet");

        // What the channel form sends when only the box changed.
        let saved = harness
            .app
            .rpc(
                "notify.channels.save",
                json!({"id": id, "name": "old LAN hook", "kind": "webhook", "enabled": true,
                       "min_severity": "info", "own_network": true}),
            )
            .await
            .unwrap_or_else(|error| panic!("{id}: ticking the box is the remedy: {error}"));
        assert_eq!(saved["own_network"], true, "{id}");
        // The refusal the test recorded was about the channel as it was:
        // left there, it would tell the person to do what they just did.
        assert_eq!(saved["last_error"], Value::Null, "{id}: {saved}");
        assert_eq!(listed(&harness, id).await["refused"], Value::Null, "{id}");

        let sent = harness.rpc("notify.channels.test", json!({"id": id})).await;
        assert_eq!(sent["sent"], true, "{id}: {sent}");
        assert_eq!(listener.requests().len(), 1, "{id}");
    }
    // A channel that breaks no rule is listed with nothing refused.
    let hosted = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "hosted", "kind": "slack",
                   "url": "https://hooks.example.net/services/T0/B0/x"}),
        )
        .await;
    let hosted = listed(&harness, hosted["id"].as_str().unwrap()).await;
    assert_eq!(hosted["refused"], Value::Null, "{hosted}");
}

/// What the page says beside a channel: when it last worked, and what has
/// been wrong since. "It worked until Tuesday" is how a person finds out what
/// changed on Tuesday, so a failure may not take that away, and a notice that
/// goes out has to end the error.
#[tokio::test]
async fn a_failure_keeps_when_a_channel_last_worked_and_the_next_notice_that_goes_out_ends_the_error()
 {
    let clock = Arc::new(ManualClock::new(crate::testing::epoch()));
    let harness = Harness::with_clock(clock.clone()).await;
    let listener = listen(vec![]).await;
    stored_before_the_rule(&harness, "old", &listener.url);
    let id = json!("old");
    let worked = harness.now();
    let mut channel = stored(&harness, &id);
    channel.last_sent_at = Some(worked);
    harness.app.store().put(CHANNELS, "old", &channel).unwrap();

    clock.advance(Duration::from_secs(3 * 86_400));
    harness
        .app
        .rpc("notify.channels.test", json!({"id": "old"}))
        .await
        .expect_err("nothing may be sent");
    let failing = stored(&harness, &id);
    assert!(failing.last_error.is_some(), "{failing:?}");
    assert_eq!(failing.last_sent_at, Some(worked), "{failing:?}");

    // The remedy, put straight into the store: a save drops the refusal by
    // itself, and here it is the delivery that has to.
    harness
        .app
        .store()
        .put(
            CHANNELS,
            "old",
            &Channel {
                own_network: true,
                ..failing
            },
        )
        .unwrap();
    clock.advance(Duration::from_secs(60));
    harness
        .rpc("notify.channels.test", json!({"id": "old"}))
        .await;
    assert_eq!(listener.requests().len(), 1);
    let working = stored(&harness, &id);
    assert_eq!(working.last_error, None, "{working:?}");
    assert_eq!(working.last_sent_at, Some(harness.now()), "{working:?}");
}

/// Three attempts take a while, and a person can rename the channel or delete
/// it meanwhile. The event log is read beside the list of channels, and the
/// name a delivery set out with is no longer in it.
#[tokio::test]
async fn a_failure_is_logged_by_the_name_the_channel_has_by_then_and_not_at_all_once_it_is_deleted()
{
    let harness = Harness::new().await;
    for id in ["renamed", "deleted"] {
        stored_before_the_rule(&harness, id, "http://hooks.example.net/T0/verysecrettoken");
    }
    crate::alerts::fire(
        &harness.app,
        &crate::alerts::AlertSpec {
            dedup_key: "k1".into(),
            severity: Severity::Critical,
            title: "Something".into(),
            ..Default::default()
        },
        harness.now(),
    )
    .unwrap();
    // On a runtime of one thread: both deliveries have been given their copy
    // of the channel, and neither has begun.
    let store = harness.app.store();
    let renamed = Channel {
        name: "NOC pager".into(),
        ..stored(&harness, &json!("renamed"))
    };
    store.put(CHANNELS, "renamed", &renamed).unwrap();
    store.delete(CHANNELS, "deleted").unwrap();

    let logged = || -> Vec<String> {
        store
            .log_query(&nocturne_app::store::LogQuery {
                stream: Some("event".into()),
                limit: Some(500),
                ..Default::default()
            })
            .unwrap()
            .into_iter()
            .map(|entry| entry.message)
            .filter(|message| message.starts_with("Nothing was sent to"))
            .collect()
    };
    let deadline = listeners::soon();
    while logged().is_empty() {
        assert!(Instant::now() < deadline, "the refusal was never logged");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Long enough for the other to have been logged beside it.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let logged = logged();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(logged[0].contains("`NOC pager`"), "{logged:?}");
    assert!(
        store.get::<Value>(CHANNELS, "deleted").unwrap().is_none(),
        "what became of its last notice does not bring a channel back"
    );
}

/// On the virtual clock: nothing here touches the network once the rule
/// holds, so the clock moves only if `deliver_with_retries` sleeps.
#[tokio::test(start_paused = true)]
async fn a_refusal_is_not_tried_again() {
    let harness = Harness::new().await;
    // A port nobody listens on: before the rule, three refused connections.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    stored_before_the_rule(&harness, "old", &format!("http://127.0.0.1:{port}/hook"));

    let started = harness.now();
    let error = harness
        .app
        .rpc("notify.channels.test", json!({"id": "old"}))
        .await
        .expect_err("nothing may be sent");
    assert!(error.message.starts_with("nothing was sent"), "{error}");
    assert_eq!(
        harness.now() - started,
        0,
        "the channel as stored decides it, and another attempt would find the same"
    );
}

// ------------------------------------------------------------ the answer

#[tokio::test]
async fn an_answer_that_repeats_the_url_is_not_quoted_in_the_error() {
    let harness = Harness::new().await;
    // Express and many others answer a POST to an unknown path like this.
    let echo = answering(vec![Answer {
        status: 404,
        headers: Vec::new(),
        body: "Cannot POST /hooks/T000/B111/verysecrettoken".into(),
    }])
    .await;
    let channel = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "echo", "kind": "webhook", "url": echo.url, "own_network": true}),
        )
        .await;
    let error = notify::deliver(
        &harness.app,
        &stored(&harness, &channel["id"]),
        &alert(),
        Stage::Firing,
    )
    .await
    .expect_err("a 404 is a failure")
    .to_string();
    assert!(error.contains("HTTP 404"), "{error}");
    assert!(!error.contains("verysecrettoken"), "{error}");

    // An answer that does not is quoted: it is what says what is wrong.
    let terse = answering(vec![Answer {
        status: 400,
        headers: Vec::new(),
        body: "invalid_payload".into(),
    }])
    .await;
    let channel = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "terse", "kind": "slack", "url": terse.url, "own_network": true}),
        )
        .await;
    let error = notify::deliver(
        &harness.app,
        &stored(&harness, &channel["id"]),
        &alert(),
        Stage::Firing,
    )
    .await
    .expect_err("a 400 is a failure")
    .to_string();
    assert!(error.contains("HTTP 400: invalid_payload"), "{error}");
}

// ------------------------------------------------------------------ kinds

#[tokio::test]
async fn a_webhook_channel_cannot_become_an_email_one_and_hand_its_url_to_a_mail_server() {
    let harness = Harness::new().await;
    let hook = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "NOC Slack", "kind": "slack",
                   "url": "https://hooks.example.net/services/T0/B0/verysecrettoken"}),
        )
        .await;
    let (message, field) = refused(
        &harness,
        json!({"id": hook["id"], "name": "NOC Slack", "kind": "email",
               "email": {"host": "smtp.example.net", "port": 587, "starttls": "required",
                         "username": "noc", "from": "n@example.net", "to": ["noc@example.net"]}}),
    )
    .await;
    assert_eq!(field, Some(json!("kind")), "{message}");
    assert_eq!(stored(&harness, &hook["id"]).kind, ChannelKind::Slack);

    // Among the URL kinds it is the same secret, posted to the same place.
    let teams = harness
        .rpc(
            "notify.channels.save",
            json!({"id": hook["id"], "name": "NOC Slack", "kind": "teams"}),
        )
        .await;
    assert_eq!(teams["kind"], "teams");
}

#[tokio::test]
async fn a_refused_save_writes_nothing_not_even_the_secret() {
    let harness = Harness::new().await;
    let hook = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "NOC Slack", "kind": "slack",
                   "url": "https://hooks.example.net/services/T0/B0/verysecrettoken"}),
        )
        .await;
    // Clearing the URL of a webhook channel is refused: it could send
    // nothing without one. Refused before the vault is touched.
    let (_, field) = refused(
        &harness,
        json!({"id": hook["id"], "name": "NOC Slack", "kind": "slack", "url": ""}),
    )
    .await;
    assert_eq!(
        vault(&harness, &hook["id"]).as_deref(),
        Some("https://hooks.example.net/services/T0/B0/verysecrettoken"),
        "the channel keeps the URL it had"
    );
    assert!(stored(&harness, &hook["id"]).has_secret);
    assert_eq!(field, Some(json!("url")));
}

// ------------------------------------------------------------------ e-mail

fn email(starttls: &str, username: &str) -> Value {
    json!({"host": "smtp.example.net", "port": 25, "starttls": starttls, "username": username,
           "from": "nocturne@example.net", "to": ["noc@example.net"]})
}

#[tokio::test]
async fn an_email_channel_is_never_saved_to_log_in_without_encryption() {
    let harness = Harness::new().await;
    for (params, what) in [
        (
            json!({"name": "mail", "kind": "email", "password": "hunter2",
                   "email": email("never", "noc")}),
            "a password with STARTTLS never",
        ),
        (
            json!({"name": "mail", "kind": "email", "password": "hunter2",
                   "email": email("never", "")}),
            "a password with STARTTLS never, even without a user name",
        ),
        (
            json!({"name": "mail", "kind": "email", "email": email("never", "noc")}),
            "a log-in with STARTTLS never",
        ),
    ] {
        let (message, field) = refused(&harness, params).await;
        assert_eq!(field, Some(json!("starttls")), "{what}: {message}");
        assert!(message.contains("STARTTLS"), "{what}: {message}");
        assert!(!message.contains("hunter2"), "{what}: {message}");
    }

    // A relay that takes mail from this machine without a log-in is fine.
    let open = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "relay", "kind": "email", "email": email("never", "")}),
        )
        .await;
    assert_eq!(open["has_secret"], false);

    // A stored password counts as much as one given: switching a channel
    // that logs in to `never` is refused, and leaves it as it was.
    let mail = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "mail", "kind": "email", "password": "hunter2",
                   "email": email("auto", "noc")}),
        )
        .await;
    let (_, field) = refused(
        &harness,
        json!({"id": mail["id"], "name": "mail", "kind": "email", "email": email("never", "noc")}),
    )
    .await;
    assert_eq!(field, Some(json!("starttls")));
    assert_eq!(
        stored(&harness, &mail["id"])
            .email
            .map(|email| email.starttls)
            .as_deref(),
        Some("auto")
    );
    assert_eq!(vault(&harness, &mail["id"]).as_deref(), Some("hunter2"));
}

#[tokio::test]
async fn an_email_channel_does_not_log_in_to_a_server_that_offers_no_starttls() {
    let harness = Harness::new().await;
    let (address, seen) = smtp_relay().await;
    let channel = harness
        .rpc(
            "notify.channels.save",
            json!({"name": "NOC mail", "kind": "email", "password": "hunter2",
                   "email": {"host": address.ip().to_string(), "port": address.port(),
                             "starttls": "auto", "username": "noc",
                             "from": "nocturne@example.net", "to": ["noc@example.net"]}}),
        )
        .await;
    let error = harness
        .app
        .rpc("notify.channels.test", json!({"id": channel["id"]}))
        .await
        .expect_err("it may not log in, so it does not send");
    assert_eq!(error.code, "unavailable");
    for words in ["does not offer STARTTLS", "did not log in"] {
        assert!(error.message.contains(words), "{words}: {error}");
    }
    let lines = seen.lock().clone();
    assert!(
        lines.iter().any(|line| line == "EHLO nocturne"),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("AUTH")),
        "the password never crossed the network: {lines:?}"
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("MAIL FROM")),
        "and nothing was sent: {lines:?}"
    );
}

/// An e-mail channel saved before the rule, set never to use STARTTLS and to
/// log in. Its password would cross the network as base64, so nothing is
/// sent, not even a greeting to the server, and its test says why at once.
#[tokio::test]
async fn an_email_channel_stored_to_log_in_without_encryption_is_not_sent_to_and_says_why() {
    let harness = Harness::new().await;
    let (address, seen) = smtp_relay().await;
    harness
        .app
        .vault()
        .put(&channel_secret_id("old-mail"), "hunter2")
        .expect("the vault takes it");
    let old = Channel {
        id: "old-mail".into(),
        name: "old mail".into(),
        kind: ChannelKind::Email,
        enabled: true,
        email: Some(EmailSettings {
            host: address.ip().to_string(),
            port: address.port(),
            starttls: "never".into(),
            username: "noc".into(),
            from: "nocturne@example.net".into(),
            to: vec!["noc@example.net".into()],
        }),
        has_secret: true,
        ..Channel::default()
    };
    harness.app.store().put(CHANNELS, "old-mail", &old).unwrap();
    let before = listed(&harness, "old-mail").await;
    assert!(
        before["refused"]
            .as_str()
            .is_some_and(|why| why.contains("STARTTLS")),
        "the list says so before anything is tried: {before}"
    );

    let started = Instant::now();
    let error = harness
        .app
        .rpc("notify.channels.test", json!({"id": "old-mail"}))
        .await
        .expect_err("it may not log in, so it sends nothing");
    assert_eq!(error.code, "unavailable");
    assert!(error.message.starts_with("nothing was sent"), "{error}");
    assert!(error.message.contains("STARTTLS"), "{error}");
    assert!(!error.message.contains("hunter2"), "{error}");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the channel as stored decides it, so it is not tried again"
    );
    assert!(
        seen.lock().is_empty(),
        "the server was not even greeted: {:?}",
        seen.lock()
    );
    let last_error = stored(&harness, &json!("old-mail")).last_error;
    assert!(
        last_error.as_deref().is_some_and(
            |error| error.starts_with("nothing was sent") && error.contains("STARTTLS")
        ),
        "{last_error:?}"
    );
}
