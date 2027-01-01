//! A computer whose clock is wrong: an empty battery, a mistyped year.
//!
//! Who had an address is kept for 400 days and nobody can read it again, so a
//! clock that lies for a morning must cost nothing of it — and neither end a
//! conflict, nor bring one up. The clock of the application is moved here and
//! the tables are written with the times it would have given them.

mod common;

use std::sync::{Arc, Mutex};

use common::network::{DAY, HOUR, Network, minutes_ago, says_an_epoch};
use nocturne_ipam::clock::{self, MADE};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const LAPTOP: &str = "00:1b:21:00:06:01";
const READER: &str = "00:1b:21:00:0f:01";
const THIRD: &str = "00:1b:21:00:77:77";
/// A phone that makes up a MAC for every visit.
const PHONE: &str = "02:1b:21:00:88:88";
const ADDRESS: &str = "10.10.10.102";
const NEW_ONE: &str = "10.10.10.1";

/// 1 January 2000, where a computer without a battery starts.
const OLD_YEAR: i64 = 946_684_800_000;

/// Every row of who had what and of who looked when, as it is stored.
fn on_record(network: &Network) -> Vec<String> {
    let mut rows = Vec::new();
    for (table, columns) in [
        (
            "ipam_holder",
            "id, watch, ip_key, mac, first_seen, last_seen, until, absent_at",
        ),
        ("ipam_look", "id, device_id, kind, from_at, to_at, readings"),
    ] {
        let found = network.app.store().with(|conn| {
            let mut statement =
                conn.prepare(&format!("SELECT {columns} FROM {table} ORDER BY id"))?;
            let width = statement.column_count();
            let found = statement.query_map([], |row| {
                (0..width)
                    .map(|at| Ok(format!("{:?}", row.get_ref(at)?)))
                    .collect::<Result<Vec<_>, _>>()
            })?;
            found.collect::<Result<Vec<_>, _>>()
        });
        for row in found.expect("the store") {
            rows.push(format!("{table}: {}", row.join(" ")));
        }
    }
    rows
}

/// A network that has been looked at for most of a year: the laptop had the
/// address last winter, and this morning two quarrel about it.
async fn a_year_of_it(network: &Network, today: i64) {
    let save = json!({"cidr": "10.10.10.0/24", "name": "Cameras"});
    network.ok("ipam.prefix.save", save).await;
    let days = |days: i64| today - days * DAY;
    for (at, entries) in [
        (days(390), vec![(ADDRESS, LAPTOP, "0")]),
        (days(200), vec![("10.10.10.50", PHONE, "0")]),
        (days(199), vec![("10.10.10.50", LAPTOP, "0")]),
        // Came and went yesterday: too short a time ago to be forgotten.
        (days(1), vec![("10.10.10.60", PHONE, "0")]),
        (today - 140 * 60_000, vec![(ADDRESS, LAPTOP, "0")]),
        (today - 135 * 60_000, vec![(ADDRESS, READER, "0")]),
        (today - 130 * 60_000, vec![(ADDRESS, LAPTOP, "0")]),
        (today - 125 * 60_000, vec![(ADDRESS, READER, "0")]),
    ] {
        network.arp("DS1", at, &entries).await;
    }
    // Another router, read for the last time before the clock went wrong.
    network
        .arp("DS2", today - 120 * 60_000, &[("10.10.10.70", THIRD, "0")])
        .await;
}

async fn refused(network: &Network, method: &str) -> nocturne_app::AppError {
    network
        .app
        .rpc(method, json!({}))
        .await
        .expect_err("it must not do that")
}

async fn history(network: &Network, ip: &str) -> Value {
    network
        .ok("ipam.address.history", json!({"address": ip}))
        .await
}

async fn audited(network: &Network, action: &str) -> usize {
    let trail = network.ok("audit.list", json!({})).await;
    let entries = trail["entries"].as_array().expect("the audit trail");
    entries
        .iter()
        .filter(|entry| entry["source"] == action)
        .count()
}

/// A network, and how many alerts were raised and cleared in it.
async fn with_alerts(delay_ms: i64) -> (Network, impl Fn() -> (i32, i32)) {
    let (raised, cleared) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(0)));
    let (up, down) = (raised.clone(), cleared.clone());
    let network = Network::build(&["DS1", "DS2"], move |builder| {
        for (method, count) in [("alerts.raise", up), ("alerts.clear", down)] {
            builder
                .router
                .add(method, move |_: nocturne_app::App, _: Value| {
                    *count.lock().expect("no test thread panicked with it") += 1;
                    async move { Ok(json!({"id": "a1"})) }
                });
        }
    })
    .await;
    let told = move || {
        (
            *raised.lock().expect("no test thread panicked with it"),
            *cleared.lock().expect("no test thread panicked with it"),
        )
    };
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"alert_delay_ms": delay_ms}}),
        )
        .await;
    (network, told)
}

