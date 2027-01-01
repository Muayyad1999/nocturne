//! One whole night, on one sheet.
//!
//! The night is the one the shift tester worked on 25 December 2026, taken
//! from the records it left behind: a cable that was changed, a breaker on
//! the second floor, a fibre cut that took eleven switches, the repair of it
//! as planned work that ran over, a second switch that went down in those
//! minutes by itself, fifty-six open alerts of which twenty-five were taken.
//! Names, times to the minute, rules, titles and what people wrote are its
//! own. The version before this one made 549 lines of it, on six sheets of
//! paper, with "went down" twenty-five times and without the names of the
//! two incidents that were over.

mod common;

use std::path::Path;

use common::{
    With, alert, audited, backdate, backup_at, fixture, lab, planned_change, put_incident,
    reachability, rpc, take_alert,
};
use nocturne_app::testing::Lab;
use nocturne_app::util::now_ms;
use nocturne_ops::model::{Incident, Severity, State};
use nocturne_ops::timefmt::Zone;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;

const CAMPUS: [&str; 6] = [
    "Campus/EDGE",
    "Campus/DS1",
    "Campus/DS2",
    "Campus/AS1",
    "Campus/AS2",
    "Campus/AS3",
];
const FLOORS: [&str; 10] = [
    "BldB/B-SW01",
    "BldB/B-SW02",
    "BldB/B-SW03",
    "BldB/B-SW04",
    "BldB/B-SW05",
    "BldB/B-SW06",
    "BldB/B-SW07",
    "BldB/B-SW08",
    "BldB/B-SW09",
    "BldB/B-SW10",
];
const HOSTS: [&str; 11] = [
    "BldB/B-NMS",
    "BldB/B-PC01",
    "BldB/B-PC02",
    "BldB/B-PC03",
    "Campus/Guest-Laptop1",
    "Campus/Guest-Laptop2",
    "Campus/NMS",
    "Campus/SRV1",
    "Campus/Staff-Laptop",
    "Campus/Staff-PC1",
    "Campus/Staff-PC2",
];

struct Night {
    lab: Lab,
    /// 04:38, when Sara went home. Half past the minute: samples are answered
    /// in slices of some seconds, and nothing in a night happens on the full
    /// minute anyway.
    end: i64,
}

impl Night {
    /// So many minutes before the end of the shift.
    fn at(&self, minutes: i64) -> i64 {
        self.end - minutes * MINUTE
    }

    /// The same, as a clock on the wall says it.
    fn t(&self, minutes: i64) -> String {
        Zone::resolve(Some(0)).unwrap().time(self.at(minutes))
    }

    fn raise(&self, id: &str, device: &str, rule: &str, severity: &str, title: &str, at: i64) {
        let mut raised = alert(id, &self.lab.id(device), severity, self.at(at));
        raised["rule_name"] = json!(rule);
        raised["title"] = json!(title);
        raised["lab"] = json!(true);
        fixture(&self.lab.app).alerts.lock().push(raised);
    }

    fn resolve(&self, id: &str, at: i64) {
        let fixture = fixture(&self.lab.app);
        let mut alerts = fixture.alerts.lock();
        let alert = alerts
            .iter_mut()
            .find(|alert| alert["id"] == json!(id))
            .expect("the alert is there");
        alert["state"] = json!("resolved");
        alert["resolved_at"] = json!(self.at(at));
        alert["last_seen_at"] = json!(self.at(at));
    }

    /// Every watched device answered every minute since it was added, 33
    /// minutes before the end, except in the minutes given.
    fn answered(&self, device: &str, silent: &[(i64, i64)]) {
        let pattern: String = (0..33)
            .map(|index| 33 - index)
            .map(|minutes| {
                let down = silent
                    .iter()
                    .any(|(from, to)| minutes <= *from && minutes > *to);
                if down { '0' } else { '1' }
            })
            .collect();
        reachability(&self.lab.app, &self.lab.id(device), self.at(33), &pattern);
    }
}

