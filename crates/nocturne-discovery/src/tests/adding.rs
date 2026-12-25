//! Turning finds into devices: the preview, the import, and the ignore list.

use nocturne_app::model::{Device, Transport, collections::DEVICES};
use serde_json::{Value, json};

use super::support::{self, FakeHost};
use crate::probe::SysInfo;

/// A scan whose finds cover every naming and transport case.
async fn scanned() -> (nocturne_app::testing::Lab, String, String) {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    probes
        // Names itself over SNMP, and speaks SSH.
        .host(
            "10.0.0.1",
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .snmp("public", support::ios_sysinfo("CORE1"))
                .ptr("core1.campus.example"),
        )
        // No SNMP name, but reverse DNS knows it; Telnet only.
        .host(
            "10.0.0.2",
            FakeHost::alive()
                .port(23, None)
                .ptr("old-sw.campus.example"),
        )
        // Nothing names it and nothing lets us in.
        .host("10.0.0.3", FakeHost::alive().port(443, None))
        // Names itself the same as the first one.
        .host(
            "10.0.0.4",
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .snmp("public", support::ios_sysinfo("CORE1")),
        );

    let (scan_id, job) = support::scan(
        &lab.app,
        json!({
            "targets": "10.0.0.1-10.0.0.4",
            "ports": "22,23,443",
            "snmp_credential_ids": [community],
        }),
    )
    .await
    .unwrap();
    assert_eq!(job.state, nocturne_app::jobs::JobState::Succeeded);
    (lab, scan_id, community)
}

#[tokio::test]
async fn the_preview_says_what_would_be_created_and_why_before_anything_is() {
    let (lab, scan_id, community) = scanned().await;
    let preview = lab
        .app
        .rpc(
            "discovery.preview",
            json!({"scan_id": scan_id, "all": true, "defaults": {"site": "HQ", "tags": ["found"]}}),
        )
        .await
        .unwrap();
    assert_eq!(preview["new"], 4);
    assert_eq!(preview["skipped"], 0);

    let rows = preview["rows"].as_array().unwrap();
    let row = |address: &str| {
        rows.iter()
            .find(|row| row["address"] == address)
            .unwrap_or_else(|| panic!("a row for {address}"))
    };
    assert_eq!(row("10.0.0.1")["transport"], "ssh");
    assert_eq!(row("10.0.0.1")["profile"], "test_ios");
    assert_eq!(row("10.0.0.1")["site"], "HQ");
    assert_eq!(row("10.0.0.1")["tags"], json!(["found"]));
    assert_eq!(row("10.0.0.1")["monitor_snmp"], true);
    assert_eq!(row("10.0.0.1")["snmp_credential_id"], community);

    assert_eq!(
        row("10.0.0.2")["name"],
        "old-sw",
        "the short form of the reverse-DNS name"
    );
    assert_eq!(row("10.0.0.2")["transport"], "telnet");
    assert_eq!(row("10.0.0.2")["monitor_snmp"], false);
    assert_eq!(row("10.0.0.2")["profile"], "");

    assert_eq!(row("10.0.0.3")["name"], "10.0.0.3");
    assert_eq!(row("10.0.0.3")["transport"], "none");

    for address in ["10.0.0.1", "10.0.0.4"] {
        assert_eq!(
            row(address)["name"],
            format!("CORE1 ({address})"),
            "two devices calling themselves the same thing are told apart by address"
        );
    }

    // Nothing was created by previewing.
    assert!(lab.app.store().list::<Device>(DEVICES).unwrap().is_empty());
}

