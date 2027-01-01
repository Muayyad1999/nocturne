//! Each physical check as a table: the problem, the healthy case, the
//! look-alike that must stay quiet, and the case where the data does not
//! allow a verdict.

use nocturne_app::store::LogEntry;
use nocturne_drivers::model::{Counters, Interface};

use crate::model::{Severity, insight_id};
use crate::settings::Settings;
use crate::testdata::*;
use crate::world::{DeviceData, World};

/// Two switches cabled together, each reporting the other.
fn pair(a: Interface, b: Interface) -> World {
    let (a_name, b_name) = (a.name.clone(), b.name.clone());
    world(vec![
        device("a", "SW1")
            .interfaces(vec![a])
            .neighbors(vec![neighbor(&a_name, "SW2", &b_name)]),
        device("b", "SW2")
            .interfaces(vec![b])
            .neighbors(vec![neighbor(&b_name, "SW1", &a_name)]),
    ])
}

// ----------------------------------------------------------------- duplex

#[test]
fn duplex_mismatch_table() {
    // Positive: resolved half against resolved full.
    let found = run(
        "duplex_mismatch",
        &pair(
            port("GigabitEthernet0/1", 100_000_000, "half"),
            port("GigabitEthernet0/2", 100_000_000, "a-full"),
        ),
    );
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    let finding = &found.findings[0];
    assert_eq!(finding.related[0].device_id, "b");
    assert!(finding.title.contains("half duplex"));
    assert!(
        finding
            .evidence
            .iter()
            .any(|item| item.value.contains("half")),
        "the evidence carries what each end reported"
    );

    // Negative: both ends agree, however they spell it.
    assert!(
        run(
            "duplex_mismatch",
            &pair(
                port("GigabitEthernet0/1", 1_000_000_000, "Full-duplex"),
                port("GigabitEthernet0/2", 1_000_000_000, "a-full"),
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: 10 Mb/s half duplex at both ends. Legacy equipment
    // agreeing is not a mismatch — and this is why the check compares the two
    // ends rather than looking for the word "half".
    assert!(
        run(
            "duplex_mismatch",
            &pair(
                port("Ethernet0/1", 10_000_000, "half"),
                port("Ethernet0/2", 10_000_000, "half"),
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike 2: `auto` is not a verdict, so nothing is compared.
    let negotiating = run(
        "duplex_mismatch",
        &pair(
            port("GigabitEthernet0/1", 100_000_000, "auto"),
            port("GigabitEthernet0/2", 100_000_000, "full"),
        ),
    );
    assert!(negotiating.findings.is_empty());
    assert_eq!(
        negotiating.skips().count(),
        2,
        "both ends are not evaluated"
    );

    // Not enough data: no link at all.
    let alone = run(
        "duplex_mismatch",
        &world(vec![device("a", "SW1").interfaces(vec![port(
            "GigabitEthernet0/1",
            100_000_000,
            "half",
        )])]),
    );
    assert!(alone.findings.is_empty());
    assert_eq!(
        alone.skips().map(|(_, reason)| reason).collect::<Vec<_>>(),
        [crate::checks::NO_LINK]
    );
}

#[test]
fn duplex_mismatch_only_offers_a_fix_to_the_end_that_forces_it() {
    let mismatch = |a_config: &str, b_config: &str| -> crate::report::CheckReport {
        let a = port("GigabitEthernet0/1", 100_000_000, "half");
        let b = port("GigabitEthernet0/2", 100_000_000, "full");
        let world = world(vec![
            device("a", "SW1")
                .interfaces(vec![a])
                .neighbors(vec![neighbor(
                    "GigabitEthernet0/1",
                    "SW2",
                    "GigabitEthernet0/2",
                )])
                .config(a_config),
            device("b", "SW2")
                .interfaces(vec![b])
                .neighbors(vec![neighbor(
                    "GigabitEthernet0/2",
                    "SW1",
                    "GigabitEthernet0/1",
                )])
                .config(b_config),
        ]);
        run("duplex_mismatch", &world)
    };

    // The half end forces it: the fix belongs here.
    let ours = mismatch(
        "interface GigabitEthernet0/1\n duplex half\n",
        "interface GigabitEthernet0/2\n",
    );
    let suggestion = ours.findings[0].suggestion.as_ref().unwrap();
    assert_eq!(
        suggestion.config_lines.as_deref(),
        Some(
            [
                "interface GigabitEthernet0/1".to_string(),
                "duplex auto".to_string()
            ]
            .as_slice()
        )
    );

    // The far end forces it: no configuration lines, because applying them
    // here would not fix anything.
    let theirs = mismatch(
        "interface GigabitEthernet0/1\n",
        "interface GigabitEthernet0/2\n duplex full\n",
    );
    let suggestion = theirs.findings[0].suggestion.as_ref().unwrap();
    assert_eq!(suggestion.config_lines, None);
    assert!(suggestion.text.contains("SW2"));

    // Neither configuration explains it: still no lines.
    let neither = mismatch(
        "interface GigabitEthernet0/1\n",
        "interface GigabitEthernet0/2\n",
    );
    assert_eq!(
        neither.findings[0]
            .suggestion
            .as_ref()
            .unwrap()
            .config_lines,
        None
    );
}

#[test]
fn half_duplex_uplink_table() {
    let with_neighbour = |speed: u64, duplex: &str| {
        world(vec![
            device("a", "SW1")
                .interfaces(vec![port("GigabitEthernet0/1", speed, duplex)])
                .neighbors(vec![neighbor("GigabitEthernet0/1", "ap-3", "eth0")]),
        ])
    };

    // Positive: 100 Mb/s half duplex with something plugged in.
    let found = run("half_duplex_uplink", &with_neighbour(100_000_000, "a-half"));
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);

    // Negative: full duplex.
    assert!(
        run("half_duplex_uplink", &with_neighbour(1_000_000_000, "full"))
            .findings
            .is_empty()
    );

    // Look-alike 1: 10 Mb/s half duplex is what 10BASE-T does.
    assert!(
        run("half_duplex_uplink", &with_neighbour(10_000_000, "half"))
            .findings
            .is_empty()
    );

    // Look-alike 2: a port with no neighbour. A half-duplex printer is not a
    // network fault, and this check is about links.
    let no_neighbour = world(vec![
        device("a", "SW1")
            .interfaces(vec![port("GigabitEthernet0/1", 100_000_000, "half")])
            .neighbors(vec![]),
    ]);
    assert!(run("half_duplex_uplink", &no_neighbour).findings.is_empty());

    // Look-alike 3: the far end is managed and full duplex — that is a duplex
    // mismatch, reported once, by `duplex_mismatch`.
    let managed = pair(
        port("GigabitEthernet0/1", 100_000_000, "half"),
        port("GigabitEthernet0/2", 100_000_000, "full"),
    );
    assert!(run("half_duplex_uplink", &managed).findings.is_empty());
    assert_eq!(run("duplex_mismatch", &managed).findings.len(), 1);

    // Not enough data: no neighbours collected at all.
    let unknown = run(
        "half_duplex_uplink",
        &world(vec![device("a", "SW1").interfaces(vec![port(
            "GigabitEthernet0/1",
            100_000_000,
            "half",
        )])]),
    );
    assert!(unknown.findings.is_empty());
    assert_eq!(unknown.skips().count(), 1);
}

// ------------------------------------------------------------ speed and MTU

#[test]
fn speed_mismatch_table() {
    // Positive.
    let found = run(
        "speed_mismatch",
        &pair(
            port("GigabitEthernet0/1", 1_000_000_000, "full"),
            port("GigabitEthernet0/2", 100_000_000, "full"),
        ),
    );
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert!(found.findings[0].title.contains("1 Gb/s"));

    // Negative.
    assert!(
        run(
            "speed_mismatch",
            &pair(
                port("GigabitEthernet0/1", 1_000_000_000, "full"),
                port("GigabitEthernet0/2", 1_000_000_000, "full"),
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike: a down link. What a down port calls its speed is the
    // configured maximum, so the ends "disagreeing" means nothing.
    let mut down_a = port("GigabitEthernet0/1", 1_000_000_000, "full");
    down_a.oper_up = Some(false);
    let down = pair(down_a, port("GigabitEthernet0/2", 100_000_000, "full"));
    let report = run("speed_mismatch", &down);
    assert!(report.findings.is_empty());
    assert_eq!(report.skips().count(), 2);

    // Not enough data: one end reports no speed.
    let mut unknown = port("GigabitEthernet0/2", 0, "full");
    unknown.speed_bps = None;
    let report = run(
        "speed_mismatch",
        &pair(port("GigabitEthernet0/1", 1_000_000_000, "full"), unknown),
    );
    assert!(report.findings.is_empty());
    assert_eq!(report.skips().count(), 2);
}

#[test]
fn mtu_mismatch_table() {
    let with_mtus = |a: Option<u64>, b: Option<u64>| {
        let mut one = port("GigabitEthernet0/1", 1_000_000_000, "full");
        let mut other = port("GigabitEthernet0/2", 1_000_000_000, "full");
        one.mtu = a;
        other.mtu = b;
        pair(one, other)
    };

    // Positive: a jumbo-frame end against a standard one.
    let found = run("mtu_mismatch", &with_mtus(Some(9216), Some(1500)));
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);

    // Negative: the same MTU.
    assert!(
        run("mtu_mismatch", &with_mtus(Some(1500), Some(1500)))
            .findings
            .is_empty()
    );

    // Look-alike: 1500 against 1514. The same MTU counted with and without
    // the Ethernet header and FCS — reporting it would be noise on every
    // mixed-vendor link in the estate.
    assert!(
        run("mtu_mismatch", &with_mtus(Some(1500), Some(1514)))
            .findings
            .is_empty()
    );
    assert!(
        run("mtu_mismatch", &with_mtus(Some(9216), Some(9198)))
            .findings
            .is_empty()
    );

    // Not enough data.
    let report = run("mtu_mismatch", &with_mtus(Some(1500), None));
    assert!(report.findings.is_empty());
    assert_eq!(report.skips().count(), 2);
}

// --------------------------------------------------------- interface errors

fn with_counters(before: Counters, now: Counters, minutes: i64) -> World {
    let mut then = port("GigabitEthernet0/1", 1_000_000_000, "full");
    then.counters = before;
    let mut latest = port("GigabitEthernet0/1", 1_000_000_000, "full");
    latest.counters = now;
    world(vec![
        device("a", "SW1")
            .interfaces_at(vec![latest], NOW)
            .previous_interfaces(vec![then], NOW - minutes * 60_000),
    ])
}

#[test]
fn interface_errors_table() {
    // Positive: errors growing fast against the traffic carried.
    let found = run(
        "interface_errors",
        &with_counters(
            counters(100, 100, 1_000_000),
            counters(900, 900, 2_000_000),
            10,
        ),
    );
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert_eq!(
        found.findings[0].title,
        "SW1 GigabitEthernet0/1 is taking input errors: 1 packet in 1,251 arrived damaged"
    );
    let evidence = |label: &str| {
        found.findings[0]
            .evidence
            .iter()
            .find(|item| item.label == label)
            .map(|item| item.value.as_str())
    };
    assert_eq!(
        evidence("Growth"),
        Some("+800 input errors in 10 minutes (100 → 900)")
    );
    assert_eq!(
        evidence("Rate"),
        Some("799 errors per million packets (1,000,800 packets arrived), reported from 100")
    );

    // Negative: counters that are not moving.
    assert!(
        run(
            "interface_errors",
            &with_counters(
                counters(5_000, 5_000, 1_000_000),
                counters(5_000, 5_000, 9_000_000),
                10
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: a large counter that is not growing. Every port that was
    // ever unplugged has errors since boot; only the difference counts.
    let since_boot = run(
        "interface_errors",
        &with_counters(
            counters(1_000_000, 900_000, 10),
            counters(1_000_000, 900_000, 5_000_000),
            10,
        ),
    );
    assert!(since_boot.findings.is_empty());
    assert_eq!(
        since_boot.evaluated().len(),
        1,
        "it was decided, not skipped"
    );

    // Look-alike 2: a handful of new errors on a very busy port.
    assert!(
        run(
            "interface_errors",
            &with_counters(counters(0, 0, 0), counters(20, 20, 100_000_000), 10)
        )
        .findings
        .is_empty()
    );

    // Look-alike 3: counters cleared — the delta is negative, so there is no
    // rate to read and the port is not evaluated.
    let cleared = run(
        "interface_errors",
        &with_counters(counters(5_000, 5_000, 9_000_000), counters(3, 3, 1_000), 10),
    );
    assert!(cleared.findings.is_empty());
    assert_eq!(cleared.skips().count(), 1);

    // Not enough data: only one collection.
    let once = run(
        "interface_errors",
        &world(vec![device("a", "SW1").interfaces(vec![port(
            "GigabitEthernet0/1",
            1_000_000_000,
            "full",
        )])]),
    );
    assert!(once.findings.is_empty());
    assert_eq!(once.skips().count(), 1);

    // Not enough data: collections seconds apart are not a rate.
    let mut latest = port("GigabitEthernet0/1", 1_000_000_000, "full");
    latest.counters = counters(900, 900, 2_000);
    let mut then = port("GigabitEthernet0/1", 1_000_000_000, "full");
    then.counters = counters(100, 100, 1_000);
    let too_close = run(
        "interface_errors",
        &world(vec![
            device("a", "SW1")
                .interfaces_at(vec![latest], NOW)
                .previous_interfaces(vec![then], NOW - 10_000),
        ]),
    );
    assert!(too_close.findings.is_empty());
    assert_eq!(too_close.skips().count(), 1);

    // With no packet counts the check falls back on errors a minute.
    let no_packets = run(
        "interface_errors",
        &with_counters(
            Counters {
                in_errors: Some(0),
                ..Counters::default()
            },
            Counters {
                in_errors: Some(600),
                ..Counters::default()
            },
            10,
        ),
    );
    assert_eq!(no_packets.findings.len(), 1);
    assert!(no_packets.findings[0].title.contains("a minute"));
}

// -------------------------------------------------------------- flapping

fn sampled(world: &mut World, device_id: &str, instance: &str, values: &[(i64, f64)]) {
    let series = world
        .store()
        .series_id(device_id, "if.oper", instance)
        .expect("series");
    let samples: Vec<(i64, i64, f64)> = values
        .iter()
        .map(|(at, value)| (series, *at, *value))
        .collect();
    world.store().samples_insert(&samples).expect("samples");
    world.reindex_series();
}

/// What a tester saw: 22 errors on a port that had received three packets
/// were "7450311 errors per million packets (3 packets)".
#[test]
fn a_rate_over_a_handful_of_packets_is_not_a_rate() {
    let found = run(
        "interface_errors",
        &with_counters(counters(0, 0, 0), counters(22, 0, 3), 60),
    );
    assert_eq!(
        found.findings[0].title,
        "SW1 GigabitEthernet0/1 is taking input errors: 22 errors and only 3 good packets in 60 \
         minutes"
    );
    assert_eq!(found.findings[0].severity, Some(Severity::Medium));
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .all(|item| !item.value.contains("million")),
        "nowhere in it"
    );

    // No packet counters at all: errors a minute, and no severity made of a
    // figure that is compared with errors per million packets.
    let uncounted = |errors: u64| {
        let without = |errors: u64| Counters {
            crc: Some(errors),
            ..Counters::default()
        };
        run(
            "interface_errors",
            &with_counters(without(0), without(errors), 10),
        )
    };
    let found = uncounted(50_000);
    assert_eq!(
        found.findings[0].title,
        "SW1 GigabitEthernet0/1 is taking input errors: 5000.0 a minute"
    );
    assert_eq!(found.findings[0].severity, Some(Severity::Medium));
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .any(|item| item.value.contains("CRC errors")),
        "the counter that grew is the one that is shown"
    );
}

#[test]
fn interface_flapping_table() {
    let minute = 60_000;
    let mut flapping = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    sampled(
        &mut flapping,
        "a",
        "GigabitEthernet0/1",
        &[
            (NOW - 50 * minute, 1.0),
            (NOW - 40 * minute, 0.0),
            (NOW - 30 * minute, 1.0),
            (NOW - 20 * minute, 0.0),
            (NOW - 10 * minute, 1.0),
        ],
    );
    let found = run("interface_flapping", &flapping);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert!(found.findings[0].title.contains("4 times"));

    // Negative: a port that stayed up.
    let mut steady = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    sampled(
        &mut steady,
        "a",
        "GigabitEthernet0/1",
        &[(NOW - 50 * minute, 1.0), (NOW - 10 * minute, 1.0)],
    );
    assert!(run("interface_flapping", &steady).findings.is_empty());

    // Look-alike: a port that flapped and has since been shut. That is
    // history, and somebody dealt with it.
    let mut shut = port("GigabitEthernet0/1", 1_000_000_000, "full");
    shut.admin_up = Some(false);
    shut.oper_up = Some(false);
    let mut dealt_with = world(vec![device("a", "SW1").interfaces(vec![shut])]);
    sampled(
        &mut dealt_with,
        "a",
        "GigabitEthernet0/1",
        &[
            (NOW - 50 * minute, 1.0),
            (NOW - 40 * minute, 0.0),
            (NOW - 30 * minute, 1.0),
            (NOW - 20 * minute, 0.0),
            (NOW - 10 * minute, 1.0),
        ],
    );
    assert!(run("interface_flapping", &dealt_with).findings.is_empty());

    // Not enough data: nothing watched the port, so it is not called stable.
    let unwatched = run(
        "interface_flapping",
        &world(vec![device("a", "SW1").interfaces(vec![port(
            "GigabitEthernet0/1",
            1_000_000_000,
            "full",
        )])]),
    );
    assert!(unwatched.findings.is_empty());
    assert_eq!(unwatched.skips().count(), 1);
}

#[test]
fn interface_flapping_falls_back_to_the_devices_own_log() {
    let logging = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/5",
        1_000_000_000,
        "full",
    )])]);
    // IOS reports one flap twice — `%LINK-3-UPDOWN` and
    // `%LINEPROTO-5-UPDOWN` — so what is counted is state *changes*, not log
    // lines. These ten entries are five changes of state.
    let mut at = NOW - 50 * 60_000;
    for state in ["down", "up", "down", "up", "down"] {
        for facility in [
            "%LINK-3-UPDOWN: Interface",
            "%LINEPROTO-5-UPDOWN: Line protocol on Interface",
        ] {
            logging
                .store()
                .log_append(&LogEntry {
                    id: 0,
                    ts: at,
                    stream: "syslog".into(),
                    device_id: Some("a".into()),
                    severity: Some(3),
                    source: "10.0.0.2".into(),
                    message: format!("{facility} GigabitEthernet0/5, changed state to {state}"),
                    body: None,
                })
                .expect("append");
            at += 1_000;
        }
        at += 60_000;
    }
    let found = run("interface_flapping", &logging);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/5"]);
    assert!(
        found.findings[0].title.contains("4 times"),
        "ten log lines for five states are four changes, not ten: {}",
        found.findings[0].title
    );
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .any(|item| item.value.contains("log entries")),
        "the evidence says where the count came from"
    );

    // Two log lines for one flap are one change of state, which is under the
    // threshold: a single flap is not a flapping port.
    let one_flap = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/5",
        1_000_000_000,
        "full",
    )])]);
    for (index, (facility, state)) in [
        ("%LINK-3-UPDOWN: Interface", "down"),
        ("%LINEPROTO-5-UPDOWN: Line protocol on Interface", "down"),
        ("%LINK-3-UPDOWN: Interface", "up"),
        ("%LINEPROTO-5-UPDOWN: Line protocol on Interface", "up"),
    ]
    .into_iter()
    .enumerate()
    {
        one_flap
            .store()
            .log_append(&LogEntry {
                id: 0,
                ts: NOW - 600_000 + index as i64 * 1_000,
                stream: "syslog".into(),
                device_id: Some("a".into()),
                severity: Some(3),
                source: "10.0.0.2".into(),
                message: format!("{facility} GigabitEthernet0/5, changed state to {state}"),
                body: None,
            })
            .expect("append");
    }
    let report = run("interface_flapping", &one_flap);
    assert!(report.findings.is_empty());
    assert_eq!(report.evaluated().len(), 1, "it was decided, not skipped");
}

