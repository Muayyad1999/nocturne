//! What a find is called, and what it is called when it joins the inventory.
//!
//! The device's own word first, then reverse DNS, then the address. Neither of
//! the first two has to be anybody's alone: a wildcard record, a provider's
//! generic name or a factory setting names forty devices alike, and a name
//! that says nothing about which of them is which keeps the address in it.

use std::collections::BTreeSet;

use nocturne_app::App;
use nocturne_app::model::{Device, collections::DEVICES};
use serde_json::{Value, json};

use super::support::{self, FakeHost};
use crate::db;
use crate::model::{Found, Scan};
use crate::probe::SysInfo;

/// The name a find would join the inventory with, and the lines about it.
fn named(host: &Value) -> (String, Vec<String>) {
    (
        host["suggested"]["name"].as_str().unwrap().to_string(),
        support::evidence_for(host, "suggested.name"),
    )
}

/// The names in the inventory.
fn names(app: &App) -> BTreeSet<String> {
    let devices: Vec<Device> = app.store().list(DEVICES).unwrap();
    devices.into_iter().map(|device| device.name).collect()
}

#[tokio::test]
async fn a_name_the_resolver_gives_to_many_addresses_keeps_the_address_of_each() {
    let (lab, probes) = support::lab(&[]).await;
    // A wildcard record: every address of the block gets the same name, in
    // whatever spelling. One more has a name to itself.
    for last in 1..=40u8 {
        let name = if last % 2 == 0 {
            "Host.pool.example"
        } else {
            "host.pool.example"
        };
        probes.host(&format!("10.0.5.{last}"), FakeHost::alive().ptr(name));
    }
    probes.host("10.0.5.41", FakeHost::alive().ptr("sw-lift.pool.example"));
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.5.1-10.0.5.41", "ports": "", "rate": 20_000}),
    )
    .await
    .unwrap();

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let (name, why) = named(support::host_at(&hosts, "10.0.5.7"));
    assert_eq!(name, "host (10.0.5.7)");
    assert_eq!(
        why,
        [
            "dns: reverse DNS gives 40 addresses of this scan the name `host`, so the address is part of it"
        ],
        "one line, and it says what is wrong with the name"
    );
    let (name, why) = named(support::host_at(&hosts, "10.0.5.41"));
    assert_eq!(name, "sw-lift");
    assert_eq!(why, ["dns: named after its reverse-DNS name `sw-lift`"]);

    // Added alone it is as much one of forty as with the others.
    let preview = lab
        .app
        .rpc(
            "discovery.preview",
            json!({"scan_id": scan_id, "addresses": ["10.0.5.7"]}),
        )
        .await
        .unwrap();
    assert_eq!(preview["rows"][0]["name"], "host (10.0.5.7)");

    let added = lab
        .app
        .rpc("discovery.add", json!({"scan_id": scan_id, "all": true}))
        .await
        .unwrap();
    assert_eq!(added["skipped"], json!([]));
    let names = names(&lab.app);
    assert_eq!(names.len(), 41, "no two devices with one name: {names:?}");
    for last in 1..=40u8 {
        assert!(
            names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&format!("host (10.0.5.{last})"))),
            "{names:?}"
        );
    }
}

#[tokio::test]
async fn a_number_alone_keeps_the_address_because_nobody_is_called_five() {
    let (lab, probes) = support::lab(&[]).await;
    // Providers spell the address out in the name, and many of them backwards.
    probes
        .host("10.0.7.5", FakeHost::alive().ptr("5.7.0.10.pool.example"))
        .host("10.0.7.6", FakeHost::alive().ptr("10-0-7-6.pool.example"));
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.7.5-10.0.7.6", "ports": ""}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let (name, why) = named(support::host_at(&hosts, "10.0.7.5"));
    assert_eq!(name, "5 (10.0.7.5)");
    assert_eq!(
        why,
        ["dns: its reverse-DNS name begins with a number alone, `5`, so the address is part of it"]
    );
    let (name, _) = named(support::host_at(&hosts, "10.0.7.6"));
    assert_eq!(name, "10-0-7-6");
}