/// The battery is empty, and the computer starts in the year 2000.
#[tokio::test]
async fn a_morning_in_the_year_2000_changes_nothing_that_is_on_record() {
    let (network, told) = with_alerts(0).await;
    a_year_of_it(&network, minutes_ago(0)).await;
    let before = on_record(&network);
    let quarrel = network.ok("ipam.conflicts", json!({})).await;
    assert_eq!(
        (told(), quarrel.as_array().map(Vec::len)),
        ((1, 0), Some(1))
    );

    clock::be_wrong_by(&network.app, OLD_YEAR - minutes_ago(0));
    for hour in 1..=3 {
        // The same as before, and somebody who was never there.
        let entries = [(ADDRESS, READER, "0"), (NEW_ONE, THIRD, "0")];
        network.write_arp("DS1", OLD_YEAR - hour * HOUR, &entries);
        network.write_arp("DS2", OLD_YEAR - hour * HOUR, &[]);
        let synced = network.ok("ipam.sync", json!({})).await;
        assert_eq!(on_record(&network), before, "after sync {hour}");
        assert_eq!(synced["tables_new"], 0);
        assert_eq!(synced["addresses_aged_out"], 0);
        let detail = synced["clock"]["detail"].as_str().expect("a sentence");
        assert!(
            detail.contains("This computer's clock says")
                && detail.contains("Nothing is added to the history until it is right")
                && !says_an_epoch(detail),
            "{detail}"
        );
    }
    let now = network.ok("ipam.conflicts", json!({})).await;
    assert_eq!(now[0]["id"], quarrel[0]["id"]);
    assert_eq!((told(), now.as_array().map(Vec::len)), ((1, 0), Some(1)));
    // Who was on the other router is not in its table now, and that is no
    // reason to hand the address out.
    for taken in [NEW_ONE, "10.10.10.70"] {
        let row = network.address(taken).await["address"].clone();
        assert_eq!(row["status"], "active", "{row:#}");
        assert!(
            row["last_seen"].as_i64() > Some(MADE - 400 * DAY),
            "{row:#}"
        );
        assert!(
            row["first_seen"].as_i64() > Some(MADE - 400 * DAY),
            "{row:#}"
        );
    }
    // Since when it is there nobody knows.
    assert_eq!(history(&network, NEW_ONE).await["total"], 0);
    let asked = json!({"address": ADDRESS, "at": minutes_ago(135)});
    let asked = network.ok("ipam.address.history", asked).await;
    assert_eq!(
        asked["at"]["state"], "held",
        "yesterday is not the future because the clock says 2000: {asked:#}"
    );
    let summary = network.ok("ipam.summary", json!({})).await;
    assert_eq!(summary["clock"]["can_confirm"], false);
    assert_eq!(summary["clock"]["on_record"], minutes_ago(120));
    // Nobody can say that it is right.
    let err = refused(&network, "ipam.clock.confirm").await;
    assert!(err.message.contains("set the clock first"), "{err}");
    assert_eq!(on_record(&network), before);

    // The clock is right again. The tables of the year 2000 are still the last
    // ones, and still say nothing about when.
    clock::be_wrong_by(&network.app, 0);
    let synced = network.ok("ipam.sync", json!({})).await;
    assert_eq!(
        (&synced["clock"], &synced["tables_new"]),
        (&Value::Null, &json!(0))
    );
    assert_eq!(told(), (1, 0));
    assert_eq!(on_record(&network), before);

    network
        .arp(
            "DS1",
            minutes_ago(1),
            &[(ADDRESS, READER, "0"), (NEW_ONE, THIRD, "0")],
        )
        .await;
    let came = history(&network, NEW_ONE).await;
    assert_eq!(came["holders"][0]["first_seen"], minutes_ago(1), "{came:#}");
    let stays = |rows: &[String]| -> Vec<String> {
        rows.iter()
            .filter(|row| row.starts_with("ipam_holder"))
            .cloned()
            .collect()
    };
    let (kept, now) = (stays(&before), stays(&on_record(&network)));
    assert_eq!(now[..kept.len()], kept[..], "and one more");
    assert_eq!(now.len(), kept.len() + 1);
    assert_eq!(
        network.ok("ipam.summary", json!({})).await["clock"],
        Value::Null
    );
}