/// Five changes of state of one port in the device's own log, ten minutes apart.
fn logged_flaps(world: &World, interface: &str) {
    for (index, state) in ["down", "up", "down", "up", "down", "up"]
        .into_iter()
        .enumerate()
    {
        logged(
            world,
            "a",
            NOW - 55 * 60_000 + index as i64 * 600_000,
            &format!("%LINK-3-UPDOWN: Interface {interface}, changed state to {state}"),
        );
    }
}

#[test]
fn an_if_oper_series_with_no_sample_in_it_does_not_hide_the_devices_own_log() {
    // A read of `if.oper` through `metrics.query` creates the series row
    // whether or not monitoring records it. Nothing was polled.
    let mut logging = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/5",
        1_000_000_000,
        "full",
    )])]);
    logged_flaps(&logging, "GigabitEthernet0/5");
    logging
        .store()
        .series_id("a", "if.oper", "GigabitEthernet0/5")
        .expect("an empty series");
    logging.reindex_series();

    let found = run("interface_flapping", &logging);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/5"]);
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .any(|item| item.value.contains("log entries")),
        "counted from the log, the only thing that saw it"
    );
}

#[test]
fn a_port_polled_hours_ago_and_not_since_is_not_called_stable() {
    let minute = 60_000;
    let mut stale = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    // Monitoring stopped polling the device three hours ago.
    sampled(
        &mut stale,
        "a",
        "GigabitEthernet0/1",
        &[(NOW - 190 * minute, 1.0), (NOW - 180 * minute, 1.0)],
    );
    let report = run("interface_flapping", &stale);
    assert!(report.findings.is_empty());
    assert!(
        report.evaluated().is_empty(),
        "nothing watched the last hour, so nothing in it is known"
    );
    assert_eq!(
        report.skips().map(|(_, reason)| reason).collect::<Vec<_>>(),
        [
            "monitoring took no samples of this device's ports in the last hour, and it logged no \
             link changes that would show it reports them"
        ]
    );

    // The same device with its own log in that hour is judged from the log.
    logged_flaps(&stale, "GigabitEthernet0/1");
    assert_eq!(
        subjects(&run("interface_flapping", &stale)),
        ["a:GigabitEthernet0/1"]
    );
}