async fn night() -> Night {
    let mut names: Vec<&str> = vec!["BldB/B-CORE", "BldB/B-AGG"];
    names.extend(FLOORS);
    names.extend(CAMPUS);
    names.extend(HOSTS);
    let night = Night {
        lab: lab(&names, With::all()).await,
        end: (now_ms() / MINUTE - 1) * MINUTE + MINUTE / 2,
    };
    let app = &night.lab.app;
    for name in &names {
        let site = if HOSTS.contains(name) {
            "Lab"
        } else if name.starts_with("BldB/") {
            "Building B"
        } else {
            "Building A"
        };
        rpc(
            app,
            "devices.update",
            json!({"id": night.lab.id(name), "site": site}),
        )
        .await;
        backdate(app, &night.lab.id(name), night.at(33));
    }

    // ---- what is plugged into what
    let mut wires: Vec<(String, String)> = vec![("BldB/B-CORE".into(), "BldB/B-AGG".into())];
    wires.extend(
        FLOORS
            .iter()
            .map(|floor| ("BldB/B-AGG".to_string(), floor.to_string())),
    );
    for access in ["Campus/AS1", "Campus/AS2", "Campus/AS3"] {
        wires.push(("Campus/DS1".into(), access.into()));
        wires.push(("Campus/DS2".into(), access.into()));
    }
    *fixture(app).topology_graph.lock() = json!({
        "nodes": names.iter().map(|name| json!({
            "id": format!("n:{name}"), "device_id": night.lab.id(name), "name": name,
        })).collect::<Vec<_>>(),
        "links": wires.iter().map(|(a, b)| json!({
            "a": {"node": format!("n:{a}")}, "b": {"node": format!("n:{b}")}, "kind": "lldp",
        })).collect::<Vec<_>>(),
    });

    // ---- who answered when
    night.answered("BldB/B-CORE", &[]);
    for name in CAMPUS {
        night.answered(
            name,
            match name {
                "Campus/AS3" => &[(31, 29)],
                "Campus/AS2" => &[(6, 5)],
                _ => &[],
            },
        );
    }
    night.answered("BldB/B-AGG", &[(18, 16), (8, 1)]);
    for name in FLOORS {
        night.answered(
            name,
            if name == "BldB/B-SW04" {
                &[(26, 22), (18, 16), (8, 1)]
            } else {
                &[(18, 16), (8, 1)]
            },
        );
    }

    // ---- 04:06: what was wrong before anybody came
    for (index, name) in ["BldB/B-CORE", "BldB/B-AGG"]
        .iter()
        .chain(&FLOORS)
        .chain(&CAMPUS)
        .enumerate()
    {
        backup_at(
            app,
            &night.lab.id(name),
            &format!("hostname {name}\n"),
            "manual",
            night.at(33) + index as i64,
        );
        let id = format!("unsaved-{index}");
        night.raise(
            &id,
            name,
            "insight: unsaved_config",
            "high",
            &format!("{name} has 43 unsaved configuration line(s)"),
            32,
        );
        take_alert(
            app,
            &id,
            night.at(29),
            "Known, project hardening, not tonight",
        );
    }
    for (index, name) in CAMPUS.iter().enumerate() {
        let id = format!("snmp-{index}");
        night.raise(
            &id,
            name,
            "insight: snmp_default_community",
            "high",
            &format!("{name} has the default SNMP community `public`"),
            32,
        );
        take_alert(
            app,
            &id,
            night.at(29),
            "Known, project hardening, not tonight",
        );
    }

    // ---- 04:07: AS3's cable
    for (id, device) in [("as3-1", "Campus/DS1"), ("as3-2", "Campus/DS2")] {
        night.raise(
            id,
            device,
            "insight: down_uplink",
            "high",
            "GigabitEthernet1/0/13 is up but has no link, and AS3 was plugged into it",
            31,
        );
    }
    night.raise(
        "as3-down",
        "Campus/AS3",
        "Device down",
        "critical",
        "Device down — Campus/AS3",
        30,
    );
    night.resolve("as3-down", 29);
    restarted(&night, "Campus/AS3", 29);

    put_incident(
        app,
        &Incident {
            id: "guest".into(),
            title: "Guest Wi-Fi slow in Building A".into(),
            severity: Severity::Sev3,
            started_at: night.at(29),
            summary: "Complaints since 13:00 from the library.".into(),
            device_ids: vec![night.lab.id("Campus/AS2")],
            ..Incident::default()
        },
    );
    fixture(app).changes.lock().push(planned_change(
        "printer",
        "Rename port Fa0/5 on AS2 for the new printer",
        &night.lab.id("Campus/AS2"),
        night.at(30),
    ));
    night
}

fn restarted(night: &Night, device: &str, at: i64) {
    night.raise(
        &format!("restarted-{device}"),
        device,
        "Detection: Unplanned restart",
        "medium",
        &format!("{device} restarted and nothing Nocturne was doing explains it"),
        at,
    );
}