/// A conflict is told when it has lasted a moment. By a clock that went to the
/// year 2000 and came back it would have lasted for decades.
#[tokio::test]
async fn an_alert_that_waits_is_not_hurried_by_a_wrong_clock() {
    let (network, told) = with_alerts(120_000).await;
    a_year_of_it(&network, minutes_ago(0)).await;
    for wrong_by in [OLD_YEAR - minutes_ago(0), 0] {
        clock::be_wrong_by(&network.app, wrong_by);
        network.ok("ipam.sync", json!({})).await;
        assert_eq!(told(), (0, 0));
    }
    clock::be_wrong_by(&network.app, 121_000);
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(told(), (1, 0), "and then it is told");
}

/// A correction over the network, or a time zone that was set wrong.
#[tokio::test]
async fn an_hour_back_changes_nothing_and_says_nothing() {
    let network = Network::with(&["DS1", "DS2"]).await;
    a_year_of_it(&network, minutes_ago(0)).await;
    network
        .arp("DS1", minutes_ago(1), &[(ADDRESS, READER, "0")])
        .await;
    let before = on_record(&network);
    clock::be_wrong_by(&network.app, -HOUR);
    for minute in [59, 30, 5] {
        network.write_arp("DS1", minutes_ago(minute), &[(ADDRESS, READER, "0")]);
        let synced = network.ok("ipam.sync", json!({})).await;
        assert_eq!(synced["clock"], Value::Null, "{synced:#}");
        assert_eq!(on_record(&network), before);
    }
    clock::be_wrong_by(&network.app, 0);
    network
        .arp("DS1", minutes_ago(0), &[(ADDRESS, READER, "0")])
        .await;
    let current = &history(&network, ADDRESS).await["holders"][0];
    assert_eq!(
        (&current["mac"], &current["last_seen"]),
        (&json!(READER), &json!(minutes_ago(0)))
    );
}

/// A router is read for the first time by a clock that is a month behind. It
/// was not there a month ago.
#[tokio::test]
async fn the_first_table_of_a_router_read_by_a_wrong_clock_opens_no_stay() {
    let today = minutes_ago(0) + 400 * DAY;
    let mut network = Network::with(&["DS1", "DS2"]).await;
    clock::be_wrong_by(&network.app, 400 * DAY);
    a_year_of_it(&network, today).await;
    network.add("DS3", None).await;
    clock::be_wrong_by(&network.app, 370 * DAY);
    let month = today - 30 * DAY;
    network
        .arp("DS3", month, &[("10.10.10.90", THIRD, "0")])
        .await;

    clock::be_wrong_by(&network.app, 400 * DAY + HOUR);
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(history(&network, "10.10.10.90").await["total"], 0);
    // Nor when the next table comes, and this one is the one before it.
    network.arp("DS3", today + HOUR, &[]).await;
    assert_eq!(history(&network, "10.10.10.90").await["total"], 0);
    let other = network
        .ok("ipam.address.history", json!({"address": ADDRESS}))
        .await;
    assert_eq!(other["holders"][0]["mac"], READER, "{other:#}");
}