/// A stored sample whose time is text: SQLite keeps it, and the newest time
/// of the series cannot be read as a number. The application's own writer
/// never stores one; it stands in for a read the store could not answer.
fn unreadable_sample(world: &World, metric: &str, instance: &str) {
    let series = world
        .store()
        .series_id("a", metric, instance)
        .expect("series");
    world
        .store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO samples (series_id, ts, value) VALUES (?1, 'unreadable', 1.0)",
                rusqlite::params![series],
            )
        })
        .expect("the sample is stored");
}

#[test]
fn samples_and_log_entries_that_cannot_be_read_decide_nothing() {
    let minute = 60_000;
    // Flapping: the port's samples are there and cannot be read.
    let mut flapping = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    sampled(
        &mut flapping,
        "a",
        "GigabitEthernet0/1",
        &[
            (NOW - 50 * minute, 1.0),
            (NOW - 40 * minute, 0.0),
            (NOW - 30 * minute, 1.0),
            (NOW - 20 * minute, 0.0),
            (NOW - 10 * minute, 1.0),
        ],
    );
    unreadable_sample(&flapping, "if.oper", "GigabitEthernet0/1");
    let report = run("interface_flapping", &flapping);
    assert!(report.findings.is_empty());
    assert!(report.evaluated().is_empty(), "not 'stable'");
    let reasons: Vec<&str> = report.skips().map(|(_, reason)| reason).collect();
    assert!(reasons[0].contains("could not be read"), "{reasons:?}");

    // Err-disabled: the device logs, and its err-disable entries cannot be read.
    let mut down = port("GigabitEthernet0/5", 100_000_000, "full");
    down.oper_up = Some(false);
    let disabled = world(vec![device("a", "SW1").interfaces(vec![down])]);
    disabled
        .store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO logs (ts, stream, device_id, severity, source, message)
                 VALUES (?1, 'syslog', 'a', 'unreadable', '10.0.0.2', ?2)",
                rusqlite::params![
                    NOW - 600_000,
                    "%PM-4-ERR_DISABLE: bpduguard error detected on Gi0/5, putting Gi0/5 in \
                     err-disable state"
                ],
            )
        })
        .expect("the entry is stored");
    // The newest entry is a readable one, so the device is known to log.
    logged(
        &disabled,
        "a",
        NOW - 60_000,
        "%SYS-5-CONFIG_I: Configured from console by admin",
    );
    let report = run("err_disabled", &disabled);
    assert!(report.findings.is_empty());
    assert!(report.evaluated().is_empty(), "not 'nothing disabled'");
    let reasons: Vec<&str> = report.skips().map(|(_, reason)| reason).collect();
    assert!(reasons[0].contains("could not be read"), "{reasons:?}");
}

