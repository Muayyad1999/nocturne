//! What a real RouterOS router writes, read for what it says: its own log
//! as `/log print` shows it, its syslog with topics and without, and its
//! traps. Everything in `fixtures/routeros` was recorded from RouterOS
//! 7.16.2 and 6.49.17; `SOURCE.md` there says how.

mod support;

use std::collections::BTreeMap;

use nocturne_app::App;
use nocturne_app::testing::Lab;
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use support::*;

const T0: i64 = 1_798_761_600_000;
const HOUR: i64 = 3_600_000;

const LOG_PRINT: &str = "/log print without-paging";
const CLOCK_PRINT: &str = "/system clock print";

struct Version {
    name: &'static str,
    log: &'static str,
    clock: &'static str,
    syslog: &'static str,
    bsd: &'static str,
    traps: &'static str,
    /// The router's own address and the one it was typed at from.
    router: &'static str,
    from: &'static str,
}

const VERSIONS: [Version; 2] = [
    Version {
        name: "RouterOS 7.16.2",
        log: include_str!("fixtures/routeros/v7-log-print.txt"),
        clock: include_str!("fixtures/routeros/v7-clock-print.txt"),
        syslog: include_str!("fixtures/routeros/v7-syslog.txt"),
        bsd: include_str!("fixtures/routeros/v7-syslog-bsd.txt"),
        traps: include_str!("fixtures/routeros/v7-snmp-traps.hex"),
        router: "10.213.7.2",
        from: "10.213.7.1",
    },
    Version {
        name: "RouterOS 6.49.17",
        log: include_str!("fixtures/routeros/v6-log-print.txt"),
        clock: include_str!("fixtures/routeros/v6-clock-print.txt"),
        syslog: include_str!("fixtures/routeros/v6-syslog.txt"),
        bsd: include_str!("fixtures/routeros/v6-syslog-bsd.txt"),
        traps: include_str!("fixtures/routeros/v6-snmp-traps.hex"),
        router: "10.213.6.2",
        from: "10.213.6.1",
    },
];

/// The prompt of a router, without the `>` the fake device adds.
const PROMPT: &str = "[admin@edge-r7] ";

/// A device of the RouterOS type whose console answers with `outputs`.
async fn router_answering(outputs: &[(&str, &str)]) -> (Lab, String) {
    let lab = lab(&["R1"]).await;
    let id = lab.id("R1");
    lab.app
        .rpc(
            "devices.update",
            json!({"id": id, "profile": "mikrotik_routeros", "lab": {"lab_id": "testlab", "node": PROMPT}}),
        )
        .await
        .expect("the device is a router now");
    // The recordings are of one day, and however long ago that is by now,
    // they are to be read.
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "logs", "value": {"retention_days": 0}}),
        )
        .await
        .expect("log lines are kept for good");
    answer(&lab, outputs);
    (lab, id)
}

/// `/system clock print` of a router whose clock is `ahead_ms` from right.
fn clock_ahead(ahead_ms: i64) -> String {
    let at = chrono::DateTime::from_timestamp_millis(nocturne_app::util::now_ms() + ahead_ms)
        .expect("a time");
    format!(
        "  time: {}\n  date: {}\n  gmt-offset: +00:00\n",
        at.format("%H:%M:%S"),
        at.format("%Y-%m-%d")
    )
}

/// A log line the router wrote `ago_ms` before its clock says what
/// `clock_ahead(ahead_ms)` says.
fn written(ahead_ms: i64, ago_ms: i64, rest: &str) -> String {
    let at =
        chrono::DateTime::from_timestamp_millis(nocturne_app::util::now_ms() + ahead_ms - ago_ms)
            .expect("a time");
    format!(" {} {rest}\n", at.format("%Y-%m-%d %H:%M:%S"))
}

const DAY: i64 = 24 * HOUR;

async fn keep_for_thirty_days(app: &App) {
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"retention_days": 30}}),
    )
    .await
    .expect("the settings are stored");
}

fn answer(lab: &Lab, outputs: &[(&str, &str)]) {
    lab.fake("R1").with(|device| {
        device.hostname = PROMPT.into();
        for (command, output) in outputs {
            // The fake writes CR LF itself, which the recordings have.
            device
                .outputs
                .insert(command.to_string(), output.replace("\r\n", "\n"));
        }
    });
}

async fn pull(app: &App, id: &str) -> Result<Value, nocturne_app::AppError> {
    app.rpc("logs.pull", json!({"device_id": id})).await
}

/// A router in the inventory at `address`, with its name and its interfaces
/// read before.
async fn router_at(address: &str, identity: &str, interfaces: Value) -> (Lab, String) {
    let lab = lab(&["R1"]).await;
    let id = lab.id("R1");
    lab.app
        .rpc(
            "devices.update",
            json!({"id": id, "profile": "mikrotik_routeros", "address": address}),
        )
        .await
        .expect("the device is a router now");
    for (kind, rows) in [
        (Kind::Facts, json!([{"hostname": identity}])),
        (Kind::Interfaces, interfaces),
    ] {
        nocturne_app::collect::store(
            &lab.app,
            &id,
            kind,
            rows.as_array().unwrap().clone(),
            "test",
        )
        .expect("the reading is stored");
    }
    (lab, id)
}

/// The signals the lines raise, each line an hour after the one before, so
/// that no throttle and no threshold joins two of them.
fn signals_of(app: &App, source: &str, lines: &[&str]) -> Vec<(String, Value)> {
    signals_from(app, source, lines, T0)
}

fn signals_from(app: &App, source: &str, lines: &[&str], from: i64) -> Vec<(String, Value)> {
    let mut events = app.subscribe();
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        receive(app, &[(line, source, from + index as i64 * HOUR)]);
        for signal in drained(&mut events, "logs.signal") {
            if signal["kind"] != json!("cleared") {
                found.push((line.to_string(), signal));
            }
        }
    }
    found
}

fn iso(text: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(text)
        .expect("a time")
        .timestamp_millis()
}

// -------------------------------------------------------- the router's log