/// From 04:10 on: Sara's own shift.
fn after_ten_past_four(night: &Night) {
    let app = &night.lab.app;
    // ---- 04:12: floor 2
    night.raise(
        "sw04-down",
        "BldB/B-SW04",
        "Device down",
        "critical",
        "Device down — BldB/B-SW04",
        25,
    );
    take_alert(
        app,
        "sw04-down",
        night.at(24),
        "Calling the guard of Building B, 04:15",
    );
    night.resolve("sw04-down", 22);
    night.raise(
        "sw04-port",
        "BldB/B-AGG",
        "insight: down_uplink",
        "high",
        "GigabitEthernet1/0/4 is up but has no link, and B-SW04 was plugged into it",
        25,
    );
    take_alert(app, "sw04-port", night.at(25), "");
    restarted(night, "BldB/B-SW04", 22);
    put_incident(
        app,
        &Incident {
            id: "breaker".into(),
            title: "Device down — BldB/B-SW04".into(),
            severity: Severity::Sev1,
            state: State::Resolved,
            started_at: night.at(25),
            resolved_at: Some(night.at(22)),
            root_cause: "The breaker of floor 2 had tripped (cleaning machine). The guard put \
                         it back."
                .into(),
            device_ids: vec![night.lab.id("BldB/B-SW04")],
            assignee: "Sara (night)".into(),
            ..Incident::default()
        },
    );

    // ---- 04:20: a digger
    for name in FLOORS.iter().chain(["BldB/B-AGG"].iter()) {
        for (what, from, to) in [("cut", 18, 16), ("work", 8, 1)] {
            let id = format!("{what}-{name}");
            night.raise(
                &id,
                name,
                "Device down",
                "critical",
                &format!("Device down — {name}"),
                from,
            );
            night.resolve(&id, to);
        }
        if *name != "BldB/B-SW04" {
            restarted(night, name, 16);
        }
    }
    for (id, device, port, far) in [
        ("sw07-up", "BldB/B-SW07", "GigabitEthernet0/1", "B-AGG"),
        ("agg-7", "BldB/B-AGG", "GigabitEthernet1/0/7", "B-SW07"),
        ("core-1", "BldB/B-CORE", "TenGigabitEthernet1/1/1", "B-AGG"),
    ] {
        night.raise(
            id,
            device,
            "insight: down_uplink",
            "high",
            &format!("{port} is up but has no link, and {far} was plugged into it"),
            18,
        );
    }
    for (index, (device, port)) in [
        ("BldB/B-SW07", "GigabitEthernet0/1"),
        ("BldB/B-SW07", "Vlan1"),
        ("BldB/B-SW07", "Vlan99"),
        ("BldB/B-AGG", "GigabitEthernet1/0/7"),
        ("BldB/B-CORE", "TenGigabitEthernet1/1/1"),
        ("BldB/B-CORE", "Vlan1"),
        ("BldB/B-CORE", "Vlan10"),
        ("BldB/B-CORE", "Vlan40"),
    ]
    .into_iter()
    .enumerate()
    {
        night.raise(
            &format!("flap-{index}"),
            device,
            "insight: interface_flapping",
            "high",
            &format!("{port} changed state 4 times in the last hour"),
            if index < 4 { 15 } else { 1 },
        );
    }
    put_incident(
        app,
        &Incident {
            id: "digger".into(),
            title: "Building B dark: fibre to B-AGG cut".into(),
            severity: Severity::Sev1,
            state: State::Resolved,
            started_at: night.at(18),
            resolved_at: Some(night.at(0) - 1),
            root_cause: "A digger cut the fibre between B-CORE and B-AGG at the gate. \
                         CampusFibre spliced it."
                .into(),
            device_ids: vec![night.lab.id("BldB/B-AGG")],
            assignee: "Sara (night)".into(),
            ..Incident::default()
        },
    );

    // ---- 04:25: somebody on the console of B-SW05
    backup_at(
        app,
        &night.lab.id("BldB/B-SW05"),
        "hostname BldB/B-SW05\nvlan 40\n",
        "event",
        night.at(12),
    );
    night.raise(
        "by-hand",
        "BldB/B-SW05",
        "Detection: Unplanned configuration change",
        "high",
        "console changed BldB/B-SW05 from console and no approved change was being applied",
        13,
    );
    {
        let fixture = fixture(app);
        let mut alerts = fixture.alerts.lock();
        let alert = alerts
            .iter_mut()
            .find(|alert| alert["id"] == json!("by-hand"))
            .unwrap();
        alert["snoozed_until"] = json!(night.end + 61 * MINUTE);
    }
    for id in ["moved-1", "moved-2"] {
        night.raise(
            id,
            "BldB/B-SW05",
            "Configuration changed",
            "info",
            "Configuration changed — BldB/B-SW05",
            12,
        );
    }

    // ---- 04:30: CampusFibre cleans the fibre, and needs longer
    let window = |from: i64, to: i64| json!({"id": "fibre", "starts_at": night.at(from), "ends_at": night.at(to)});
    for (at, from, to) in [(29, -6, -16), (8, 8, 2), (2, 8, -18)] {
        audited(
            app,
            night.at(at),
            "maintenance.save",
            None,
            "Saved the maintenance window `Building B: CampusFibre cleans the fibre`",
            window(from, to),
        );
    }
    let mut row = window(8, -18);
    row["name"] = json!("Building B: CampusFibre cleans the fibre");
    row["scope"] = json!({"sites": ["Building B"], "include_lab": true});
    row["note"] = json!("");
    fixture(app).maintenance.lock().push(row);

    // ---- 04:31: AS2, by itself
    night.raise(
        "as2-down",
        "Campus/AS2",
        "Device down",
        "critical",
        "Device down — Campus/AS2",
        6,
    );
    night.resolve("as2-down", 5);
    for (id, device) in [("as2-1", "Campus/DS1"), ("as2-2", "Campus/DS2")] {
        night.raise(
            id,
            device,
            "insight: down_uplink",
            "high",
            "GigabitEthernet1/0/12 is up but has no link, and AS2 was plugged into it",
            6,
        );
    }
    restarted(night, "Campus/AS2", 5);
}