/// A stored log entry whose severity is text: SQLite keeps it, and a query
/// that reaches it cannot read it back. The application's own writer never
/// stores one; it stands in for a read the store could not answer.
fn unreadable_entry(world: &World, at: i64, message: &str) {
    world
        .store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO logs (ts, stream, device_id, severity, source, message)
                 VALUES (?1, 'syslog', 'a', 'unreadable', '10.0.0.2', ?2)",
                rusqlite::params![at, message],
            )
        })
        .expect("the entry is stored");
}

#[test]
fn a_log_that_cannot_be_read_is_not_said_to_be_empty() {
    let minute = 60_000;
    // Flapping, on a device monitoring does not poll: its own link log is
    // the only witness, and it cannot be read. That is not "it logged
    // nothing".
    let logging = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/5",
        1_000_000_000,
        "full",
    )])]);
    logged_flaps(&logging, "GigabitEthernet0/5");
    unreadable_entry(
        &logging,
        NOW - minute,
        "%LINK-3-UPDOWN: Interface GigabitEthernet0/5, changed state to down",
    );
    let report = run("interface_flapping", &logging);
    assert!(report.findings.is_empty());
    assert!(report.evaluated().is_empty(), "not 'stable'");
    let reasons: Vec<&str> = report.skips().map(|(_, reason)| reason).collect();
    assert!(
        reasons[0].starts_with("the log entries could not be read"),
        "{reasons:?}"
    );

    // The same log beside samples monitoring took in the hour: the samples
    // are counted, and the log that cannot be read does not stand in the way.
    let mut polled = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    sampled(
        &mut polled,
        "a",
        "GigabitEthernet0/1",
        &[
            (NOW - 50 * minute, 1.0),
            (NOW - 40 * minute, 0.0),
            (NOW - 30 * minute, 1.0),
            (NOW - 20 * minute, 0.0),
            (NOW - 10 * minute, 1.0),
        ],
    );
    unreadable_entry(
        &polled,
        NOW - minute,
        "%LINK-3-UPDOWN: Interface GigabitEthernet0/1, changed state to up",
    );
    let found = run("interface_flapping", &polled);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .any(|item| item.value.contains("samples")),
        "counted from the samples"
    );

    // Err-disabled: the err-disable entry can be read, and the device's
    // newest entry — what says whether it sends its log here at all —
    // cannot. That is not "the device sent no log entries".
    let mut down = port("GigabitEthernet0/5", 100_000_000, "full");
    down.oper_up = Some(false);
    let disabled = world(vec![device("a", "SW1").interfaces(vec![down])]);
    logged(
        &disabled,
        "a",
        NOW - 600_000,
        "%PM-4-ERR_DISABLE: bpduguard error detected on Gi0/5, putting Gi0/5 in err-disable state",
    );
    unreadable_entry(
        &disabled,
        NOW - minute,
        "%SYS-5-CONFIG_I: Configured from console by admin",
    );
    let report = run("err_disabled", &disabled);
    assert!(report.findings.is_empty());
    assert!(report.evaluated().is_empty(), "not 'sends no log'");
    assert_eq!(
        report.skips().map(|(_, reason)| reason).collect::<Vec<_>>(),
        ["the device's log entries could not be read"]
    );
}

