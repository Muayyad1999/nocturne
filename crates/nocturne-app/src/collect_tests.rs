//! Which way a kind is read when there is more than one, and what is left
//! when a way does not work. The command line is the core's fake switch, on a
//! Telnet port; the agent is a hand-written one on a loopback socket.

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;
use crate::testing::snmp::{COMMUNITY, Host, Mib, Network, collect, device};
use crate::testing::{FakeDevice, LAB_IOS, builder, lab};

const CAMERA: &str = "3c:ef:8c:10:20:30";
const PHONE: &str = "00:1b:21:aa:bb:cc";

/// The fake switch's type, with a command for the MAC address table and none
/// for ARP.
const WITH_MACS: &str = r#"
id: test_ios_macs
name: Test IOS that prints its MAC table
extends: test_ios
collect:
  mac_table:
    - command: show mac address-table
      parser: {regex: '(?m)^\s*(?P<vlan>\d+)\s+(?P<mac>\S+)\s+(?P<kind>\S+)\s+(?P<port>\S+)\s*$'}
      map: {vlan: vlan, mac: 'mac | mac', kind: 'kind | lower', interface: port}
"#;

/// The same type with a command for Power over Ethernet, which prints what is
/// set aside for a port and not what it draws.
const AND_POWER: &str = r#"  poe:
    - command: show power inline
      parser: {regex: '(?m)^(?P<port>\S+)\s+auto\s+(?P<state>on|off)\s+(?P<watts>[\d.]+)\s*$'}
      map: {interface: port, enabled: 'true', delivering: "state == 'on'", allotted_w: 'watts | num'}
"#;

/// A switch with a command line and an agent, which say different things
/// about its one host, so that it shows which of them was asked.
struct Both {
    app: App,
    id: String,
    fake: FakeDevice,
    host: Host,
    /// What the agent serves.
    mib: Mib,
}

impl Both {
    /// `login` is what the device's own credential is created with.
    async fn with(login: Value) -> Both {
        let app = builder().build();
        profiles::save(&app, LAB_IOS).unwrap();
        profiles::save(&app, WITH_MACS).unwrap();
        let fake = FakeDevice::new("SW1");
        fake.with(|state| {
            state.outputs.insert(
                "show mac address-table".into(),
                " 30  3cef.8c10.2030  DYNAMIC  Gi0/2".into(),
            );
        });
        let mut mib = Mib::named("SW1", "Synthetic switch");
        mib.port(1, "Gi0/1", "GigabitEthernet0/1")
            .port(2, "Gi0/2", "GigabitEthernet0/2")
            .bridge(&[(1, 1), (2, 2)])
            .learned(30, CAMERA, 1)
            .arp(1, "10.0.0.9", PHONE);
        let network = Network::of(&app);
        let host = network.host("127.0.0.1", &mib).await;
        let mut credentials = Vec::new();
        for input in [
            login,
            json!({"name": "agent", "snmp_version": "v2c", "snmp_community": COMMUNITY}),
        ] {
            let credential = app.rpc("credentials.create", input).await.unwrap();
            credentials.push(credential["id"].clone());
        }
        let device = app
            .rpc(
                "devices.create",
                json!({
                    "name": "SW1", "address": "127.0.0.1", "transport": "telnet",
                    "port": fake.on_telnet().await, "profile": "test_ios_macs",
                    "credential_id": credentials[0],
                    "monitor": {"icmp": false, "snmp": true, "snmp_credential_id": credentials[1]},
                }),
            )
            .await
            .unwrap();
        Both {
            app,
            id: device["id"].as_str().unwrap().to_string(),
            fake,
            host,
            mib,
        }
    }

    async fn new() -> Both {
        Both::with(
            json!({"name": "login", "username": "admin", "password": "pw", "enable_secret": "ena"}),
        )
        .await
    }

    /// The switch gives power, and has a command that says so.
    async fn powered() -> Both {
        let both = Both::new().await;
        profiles::save(&both.app, &format!("{WITH_MACS}{AND_POWER}")).unwrap();
        both.fake.with(|state| {
            state
                .outputs
                .insert("show power inline".into(), "Gi0/1 auto on 15.4".into());
        });
        both
    }

    /// From now on the agent says so too, with what the port draws.
    fn agent_measures(&mut self) {
        self.mib
            .powers(1, 1, true, 3)
            // cpeExtPsePortPwrConsumption. This type of device says nothing of
            // such tables, so its agent is asked for every known one.
            .cell("1.3.6.1.4.1.9.9.402.1.2.1.9", &[1, 1], 6_400);
        self.host.show(&self.mib);
    }

    /// Take the agent off the network, or put it back.
    fn silence_agent(&self, silent: bool) {
        self.host.line.unplug(silent);
        // Where no answer comes there is no point in waiting for a slow one.
        self.app
            .state::<snmp::session::SnmpState>()
            .set_timeout(if silent {
                Duration::from_millis(200)
            } else {
                snmp::session::TIMEOUT
            });
    }

