//! A rule on a pattern of metrics is one question about one thing.
//!
//! `if.*_err_ps` matches two series of a port, errors in and errors out, and
//! the alert is about the port. Judged one series at a time, the direction
//! that was clean ended at every poll what the direction with the errors had
//! just begun: a bad cable, which is errors in one direction, raised nothing
//! for as long as it lasted, and an alert open for both was closed by the
//! first to recover.

use std::time::Duration;

use nocturne_app::App;
use nocturne_app::testing::Lab;
use serde_json::{Value, json};

use crate::model::{Alert, Severity};
use crate::poll::{Measure, Poll};
use crate::state::{MonitorState, Runtime};
use crate::testing::{AgentData, AgentIf, FakeProbe, FakeSnmp, Harness};

const MINUTE: Duration = Duration::from_secs(60);
const RULE: &str = "builtin.interface_errors";
/// The port with the bad cable, and one nothing is wrong with.
const PORT: &str = "GigabitEthernet0/1";
const OTHER: &str = "GigabitEthernet0/2";
const IN: &str = "if.in_err_ps";
const OUT: &str = "if.out_err_ps";

fn alerts(app: &App, state: &str) -> Vec<Alert> {
    let query = crate::alerts::AlertQuery {
        state: Some(state.into()),
        ..crate::alerts::AlertQuery::default()
    };
    crate::alerts::list(app, &query).unwrap()
}

/// What the alerts with this state are about: port, value and the first
/// words of the detail, which name the series that speaks.
fn said(app: &App, state: &str) -> Vec<(String, Option<f64>, String)> {
    alerts(app, state)
        .into_iter()
        .map(|alert| {
            let series = alert.detail.split(' ').next().unwrap_or_default();
            (
                alert.instance.unwrap_or_default(),
                alert.value,
                series.to_string(),
            )
        })
        .collect()
}

