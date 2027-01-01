//! Who had an address, from when until when — and what is made of two who
//! have it at once.
//!
//! The tables here are written with a time of the test's choosing, because
//! that is what these rules are about: a router read at 04:32 and at 04:40.
//! What a router's table looks like is not in question (`reconcile.rs` reads
//! simulated ones); everything is asked through `App::rpc`.

mod common;

use std::sync::{Arc, Mutex, MutexGuard};

use common::network::{DAY, HOUR, LAB, Network, minutes_ago, says_an_epoch};
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The two of the tester's morning: `Staff-Laptop` went home, `Reader2` got
/// its address.
const LAPTOP: &str = "00:1b:21:00:06:01";
const READER: &str = "00:1b:21:00:0f:01";
const THIRD: &str = "00:1b:21:00:77:77";
const ADDRESS: &str = "10.10.10.102";

/// What the fakes of this file note down.
fn noted<T>(list: &Mutex<T>) -> MutexGuard<'_, T> {
    list.lock().expect("no test thread panicked with it")
}

fn holders(history: &Value) -> Vec<(String, i64, i64, Option<i64>, bool)> {
    history["holders"]
        .as_array()
        .unwrap_or_else(|| panic!("holders in {history:#}"))
        .iter()
        .map(|holder| {
            (
                holder["mac"].as_str().unwrap_or("-").to_string(),
                holder["first_seen"].as_i64().unwrap_or_default(),
                holder["last_seen"].as_i64().unwrap_or_default(),
                holder["until"].as_i64(),
                holder["current"].as_bool().unwrap_or_default(),
            )
        })
        .collect()
}

/// A morning on DS1: the laptop at 03:52, 04:12 and 04:32, the reader from
/// 04:40 on. The clock of the test stands at 05:12.
async fn the_hand_over() -> Network {
    let network = Network::with(&["DS1"]).await;
    network
        .configured("DS1", minutes_ago(80), &[("Vlan10", "10.10.10.2/24")])
        .await;
    for at in [80, 60, 40] {
        network
            .arp("DS1", minutes_ago(at), &[(ADDRESS, LAPTOP, "3")])
            .await;
    }
    network
        .arp("DS1", minutes_ago(32), &[(ADDRESS, READER, "0")])
        .await;
    network
}

#[tokio::test]
async fn the_next_holder_of_an_address_does_not_overwrite_the_one_before() {
    let network = the_hand_over().await;
    let history = network
        .ok("ipam.address.history", json!({"address": ADDRESS}))
        .await;
    assert_eq!(
        holders(&history),
        [
            (
                READER.to_string(),
                minutes_ago(32),
                minutes_ago(32),
                None,
                true
            ),
            (
                LAPTOP.to_string(),
                minutes_ago(80),
                minutes_ago(40),
                Some(minutes_ago(32)),
                false
            ),
        ],
        "the newest first, each with its own times"
    );
    assert_eq!(history["total"], 2);
    assert_eq!(history["cidr"], "10.10.10.0/24");
    assert_eq!(history["kept_since"], minutes_ago(80));
    assert_eq!(history["keep_days"], 400);
    assert_eq!(history["read_by"][0]["device"], "DS1");
    assert_eq!(history["read_by"][0]["readings"], 4);

    // The row says since when *this* one has it, and not since when anybody
    // had it.
    let row = network.address(ADDRESS).await["address"].clone();
    assert_eq!(row["mac"], READER);
    assert_eq!(row["first_seen"], minutes_ago(32));
    assert_eq!(row["status"], "active");

    // Read again and nobody new: one more reading, and no more holders.
    network
        .arp("DS1", minutes_ago(20), &[(ADDRESS, READER, "1")])
        .await;
    let history = network
        .ok("ipam.address.history", json!({"address": ADDRESS}))
        .await;
    assert_eq!(holders(&history)[0].1, minutes_ago(32));
    assert_eq!(holders(&history)[0].2, minutes_ago(20));
    assert_eq!(history["total"], 2);
}

#[tokio::test]
async fn one_hand_over_is_told_as_a_change_of_holder_and_not_as_a_conflict() {
    let network = the_hand_over().await;
    assert_eq!(network.ok("ipam.conflicts", json!({})).await, json!([]));
    // A sync over the same tables is no news; the one that worked the new
    // table in has said it.
    let again = network.ok("ipam.sync", json!({})).await;
    assert_eq!(again["tables_new"], 0);
    assert_eq!(again["addresses_changed_hands"], 0);
    assert_eq!(again["newest_table"], minutes_ago(32));
    assert_eq!(again["oldest_table"], minutes_ago(80));

    network.write_arp("DS1", minutes_ago(10), &[(ADDRESS, THIRD, "0")]);
    let synced = network.ok("ipam.sync", json!({})).await;
    assert_eq!(synced["tables_new"], 1);
    assert_eq!(synced["addresses_changed_hands"], 1);
}

#[tokio::test]
async fn who_had_it_at_that_moment_has_five_different_answers() {
    let network = the_hand_over().await;
    let asked = |at: i64| {
        let network = &network;
        async move {
            network
                .ok(
                    "ipam.address.history",
                    json!({"address": ADDRESS, "at": at}),
                )
                .await["at"]
                .clone()
        }
    };

    let held = asked(minutes_ago(50)).await;
    assert_eq!(held["state"], "held", "{held:#}");
    assert_eq!(held["holders"][0]["mac"], LAPTOP);

    // Between the reading that showed the laptop and the one that showed the
    // reader, nobody knows the minute.
    let changing = asked(minutes_ago(35)).await;
    assert_eq!(changing["state"], "changing", "{changing:#}");
    assert_eq!(changing["holders"][0]["mac"], LAPTOP);
    assert_eq!(changing["after"]["mac"], READER);

    // Before the first reading.
    let before = asked(minutes_ago(300)).await;
    assert_eq!(before["state"], "not_kept", "{before:#}");
    assert_eq!(before["holders"], json!([]));
    assert_eq!(
        before["after"]["mac"], LAPTOP,
        "the first one known after it"
    );

    // After the last one.
    let since = asked(minutes_ago(5)).await;
    assert_eq!(since["state"], "nobody_looking", "{since:#}");
    assert_eq!(since["before"]["mac"], READER);
    assert_eq!(since["read_before"], minutes_ago(32));
    assert_eq!(since["read_after"], Value::Null);

    // The table was read and the address was not in it.
    network.arp("DS1", minutes_ago(25), &[]).await;
    network.arp("DS1", minutes_ago(15), &[]).await;
    let nobody = asked(minutes_ago(20)).await;
    assert_eq!(nobody["state"], "nobody", "{nobody:#}");
    assert_eq!(nobody["holders"], json!([]));
    assert_eq!(nobody["before"]["mac"], READER);

    for answer in [&held, &changing, &before, &since, &nobody] {
        let detail = answer["detail"].as_str().expect("a sentence");
        assert!(!detail.is_empty() && !says_an_epoch(detail), "{detail}");
    }
}