// ------------------------------------------------------------ err-disabled

fn logged(world: &World, device_id: &str, at: i64, message: &str) {
    world
        .store()
        .log_append(&LogEntry {
            id: 0,
            ts: at,
            stream: "syslog".into(),
            device_id: Some(device_id.into()),
            severity: Some(4),
            source: "10.0.0.2".into(),
            message: message.into(),
            body: None,
        })
        .expect("append");
}

#[test]
fn err_disabled_table() {
    let down_port = |admin: bool, oper: bool| {
        let mut port = port("GigabitEthernet0/5", 100_000_000, "full");
        port.admin_up = Some(admin);
        port.oper_up = Some(oper);
        port
    };

    // Positive: the switch disabled it and it is still down.
    let disabled = world(vec![
        device("a", "SW1").interfaces(vec![down_port(true, false)]),
    ]);
    logged(
        &disabled,
        "a",
        NOW - 600_000,
        "%PM-4-ERR_DISABLE: bpduguard error detected on Gi0/5, putting Gi0/5 in err-disable state",
    );
    let found = run("err_disabled", &disabled);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/5"]);
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .any(|item| item.value.contains("bpduguard")),
        "the cause the platform printed is the evidence"
    );

    // Negative: the device logs, and nothing was disabled.
    let quiet = world(vec![
        device("a", "SW1").interfaces(vec![down_port(true, true)]),
    ]);
    logged(
        &quiet,
        "a",
        NOW - 600_000,
        "%SYS-5-CONFIG_I: Configured from console by admin",
    );
    let report = run("err_disabled", &quiet);
    assert!(report.findings.is_empty());
    assert_eq!(report.evaluated().len(), 1);

    // Look-alike 1: the port recovered.
    let recovered = world(vec![
        device("a", "SW1").interfaces(vec![down_port(true, true)]),
    ]);
    logged(
        &recovered,
        "a",
        NOW - 600_000,
        "%PM-4-ERR_DISABLE: psecure-violation error detected on Gi0/5, putting Gi0/5 in err-disable state",
    );
    assert!(run("err_disabled", &recovered).findings.is_empty());

    // Look-alike 2: somebody has since shut the port deliberately.
    let shut = world(vec![
        device("a", "SW1").interfaces(vec![down_port(false, false)]),
    ]);
    logged(
        &shut,
        "a",
        NOW - 600_000,
        "%PM-4-ERR_DISABLE: bpduguard error detected on Gi0/5, putting Gi0/5 in err-disable state",
    );
    assert!(run("err_disabled", &shut).findings.is_empty());

    // Not enough data: the device sends its log nowhere.
    let silent = run(
        "err_disabled",
        &world(vec![
            device("a", "SW1").interfaces(vec![down_port(true, false)]),
        ]),
    );
    assert!(silent.findings.is_empty());
    assert_eq!(silent.skips().count(), 1);
}

// ------------------------------------------------------------- down uplink

