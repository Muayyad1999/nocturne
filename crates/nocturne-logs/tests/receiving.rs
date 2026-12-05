//! Receiving: real datagrams and real connections into a real receiver.

mod support;

use nocturne_app::collect;
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use support::*;

/// What a Catalyst sends with `logging host` configured: facility local7
/// (the IOS default) and the severity of the message itself, 187 = 23 * 8 + 3.
const IOS_LINK_DOWN: &str = "<187>45: *Mar  1 00:12:10.001: %LINK-3-UPDOWN: Interface GigabitEthernet1/0/3, changed state to down";
const RFC5424: &str = "<34>1 2026-11-13T09:13:01.123Z SW1 sshd 1234 ID47 [exampleSDID@32473 iut=\"3\"] Accepted publickey for admin from 10.0.0.5 port 54321";
const ROUTEROS: &str =
    "<30>Nov 13 09:13:01 MikroTik system,info,account user admin logged in from 10.0.0.5 via ssh";
const NO_PRIORITY: &str =
    "*Mar  1 00:12:02.123: %SYS-5-CONFIG_I: Configured from console by admin on vty0 (10.0.0.5)";

#[tokio::test]
async fn udp_lines_in_every_form_are_parsed_stored_and_attributed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    set_address(app, &id, "127.0.0.1").await;
    let (udp, _) = start_receiver(app).await;

    send_udp(
        "127.0.0.1",
        udp,
        &[IOS_LINK_DOWN, RFC5424, ROUTEROS, NO_PRIORITY],
    )
    .await;
    wait_until_settled(app, 4).await;

    let entries = query(app, json!({"device_id": id, "limit": 10})).await;
    assert_eq!(entries.len(), 4, "{entries:#?}");
    // Newest first; they were sent in order over one socket.
    let messages: Vec<&str> = entries
        .iter()
        .map(|entry| entry["message"].as_str().unwrap_or_default())
        .collect();
    assert!(
        messages[3].contains("changed state to down"),
        "the mnemonic is peeled off the message: {messages:#?}"
    );

    let link_down = &entries[3];
    assert_eq!(
        link_down["severity"],
        json!(3),
        "the priority says local7.error, and so does the mnemonic"
    );
    assert_eq!(link_down["body"]["facility"], json!(23));
    assert_eq!(link_down["body"]["facility_name"], json!("local7"));
    assert_eq!(link_down["body"]["mnemonic"], json!("LINK-3-UPDOWN"));
    assert_eq!(link_down["body"]["sequence"], json!(45));
    assert_eq!(link_down["body"]["via"], json!("syslog"));
    assert_eq!(link_down["source"], json!("127.0.0.1"));
    assert_eq!(link_down["device_id"], json!(id));

    let rfc5424 = &entries[2];
    assert_eq!(rfc5424["body"]["app"], json!("sshd"));
    assert_eq!(rfc5424["body"]["host"], json!("SW1"));
    assert_eq!(rfc5424["severity"], json!(2));
    assert_eq!(
        rfc5424["body"]["timestamp"],
        json!("2026-11-13T09:13:01.123Z")
    );

    let routeros = &entries[1];
    assert_eq!(
        routeros["body"]["mnemonic"],
        json!("system-6-account"),
        "RouterOS topics become the same facility-severity-name key a Cisco \
         mnemonic does, so one grouping works for both"
    );
    assert!(
        routeros["message"]
            .as_str()
            .unwrap()
            .contains("logged in from"),
        "{routeros:#}"
    );

    let no_priority = &entries[0];
    assert_eq!(
        no_priority["severity"],
        json!(5),
        "a line without a <PRI> keeps the severity the vendor wrote into its mnemonic"
    );
    assert_eq!(
        no_priority["body"].get("facility"),
        None,
        "and claims no facility"
    );
}

#[tokio::test]
async fn tcp_lines_arrive_with_either_framing_and_a_huge_line_is_bounded() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    set_address(app, &id, "127.0.0.1").await;
    let (_, tcp) = start_receiver(app).await;

    // RFC 6587: newline framing, then octet counting, on one connection.
    let counted = format!("{} {IOS_LINK_DOWN}", IOS_LINK_DOWN.len());
    let huge = format!("<189>{}", "x".repeat(70_000));
    let payload = format!("{RFC5424}\n{counted}{huge}\n");
    send_tcp("127.0.0.1", tcp, payload.as_bytes()).await;
    wait_until_settled(app, 3).await;

    let entries = query(app, json!({"device_id": id, "limit": 10})).await;
    assert_eq!(entries.len(), 3, "{entries:#?}");
    assert!(
        entries[2]["message"]
            .as_str()
            .unwrap()
            .contains("Accepted publickey")
    );
    assert_eq!(entries[1]["body"]["mnemonic"], json!("LINK-3-UPDOWN"));
    let cut = entries[0]["message"].as_str().unwrap();
    assert!(
        (60_000..=65_536).contains(&cut.len()),
        "an endless line is cut, not stored whole or lost: {} bytes",
        cut.len()
    );
}