#[tokio::test]
async fn one_who_came_between_two_readings_may_have_been_there_already() {
    let network = Network::with(&["DS1"]).await;
    network.arp("DS1", minutes_ago(90), &[]).await;
    network.arp("DS1", minutes_ago(60), &[]).await;
    for at in [30, 10] {
        network
            .arp("DS1", minutes_ago(at), &[(ADDRESS, LAPTOP, "0")])
            .await;
    }
    let asked = async |at: i64| {
        network
            .ok(
                "ipam.address.history",
                json!({"address": ADDRESS, "at": at}),
            )
            .await["at"]
            .clone()
    };
    // The table of an hour ago was without the laptop, the one of half an hour
    // ago had it. In between it is anybody's guess, and not "nobody".
    let moment = asked(minutes_ago(45)).await;
    assert_eq!(moment["state"], "changing", "{moment:#}");
    assert_eq!(
        moment["holders"],
        json!([]),
        "the reading before had nobody"
    );
    assert_eq!(moment["after"]["mac"], LAPTOP);
    let detail = moment["detail"].as_str().expect("a sentence");
    assert!(
        detail.contains("nobody in the one before") && detail.contains(LAPTOP),
        "{detail}"
    );
    // Two readings that both showed nobody say that nobody had it.
    assert_eq!(asked(minutes_ago(75)).await["state"], "nobody");
    assert_eq!(asked(minutes_ago(20)).await["state"], "held");
}