#[tokio::test]
async fn a_routers_own_log_is_read_whole_and_dated_by_the_routers_clock() {
    for version in &VERSIONS {
        let (lab, id) =
            router_answering(&[(LOG_PRINT, version.log), (CLOCK_PRINT, version.clock)]).await;
        let app = &lab.app;
        let pulled = pull(app, &id).await.expect(version.name);
        // Everything but the empty line at the end.
        let lines = version.log.lines().filter(|line| !line.trim().is_empty());
        let count = lines.count();
        assert_eq!(pulled["read"], json!(count), "{}", version.name);
        assert_eq!(pulled["stored"], json!(count), "{}", version.name);
        assert_eq!(pulled["unread"], json!(0), "{}", version.name);
        assert_eq!(pulled["dated_by_device"], json!(count), "{}", version.name);

        let entries = query(app, json!({"device_id": id, "limit": 100})).await;
        let at = |message: &str| -> Vec<i64> {
            entries
                .iter()
                .filter(|entry| entry["message"] == json!(message))
                .map(|entry| entry["ts"].as_i64().unwrap())
                .collect()
        };
        // The router stood in Istanbul, three hours ahead of UTC: the last
        // day of 2026 with its year, the first of 2027 without it, and the
        // fifth, its today, with the time alone.
        assert_eq!(
            at("before the year turned"),
            [iso("2026-12-31T20:59:50Z")],
            "{}",
            version.name
        );
        assert_eq!(
            at("after the year turned"),
            [iso("2026-12-31T21:00:01Z")],
            "{}",
            version.name
        );
        assert_eq!(at("line one"), [iso("2027-01-05T08:20:00Z")]);
        assert_eq!(
            at("twice"),
            [iso("2027-01-05T08:20:00Z"); 2],
            "the router printed it twice: two things happened in that second"
        );
        let twice = entries
            .iter()
            .find(|entry| entry["message"] == json!("twice"))
            .unwrap();
        assert_eq!(twice["severity"], json!(3));
        assert_eq!(twice["body"]["mnemonic"], json!("script"));
        assert_eq!(twice["body"]["ts_source"], json!("device"));
        assert!(
            entries
                .iter()
                .any(|entry| entry["message"] == json!("line three"))
        );
        assert!(
            pulled["note"].as_str().unwrap().contains("clock is"),
            "the router's clock was days off: {pulled:#}"
        );
    }
}

/// What the application's own session on the router shows, which is a
/// terminal of eighty columns, and the same entries printed without one.
#[tokio::test]
async fn an_entry_the_console_breaks_into_rows_is_read_in_one_piece() {
    for (version, broken, whole) in [
        (
            &VERSIONS[0],
            include_str!("fixtures/routeros/v7-log-console.txt"),
            include_str!("fixtures/routeros/v7-log-console-unbroken.txt"),
        ),
        (
            &VERSIONS[1],
            include_str!("fixtures/routeros/v6-log-console.txt"),
            include_str!("fixtures/routeros/v6-log-console-unbroken.txt"),
        ),
    ] {
        let clock = version.clock.replace("2027-01-05", "2027-01-01");
        let clock = clock.replace("jan/05/2027", "jan/01/2027");
        let (lab, id) = router_answering(&[(LOG_PRINT, broken), (CLOCK_PRINT, &clock)]).await;
        let app = &lab.app;
        nocturne_app::collect::store(
            app,
            &id,
            Kind::Interfaces,
            strange_names().as_array().unwrap().clone(),
            "test",
        )
        .unwrap();
        let pulled = pull(app, &id).await.unwrap();
        assert_eq!(
            (&pulled["read"], &pulled["unread"]),
            (&json!(30), &json!(0)),
            "{}: {pulled:#}",
            version.name
        );
        let entries = query(app, json!({"device_id": id, "limit": 100})).await;
        let read: Vec<&str> = entries
            .iter()
            .rev()
            .map(|entry| entry["body"]["raw"].as_str().unwrap())
            .collect();
        let printed: Vec<&str> = whole.lines().map(str::trim).collect();
        assert_eq!(read, printed, "{}", version.name);

        // And the names the console cannot write are still the interfaces'.
        let of = |name: &str| {
            entries
                .iter()
                .filter(|entry| entry["body"]["interface"] == json!(name))
                .count()
        };
        assert_eq!(
            (of("مرحبا 1"), of("qu\"ote\" \\ x")),
            (2, 2),
            "{entries:#?}"
        );

        // Read again without the rows being broken, nothing is news.
        answer(&lab, &[(LOG_PRINT, whole)]);
        let again = pull(app, &id).await.unwrap();
        assert_eq!(
            (&again["stored"], &again["duplicates"]),
            (&json!(0), &json!(30)),
            "{}: {again:#}",
            version.name
        );
    }
}

#[tokio::test]
async fn the_same_log_read_again_tomorrow_stores_nothing_twice() {
    for version in &VERSIONS {
        let (lab, id) =
            router_answering(&[(LOG_PRINT, version.log), (CLOCK_PRINT, version.clock)]).await;
        let app = &lab.app;
        let first = pull(app, &id).await.unwrap();
        let again = pull(app, &id).await.unwrap();
        assert_eq!(again["stored"], json!(0), "{}", version.name);
        assert_eq!(again["duplicates"], first["read"], "{}", version.name);

        // Somebody gives the router another time zone, or summer time ends:
        // the lines keep the times they were written with.
        let elsewhere = version.clock.replace("+03:00", "+02:00");
        assert_ne!(elsewhere, version.clock);
        answer(&lab, &[(CLOCK_PRINT, &elsewhere)]);
        let moved = pull(app, &id).await.unwrap();
        assert_eq!(moved["stored"], json!(0), "{}: {moved:#}", version.name);

        // The next day the router prints today's lines with their date. The
        // recording holds lines of an earlier day written that way.
        let (day, clock_day) = match version.log.starts_with(' ') {
            true => ("01-05 ", ["2027-01-05", "2027-01-06"]),
            false => ("jan/05 ", ["jan/05/2027", "jan/06/2027"]),
        };
        let tomorrow: String = version
            .log
            .lines()
            .map(|line| match line.trim_start().starts_with("11:") {
                true => format!("{day}{}\n", line.trim_start()),
                false => format!("{line}\n"),
            })
            .collect();
        answer(
            &lab,
            &[
                (LOG_PRINT, &tomorrow),
                (
                    CLOCK_PRINT,
                    &version.clock.replace(clock_day[0], clock_day[1]),
                ),
            ],
        );
        let next_day = pull(app, &id).await.unwrap();
        assert_eq!(next_day["read"], first["read"], "{}", version.name);
        assert_eq!(
            next_day["stored"],
            json!(0),
            "{}: {next_day:#}",
            version.name
        );
    }
}