#[tokio::test]
async fn a_line_nobody_claims_is_kept_with_the_reason_and_the_address_is_listed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    set_address(app, &lab.id("SW1"), "10.99.99.99").await;
    let (udp, _) = start_receiver(app).await;

    send_udp("127.0.0.1", udp, &[IOS_LINK_DOWN]).await;
    wait_until_settled(app, 1).await;

    let entries = query(app, json!({"limit": 10})).await;
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0]["device_id"],
        Value::Null,
        "it is stored, with no device, rather than filed against a guess"
    );

    let sources = app.rpc("logs.sources", Value::Null).await.unwrap();
    let source = &sources.as_array().expect("an array")[0];
    assert_eq!(source["address"], json!("127.0.0.1"));
    assert_eq!(source["count"], json!(1));
    assert_eq!(source["device_id"], Value::Null);
    assert!(
        source["reason"]
            .as_str()
            .unwrap()
            .contains("no device in the inventory has the address"),
        "{source:#}"
    );

    // Giving a device that address fixes the list without waiting for a line.
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    let sources = app.rpc("logs.sources", Value::Null).await.unwrap();
    let source = &sources.as_array().expect("an array")[0];
    assert_eq!(source["device_id"], json!(lab.id("SW1")));
    assert_eq!(source["device"], json!("SW1"));
    assert_eq!(source["reason"], json!(""));
}

#[tokio::test]
async fn unknown_sources_can_be_dropped_and_the_drop_is_still_counted() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let (udp, _) = start_receiver(app).await;
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"unknown_sources": "drop"}}),
    )
    .await
    .unwrap();
    // The settings change restarts the receiver, so ask where it is now.
    let status = wait_for(app, "the receiver to come back", |status| {
        status["syslog"]["listening"]
            .as_array()
            .is_some_and(|l| l.len() == 2)
    })
    .await;
    let udp_now = status["syslog"]["listening"][0]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert_eq!(udp_now, udp, "nothing about the sockets changed");

    send_udp("127.0.0.1", udp, &[IOS_LINK_DOWN]).await;
    let status = wait_until_settled(app, 1).await;
    assert_eq!(status["syslog"]["stored"], json!(0));
    assert_eq!(status["syslog"]["dropped"], json!(1));
    assert!(query(app, json!({"limit": 10})).await.is_empty());

    let sources = app.rpc("logs.sources", Value::Null).await.unwrap();
    assert_eq!(
        sources[0]["dropped"],
        json!(1),
        "an address whose lines are all thrown away is still visible: {sources:#}"
    );
}

#[tokio::test]
async fn the_receiver_stays_off_until_asked_and_says_why_it_cannot_bind() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;

    let status = app.rpc("logs.status", Value::Null).await.unwrap();
    assert_eq!(status["syslog"]["enabled"], json!(false));
    assert_eq!(status["syslog"]["listening"], json!([]));
    assert_eq!(status["syslog"]["error"], Value::Null);
    assert_eq!(
        (
            &status["traps"]["implemented"],
            &status["traps"]["enabled"],
            &status["traps"]["listening"],
            &status["traps"]["error"],
        ),
        (&json!(true), &json!(false), &json!([]), &Value::Null),
        "the trap receiver exists and is off until asked, like this one"
    );
    assert_eq!(
        (
            &status["flows"]["implemented"],
            &status["flows"]["enabled"],
            &status["flows"]["listening"],
            &status["flows"]["error"],
        ),
        (&json!(true), &json!(false), &json!([]), &Value::Null),
        "and so does the flow collector"
    );

    // Hold a port, then ask the receiver for it.
    let taken = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = taken.local_addr().unwrap().port();
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"syslog": {"enabled": true, "udp_port": port, "tcp_port": 0, "bind": "127.0.0.1"}}}),
    )
    .await
    .unwrap();
    let status = wait_for(app, "the receiver to report the clash", |status| {
        !status["syslog"]["error"].is_null()
    })
    .await;
    let error = status["syslog"]["error"].as_str().unwrap();
    assert!(
        error.contains(&port.to_string()) && error.contains("already using it"),
        "the error names the port and what is wrong: {error}"
    );
    assert_eq!(status["syslog"]["enabled"], json!(true));
    assert_eq!(status["syslog"]["listening"], json!([]));

    // An address this machine does not have is refused with advice.
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"syslog": {"bind": "not-an-address"}}}),
    )
    .await
    .unwrap();
    let status = wait_for(app, "the receiver to refuse the address", |status| {
        status["syslog"]["error"]
            .as_str()
            .is_some_and(|error| error.contains("not-an-address"))
    })
    .await;
    assert!(
        status["syslog"]["error"]
            .as_str()
            .unwrap()
            .contains("0.0.0.0"),
        "{status:#}"
    );
}