    /// How often the switch was asked on its command line.
    fn typed(&self, command: &str) -> usize {
        self.fake
            .with(|state| state.seen.iter().filter(|seen| *seen == command).count())
    }

    /// Whether the switch lets anybody in.
    fn admits(&self, admits: bool) {
        self.fake.with(|state| {
            state.enable_secret = Some(if admits { "ena" } else { "changed" }.into());
        });
    }

    fn stored(&self, kind: Kind) -> Option<Stored> {
        latest(&self.app, &self.id, kind).unwrap()
    }

    /// Make what is stored of a kind so many minutes older than it is.
    fn age(&self, kind: Kind, minutes: i64) -> Stored {
        let mut stored = self.stored(kind).unwrap();
        stored.collected_at -= minutes * 60_000;
        self.app
            .store()
            .put(&collection(kind), &self.id, &stored)
            .unwrap();
        stored
    }

    fn source(&self, kind: Kind) -> Option<String> {
        self.stored(kind).map(|stored| stored.source)
    }

    async fn collect(&self, kinds: Value) -> Value {
        collect(&self.app, &self.id, kinds).await
    }
}

#[tokio::test]
async fn each_kind_keeps_one_source_and_a_failed_login_does_not_change_it() {
    let both = Both::new().await;
    let outcome = both.collect(json!([])).await;
    assert_eq!(outcome["error"], Value::Null);
    // The command line says all it is asked for, the agent the rest.
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
    assert_eq!(both.source(Kind::Facts).as_deref(), Some("cli"));
    assert_eq!(both.source(Kind::Arp).as_deref(), Some("snmp"));
    let macs = both.stored(Kind::MacTable).unwrap();
    assert_eq!(macs.rows[0]["interface"], "GigabitEthernet0/2");

    // Asked again with the way in closed: the table that was read stays, as
    // old as it is, and is not swapped for the agent's picture of it.
    both.admits(false);
    let outcome = both.collect(json!(["mac_table", "arp"])).await;
    assert_eq!(outcome["collected"], json!(["arp"]), "{outcome}");
    assert_eq!(outcome["error"], Value::Null, "the agent answered");
    assert_eq!(both.stored(Kind::MacTable).unwrap(), macs);
    let failed = failures(&both.app, Some(&both.id), None).unwrap();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        (
            failed[0].kind,
            failed[0].source.as_str(),
            failed[0].last_good_at
        ),
        (Kind::MacTable, "cli", Some(macs.collected_at))
    );
    assert!(
        failed[0].message.contains("enable"),
        "{}",
        failed[0].message
    );

    both.admits(true);
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
    assert_eq!(failures(&both.app, None, None).unwrap(), []);
}

#[tokio::test]
async fn the_agent_stands_in_until_the_command_line_has_brought_a_kind_once() {
    let both = Both::new().await;
    both.admits(false);
    let outcome = both.collect(json!(["mac_table"])).await;
    assert_eq!(outcome["collected"], json!(["mac_table"]), "{outcome}");
    // It is said why the command line did not.
    assert_eq!(outcome["problems"][0]["code"], "failed", "{outcome}");
    let stored = both.stored(Kind::MacTable).unwrap();
    assert_eq!(stored.source, "snmp");
    assert_eq!(stored.rows[0]["interface"], "GigabitEthernet0/1");
    assert_eq!(
        failures(&both.app, None, None).unwrap(),
        [],
        "the kind has been read"
    );

    both.admits(true);
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
    both.admits(false);
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
}

#[tokio::test]
async fn an_old_picture_is_not_kept_for_the_sake_of_who_drew_it() {
    let both = Both::new().await;
    both.collect(json!(["mac_table", "facts"])).await;
    let facts = both.age(Kind::Facts, 60);
    both.admits(false);
    let kept = both.age(Kind::MacTable, 14);
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.stored(Kind::MacTable), Some(kept));
    // A quarter of an hour, and where a camera is matters more than who says
    // so.
    both.age(Kind::MacTable, 1);
    let outcome = both.collect(json!(["mac_table", "facts"])).await;
    assert_eq!(outcome["collected"], json!(["mac_table"]), "{outcome}");
    let of_the_agent = both.stored(Kind::MacTable).unwrap();
    assert_eq!(of_the_agent.source, "snmp");
    assert_eq!(of_the_agent.rows[0]["interface"], "GigabitEthernet0/1");
    assert_eq!(
        failures(&both.app, None, Some(Kind::MacTable)).unwrap(),
        [],
        "it has been read"
    );
    // What a device is does not change by the minute.
    assert_eq!(both.stored(Kind::Facts), Some(facts));

    // It is the command line's again as soon as that can say it.
    both.admits(true);
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));

    // The machine's clock was a year ahead when this was read.
    both.admits(false);
    both.age(Kind::MacTable, -365 * 24 * 60);
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("snmp"));
}