#[tokio::test]
async fn a_night_without_a_reading_is_nobody_looking_and_not_nobody_there() {
    let network = Network::with(&["DS1", "DS2"]).await;
    // DS1 has the address in its table; DS2 stands in the same block and has
    // never heard of it.
    for (name, own) in [("DS1", "10.10.10.2/24"), ("DS2", "10.10.10.3/24")] {
        network
            .configured(name, minutes_ago(3 * 24 * 60), &[("Vlan10", own)])
            .await;
    }
    let long_ago = minutes_ago(3 * 24 * 60);
    network
        .arp("DS1", long_ago, &[(ADDRESS, LAPTOP, "3")])
        .await;
    network
        .arp("DS1", minutes_ago(30), &[(ADDRESS, READER, "1")])
        .await;
    let that_night = long_ago + 36 * HOUR;
    // Somebody read DS2 that night.
    network.arp("DS2", that_night - HOUR, &[]).await;
    network.arp("DS2", that_night + HOUR, &[]).await;

    let history = network
        .ok(
            "ipam.address.history",
            json!({"address": ADDRESS, "at": that_night}),
        )
        .await;
    let moment = &history["at"];
    assert_eq!(moment["state"], "nobody_looking", "{moment:#}");
    assert_eq!(moment["read_before"], long_ago);
    assert_eq!(moment["read_after"], minutes_ago(30));
    assert_eq!(moment["before"]["mac"], LAPTOP);
    assert_eq!(moment["after"]["mac"], READER);
    assert!(
        moment["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("Nobody was looking then"),
        "{moment:#}"
    );
    assert!(
        moment["detail"]
            .as_str()
            .unwrap_or_default()
            .contains("DS1"),
        "it names whose table was missing: {moment:#}"
    );
    // The laptop left somewhere in those days: nobody knows when, and the
    // answer does not pretend to.
    let laptop = &history["holders"][1];
    assert_eq!(laptop["last_seen"], long_ago);
    assert_eq!(laptop["until"], minutes_ago(30));
}

#[tokio::test]
async fn a_moment_that_has_not_come_is_refused_and_names_its_field() {
    let network = the_hand_over().await;
    let refused = network
        .app
        .rpc(
            "ipam.address.history",
            json!({"address": ADDRESS, "at": nocturne_app::util::now_ms() + HOUR}),
        )
        .await
        .expect_err("nobody knows tomorrow");
    assert_eq!(refused.code, "invalid");
    assert_eq!(refused.details.expect("details")["field"], "at");
}

#[tokio::test]
async fn an_address_nobody_ever_showed_has_an_empty_history_and_says_since_when() {
    let network = the_hand_over().await;
    let history = network
        .ok("ipam.address.history", json!({"address": "10.10.10.77"}))
        .await;
    assert_eq!(history["holders"], json!([]));
    assert_eq!(history["total"], 0);
    assert_eq!(
        history["kept_since"],
        minutes_ago(80),
        "the table that would show it has been read since then"
    );
    // In a block no router stands in, there is not even that.
    let history = network
        .ok("ipam.address.history", json!({"address": "172.16.9.9"}))
        .await;
    assert_eq!(history["kept_since"], Value::Null);
    assert_eq!(history["read_by"], json!([]));
}

#[tokio::test]
async fn one_mac_in_the_tables_of_two_routers_is_one_holder_seen_twice() {
    let network = Network::with(&["DS1", "DS2"]).await;
    network
        .arp("DS1", minutes_ago(60), &[(ADDRESS, LAPTOP, "3")])
        .await;
    network
        .arp("DS2", minutes_ago(50), &[(ADDRESS, LAPTOP, "1")])
        .await;
    network
        .arp("DS1", minutes_ago(40), &[(ADDRESS, LAPTOP, "0")])
        .await;
    let history = network
        .ok("ipam.address.history", json!({"address": ADDRESS}))
        .await;
    assert_eq!(history["total"], 1, "{history:#}");
    let holder = &history["holders"][0];
    assert_eq!(holder["first_seen"], minutes_ago(60));
    assert_eq!(holder["last_seen"], minutes_ago(40));
    let seen_by: Vec<&str> = holder["seen_by"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|seen| seen["device"].as_str())
        .collect();
    assert_eq!(seen_by, ["DS1", "DS2"]);
}

#[tokio::test]
async fn a_device_that_leaves_the_inventory_leaves_what_it_knew() {
    let network = the_hand_over().await;
    network
        .ok("devices.delete", json!({"ids": [network.id("DS1")]}))
        .await;
    network
        .until("the sightings of the deleted device are gone", || async {
            let row = network
                .app
                .rpc("ipam.address.get", json!({"ip": ADDRESS}))
                .await;
            row.is_ok_and(|row| row["address"]["observed"] == false)
        })
        .await;
    let history = network
        .ok("ipam.address.history", json!({"address": ADDRESS}))
        .await;
    assert_eq!(history["total"], 2, "who had it stays known");
    let last = &history["holders"][0];
    assert_eq!(last["mac"], READER);
    assert_eq!(last["last_seen"], minutes_ago(32));
    assert_eq!(
        last["current"], false,
        "nobody can say that it still has it"
    );
    assert_eq!(last["until"], Value::Null, "and nobody has seen it leave");
}

#[tokio::test]
async fn a_holder_that_was_deleted_keeps_its_name_and_loses_its_page() {
    let network = Network::with(&["DS1"]).await;
    network
        .configured("DS1", minutes_ago(20), &[("Vlan10", "10.10.10.2/24")])
        .await;
    let holder = || async {
        network
            .ok("ipam.address.history", json!({"address": "10.10.10.2"}))
            .await["holders"][0]
            .clone()
    };
    assert_eq!(holder().await["device_id"], network.id("DS1"));
    network
        .ok("devices.delete", json!({"ids": [network.id("DS1")]}))
        .await;
    let after = holder().await;
    assert_eq!(after["name"], "DS1", "it was still that one: {after:#}");
    assert_eq!(after["device_id"], Value::Null, "there is no page to open");
}

// ----------------------------------------------------------- two at one time

/// The address goes back and forth between the two, read every five minutes.
async fn the_quarrel(network: &Network) {
    for (at, mac) in [(140, LAPTOP), (135, READER), (130, LAPTOP), (125, READER)] {
        network
            .arp("DS1", minutes_ago(at), &[(ADDRESS, mac, "0")])
            .await;
    }
}

#[tokio::test]
async fn an_address_that_goes_back_and_forth_behind_one_router_names_both_holders() {
    let network = Network::with(&["DS1", "AS1"]).await;
    network
        .configured("DS1", minutes_ago(140), &[("Vlan10", "10.10.10.2/24")])
        .await;
    // The reader's MAC is written down beside another address of its own.
    network
        .ok(
            "ipam.address.save",
            json!({"ip": "10.10.10.200", "hostname": "Reader2", "mac": "001b.2100.0f01"}),
        )
        .await;
    the_quarrel(&network).await;

    let conflicts = network.ok("ipam.conflicts", json!({})).await;
    let [conflict] = conflicts.as_array().expect("a list").as_slice() else {
        panic!("one conflict: {conflicts:#}");
    };
    assert_eq!(conflict["kind"], "duplicate_ip");
    assert_eq!(conflict["id"], format!("ipam:duplicate_ip:{ADDRESS}"));
    assert_eq!(conflict["subject"], ADDRESS);
    assert_eq!(conflict["changes"], 3);
    assert_eq!(conflict["last_change_at"], minutes_ago(125));
    let detail = conflict["detail"].as_str().expect("a sentence");
    assert!(
        detail.contains("Reader2 (00:1b:21:00:0f:01)") && detail.contains(LAPTOP),
        "it names both: {detail}"
    );
    assert!(!says_an_epoch(detail), "{detail}");

    let sides: Vec<&Value> = conflict["involved"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|side| &side["holder"])
        .collect();
    assert_eq!(sides.len(), 2);
    assert_eq!(sides[0]["mac"], READER, "the one that is there now first");
    assert_eq!(sides[0]["name"], "Reader2");
    assert_eq!(sides[0]["name_from"], "record");
    assert_eq!(sides[0]["current"], true);
    assert_eq!(sides[1]["mac"], LAPTOP);
    assert_eq!(sides[1]["current"], false);
    for side in &sides {
        assert_eq!(side["vendor"], sides[0]["vendor"]);
        assert!(
            side["vendor"].is_string(),
            "the maker of the card: {side:#}"
        );
        // No map is built into this test's application, and that is said
        // rather than left out.
        assert!(side["port_unknown"].is_string(), "{side:#}");
    }

    // The cell of the block, the row of a search and the drawer say the same.
    let row = network.address(ADDRESS).await;
    assert_eq!(row["address"]["status"], "conflict");
    assert_eq!(row["address"]["holders"].as_array().map(Vec::len), Some(2));
    assert_eq!(row["conflicts"][0]["id"], conflict["id"]);
    let found = network.ok("ipam.search", json!({"query": ADDRESS})).await;
    let hit = &found["addresses"][0];
    let both: Vec<&str> = hit["holders"]
        .as_array()
        .expect("holders")
        .iter()
        .filter_map(|holder| holder["mac"].as_str())
        .collect();
    assert_eq!(both, [READER, LAPTOP], "the search shows both");
    let block = conflict["prefix_id"].as_str().expect("the block it is in");
    let detail = network.ok("ipam.prefix.get", json!({"id": block})).await;
    let cell = detail["addresses"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|row| row["ip"] == ADDRESS)
        .expect("its cell");
    assert_eq!(cell["status"], "conflict");
}

#[tokio::test]
async fn a_quarrel_that_has_been_quiet_for_an_hour_is_over() {
    let network = Network::with(&["DS1"]).await;
    for (at, mac) in [(185, READER), (180, LAPTOP), (175, READER), (170, LAPTOP)] {
        network
            .arp("DS1", minutes_ago(at), &[(ADDRESS, mac, "0")])
            .await;
    }
    assert_eq!(network.conflict_count().await, 1);
    network
        .arp("DS1", minutes_ago(115), &[(ADDRESS, LAPTOP, "0")])
        .await;
    assert_eq!(network.conflict_count().await, 1, "not an hour yet");
    network
        .arp("DS1", minutes_ago(100), &[(ADDRESS, LAPTOP, "0")])
        .await;
    assert_eq!(network.conflict_count().await, 0);
    let history = network
        .ok("ipam.address.history", json!({"address": ADDRESS}))
        .await;
    assert_eq!(history["total"], 4, "and who it was stays: {history:#}");
}

#[tokio::test]
async fn the_switch_port_of_each_holder_is_asked_of_whoever_knows_the_map() {
    let asked: Arc<Mutex<Vec<Value>>> = Arc::default();
    let network = {
        let asked = asked.clone();
        Network::build(&["DS1"], move |builder| {
            builder
                .router
                .add("locate.host", move |_: nocturne_app::App, params: Value| {
                    noted(&asked).push(params.clone());
                    async move {
                        if params["query"] == READER {
                            return Err(nocturne_app::AppError::new("not_found", "nowhere"));
                        }
                        Ok(json!({
                            "mac": params["query"],
                            "locations": [
                                {"device_id": "u", "device": "DS1", "interface": "Gi1/0/1",
                                 "vlan": 10, "kind": "uplink", "seen_at": 5},
                                {"device_id": "s", "device": "AS1", "interface": "Fa0/7",
                                 "vlan": 10, "kind": "access", "seen_at": 7},
                            ],
                            "best": 1,
                            "how": [],
                        }))
                    }
                });
        })
        .await
    };
    the_quarrel(&network).await;
    let conflict = network.address(ADDRESS).await["conflicts"][0].clone();
    let side = |mac: &str| {
        conflict["involved"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|side| side["holder"].clone())
            .find(|holder| holder["mac"] == mac)
            .unwrap_or_else(|| panic!("{mac} in {conflict:#}"))
    };
    let laptop = side(LAPTOP);
    assert_eq!(laptop["port"]["device"], "AS1");
    assert_eq!(laptop["port"]["interface"], "Fa0/7");
    assert_eq!(laptop["port"]["kind"], "access");
    let reader = side(READER);
    assert_eq!(reader["port"], Value::Null);
    assert_eq!(
        reader["port_unknown"], "no switch's MAC table has been read yet",
        "in none, because there is none"
    );

    // Asked once for each, however many places of one screen want to know.
    let before = noted(&asked).len();
    network.ok("ipam.conflicts", json!({})).await;
    network.address(ADDRESS).await;
    assert_eq!(noted(&asked).len(), before);

    // A switch's table comes in: now it is looked for again, at once, and that
    // it is not there says something.
    nocturne_app::collect::store(
        &network.app,
        &network.id("DS1"),
        nocturne_drivers::model::Kind::MacTable,
        vec![json!({"vlan": 10, "mac": LAPTOP, "interface": "Fa0/7", "kind": "dynamic"})],
        "cli",
    )
    .expect("the store");
    network
        .until("the ports are looked for again", || async {
            network.address(ADDRESS).await["conflicts"][0]["involved"]
                .as_array()
                .is_some_and(|sides| {
                    sides.iter().any(|side| {
                        side["holder"]["port_unknown"] == "no switch's MAC table shows it"
                    })
                })
        })
        .await;
}

#[tokio::test]
async fn a_port_in_a_lab_is_not_where_somebody_of_the_real_network_is() {
    let network = Network::build(&["DS1"], |builder| {
        builder.router.add(
            "locate.host",
            |_: nocturne_app::App, params: Value| async move {
                Ok(json!({
                    "network": {"id": "l1", "name": "Campus"},
                    "mac": params["query"],
                    "locations": [{"device_id": "s", "device": "Campus/AS1",
                                   "interface": "Fa0/7", "vlan": 10, "kind": "access",
                                   "seen_at": 7}],
                    "best": 0,
                }))
            },
        );
    })
    .await;
    the_quarrel(&network).await;
    let conflict = network.address(ADDRESS).await["conflicts"][0].clone();
    for side in conflict["involved"].as_array().expect("a list") {
        assert_eq!(side["holder"]["port"], Value::Null, "{side:#}");
        assert_eq!(
            side["holder"]["port_unknown"],
            "no switch's MAC table has been read yet"
        );
    }
}

// ----------------------------------------------------------------- put aside

#[tokio::test]
async fn a_conflict_that_is_put_aside_says_until_when_and_by_whom() {
    let network = Network::with(&["DS1"]).await;
    the_quarrel(&network).await;
    let id = format!("ipam:duplicate_ip:{ADDRESS}");

    for (params, field) in [
        (json!({"id": id, "days": 0}), "days"),
        (json!({"id": id, "days": 100_000}), "days"),
    ] {
        let refused = network
            .app
            .rpc("ipam.conflict.dismiss", params)
            .await
            .expect_err("not a number of days");
        assert_eq!(refused.code, "invalid");
        assert_eq!(refused.details.expect("details")["field"], field);
    }
    let refused = network
        .app
        .rpc(
            "ipam.conflict.dismiss",
            json!({"id": "ipam:duplicate_ip:10.10.10.1"}),
        )
        .await
        .expect_err("there is no such conflict");
    assert_eq!(refused.code, "not_found");

    let before = nocturne_app::util::now_ms();
    let aside = network
        .ok(
            "ipam.conflict.dismiss",
            json!({"id": id, "days": 7, "note": " the reader moves on Monday ", "by": "Sara"}),
        )
        .await;
    let dismissed = &aside["dismissed"];
    assert_eq!(dismissed["by"], "Sara");
    assert_eq!(dismissed["note"], "the reader moves on Monday");
    let until = dismissed["until"].as_i64().expect("until when");
    assert!((before + 7 * DAY..before + 7 * DAY + HOUR).contains(&until));

    // It asks for nobody's attention, and it is still there to be read.
    assert_eq!(network.conflict_count().await, 0);
    let summary = network.ok("ipam.summary", json!({})).await;
    assert_eq!(summary["conflicts"], 0);
    assert_eq!(summary["conflicts_dismissed"], 1);
    let everything = network
        .ok("ipam.conflicts", json!({"include_dismissed": true}))
        .await;
    assert_eq!(everything[0]["dismissed"]["by"], "Sara");
    let row = network.address(ADDRESS).await;
    assert_eq!(
        row["address"]["status"], "conflict",
        "two still have it, whoever has read about it"
    );
    assert_eq!(row["conflicts"][0]["dismissed"]["by"], "Sara");

    // Taken up again by hand.
    assert_eq!(
        network.ok("ipam.conflict.reopen", json!({"id": id})).await["reopened"],
        true
    );
    assert_eq!(network.conflict_count().await, 1);
    assert_eq!(
        network.ok("ipam.conflict.reopen", json!({"id": id})).await["reopened"],
        false,
        "it was not put aside any more"
    );

    // And by itself, when the days are over.
    network
        .ok("ipam.conflict.dismiss", json!({"id": id, "days": 1}))
        .await;
    assert_eq!(network.conflict_count().await, 0);
    let store = network.app.store();
    let mut stored: Value = store
        .get("ipam.dismissed", &id)
        .expect("the store")
        .expect("what was put aside");
    stored["until"] = json!(before - 1);
    store
        .put("ipam.dismissed", &id, &stored)
        .expect("the store");
    assert_eq!(network.conflict_count().await, 1);

    let audited = network.ok("audit.list", json!({})).await;
    let actions: Vec<&str> = audited["entries"]
        .as_array()
        .expect("the audit trail")
        .iter()
        .filter_map(|entry| entry["source"].as_str())
        .collect();
    for action in ["ipam.conflict.dismiss", "ipam.conflict.reopen"] {
        assert!(actions.contains(&action), "{action} in {actions:?}");
    }
}

#[tokio::test]
async fn a_third_holder_brings_a_conflict_back_that_was_put_aside() {
    let network = Network::with(&["DS1"]).await;
    the_quarrel(&network).await;
    network
        .ok(
            "ipam.conflict.dismiss",
            json!({"id": format!("ipam:duplicate_ip:{ADDRESS}")}),
        )
        .await;
    assert_eq!(network.conflict_count().await, 0);
    for (at, mac) in [(120, THIRD), (115, READER), (110, THIRD)] {
        network
            .arp("DS1", minutes_ago(at), &[(ADDRESS, mac, "0")])
            .await;
    }
    assert_eq!(
        network.conflict_count().await,
        1,
        "nobody has said a word about this one"
    );
}

// ----------------------------------------------------------------- one alert

/// The monitor's and Insights' methods, as far as this feature calls them.
#[derive(Clone, Default)]
struct Neighbours {
    raised: Arc<Mutex<Vec<Value>>>,
    cleared: Arc<Mutex<Vec<Value>>>,
    findings: Arc<Mutex<Vec<Value>>>,
}

impl Neighbours {
    fn join(&self, builder: &mut nocturne_app::AppBuilder) {
        let raised = self.raised.clone();
        builder.router.add(
            "alerts.raise",
            move |_: nocturne_app::App, params: Value| {
                noted(&raised).push(params);
                async move { Ok(json!({"id": "a1"})) }
            },
        );
        let cleared = self.cleared.clone();
        builder.router.add(
            "alerts.clear",
            move |_: nocturne_app::App, params: Value| {
                noted(&cleared).push(params);
                async move { Ok(json!({"cleared": true})) }
            },
        );
        let findings = self.findings.clone();
        builder
            .router
            .add("insights.list", move |_: nocturne_app::App, _: Value| {
                let insights = noted(&findings).clone();
                async move { Ok(json!({"insights": insights, "counts": {}})) }
            });
    }
}

async fn with_neighbours(neighbours: &Neighbours, delay_ms: u32) -> Network {
    let joining = neighbours.clone();
    let network = Network::build(&["DS1"], move |builder| joining.join(builder)).await;
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"alert_delay_ms": delay_ms}}),
        )
        .await;
    network
}