/// What `alerts.rules.test` says a rule would raise at this moment, in the
/// same words.
async fn would_raise(app: &App, rule: &str) -> Vec<(String, Option<f64>, String)> {
    let answer = app
        .rpc("alerts.rules.test", json!({"id": rule}))
        .await
        .unwrap();
    answer["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|found| {
            let detail = found["detail"].as_str().unwrap_or_default();
            (
                found["instance"].as_str().unwrap_or_default().to_string(),
                found["value"].as_f64(),
                detail.split(' ').next().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn about(series: &str, value: f64) -> (String, Option<f64>, String) {
    (PORT.to_string(), Some(value), series.to_string())
}

/// The application closed and started again: the store keeps what it holds,
/// the counters and the waits that only memory held are gone.
fn close_and_start(app: &App) {
    *app.state::<MonitorState>().runtime.lock() = Runtime::default();
}

// ----------------------------------------------------- a switch over SNMP

/// A switch with both ports, read over SNMP, and nothing but the rule on
/// interface errors watching it.
async fn switch() -> (Harness, String) {
    let harness = Harness::new().await;
    harness.only_rule(RULE).await;
    harness.with_snmp_credential("public").await;
    let id = harness
        .snmp_device(
            "SW1",
            "10.0.0.1",
            AgentData {
                uptime_ticks: Some(1_000_000),
                counter64: true,
                interfaces: vec![AgentIf::up(PORT, 1_000), AgentIf::up(OTHER, 1_000)],
                ..AgentData::default()
            },
        )
        .await;
    // The first poll has no rates: there is nothing to subtract from.
    harness.poll_and_evaluate(&id).await;
    (harness, id)
}

/// A minute in which the port takes this many errors a second, coming in and
/// going out, and the poll at the end of it.
async fn minute(harness: &Harness, id: &str, coming_in: u64, going_out: u64) -> Poll {
    tokio::time::sleep(MINUTE).await;
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.uptime_ticks = agent.uptime_ticks.map(|ticks| ticks + 6_000);
        for port in &mut agent.interfaces {
            if port.name == PORT {
                port.in_errors += coming_in * 60;
                port.out_errors += going_out * 60;
            }
        }
    });
    harness.poll_and_evaluate(id).await
}

async fn at_once(app: &App) {
    app.rpc("alerts.rules.save", json!({"id": RULE, "for_s": 0}))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn errors_in_one_direction_fire_while_the_other_is_clean() {
    // The rule as it is shipped: above 10 a second for five minutes.
    for (series, coming_in, going_out) in [(IN, 36, 0), (OUT, 0, 36)] {
        let (harness, id) = switch().await;
        for minutes in 1..=5 {
            let poll = minute(&harness, &id, coming_in, going_out).await;
            assert_eq!(poll.measure(series, PORT), Some(36.0));
            assert!(
                harness.all_alerts().is_empty(),
                "{series}: seen for {} minutes, which is not five",
                minutes - 1
            );
        }
        minute(&harness, &id, coming_in, going_out).await;
        let open = harness.open_alerts();
        assert_eq!(said(&harness.app, "open"), [about(series, 36.0)]);
        assert_eq!(open[0].severity, Severity::Medium);
        assert_eq!(
            open[0].title,
            format!("Interface errors above 10/s for 5 minutes — {PORT} on SW1")
        );
        assert!(
            open[0]
                .detail
                .starts_with(&format!("{series} on {PORT} is 36.00, above 10")),
            "{}",
            open[0].detail
        );

        // It is raised once and goes on: the clean direction does not end it.
        for _ in 0..3 {
            minute(&harness, &id, coming_in, going_out).await;
        }
        let all = harness.all_alerts();
        assert_eq!(all.len(), 1, "{all:#?}");
        assert_eq!((&all[0].id, all[0].count), (&open[0].id, 4));
        assert!(all[0].state.is_open());
    }
}

#[tokio::test(start_paused = true)]
async fn both_directions_are_one_alert_that_names_the_worse() {
    let (harness, id) = switch().await;
    at_once(&harness.app).await;
    minute(&harness, &id, 20, 50).await;
    assert_eq!(said(&harness.app, "open"), [about(OUT, 50.0)]);
    assert_eq!(
        would_raise(&harness.app, RULE).await,
        [about(OUT, 50.0)],
        "the rule's own test names the port once, as the alert does"
    );
    let first = harness.open_alerts()[0].id.clone();

    // The other direction becomes the worse one: the same alert, about the
    // same port, says so.
    minute(&harness, &id, 80, 50).await;
    assert_eq!(said(&harness.app, "open"), [about(IN, 80.0)]);
    let all = harness.all_alerts();
    assert_eq!(all.len(), 1);
    assert_eq!((&all[0].id, all[0].count), (&first, 2));
    assert_eq!(would_raise(&harness.app, RULE).await, [about(IN, 80.0)]);

    // With one direction clean there is still one thing wrong with the port,
    // and the test says what the alert says.
    minute(&harness, &id, 0, 50).await;
    assert_eq!(said(&harness.app, "open"), [about(OUT, 50.0)]);
    assert_eq!(would_raise(&harness.app, RULE).await, [about(OUT, 50.0)]);
}

#[tokio::test(start_paused = true)]
async fn it_is_over_when_the_last_direction_is_clean() {
    let (harness, id) = switch().await;
    at_once(&harness.app).await;
    minute(&harness, &id, 50, 50).await;
    let first = harness.open_alerts()[0].id.clone();

    // One recovers. The port has not.
    minute(&harness, &id, 0, 50).await;
    minute(&harness, &id, 0, 50).await;
    // Nor when the other is under the limit and not yet under the value at
    // which this rule calls a port clean (1 a second).
    minute(&harness, &id, 0, 5).await;
    let open = harness.open_alerts();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, first);
    assert!(alerts(&harness.app, "resolved").is_empty());
    assert!(
        would_raise(&harness.app, RULE).await.is_empty(),
        "5 a second would not raise it anew"
    );

    minute(&harness, &id, 0, 0).await;
    assert!(harness.open_alerts().is_empty());
    let over = alerts(&harness.app, "resolved");
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].id, first);
}

#[tokio::test(start_paused = true)]
async fn the_wait_goes_on_while_either_direction_is_over_and_ends_when_both_are_clean() {
    let (harness, id) = switch().await;
    // Three minutes coming in, then three going out: the port has had errors
    // for all of it.
    for (coming_in, going_out) in [(36, 0), (36, 0), (36, 0), (0, 40), (0, 40)] {
        minute(&harness, &id, coming_in, going_out).await;
        assert!(harness.all_alerts().is_empty());
    }
    minute(&harness, &id, 0, 40).await;
    assert_eq!(said(&harness.app, "open"), [about(OUT, 40.0)]);

    // A minute without errors ends the alert, and another one a wait.
    minute(&harness, &id, 0, 0).await;
    for _ in 0..4 {
        minute(&harness, &id, 36, 0).await;
    }
    minute(&harness, &id, 0, 0).await;
    for _ in 0..5 {
        minute(&harness, &id, 36, 0).await;
        assert!(harness.open_alerts().is_empty(), "the wait began again");
    }
    minute(&harness, &id, 36, 0).await;
    assert_eq!(said(&harness.app, "open"), [about(IN, 36.0)]);
}