/// Everything a reader of the sheet reads: headings, and lines with when
/// they were.
fn read(handover: &Value) -> Vec<String> {
    let zone = Zone::resolve(Some(0)).unwrap();
    let moment = |moment: &Value| {
        let at = moment["at"].as_i64().unwrap();
        if moment["day"] == json!(true) {
            zone.datetime(at)
        } else {
            zone.time(at)
        }
    };
    let mut lines = Vec::new();
    for section in handover["sheet"]["sections"].as_array().unwrap() {
        lines.push(format!("# {}", section["heading"].as_str().unwrap()));
        for line in section["lines"].as_array().unwrap() {
            let when = &line["when"];
            let mut read = match (when.is_null(), when["since"] == json!(true)) {
                (true, _) => String::new(),
                (_, true) => format!("since {}: ", moment(&when["from"])),
                _ => {
                    let from = moment(&when["from"]);
                    match when["to"].is_null() || moment(&when["to"]) == from {
                        true => format!("{from}: "),
                        false => format!("{from}–{}: ", moment(&when["to"])),
                    }
                }
            };
            for part in line["parts"].as_array().unwrap() {
                match part["text"].as_str() {
                    Some(text) => read.push_str(text),
                    None => read.push_str(&moment(part)),
                }
            }
            lines.push(read);
        }
    }
    lines
}

