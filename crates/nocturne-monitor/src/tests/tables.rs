//! The tables of SNMP devices, read round after round by the scheduler: when
//! they are, how many at a time, and when they are not. The agents and their
//! tables are synthetic; what a table is made into is the core's and tested
//! there.

use std::time::Duration;

use nocturne_app::collect::{self, Stored};
use nocturne_app::testing::snmp::{Announces, Mib};
use nocturne_drivers::model::{Interface, Kind};
use nocturne_snmp::{Value, oids};
use serde_json::json;

use crate::testing::{AgentData, AgentIf, Harness};

const CAMERA: &str = "3c:ef:8c:10:20:30";
const PHONE: &str = "00:1b:21:aa:bb:cc";

/// Let `seconds` of virtual time go by, with the scheduler's ticks in them.
async fn run_for(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

/// A switch with one address on each of its first ports.
fn switch(hosts: &[&str]) -> AgentData {
    let mut agent = AgentData {
        uptime_ticks: Some(8_640_000),
        interfaces: vec![AgentIf::up("Gi0/1", 1_000), AgentIf::up("Gi0/2", 1_000)],
        counter64: true,
        ..AgentData::default()
    };
    learns(&mut agent, hosts);
    agent
}

/// Give a switch these addresses and no others, in VLAN 1.
fn learns(agent: &mut AgentData, hosts: &[&str]) {
    agent.scalars = vec![
        (format!("{}.1", oids::DOT1D_BASE_PORT_IF_INDEX), 1i32.into()),
        (format!("{}.2", oids::DOT1D_BASE_PORT_IF_INDEX), 2i32.into()),
        (format!("{}.0.1", oids::DOT1Q_VLAN_FDB_ID), 1i32.into()),
    ];
    for (port, mac) in (1i32..).zip(hosts) {
        let index: Vec<String> = mac
            .split(':')
            .map(|octet| u8::from_str_radix(octet, 16).unwrap().to_string())
            .collect();
        let index = format!("1.{}", index.join("."));
        agent.scalars.extend([
            (format!("{}.{index}", oids::DOT1Q_TP_FDB_PORT), port.into()),
            (
                format!("{}.{index}", oids::DOT1Q_TP_FDB_STATUS),
                Value::Integer(3),
            ),
        ]);
    }
}

/// The addresses stored for a device, `None` when its table never was.
fn stored(harness: &Harness, device_id: &str) -> Option<Vec<String>> {
    let stored = collect::latest(&harness.app, device_id, Kind::MacTable).unwrap()?;
    assert_eq!(stored.source, "snmp");
    Some(
        stored
            .rows
            .iter()
            .map(|row| row["mac"].as_str().unwrap().to_string())
            .collect(),
    )
}

async fn harness() -> Harness {
    prepared(Harness::new().await).await
}

async fn prepared(harness: Harness) -> Harness {
    harness.silence_rules().await;
    harness.with_snmp_credential("public").await;
    harness
}

#[tokio::test(start_paused = true)]
async fn a_switchs_table_is_read_round_after_round_without_anybody_asking() {
    let harness = harness().await;
    let id = harness
        .snmp_device("SW1", "10.0.0.1", switch(&[CAMERA]))
        .await;
    let mut events = harness.app.subscribe();
    crate::scheduler::spawn(&harness.app);
    // The turns are in the first third of a round of five minutes.
    run_for(110).await;
    assert_eq!(stored(&harness, &id), Some(vec![CAMERA.to_string()]));

    // Somebody plugs a phone in where the camera was. The next round has it,
    // and until then the table is as old as it says.
    harness
        .snmp
        .edit("10.0.0.1:161", |agent| learns(agent, &[PHONE]));
    run_for(80).await;
    assert_eq!(stored(&harness, &id), Some(vec![CAMERA.to_string()]));
    run_for(220).await;
    assert_eq!(stored(&harness, &id), Some(vec![PHONE.to_string()]));

    let mut reads = 0;
    while let Ok(event) = events.try_recv() {
        let of_the_table = event.topic == "collect.updated"
            && event.payload["kinds"]
                .as_array()
                .is_some_and(|kinds| kinds.contains(&json!("mac_table")));
        reads += usize::from(of_the_table);
    }
    assert_eq!(reads, 2, "one a round");
    harness.app.shutdown();
}

/// The next question about a dark camera, after which port it is on.
#[tokio::test(start_paused = true)]
async fn a_port_that_stops_giving_power_is_known_by_the_next_round() {
    let harness = harness().await;
    let mut agent = switch(&[CAMERA]);
    // POWER-ETHERNET-MIB: port 1 is allowed to give power and does.
    let state = "1.3.6.1.2.1.105.1.1.1.6.1.1";
    agent.scalars.extend([
        ("1.3.6.1.2.1.105.1.1.1.3.1.1".to_string(), 1i32.into()),
        (state.to_string(), 3i32.into()),
    ]);
    let id = harness.snmp_device("SW1", "10.0.0.1", agent).await;
    let delivering = || {
        let stored = collect::latest(&harness.app, &id, Kind::Poe).unwrap()?;
        assert_eq!(stored.rows.len(), 1, "{:?}", stored.rows);
        assert_eq!(stored.rows[0]["interface"], "Gi0/1");
        stored.rows[0]["delivering"].as_bool()
    };
    crate::scheduler::spawn(&harness.app);
    run_for(110).await;
    assert_eq!(delivering(), Some(true));

    harness.snmp.edit("10.0.0.1:161", |agent| {
        for (oid, value) in &mut agent.scalars {
            if oid == state {
                // searching(2): there is nothing on it to give power to.
                *value = 2i32.into();
            }
        }
    });
    run_for(300).await;
    assert_eq!(delivering(), Some(false));
    harness.app.shutdown();
}

/// Every map draws a link by the state of its ports, and takes it from here.
#[tokio::test(start_paused = true)]
async fn the_ports_of_a_device_without_a_command_line_come_round_with_its_tables() {
    let harness = harness().await;
    let id = harness
        .snmp_device("SW1", "10.0.0.1", switch(&[CAMERA]))
        .await;
    let ports = || collect::latest(&harness.app, &id, Kind::Interfaces).unwrap();
    let states = |stored: &Stored| -> Vec<(String, Option<bool>)> {
        stored
            .typed::<Interface>()
            .into_iter()
            .map(|port| (port.name, port.oper_up))
            .collect()
    };
    let expected = |first: bool| {
        [
            ("Gi0/1".to_string(), Some(first)),
            ("Gi0/2".to_string(), Some(true)),
        ]
    };
    crate::scheduler::spawn(&harness.app);
    run_for(110).await;
    let read = ports().expect("nobody has to ask for them");
    assert_eq!(read.source, "snmp");
    assert_eq!(states(&read), expected(true));

    // A poll reads the ports every minute, for the charts. These are written
    // once a round, or the generation before would say nothing about what
    // has changed.
    harness.snmp.edit("10.0.0.1:161", |agent| {
        agent.interfaces[0].oper_up = false;
    });
    run_for(120).await;
    assert_eq!(ports().unwrap().collected_at, read.collected_at);
    run_for(180).await;
    assert_eq!(states(&ports().unwrap()), expected(false));
    let before = collect::previous(&harness.app, &id, Kind::Interfaces).unwrap();
    assert_eq!(states(&before.unwrap()), expected(true));
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn what_changes_by_hand_alone_is_read_by_itself_too_and_once_an_hour() {
    let harness = harness().await;
    let mut agent = switch(&[CAMERA]);
    agent.scalars.extend([
        (
            format!("{}.30", oids::DOT1Q_VLAN_STATIC_NAME),
            "cameras".into(),
        ),
        (format!("{}.1", oids::ENT_PHYSICAL_CLASS), 3i32.into()),
        (
            format!("{}.1", oids::ENT_PHYSICAL_MODEL_NAME),
            "SW-8".into(),
        ),
        // 10.9.0.0/16 by way of 10.0.0.2.
        (
            format!(
                "{}.1.4.10.9.0.0.16.2.0.0.1.4.10.0.0.2",
                oids::INET_CIDR_ROUTE_IF_INDEX
            ),
            1i32.into(),
        ),
    ]);
    let id = harness.snmp_device("SW1", "10.0.0.1", agent).await;
    let said = |kind: Kind, field: &str| {
        let stored = collect::latest(&harness.app, &id, kind).unwrap();
        stored.map(|stored| stored.rows[0][field].clone())
    };
    let all = || {
        [
            said(Kind::Vlans, "name"),
            said(Kind::Facts, "model"),
            said(Kind::Inventory, "part_id"),
            said(Kind::Routes, "prefix"),
        ]
        .map(|word| word.map(|word| word.as_str().unwrap_or_default().to_string()))
    };
    let expected = |vlan: &str| [vlan, "SW-8", "SW-8", "10.9.0.0/16"].map(|it| Some(it.into()));
    crate::scheduler::spawn(&harness.app);
    run_for(110).await;
    assert_eq!(all(), expected("cameras"));

    harness.snmp.edit("10.0.0.1:161", |agent| {
        let name = format!("{}.30", oids::DOT1Q_VLAN_STATIC_NAME);
        for (oid, value) in &mut agent.scalars {
            if *oid == name {
                *value = "gates".into();
            }
        }
    });
    run_for(3_000).await;
    assert_eq!(all(), expected("cameras"), "ten rounds on");
    run_for(900).await;
    assert_eq!(all(), expected("gates"));
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_down_is_left_alone_and_read_as_soon_as_it_is_back() {
    let harness = harness().await;
    let mut agent = switch(&[CAMERA]);
    agent.fail = Some("the request timed out".into());
    let id = harness.snmp_device("SW1", "10.0.0.1", agent).await;
    harness.probe.down("10.0.0.1");
    // Two failed polls make it down, before its first turn can come.
    harness.poll(&id).await;
    harness.poll(&id).await;
    crate::scheduler::spawn(&harness.app);
    run_for(700).await;
    assert_eq!(
        collect::failures(&harness.app, Some(&id), None).unwrap(),
        [],
        "a table nobody asked for has not failed"
    );

    harness.probe.up("10.0.0.1");
    harness.snmp.edit("10.0.0.1:161", |agent| agent.fail = None);
    // The poll within the next minute finds it, and its table comes with it.
    run_for(65).await;
    assert_eq!(stored(&harness, &id), Some(vec![CAMERA.to_string()]));
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn only_so_many_tables_are_read_at_once_and_everybody_gets_a_turn() {
    let harness = harness().await;
    crate::scheduler::spawn(&harness.app);
    // Late in the round every turn has been, so that devices added now are
    // all due together.
    run_for(120).await;
    let mut ids = Vec::new();
    for index in 0..20 {
        let mut agent = switch(&[CAMERA]);
        // Every request takes this agent a second.
        agent.delay = Duration::from_secs(1);
        let id = harness
            .snmp_device(&format!("SW{index}"), &format!("10.0.0.{index}"), agent)
            .await;
        // Its polls are not what is counted here.
        harness
            .rpc(
                "devices.update",
                json!({"id": id, "monitor": {"icmp": false, "snmp": true, "interval_s": 3600}}),
            )
            .await;
        harness.due_now(&id, 0);
        ids.push(id);
    }
    run_for(180).await;
    let read = ids.iter().filter(|id| stored(&harness, id).is_some());
    assert_eq!(read.count(), 20, "everybody got a turn");
    assert_eq!(
        harness.snmp.peak_in_flight(),
        crate::tables::AT_ONCE as usize,
        "twenty wanted at once, eight allowed"
    );
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn what_keeps_failing_is_asked_for_at_the_slower_pace() {
    let harness = harness().await;
    let mut agent = switch(&[CAMERA]);
    // It has an address on port 7, and does not say which interface that is.
    for (oid, value) in &mut agent.scalars {
        if oid.starts_with(oids::DOT1Q_TP_FDB_PORT) {
            *value = 7i32.into();
        }
    }
    let id = harness.snmp_device("SW1", "10.0.0.1", agent).await;
    crate::scheduler::spawn(&harness.app);
    let attempts = || {
        collect::failures(&harness.app, Some(&id), Some(Kind::MacTable))
            .unwrap()
            .first()
            .map(|failure| failure.attempts)
    };
    run_for(3 * 300).await;
    assert_eq!(attempts(), Some(3), "tried in each of the first rounds");
    run_for(8 * 300).await;
    assert_eq!(attempts(), Some(3), "and then given a rest");
    run_for(2 * 300).await;
    assert_eq!(attempts(), Some(4), "but not given up");

    // Mended, it is found working by the next of the slow reads, and is back
    // at the usual pace.
    harness
        .snmp
        .edit("10.0.0.1:161", |agent| learns(agent, &[CAMERA]));
    run_for(12 * 300).await;
    assert_eq!(attempts(), None);
    harness
        .snmp
        .edit("10.0.0.1:161", |agent| learns(agent, &[PHONE]));
    run_for(300).await;
    assert_eq!(stored(&harness, &id), Some(vec![PHONE.to_string()]));
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn switched_off_there_are_polls_and_no_tables() {
    let harness = harness().await;
    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"tables_enabled": false}}),
        )
        .await;
    let id = harness
        .snmp_device("SW1", "10.0.0.1", switch(&[CAMERA]))
        .await;
    let quiet = harness
        .device(
            "SW2",
            "10.0.0.2",
            json!({"monitor": {"enabled": false, "snmp": true},
                   "credential_id": harness.credential_id}),
        )
        .await;
    harness.snmp.set("10.0.0.2:161", switch(&[PHONE]));
    crate::scheduler::spawn(&harness.app);
    run_for(600).await;
    assert!(harness.probe.count("10.0.0.1") > 5);
    assert_eq!(stored(&harness, &id), None);

    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"tables_enabled": true}}),
        )
        .await;
    run_for(300).await;
    assert_eq!(stored(&harness, &id), Some(vec![CAMERA.to_string()]));
    assert_eq!(
        stored(&harness, &quiet),
        None,
        "a device that is not monitored is not read either"
    );
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn a_locked_vault_is_not_the_devices_failure_and_opening_it_is_enough() {
    let dir = tempfile::tempdir().unwrap();
    let harness = prepared(Harness::in_dir(dir.path()).await).await;
    let id = harness
        .snmp_device("SW1", "10.0.0.1", switch(&[CAMERA]))
        .await;
    // Its agent is asked with a user name alone, which is no secret.
    let open = harness
        .snmp_device("SW2", "10.0.0.2", switch(&[CAMERA]))
        .await;
    let by_name = harness
        .rpc(
            "credentials.create",
            json!({"name": "by name", "snmp_version": "3", "snmp_user": "monitor"}),
        )
        .await;
    harness
        .rpc(
            "devices.update",
            json!({"id": open, "monitor": {"snmp": true, "snmp_credential_id": by_name["id"]}}),
        )
        .await;
    harness
        .rpc("vault.set_password", json!({"new": "correct horse"}))
        .await;
    harness.rpc("vault.lock", json!({})).await;
    crate::scheduler::spawn(&harness.app);
    // Four rounds, until late in the fourth.
    run_for(4 * 300 - 60).await;
    assert_eq!(stored(&harness, &id), None);
    assert_eq!(
        collect::failures(&harness.app, None, None).unwrap(),
        [],
        "nobody asked the switch anything"
    );
    assert_eq!(stored(&harness, &open), Some(vec![CAMERA.to_string()]));

    harness
        .rpc("vault.unlock", json!({"password": "correct horse"}))
        .await;
    run_for(5).await;
    assert_eq!(stored(&harness, &id), Some(vec![CAMERA.to_string()]));
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn an_agent_that_answers_again_is_asked_for_everything_in_the_next_round() {
    let harness = harness().await;
    let mut agent = switch(&[CAMERA]);
    agent.fail = Some("request timed out".into());
    // The device answers a ping all along: SNMP was not set up on it.
    let id = harness.snmp_device("SW1", "10.0.0.1", agent).await;
    crate::scheduler::spawn(&harness.app);
    run_for(5 * 300).await;
    let failures = collect::failures(&harness.app, Some(&id), Some(Kind::MacTable)).unwrap();
    assert_eq!(failures[0].attempts, 3, "it was given a rest");

    harness.snmp.edit("10.0.0.1:161", |agent| agent.fail = None);
    // A poll finds it within the minute, and its turn is in the round after:
    // not in the next of the slow reads, most of an hour away.
    run_for(60 + 300).await;
    assert_eq!(stored(&harness, &id), Some(vec![CAMERA.to_string()]));
    assert_eq!(
        collect::failures(&harness.app, Some(&id), Some(Kind::MacTable)).unwrap(),
        []
    );
    harness.app.shutdown();
}

/// Twenty slow switches whose turns come together, twelve of which wait.
async fn a_queue(harness: &Harness) -> Vec<String> {
    crate::scheduler::spawn(&harness.app);
    run_for(120).await;
    let mut ids = Vec::new();
    for index in 0..20 {
        let mut agent = switch(&[CAMERA]);
        agent.delay = Duration::from_secs(1);
        let address = format!("10.0.0.{index}");
        let id = harness
            .snmp_device(&format!("SW{index}"), &address, agent)
            .await;
        harness
            .rpc(
                "devices.update",
                json!({"id": id, "monitor": {"icmp": false, "snmp": true, "interval_s": 3600}}),
            )
            .await;
        harness.due_now(&id, 0);
        ids.push(id);
    }
    // The inventory is looked at again after five seconds.
    run_for(8).await;
    ids
}

fn how_many_read(harness: &Harness, ids: &[String]) -> usize {
    ids.iter()
        .filter(|id| stored(harness, id).is_some())
        .count()
}

#[tokio::test(start_paused = true)]
async fn whoever_still_waits_when_the_tables_are_switched_off_is_not_read() {
    let harness = harness().await;
    let ids = a_queue(&harness).await;
    let switch = async |on: bool| {
        harness
            .rpc(
                "settings.set",
                json!({"section": "monitoring", "value": {"tables_enabled": on}}),
            )
            .await;
    };
    switch(false).await;
    run_for(120).await;
    let read = how_many_read(&harness, &ids);
    assert_eq!(read, crate::tables::AT_ONCE as usize, "those under way");
    assert_eq!(collect::failures(&harness.app, None, None).unwrap(), []);
    // Their turns are still theirs.
    switch(true).await;
    run_for(170).await;
    assert_eq!(how_many_read(&harness, &ids), 20);
    harness.app.shutdown();
}

#[tokio::test(start_paused = true)]
async fn nobody_waits_for_a_building_that_went_down_while_it_was_waiting() {
    let harness = harness().await;
    let ids = a_queue(&harness).await;
    let state = harness.app.state::<crate::state::MonitorState>();
    let all_down = |down: bool| {
        for id in &ids {
            state.device(id, |runtime| runtime.down = down);
        }
    };
    all_down(true);
    run_for(60).await;
    let read = how_many_read(&harness, &ids);
    assert_eq!(read, crate::tables::AT_ONCE as usize, "those under way");
    // Well before the next round, which is at 300.
    all_down(false);
    run_for(100).await;
    assert_eq!(how_many_read(&harness, &ids), 20, "and then at once");
    harness.app.shutdown();
}

/// A wall of switches of which every third has an agent that never answers,
/// although it can be pinged, so that nothing calls it down.
#[tokio::test(start_paused = true)]
async fn the_dead_agents_of_a_wall_keep_neither_a_table_nor_a_poll_waiting() {
    let harness = harness().await;
    let mut ids = Vec::new();
    for index in 0..90 {
        let mut agent = switch(&[CAMERA]);
        let dead = index % 3 == 0;
        // Two attempts of two seconds, or a slow answer to each question.
        agent.delay = Duration::from_millis(if dead { 4_000 } else { 200 });
        agent.fail = dead.then(|| "request timed out".to_string());
        let address = format!("10.0.1.{index}");
        let id = harness
            .snmp_device(&format!("SW{index}"), &address, agent)
            .await;
        ids.push((id, address, dead));
    }
    crate::scheduler::spawn(&harness.app);
    // The first round, with the slow reads in it.
    run_for(300).await;
    for (id, address, dead) in &ids {
        assert_eq!(stored(&harness, id).is_some(), !dead, "{address}");
        let polls = harness.probe.count(address);
        assert!((4..=6).contains(&polls), "{address}: polled {polls} times");
    }
    let most = 32 + crate::tables::AT_ONCE as usize;
    assert!(harness.snmp.peak_in_flight() <= most);
    harness.app.shutdown();
}

/// A switch with a command line that prints its MAC address table, its
/// neighbours and its Power over Ethernet, and an agent that serves all
/// three. What listens at its command line only counts who comes.
#[tokio::test(start_paused = true)]
async fn nobody_logs_in_for_the_tables_unless_somebody_asked_for_it() {
    const WITH_COMMANDS: &str = r#"
id: test_ios_tables
name: Test IOS that prints its tables
extends: test_ios
collect:
  mac_table:
    - {command: show mac address-table, parser: {regex: '(?m)^(?P<mac>\S+)$'}, map: {mac: mac}}
  neighbors:
    - {command: show lldp neighbors, parser: {regex: '(?m)^(?P<name>\S+)$'}, map: {device: name}}
  poe:
    - {command: show power inline, parser: {regex: '(?m)^(?P<port>\S+)$'}, map: {interface: port}}
"#;
    let harness = harness().await;
    nocturne_app::profiles::save(&harness.app, WITH_COMMANDS).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let logins = || {
        let mut logins = 0;
        while listener.accept().is_ok() {
            logins += 1;
        }
        logins
    };
    let mut agent = switch(&[CAMERA]);
    let mut more = Mib::default();
    more.powers(1, 1, true, 3).neighbour(
        &[0, 2, 1],
        &Announces {
            mac: "3c:ef:8c:10:20:40",
            name: "SW2",
            ..Announces::default()
        },
    );
    let more = more.objects().into_iter();
    agent
        .scalars
        .extend(more.map(|(oid, value)| (oid.to_string(), value)));
    harness.snmp.set("127.0.0.1:161", agent);
    let id = harness
        .device(
            "SW1",
            "127.0.0.1",
            json!({"transport": "telnet", "port": port, "profile": "test_ios_tables",
                   "credential_id": harness.credential_id, "monitor": {"snmp": true}}),
        )
        .await;
    crate::scheduler::spawn(&harness.app);
    run_for(3_600).await;
    assert_eq!(logins(), 0, "in an hour");
    for kind in [Kind::MacTable, Kind::Neighbors, Kind::Poe] {
        let stored = collect::latest(&harness.app, &id, kind).unwrap();
        let stored = stored.unwrap_or_else(|| panic!("no {kind}"));
        assert_eq!((stored.source.as_str(), stored.rows.len()), ("snmp", 1));
    }
    assert_eq!(
        collect::failures(&harness.app, Some(&id), None).unwrap(),
        []
    );

    // Somebody wants them from there.
    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"tables_over_cli": true}}),
        )
        .await;
    run_for(600).await;
    assert!(logins() > 0, "the command line is asked");
    harness.app.shutdown();
}