#[tokio::test]
async fn what_cannot_be_read_is_a_failure_and_never_an_empty_log() {
    let (lab, id) = router_answering(&[
        (LOG_PRINT, "2 messages logged\nsee the log file\n"),
        (CLOCK_PRINT, VERSIONS[0].clock),
    ])
    .await;
    let app = &lab.app;
    let err = pull(app, &id).await.unwrap_err();
    assert_eq!(err.code, "device_error");
    assert!(
        err.message.contains("2 lines and none of them"),
        "{}",
        err.message
    );
    assert!(query(app, json!({"device_id": id})).await.is_empty());

    // Part of it: the rest is stored and the answer says what is missing.
    answer(
        &lab,
        &[(
            LOG_PRINT,
            "no log line\n 11:20:00 system,info log rule added by admin\n",
        )],
    );
    let pulled = pull(app, &id).await.unwrap();
    assert_eq!(
        (&pulled["stored"], &pulled["unread"]),
        (&json!(1), &json!(1))
    );
    assert!(
        pulled["note"]
            .as_str()
            .unwrap()
            .contains("1 more line could not be read"),
        "{pulled:#}"
    );

    // And an empty one is empty.
    answer(&lab, &[(LOG_PRINT, "\n")]);
    let pulled = pull(app, &id).await.unwrap();
    assert_eq!(pulled["read"], json!(0));
    assert!(pulled["note"].as_str().unwrap().contains("no log lines"));
}

#[tokio::test]
async fn a_router_that_does_not_say_the_time_still_hands_over_its_log() {
    let (lab, id) = router_answering(&[
        (LOG_PRINT, VERSIONS[0].log),
        (CLOCK_PRINT, "syntax error (line 1 column 9)\n"),
    ])
    .await;
    let app = &lab.app;
    let pulled = pull(app, &id).await.unwrap();
    assert_eq!(pulled["stored"], pulled["read"]);
    assert!(
        pulled["note"]
            .as_str()
            .unwrap()
            .contains("clock could not be read"),
        "{pulled:#}"
    );
}

/// Most of MikroTik's boards have no clock that runs without power: until
/// the time is set they write the second day of 1970.
#[tokio::test]
async fn what_was_written_before_the_router_knew_the_time_is_kept_and_not_of_1970() {
    let log = format!(
        " 1970-01-02 00:00:12 system,info router rebooted\n{}",
        written(0, HOUR, "script,info hello")
    );
    let (lab, id) = router_answering(&[(LOG_PRINT, &log), (CLOCK_PRINT, &clock_ahead(0))]).await;
    let app = &lab.app;
    keep_for_thirty_days(app).await;
    let before = nocturne_app::util::now_ms();
    let pulled = pull(app, &id).await.unwrap();
    assert_eq!(
        (&pulled["stored"], &pulled["dated_by_device"]),
        (&json!(2), &json!(1))
    );
    nocturne_logs::ingest::prune_once(app).expect("retention runs");
    let entries = query(app, json!({"device_id": id})).await;
    let restart = entries
        .iter()
        .find(|entry| entry["message"] == json!("router rebooted"))
        .expect("the line that says the router started is not aged out at once");
    assert!(restart["ts"].as_i64().unwrap() >= before, "{restart:#}");
    assert_eq!(restart["body"]["ts_source"], json!("received"));
    assert!(
        restart["body"]["raw"]
            .as_str()
            .unwrap()
            .starts_with("1970-01-02 00:00:12")
    );
    let again = pull(app, &id).await.unwrap();
    assert_eq!(again["stored"], json!(0), "{again:#}");
}

#[tokio::test]
async fn a_line_older_than_lines_are_kept_is_said_and_not_stored_again_and_again() {
    let log = written(0, 40 * DAY, "script,info old") + &written(0, HOUR, "script,info new");
    let (lab, id) = router_answering(&[(LOG_PRINT, &log), (CLOCK_PRINT, &clock_ahead(0))]).await;
    let app = &lab.app;
    keep_for_thirty_days(app).await;
    for (stored, duplicates) in [(1, 0), (0, 1)] {
        let pulled = pull(app, &id).await.unwrap();
        assert_eq!(
            (
                &pulled["read"],
                &pulled["stored"],
                &pulled["duplicates"],
                &pulled["too_old"]
            ),
            (&json!(2), &json!(stored), &json!(duplicates), &json!(1)),
            "{pulled:#}"
        );
        assert!(
            pulled["note"]
                .as_str()
                .unwrap()
                .contains("1 line is older than the 30 days"),
            "{pulled:#}"
        );
        nocturne_logs::ingest::prune_once(app).expect("retention runs");
    }
    assert_eq!(messages(app, json!({"device_id": id})).await, ["new"]);
}

#[tokio::test]
async fn a_router_whose_clock_is_a_year_behind_loses_nothing_of_its_log() {
    let ahead = -365 * DAY;
    let log = written(ahead, HOUR, "script,info an hour ago");
    let (lab, id) =
        router_answering(&[(LOG_PRINT, &log), (CLOCK_PRINT, &clock_ahead(ahead))]).await;
    let app = &lab.app;
    keep_for_thirty_days(app).await;
    for stored in [1, 0] {
        let pulled = pull(app, &id).await.unwrap();
        assert_eq!(pulled["stored"], json!(stored), "{pulled:#}");
        assert_eq!(pulled["too_old"], json!(0), "{pulled:#}");
        assert!(
            pulled["note"].as_str().unwrap().contains("behind"),
            "{pulled:#}"
        );
        nocturne_logs::ingest::prune_once(app).expect("retention runs");
        let entries = query(app, json!({"device_id": id})).await;
        assert_eq!(entries.len(), 1, "it is no line of last year");
        assert_eq!(entries[0]["body"]["ts_source"], json!("received"));
    }
}