#[tokio::test]
async fn adding_creates_the_devices_the_preview_promised_and_logs_in_nowhere() {
    let (lab, scan_id, community) = scanned().await;
    let mut events = support::Events::new(&lab.app);
    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({
                "scan_id": scan_id,
                "addresses": ["10.0.0.1", "10.0.0.2", "10.0.0.3"],
                "defaults": {"site": "HQ", "role": "access", "tags": ["found"]},
            }),
        )
        .await
        .unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 3);
    assert!(added["skipped"].as_array().unwrap().is_empty());

    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    let device = |address: &str| {
        devices
            .iter()
            .find(|device| device.address == address)
            .unwrap_or_else(|| panic!("a device at {address}"))
    };
    let core = device("10.0.0.1");
    assert_eq!(core.name, "CORE1");
    assert_eq!(core.profile, "test_ios");
    assert_eq!(core.transport, Transport::Ssh);
    assert_eq!(core.site, "HQ");
    assert_eq!(core.role, "access");
    assert_eq!(core.tags, ["found"]);
    assert!(core.monitor.enabled && core.monitor.icmp && core.monitor.snmp);
    assert_eq!(
        core.monitor.snmp_credential_id.as_deref(),
        Some(community.as_str())
    );
    assert_eq!(
        core.credential_id, None,
        "no login credential was asked for, so none is attached"
    );
    assert!(
        core.notes.contains("Added by discovery") && core.notes.contains("sysName"),
        "the device keeps the evidence it was created from:\n{}",
        core.notes
    );

    assert_eq!(device("10.0.0.2").transport, Transport::Telnet);
    assert!(
        !device("10.0.0.2").monitor.snmp,
        "nothing answered SNMP there, so SNMP monitoring is not switched on"
    );
    assert_eq!(device("10.0.0.3").transport, Transport::None);

    // The whole scan is still readable and now knows the devices exist.
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.1")["device_name"], "CORE1");
    assert_eq!(
        support::host_at(&hosts, "10.0.0.4")["device_id"],
        json!(null)
    );

    assert!(
        support::audits(&lab.app, "discovery.add")
            .iter()
            .any(|message| message.contains("3 device(s)")),
        "{:?}",
        support::audits(&lab.app, "discovery.add")
    );
    assert_eq!(events.of("discovery.added").len(), 1);
    assert!(
        events
            .of("devices.changed")
            .iter()
            .any(|payload| payload["change"] == "created")
    );
}

#[tokio::test]
async fn adding_everything_new_skips_what_is_already_managed_and_what_is_ignored() {
    let (lab, scan_id, _community) = scanned().await;
    lab.app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.1"], "defaults": {}}),
        )
        .await
        .unwrap();
    lab.app
        .rpc(
            "discovery.ignore",
            json!({"addresses": ["10.0.0.3"], "note": "a printer"}),
        )
        .await
        .unwrap();

    let preview = lab
        .app
        .rpc(
            "discovery.preview",
            json!({"scan_id": scan_id, "all": true}),
        )
        .await
        .unwrap();
    let addresses: Vec<&str> = preview["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["address"].as_str().unwrap())
        .collect();
    assert_eq!(
        addresses,
        ["10.0.0.2", "10.0.0.4"],
        "`add everything new` leaves out the managed and the ignored"
    );

    // Asking for them by name says why each is skipped rather than silently
    // doing nothing.
    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.1", "10.0.0.3", "10.0.0.2"]}),
        )
        .await
        .unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 1);
    let skipped = added["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2);
    assert!(
        skipped.iter().any(|row| row["address"] == "10.0.0.1"
            && row["reason"]
                .as_str()
                .unwrap()
                .contains("already in the inventory")),
        "{skipped:?}"
    );
    assert!(
        skipped.iter().any(|row| row["address"] == "10.0.0.3"
            && row["reason"].as_str().unwrap().contains("ignore list")),
        "{skipped:?}"
    );
}