/// Somebody typed the wrong year. For a day everything on record is a year
/// old, and it is not.
#[tokio::test]
async fn a_year_ahead_deletes_nothing_and_is_moved_back_when_somebody_says_so() {
    let network = Network::with(&["DS1", "DS2"]).await;
    a_year_of_it(&network, minutes_ago(0)).await;
    // A record in no block, and somebody who does not want to hear of it for
    // three days.
    let outside = json!({"ip": "172.16.5.5", "hostname": "old-printer"});
    network.ok("ipam.address.save", outside).await;
    let put_aside = json!({"id": "ipam:outside::172.16.5.5", "days": 3});
    network.ok("ipam.conflict.dismiss", put_aside.clone()).await;
    let before = on_record(&network);

    let year = 365 * DAY;
    clock::be_wrong_by(&network.app, year);
    network
        .arp("DS1", minutes_ago(60) + year, &[(ADDRESS, THIRD, "0")])
        .await;
    network
        .arp("DS1", minutes_ago(50) + year, &[(ADDRESS, READER, "0")])
        .await;
    let ahead = on_record(&network);
    let ids = |rows: &[String]| -> Vec<String> {
        rows.iter()
            .filter_map(|row| row.split("Integer(").nth(1))
            .map(str::to_string)
            .collect()
    };
    assert!(
        before
            .iter()
            .filter(|row| row.starts_with("ipam_holder"))
            .all(|row| ids(&ahead).contains(&ids(std::slice::from_ref(row))[0])),
        "nobody is struck off because the year is another one"
    );
    let quiet = network.address("10.10.10.70").await["address"].clone();
    assert_eq!(quiet["status"], "active", "{quiet:#}");
    let summary = network.ok("ipam.summary", json!({})).await;
    assert_eq!(summary["conflicts_dismissed"], 1, "{summary:#}");
    // Put aside once more, from a day that is not here yet.
    network.ok("ipam.conflict.dismiss", put_aside).await;

    // The clock is right, and nobody has said so.
    clock::be_wrong_by(&network.app, 0);
    network
        .arp("DS1", minutes_ago(3), &[(ADDRESS, LAPTOP, "0")])
        .await;
    assert_eq!(on_record(&network), ahead, "nothing moves by itself");
    let summary = network.ok("ipam.summary", json!({})).await;
    assert_eq!(summary["clock"]["can_confirm"], true, "{summary:#}");

    let moved = network.ok("ipam.clock.confirm", json!({})).await;
    assert!(
        moved["by_ms"].as_i64() > Some(year - 2 * HOUR) && moved["holders"].as_u64() > Some(1),
        "{moved:#}"
    );
    assert_eq!(audited(&network, "ipam.clock.confirm").await, 1);
    let summary = network.ok("ipam.summary", json!({})).await;
    assert_eq!(summary["clock"], Value::Null);
    assert_eq!(summary["clock_moved"], moved);
    let of_it = history(&network, ADDRESS).await;
    let told: Vec<(&str, i64, i64, bool)> = of_it["holders"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|one| {
            (
                one["mac"].as_str().unwrap_or_default(),
                one["first_seen"].as_i64().unwrap_or_default(),
                one["last_seen"].as_i64().unwrap_or_default(),
                one["current"].as_bool().unwrap_or_default(),
            )
        })
        .collect();
    // The laptop's table, read since the clock is right, counts now.
    assert_eq!((told[0].0, told[0].3), (LAPTOP, true), "{of_it:#}");
    assert!(
        told.iter()
            .all(|(_, first, last, _)| *first <= minutes_ago(0) && *last <= minutes_ago(0)),
        "{of_it:#}"
    );
    let third = told
        .iter()
        .find(|one| one.0 == THIRD)
        .expect("who came in that year");
    assert!(
        third.1 >= minutes_ago(125) && third.1 < minutes_ago(3),
        "{of_it:#}"
    );
    let aside = network
        .ok("ipam.conflicts", json!({"include_dismissed": true}))
        .await;
    let until = aside
        .as_array()
        .expect("a list")
        .iter()
        .find_map(|one| one["dismissed"]["until"].as_i64())
        .expect("still put aside");
    assert!(
        until <= minutes_ago(-1) + 3 * DAY,
        "for three days and not for a year"
    );

    // There is nothing more to say.
    let err = refused(&network, "ipam.clock.confirm").await;
    assert_eq!(err.code, "conflict");
}

/// No router has been read since the clock was put right: the tables still
/// carry the times of that year, and nobody was seen in a year from now.
#[tokio::test]
async fn nobody_was_seen_in_the_future_although_the_last_table_says_so() {
    let network = Network::with(&["DS1", "DS2"]).await;
    a_year_of_it(&network, minutes_ago(0)).await;
    let year = 365 * DAY;
    clock::be_wrong_by(&network.app, year);
    for (router, mac) in [("DS1", LAPTOP), ("DS2", READER)] {
        let entries = [(ADDRESS, mac, "0"), (NEW_ONE, THIRD, "0")];
        network.arp(router, minutes_ago(50) + year, &entries).await;
    }
    clock::be_wrong_by(&network.app, 0);
    network.ok("ipam.clock.confirm", json!({})).await;
    // The test itself takes a moment.
    let soon = minutes_ago(-2);
    let mut rows = Vec::new();
    for _ in 0..2 {
        network.ok("ipam.sync", json!({})).await;
        let row = network.address(NEW_ONE).await["address"].clone();
        let seen = row["last_seen"].as_i64().expect("a time");
        assert!((minutes_ago(125)..=soon).contains(&seen), "{row:#}");
        let conflicts = network.ok("ipam.conflicts", json!({})).await;
        let sides = conflicts[0]["involved"].as_array().expect("two holders");
        for side in sides {
            let read = side["collected_at"].as_i64();
            let seen = side["holder"]["last_seen"].as_i64();
            assert!(read <= Some(soon) && seen <= Some(soon), "{side:#}");
        }
        rows.push((row, conflicts));
    }
    assert_eq!(rows[0], rows[1], "and another sync does not move it on");
}