#[tokio::test]
async fn where_the_command_line_is_not_wanted_the_agent_brings_all_it_can() {
    let both = Both::new().await;
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
    let sessions = both.fake.with(|state| state.sessions);
    let never = Reach {
        line: Line::Never,
        unattended: true,
    };
    run_within(&both.app, &both.id, &[Kind::MacTable], never)
        .await
        .unwrap();
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("snmp"));
    assert_eq!(both.fake.with(|state| state.sessions), sessions);
}

#[tokio::test]
async fn what_was_collected_by_hand_stays_until_it_is_old_where_nobody_else_is_to_log_in() {
    let both = Both::new().await;
    both.collect(json!(["mac_table"])).await;
    let by_hand = both.stored(Kind::MacTable).unwrap();
    assert_eq!(by_hand.source, "cli");
    let sessions = both.fake.with(|state| state.sessions);
    let unwanted = Reach {
        line: Line::Unwanted,
        unattended: true,
    };
    let kinds = [Kind::MacTable, Kind::Arp];
    for _ in 0..2 {
        let read = run_within(&both.app, &both.id, &kinds, unwanted)
            .await
            .unwrap()
            .snapshot;
        assert!(read.mac_table.is_none() && read.arp.is_some());
    }
    assert_eq!(both.stored(Kind::MacTable).unwrap(), by_hand);
    // It is no worse than a quarter of an hour old: then it is the agent's
    // to bring.
    both.age(Kind::MacTable, 15);
    run_within(&both.app, &both.id, &kinds, unwanted)
        .await
        .unwrap();
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("snmp"));
    assert_eq!(both.fake.with(|state| state.sessions), sessions);
}

#[tokio::test]
async fn what_a_device_does_not_have_is_kept_with_its_reason_until_it_is_read_after_all() {
    let mut both = Both::powered().await;
    let mut events = both.app.subscribe();
    let unattended = Reach {
        line: Line::Unwanted,
        unattended: true,
    };
    let round = async |both: &Both| {
        let kinds = [Kind::MacTable, Kind::Arp, Kind::Poe, Kind::Inventory];
        run_within(&both.app, &both.id, &kinds, unattended)
            .await
            .unwrap();
        both.app
            .rpc("collect.absent", json!({"id": both.id}))
            .await
            .unwrap()
    };
    let absent = round(&both).await;
    let said: Vec<(&str, &Value)> = absent
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["kind"].as_str().unwrap(), &row["over_cli"]))
        .collect();
    // The switch's type has a command for the one and none for the other.
    assert_eq!(said, [("inventory", &json!(false)), ("poe", &json!(true))]);
    let poe = &absent[1];
    assert_eq!(poe["source"], "snmp");
    assert!(
        poe["message"]
            .as_str()
            .unwrap()
            .contains("POWER-ETHERNET-MIB"),
        "{poe}"
    );
    assert!(now_ms() - poe["at"].as_i64().unwrap() < 60_000);
    let of_all = both
        .app
        .rpc("collect.absent", json!({"kind": "poe"}))
        .await
        .unwrap();
    assert_eq!(of_all, json!([poe]));
    // Nothing failed, and the screens are told once.
    assert_eq!(failures(&both.app, None, None).unwrap(), []);
    round(&both).await;
    let mut told = 0;
    while let Ok(event) = events.try_recv() {
        told += usize::from(&*event.topic == "collect.absent");
    }
    assert_eq!(told, 1);

    // Somebody collects it by hand, over the command line.
    both.collect(json!(["poe"])).await;
    assert_eq!(both.source(Kind::Poe).as_deref(), Some("cli"));
    let absent = both
        .app
        .rpc("collect.absent", json!({"id": both.id, "kind": "poe"}))
        .await
        .unwrap();
    assert_eq!(absent, json!([]));

    // And the agent brings it itself after an update.
    both.age(Kind::Poe, 15);
    assert_eq!(round(&both).await.as_array().unwrap().len(), 2);
    both.agent_measures();
    assert_eq!(round(&both).await.as_array().unwrap().len(), 1);

    // An agent nobody asks has nothing to say.
    both.app
        .rpc(
            "devices.update",
            json!({"id": both.id, "monitor": {"enabled": true, "snmp": false}}),
        )
        .await
        .unwrap();
    assert_eq!(
        both.app
            .rpc("collect.absent", json!({"id": both.id}))
            .await
            .unwrap(),
        json!([])
    );
    forget(&both.app, &both.id).unwrap();
    assert_eq!(
        both.app
            .store()
            .list::<Absence>(&absent_collection(Kind::Inventory))
            .unwrap(),
        []
    );
}