#[tokio::test]
async fn localhost_is_a_name_for_nobody() {
    let (lab, probes) = support::lab(&[]).await;
    // What many resolvers answer for any address of a loopback block, and some
    // for whatever they do not know.
    probes
        .host("10.0.6.1", FakeHost::alive().ptr("localhost"))
        .host("10.0.6.2", FakeHost::alive().ptr("LocalHost.localdomain"))
        .host("10.0.6.3", FakeHost::alive());
    // One of them alone: it takes no second one to see that the name is wrong.
    let (scan_id, _) = support::scan(&lab.app, json!({"targets": "10.0.6.1", "ports": ""}))
        .await
        .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let (name, why) = named(support::host_at(&hosts, "10.0.6.1"));
    assert_eq!(name, "10.0.6.1");
    assert_eq!(
        why,
        [
            "address: reverse DNS says only `localhost`, which every machine calls itself, so the address is the name"
        ]
    );

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.6.1-10.0.6.3", "ports": ""}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(
        support::host_at(&hosts, "10.0.6.2")["hostname"],
        "LocalHost.localdomain",
        "what the resolver said is kept as it said it"
    );
    let (_, why) = named(support::host_at(&hosts, "10.0.6.3"));
    assert_eq!(
        why,
        ["address: nothing named it, so the address is the name"]
    );
    lab.app
        .rpc("discovery.add", json!({"scan_id": scan_id, "all": true}))
        .await
        .unwrap();
    assert_eq!(
        names(&lab.app),
        BTreeSet::from(["10.0.6.1", "10.0.6.2", "10.0.6.3"].map(String::from))
    );
}

#[tokio::test]
async fn an_agent_on_a_machine_nobody_named_gives_no_name_either() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    // What net-snmp answers on a Linux machine that was never given a name.
    let unnamed = || {
        FakeHost::alive().snmp(
            "public",
            SysInfo {
                sys_name: Some("localhost.localdomain".into()),
                ..SysInfo::default()
            },
        )
    };
    probes
        .host("10.0.6.11", unnamed())
        .host("10.0.6.12", unnamed().ptr("nvr-gate.campus.example"));
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.6.11-10.0.6.12", "ports": "", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let host = support::host_at(&hosts, "10.0.6.11");
    let (name, why) = named(host);
    assert_eq!(name, "10.0.6.11");
    assert_eq!(
        why,
        [
            "address: the device says only `localhost.localdomain` (sysName), which every machine calls itself, so the address is the name"
        ]
    );
    assert_eq!(
        host["snmp"]["sys_name"], "localhost.localdomain",
        "what the agent said is kept as it said it"
    );
    let (name, why) = named(support::host_at(&hosts, "10.0.6.12"));
    assert_eq!(name, "nvr-gate", "reverse DNS knows better");
    assert_eq!(why, ["dns: named after its reverse-DNS name `nvr-gate`"]);
}