#[tokio::test]
async fn a_credential_in_a_line_is_replaced_before_the_line_is_stored() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    set_address(app, &id, "127.0.0.1").await;
    let (udp, _) = start_receiver(app).await;

    // IOS logs the command that was typed when `archive log config` is on.
    let line = "<189>46: *Mar  1 00:13:00.000: %PARSER-5-CFGLOG_LOGGEDCMD: User:admin  logged command:snmp-server community Str0ngR0 RO";
    send_udp("127.0.0.1", udp, &[line]).await;
    wait_until_settled(app, 1).await;

    let entries = query(app, json!({"limit": 5})).await;
    let stored = serde_json::to_string(&entries).unwrap();
    assert!(
        !stored.contains("Str0ngR0"),
        "the community string reached the database: {stored}"
    );
    assert!(stored.contains("<secret:"), "{stored}");
    assert!(
        entries[0]["body"]["raw"]
            .as_str()
            .unwrap()
            .contains("<secret:"),
        "the raw line is redacted too, not only the message"
    );
}

#[tokio::test]
async fn attribution_falls_back_to_a_collected_interface_address() {
    if !loopback_alias("127.0.0.2").await {
        eprintln!("skipped: this machine does not allow a second loopback address");
        return;
    }
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    // Managed through one address, logging from another (a loopback the
    // device happens to source syslog from — the usual Cisco behaviour).
    set_address(app, &id, "10.99.99.99").await;
    collect::store(
        app,
        &id,
        Kind::Interfaces,
        vec![json!({"name": "Loopback0", "ipv4": ["127.0.0.2/32"]})],
        "test",
    )
    .unwrap();
    let (udp, _) = start_receiver(app).await;

    send_udp("127.0.0.2", udp, &[IOS_LINK_DOWN]).await;
    wait_until_settled(app, 1).await;

    let entries = query(app, json!({"limit": 5})).await;
    assert_eq!(entries[0]["device_id"], json!(id));
    let sources = app.rpc("logs.sources", Value::Null).await.unwrap();
    assert_eq!(sources[0]["address"], json!("127.0.0.2"));
    assert_eq!(sources[0]["device_id"], json!(id));
}

#[tokio::test]
async fn two_devices_with_one_address_are_refused_rather_than_guessed() {
    let lab = lab(&["SW1", "SW2"]).await;
    let app = &lab.app;
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    set_address(app, &lab.id("SW2"), "127.0.0.1").await;
    let (udp, _) = start_receiver(app).await;

    send_udp("127.0.0.1", udp, &[IOS_LINK_DOWN]).await;
    wait_until_settled(app, 1).await;

    let entries = query(app, json!({"limit": 5})).await;
    assert_eq!(entries[0]["device_id"], Value::Null);
    let sources = app.rpc("logs.sources", Value::Null).await.unwrap();
    let reason = sources[0]["reason"].as_str().unwrap();
    assert!(
        reason.contains("2 devices") && reason.contains("SW1") && reason.contains("SW2"),
        "the reason names both: {reason}"
    );
}

#[tokio::test]
async fn a_line_that_names_an_interface_is_tied_to_that_interface() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    set_address(app, &id, "127.0.0.1").await;
    collect::store(
        app,
        &id,
        Kind::Interfaces,
        vec![
            json!({"name": "GigabitEthernet1/0/3"}),
            json!({"name": "GigabitEthernet1/0/4"}),
        ],
        "test",
    )
    .unwrap();
    let (udp, _) = start_receiver(app).await;

    // The second line names a port this device does not have.
    let elsewhere = IOS_LINK_DOWN.replace("GigabitEthernet1/0/3", "GigabitEthernet9/9/9");
    send_udp("127.0.0.1", udp, &[IOS_LINK_DOWN, &elsewhere]).await;
    wait_until_settled(app, 2).await;

    let tied = query(app, json!({"interface": "Gi1/0/3", "limit": 5})).await;
    assert_eq!(tied.len(), 1, "asked for in the short spelling: {tied:#?}");
    assert_eq!(tied[0]["body"]["interface"], json!("GigabitEthernet1/0/3"));

    let all = query(app, json!({"limit": 5})).await;
    assert_eq!(
        all[0]["body"].get("interface"),
        None,
        "a port the device does not have resolves to nothing rather than to a name"
    );

    let top = app
        .rpc("logs.top", json!({"by": "interface", "limit": 5}))
        .await
        .unwrap();
    assert_eq!(top[0]["key"], json!("GigabitEthernet1/0/3"));
    assert_eq!(top[0]["count"], json!(1));
}