#[tokio::test]
async fn nobody_is_sent_to_a_command_line_that_has_just_been_asked_in_vain() {
    // The type of the switch has the command, and this one does not know it.
    let mut both = Both::new().await;
    profiles::save(&both.app, &format!("{WITH_MACS}{AND_POWER}")).unwrap();
    let poe = async |both: &Both| {
        let params = json!({"id": both.id, "kind": "poe"});
        let absent = both.app.rpc("collect.absent", params).await.unwrap();
        (
            absent[0]["source"].clone(),
            absent[0]["over_cli"].clone(),
            absent[0]["nor_over_cli"].clone(),
        )
    };
    let round = async |both: &Both| {
        let unattended = Reach {
            line: Line::Unwanted,
            unattended: true,
        };
        run_within(&both.app, &both.id, &[Kind::Poe], unattended)
            .await
            .unwrap();
    };
    round(&both).await;
    assert_eq!(poe(&both).await, (json!("snmp"), json!(true), Value::Null));
    both.collect(json!(["poe"])).await;
    assert_eq!(both.typed("show power inline"), 1);
    assert_eq!(poe(&both).await, (json!("cli"), json!(false), Value::Null));
    // The agent is asked again and again, and that stays known.
    for _ in 0..2 {
        round(&both).await;
        let (source, over_cli, nor_over_cli) = poe(&both).await;
        assert_eq!((source, over_cli), (json!("snmp"), json!(false)));
        assert!(nor_over_cli.as_i64().is_some_and(|at| at <= now_ms()));
    }
    // Once it has been read, what was said before is over.
    both.agent_measures();
    round(&both).await;
    assert_eq!(both.source(Kind::Poe).as_deref(), Some("snmp"));
    let stored: Option<Absence> = both
        .app
        .store()
        .get(&absent_collection(Kind::Poe), &both.id)
        .unwrap();
    assert_eq!(stored, None);
}

#[tokio::test]
async fn what_a_port_draws_is_the_agents_to_say_although_a_command_has_a_picture_of_its_own() {
    let mut both = Both::powered().await;
    both.agent_measures();
    let outcome = both.collect(json!(["mac_table", "poe"])).await;
    assert_eq!(outcome["collected"], json!(["mac_table", "poe"]));
    assert_eq!(outcome["problems"], json!([]));
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
    let measured = both.stored(Kind::Poe).unwrap();
    assert_eq!(measured.source, "snmp");
    assert_eq!(measured.rows[0]["drawn_w"], 6.4);
    assert_eq!(both.typed("show power inline"), 0, "it was not needed");

    // An agent that has gone silent does not hand the kind back: what was
    // measured stays, with its age, and is not swapped for the other picture.
    both.silence_agent(true);
    let outcome = both.collect(json!(["poe"])).await;
    assert_eq!(outcome["collected"], json!([]), "{outcome}");
    assert_eq!(both.stored(Kind::Poe).unwrap(), measured);
    assert_eq!(both.typed("show power inline"), 0);
    let failed = failures(&both.app, Some(&both.id), Some(Kind::Poe)).unwrap();
    assert_eq!(failed[0].source, "snmp");
    assert_eq!(failed[0].last_good_at, Some(measured.collected_at));
    // Nor does a read of everything there is.
    both.collect(json!([])).await;
    assert_eq!(both.stored(Kind::Poe).unwrap(), measured);
    assert_eq!(both.typed("show power inline"), 0);

    // Whoever is logged in and asks (a playbook, a change being verified) is
    // told what the command prints, and that is not kept in its place either.
    let mut cli = connect::cli(&both.app, &both.id, CliOptions::default())
        .await
        .unwrap();
    let printed = run_on(&both.app, &mut cli, &[Kind::Poe, Kind::MacTable])
        .await
        .unwrap();
    cli.close().await;
    assert_eq!(printed.poe.unwrap()[0].allotted_w, Some(15.4));
    assert_eq!(both.stored(Kind::Poe).unwrap(), measured);
    assert!(
        both.stored(Kind::MacTable).unwrap().collected_at >= measured.collected_at,
        "what is the command line's is kept"
    );

    // An agent that has said nothing for a quarter of an hour may have been
    // switched off, and whether the port gives power is still a question.
    both.age(Kind::Poe, 15);
    both.collect(json!(["poe"])).await;
    let printed = both.stored(Kind::Poe).unwrap();
    assert_eq!(printed.source, "cli");
    assert_eq!(printed.rows[0]["allotted_w"], 15.4);
    both.silence_agent(false);
    both.collect(json!(["poe"])).await;
    assert_eq!(both.source(Kind::Poe).as_deref(), Some("snmp"));
}