/// A buffer is history: a change of last week in it backs nothing up, and
/// the account with full rights that is in it every time rings no bell.
#[tokio::test]
async fn a_log_that_is_read_back_raises_nothing_and_hides_what_is_secret() {
    let log = [
        "system,info user op added by ssh-cmd:admin@192.0.2.10 (*2 = /user add group=full name=op)",
        "system,error,critical login failure for user op from 192.0.2.10 via ssh",
        "script,error,debug upload with password=Zqx-pulled-1 failed",
    ]
    .map(|rest| written(0, HOUR, rest))
    .concat();
    let (lab, id) = router_answering(&[(LOG_PRINT, &log), (CLOCK_PRINT, &clock_ahead(0))]).await;
    let app = &lab.app;
    let mut events = app.subscribe();
    let pulled = pull(app, &id).await.unwrap();
    assert_eq!(pulled["stored"], json!(3), "{pulled:#}");
    let published = drain_all(&mut events);
    for silent in ["logs.signal", "logs.config_changed"] {
        assert!(topic(&published, silent).is_empty(), "{published:#?}");
    }
    let kept = query(app, json!({"device_id": id})).await;
    assert!(!format!("{kept:?}{published:?}").contains("Zqx-"));
    assert!(format!("{kept:?}").contains("upload with password=<secret:"));
}

#[tokio::test]
async fn a_router_that_also_sends_its_log_has_its_buffer_stored_once() {
    let (lab, id) = router_answering(&[
        (LOG_PRINT, VERSIONS[0].log),
        (CLOCK_PRINT, VERSIONS[0].clock),
    ])
    .await;
    let app = &lab.app;
    set_address(app, &id, "10.213.7.2").await;
    let first = pull(app, &id).await.unwrap();
    // A busy day between the two: more lines than any buffer holds.
    let lines: Vec<String> = (0..6_000)
        .map(|index| format!("firewall,info drop {index}"))
        .collect();
    let batch: Vec<(&str, &str, i64)> = lines
        .iter()
        .map(|line| (line.as_str(), "10.213.7.2", T0))
        .collect();
    seed(app, &batch);
    let again = pull(app, &id).await.unwrap();
    assert_eq!(
        (&again["stored"], &again["duplicates"]),
        (&json!(0), &first["read"]),
        "{again:#}"
    );
}

#[tokio::test]
async fn two_people_who_read_the_same_log_at_once_store_it_once() {
    let (lab, id) = router_answering(&[]).await;
    let app = &lab.app;
    let log: String = (0..3_000)
        .map(|index| written(0, 60_000, &format!("script,info line {index}")))
        .collect();
    let together = std::sync::Barrier::new(6);
    let stored: usize = std::thread::scope(|scope| {
        let readers: Vec<_> = (0..6)
            .map(|_| {
                scope.spawn(|| {
                    together.wait();
                    nocturne_logs::pull::store(app, &id, LOG_PRINT, &log, None)
                        .expect("the log is stored")
                        .stored
                })
            })
            .collect();
        readers.into_iter().map(|each| each.join().unwrap()).sum()
    });
    assert_eq!(stored, 3_000);
}

// ------------------------------------------------- changes, by their words

/// The end of every line that says who did something, as the router wrote
/// it. `router rebooted by …` is the one that is no change of the
/// configuration.
fn names_somebody(line: &str) -> bool {
    line.contains(" by ") && !line.contains("router rebooted") && !line.contains("login failure")
}

#[tokio::test]
async fn every_kind_of_change_is_heard_with_who_did_it_from_where_and_what() {
    for version in &VERSIONS {
        let (lab, id) = router_at(version.router, "edge", json!([])).await;
        let app = &lab.app;
        let lines: Vec<&str> = version.syslog.lines().collect();
        let signals = signals_of(app, version.router, &lines);
        let heard: BTreeMap<&str, &Value> = signals
            .iter()
            .filter(|(_, signal)| signal["rule_id"] == json!("builtin.routeros.config_changed"))
            .map(|(line, signal)| (line.as_str(), signal))
            .collect();
        for line in &lines {
            assert_eq!(
                heard.contains_key(line),
                names_somebody(line),
                "{}: {line}",
                version.name
            );
        }
        assert!(heard.len() > 60, "{}: {}", version.name, heard.len());
        for (line, signal) in &heard {
            let groups = &signal["groups"];
            let script = groups["script"].as_str();
            assert!(
                groups["by"] == json!("admin") || script == Some("sc3"),
                "{line}: {groups}"
            );
            let what = groups["what"].as_str().unwrap();
            assert!(
                line.contains(&format!("system,info {what} by ")),
                "{line}: {what}"
            );
            assert_eq!(signal["device_id"], json!(id));
        }
    }
}