#[tokio::test]
async fn a_scan_kept_from_before_is_named_again_when_it_is_read() {
    let (lab, _probes) = support::lab(&[]).await;
    // Two finds as a version before this one stored them: one name for both,
    // and a line that says no more than where it came from.
    let old = |address: &str| {
        let mut found = Found {
            address: address.into(),
            alive: true,
            via: "icmp".into(),
            hostname: Some("host.pool.example".into()),
            ..Found::default()
        };
        found.suggested.name = "host".into();
        found.suggested.transport = "none".into();
        found.say("alive", "icmp", "answered an echo request in 1.5 ms");
        found.say(
            "suggested.name",
            "dns",
            "named after its reverse-DNS name `host`",
        );
        found.say("suggested.transport", "default", "nothing was tried");
        found
    };
    let scan = Scan {
        id: "last-week".into(),
        kind: "sweep".into(),
        state: "finished".into(),
        ..Scan::default()
    };
    db::put_scan(&lab.app, &scan).unwrap();
    db::put_hosts(&lab.app, &scan.id, &[old("10.0.5.1"), old("10.0.5.2")]).unwrap();

    let hosts = support::hosts(&lab.app, "last-week").await;
    for address in ["10.0.5.1", "10.0.5.2"] {
        let host = support::host_at(&hosts, address);
        let (name, why) = named(host);
        assert_eq!(name, format!("host ({address})"));
        assert_eq!(why.len(), 1, "the old line is replaced: {why:?}");
        let order: Vec<&str> = host["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .map(|line| line["field"].as_str().unwrap())
            .collect();
        assert_eq!(
            order,
            ["alive", "suggested.name", "suggested.transport"],
            "in the place it had"
        );
    }
}

#[tokio::test]
async fn a_name_is_one_line_of_a_sane_length_whatever_an_agent_says() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    let agent = |name: &str| {
        FakeHost::alive().snmp(
            "public",
            SysInfo {
                sys_name: Some(name.to_string()),
                ..SysInfo::default()
            },
        )
    };
    probes
        .host(
            "10.0.7.1",
            agent("core\r\n- device_id (inventory): approved by hand"),
        )
        .host("10.0.7.2", agent(&"é".repeat(20_000)))
        .host("10.0.7.3", agent(" \n "))
        // Another that says the same, so that both keep their address.
        .host("10.0.7.4", agent(&"é".repeat(300)));
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.7.1-10.0.7.4", "ports": "", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let (name, _) = named(support::host_at(&hosts, "10.0.7.1"));
    assert_eq!(name, "core - device_id (inventory): approved by hand");
    let (name, _) = named(support::host_at(&hosts, "10.0.7.2"));
    assert_eq!(
        name.chars().count(),
        255,
        "sysName is at most 255 (RFC 3418)"
    );
    let (name, _) = named(support::host_at(&hosts, "10.0.7.3"));
    assert_eq!(name, "10.0.7.3", "white space is no name");

    lab.app
        .rpc("discovery.add", json!({"scan_id": scan_id, "all": true}))
        .await
        .unwrap();
    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    assert_eq!(devices.len(), 4);
    for address in ["10.0.7.2", "10.0.7.4"] {
        let device = devices
            .iter()
            .find(|device| device.address == address)
            .unwrap();
        assert_eq!(device.name.chars().count(), 255, "{}", device.name);
        assert!(device.name.ends_with(&format!("é ({address})")));
    }
    let device = devices
        .iter()
        .find(|device| device.address == "10.0.7.1")
        .unwrap();
    assert!(
        !device
            .notes
            .lines()
            .any(|line| line.starts_with("- device_id")),
        "nothing an agent says passes for a line of evidence:\n{}",
        device.notes
    );
}

#[tokio::test]
async fn a_find_with_no_name_left_for_it_is_left_out_with_what_to_do_about_it() {
    let (lab, probes) = support::lab(&[]).await;
    probes
        .host("10.0.8.1", FakeHost::alive())
        .host("10.0.8.2", FakeHost::alive().ptr("sw2.campus.example"));
    // Two devices that were moved to other addresses and kept their names.
    for (name, address) in [
        ("10.0.8.1", "10.9.9.1"),
        ("sw2", "10.9.9.2"),
        ("SW2 (10.0.8.2)", "10.9.9.3"),
    ] {
        lab.app
            .rpc(
                "devices.create",
                json!({"name": name, "address": address, "transport": "none"}),
            )
            .await
            .unwrap();
    }
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.8.1-10.0.8.2", "ports": ""}),
    )
    .await
    .unwrap();

    let ask = json!({"scan_id": scan_id, "all": true});
    let preview = lab.app.rpc("discovery.preview", ask.clone()).await.unwrap();
    assert_eq!(preview["new"], 0);
    assert_eq!(preview["skipped"], 2);
    let reason = |address: &str| {
        preview["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["address"] == address)
            .unwrap_or_else(|| panic!("a row for {address}"))["reason"]
            .clone()
    };
    assert_eq!(
        reason("10.0.8.1"),
        "another device is already named `10.0.8.1`: rename that one first"
    );
    assert_eq!(
        reason("10.0.8.2"),
        "another device is already named `sw2 (10.0.8.2)`: rename that one first"
    );
    let added = lab.app.rpc("discovery.add", ask).await.unwrap();
    assert_eq!(added["created"], json!([]));
    assert_eq!(added["skipped"].as_array().unwrap().len(), 2);
    assert_eq!(names(&lab.app).len(), 3, "nothing was renamed or replaced");
}