#[tokio::test]
async fn the_command_line_says_which_port_gives_power_until_the_agent_has_once() {
    let mut both = Both::powered().await;
    // This agent has no table of such ports. That is not worth a word.
    let outcome = both.collect(json!(["poe"])).await;
    assert_eq!(outcome["collected"], json!(["poe"]), "{outcome}");
    assert_eq!(outcome["problems"], json!([]), "{outcome}");
    assert_eq!(failures(&both.app, None, None).unwrap(), []);
    let printed = both.stored(Kind::Poe).unwrap();
    assert_eq!(printed.source, "cli");
    assert_eq!(printed.rows[0]["allotted_w"], 15.4);
    assert_eq!(printed.rows[0]["drawn_w"], Value::Null);

    // One that is silent leaves it to the command line too.
    both.silence_agent(true);
    let outcome = both.collect(json!(["poe"])).await;
    assert_eq!(outcome["collected"], json!(["poe"]), "{outcome}");
    assert_eq!(both.source(Kind::Poe).as_deref(), Some("cli"));
    both.silence_agent(false);

    // Newer software on the switch: its agent measures now. It is asked even
    // where nobody may log in.
    both.agent_measures();
    let agent_only = Reach {
        line: Line::NotNow,
        ..Reach::default()
    };
    run_within(&both.app, &both.id, &[Kind::Poe], agent_only)
        .await
        .unwrap();
    assert_eq!(both.source(Kind::Poe).as_deref(), Some("snmp"));
    let before = both.typed("show power inline");
    both.collect(json!([])).await;
    assert_eq!(both.source(Kind::Poe).as_deref(), Some("snmp"));
    assert_eq!(both.typed("show power inline"), before);
}

#[tokio::test]
async fn an_agent_that_does_not_answer_is_waited_for_once_in_a_read() {
    let both = Both::powered().await;
    both.admits(false);
    both.silence_agent(true);
    let asked = || both.host.line.asked();
    both.collect(json!(["arp"])).await;
    let once = asked();
    assert!(once > 0);
    // PoE before the command line is asked, the MAC table after nobody could
    // log in: it is the same agent.
    let outcome = both.collect(json!(["poe", "arp", "mac_table"])).await;
    assert_eq!(asked() - once, once, "{outcome}");
    let failed: Vec<(Kind, String)> = failures(&both.app, Some(&both.id), None)
        .unwrap()
        .into_iter()
        .map(|failure| (failure.kind, failure.source))
        .collect();
    assert_eq!(
        failed,
        [
            (Kind::MacTable, "snmp".to_string()),
            (Kind::Arp, "snmp".to_string()),
            (Kind::Poe, "cli".to_string()),
        ]
    );
}

#[tokio::test]
async fn a_read_that_may_not_log_in_leaves_what_the_command_line_has_read() {
    let both = Both::new().await;
    let agent_only = Reach {
        line: Line::NotNow,
        ..Reach::default()
    };
    let kinds = [Kind::MacTable, Kind::Arp];
    let read = run_within(&both.app, &both.id, &kinds, agent_only)
        .await
        .unwrap()
        .snapshot;
    assert!(read.mac_table.is_some() && read.arp.is_some());
    assert_eq!(
        both.fake.with(|state| state.sessions),
        0,
        "nobody logged in"
    );
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("snmp"));

    both.collect(json!(["mac_table"])).await;
    let from_the_line = both.stored(Kind::MacTable).unwrap();
    assert_eq!(from_the_line.source, "cli");
    let read = run_within(&both.app, &both.id, &kinds, agent_only)
        .await
        .unwrap()
        .snapshot;
    assert!(read.mac_table.is_none() && read.arp.is_some());
    assert_eq!(both.stored(Kind::MacTable).unwrap(), from_the_line);
}

#[tokio::test]
async fn a_read_nobody_asked_for_leaves_the_routing_table_and_a_strange_device_alone() {
    let mut both = Both::new().await;
    let routes = r#"  routes:
    - command: show ip route
      parser: {regex: '(?m)^S\s+(?P<prefix>\S+)'}
      map: {prefix: prefix}
"#;
    profiles::save(&both.app, &format!("{}{routes}", WITH_MACS)).unwrap();
    let unattended = Reach {
        unattended: true,
        ..Reach::default()
    };
    let kinds = [Kind::MacTable, Kind::Routes];
    let read = run_within(&both.app, &both.id, &kinds, unattended)
        .await
        .unwrap();
    assert!(matches!(read.line, Some(Ok(()))));
    let commands: Vec<&str> = read
        .snapshot
        .steps
        .iter()
        .map(|step| step.command.as_str())
        // The agent has been asked for the routes: that is one short
        // question, and no answer if there are too many.
        .filter(|command| !command.starts_with("snmpwalk"))
        .collect();
    assert_eq!(commands, ["show mac address-table"]);

    // Somebody looked at the routes on the command line, and the monitor's
    // next round does not put the agent's word for them in its place.
    both.fake.with(|state| {
        let printed = "S 10.9.0.0/16 via 10.0.0.2";
        state.outputs.insert("show ip route".into(), printed.into());
    });
    both.mib.route("10.8.0.0/16", "10.0.0.2", 1, 4, 3);
    both.host.show(&both.mib);
    both.collect(json!(["routes"])).await;
    let looked_at = both.age(Kind::Routes, 170);
    assert_eq!(looked_at.source, "cli");
    let routes = [Kind::Routes];
    run_within(&both.app, &both.id, &routes, unattended)
        .await
        .unwrap();
    assert_eq!(both.stored(Kind::Routes), Some(looked_at));
    both.age(Kind::Routes, 10);
    run_within(&both.app, &both.id, &routes, unattended)
        .await
        .unwrap();
    let of_today = both.stored(Kind::Routes).unwrap();
    assert_eq!(
        (of_today.source.as_str(), &of_today.rows[0]["prefix"]),
        ("snmp", &json!("10.8.0.0/16"))
    );

    // A device that has yet to be found out is not logged in to for that.
    both.app
        .rpc("devices.update", json!({"id": both.id, "profile": ""}))
        .await
        .unwrap();
    let sessions = both.fake.with(|state| state.sessions);
    let read = run_within(&both.app, &both.id, &[Kind::Arp], unattended)
        .await
        .unwrap();
    assert!(read.snapshot.arp.is_some(), "the agent was asked");
    assert_eq!(both.fake.with(|state| state.sessions), sessions);
}