#[tokio::test(start_paused = true)]
async fn a_port_that_is_gone_takes_its_alert_and_its_wait_with_it() {
    let (harness, id) = switch().await;
    let take_out = |harness: &Harness| {
        harness.snmp.edit("10.0.0.1:161", |agent| {
            agent.interfaces.retain(|port| port.name != PORT);
        });
    };
    let put_back = |harness: &Harness| {
        harness.snmp.edit("10.0.0.1:161", |agent| {
            agent.interfaces.insert(0, AgentIf::up(PORT, 1_000));
        });
    };

    // Two minutes into the wait the module is pulled out. It is back an hour
    // later, and the first errors it takes are not an hour of errors.
    minute(&harness, &id, 36, 0).await;
    minute(&harness, &id, 36, 0).await;
    take_out(&harness);
    minute(&harness, &id, 0, 0).await;
    tokio::time::sleep(MINUTE * 60).await;
    put_back(&harness);
    // The hour is the device's too, and its ports have to be read twice
    // before there is a rate.
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.uptime_ticks = agent.uptime_ticks.map(|ticks| ticks + 360_000);
    });
    minute(&harness, &id, 0, 0).await;
    for _ in 0..5 {
        minute(&harness, &id, 36, 0).await;
        assert!(harness.all_alerts().is_empty(), "five minutes, seen anew");
    }
    minute(&harness, &id, 36, 0).await;
    assert_eq!(said(&harness.app, "open"), [about(IN, 36.0)]);

    // Pulled out again: nothing about it can be true any more, and nothing
    // the store still holds about it is taken for the present.
    take_out(&harness);
    minute(&harness, &id, 0, 0).await;
    assert!(harness.open_alerts().is_empty());
    assert!(
        harness.all_alerts()[0]
            .detail
            .contains("no longer reported"),
        "{}",
        harness.all_alerts()[0].detail
    );
    assert!(would_raise(&harness.app, RULE).await.is_empty());
}

/// A port whose link goes down has no speed any more on many a switch, and so
/// no utilisation. Waiting for that to be read again would keep a full link
/// on the list for as long as the cable is out.
#[tokio::test(start_paused = true)]
async fn a_full_port_that_loses_its_link_is_not_full_any_more() {
    let (harness, id) = switch().await;
    let rule = json!({"id": "builtin.interface_utilisation", "enabled": true, "for_s": 0});
    harness.rpc("alerts.rules.save", rule).await;
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.interfaces[0].in_octets += 950_000_000 / 8 * 60;
    });
    minute(&harness, &id, 0, 0).await;
    assert_eq!(said(&harness.app, "open"), [about("if.util_pct", 95.0)]);

    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.interfaces[0].oper_up = false;
        agent.interfaces[0].speed_mbps = 0;
    });
    let poll = minute(&harness, &id, 0, 0).await;
    assert_eq!(poll.measure("if.util_pct", PORT), None);
    assert!(poll.measure("if.util_pct", OTHER).is_some());
    assert!(
        harness.open_alerts().is_empty(),
        "{:#?}",
        harness.open_alerts()
    );
}