/// It was not right: it was a month behind, and every time it called wrong
/// was true.
#[tokio::test]
async fn what_was_confirmed_by_mistake_is_taken_back_to_the_letter() {
    let today = minutes_ago(0) + 400 * DAY;
    let mut network = Network::with(&["DS1", "DS2"]).await;
    network.add("VDS1", Some("x3yf9q")).await;
    clock::be_wrong_by(&network.app, 400 * DAY);
    a_year_of_it(&network, today).await;
    network
        .arp("VDS1", today - HOUR, &[(ADDRESS, LAPTOP, "0")])
        .await;
    let before = on_record(&network);

    clock::be_wrong_by(&network.app, 370 * DAY);
    let month = today - 30 * DAY;
    network.ok("ipam.sync", json!({})).await;
    network.ok("ipam.clock.confirm", json!({})).await;
    assert_ne!(on_record(&network), before);
    // Read on by the clock that is wrong.
    clock::be_wrong_by(&network.app, 370 * DAY + 120_000);
    network
        .arp("DS1", month + 60_000, &[("10.10.10.91", THIRD, "0")])
        .await;
    network.arp("DS2", month + 60_000, &[]).await;
    assert_eq!(history(&network, "10.10.10.91").await["total"], 1);

    network.ok("ipam.clock.undo", json!({})).await;
    assert_eq!(on_record(&network), before, "to the letter");
    assert_eq!(audited(&network, "ipam.clock.undo").await, 1);
    let summary = network.ok("ipam.summary", json!({})).await;
    assert_eq!(summary["clock_moved"], Value::Null);
    assert_eq!(summary["clock"]["can_confirm"], true, "as it was before");
    let err = refused(&network, "ipam.clock.undo").await;
    assert_eq!(err.code, "not_found");

    // The clock is put right, and it goes on where it was.
    clock::be_wrong_by(&network.app, 400 * DAY + HOUR);
    network
        .arp("DS1", today + HOUR, &[(ADDRESS, READER, "0")])
        .await;
    let current = &history(&network, ADDRESS).await["holders"][0];
    assert_eq!(
        (&current["mac"], &current["current"], &current["last_seen"]),
        (&json!(READER), &json!(true), &json!(today + HOUR))
    );
    assert_eq!(history(&network, "10.10.10.91").await["total"], 0);
}