#[tokio::test]
async fn a_conflict_raises_one_alert_and_clears_it_when_it_is_over() {
    let neighbours = Neighbours::default();
    let network = with_neighbours(&neighbours, 0).await;
    the_quarrel(&network).await;
    network.ok("ipam.sync", json!({})).await;
    network.ok("ipam.sync", json!({})).await;
    {
        let raised = noted(&neighbours.raised);
        assert_eq!(
            raised.len(),
            1,
            "once, however often it is seen: {raised:#?}"
        );
        let alert = &raised[0];
        assert_eq!(alert["dedup_key"], format!("ipam:duplicate_ip:{ADDRESS}"));
        assert_eq!(alert["severity"], "high");
        assert_eq!(alert["device_id"], network.id("DS1"));
        let detail = alert["detail"].as_str().expect("a text");
        assert!(
            detail.contains(LAPTOP) && detail.contains(READER),
            "both holders: {detail}"
        );
        assert!(!says_an_epoch(detail), "{detail}");
    }
    assert!(noted(&neighbours.cleared).is_empty());

    // Quiet for longer than an hour.
    network
        .arp("DS1", minutes_ago(50), &[(ADDRESS, READER, "0")])
        .await;
    let cleared = noted(&neighbours.cleared).clone();
    assert_eq!(cleared.len(), 1, "{cleared:#?}");
    assert_eq!(
        cleared[0]["dedup_key"],
        format!("ipam:duplicate_ip:{ADDRESS}")
    );
    assert_eq!(cleared[0]["note"], "It is over: the tables show one holder");
    assert_eq!(noted(&neighbours.raised).len(), 1);
}