/// Nobody having read which ports there are is not the same as there being
/// none: what was measured is then all there is to go by.
#[tokio::test(start_paused = true)]
async fn without_a_list_of_the_ports_a_rule_is_tried_on_what_was_measured() {
    let (harness, id) = switch().await;
    at_once(&harness.app).await;
    minute(&harness, &id, 36, 0).await;
    assert_eq!(would_raise(&harness.app, RULE).await, [about(IN, 36.0)]);
    harness
        .app
        .store()
        .with(|conn| conn.execute("DELETE FROM monitor_interfaces", []))
        .unwrap();
    assert_eq!(would_raise(&harness.app, RULE).await, [about(IN, 36.0)]);
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_the_alert_stands_and_a_wait_begins_again() {
    let (harness, id) = switch().await;
    for _ in 0..6 {
        minute(&harness, &id, 36, 0).await;
    }
    let first = harness.open_alerts()[0].id.clone();

    // The first poll after a start has no rates, which says nothing about
    // either direction; the next one sees the same errors.
    close_and_start(&harness.app);
    let blind = minute(&harness, &id, 36, 0).await;
    assert_eq!(blind.measure(IN, PORT), None);
    let open = harness.open_alerts();
    assert_eq!(open.len(), 1);
    assert_eq!((&open[0].id, open[0].count), (&first, 1));
    minute(&harness, &id, 36, 0).await;
    let open = harness.open_alerts();
    assert_eq!(open.len(), 1);
    assert_eq!((&open[0].id, open[0].count), (&first, 2));
    // Errors that ended while nobody was looking end it.
    minute(&harness, &id, 0, 0).await;
    assert!(harness.open_alerts().is_empty());

    // A wait is for something that is being watched: the minutes before the
    // application was closed are not counted.
    for _ in 0..4 {
        minute(&harness, &id, 36, 0).await;
    }
    close_and_start(&harness.app);
    minute(&harness, &id, 36, 0).await;
    for _ in 0..5 {
        minute(&harness, &id, 36, 0).await;
        assert!(harness.open_alerts().is_empty());
    }
    minute(&harness, &id, 36, 0).await;
    assert_eq!(said(&harness.app, "open"), [about(IN, 36.0)]);
}

#[tokio::test(start_paused = true)]
async fn a_rule_that_watches_for_too_little_lets_the_lowest_speak() {
    let (harness, id) = switch().await;
    let rule = harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "Silent uplink",
                   "condition": {"type": "threshold", "metric": "if.*_bps", "instance": PORT,
                                 "op": "lt", "value": 1_000.0, "clear_value": 2_000.0}}),
        )
        .await;
    let rule = rule["id"].as_str().unwrap();
    // 60 s of octets that make these many bits a second.
    let traffic = async |in_bps: u64, out_bps: u64| {
        harness.snmp.edit("10.0.0.1:161", |agent| {
            agent.interfaces[0].in_octets += in_bps * 60 / 8;
            agent.interfaces[0].out_octets += out_bps * 60 / 8;
        });
        minute(&harness, &id, 0, 0).await;
    };
    traffic(400, 8_000).await;
    let expected = [about("if.in_bps", 400.0)];
    assert_eq!(said(&harness.app, "open"), expected);
    assert_eq!(would_raise(&harness.app, rule).await, expected);
    traffic(400, 80).await;
    assert_eq!(said(&harness.app, "open"), [about("if.out_bps", 80.0)]);
    traffic(8_000, 80).await;
    assert_eq!(said(&harness.app, "open"), [about("if.out_bps", 80.0)]);
    traffic(8_000, 8_000).await;
    assert!(harness.open_alerts().is_empty());
    assert_eq!(harness.all_alerts().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_series_that_stopped_is_told_while_its_neighbour_goes_on() {
    // The other rule that takes a pattern: nothing recorded for a while.
    let (harness, id) = switch().await;
    let rule = harness
        .rpc(
            "alerts.rules.save",
            json!({"name": "No error counters",
                   "condition": {"type": "no_data", "metric": "if.*_err_ps", "for_s": 600}}),
        )
        .await;
    let rule = rule["id"].as_str().unwrap();
    // Only what a poll recorded matters to it, so the polls are made here:
    // for a quarter of an hour the errors coming in are not among them.
    let record = async |series: &[&str]| {
        tokio::time::sleep(MINUTE * 5).await;
        let at = harness.now();
        let measures: Vec<Measure> = series
            .iter()
            .map(|metric| Measure::new(metric, PORT, 0.0))
            .collect();
        crate::poll::write_samples(&harness.app, &id, at, &measures).unwrap();
        let poll = Poll {
            device_id: id.clone(),
            device: "SW1".into(),
            at,
            ok: true,
            measures,
            ..Poll::default()
        };
        crate::rules::evaluate(&harness.app, &poll).await;
    };
    record(&[IN, OUT]).await;
    record(&[OUT]).await;
    record(&[OUT]).await;
    assert!(harness.all_alerts().is_empty(), "ten minutes, not more");
    record(&[OUT]).await;
    record(&[OUT]).await;
    let open = harness.open_alerts();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].count, 2, "one alert, seen twice");
    assert_eq!(open[0].instance.as_deref(), Some(PORT));
    assert!(open[0].detail.starts_with(IN), "{}", open[0].detail);
    assert_eq!(would_raise(&harness.app, rule).await.len(), 1);

    record(&[IN, OUT]).await;
    assert!(harness.open_alerts().is_empty());
    assert_eq!(harness.all_alerts().len(), 1);
}

// ------------------------------------- a switch over its command line