#[tokio::test]
async fn a_read_says_what_came_of_each_of_the_two_ways() {
    let both = Both::new().await;
    both.admits(false);
    let kinds = [Kind::MacTable];
    let read = run_within(&both.app, &both.id, &kinds, Reach::default())
        .await
        .unwrap();
    // The agent stood in, and that nobody could log in is still to be known.
    assert!(read.snapshot.mac_table.is_some() && read.agent.is_some_and(|agent| agent.is_ok()));
    let refused = read.line.expect("a login was tried").unwrap_err();
    assert_eq!(refused.code, "unauthorized", "{}", refused.message);

    both.admits(true);
    let mut monitor = inventory::get(&both.app, &both.id).unwrap().monitor;
    monitor.snmp_port = Some(9);
    both.app
        .rpc("devices.update", json!({"id": both.id, "monitor": monitor}))
        .await
        .unwrap();
    let read = run_within(
        &both.app,
        &both.id,
        &[Kind::MacTable, Kind::Arp],
        Reach::default(),
    )
    .await
    .unwrap();
    assert!(read.snapshot.mac_table.is_some() && read.line.is_some_and(|line| line.is_ok()));
    let silent = read.agent.expect("the agent was asked").unwrap_err();
    assert_eq!(silent.code, "timeout", "{}", silent.message);
}

#[tokio::test]
async fn a_credential_that_holds_a_community_and_nothing_else_is_not_a_login() {
    let both = Both::with(
        json!({"name": "community", "snmp_version": "v2c", "snmp_community": COMMUNITY}),
    )
    .await;
    let outcome = both.collect(json!([])).await;
    assert_eq!(outcome["error"], Value::Null, "{outcome}");
    assert_eq!(both.fake.with(|state| state.sessions), 0);
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("snmp"));
    assert_eq!(both.source(Kind::Arp).as_deref(), Some("snmp"));

    // Once there is a login, the command line is the richer of the two.
    let login = both
        .app
        .rpc(
            "credentials.create",
            json!({"name": "login", "username": "admin", "password": "pw", "enable_secret": "ena"}),
        )
        .await
        .unwrap();
    both.app
        .rpc(
            "devices.update",
            json!({"id": both.id, "credential_id": login["id"]}),
        )
        .await
        .unwrap();
    both.collect(json!(["mac_table"])).await;
    assert_eq!(both.source(Kind::MacTable).as_deref(), Some("cli"));
}

#[tokio::test]
async fn a_failed_read_over_a_command_line_is_recorded_and_announced_once() {
    let lab = lab(builder(), &["SW1"]).await;
    let (app, id) = (&lab.app, lab.id("SW1"));
    run(app, &id, &[Kind::Neighbors, Kind::Vlans])
        .await
        .unwrap();
    let mut events = app.subscribe();
    // Both commands print something nothing can be made of.
    lab.fake("SW1").with(|state| {
        for command in ["show cdp neighbors detail", "show vlan brief"] {
            state
                .outputs
                .insert(command.into(), "% Invalid input detected".into());
        }
    });
    run(app, &id, &[Kind::Neighbors, Kind::Vlans])
        .await
        .unwrap();
    let announced: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| event.topic.starts_with("collect."))
        .collect();
    assert_eq!(announced.len(), 1, "{announced:?}");
    assert_eq!(announced[0].topic, "collect.failed");
    assert_eq!(announced[0].payload["kinds"], json!(["neighbors", "vlans"]));
    assert_eq!(announced[0].payload["source"], "lab");
    let of_vlans = app
        .rpc("collect.failures", json!({"kind": "vlans"}))
        .await
        .unwrap();
    assert_eq!(of_vlans.as_array().unwrap().len(), 1);
    assert_eq!(of_vlans[0]["device_id"], json!(id));
    assert_eq!(
        latest(app, &id, Kind::Vlans).unwrap().unwrap().rows.len(),
        2
    );

    // With the device goes what failed on it.
    app.rpc("devices.delete", json!({"ids": [id]}))
        .await
        .unwrap();
    assert_eq!(failures(app, None, None).unwrap(), []);
}