#[tokio::test]
async fn a_device_that_was_entered_twice_is_said_to_be_one_and_raises_no_alert() {
    let neighbours = Neighbours::default();
    let mut network = with_neighbours(&neighbours, 0).await;
    network.add("DS1 by its other address", None).await;
    for name in ["DS1", "DS1 by its other address"] {
        network.facts(name, ("FOC1234X5YZ", "", "X-24", "ds1"));
        network
            .configured(
                name,
                minutes_ago(10),
                &[("Vlan10", "10.10.10.2/24"), ("Vlan20", "10.10.20.2/24")],
            )
            .await;
    }

    let found = network.ok("ipam.conflicts", json!({})).await;
    let found = found.as_array().expect("a list");
    assert_eq!(found.len(), 1, "one device, one finding: {found:#?}");
    let finding = &found[0];
    assert_eq!(finding["kind"], "entered_twice");
    let detail = finding["detail"].as_str().expect("a text");
    assert!(
        detail.contains("are one device") && detail.contains("FOC1234X5YZ"),
        "{detail}"
    );
    let entries: Vec<&Value> = finding["involved"]
        .as_array()
        .expect("both")
        .iter()
        .map(|side| &side["device_id"])
        .collect();
    assert_eq!(
        entries,
        [
            &json!(network.id("DS1")),
            &json!(network.id("DS1 by its other address"))
        ],
        "both can be opened"
    );
    // Nor does the address itself claim anything else.
    let address = network.address("10.10.20.2").await;
    assert_ne!(address["address"]["status"], "conflict", "{address:#?}");
    assert_eq!(address["conflicts"][0]["kind"], "entered_twice");
    assert!(noted(&neighbours.raised).is_empty());

    // A switch that only got the same address is another matter, and the one
    // that was entered twice is one of two in it.
    network.add("AS9", None).await;
    network.facts("AS9", ("FOC9999X9YZ", "", "X-24", "as9"));
    network
        .configured("AS9", minutes_ago(9), &[("Vlan10", "10.10.10.2/24")])
        .await;
    let found = network.ok("ipam.conflicts", json!({})).await;
    let clash = found
        .as_array()
        .expect("a list")
        .iter()
        .find(|row| row["kind"] == "duplicate_ip")
        .expect("a conflict");
    assert_eq!(clash["involved"].as_array().map(Vec::len), Some(2));
    assert_eq!(noted(&neighbours.raised).len(), 1);
}

/// Virtual routers and cheap switches come with one made-up serial number for
/// all of them. Taking two of those for one device would hide that they fight
/// over an address.
#[tokio::test]
async fn two_boxes_with_one_made_up_serial_number_stay_a_conflict() {
    let same = "0011.2233.4455";
    for (why, one, other, kind) in [
        (
            "another base MAC",
            ("123456789", same, "X-24", "sw"),
            ("123456789", "0011.2233.4466", "X-24", "sw"),
            "duplicate_ip",
        ),
        (
            "no base MAC and another name",
            ("123456789", "", "X-24", "sw1"),
            ("123456789", "", "X-24", "sw2"),
            "duplicate_ip",
        ),
        (
            "neither a base MAC nor a model",
            ("123456789", "", "", "sw1"),
            ("123456789", same, "", "sw1"),
            "duplicate_ip",
        ),
        (
            "the same box by its base MAC, renamed since",
            ("123456789", same, "X-24", "sw1"),
            ("123456789", "00:11:22:33:44:55", "X-24", "sw-new"),
            "entered_twice",
        ),
    ] {
        let neighbours = Neighbours::default();
        let mut network = with_neighbours(&neighbours, 0).await;
        network.add("AS9", None).await;
        network.facts("DS1", one);
        network.facts("AS9", other);
        for name in ["DS1", "AS9"] {
            network
                .configured(name, minutes_ago(10), &[("Vlan10", "10.10.10.2/24")])
                .await;
        }
        let found = network.ok("ipam.conflicts", json!({})).await;
        let kinds: Vec<&Value> = found
            .as_array()
            .expect("a list")
            .iter()
            .map(|row| &row["kind"])
            .collect();
        assert_eq!(kinds, [&json!(kind)], "{why}: {found:#?}");
        assert_eq!(
            noted(&neighbours.raised).len(),
            usize::from(kind == "duplicate_ip"),
            "{why}"
        );
    }
}