#[tokio::test]
async fn a_change_names_the_user_the_address_and_what_was_done() {
    let (lab, _) = router_at("10.213.7.2", "edge", json!([])).await;
    let app = &lab.app;
    let mut events = app.subscribe();
    let cases = [
        (
            "system,info filter rule moved by ssh-cmd:admin@10.213.7.1 ()",
            json!(["admin", "10.213.7.1", "ssh-cmd", "filter rule moved"]),
            "configuration changed by admin from 10.213.7.1: filter rule moved",
        ),
        (
            "system,info changed snmp settings by ssh:admin+ct511w4098h@10.213.7.1 (/snmp set contact=me)",
            json!(["admin", "10.213.7.1", "ssh", "changed snmp settings"]),
            "configuration changed by admin from 10.213.7.1: changed snmp settings",
        ),
        // A change made over the REST interface: the router writes `::` for
        // an address it does not know.
        (
            "system,info dns changed by api:admin@:: (/ip dns set servers=192.0.2.56)",
            json!(["admin", null, "api", "dns changed"]),
            "configuration changed by admin: dns changed",
        ),
        (
            "system,info dns changed by script:sc3 (/ip dns set servers=192.0.2.61)",
            json!([null, null, "script sc3", "dns changed"]),
            "configuration changed by the script sc3: dns changed",
        ),
        (
            "system,info dns changed by ssh-cmd:admin@10.213.7.1/script:sc 2 (/ip dns set servers=192.0.2.55)",
            json!(["admin", "10.213.7.1", "ssh-cmd", "dns changed"]),
            "configuration changed by admin from 10.213.7.1: dns changed",
        ),
        // WinBox, as people quote it from 7.15.3 and 7.16 and, without its
        // version, from 7.20.7 in MikroTik's forum (`builtin::ROS_WHO`).
        (
            "system,info pool test added by winbox-3.41/tcp-msg(winbox):admin@10.213.7.1/terminal (*1 = /ip pool add name=test ranges=192.0.2.9)",
            json!(["admin", "10.213.7.1", "winbox", "pool test added"]),
            "configuration changed by admin from 10.213.7.1: pool test added",
        ),
        (
            "system,info item added by tcp-msg(winbox):admin@10.213.7.1 (*2000015 = /interface list add exclude=\"\" include=\"\" name=Uplink_ELP)",
            json!(["admin", "10.213.7.1", "winbox", "item added"]),
            "configuration changed by admin from 10.213.7.1: item added",
        ),
        // The example of MikroTik's documentation ("Log").
        (
            "system,info static dns entry added by scheduler:add-nas-dns (*2 = /ip dns static add address=192.168.88.20 name=nas.lan)",
            json!([
                null,
                null,
                "scheduler add-nas-dns",
                "static dns entry added"
            ]),
            "configuration changed by the scheduler entry add-nas-dns: static dns entry added",
        ),
        // By hand: a user of a RADIUS server, and a line that was cut off on
        // the way or broken by what somebody wrote into a comment.
        (
            "system,info dns changed by ssh:op@example.net@10.213.7.1/action:3 (/ip dns set servers=192.0.2.5)",
            json!(["op@example.net", "10.213.7.1", "ssh", "dns changed"]),
            "configuration changed by op@example.net from 10.213.7.1: dns changed",
        ),
        (
            "system,info port added by ssh:admin@10.213.7.1 (*2D = /interface bridge port add comment=\"a\nb",
            json!(["admin", "10.213.7.1", "ssh", "port added"]),
            "configuration changed by admin from 10.213.7.1: port added",
        ),
        (
            "system,info SNTP client configuration changed by admin",
            json!(["admin", null, null, "SNTP client configuration changed"]),
            "configuration changed by admin: SNTP client configuration changed",
        ),
    ];
    for (index, (line, said, title)) in cases.into_iter().enumerate() {
        receive(app, &[(line, "10.213.7.2", T0 + index as i64 * HOUR)]);
        let published = drain_all(&mut events);
        let changed = topic(&published, "logs.config_changed");
        assert_eq!(changed.len(), 1, "{line}: {published:#?}");
        let changed = changed[0];
        assert_eq!(
            json!([
                changed["by"],
                changed["from"],
                changed["via"],
                changed["what"]
            ]),
            said,
            "{line}"
        );
        assert_eq!(topic(&published, "logs.signal")[0]["title"], json!(title));
    }
}

#[tokio::test]
async fn a_new_user_with_full_rights_is_an_alert_of_its_own() {
    let (lab, _) = router_at("10.213.7.2", "edge", json!([])).await;
    let app = &lab.app;
    let alerts = |version: &Version| -> Vec<(String, Value, Value)> {
        let lines: Vec<&str> = version.syslog.lines().collect();
        signals_of(app, "10.213.7.2", &lines)
            .into_iter()
            .filter(|(_, signal)| {
                signal["rule_id"]
                    .as_str()
                    .is_some_and(|id| id.ends_with("_user") || id.ends_with("user_added"))
            })
            .map(|(line, signal)| (line, signal["severity"].clone(), signal["title"].clone()))
            .collect()
    };
    let seven = alerts(&VERSIONS[0]);
    assert!(
        seven
            .iter()
            .any(|(_, severity, title)| *severity == json!("high")
                && *title == json!("User intruder was given full rights")),
        "{seven:#?}"
    );
    assert!(
        seven.iter().all(|(line, ..)| line.contains("group=full")),
        "a user of a lesser group is a change and no alarm: {seven:#?}"
    );
    // RouterOS 6 says that there is a new user and not what it may do.
    let six = alerts(&VERSIONS[1]);
    assert!(!six.is_empty());
    assert!(
        six.iter()
            .all(|(line, severity, title)| *severity == json!("medium")
                && line.contains(" added by admin")
                && title
                    .as_str()
                    .unwrap()
                    .ends_with("the router does not say with which rights")),
        "{six:#?}"
    );
}

#[tokio::test]
async fn what_somebody_types_as_a_user_name_is_no_change_and_no_link() {
    let (lab, _) = router_at("10.213.7.2", "edge", json!([])).await;
    let mut at = T0;
    for name in [
        "dns changed by admin",
        "system,info dns changed by admin",
        "x added by admin (/user add group=full name=x)",
        "interface,info ether1 link down",
    ] {
        for line in [
            format!("system,error,critical login failure for user {name} from 192.0.2.9 via ssh"),
            format!(
                "<27>Jan  1 05:50:39 edge login failure for user {name} from 192.0.2.9 via ssh"
            ),
        ] {
            at += HOUR;
            let signals = signals_from(&lab.app, "10.213.7.2", &[&line], at);
            let kinds: Vec<&Value> = signals.iter().map(|(_, signal)| &signal["kind"]).collect();
            assert_eq!(kinds, [&json!("login_failure")], "{line}");
            assert_eq!(
                signals[0].1["title"],
                json!("failed login from 192.0.2.9 via ssh")
            );
        }
    }
}