// ------------------------------------------- what happens while it is read

/// An agent with this many addresses on its one port, and as many ARP
/// entries.
fn crowded(hosts: u32) -> Mib {
    let mut mib = Mib::named("SW1", "Synthetic switch");
    mib.port(1, "Gi0/1", "GigabitEthernet0/1")
        .bridge(&[(1, 1)])
        .vlan_database(1, 1);
    for host in 0..hosts {
        let [_, _, high, low] = host.to_be_bytes();
        let mac = format!("00:80:77:00:{high:02x}:{low:02x}");
        mib.learned(1, &mac, 1)
            .arp(1, &format!("10.1.{high}.{low}"), &mac);
    }
    mib
}

async fn by_agent_alone(mib: &Mib) -> (App, Arc<Network>, Host, String) {
    let app = builder().build();
    let network = Network::of(&app);
    let host = network.host("10.0.0.2", mib).await;
    let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
    (app, network, host, id)
}

#[tokio::test]
async fn a_switch_that_loses_every_tenth_answer_is_read_whole() {
    let (app, _network, host, id) = by_agent_alone(&crowded(2_500)).await;
    app.state::<snmp::session::SnmpState>()
        .set_timeout(Duration::from_millis(100));
    host.line.lose_one_in(10);
    let outcome = collect(&app, &id, json!(["mac_table"])).await;
    assert_eq!(outcome["collected"], json!(["mac_table"]), "{outcome}");
    let table = latest(&app, &id, Kind::MacTable).unwrap().unwrap();
    assert_eq!(table.rows.len(), 2_500);
    assert!(host.line.asked() > 100, "a hundred pages and those again");
}

#[tokio::test]
async fn a_table_is_as_old_as_its_own_reading_and_not_as_the_last_one_beside_it() {
    let (app, _network, host, id) = by_agent_alone(&crowded(1_000)).await;
    host.line.delay(Duration::from_millis(10));
    let began = now_ms();
    collect(&app, &id, json!(["mac_table", "arp"])).await;
    let at = |kind| latest(&app, &id, kind).unwrap().unwrap().collected_at;
    // Forty pages at ten milliseconds each lie between the two.
    assert!(
        began <= at(Kind::MacTable) && at(Kind::MacTable) + 300 <= at(Kind::Arp),
        "{began}, {} and {}",
        at(Kind::MacTable),
        at(Kind::Arp)
    );
}

#[tokio::test]
async fn two_reads_of_one_device_follow_each_other() {
    let (app, _network, host, id) = by_agent_alone(&crowded(2_500)).await;
    host.line.delay(Duration::from_millis(10));
    let second = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        collect(&app, &id, json!(["arp"])).await
    };
    let (first, second) = tokio::join!(collect(&app, &id, json!(["mac_table"])), second);
    assert_eq!(first["collected"], json!(["mac_table"]), "{first}");
    assert_eq!(second["collected"], json!(["arp"]), "{second}");
    let at = |kind| latest(&app, &id, kind).unwrap().unwrap().collected_at;
    // A hundred pages of the first at ten milliseconds each, and only then
    // the first page of the second.
    let apart = at(Kind::Arp) - at(Kind::MacTable);
    assert!(apart >= 900, "{apart} ms apart");
}

#[tokio::test]
async fn a_long_read_does_not_replace_what_somebody_has_read_meanwhile() {
    let (app, _network, host, id) = by_agent_alone(&crowded(1_000)).await;
    host.line.delay(Duration::from_millis(10));
    let row = json!({"mac": CAMERA, "interface": "Gi0/1", "kind": "dynamic"});
    let logging_in = async {
        // In the middle of the table's forty pages, however long it takes to
        // come to them.
        while host.line.asked() < 25 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        store(&app, &id, Kind::MacTable, vec![row.clone()], "cli").unwrap();
    };
    let (outcome, ()) = tokio::join!(collect(&app, &id, json!(["mac_table", "arp"])), logging_in);
    assert_eq!(outcome["error"], Value::Null, "{outcome}");
    let table = latest(&app, &id, Kind::MacTable).unwrap().unwrap();
    assert_eq!((table.source.as_str(), table.rows), ("cli", vec![row]));
    let arp = latest(&app, &id, Kind::Arp).unwrap().unwrap();
    assert_eq!(arp.source, "snmp", "which nobody else has read");
    assert_eq!(arp.rows.len(), 1_000);
}