#[tokio::test]
async fn the_ignore_list_is_listed_reversible_and_only_takes_addresses() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host("10.0.0.7", FakeHost::alive());

    lab.app
        .rpc(
            "discovery.ignore",
            json!({"addresses": ["10.0.0.7"], "note": "the lift controller"}),
        )
        .await
        .unwrap();
    // The same host in IPv6 spelling is the same entry.
    lab.app
        .rpc(
            "discovery.ignore",
            json!({"addresses": ["::ffff:10.0.0.7"], "note": "the lift controller"}),
        )
        .await
        .unwrap();
    let listed = lab.app.rpc("discovery.ignored", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed[0]["address"], "10.0.0.7");
    assert_eq!(listed[0]["note"], "the lift controller");
    assert!(listed[0]["at"].as_i64().unwrap() > 0);

    // A later scan offers it, but marked, so a person can see why it is dim.
    let (scan_id, _) = support::scan(&lab.app, json!({"targets": "10.0.0.7", "ports": ""}))
        .await
        .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.7")["ignored"], true);

    assert_eq!(
        lab.app
            .rpc("discovery.unignore", json!({"addresses": ["10.0.0.7"]}))
            .await
            .unwrap()["unignored"],
        json!(["10.0.0.7"])
    );
    assert!(
        lab.app
            .rpc("discovery.ignored", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
    // The find is offered again at once, without rescanning.
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.7")["ignored"], false);

    let error = lab
        .app
        .rpc("discovery.ignore", json!({"addresses": ["sw1.example"]}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid");
    assert!(
        error.message.contains("not an IP address"),
        "{}",
        error.message
    );
}

#[tokio::test]
async fn ignoring_addresses_and_giving_them_back_is_on_record_and_doing_neither_is_not() {
    let (lab, _probes) = support::lab(&[]).await;
    let on_record = |action: &str| -> Vec<Value> {
        support::audit_entries(&lab.app, action)
            .into_iter()
            .map(|(_, body)| body["addresses"].clone())
            .collect()
    };

    lab.app
        .rpc(
            "discovery.ignore",
            json!({"addresses": ["10.0.0.7", "10.0.0.8"], "note": "the lifts"}),
        )
        .await
        .unwrap();
    assert_eq!(
        on_record("discovery.ignore"),
        [json!(["10.0.0.7", "10.0.0.8"])]
    );

    // 10.0.0.9 was never ignored, so nothing of it was changed.
    for addresses in [json!(["10.0.0.7", "10.0.0.9"]), json!(["10.0.0.9"])] {
        lab.app
            .rpc("discovery.unignore", json!({"addresses": addresses}))
            .await
            .unwrap();
    }
    assert_eq!(on_record("discovery.unignore"), [json!(["10.0.0.7"])]);
}

#[tokio::test]
async fn an_address_that_is_not_part_of_the_scan_is_an_error_not_an_invention() {
    let (lab, scan_id, _community) = scanned().await;
    let error = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.9.9.9"]}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "not_found");
    assert!(error.message.contains("10.9.9.9"), "{}", error.message);

    let error = lab
        .app
        .rpc("discovery.preview", json!({"scan_id": "nope", "all": true}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "not_found");
}

#[tokio::test]
async fn the_import_may_override_the_transport_and_attach_a_login_credential() {
    let (lab, probes) = support::lab(&[]).await;
    let login = lab
        .app
        .rpc(
            "credentials.create",
            json!({"name": "campus-cli", "username": "admin", "password": "pw"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    probes.host(
        "10.0.0.8",
        FakeHost::alive().snmp(
            "public",
            SysInfo {
                sys_name: Some("sw-8".into()),
                ..SysInfo::default()
            },
        ),
    );

    let (scan_id, _) = support::scan(&lab.app, json!({"targets": "10.0.0.8", "ports": ""}))
        .await
        .unwrap();
    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({
                "scan_id": scan_id,
                "addresses": ["10.0.0.8"],
                "defaults": {"transport": "ssh", "credential_id": login},
            }),
        )
        .await
        .unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 1);

    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    assert_eq!(devices[0].transport, Transport::Ssh);
    assert_eq!(devices[0].credential_id.as_deref(), Some(login.as_str()));
    assert_eq!(
        devices[0].name, "10.0.0.8",
        "no SNMP credential was offered, so nothing named it"
    );
    assert!(
        !devices[0].monitor.snmp,
        "a CLI credential is not an SNMP credential"
    );
}

#[tokio::test]
async fn an_empty_selection_adds_nothing_and_every_new_find_must_be_asked_for() {
    let (lab, scan_id, _community) = scanned().await;

    // A caller that filtered its list down to nothing gets nothing, and is
    // told why, from the preview as from the add.
    for method in ["discovery.preview", "discovery.add"] {
        for params in [
            json!({"scan_id": scan_id}),
            json!({"scan_id": scan_id, "addresses": []}),
            json!({"scan_id": scan_id, "addresses": [], "all": false}),
        ] {
            let error = lab.app.rpc(method, params.clone()).await.unwrap_err();
            assert_eq!(error.code, "invalid", "{method} {params}");
            assert!(
                error.message.contains("`all: true`"),
                "the refusal says how to ask for everything: {}",
                error.message
            );
        }
    }
    assert!(
        lab.app.store().list::<Device>(DEVICES).unwrap().is_empty(),
        "nothing was added from an empty selection"
    );

    // Naming addresses and asking for all of them are two different requests.
    let error = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.1"], "all": true}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid");
    assert!(lab.app.store().list::<Device>(DEVICES).unwrap().is_empty());

    // Everything new is a choice made out loud.
    let preview = lab
        .app
        .rpc(
            "discovery.preview",
            json!({"scan_id": scan_id, "all": true}),
        )
        .await
        .unwrap();
    assert_eq!(preview["new"], 4);
    let added = lab
        .app
        .rpc("discovery.add", json!({"scan_id": scan_id, "all": true}))
        .await
        .unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn monitoring_off_in_the_defaults_adds_the_devices_unmonitored() {
    let (lab, scan_id, community) = scanned().await;
    let unmonitored = json!({
        "scan_id": scan_id,
        "addresses": ["10.0.0.1", "10.0.0.2"],
        "defaults": {"monitor": false},
    });

    let preview = lab
        .app
        .rpc("discovery.preview", unmonitored.clone())
        .await
        .unwrap();
    for row in preview["rows"].as_array().unwrap() {
        assert_eq!(
            row["monitor"], false,
            "the preview says monitoring will be off: {row}"
        );
    }
    let added = lab.app.rpc("discovery.add", unmonitored).await.unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 2);

    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    for device in &devices {
        assert!(
            !device.monitor.enabled,
            "`{}` joined monitored although the import said not to",
            device.name
        );
    }
    // What monitoring would use once someone switches it on is kept.
    let core = devices
        .iter()
        .find(|device| device.address == "10.0.0.1")
        .unwrap();
    assert!(core.monitor.snmp && core.monitor.icmp);
    assert_eq!(
        core.monitor.snmp_credential_id.as_deref(),
        Some(community.as_str())
    );
    assert!(
        core.notes.contains("monitor (user)"),
        "the device's notes say it was the import's choice:\n{}",
        core.notes
    );

    // Asked for, or left out, monitoring is on.
    for (address, defaults) in [
        ("10.0.0.3", json!({"monitor": true})),
        ("10.0.0.4", json!({})),
    ] {
        let preview = lab
            .app
            .rpc(
                "discovery.preview",
                json!({"scan_id": scan_id, "addresses": [address], "defaults": defaults}),
            )
            .await
            .unwrap();
        assert_eq!(preview["rows"][0]["monitor"], true, "{address}");
        lab.app
            .rpc(
                "discovery.add",
                json!({"scan_id": scan_id, "addresses": [address], "defaults": defaults}),
            )
            .await
            .unwrap();
        let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
        let device = devices
            .iter()
            .find(|device| device.address == address)
            .unwrap();
        assert!(device.monitor.enabled, "{address}");
    }
}

#[tokio::test]
async fn an_agent_found_on_another_port_is_monitored_on_that_port() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    // It answers nothing but SNMP: polled on 161 it would be reported down.
    probes.host(
        "10.0.0.7",
        FakeHost::default().snmp("public", support::ios_sysinfo("UPS-7")),
    );
    for (snmp_port, kept) in [(1161, json!(1161)), (161, json!(null))] {
        let (scan_id, _) = support::scan(
            &lab.app,
            json!({"targets": "10.0.0.7", "ports": "", "snmp_credential_ids": [community], "snmp_port": snmp_port}),
        )
        .await
        .unwrap();
        let hosts = support::hosts(&lab.app, &scan_id).await;
        let ups = support::host_at(&hosts, "10.0.0.7");
        assert_eq!(ups["snmp"]["port"], snmp_port);
        assert!(
            support::evidence_for(ups, "snmp")[0].contains(&format!("UDP port {snmp_port}")),
            "{:?}",
            support::evidence_for(ups, "snmp")
        );
        let asked = json!({"scan_id": scan_id, "addresses": ["10.0.0.7"]});
        let preview = lab
            .app
            .rpc("discovery.preview", asked.clone())
            .await
            .unwrap();
        assert_eq!(
            preview["rows"][0]["snmp_port"], kept,
            "the usual port is not spelled out: {preview:#}"
        );
        let added = lab.app.rpc("discovery.add", asked).await.unwrap();
        let id = added["created"][0].as_str().unwrap().to_string();
        let device: Device = lab.app.store().get(DEVICES, &id).unwrap().unwrap();
        assert!(device.monitor.snmp);
        assert_eq!(json!(device.monitor.snmp_port), kept);
        lab.app
            .rpc("devices.delete", json!({"ids": [id]}))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn an_ignore_request_is_carried_out_whole_or_not_at_all() {
    let (lab, _probes) = support::lab(&[]).await;
    for method in ["discovery.ignore", "discovery.unignore"] {
        let error = lab
            .app
            .rpc(
                method,
                json!({"addresses": ["10.0.0.7", "sw1.example", "10.0.0.8"]}),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "invalid", "{method}");
    }
    assert_eq!(
        lab.app.rpc("discovery.ignored", json!({})).await.unwrap(),
        json!([]),
        "nothing is ignored on the way to the entry that was refused"
    );

    // An empty list changes nothing, so nothing is put on record.
    for method in ["discovery.ignore", "discovery.unignore"] {
        lab.app.rpc(method, json!({"addresses": []})).await.unwrap();
    }
    assert_eq!(
        support::audits(&lab.app, "discovery."),
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_transport_nothing_can_be_made_of_is_refused_rather_than_turned_into_none() {
    let (lab, scan_id, _community) = scanned().await;
    for transport in ["serial", "sim", "carrier-pigeon"] {
        let error = lab
            .app
            .rpc(
                "discovery.preview",
                json!({"scan_id": scan_id, "addresses": ["10.0.0.1"], "defaults": {"transport": transport}}),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "invalid", "{transport}");
        assert!(error.message.contains(transport), "{}", error.message);
    }

    // An empty override is no override, and no evidence line claims the
    // person asked for what the find suggested.
    let preview = lab
        .app
        .rpc(
            "discovery.preview",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.2"], "defaults": {"transport": ""}}),
        )
        .await
        .unwrap();
    let row = &preview["rows"][0];
    assert_eq!(row["transport"], "telnet");
    assert!(
        !row["evidence"]
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line["source"] == "user"),
        "{row}"
    );
}

/// The name and the lines about it in a preview's row for `address`.
fn naming(preview: &Value, address: &str) -> (String, Vec<String>) {
    let row = preview["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["address"] == address)
        .unwrap_or_else(|| panic!("a row for {address}"));
    (
        row["name"].as_str().unwrap().to_string(),
        support::evidence_for(row, "suggested.name"),
    )
}

#[tokio::test]
async fn an_address_in_a_name_says_who_has_the_name_already() {
    let (lab, scan_id, _community) = scanned().await;
    let ask = json!({"scan_id": scan_id, "addresses": ["10.0.0.1", "10.0.0.4"]});

    // Two finds that both call themselves CORE1, and no such device yet: the
    // first of them is no more CORE1 than the second.
    let preview = lab.app.rpc("discovery.preview", ask.clone()).await.unwrap();
    for address in ["10.0.0.1", "10.0.0.4"] {
        let (name, why) = naming(&preview, address);
        assert_eq!(name, format!("CORE1 ({address})"));
        assert_eq!(
            why,
            [
                "snmp: the device calls itself `CORE1` (sysName)",
                "inventory: 2 of the devices being added would be named `CORE1`, so each has its address appended"
            ]
        );
    }

    // One of them alone has the name to itself.
    let alone = json!({"scan_id": scan_id, "addresses": ["10.0.0.4"]});
    let preview = lab.app.rpc("discovery.preview", alone).await.unwrap();
    let (name, why) = naming(&preview, "10.0.0.4");
    assert_eq!(name, "CORE1");
    assert_eq!(why.len(), 1, "{why:?}");

    // And once there is one.
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "core1", "address": "10.9.9.9", "transport": "none"}),
        )
        .await
        .unwrap();
    let preview = lab.app.rpc("discovery.preview", ask).await.unwrap();
    for address in ["10.0.0.1", "10.0.0.4"] {
        let (name, why) = naming(&preview, address);
        assert_eq!(name, format!("CORE1 ({address})"));
        assert_eq!(
            why.last().unwrap(),
            "inventory: a device named `CORE1` already exists, so the address was appended"
        );
    }
}

#[tokio::test]
async fn a_find_that_is_skipped_leaves_its_name_to_one_that_is_added() {
    let (lab, scan_id, _community) = scanned().await;
    lab.app
        .rpc("discovery.ignore", json!({"addresses": ["10.0.0.1"]}))
        .await
        .unwrap();
    let ask = json!({"scan_id": scan_id, "addresses": ["10.0.0.1", "10.0.0.4"]});

    let preview = lab.app.rpc("discovery.preview", ask.clone()).await.unwrap();
    assert_eq!(preview["new"], 1);
    let (name, why) = naming(&preview, "10.0.0.4");
    assert_eq!(name, "CORE1");
    assert!(
        !why.iter().any(|line| line.contains("appended")),
        "no device has the name, and none is about to: {why:?}"
    );

    let added = lab.app.rpc("discovery.add", ask).await.unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 1);
    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "CORE1");
    assert_eq!(devices[0].address, "10.0.0.4");
}

#[tokio::test]
async fn an_address_named_twice_is_added_once() {
    let (lab, scan_id, _community) = scanned().await;
    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.3", " 10.0.0.3", "10.0.0.3"]}),
        )
        .await
        .unwrap();
    assert_eq!(added["created"].as_array().unwrap().len(), 1);
    assert_eq!(added["skipped"], json!([]));
    assert_eq!(lab.app.store().list::<Device>(DEVICES).unwrap().len(), 1);
}