fn syslog_count(status: &Value, key: &str) -> u64 {
    status["syslog"][key].as_u64().unwrap_or_default()
}

#[tokio::test]
async fn a_line_the_database_would_not_take_is_counted_as_dropped_and_the_next_is_stored() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    let (udp, _) = start_receiver(app).await;
    // The index table is gone, as on a database that is damaged or full:
    // the write of the row fails.
    let rename = |from: &'static str, to: &'static str| {
        app.store()
            .with(|conn| conn.execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}")))
            .expect("the table is renamed")
    };
    rename("logs_syslog", "logs_syslog_away");
    send_udp("127.0.0.1", udp, &[IOS_LINK_DOWN]).await;
    let status = wait_until_settled(app, 1).await;
    assert_eq!(
        (
            syslog_count(&status, "received"),
            syslog_count(&status, "stored"),
            syslog_count(&status, "dropped")
        ),
        (1, 0, 1),
        "received, not kept, and counted as that: {status:#}"
    );
    assert!(query(app, json!({"limit": 5})).await.is_empty());

    rename("logs_syslog_away", "logs_syslog");
    send_udp("127.0.0.1", udp, &[RFC5424]).await;
    let status = wait_until_settled(app, 2).await;
    assert_eq!(
        (
            syslog_count(&status, "received"),
            syslog_count(&status, "stored"),
            syslog_count(&status, "dropped")
        ),
        (2, 1, 1),
        "{status:#}"
    );
}

#[tokio::test]
async fn a_line_turned_away_for_its_source_is_counted_even_when_its_source_cannot_be_listed() {
    use nocturne_app::util::now_ms;
    use nocturne_logs::state::LogsState;

    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    if !loopback_alias("127.0.0.9").await {
        eprintln!("skipped: this machine has no second loopback address");
        return;
    }
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"unknown_sources": "drop"}}),
    )
    .await
    .unwrap();
    let (udp, _) = start_receiver(app).await;
    // `logs.status` lists the sources as well, so while their table is away
    // the receiver's numbers are read where it keeps them.
    let state = app.state::<LogsState>();
    let counted = || {
        let status = state.syslog.status(now_ms());
        (status.received, status.stored, status.dropped)
    };
    let rename = |from: &'static str, to: &'static str| {
        app.store()
            .with(|conn| conn.execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}")))
            .expect("the table is renamed")
    };
    // Where each sending address is counted is gone: neither the count of a
    // line no device claims nor the row of one a device does can be written.
    rename("logs_sources", "logs_sources_away");
    send_udp("127.0.0.9", udp, &[IOS_LINK_DOWN]).await;
    send_udp("127.0.0.1", udp, &[RFC5424]).await;
    eventually("both lines to be stored or counted as dropped", || {
        let (received, stored, dropped) = counted();
        received == 2 && stored + dropped == 2
    })
    .await;
    assert_eq!(
        counted(),
        (2, 0, 2),
        "the line turned away for its source is dropped by the setting whether or not its \
         address can be listed, and the other could not be written"
    );

    rename("logs_sources_away", "logs_sources");
    send_udp("127.0.0.9", udp, &[IOS_LINK_DOWN]).await;
    send_udp("127.0.0.1", udp, &[RFC5424]).await;
    eventually("the next two to be accounted for", || {
        let (received, stored, dropped) = counted();
        received == 4 && stored + dropped == 4
    })
    .await;
    assert_eq!(counted(), (4, 1, 3));
}