#[test]
fn down_uplink_table() {
    let link_down = |admin: bool| {
        let mut port = port("GigabitEthernet0/1", 1_000_000_000, "full");
        port.admin_up = Some(admin);
        port.oper_up = Some(false);
        port
    };

    // Positive: the neighbour was there at the previous collection and the
    // link is down now, without anybody shutting it.
    let found = run(
        "down_uplink",
        &world(vec![
            device("a", "SW1")
                .interfaces(vec![link_down(true)])
                .neighbors(vec![])
                .previous_neighbors(vec![neighbor("GigabitEthernet0/1", "CORE1", "Gi1/0/1")]),
        ]),
    );
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert!(found.findings[0].title.contains("CORE1"));

    // Negative: the link is up.
    assert!(
        run(
            "down_uplink",
            &world(vec![
                device("a", "SW1")
                    .interfaces(vec![port("GigabitEthernet0/1", 1_000_000_000, "full")])
                    .neighbors(vec![neighbor("GigabitEthernet0/1", "CORE1", "Gi1/0/1")]),
            ])
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: the port was shut. Somebody decided that.
    assert!(
        run(
            "down_uplink",
            &world(vec![
                device("a", "SW1")
                    .interfaces(vec![link_down(false)])
                    .neighbors(vec![])
                    .previous_neighbors(vec![neighbor("GigabitEthernet0/1", "CORE1", "Gi1/0/1")]),
            ])
        )
        .findings
        .is_empty()
    );

    // Look-alike 2: a desk port with no link and no neighbour, ever. Half the
    // ports on an access switch look like this.
    let desk = run(
        "down_uplink",
        &world(vec![
            device("a", "SW1")
                .interfaces(vec![link_down(true)])
                .neighbors(vec![]),
        ]),
    );
    assert!(desk.findings.is_empty());
    assert_eq!(desk.evaluated().len(), 1);

    // Not enough data: neighbours were never collected.
    let unknown = run(
        "down_uplink",
        &world(vec![device("a", "SW1").interfaces(vec![link_down(true)])]),
    );
    assert!(unknown.findings.is_empty());
    assert_eq!(unknown.skips().count(), 1);
}

// -------------------------------------------------------- high utilisation

fn utilised(world: &mut World, device_id: &str, instance: &str, values: &[(i64, f64)]) {
    let series = world
        .store()
        .series_id(device_id, "if.util_pct", instance)
        .expect("series");
    let samples: Vec<(i64, i64, f64)> = values
        .iter()
        .map(|(at, value)| (series, *at, *value))
        .collect();
    world.store().samples_insert(&samples).expect("samples");
    world.reindex_series();
}

#[test]
fn high_utilisation_table() {
    let minute = 60_000;
    let busy: Vec<(i64, f64)> = (0..12)
        .map(|index| (NOW - (50 - index * 4) * minute, 92.0))
        .collect();

    // Positive: over the threshold for most of a long window.
    let mut congested = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    utilised(&mut congested, "a", "GigabitEthernet0/1", &busy);
    let found = run("high_utilisation", &congested);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert!(
        found.findings[0]
            .evidence
            .iter()
            .any(|item| item.label == "Busiest hour")
    );

    // Negative: a quiet port.
    let quiet: Vec<(i64, f64)> = (0..12)
        .map(|index| (NOW - (50 - index * 4) * minute, 5.0))
        .collect();
    let mut idle = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    utilised(&mut idle, "a", "GigabitEthernet0/1", &quiet);
    assert!(run("high_utilisation", &idle).findings.is_empty());

    // Look-alike: one busy poll in an otherwise quiet window. A backup job
    // finishing is not congestion.
    let mut spike = quiet.clone();
    spike[6] = (spike[6].0, 99.0);
    let mut spiky = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    utilised(&mut spiky, "a", "GigabitEthernet0/1", &spike);
    assert!(run("high_utilisation", &spiky).findings.is_empty());

    // Not enough data: a long-busy port with only three samples.
    let mut thin = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    utilised(
        &mut thin,
        "a",
        "GigabitEthernet0/1",
        &[
            (NOW - 40 * minute, 95.0),
            (NOW - 20 * minute, 95.0),
            (NOW - minute, 95.0),
        ],
    );
    assert!(run("high_utilisation", &thin).findings.is_empty());

    // Not enough data: nothing is polled at all.
    let unpolled = run(
        "high_utilisation",
        &world(vec![device("a", "SW1").interfaces(vec![port(
            "GigabitEthernet0/1",
            1_000_000_000,
            "full",
        )])]),
    );
    assert_eq!(unpolled.skips().count(), 1);
}

#[test]
fn utilisation_samples_that_cannot_be_read_are_not_said_to_be_missing() {
    let minute = 60_000;
    let mut busy = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    utilised(
        &mut busy,
        "a",
        "GigabitEthernet0/1",
        &(0..12)
            .map(|index| (NOW - (50 - index * 4) * minute, 92.0))
            .collect::<Vec<_>>(),
    );
    let series = busy
        .store()
        .series_id("a", "if.util_pct", "GigabitEthernet0/1")
        .expect("series");
    busy.store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO samples (series_id, ts, value) VALUES (?1, ?2, 'unreadable')",
                rusqlite::params![series, NOW - minute],
            )
        })
        .expect("the sample is stored");
    let report = run("high_utilisation", &busy);
    assert!(report.findings.is_empty());
    assert!(report.evaluated().is_empty());
    assert_eq!(
        report.skips().map(|(_, reason)| reason).collect::<Vec<_>>(),
        ["the utilisation samples could not be read"],
        "there are samples: what failed was reading them"
    );
}

#[test]
fn a_busiest_hour_that_cannot_be_read_is_said_to_be_unread_rather_than_left_out() {
    let minute = 60_000;
    let mut busy = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    utilised(
        &mut busy,
        "a",
        "GigabitEthernet0/1",
        &(0..12)
            .map(|index| (NOW - (50 - index * 4) * minute, 92.0))
            .collect::<Vec<_>>(),
    );
    // Three hours old, with a fraction of a millisecond in its time: SQLite
    // keeps that time as a real number, and the hour of the day worked out
    // from it cannot be read back as an hour. It is outside the window the
    // port is judged over and inside the history its busiest hour is looked
    // for in, so that read alone fails.
    let series = busy
        .store()
        .series_id("a", "if.util_pct", "GigabitEthernet0/1")
        .expect("series");
    busy.store()
        .with(|conn| {
            conn.execute(
                "INSERT INTO samples (series_id, ts, value) VALUES (?1, ?2, 100.0)",
                rusqlite::params![series, (NOW - 180 * minute) as f64 + 0.5],
            )
        })
        .expect("the sample is stored");
    let report = run("high_utilisation", &busy);
    assert_eq!(
        subjects(&report),
        ["a:GigabitEthernet0/1"],
        "the window itself was read"
    );
    let busiest: Vec<&str> = report.findings[0]
        .evidence
        .iter()
        .filter(|item| item.label == "Busiest hour")
        .map(|item| item.value.as_str())
        .collect();
    assert_eq!(busiest, ["could not be read"]);
}

#[test]
fn thresholds_come_from_the_settings() {
    let strict = Settings {
        thresholds: crate::settings::Thresholds {
            flap_transitions_per_hour: 2,
            ..Default::default()
        },
        ..Settings::default()
    };
    let minute = 60_000;
    let mut twice = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    sampled(
        &mut twice,
        "a",
        "GigabitEthernet0/1",
        &[
            (NOW - 30 * minute, 1.0),
            (NOW - 20 * minute, 0.0),
            (NOW - 10 * minute, 1.0),
        ],
    );
    assert!(run("interface_flapping", &twice).findings.is_empty());
    assert_eq!(
        run_with("interface_flapping", &twice, &strict)
            .findings
            .len(),
        1
    );
}