/// A firewall answers for the machines behind it (proxy ARP), and nobody has
/// entered it. Its MAC stands for a whole network in one router's table, while
/// the other router hears from the machines themselves.
#[tokio::test]
async fn a_firewall_that_answers_for_a_whole_network_is_no_second_holder() {
    let neighbours = Neighbours::default();
    let mut network = with_neighbours(&neighbours, 0).await;
    network.add("DS2", None).await;
    let firewall = "00:1b:21:0f:01:fe";
    let addresses: Vec<String> = (100..120).map(|last| format!("10.10.10.{last}")).collect();
    let own: Vec<String> = (100..120)
        .map(|n| format!("00:1b:21:06:01:{n:02x}"))
        .collect();
    let for_all: Vec<(&str, &str, &str)> = addresses
        .iter()
        .map(|ip| (ip.as_str(), firewall, "0"))
        .collect();
    let themselves: Vec<(&str, &str, &str)> = addresses
        .iter()
        .zip(&own)
        .map(|(ip, mac)| (ip.as_str(), mac.as_str(), "0"))
        .collect();
    for at in [30, 20, 10] {
        network.arp("DS1", minutes_ago(at), &themselves).await;
        network.arp("DS2", minutes_ago(at), &for_all).await;
    }
    assert_eq!(network.conflict_count().await, 0);
    assert!(noted(&neighbours.raised).is_empty());

    // One machine with the address of another is one still: the same tables,
    // and a MAC that answers for two.
    network
        .arp(
            "DS2",
            minutes_ago(5),
            &[(ADDRESS, READER, "0"), ("10.10.10.119", READER, "0")],
        )
        .await;
    network.arp("DS1", minutes_ago(2), &themselves).await;
    assert!(network.conflict_count().await > 0);
}

#[tokio::test]
async fn nobody_hears_of_a_conflict_twice_when_insights_has_said_it() {
    let neighbours = Neighbours::default();
    let network = with_neighbours(&neighbours, 0).await;
    let finding = |subject: &str, state: &str| {
        json!({"id": "f1", "check": "duplicate_ip", "device_id": network.id("DS1"),
               "subject": subject, "state": state})
    };
    *noted(&neighbours.findings) = vec![finding(&format!("{ADDRESS} (ARP)"), "open")];
    the_quarrel(&network).await;
    assert!(noted(&neighbours.raised).is_empty());

    // A finding about another address, or one that is over, says nothing about
    // this one.
    *noted(&neighbours.findings) =
        vec![finding("10.10.10.1", "open"), finding(ADDRESS, "resolved")];
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(noted(&neighbours.raised).len(), 1);

    // Nor one about an address that begins like it.
    *noted(&neighbours.findings) = vec![finding(ADDRESS, "open")];
    let shorter = "10.10.10.10";
    for (at, mac) in [(120, LAPTOP), (115, READER), (110, LAPTOP), (105, READER)] {
        network
            .arp("DS1", minutes_ago(at), &[(shorter, mac, "0")])
            .await;
    }
    let raised = noted(&neighbours.raised).clone();
    assert_eq!(
        raised.last().expect("one more")["dedup_key"],
        format!("ipam:duplicate_ip:{shorter}")
    );
}

#[tokio::test]
async fn a_conflict_waits_a_moment_for_insights_before_it_is_told_here() {
    let neighbours = Neighbours::default();
    let network = with_neighbours(&neighbours, 3_600_000).await;
    the_quarrel(&network).await;
    network.ok("ipam.sync", json!({})).await;
    assert!(
        noted(&neighbours.raised).is_empty(),
        "Insights reads the same tables a moment later"
    );
}

#[tokio::test]
async fn a_conflict_that_has_waited_is_told_without_anybody_asking_again() {
    let neighbours = Neighbours::default();
    let network = with_neighbours(&neighbours, 300).await;
    the_quarrel(&network).await;
    // However long the readings above took, nothing is asked from here on.
    network
        .until("the alert is raised by itself", || async {
            noted(&neighbours.raised).len() == 1
        })
        .await;
}

#[tokio::test]
async fn a_conflict_found_while_the_clock_was_ahead_does_not_wait_for_that_day() {
    let neighbours = Neighbours::default();
    let network = with_neighbours(&neighbours, 3_600_000).await;
    the_quarrel(&network).await;
    let store = network.app.store();
    let told: Vec<Value> = store.list("ipam.told").expect("the store");
    let mut told = told[0].clone();
    told["since"] = json!(minutes_ago(0) + 365 * DAY);
    let id = told["id"].as_str().expect("an id").to_string();
    store.put("ipam.told", &id, &told).expect("the store");
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"alert_delay_ms": 100}}),
        )
        .await;
    network.ok("ipam.sync", json!({})).await;
    network
        .until("the alert is raised", || async {
            noted(&neighbours.raised).len() == 1
        })
        .await;
}

#[tokio::test]
async fn putting_a_conflict_aside_clears_its_alert_and_taking_it_up_raises_it() {
    let neighbours = Neighbours::default();
    let network = with_neighbours(&neighbours, 0).await;
    the_quarrel(&network).await;
    let id = format!("ipam:duplicate_ip:{ADDRESS}");
    network
        .ok(
            "ipam.conflict.dismiss",
            json!({"id": id, "days": 3, "by": "Sara"}),
        )
        .await;
    assert_eq!(
        noted(&neighbours.cleared)[0]["note"],
        "The conflict was put aside by Sara"
    );
    network.ok("ipam.conflict.reopen", json!({"id": id})).await;
    assert_eq!(noted(&neighbours.raised).len(), 2);

    // Nobody wants alerts about this at all.
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"alert_on_duplicates": false}}),
        )
        .await;
    network
        .until("the open alert ends with the switch", || async {
            noted(&neighbours.cleared).len() == 2
        })
        .await;
    assert_eq!(
        network.conflict_count().await,
        1,
        "it is still on the screen"
    );
}

#[tokio::test]
async fn an_installation_without_a_monitor_shows_the_conflict_and_goes_on() {
    let network = Network::with(&["DS1"]).await;
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"alert_delay_ms": 0}}),
        )
        .await;
    the_quarrel(&network).await;
    assert_eq!(network.conflict_count().await, 1);
}

// ----------------------------------------------------------- what is not kept