#[tokio::test]
async fn the_shift_testers_night_fits_on_one_sheet() {
    let night = night().await;
    let app = &night.lab.app;
    let since = night.end - 12 * 60 * MINUTE;

    // Hasan goes home at ten past four and hands over.
    let first = rpc(
        app,
        "handover.save",
        json!({"since": since - 28 * MINUTE, "until": night.at(28), "author": "Hasan (evening)",
               "notes": "AS3: cable changed. Guest Wi-Fi: see the incident."}),
    )
    .await;
    after_ten_past_four(&night);

    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": night.end}),
    )
    .await;
    // The records are all there: this is what the lines are made of.
    assert_eq!(
        handover["devices"]["went_down"].as_array().unwrap().len(),
        25
    );
    assert_eq!(
        handover["alerts"]["still_open"].as_array().unwrap().len(),
        56
    );
    assert_eq!(handover["devices"]["added"].as_array().unwrap().len(), 29);
    assert_eq!(handover["unavailable"], json!([]));

    let t = |minutes: i64| night.t(minutes);
    let expected: Vec<String> = vec![
        "# What happened".into(),
        format!(
            "{}–{}: BldB/B-SW04 at Building B was down for 4 min. Incident: Device down — \
             BldB/B-SW04. “Calling the guard of Building B, 04:15”",
            t(26),
            t(22)
        ),
        format!(
            "{}–{}: BldB/B-AGG and 10 more at Building B were down for 2 min (together by time and \
             place). Incident: Building B dark: fibre to B-AGG cut",
            t(18),
            t(16)
        ),
        // The incident has that switch, and was open.
        format!(
            "{}–{}: Campus/AS2 at Building A was down for 1 min. Incident: Guest Wi-Fi slow in \
             Building A",
            t(6),
            t(5)
        ),
        "# Planned work".into(),
        format!(
            "{}–{}: Building B: CampusFibre cleans the fibre, agreed {} to {}, moved at {} to {}. \
             BldB/B-AGG and 10 more at Building B were down until {}, 1 min after the agreed end",
            t(8),
            t(1),
            t(8),
            t(2),
            t(2),
            t(-18),
            t(1)
        ),
        "# Incidents".into(),
        format!(
            "since {}: Guest Wi-Fi slow in Building A (Sev 3, open), nobody has it. Complaints \
             since 13:00 from the library.",
            t(29)
        ),
        format!(
            "{}–{}: Device down — BldB/B-SW04 (Sev 1, resolved). The breaker of floor 2 had \
             tripped (cleaning machine). The guard put it back.",
            t(25),
            t(22)
        ),
        format!(
            "{}–{}: Building B dark: fibre to B-AGG cut (Sev 1, resolved). A digger cut the \
             fibre between B-CORE and B-AGG at the gate. CampusFibre spliced it.",
            t(18),
            t(0)
        ),
        "# Open, and nobody has it (27)".into(),
        format!(
            "since {}: 8 × Interface flapping (high): BldB/B-AGG, BldB/B-CORE and BldB/B-SW07",
            t(15)
        ),
        format!(
            "since {}: 5 × Down uplink (high): BldB/B-AGG, BldB/B-CORE, BldB/B-SW07, Campus/DS1 \
             and 1 more",
            t(18)
        ),
        format!(
            "since {}: 12 × Unplanned restart (medium): BldB/B-AGG, BldB/B-SW01 to B-SW10 and \
             Campus/AS2",
            t(22)
        ),
        format!(
            "since {}: 2 × Configuration changed (info): BldB/B-SW05",
            t(12)
        ),
        "# Taken".into(),
        format!(
            "{}: GigabitEthernet1/0/4 is up but has no link, and B-SW04 was plugged into it on \
             BldB/B-AGG; nothing was written",
            t(25)
        ),
        format!(
            "since {}: Quiet until {}: console changed BldB/B-SW05 from console and no approved \
             change was being applied",
            t(13),
            t(-61)
        ),
        "# Changes and configuration".into(),
        format!(
            "since {}: Rename port Fa0/5 on AS2 for the new printer waits for approval",
            t(30)
        ),
        format!(
            "{}: BldB/B-SW05 was changed by hand after {} (+1 −0 lines): no change made here \
             did it",
            t(12),
            t(33)
        ),
        "# Devices".into(),
        "11 devices have never been watched, so whether they went down is not known".into(),
        "# Known from the last handover".into(),
        format!(
            "The handover from Hasan (evening) of {} has it already, and it has not changed \
             since: 1 outage, 3 alerts that nobody has, 24 alerts that somebody has, 18 first \
             backups, 29 new devices",
            t(28)
        ),
        "# Nothing else".into(),
        "Also looked at, and nothing there: failed backups, failed jobs, evidence".into(),
    ];
    let lines = read(&handover);
    assert_eq!(lines, expected);

    // On paper it is as long as on the page. That this is one sheet is not
    // counted here: `ui/tests/ops-handover.spec.ts` prints the document that
    // is kept beside this test, and this holds the two to be the same.
    let exported = rpc(
        app,
        "handover.export",
        json!({"since": since, "until": night.end, "format": "html", "author": "Sara (night)",
               "utc_offset_minutes": 0, "notes": SARAS_WORDS}),
    )
    .await;
    let paper = exported["content"].as_str().unwrap();
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/night.html");
    if without_figures(paper)
        != without_figures(&std::fs::read_to_string(&kept).unwrap_or_default())
    {
        let made = Path::new(env!("CARGO_TARGET_TMPDIR")).join("night.html");
        std::fs::write(&made, paper).unwrap();
        panic!(
            "the night is printed differently now. If that is right, {} goes over {}",
            made.display(),
            kept.display()
        );
    }
    assert_eq!(handover["last"]["id"], first["id"]);
}

const SARAS_WORDS: &str = "Building B: fibre cut 04:20, spliced. Second short break 04:30 to \
     04:37 was CampusFibre, planned, ran over. B-AGG port 3 still takes errors (36 a second). \
     B-SW05 port 5: somebody put VLAN 40 on it by hand at 04:25, ask Ali.";

/// The night ends when the test runs, so every clock in it is another one
/// each time. The figures that matter are in the lines above.
fn without_figures(document: &str) -> String {
    document
        .chars()
        .filter(|c| *c != '\r')
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect()
}