/// Two ports of one switch: one that answers, and one that stopped.
#[test]
fn a_port_that_stopped_answering_is_undecided() {
    let minute = 60_000;
    let level = |from: i64, to: i64, value: f64| -> Vec<(i64, f64)> {
        (0..)
            .map(|step| from - step * 4)
            .take_while(|ago| *ago >= to)
            .map(|ago| (NOW - ago * minute, value))
            .collect()
    };
    let switch = || {
        world(vec![device("a", "SW1").interfaces(vec![
            port("GigabitEthernet0/1", 1_000_000_000, "full"),
            port("GigabitEthernet0/2", 1_000_000_000, "full"),
        ])])
    };
    let stopped = insight_id("high_utilisation", "a", "GigabitEthernet0/1");

    // Full until twenty-two minutes ago, and not a sample since.
    let mut world = switch();
    utilised(&mut world, "a", "GigabitEthernet0/1", &level(58, 22, 95.0));
    utilised(&mut world, "a", "GigabitEthernet0/2", &level(58, 2, 5.0));
    let report = run("high_utilisation", &world);
    assert!(report.findings.is_empty(), "nobody knows that it still is");
    assert!(report.undecided_ids().contains(&stopped));
    assert!(
        report.evaluated().contains("a"),
        "the other port was judged"
    );

    // Out of the window altogether, with a finding about it still open.
    let mut world = switch();
    utilised(&mut world, "a", "GigabitEthernet0/2", &level(58, 2, 5.0));
    hold(&mut world, "high_utilisation", "a", "GigabitEthernet0/1");
    assert!(
        run("high_utilisation", &world)
            .undecided_ids()
            .contains(&stopped)
    );

    // The whole device stopped: it is not evaluated, and says why.
    let mut world = switch();
    utilised(&mut world, "a", "GigabitEthernet0/1", &level(58, 22, 95.0));
    let report = run("high_utilisation", &world);
    assert!(report.findings.is_empty() && report.evaluated().is_empty());
    assert!(
        report
            .skips()
            .all(|(_, reason)| reason.contains("older than the sustained period"))
    );

    // Busy on both sides of half an hour without an answer: the run since
    // the hole is ten minutes, which is not long enough to say anything.
    let mut world = switch();
    utilised(&mut world, "a", "GigabitEthernet0/1", &level(58, 42, 95.0));
    utilised(&mut world, "a", "GigabitEthernet0/1", &level(10, 1, 95.0));
    let report = run("high_utilisation", &world);
    assert!(report.findings.is_empty());
    assert!(report.undecided_ids().contains(&stopped));

    // A hole with a long enough run after it: the title counts that run.
    let mut world = switch();
    utilised(&mut world, "a", "GigabitEthernet0/1", &level(59, 55, 95.0));
    utilised(&mut world, "a", "GigabitEthernet0/1", &level(30, 2, 95.0));
    let report = run("high_utilisation", &world);
    assert_eq!(
        report.findings[0].title,
        "SW1 GigabitEthernet0/1 has been over 80 % for 28 minutes (average 95 %, peak 95 %)"
    );
}

/// The far switch is entered a second time. Both entries answer to its name,
/// so nobody can say which of them the cable goes to, and the link is left
/// out. The duplex at its ends is as wrong as it was.
#[test]
fn a_link_that_two_entries_answer_for_does_not_end_what_was_wrong_with_it() {
    let (near, other) = ("GigabitEthernet0/1", "GigabitEthernet0/2");
    let network = |neighbors: Vec<(&str, &str)>, twice: bool| {
        let far = |id: &str| {
            let mut facts = facts("C2960", "15.0", 1_000);
            facts.hostname = "SW2".into();
            device(id, if id == "b" { "SW2" } else { "SW2 again" })
                .interfaces(vec![port(near, 1_000_000_000, "full")])
                .facts(facts)
        };
        let rows = neighbors
            .into_iter()
            .map(|(local, name)| neighbor(local, name, near))
            .collect();
        let mut devices = vec![
            device("a", "SW1")
                .interfaces(vec![
                    port(near, 1_000_000_000, "half"),
                    port(other, 1_000_000_000, "full"),
                ])
                .neighbors(rows),
            far("b"),
            device("d", "SW4").interfaces(vec![port(near, 1_000_000_000, "full")]),
        ];
        if twice {
            devices.push(far("c"));
        }
        let mut world = world(devices);
        let id = hold(&mut world, "duplex_mismatch", "a", near);
        for held in world.held.values_mut().flatten() {
            held.related = vec!["b".into()];
        }
        (world, id)
    };

    let (world, id) = network(vec![(near, "SW2")], false);
    let report = run("duplex_mismatch", &world);
    assert_eq!(report.findings.len(), 1);
    assert!(!report.undecided_ids().contains(&id));

    // Also where the switch has another link that can be judged.
    for neighbors in [
        vec![(near, "SW2")],
        vec![(near, "SW2.example.net"), (other, "SW4")],
    ] {
        let (world, id) = network(neighbors, true);
        let report = run("duplex_mismatch", &world);
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert!(report.undecided_ids().contains(&id));
    }

    // Something else is plugged in now, or nothing: that link is no more.
    for neighbors in [vec![(near, "PRINTER")], vec![]] {
        let (world, id) = network(neighbors, true);
        let report = run("duplex_mismatch", &world);
        assert!(!report.undecided_ids().contains(&id));
        assert_eq!(report.nothings().filter(|(id, _)| *id == "a").count(), 1);
    }
}

#[test]
fn a_port_two_listings_in_a_row_do_not_have_is_gone_and_one_is_not_enough() {
    const GONE: &str = "TenGigabitEthernet1/1";
    let mut world = world(vec![
        device("a", "SW1").interfaces(vec![port("GigabitEthernet0/1", 1_000_000_000, "full")]),
        // Nothing was read from this one: that is not a switch without ports.
        device("b", "SW2").interfaces(vec![]),
    ]);
    let earlier = NOW - 3_600_000;
    for check in ["duplex_mismatch", "interface_errors", "down_uplink"] {
        let there = hold(&mut world, check, "a", "GigabitEthernet0/1");
        let id = hold(&mut world, check, "a", GONE);
        let silent = hold(&mut world, check, "b", GONE);
        let since = |world: &mut World, at: Option<i64>| {
            for holds in world.held.values_mut() {
                for held in holds.iter_mut().filter(|held| held.subject == GONE) {
                    held.missing_at = at;
                }
            }
        };

        // Missing for the first time, and looked at again over the same
        // listing: whatever else the check says, the finding is not over.
        for at in [None, Some(NOW)] {
            since(&mut world, at);
            let report = run(check, &world);
            assert_eq!(report.missing_ids().get(&id), Some(&NOW), "{check}");
            assert!(report.over_ids().is_empty(), "{check}");
            assert!(!report.missing_ids().contains_key(&there), "{check}");
            assert!(!report.missing_ids().contains_key(&silent), "{check}");
        }
        // The listing before this one did not have it either.
        since(&mut world, Some(earlier));
        let report = run(check, &world);
        assert_eq!(
            report.over_ids().get(&id).map(String::as_str),
            Some("TenGigabitEthernet1/1 is not among the interfaces of SW1 any more"),
            "{check}"
        );
        assert_eq!(report.over_ids().len(), 1, "{check}");
    }
}