/// Text that reaches a router from outside ends up in its log: a user name
/// typed at a login, the name a DHCP client gives itself.
#[tokio::test]
async fn what_a_stranger_can_put_into_a_line_is_never_the_routers_own_word() {
    let (lab, _) = router_at("10.213.7.2", "edge", json!([{"name": "ether1"}])).await;
    let mut lines = Vec::new();
    for name in [
        "x added by admin/",
        "x added by script:y",
        "x system,info filter rule added by admin/",
        "x system,info filter rule added by script:y",
        "x\nadded by admin/",
        "x\nsystem,info filter rule added by admin/",
        "x assigned 192.0.2.1 to y added by admin/",
        "x (10.0.0.1): y added by admin/",
    ] {
        lines.push(format!(
            "login failure for user {name} from 192.0.2.9 via ssh"
        ));
    }
    for name in [
        "x added by admin",
        "system,info user x added by admin",
        "system,info user x added by ssh:a@192.0.2.9 (/user add group=full name=x)",
        "interface,info ether1 link down",
        "login failure for user x from 198.51.100.7 via ssh",
    ] {
        for said in [
            "dhcp staff assigned 10.213.8.120 for 02:AA:BB:CC:DD:08",
            "dhcp staff deassigned 10.213.8.120 from 02:AA:BB:CC:DD:08",
        ] {
            lines.push(format!("{said} {name}"));
        }
    }
    // A guest of the hotspot and a caller, as MikroTik's documentation has
    // these lines.
    for name in [
        "x added by admin",
        "x added by admin/",
        "x added by script:y",
        "x added by admin (/ip",
        "user x added by ssh:a@192.0.2.9 (/user add group=full name=x",
    ] {
        lines.push(format!(
            "{name} (10.213.8.120): trying to log in by http-chap"
        ));
        lines.push(format!("<pppoe-7>: user {name} authentication failed"));
    }
    let mut at = T0;
    for line in lines {
        let topics = match line.split(' ').next() {
            Some("login") => "system,error,critical",
            Some("dhcp") => "dhcp,info",
            Some("<pppoe-7>:") => "pppoe,ppp,error",
            _ => "hotspot,info,debug",
        };
        for sent in [
            format!("{topics} {line}"),
            format!("<30>{topics} {line}"),
            format!("<30>Jan  1 05:50:39 edge {line}"),
        ] {
            at += HOUR;
            let signals = signals_from(&lab.app, "10.213.7.2", &[&sent], at);
            assert!(
                signals
                    .iter()
                    .all(|(_, signal)| signal["kind"] == json!("login_failure")
                        && signal["groups"]["source"] == json!("192.0.2.9")),
                "{sent}: {signals:#?}"
            );
        }
    }
}

/// Somebody who got in must not be able to hide what he does in a comment
/// that reads like a line about a stranger.
#[tokio::test]
async fn a_comment_does_not_hide_the_change_it_stands_in() {
    let (lab, _) = router_at("10.213.7.2", "edge", json!([])).await;
    let mut at = T0;
    for comment in [
        "assigned 192.0.2.1 to x",
        "login failure for user a from b via c",
        "a (10.0.0.1): b",
        "user a authentication failed",
    ] {
        for who in ["ssh", "winbox-3.41/tcp-msg(winbox)"] {
            let words = format!(
                "user y added by {who}:admin@192.0.2.9 (*4 = /user add comment=\"{comment}\" group=full name=y)"
            );
            for sent in [
                format!("system,info {words}"),
                format!("<30>Jan  1 05:50:39 edge {words}"),
            ] {
                at += 100 * HOUR;
                let signals = signals_from(&lab.app, "10.213.7.2", &[&sent], at);
                let kinds: Vec<&Value> =
                    signals.iter().map(|(_, signal)| &signal["kind"]).collect();
                assert_eq!(kinds, [&json!("config_changed"), &json!("alert")], "{sent}");
                assert_eq!(
                    signals[1].1["title"],
                    json!("User y was given full rights"),
                    "{sent}"
                );
            }
        }
    }
}

/// A name somebody gave the router or an interface is a name, whatever it
/// says.
#[tokio::test]
async fn a_name_that_reads_like_an_event_is_none() {
    for identity in [
        "login failure for user x",
        "ether1 link down",
        "user x added by admin",
        "logged in from 10.0.0.1",
    ] {
        let named = "login failure for user x from 192.0.2.9 via ssh";
        let (lab, _) = router_at(
            "10.213.7.2",
            identity,
            json!([{"name": named}, {"name": "x logged in from 10.0.0.1"}]),
        )
        .await;
        let app = &lab.app;
        let lines = [
            format!("<30>Jan  1 05:50:39 {identity} user admin logged in from 10.213.7.1 via ssh"),
            format!("<30>Jan  1 05:50:39 {identity} fmt info"),
            "system,info,account user admin logged in from 10.213.7.1 via ssh".to_string(),
        ];
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let signals = signals_of(app, "10.213.7.2", &lines);
        assert!(signals.is_empty(), "{identity}: {signals:#?}");

        for name in [named, "x logged in from 10.0.0.1"] {
            let lines = [
                format!("<30>Jan  1 05:50:39 {identity} {name} link down"),
                format!("interface,info {name} link down"),
            ];
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            for (line, signal) in signals_from(app, "10.213.7.2", &lines, T0 + 100 * HOUR) {
                assert_eq!(signal["kind"], json!("interface_down"), "{line}");
                assert_eq!(signal["interface"], json!(name), "{line}");
            }
        }
    }
}

#[tokio::test]
async fn only_an_account_of_the_router_in_the_group_full_is_an_alarm() {
    let (lab, _) = router_at("10.213.7.2", "edge", json!([])).await;
    let mut at = T0;
    for (words, alarm) in [
        (
            "user a added by ssh-cmd:admin@10.213.7.1 (*2 = /user add group=full name=a)",
            true,
        ),
        (
            "user a changed by ssh-cmd:admin@10.213.7.1/action:2 (/user set a group=full)",
            true,
        ),
        (
            "user a added by ssh-cmd:admin@10.213.7.1 (*2 = /user add group=full-read name=a)",
            false,
        ),
        (
            "user a changed by ssh-cmd:admin@10.213.7.1/action:2 (/user set a group=fuller)",
            false,
        ),
        // A guest of the hotspot is no account of the router: version 6.
        ("hotspot user a added by admin", false),
        ("user a added by admin", true),
        (
            "undo: user a added by ssh-cmd:admin@10.213.7.1 (*2 = /user add group=full name=a)",
            true,
        ),
    ] {
        for sent in [
            format!("system,info {words}"),
            format!("<30>Jan  1 05:50:39 edge {words}"),
        ] {
            at += 100 * HOUR;
            let signals = signals_from(&lab.app, "10.213.7.2", &[&sent], at);
            let kinds: Vec<&Value> = signals.iter().map(|(_, signal)| &signal["kind"]).collect();
            assert!(kinds.contains(&&json!("config_changed")), "{sent}");
            assert_eq!(
                kinds.contains(&&json!("alert")),
                alarm,
                "{sent}: {signals:#?}"
            );
        }
    }
}