#[tokio::test]
async fn the_made_up_mac_of_a_day_is_forgotten_and_a_bought_one_is_not() {
    const PHONE: &str = "da:a1:19:00:00:01";
    let network = Network::with(&["DS1"]).await;
    let days_ago = |days: i64| nocturne_app::util::now_ms() - days * DAY;
    // Five days ago: a guest's phone, and a printer on the next address.
    network
        .arp(
            "DS1",
            days_ago(5),
            &[
                (ADDRESS, PHONE, "0"),
                ("10.10.10.50", LAPTOP, "0"),
                ("10.10.10.60", "da:a1:19:00:00:02", "0"),
            ],
        )
        .await;
    // Somebody wrote the third one down: that made-up MAC is somebody's.
    network
        .ok(
            "ipam.address.save",
            json!({"ip": "10.10.10.60", "hostname": "Sara's tablet"}),
        )
        .await;
    network.arp("DS1", minutes_ago(10), &[]).await;
    network.ok("ipam.sync", json!({})).await;

    let who = |address: &'static str| {
        let network = &network;
        async move {
            let history = network
                .ok(
                    "ipam.address.history",
                    json!({"address": address, "at": days_ago(5) + HOUR}),
                )
                .await;
            history["total"].as_u64().unwrap_or_default()
        }
    };
    assert_eq!(who("10.10.10.50").await, 1, "a bought MAC names somebody");
    assert_eq!(who("10.10.10.60").await, 1, "one that is written down does");
    assert_eq!(who(ADDRESS).await, 0, "a phone of one day names nobody");
}

/// "Whose phone was that, on the third?" is asked weeks later, and the MAC the
/// phone had made up for that day is struck off by then. "Nobody" would send
/// somebody away with a wrong answer.
#[tokio::test]
async fn a_phone_that_was_struck_off_is_never_told_as_nobody() {
    let network = Network::with(&["DS1"]).await;
    let days_ago = |days: i64| nocturne_app::util::now_ms() - days * DAY;
    let asked = days_ago(5) + HOUR / 2;
    let ask = async |address: &str, at: i64| {
        network
            .ok(
                "ipam.address.history",
                json!({"address": address, "at": at}),
            )
            .await
    };
    network
        .configured("DS1", days_ago(5), &[("Vlan10", "10.10.10.2/24")])
        .await;
    for at in [days_ago(5), days_ago(5) + HOUR] {
        network
            .arp("DS1", at, &[(ADDRESS, "da:a1:19:00:00:07", "0")])
            .await;
    }
    for at in [days_ago(5) + 2 * HOUR, days_ago(5) + 3 * HOUR] {
        network.arp("DS1", at, &[]).await;
    }

    let answer = ask(ADDRESS, asked).await;
    assert_eq!(answer["holders"], json!([]), "struck off: {answer:#}");
    let moment = &answer["at"];
    assert_eq!(moment["state"], "not_kept", "{moment:#}");
    let detail = moment["detail"].as_str().expect("a sentence");
    assert!(
        detail.contains("2 days") && detail.contains("keep_private_days"),
        "how long, and where to change it: {detail}"
    );
    assert_eq!(answer["keep_private_days"], 2);
    let since = answer["private_kept_since"].as_i64().expect("a moment");
    assert!(asked < since && since < days_ago(1), "{answer:#}");

    // Keeping them for longer from today on brings nobody back.
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"keep_private_days": 30}}),
        )
        .await;
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(ask(ADDRESS, asked).await["at"]["state"], "not_kept");

    // Nor does writing the address down now. It keeps those from now on.
    network
        .ok(
            "ipam.address.save",
            json!({"ip": ADDRESS, "hostname": "kiosk"}),
        )
        .await;
    assert_eq!(ask(ADDRESS, asked).await["at"]["state"], "not_kept");
}

/// How often a router was read is one line for a year of readings. Who it
/// showed is not kept as long, and the line alone says "nobody".
#[tokio::test]
async fn before_anybody_is_kept_is_not_a_time_when_nobody_had_it() {
    let network = Network::with(&["DS1"]).await;
    let days_ago = |days: i64| nocturne_app::util::now_ms() - days * DAY;
    network
        .configured("DS1", days_ago(20), &[("Vlan10", "10.10.10.2/24")])
        .await;
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"keep_holders_days": 19}}),
        )
        .await;
    // One line of readings over two days, and the day it is kept from in the
    // middle of it.
    for reading in 0..24 {
        let here = [(ADDRESS, READER, "0")];
        let entries: &[_] = if reading < 3 { &here } else { &[] };
        network
            .arp("DS1", days_ago(20) + reading * 2 * HOUR, entries)
            .await;
    }
    let asked = days_ago(20) + 3 * HOUR;
    let answer = network
        .ok(
            "ipam.address.history",
            json!({"address": ADDRESS, "at": asked}),
        )
        .await;
    assert_eq!(answer["holders"], json!([]), "{answer:#}");
    assert_eq!(answer["at"]["state"], "not_kept", "{answer:#}");
    let detail = answer["at"]["detail"].as_str().expect("a sentence");
    assert!(
        detail.contains("keep_holders_days") && detail.contains("19 days"),
        "of everybody, and not only of phones: {detail}"
    );
}

/// The battery of the computer's clock was empty, and for a day it was a year
/// ahead. What was written then must not stand in the way of what is true, once
/// somebody has said which of the two it is.
#[tokio::test]
async fn a_clock_that_was_a_year_ahead_does_not_stop_the_history() {
    let network = the_hand_over().await;
    // What that day left behind: readings and holders of next year, the marks
    // of a tidying-up that thought it was next year, and its last table.
    network
        .app
        .store()
        .transaction(|tx| {
            for (table, columns) in [
                ("ipam_look", ["to_at", "from_at"].as_slice()),
                (
                    "ipam_holder",
                    &["first_seen", "last_seen", "until", "absent_at"],
                ),
            ] {
                for column in columns {
                    tx.execute(
                        &format!("UPDATE {table} SET {column} = {column} + ?1"),
                        [365 * DAY],
                    )?;
                }
            }
            Ok(())
        })
        .expect("the store");
    let next_year = minutes_ago(0) + 365 * DAY;
    for mark in ["ipam.holders.forgotten", "ipam.holders.private_pass"] {
        let value = if mark.ends_with("pass") {
            json!([next_year, next_year])
        } else {
            json!(next_year)
        };
        network.app.store().kv_set(mark, &value).expect("the store");
    }
    network.write_arp("DS1", next_year, &[(ADDRESS, READER, "0")]);

    // The clock is right again, and somebody else has the address.
    network
        .arp("DS1", minutes_ago(3), &[(ADDRESS, THIRD, "0")])
        .await;
    let waiting = network.ok("ipam.summary", json!({})).await;
    assert_eq!(waiting["clock"]["can_confirm"], true, "{waiting:#}");
    network.ok("ipam.clock.confirm", json!({})).await;
    network.arp("DS1", minutes_ago(1), &[]).await;
    let asked = json!({"address": ADDRESS, "at": minutes_ago(2)});
    let history = network.ok("ipam.address.history", asked).await;
    let told = holders(&history);
    assert_eq!(
        told.iter()
            .map(|(mac, _, _, until, current)| (mac.as_str(), until.is_some(), *current))
            .collect::<Vec<_>>(),
        [
            (THIRD, true, false),
            (READER, true, false),
            (LAPTOP, true, false)
        ],
        "{history:#}"
    );
    assert_eq!((told[0].1, told[0].2), (minutes_ago(3), minutes_ago(3)));
    // The reader came eight minutes after the laptop was last seen, and that
    // is still so.
    assert!(told[1].1 < told[0].1);
    assert_eq!(told[1].1 - told[2].2, 8 * 60_000, "{history:#}");
    let now = nocturne_app::util::now_ms();
    for (mac, first, last, until, _) in &told {
        assert!(
            *first <= now && *last <= now && until.is_none_or(|until| until <= now),
            "{mac} is of a time that has not come: {history:#}"
        );
    }

    // Or "nobody had it" would be "not kept" for a year.
    for mark in ["ipam.holders.forgotten", "ipam.holders.private_pass"] {
        let value: Option<Value> = network.app.store().kv_get(mark).expect("the store");
        let until = value
            .as_ref()
            .map(|value| &value[0])
            .and_then(Value::as_i64);
        let until = until.or(value.as_ref().and_then(Value::as_i64));
        assert!(until.is_some_and(|until| until <= now), "{mark}: {value:?}");
    }
}