#[test]
fn a_port_that_is_still_down_keeps_its_finding_when_nothing_shows_why_any_more() {
    let port_is = |admin: bool, oper: bool| {
        let mut port = port("GigabitEthernet0/5", 1_000_000_000, "full");
        port.admin_up = Some(admin);
        port.oper_up = Some(oper);
        world(vec![
            device("a", "SW1")
                .interfaces(vec![port])
                .neighbors(vec![])
                .previous_neighbors(vec![]),
        ])
    };
    for check in ["down_uplink", "err_disabled"] {
        // Two collections after the neighbour was last seen; a day after the
        // line in the log.
        let mut still = port_is(true, false);
        let id = hold(&mut still, check, "a", "GigabitEthernet0/5");
        assert!(run(check, &still).standing_ids().contains(&id), "{check}");
        for (admin, oper) in [(true, true), (false, false)] {
            let mut ended = port_is(admin, oper);
            hold(&mut ended, check, "a", "GigabitEthernet0/5");
            let report = run(check, &ended);
            assert!(report.standing_ids().is_empty(), "{check}");
            assert!(
                report.evaluated().contains("a") || report.judged_ids().contains(&id),
                "{check}: up, or shut on purpose, is a verdict"
            );
        }
    }
}

/// A port that came back and has nothing plugged into it now is down for that
/// reason, and nothing would ever end a finding that the switch disabled it.
#[test]
fn a_port_that_was_usable_since_the_switch_disabled_it_is_not_disabled_by_it() {
    let disabled = "%PM-4-ERR_DISABLE: bpduguard error detected on Gi0/5, putting Gi0/5 in \
                    err-disable state";
    let retry = "%PM-4-ERR_RECOVER: Attempting to recover from bpduguard err-disable state on \
                 Gi0/5";
    let up = "%LINK-3-UPDOWN: Interface GigabitEthernet0/5, changed state to up";
    let after = |oper: Option<bool>, log: &[&str]| {
        let mut port = port("GigabitEthernet0/5", 1_000_000_000, "full");
        port.oper_up = oper;
        let mut world = world(vec![device("a", "SW1").interfaces(vec![port])]);
        for (minute, line) in log.iter().enumerate() {
            logged(&world, "a", NOW - 600_000 + minute as i64 * 60_000, line);
        }
        let id = hold(&mut world, "err_disabled", "a", "GigabitEthernet0/5");
        (run("err_disabled", &world), id)
    };

    // The log that is left may reach back to the recovery only.
    for log in [vec![disabled, retry], vec![disabled, up], vec![up]] {
        let (report, id) = after(Some(false), &log);
        assert!(report.findings.is_empty(), "{log:?}");
        assert!(report.judged_ids().contains(&id), "{log:?}");
        assert!(
            report.proven_ids().contains(&id),
            "the log says so: {log:?}"
        );
        assert!(report.standing_ids().is_empty(), "{log:?}");
    }
    // That it has a link now is what the device was read to say.
    let (report, id) = after(Some(true), &[disabled]);
    assert!(report.judged_ids().contains(&id) && report.proven_ids().is_empty());
    // It tried again and was disabled again; and a link that came up before
    // it was disabled is how it got there.
    for log in [vec![disabled, retry, disabled], vec![up, disabled]] {
        let (report, _) = after(Some(false), &log);
        assert_eq!(subjects(&report), ["a:GigabitEthernet0/5"], "{log:?}");
    }
    // Whether it is down is not known: neither still so nor over.
    let (report, id) = after(None, &[disabled]);
    assert!(report.findings.is_empty() && report.standing_ids().is_empty());
    assert!(report.undecided_ids().contains(&id));
}

#[test]
fn a_link_that_cannot_be_compared_is_held_while_the_other_links_are_judged() {
    let mut reset = port("GigabitEthernet0/1", 1_000_000_000, "full");
    reset.duplex = "auto".into();
    let ends = |near: Interface| {
        world(vec![
            device("a", "SW1")
                .interfaces(vec![
                    near,
                    port("GigabitEthernet0/2", 1_000_000_000, "full"),
                ])
                .neighbors(vec![
                    neighbor("GigabitEthernet0/1", "SW2", "GigabitEthernet0/1"),
                    neighbor("GigabitEthernet0/2", "SW3", "GigabitEthernet0/1"),
                ]),
            device("b", "SW2").interfaces(vec![port("GigabitEthernet0/1", 1_000_000_000, "full")]),
            device("c", "SW3").interfaces(vec![port("GigabitEthernet0/1", 1_000_000_000, "full")]),
        ])
    };
    let id = insight_id("duplex_mismatch", "a", "GigabitEthernet0/1");
    let report = run("duplex_mismatch", &ends(reset));
    assert!(report.evaluated().contains("a"), "by its other link");
    assert!(report.undecided_ids().contains(&id));
    let report = run(
        "duplex_mismatch",
        &ends(port("GigabitEthernet0/1", 1_000_000_000, "full")),
    );
    assert!(report.judged_ids().contains(&id) && report.undecided_ids().is_empty());
}

#[test]
fn a_device_that_logged_link_changes_before_and_none_since_has_stopped_flapping() {
    let world = world(vec![device("a", "SW1").interfaces(vec![port(
        "GigabitEthernet0/1",
        1_000_000_000,
        "full",
    )])]);
    for step in 0..8 {
        let state = if step % 2 == 0 { "down" } else { "up" };
        logged(
            &world,
            "a",
            NOW - 3 * 3_600_000 + step * 60_000,
            &format!("%LINK-3-UPDOWN: Interface GigabitEthernet0/1, changed state to {state}"),
        );
    }
    let report = run("interface_flapping", &world);
    assert!(report.findings.is_empty(), "not in the last hour");
    assert!(report.evaluated().contains("a"), "and that is a verdict");
}

/// Devices that are not a scan's target are context, not subjects: a finding
/// is never reported against one.
#[test]
fn only_targets_are_reported_on() {
    let devices: Vec<DeviceData> = vec![
        device("a", "SW1")
            .interfaces(vec![port("GigabitEthernet0/1", 100_000_000, "half")])
            .neighbors(vec![neighbor(
                "GigabitEthernet0/1",
                "SW2",
                "GigabitEthernet0/2",
            )]),
        device("b", "SW2")
            .interfaces(vec![port("GigabitEthernet0/2", 100_000_000, "full")])
            .neighbors(vec![neighbor(
                "GigabitEthernet0/2",
                "SW1",
                "GigabitEthernet0/1",
            )]),
    ];
    let mut world = world(devices);
    // Only SW2 is a target; the finding belongs to SW1 (the half-duplex end),
    // and the link is still evaluated because SW2 is one of its ends.
    world.targets = vec![1];
    world.target_flags = vec![false, true];
    let found = run("duplex_mismatch", &world);
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);
    assert!(found.evaluated().contains("b"));
}