// --------------------------------------------------- syslog without topics

/// `bsd-syslog=yes syslog-time-format=iso8601`, which version 7 has as well.
#[tokio::test]
async fn a_line_without_topics_is_understood_whatever_way_its_time_is_written() {
    let (lab, id) = router_at("10.213.8.2", "edge-r7", json!([])).await;
    let app = &lab.app;
    // Recorded from RouterOS 7.16.2, as the rest.
    let signals = signals_of(
        app,
        "10.213.8.2",
        &[
            "<30>2027-01-01T05:50:16.0001+0000 edge-r7 address changed by ssh-cmd:admin@10.213.8.1/action:70 (/ip address set *2 comment=fmt)",
        ],
    );
    assert_eq!(signals.len(), 1, "{signals:#?}");
    assert_eq!(signals[0].1["groups"]["what"], json!("address changed"));
    let entries = query(app, json!({"device_id": id})).await;
    assert_eq!(entries[0]["body"]["host"], json!("edge-r7"));
}

#[tokio::test]
async fn a_router_that_sends_no_topics_is_understood_by_its_words() {
    for version in &VERSIONS {
        for identity in ["Core Router", "مر x", "edge-r6", "edge-r7"] {
            let (lab, id) = router_at(version.router, identity, json!([])).await;
            let app = &lab.app;
            let lines: Vec<&str> = version
                .bsd
                .lines()
                .filter(|line| line[line.find('>').unwrap()..].contains(&format!(" {identity} ")))
                .collect();
            if lines.is_empty() {
                continue;
            }
            let signals = signals_of(app, version.router, &lines);
            for line in &lines {
                let kinds: Vec<&Value> = signals
                    .iter()
                    .filter(|(from, _)| from == line)
                    .map(|(_, signal)| &signal["kind"])
                    .collect();
                let expected = if names_somebody(line) {
                    "config_changed"
                } else if line.contains("login failure") {
                    "login_failure"
                } else if line.ends_with("link down") {
                    "interface_down"
                } else if line.contains("link up") {
                    "interface_up"
                } else {
                    assert!(kinds.is_empty(), "{line}: {kinds:?}");
                    continue;
                };
                assert!(kinds.contains(&&json!(expected)), "{line}: {kinds:?}");
            }
            for entry in query(app, json!({"device_id": id, "limit": 1000})).await {
                assert_eq!(entry["body"]["host"], json!(identity), "{entry:#}");
                assert!(
                    !entry["message"].as_str().unwrap().contains(identity)
                        || entry["message"].as_str().unwrap().contains("identity"),
                    "the router's name is not part of what it says: {entry:#}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_words_alone_are_another_makers_until_the_device_is_known_to_be_a_router() {
    // The same lines from a device of another type, and from an address no
    // device has: `vlan test 3 link up` is not RouterOS's to say.
    for version in &VERSIONS {
        let lab = lab(&["SW1"]).await;
        let app = &lab.app;
        set_address(app, &lab.id("SW1"), version.router).await;
        let lines: Vec<&str> = version
            .bsd
            .lines()
            .filter(|line| !line.contains("login failure"))
            .collect();
        for source in [version.router, "198.51.100.77"] {
            let signals = signals_of(app, source, &lines);
            assert!(signals.is_empty(), "{signals:#?}");
        }
    }
}

// ------------------------------------------------------------- interfaces

fn strange_names() -> Value {
    json!([
        {"name": "ether1"},
        {"name": "ether1 backup"},
        {"name": "vlan test 3"},
        {"name": "مرحبا 1"},
        {"name": "qu\"ote\" \\ x"},
        {"name": "a link up b"},
    ])
}

#[tokio::test]
async fn an_event_names_its_interface_whatever_is_in_the_name() {
    for version in &VERSIONS {
        for (sent, identity) in [
            (version.syslog, "edge"),
            (version.bsd, "Core Router"),
            // The router's name was read before it was changed: the words
            // `Core Router` are then not known for what they are.
            (version.bsd, "an older name"),
        ] {
            let (lab, _) = router_at(version.router, identity, strange_names()).await;
            let app = &lab.app;
            let lines: Vec<&str> = sent
                .lines()
                .filter(|line| line.contains(" link up") || line.ends_with(" link down"))
                .filter(|line| !line.contains(" by "))
                .collect();
            let mut named: Vec<String> = signals_of(app, version.router, &lines)
                .into_iter()
                .map(|(line, signal)| {
                    let interface = signal["interface"].as_str().unwrap().to_string();
                    let verb = if line.ends_with("down") {
                        "went down"
                    } else {
                        "came up"
                    };
                    assert_eq!(signal["title"], json!(format!("{interface} {verb}")));
                    interface
                })
                .collect();
            named.sort();
            named.dedup();
            let known = strange_names();
            for name in ["vlan test 3", "مرحبا 1", "qu\"ote\" \\ x", "ether1 backup"] {
                assert!(
                    named.iter().any(|found| found == name),
                    "{} {identity}: {name} in {named:?}",
                    version.name
                );
            }
            // Names the trial's routers had and this one does not are told
            // as written; no line is told under a name it does not say.
            assert!(
                !named.contains(&"ether1".to_string()) || sent == version.syslog,
                "{identity}: {named:?} against {known}"
            );
        }
    }
}

#[tokio::test]
async fn a_line_is_found_under_the_interface_it_is_about_and_no_other() {
    let (lab, id) = router_at("10.213.7.2", "edge", strange_names()).await;
    let app = &lab.app;
    receive(
        app,
        &[
            ("interface,info ether1 backup link down", "10.213.7.2", T0),
            (
                "interface,info ether1 spare link down",
                "10.213.7.2",
                T0 + 1,
            ),
            ("interface,info ether1 link down", "10.213.7.2", T0 + 2),
            // By hand: a `/system logging` rule with a `prefix`, which
            // stands in front of the message.
            (
                "interface,info to-noc: vlan test 3 link down",
                "10.213.7.2",
                T0 + 3,
            ),
        ],
    );
    let under = async |interface: &str| {
        messages(app, json!({"device_id": id, "interface": interface})).await
    };
    assert_eq!(under("ether1 backup").await, ["ether1 backup link down"]);
    assert_eq!(
        under("vlan test 3").await,
        ["to-noc: vlan test 3 link down"]
    );
    assert_eq!(
        under("ether1").await,
        ["ether1 link down"],
        "`ether1 spare` is an interface nobody has read yet, and not ether1"
    );
}

// ---------------------------------------------------- the router's own way

#[tokio::test]
async fn a_routers_own_fetch_is_no_failed_login_at_the_router() {
    for version in &VERSIONS {
        let (lab, _) = router_at(
            version.router,
            "edge",
            json!([{"name": "ether1", "ipv4": [format!("{}/24", version.router), "192.0.2.1/24", "192.0.2.3/24"]}]),
        )
        .await;
        let app = &lab.app;
        let own: Vec<&str> = version
            .syslog
            .lines()
            .filter(|line| line.contains("login failure for user bk "))
            .collect();
        assert!(own.len() >= 4, "{own:?}");
        // Not one of them, and not ten of them in a minute either.
        assert!(signals_of(app, version.router, &own).is_empty());
        let mut events = app.subscribe();
        let burst: Vec<(&str, &str, i64)> = (0..10)
            .map(|index| (own[0], version.router, T0 + 99 * HOUR + index))
            .collect();
        receive(app, &burst);
        assert!(drained(&mut events, "logs.signal").is_empty());
        // A stranger's is one.
        let stranger = format!(
            "system,error,critical login failure for user guest from {} via ssh",
            version.from
        );
        assert!(version.syslog.contains(&stranger));
        let signals = signals_of(app, version.router, &[&stranger]);
        assert_eq!(signals[0].1["kind"], json!("login_failure"));
    }
}

#[tokio::test]
async fn no_secret_a_router_writes_about_itself_is_kept() {
    for version in &VERSIONS {
        let (lab, _) = router_at(version.router, "edge", json!([])).await;
        let app = &lab.app;
        let mut events = app.subscribe();
        for line in version.syslog.lines().chain(version.bsd.lines()) {
            receive(app, &[(line, version.router, T0)]);
        }
        let said = format!("{:?}", drain_all(&mut events));
        let kept = format!(
            "{:?}{:?}",
            query(app, json!({"stream": "*", "limit": 1000})).await,
            query(app, json!({"text": "community", "limit": 1000})).await
        );
        for text in [said, kept] {
            assert!(!text.contains("Zqx-"), "a planted secret is in the clear");
        }
    }
}

// ------------------------------------------------------------------ traps

#[tokio::test]
async fn a_port_switched_on_without_a_cable_stays_down() {
    for version in &VERSIONS {
        let (lab, monitor) = lab_with_monitor(&["R1"]).await;
        let app = &lab.app;
        set_address(app, &lab.id("R1"), "127.0.0.1").await;
        let port =
            start_traps_with(app, json!({"traps": {"require_known_community": false}})).await;
        let traps: Vec<Vec<u8>> = version.traps.lines().map(hex).collect();
        // linkDown, then `linkUp` with ifOperStatus=down(2), then `linkUp`
        // with up(1), for one port: found in the recording by their bytes.
        let object = |trap: &[u8], column: u8| -> Option<(u8, u8)> {
            let prefix = [0x2b, 6, 1, 2, 1, 2, 2, 1, column];
            let at = trap.windows(9).position(|window| window == prefix)?;
            Some((trap[at + 9], trap[at + 12]))
        };
        let is = |trap: &[u8], number: u8| {
            trap.windows(9)
                .any(|window| window == [0x2b, 6, 1, 6, 3, 1, 1, 5, number])
        };
        let (down, up_without_link, up) = traps
            .iter()
            .enumerate()
            .filter(|(_, trap)| is(trap, 3))
            .find_map(|(start, down)| {
                let (index, _) = object(down, 8)?;
                let find = |oper: u8| {
                    traps[start..]
                        .iter()
                        .find(|trap| is(trap, 4) && object(trap, 8) == Some((index, oper)))
                };
                Some((down, find(2)?, find(1)?))
            })
            .expect("one port went through all three");

        send_datagrams("127.0.0.1", port, std::slice::from_ref(down)).await;
        wait_until_traps_settled(app, 1).await;
        eventually("the alert about the port", || {
            monitor.open_keys().len() == 1
        })
        .await;

        send_datagrams("127.0.0.1", port, std::slice::from_ref(up_without_link)).await;
        wait_until_traps_settled(app, 2).await;
        // An alert is held for the minute it was raised in, so that a port
        // that bounces is one alert. The minute passes; the wall clock is
        // moved, not waited for.
        nocturne_logs::rules::sweep(app, nocturne_app::util::now_ms() + 61_000);
        settle().await;
        assert_eq!(monitor.open_keys().len(), 1, "{}", version.name);
        assert_eq!(monitor.clear_calls(), 0, "{}", version.name);

        send_datagrams("127.0.0.1", port, std::slice::from_ref(up)).await;
        wait_until_traps_settled(app, 3).await;
        nocturne_logs::rules::sweep(app, nocturne_app::util::now_ms() + 61_000);
        eventually("the alert to end", || monitor.open_keys().is_empty()).await;
    }
}

#[tokio::test]
async fn a_trap_shows_the_senders_address_as_an_address_in_either_version() {
    for (version, address) in VERSIONS.iter().zip(["10.213.8.2", "10.213.9.2"]) {
        let lab = lab(&["R1"]).await;
        let app = &lab.app;
        set_address(app, &lab.id("R1"), "127.0.0.1").await;
        let port =
            start_traps_with(app, json!({"traps": {"require_known_community": false}})).await;
        let first = hex(version.traps.lines().next().unwrap());
        send_datagrams("127.0.0.1", port, &[first]).await;
        wait_until_traps_settled(app, 1).await;
        let stored = query(app, json!({"stream": "trap"})).await;
        let shown = stored[0]["body"]["varbinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|bind| {
                bind["oid"]
                    .as_str()
                    .unwrap()
                    .starts_with("1.3.6.1.6.3.18.1.3")
            })
            .unwrap_or_else(|| panic!("the address the router gave: {:#}", stored[0]));
        assert_eq!(shown["value"], json!(address), "{}", version.name);
    }
}