/// A platform that says what a port has taken, each way, as text. A text
/// counter that goes down was cleared: there is no rate for that minute.
const PROFILE: &str = r#"
id: test_port_errors
name: Test IOS with error counters
vendor: Test
os: IOS
cli:
  prompt: '^(?P<host>[\w.\-]{1,63})(\([\w\-/. ]+\))?[>#]\s?$'
  user_prompt: '^[\w.\-]{1,63}>\s?$'
  enable: {}
  init: ['terminal length 0']
  errors: ['^% ']
policy:
  read_only: ['^show ', '^terminal (length|width) ']
collect:
  interfaces:
    - command: show interfaces errors
      parser: {regex: '(?m)^(?P<name>\S+)\s+(?P<oper>up|down)\s+(?P<in>\d+)\s+(?P<out>\d+)\s*$'}
      map:
        name: name
        oper_up: "oper == 'up'"
        counters.in_errors: in
        counters.out_errors: out
  health:
    - command: show system uptime
      parser: {regex: 'uptime (?P<uptime>\d+) seconds'}
      map: {uptime_s: uptime}
"#;

/// A switch in a lab, whose ports a test counts for.
struct Console {
    lab: Lab,
    id: String,
    uptime_s: u64,
    /// Port, errors in, errors out.
    ports: Vec<(&'static str, u64, u64)>,
}

impl Console {
    async fn new() -> Console {
        let mut builder = nocturne_app::testing::builder();
        crate::init(&mut builder);
        builder.state(MonitorState::fake(
            std::sync::Arc::new(crate::clock::VirtualClock::new(crate::testing::epoch())),
            std::sync::Arc::new(FakeProbe::default()),
            std::sync::Arc::new(FakeSnmp::default()),
        ));
        let lab = nocturne_app::testing::lab(builder, &["SW1"]).await;
        nocturne_app::profiles::save(&lab.app, PROFILE).expect("the profile loads");
        let id = lab.id("SW1");
        for (method, params) in [
            (
                "devices.update",
                json!({"id": id, "profile": "test_port_errors",
                       "monitor": {"enabled": true, "icmp": true, "snmp": false, "interval_s": 60}}),
            ),
            (
                "alerts.rules.save",
                json!({"id": RULE, "scope": {"include_lab": true}}),
            ),
        ] {
            lab.app.rpc(method, params).await.unwrap();
        }
        let mut console = Console {
            lab,
            id,
            uptime_s: 100_000,
            ports: vec![(PORT, 0, 0), (OTHER, 0, 0)],
        };
        console.minute(0, 0).await;
        console
    }

    /// A minute in which the port takes this many errors a second, each way,
    /// and the poll at the end of it.
    async fn minute(&mut self, coming_in: u64, going_out: u64) -> Poll {
        tokio::time::sleep(MINUTE).await;
        self.uptime_s += 60;
        let mut listing = String::new();
        for (name, errors_in, errors_out) in &mut self.ports {
            if *name == PORT {
                *errors_in += coming_in * 60;
                *errors_out += going_out * 60;
            }
            listing.push_str(&format!("{name}  up  {errors_in}  {errors_out}\n"));
        }
        let uptime = format!("Device uptime {} seconds\n", self.uptime_s);
        self.lab.fake("SW1").with(|state| {
            state
                .outputs
                .insert("show interfaces errors".into(), listing);
            state.outputs.insert("show system uptime".into(), uptime);
        });
        let poll = crate::poll::poll_device(&self.lab.app, &self.id)
            .await
            .expect("the poll runs");
        assert!(poll.interfaces_read, "{:?}", poll.sources);
        crate::rules::evaluate(&self.lab.app, &poll).await;
        poll
    }