// On threads of its own: the writer is held up on one of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_line_being_written_still_counts_against_what_the_queue_may_hold() {
    use nocturne_app::util::now_ms;
    use nocturne_logs::state::LogsState;

    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    let (_, tcp) = start_receiver(app).await;
    let state = app.state::<LogsState>();
    let read = || state.syslog.status(now_ms());
    // Held where it shows the stored line to the rules: the line has left
    // the queue and is still in the writer's hands.
    let held = hold_the_rules(app);
    send_tcp_held(tcp, format!("{IOS_LINK_DOWN}\n").as_bytes());
    wait_held("the line to be stored", || read().stored == 1);
    let writing = read();
    held.release();
    assert_eq!(writing.queued, 0, "{writing:?}");
    assert!(
        writing.queued_bytes >= 2 * IOS_LINK_DOWN.len() as u64,
        "a batch in the writer's hands is memory as much as the queue is, and counts with it \
         until it is written: {writing:?}"
    );
    wait_for(
        app,
        "the line's bytes to be given back once it is written",
        |status| status["syslog"]["queued_bytes"] == json!(0),
    )
    .await;
}

// On threads of its own: the writer is held up on one of them.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn holding_the_writers_at_the_rules_holds_up_nothing_else() {
    use nocturne_app::util::now_ms;
    use nocturne_logs::state::LogsState;

    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    let state = app.state::<LogsState>();
    let read = || state.syslog.status(now_ms());
    // Taken before the receiver starts, so that all of its start happens
    // under the hold. The tests that hold a writer take the hold just after
    // `start_receiver`, while the end of the start may still be running: a
    // hold that stopped it there kept the writer the start had just spawned
    // from ever running, and they waited for a first line that never came.
    let held = hold_the_rules(app);
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"syslog": {"enabled": true, "udp_port": 0, "tcp_port": 0, "bind": "127.0.0.1"}}}),
    )
    .await
    .expect("the settings are stored");
    // Through the receiver's own state: see `wait_held`.
    let bound = || nocturne_logs::syslog::bound_port(app, "udp").ok();
    wait_held("the receiver to listen", || bound().is_some());
    std::net::UdpSocket::bind("127.0.0.1:0")
        .expect("a socket")
        .send_to(IOS_LINK_DOWN.as_bytes(), ("127.0.0.1", bound().unwrap()))
        .expect("the line is sent");
    wait_held("the line to be stored", || read().stored == 1);
    assert!(
        read().queued_bytes > 0,
        "the writer is held with the line in its hands: {:?}",
        read()
    );
    let status = app
        .rpc("logs.status", Value::Null)
        .await
        .expect("the status is readable");
    assert_eq!(status["syslog"]["stored"], json!(1), "{status:#}");
    assert!(
        held.is_holding(),
        "the line was stored, and the status read, only once the hold gave up: holding the \
         writers held up the receiver's start or `logs.status` as well"
    );
    held.release();
}

// On threads of its own, as in the application: the writer is held up on
// one while this one goes on sending and switches the receiver off.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_the_receiver_off_does_not_throw_away_what_it_had_received() {
    use nocturne_app::util::now_ms;
    use nocturne_logs::state::LogsState;

    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    set_address(app, &lab.id("SW1"), "127.0.0.1").await;
    let (_, tcp) = start_receiver(app).await;
    let state = app.state::<LogsState>();
    // Read where the receiver keeps them: the waits below run while a
    // runtime thread is held, without the runtime (see `wait_held`).
    let seen = |ready: &dyn Fn(u64, u64, bool) -> bool| {
        let status = state.syslog.status(now_ms());
        ready(status.received, status.stored, status.enabled)
    };

    // The writer is held up after its first line is stored, where it shows
    // the line to the rules: what arrives behind it waits in the queue.
    let held = hold_the_rules(app);
    send_tcp_held(tcp, format!("{IOS_LINK_DOWN}\n").as_bytes());
    wait_held("the first line to be stored", || {
        seen(&|_, stored, _| stored == 1)
    });
    send_tcp_held(
        tcp,
        format!("{RFC5424}\n{ROUTEROS}\n{NO_PRIORITY}\n").as_bytes(),
    );
    wait_held("the rest to be taken off the socket", || {
        seen(&|received, _, _| received == 4)
    });

    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"syslog": {"enabled": false}}}),
    )
    .await
    .unwrap();
    wait_held("the receiver to be switched off", || {
        seen(&|_, _, enabled| !enabled)
    });
    held.release();

    let status = wait_for(app, "what was received to be written", |status| {
        syslog_count(status, "stored") + syslog_count(status, "dropped")
            >= syslog_count(status, "received")
    })
    .await;
    assert_eq!(
        (
            syslog_count(&status, "received"),
            syslog_count(&status, "stored"),
            syslog_count(&status, "dropped")
        ),
        (4, 4, 0),
        "a receiver that is switched off still writes what it had taken off the socket: {status:#}"
    );
    assert_eq!(status["syslog"]["enabled"], json!(false));
    assert_eq!(query(app, json!({"limit": 10})).await.len(), 4);
}