/// What was moved can be taken back for a week of a clock that runs on. A
/// clock that is put right meanwhile, by a month, does not use that week up.
#[tokio::test]
async fn it_can_be_taken_back_for_a_week_and_a_lab_that_went_stays_gone() {
    let today = minutes_ago(0) + 400 * DAY;
    let mut network = Network::with(&["DS1", "DS2", "DS3"]).await;
    network.add("VDS1", Some("x3yf9q")).await;
    clock::be_wrong_by(&network.app, 400 * DAY);
    a_year_of_it(&network, today).await;
    network
        .arp("VDS1", today - HOUR, &[("10.9.9.9", LAPTOP, "0")])
        .await;
    clock::be_wrong_by(&network.app, 370 * DAY);
    network.ok("ipam.clock.confirm", json!({})).await;

    // Two routers are read by the clock that is wrong, one for the first time.
    clock::be_wrong_by(&network.app, 370 * DAY + 120_000);
    let month = today - 30 * DAY;
    for (router, address) in [("DS1", NEW_ONE), ("DS3", "10.10.10.90")] {
        network
            .arp(router, month + 60_000, &[(address, THIRD, "0")])
            .await;
    }
    // The lab is deleted, and DS2 leaves the inventory.
    network
        .ok(
            "devices.delete",
            json!({"ids": [network.id("DS2"), network.id("VDS1")]}),
        )
        .await;
    let kept_of_the_lab = || {
        network.app.store().with(|conn| {
            conn.query_row(
                "SELECT (SELECT COUNT(*) FROM ipam_look_undo WHERE scope = ?1)
                      + (SELECT COUNT(*) FROM ipam_observation_undo WHERE scope = ?1)",
                ["lab:x3yf9q"],
                |row| row.get::<_, i64>(0),
            )
        })
    };
    assert!(kept_of_the_lab().expect("the store") > 0);
    nocturne_ipam::labs::forget(&network.app, "x3yf9q").expect("the store");
    assert_eq!(kept_of_the_lab().expect("the store"), 0);
    let moved = async || network.ok("ipam.summary", json!({})).await["clock_moved"].clone();
    clock::be_wrong_by(&network.app, 400 * DAY + HOUR);
    network.ok("ipam.sync", json!({})).await;
    assert_ne!(
        moved().await,
        Value::Null,
        "a month by the clock, and an hour"
    );

    network.ok("ipam.clock.undo", json!({})).await;
    let lab = json!({"address": "10.9.9.9", "scope": "lab:x3yf9q"});
    let lab = network.ok("ipam.address.history", lab).await;
    assert_eq!(lab["total"], 0, "{lab:#}");
    let of_nobody = network.app.store().with(|conn| {
        conn.query_row(
            "SELECT COUNT(*) FROM ipam_holder WHERE watch NOT IN (SELECT id FROM ipam_watch)",
            [],
            |row| row.get::<_, i64>(0),
        )
    });
    assert_eq!(of_nobody.expect("the store"), 0, "nor is it kept unseen");
    let gone = history(&network, "10.10.10.70").await;
    assert_eq!(gone["holders"][0]["current"], false, "{gone:#}");
    for address in [NEW_ONE, "10.10.10.90"] {
        assert_eq!(history(&network, address).await["total"], 0, "{address}");
        let row = network.address(address).await["address"].clone();
        assert_eq!(row["status"], "active", "{row:#}");
        assert!(row["last_seen"].as_i64() >= Some(today - DAY), "{row:#}");
    }

    clock::be_wrong_by(&network.app, 370 * DAY);
    network.ok("ipam.clock.confirm", json!({})).await;
    for (day, left) in [(4, true), (8, false)] {
        clock::be_wrong_by(&network.app, (370 + day) * DAY);
        network.ok("ipam.sync", json!({})).await;
        assert_eq!(moved().await != Value::Null, left, "after {day} days");
    }
    let err = refused(&network, "ipam.clock.undo").await;
    assert_eq!(err.code, "not_found");
}

/// Have every statement of one kind fail, as if the power went at that moment.
fn power_cut(network: &Network, on: &str) -> impl Fn() {
    let store = network.app.store().clone();
    store
        .with(|conn| {
            conn.execute_batch(&format!(
                "CREATE TRIGGER power_cut BEFORE {on} BEGIN SELECT RAISE(ABORT, 'power'); END"
            ))
        })
        .expect("a trigger");
    move || {
        store
            .with(|conn| conn.execute_batch("DROP TRIGGER power_cut"))
            .expect("the power is back");
    }
}

/// The times are moved in several steps. Whatever step the power goes at,
/// there is a way back, and it can be walked twice.
#[tokio::test]
async fn a_power_cut_while_the_times_are_moved_leaves_a_way_back() {
    let today = minutes_ago(0) + 400 * DAY;
    let network = Network::with(&["DS1", "DS2"]).await;
    clock::be_wrong_by(&network.app, 400 * DAY);
    a_year_of_it(&network, today).await;
    let before = on_record(&network);
    clock::be_wrong_by(&network.app, 370 * DAY);
    network.ok("ipam.sync", json!({})).await;

    // The times are moved, and nobody has noted yet that all of them are.
    let last_step = "UPDATE ON kv WHEN NEW.key = 'ipam.clock.moved'";
    let back = power_cut(&network, last_step);
    refused(&network, "ipam.clock.confirm").await;
    back();
    assert_ne!(on_record(&network), before, "they were moved");
    let summary = network.ok("ipam.summary", json!({})).await;
    assert!(summary["clock_moved"].is_object(), "{summary}");
    network.ok("ipam.clock.undo", json!({})).await;
    assert_eq!(on_record(&network), before, "to the letter");

    // Confirmed again after the cut instead: the way back is the whole one.
    let back = power_cut(&network, last_step);
    refused(&network, "ipam.clock.confirm").await;
    back();
    network.ok("ipam.clock.confirm", json!({})).await;
    assert_ne!(on_record(&network), before);

    // And the way back is cut as well, at its last step.
    let back = power_cut(&network, "DELETE ON kv WHEN OLD.key = 'ipam.clock.moved'");
    refused(&network, "ipam.clock.undo").await;
    back();
    network.ok("ipam.clock.undo", json!({})).await;
    assert_eq!(
        on_record(&network),
        before,
        "walked twice, and nothing lost"
    );
}