#[tokio::test]
async fn what_was_read_of_another_switchs_address_is_not_the_devices() {
    let (app, network, host, id) = by_agent_alone(&crowded(1_000)).await;
    let mut right = Mib::named("SW1", "Synthetic switch");
    right
        .port(1, "Gi0/1", "GigabitEthernet0/1")
        .bridge(&[(1, 1)]);
    let _right = network.host("10.0.0.3", &right).await;
    host.line.delay(Duration::from_millis(20));
    // Somebody sees that the device has a neighbour's address and mends it
    // while the neighbour is being read.
    let mending = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        app.rpc("devices.update", json!({"id": id, "address": "10.0.0.3"}))
            .await
            .unwrap();
    };
    let (outcome, ()) = tokio::join!(collect(&app, &id, json!(["mac_table"])), mending);
    let error = outcome["error"].as_str().unwrap_or_default();
    assert!(error.contains("was given another address"), "{outcome}");
    assert_eq!(latest(&app, &id, Kind::MacTable).unwrap(), None);
    collect(&app, &id, json!(["mac_table"])).await;
    let table = latest(&app, &id, Kind::MacTable).unwrap().unwrap();
    assert_eq!(table.rows, Vec::<Value>::new());
    assert_eq!(failures(&app, None, None).unwrap(), []);
}

#[tokio::test]
async fn an_agent_switched_off_in_the_middle_is_asked_no_more_and_has_not_failed() {
    let (app, _network, host, id) = by_agent_alone(&crowded(1_000)).await;
    host.line.delay(Duration::from_millis(20));
    let switching_off = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        app.rpc(
            "devices.update",
            json!({"id": id, "monitor": {"snmp": false}}),
        )
        .await
        .unwrap();
        host.line.asked()
    };
    let (outcome, asked) = tokio::join!(
        collect(&app, &id, json!(["mac_table", "arp"])),
        switching_off
    );
    assert!(host.line.asked() - asked < 3, "asked on and on");
    assert_eq!(outcome["collected"], json!([]), "{outcome}");
    let error = outcome["error"].as_str().unwrap_or_default();
    assert!(error.contains("SNMP was switched off"), "{outcome}");
    // Nothing would ever be read that could end the failure.
    assert_eq!(failures(&app, Some(&id), None).unwrap(), []);
    assert_eq!(failures(&app, None, None).unwrap(), []);
}

#[tokio::test]
async fn an_agent_without_a_table_has_not_failed_to_read_it() {
    let (app, _network, host, id) = by_agent_alone(&crowded(1)).await;
    host.line.unplug(true);
    app.state::<snmp::session::SnmpState>()
        .set_timeout(Duration::from_millis(50));
    let outcome = collect(&app, &id, json!(["neighbors"])).await;
    // Whoever reads it is told where to look, and not with what it asks.
    let error = outcome["error"].as_str().unwrap();
    assert!(error.contains("the community or the user"), "{error}");
    assert!(!error.contains(COMMUNITY), "{error}");
    assert_eq!(failures(&app, None, None).unwrap().len(), 1);

    host.line.unplug(false);
    let outcome = collect(&app, &id, json!(["neighbors"])).await;
    assert_eq!(outcome["problems"][0]["code"], "unsupported", "{outcome}");
    assert_eq!(
        failures(&app, None, None).unwrap(),
        [],
        "it has answered, and there is nothing to read"
    );
}

#[tokio::test]
async fn behind_a_locked_vault_no_device_has_failed_to_answer() {
    let both = Both::new().await;
    let secret = json!({"new": "correct horse battery"});
    both.app.rpc("vault.set_password", secret).await.unwrap();
    both.app.rpc("vault.lock", json!({})).await.unwrap();
    // Over SNMP, and over a command line.
    for snmp in [true, false] {
        both.app
            .rpc(
                "devices.update",
                json!({"id": both.id, "monitor": {"icmp": false, "snmp": snmp}}),
            )
            .await
            .unwrap();
        let read = run(&both.app, &both.id, &[Kind::Arp, Kind::Vlans]).await;
        let said = match read {
            Ok(read) => read.problems[0].message.clone(),
            Err(err) => err.message,
        };
        assert!(said.contains("vault is locked"), "{said}");
        assert_eq!(failures(&both.app, None, None).unwrap(), [], "{snmp}");
    }
}

#[tokio::test]
async fn an_agent_that_cannot_be_asked_does_not_keep_the_command_line_from_it() {
    let both = Both::new().await;
    // No type, so that the agent would be asked what the device is; and its
    // credential has no community to ask with.
    let bare = both
        .app
        .rpc(
            "credentials.create",
            json!({"name": "no community", "username": "x", "password": "y"}),
        )
        .await
        .unwrap();
    both.app
        .rpc(
            "devices.update",
            json!({"id": both.id, "profile": "",
                   "monitor": {"icmp": false, "snmp": true, "snmp_credential_id": bare["id"]}}),
        )
        .await
        .unwrap();
    let outcome = both.collect(json!(["facts"])).await;
    assert_eq!(outcome["collected"], json!(["facts"]), "{outcome}");
    assert_eq!(both.source(Kind::Facts).as_deref(), Some("cli"));
}