/// Whoever answers for a whole network is no holder of any of it. That is a
/// firewall, or somebody who pretends to be everybody: the block says so.
#[tokio::test]
async fn a_block_names_the_mac_that_answers_for_many_of_its_addresses() {
    let mut network = Network::with(&["DS1", "CORE"]).await;
    network.add("VDS1", Some(LAB)).await;
    let save = json!({"cidr": "10.10.10.0/24", "name": "Cameras"});
    let block = network.ok("ipam.prefix.save", save).await["prefix"]["id"].clone();
    let save = json!({"cidr": "10.10.20.0/24", "name": "Offices"});
    let elsewhere = network.ok("ipam.prefix.save", save).await["prefix"]["id"].clone();
    let addresses: Vec<String> = (1..=15)
        .map(|last| format!("10.10.10.{last}"))
        .chain(["10.10.30.1".into(), "10.10.30.2".into()])
        .collect();
    let table = |mac: &'static str, count: usize| -> Vec<(&str, &str, &str)> {
        let rows = addresses.iter().take(count);
        rows.map(|ip| (ip.as_str(), mac, "0")).collect()
    };
    let named = async |id: &Value| {
        let detail = network.ok("ipam.prefix.get", json!({"id": id})).await;
        detail["one_for_many"].as_array().expect("a list").clone()
    };

    // Fifteen can still be a server with many addresses.
    network
        .arp("DS1", minutes_ago(20), &table(READER, 15))
        .await;
    assert_eq!(named(&block).await, Vec::<Value>::new());

    network
        .arp("DS1", minutes_ago(10), &table(READER, 17))
        .await;
    // The same in a lab is a lab's affair.
    network.arp("VDS1", minutes_ago(9), &table(THIRD, 17)).await;
    let found = named(&block).await;
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(found[0]["who"]["mac"], READER);
    assert_eq!(found[0]["who"]["vendor"], "Intel Corporate");
    assert_eq!(
        (&found[0]["addresses"], &found[0]["here"]),
        (&json!(17), &json!(15)),
        "of the table, and of this block"
    );
    assert_eq!(found[0]["who"]["seen_by"][0]["device"], "DS1");
    assert_eq!(named(&elsewhere).await, Vec::<Value>::new());

    // A router has its own addresses in its table, all with its own MAC. It
    // answers for itself there and for nobody else.
    let own: Vec<(String, String)> = (1..=17)
        .map(|vlan| (format!("Vlan{vlan}"), format!("10.10.10.{vlan}/24")))
        .collect();
    let rows: Vec<Value> = own
        .iter()
        .map(|(name, cidr)| json!({"name": name, "mac": THIRD, "ipv4": [cidr], "admin_up": true, "oper_up": true}))
        .collect();
    network.store("CORE", Kind::Interfaces, minutes_ago(8), rows);
    let entries: Vec<(&str, &str, &str)> = own
        .iter()
        .map(|(_, cidr)| (cidr.trim_end_matches("/24"), THIRD, "-"))
        .collect();
    network.arp("CORE", minutes_ago(7), &entries).await;
    let found = named(&block).await;
    assert!(
        found.iter().all(|one| one["who"]["mac"] != THIRD),
        "{found:#?}"
    );

    // Two routers with one HSRP group number in every VLAN answer with one MAC
    // for all their gateways. Nobody has to go and look who that is.
    const GROUP: &str = "00:00:0c:07:ac:01";
    network.arp("DS1", minutes_ago(5), &table(GROUP, 17)).await;
    assert_eq!(named(&block).await, Vec::<Value>::new());
}

/// The machines of a cluster all listen to one MAC, which is that of a group.
/// A router has it by hand beside the address, and nobody else may have that.
#[tokio::test]
async fn the_address_of_a_cluster_is_in_use_and_no_conflict() {
    let network = Network::with(&["DS1", "DS2"]).await;
    let save = json!({"cidr": "10.10.10.0/29", "name": "Mail"});
    let block = network.ok("ipam.prefix.save", save).await["prefix"]["id"].clone();
    let table = [
        ("10.10.10.1", "03:bf:0a:0a:0a:01", "-"),
        ("10.10.10.2", LAPTOP, "0"),
        // A group of machines is no address of this block, nor of any.
        ("224.0.0.5", "01:00:5e:00:00:05", "-"),
    ];
    network.arp("DS1", minutes_ago(20), &table).await;
    network.arp("DS2", minutes_ago(10), &table).await;

    let next = json!({"prefix_id": block, "count": 1});
    let next = network.ok("ipam.next_address", next).await;
    assert_eq!(next["addresses"], json!(["10.10.10.3"]), "{next:#}");
    let wish = json!({"prefix_id": block, "ip": "10.10.10.1"});
    let refused = network.app.rpc("ipam.address.reserve", wish).await;
    assert_eq!(refused.expect_err("it is in use").code, "conflict");

    assert_eq!(network.conflict_count().await, 0);
    let history = json!({"address": "10.10.10.1"});
    let history = network.ok("ipam.address.history", history).await;
    assert_eq!(history["total"], 1, "{history:#}");
    assert_eq!(history["holders"][0]["shared_by"], "cluster");
    let group = network
        .ok("ipam.address.history", json!({"address": "224.0.0.5"}))
        .await;
    assert_eq!(group["total"], 0, "{group:#}");

    // Another machine on it is a conflict all the same.
    network
        .arp("DS1", minutes_ago(5), &[("10.10.10.1", READER, "0")])
        .await;
    network
        .arp(
            "DS2",
            minutes_ago(2),
            &[("10.10.10.1", "03:bf:0a:0a:0a:01", "0")],
        )
        .await;
    let conflicts = network.ok("ipam.conflicts", json!({})).await;
    let detail = conflicts[0]["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("the shared address of a cluster"),
        "{conflicts:#}"
    );
}