    /// `clear counters` on the port with the errors, which is what somebody
    /// who looks at it does first.
    fn clear_counters(&mut self) {
        for (name, errors_in, errors_out) in &mut self.ports {
            if *name == PORT {
                (*errors_in, *errors_out) = (0, 0);
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_direction_nobody_could_read_ends_neither_the_alert_nor_the_wait() {
    let mut console = Console::new().await;
    // Three minutes of errors coming in, then the counters are cleared: what
    // came in during that minute is not known, what went out is still 0.
    for _ in 0..3 {
        console.minute(36, 0).await;
    }
    console.clear_counters();
    let cleared = console.minute(36, 0).await;
    assert_eq!(cleared.measure(IN, PORT), None);
    assert_eq!(cleared.measure(OUT, PORT), Some(0.0));
    console.minute(36, 0).await;
    assert!(alerts(&console.lab.app, "open").is_empty());
    console.minute(36, 0).await;
    assert_eq!(
        said(&console.lab.app, "open"),
        [about(IN, 36.0)],
        "five minutes after the first errors, not after the clearing"
    );
    let first = alerts(&console.lab.app, "open")[0].id.clone();

    // The same while the alert is open, and with the application closed in
    // between: what the direction was at last is in the store.
    console.clear_counters();
    let cleared = console.minute(36, 0).await;
    assert_eq!(cleared.measure(IN, PORT), None);
    close_and_start(&console.lab.app);
    console.minute(36, 0).await;
    console.clear_counters();
    let cleared = console.minute(36, 0).await;
    assert_eq!(
        (cleared.measure(IN, PORT), cleared.measure(OUT, PORT)),
        (None, Some(0.0))
    );
    assert!(alerts(&console.lab.app, "resolved").is_empty());
    let open = alerts(&console.lab.app, "open");
    assert_eq!(open.len(), 1);
    assert_eq!((&open[0].id, open[0].count), (&first, 1));

    // Read again and clean: now it is known.
    console.minute(0, 0).await;
    assert!(alerts(&console.lab.app, "open").is_empty());
    assert_eq!(alerts(&console.lab.app, "resolved").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_direction_that_was_clean_when_it_was_last_read_holds_nothing_open() {
    let mut console = Console::new().await;
    at_once(&console.lab.app).await;
    // Errors go out; a few came in once, long ago.
    console.minute(1, 0).await;
    for _ in 0..3 {
        console.minute(0, 36).await;
    }
    assert_eq!(said(&console.lab.app, "open"), [about(OUT, 36.0)]);
    // The errors have stopped, and the counter of what comes in starts again
    // at the same poll. It had nothing to say against the all-clear before.
    console.ports[0].1 = 0;
    let poll = console.minute(0, 0).await;
    assert_eq!(poll.measure(IN, PORT), None);
    assert_eq!(poll.measure(OUT, PORT), Some(0.0));
    assert!(alerts(&console.lab.app, "open").is_empty());
}

/// Few errors are not none: between the two limits of the rule the alert is
/// kept, and a minute without a reading is no reason to end it either.
#[tokio::test(start_paused = true)]
async fn a_direction_that_still_held_the_alert_holds_it_while_it_is_not_read() {
    let mut console = Console::new().await;
    at_once(&console.lab.app).await;
    console.minute(36, 0).await;
    console.minute(5, 0).await;
    assert_eq!(alerts(&console.lab.app, "open").len(), 1);
    console.clear_counters();
    let cleared = console.minute(5, 0).await;
    assert_eq!(
        (cleared.measure(IN, PORT), cleared.measure(OUT, PORT)),
        (None, Some(0.0))
    );
    assert_eq!(alerts(&console.lab.app, "open").len(), 1);
    console.minute(0, 0).await;
    assert!(alerts(&console.lab.app, "open").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_port_with_no_reading_at_all_is_not_a_port_that_is_gone() {
    let mut console = Console::new().await;
    at_once(&console.lab.app).await;
    for _ in 0..2 {
        console.minute(36, 36).await;
    }
    let first = alerts(&console.lab.app, "open")[0].id.clone();
    let ids = |app: &App, state: &str| -> Vec<String> {
        alerts(app, state).into_iter().map(|a| a.id).collect()
    };

    // Both counters cleared: the port is there and has nothing to say, while
    // its neighbour is measured.
    console.clear_counters();
    let cleared = console.minute(36, 36).await;
    assert_eq!(cleared.measure(IN, PORT), None);
    assert_eq!(cleared.measure(OUT, PORT), None);
    assert_eq!(cleared.measure(IN, OTHER), Some(0.0));
    assert_eq!(ids(&console.lab.app, "open"), [first.as_str()]);

    // Errors go on: the same alert, not a new one that wakes somebody again.
    console.minute(36, 36).await;
    let open: Vec<Value> = alerts(&console.lab.app, "open")
        .into_iter()
        .map(|alert| json!([alert.id, alert.count]))
        .collect();
    assert_eq!(open, [json!([first, 3])]);

    // The device is restarted. No port has a rate, and the one with the
    // alert is not there any more.
    console.ports.remove(0);
    console.uptime_s = 0;
    let restarted = console.minute(0, 0).await;
    assert!(restarted.rebooted);
    assert!(restarted.measure(IN, OTHER).is_none());
    assert!(ids(&console.lab.app, "open").is_empty());
    assert_eq!(ids(&console.lab.app, "resolved"), [first]);
}
