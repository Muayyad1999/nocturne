//! Discovery from what is already known: neighbour tables, ARP caches and
//! routing tables of devices already in the inventory.
//!
//! Two worlds, kept apart. On the real network the fakes are three switches
//! whose CDP tables point at each other and whose management addresses
//! Nocturne does not know yet; the seeds are served over SSH on loopback, so
//! reading a table is a real CLI session, and the candidates are probed
//! through the test's probe layer. Inside a lab the same fakes are lab
//! devices, reached through the simulator, and what their tables name exists
//! only inside the lab: nothing is ever sent to it.

use nocturne_app::jobs::JobState;
use nocturne_app::model::{Device, Transport, collections::DEVICES};
use nocturne_app::testing::{FakeDevice, FakeNeighbor, Lab};
use nocturne_app::{App, AppBuilder, AppError, collect};
use nocturne_drivers::model::Kind;
use nocturne_transport::serve::ServerHandle;
use serde_json::{Value, json};

use super::support::{self, FakeHost, FakeProbes};
use crate::db;
use crate::identify::Consoles;
use crate::model::{Found, Scan, ToldBy};
use std::sync::Arc;

/// SW1 knows SW2, SW2 knows SW1 and SW3, SW3 knows SW2 — a chain, with a
/// loop back along it, which is what a real campus looks like. Only SW1 is
/// managed, on the real network, and by an address none of the tables
/// mention.
struct Chain {
    lab: Lab,
    probes: Arc<FakeProbes>,
    community: String,
    sw1: String,
    fakes: Vec<FakeDevice>,
    servers: Vec<ServerHandle>,
}

async fn chain() -> Chain {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    let fakes: Vec<FakeDevice> = ["SW1", "SW2", "SW3"]
        .into_iter()
        .map(FakeDevice::new)
        .collect();

    neighbours(
        &fakes[0],
        &[(
            "GigabitEthernet0/1",
            "SW2.campus.example",
            "10.0.0.2",
            "Router Switch IGMP",
        )],
    );
    neighbours(
        &fakes[1],
        &[
            (
                "GigabitEthernet0/1",
                "SW1.campus.example",
                "10.0.0.1",
                "Switch IGMP",
            ),
            (
                "GigabitEthernet0/2",
                "SW3.campus.example",
                "10.0.0.3",
                "Switch IGMP",
            ),
        ],
    );
    neighbours(
        &fakes[2],
        &[(
            "GigabitEthernet0/1",
            "SW2.campus.example",
            "10.0.0.2",
            "Switch IGMP",
        )],
    );

    let (sw1, server) = support::on_the_network(&lab, &fakes[0], "HQ").await;
    probes
        .host(
            "10.0.0.2",
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .snmp("public", support::ios_sysinfo("SW2")),
        )
        .host(
            "10.0.0.3",
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .snmp("public", support::ios_sysinfo("SW3")),
        );
    Chain {
        lab,
        probes,
        community,
        sw1,
        fakes,
        servers: vec![server],
    }
}

fn neighbours(fake: &FakeDevice, entries: &[(&str, &str, &str, &str)]) {
    fake.with(|state| {
        state.neighbors.clear();
        for (local, device, address, _capabilities) in entries {
            state.neighbors.push(FakeNeighbor {
                local_interface: (*local).to_string(),
                device: (*device).to_string(),
                remote_interface: "GigabitEthernet1/0/1".to_string(),
                address: (*address).to_string(),
                platform: "cisco WS-C3850-24T".to_string(),
            });
        }
        // The core's fake renders `Capabilities: Switch IGMP` itself; the
        // test profile parses whatever is between the commas, so a device
        // with a different capability line needs its own canned output.
        let rendered = state.cdp_neighbors_detail();
        let patched = entries.iter().fold(rendered, |text, (_, device, _, caps)| {
            replace_capabilities(&text, device, caps)
        });
        state
            .outputs
            .insert("show cdp neighbors detail".to_string(), patched);
    });
}

/// Put the test's capability string into the fake's rendered CDP output.
fn replace_capabilities(text: &str, device: &str, capabilities: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with("Device ID: ") {
            inside = line.trim_end() == format!("Device ID: {device}");
        }
        if inside && line.contains("Capabilities:") {
            let platform = line.split(",  Capabilities:").next().unwrap_or_default();
            out.push_str(&format!("{platform},  Capabilities: {capabilities} \n"));
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The scan's own record, as the list of scans shows it.
async fn scan_record(lab: &Lab, scan_id: &str) -> Value {
    let read = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .expect("the scan can be read");
    read["scan"].clone()
}

/// What a device says to a command it does not have, or does not let us use.
const REFUSED: &str = "% Invalid input detected at '^' marker.\n";

/// Give a fake device an ARP cache of `count` hosts, 10.0.4.1 onwards, and no
/// neighbours: what a switch in front of a floor of machines knows.
fn arp_table(fake: &FakeDevice, count: usize) {
    let mut table =
        String::from("Protocol  Address          Age (min)  Hardware Addr   Type   Interface\n");
    for index in 0..count {
        let address = std::net::Ipv4Addr::from(u32::from_be_bytes([10, 0, 4, 1]) + index as u32);
        table.push_str(&format!(
            "Internet  {address:<16}  4   001b.21aa.{index:04x}  ARPA   Vlan10\n"
        ));
    }
    fake.with(|state| {
        state.neighbors.clear();
        state.outputs.insert(
            "show cdp neighbors detail".to_string(),
            "Total cdp entries displayed : 0\n".to_string(),
        );
        state.outputs.insert("show ip arp".to_string(), table);
    });
}

async fn crawl(lab: &Lab, params: Value) -> (String, nocturne_app::jobs::Job) {
    let started = lab.app.rpc("discovery.crawl", params).await.unwrap();
    let scan_id = started["scan_id"].as_str().unwrap().to_string();
    let job_id = started["job_id"].as_str().unwrap().to_string();
    let job = nocturne_app::jobs::wait(&lab.app, &job_id).await.unwrap();
    (scan_id, job)
}

#[tokio::test]
async fn a_crawl_finds_the_neighbours_of_a_seed_and_says_which_device_told_it() {
    let chain = chain().await;
    let lab = &chain.lab;

    let (scan_id, job) = crawl(
        lab,
        json!({
            "seed_device_ids": [chain.sw1],
            "depth": 1,
            "credential_ids": [chain.community],
            "use_arp": false,
        }),
    )
    .await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "{:?} {:?}",
        job.error,
        job.log
    );

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let addresses: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(
        addresses,
        ["10.0.0.2"],
        "one level out from SW1 is SW2 and nothing else"
    );
    assert!(
        chain
            .probes
            .sent()
            .iter()
            .all(|sent| sent.address == "10.0.0.2"),
        "the seed is read, not probed: {:?}",
        chain.probes.sent()
    );

    let sw2 = support::host_at(&hosts, "10.0.0.2");
    assert_eq!(sw2["told_by"]["device_name"], "SW1");
    assert_eq!(sw2["told_by"]["protocol"], "cdp");
    assert_eq!(sw2["told_by"]["local_interface"], "GigabitEthernet0/1");
    assert_eq!(sw2["told_by"]["reported_name"], "SW2.campus.example");
    assert_eq!(sw2["path"], json!(["SW1"]));
    assert_eq!(sw2["alive"], true, "it answered the probes sent to it");
    assert_eq!(sw2["lab_id"], json!(null), "a real device told us about it");
    assert_eq!(sw2["profile"]["id"], "test_ios");
    assert_eq!(sw2["suggested"]["name"], "SW2");
    assert_eq!(
        sw2["suggested"]["role"], "router",
        "SW1 reported it as a router, which is the only honest source of a role"
    );
    assert_eq!(
        sw2["suggested"]["site"], "HQ",
        "a crawled find inherits the seed's site"
    );
    assert!(
        support::evidence_for(sw2, "told_by")[0].contains("SW1` listed it in its cdp table"),
        "{:?}",
        support::evidence_for(sw2, "told_by")
    );

    // Nothing was added: a crawl proposes.
    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    assert_eq!(devices.len(), 1);
}

#[tokio::test]
async fn what_a_crawl_adds_carries_the_seeds_credential_site_and_profile() {
    let chain = chain().await;
    let lab = &chain.lab;
    let seed_credential = lab
        .app
        .store()
        .get::<Device>(DEVICES, &chain.sw1)
        .unwrap()
        .unwrap()
        .credential_id;

    let (scan_id, job) = crawl(
        lab,
        json!({
            "seed_device_ids": [chain.sw1],
            "depth": 1,
            "credential_ids": [chain.community],
            "add": true,
            "use_arp": false,
        }),
    )
    .await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "{:?} {:?}",
        job.error,
        job.log
    );

    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    let added = devices
        .iter()
        .find(|device| device.name == "SW2")
        .unwrap_or_else(|| panic!("SW2 was added: {:?}", job.log));
    assert_eq!(added.address, "10.0.0.2");
    assert_eq!(added.profile, "test_ios");
    assert_eq!(added.role, "router", "as SW1 reported it");
    assert_eq!(added.site, "HQ", "it inherits the seed's site");
    assert_eq!(
        added.credential_id, seed_credential,
        "and the seed's credential, which is the only login anyone said it may use"
    );
    assert!(added.monitor.snmp && added.monitor.enabled);
    assert!(added.lab.is_none(), "a device on the real network");
    assert!(added.notes.contains("neighbour crawl"), "{}", added.notes);
    assert!(
        job.log
            .iter()
            .filter(|line| line.message.contains("added `"))
            .count()
            == 1,
        "{:?}",
        job.log
    );

    // What it added is not left to be added.
    let record = scan_record(lab, &scan_id).await;
    assert_eq!(record["found"], 1);
    assert_eq!(record["new"], 0, "{record:#}");
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let find = support::host_at(&hosts, "10.0.0.2");
    assert_eq!(find["device_id"], added.id.as_str());
    assert_eq!(
        support::evidence_for(find, "device_id"),
        ["inventory: `SW2` is in the inventory at this address"]
    );
}

#[tokio::test]
async fn an_ignored_address_is_neither_added_nor_crawled_through() {
    let chain = chain().await;
    let lab = &chain.lab;
    lab.app
        .rpc(
            "discovery.ignore",
            json!({"addresses": ["10.0.0.2"], "note": "the landlord's switch"}),
        )
        .await
        .unwrap();

    let (scan_id, job) = crawl(
        lab,
        json!({
            "seed_device_ids": [chain.sw1],
            "depth": 2,
            "credential_ids": [chain.community],
            "add": true,
            "use_arp": false,
        }),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    let names: Vec<&str> = devices.iter().map(|device| device.name.as_str()).collect();
    assert_eq!(names, ["SW1"], "nobody wanted that switch in here");
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(hosts.len(), 1, "and nobody asked it who its neighbours are");
    assert_eq!(hosts[0]["ignored"], true);
    assert_eq!(hosts[0]["profile"]["id"], "test_ios", "though it is known");
    assert!(
        job.log.iter().any(|line| line.message
            == "`10.0.0.2` is on the ignore list, so it was neither added nor crawled"),
        "{:?}",
        job.log
    );
}

#[tokio::test]
async fn a_crawl_goes_through_the_devices_it_reaches_and_never_round_a_loop() {
    let mut chain = chain().await;
    let lab = &chain.lab;
    let (sw1, community) = (chain.sw1.clone(), chain.community.clone());
    // SW1 holds the address SW2 knows it by, which the crawl learns when it
    // reads SW1.
    support::readdress(&chain.fakes[0], "10.0.0.1");
    // SW2 is managed too, by another address than the one its neighbours
    // report — which Nocturne knows because it collected the interface. The
    // crawl can read it in turn, and that is the only way to reach SW3.
    let (sw2, server) = support::on_the_network(lab, &chain.fakes[1], "HQ").await;
    chain.servers.push(server);
    nocturne_app::collect::store(
        &lab.app,
        &sw2,
        nocturne_drivers::model::Kind::Interfaces,
        vec![json!({"name": "Vlan1", "ipv4": ["10.0.0.2/24"]})],
        "cli",
    )
    .unwrap();

    let (scan_id, job) = crawl(
        lab,
        json!({
            "seed_device_ids": [sw1],
            "depth": 3,
            "credential_ids": [community],
            "use_arp": false,
        }),
    )
    .await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "{:?} {:?}",
        job.error,
        job.log
    );

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let addresses: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(
        addresses,
        ["10.0.0.1", "10.0.0.2", "10.0.0.3"],
        "SW1 and SW2, already managed, and SW3 beyond them"
    );
    assert_eq!(support::host_at(&hosts, "10.0.0.2")["device_id"], sw2);
    assert_eq!(
        support::host_at(&hosts, "10.0.0.1")["device_id"],
        sw1,
        "the same device, reached by another of its addresses"
    );

    let sw3 = support::host_at(&hosts, "10.0.0.3");
    assert_eq!(sw3["told_by"]["device_name"], "SW2");
    assert_eq!(
        sw3["path"],
        json!(["SW1", "SW2"]),
        "the path records how the crawl got there"
    );

    // SW2's table names SW1 and SW3's table names SW2: neither is read twice,
    // and the crawl ends instead of going round for ever.
    let reads: Vec<&str> = job
        .log
        .iter()
        .filter(|line| line.message.contains("knows"))
        .map(|line| line.message.as_str())
        .collect();
    assert_eq!(reads.len(), 2, "{reads:?}");
    assert!(
        reads[0].contains("`SW1`") && reads[1].contains("`SW2`"),
        "{reads:?}"
    );
    assert_eq!(
        lab.app.store().list::<Device>(DEVICES).unwrap().len(),
        2,
        "nothing was added: `add` was not asked for"
    );
    let new = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": scan_id, "only_new": true}),
        )
        .await
        .unwrap();
    let new: Vec<&str> = new["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(new, ["10.0.0.3"]);
}

#[tokio::test]
async fn depth_bounds_how_far_a_crawl_goes() {
    let chain = chain().await;
    let lab = &chain.lab;

    // Depth 1 with adding reaches SW2 and stops: SW3 is one hop further.
    let (scan_id, _) = crawl(
        lab,
        json!({
            "seed_device_ids": [chain.sw1], "depth": 1, "credential_ids": [chain.community],
            "add": true, "use_arp": false,
        }),
    )
    .await;
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0]["address"], "10.0.0.2");
}

#[tokio::test]
async fn the_settings_cap_the_depth_however_deep_the_request_asks() {
    let mut chain = chain().await;
    let lab = &chain.lab;
    // SW2 is managed and can be read, so that a second level is there to go to.
    let (sw2, server) = support::on_the_network(lab, &chain.fakes[1], "HQ").await;
    chain.servers.push(server);
    collect::store(
        &lab.app,
        &sw2,
        Kind::Interfaces,
        vec![json!({"name": "Vlan1", "ipv4": ["10.0.0.2/24"]})],
        "cli",
    )
    .unwrap();
    let mut met = Vec::new();
    for most in [2, 1] {
        lab.app
            .rpc(
                "settings.set",
                json!({"section": "discovery", "value": {"max_crawl_depth": most}}),
            )
            .await
            .unwrap();
        let (scan_id, _) = crawl(
            lab,
            json!({"seed_device_ids": [chain.sw1], "depth": 9, "use_arp": false}),
        )
        .await;
        let hosts = support::hosts(&lab.app, &scan_id).await;
        met.push(
            hosts
                .iter()
                .map(|host| host["address"].as_str().unwrap().to_string())
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(
        met,
        [vec!["10.0.0.1", "10.0.0.2", "10.0.0.3"], vec!["10.0.0.2"]],
        "what SW2 knows is met only while the settings allow a second level"
    );
}

#[tokio::test]
async fn a_candidate_no_profile_recognises_is_neither_added_nor_crawled_into() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[("GigabitEthernet0/1", "mystery-box", "10.0.0.50", "Host")],
    );
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    // It answers, but nothing about it matches a device type.
    probes.host(
        "10.0.0.50",
        FakeHost::alive().port(80, Some("HTTP/1.0 200 OK")),
    );

    let (scan_id, job) = crawl(
        &lab,
        json!({
            "seed_device_ids": [sw1], "depth": 2,
            "credential_ids": [community], "add": true, "use_arp": false,
        }),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded);

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let mystery = support::host_at(&hosts, "10.0.0.50");
    assert_eq!(mystery["alive"], true, "it is reported: it did answer");
    assert_eq!(mystery["profile"], json!(null));
    assert_eq!(mystery["device_id"], json!(null), "and it was not added");
    assert_eq!(
        lab.app.store().list::<Device>(DEVICES).unwrap().len(),
        1,
        "nothing was added"
    );
    assert!(
        job.log
            .iter()
            .any(|line| line.message.contains("no device type matched")),
        "the job log says why it stopped there: {:?}",
        job.log
    );
}

#[tokio::test]
async fn a_candidate_that_answers_nothing_is_still_reported_with_who_knows_it() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[(
            "GigabitEthernet0/1",
            "SW2.campus.example",
            "10.0.0.2",
            "Switch",
        )],
    );
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": false, "add": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded);

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let silent = support::host_at(&hosts, "10.0.0.2");
    assert_eq!(
        silent["alive"], false,
        "it did not answer us, and that is what the record says"
    );
    assert_eq!(silent["via"], "neighbor");
    assert!(
        support::evidence_for(silent, "alive")[0].contains("did not answer any probe")
            && support::evidence_for(silent, "alive")[0].contains("cdp table"),
        "{:?}",
        support::evidence_for(silent, "alive")
    );
    assert_eq!(silent["told_by"]["device_name"], "SW1");
    assert!(
        !probes.sent_of("echo").is_empty(),
        "it was asked, and said nothing"
    );
    assert!(
        job.log.iter().any(
            |line| line.message.contains("10.0.0.2") && line.message.contains("did not answer")
        ),
        "the job log does not say it answered when it did not: {:?}",
        job.log
    );
    assert!(
        !job.log
            .iter()
            .any(|line| line.message.contains("10.0.0.2") && line.message.contains("answered but")),
        "{:?}",
        job.log
    );
}

#[tokio::test]
async fn an_arp_cache_contributes_hosts_with_the_mac_the_device_knows() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    fake.with(|state| {
        state.neighbors.clear();
        state.outputs.insert(
            "show cdp neighbors detail".to_string(),
            "Total cdp entries displayed : 0\n".to_string(),
        );
        state.outputs.insert(
            "show ip arp".to_string(),
            "Protocol  Address          Age (min)  Hardware Addr   Type   Interface\n\
             Internet  10.0.0.1                 -   0011.2233.4455  ARPA   Vlan1\n\
             Internet  10.0.0.60               14   001b.21aa.bbcc  ARPA   Vlan10\n"
                .to_string(),
        );
    });
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    probes.host("10.0.0.60", FakeHost::alive());

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let host = support::host_at(&hosts, "10.0.0.60");
    assert_eq!(host["told_by"]["protocol"], "arp");
    assert_eq!(host["told_by"]["local_interface"], "Vlan10");
    assert_eq!(host["mac"], "00:1b:21:aa:bb:cc");
    assert!(
        support::evidence_for(host, "mac")[0].contains("SW1` has 10.0.0.60 at"),
        "{:?}",
        support::evidence_for(host, "mac")
    );
    assert!(
        host["vendor"]
            .as_str()
            .is_some_and(|vendor| !vendor.is_empty()),
        "the OUI registry knows that prefix: {:?}",
        host["vendor"]
    );
}

#[tokio::test]
async fn a_seed_that_cannot_be_read_is_reported_and_the_crawl_carries_on() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[("GigabitEthernet0/1", "SW9", "10.0.0.9", "Switch")],
    );
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    // A device whose device type is not loaded cannot be read at all.
    let ghost = lab
        .app
        .rpc(
            "devices.create",
            json!({"name": "GHOST", "address": "10.9.9.9", "profile": "no_such_type"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    probes.host("10.0.0.9", FakeHost::alive());
    let mut events = support::Events::new(&lab.app);

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [ghost, sw1], "depth": 1, "use_arp": false}),
    )
    .await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "one unreadable seed does not fail the crawl: {:?}",
        job.error
    );
    assert!(
        job.log
            .iter()
            .any(|line| line.level == "warn" && line.message.contains("could not be read")),
        "{:?}",
        job.log
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0]["address"], "10.0.0.9");

    // What GHOST knows is missing from the finds, and the record says that
    // there is something missing, not only the log.
    let record = scan_record(&lab, &scan_id).await;
    assert_eq!(record["devices_read"], 1, "{record:#}");
    assert_eq!(record["devices_failed"], 1, "{record:#}");
    let finished = events.of("discovery.finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(
        finished[0]["summary"]["seeds_read"], 1,
        "a device that could not be read was not read: {:#}",
        finished[0]
    );
}

#[tokio::test]
async fn a_seed_named_twice_is_one_and_one_deleted_meanwhile_counts_as_unread() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[("GigabitEthernet0/1", "SW9", "10.0.0.9", "Switch")],
    );
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    let gone = lab
        .app
        .rpc(
            "devices.create",
            json!({"name": "GONE", "address": "10.9.9.9", "transport": "none"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    probes.host("10.0.0.9", FakeHost::alive());

    let started = lab
        .app
        .rpc(
            "discovery.crawl",
            json!({"seed_device_ids": [sw1, gone, sw1], "depth": 1, "use_arp": false}),
        )
        .await
        .unwrap();
    // While the crawl is still on its way to the first of them.
    assert!(lab.app.store().delete(DEVICES, &gone).unwrap());
    let job = nocturne_app::jobs::wait(&lab.app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let record = scan_record(&lab, started["scan_id"].as_str().unwrap()).await;
    assert_eq!(record["targets"], "SW1, GONE", "{record:#}");
    assert_eq!(record["devices_read"], 1, "{record:#}");
    assert_eq!(
        record["devices_failed"], 1,
        "what it knew is missing from the finds: {record:#}"
    );
    assert_eq!(record["found"], 1, "{record:#}");
}

#[tokio::test]
async fn a_table_that_cannot_be_read_is_not_an_empty_one() {
    let (lab, _probes) = support::lab(&[]).await;
    // SW1 tells nobody who its neighbours are but has an ARP cache; SW2 lets
    // us in and shows neither.
    let some = FakeDevice::new("SW1");
    arp_table(&some, 1);
    let none = FakeDevice::new("SW2");
    for fake in [&some, &none] {
        fake.with(|state| {
            state
                .outputs
                .insert("show cdp neighbors detail".to_string(), REFUSED.to_string())
        });
    }
    none.with(|state| {
        state
            .outputs
            .insert("show ip arp".to_string(), REFUSED.to_string())
    });
    let (sw1, _first) = support::on_the_network(&lab, &some, "HQ").await;
    let (sw2, _second) = support::on_the_network(&lab, &none, "HQ").await;

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1, sw2], "depth": 1, "ports": ""}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let record = scan_record(&lab, &scan_id).await;
    assert_eq!(record["found"], 1, "what the ARP cache of SW1 had");
    assert_eq!(record["devices_read"], 1, "{record:#}");
    assert_eq!(
        record["devices_failed"], 1,
        "a login that worked is not a device that was read: {record:#}"
    );
    let warned = |device: &str| -> Vec<&str> {
        job.log
            .iter()
            .filter(|line| line.level == "warn" && line.device_id.as_deref() == Some(device))
            .map(|line| line.message.as_str())
            .collect()
    };
    assert_eq!(warned(&sw1).len(), 1, "{:?}", warned(&sw1));
    assert!(
        warned(&sw1)[0].contains("show cdp neighbors detail"),
        "which of its tables is missing: {:?}",
        warned(&sw1)
    );
    assert_eq!(
        warned(&sw2).last().copied(),
        Some("`SW2` could not be read: it gave none of the tables this crawl asked for"),
        "{:?}",
        warned(&sw2)
    );
}

#[tokio::test]
async fn crawling_with_no_seeds_at_all_is_refused() {
    let (lab, _probes) = support::lab(&[]).await;
    let error = lab.app.rpc("discovery.crawl", json!({})).await.unwrap_err();
    assert_eq!(error.code, "invalid");
    assert!(
        error.message.contains("nothing to crawl from"),
        "{}",
        error.message
    );

    let error = lab
        .app
        .rpc("discovery.crawl", json!({"seed_device_ids": ["nope"]}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "not_found");
}

#[tokio::test]
async fn an_empty_list_of_seeds_is_refused_and_does_not_become_every_device() {
    let (lab, _probes) = support::lab(&["SW1", "SW2"]).await;
    let error = lab
        .app
        .rpc("discovery.crawl", json!({"seed_device_ids": []}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid");
    assert!(
        error.message.contains("no devices were named"),
        "{}",
        error.message
    );
    assert_eq!(
        lab.app.rpc("discovery.scans", json!({})).await.unwrap(),
        json!([]),
        "nothing was started"
    );

    // Everything is what a request that names no seeds at all asks for.
    let (scan_id, job) = crawl(&lab, json!({"depth": 1, "use_arp": false})).await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let record = scan_record(&lab, &scan_id).await;
    let mut seeds: Vec<&str> = record["targets"].as_str().unwrap().split(", ").collect();
    seeds.sort_unstable();
    assert_eq!(seeds, ["SW1", "SW2"]);
}

#[tokio::test]
async fn a_device_a_crawl_reads_is_not_found_again_at_its_other_addresses() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    // SW1 is managed at an address of its own. Its ARP table holds 10.0.4.1,
    // which is its own Vlan1 (IOS lists those beside the hosts), and 10.0.4.2,
    // a switch nobody manages yet.
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 2);
    support::readdress(&fake, "10.0.4.1");
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    for (address, name) in [("10.0.4.1", "SW1"), ("10.0.4.2", "SW2")] {
        probes.host(
            address,
            FakeHost::alive().snmp("public", support::ios_sysinfo(name)),
        );
    }

    let request = json!({
        "seed_device_ids": [sw1], "depth": 1, "credential_ids": [community], "add": true,
    });
    let (scan_id, job) = crawl(&lab, request).await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    let mut names: Vec<&str> = devices.iter().map(|device| device.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["SW1", "SW2"], "SW1 is there once: {:?}", job.log);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.4.1")["device_id"], sw1);
    assert!(
        probes.sent().iter().all(|sent| sent.address == "10.0.4.2"),
        "what is managed is not probed: {:?}",
        probes.sent()
    );
}

#[tokio::test]
async fn a_device_that_does_not_show_its_addresses_is_named_as_one_that_may_be_listed_twice() {
    let (lab, _probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 1);
    fake.with(|state| {
        state
            .outputs
            .insert("show ip interface brief".to_string(), REFUSED.to_string())
    });
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;

    let (scan_id, job) = crawl(&lab, json!({"seed_device_ids": [sw1], "depth": 1})).await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let record = scan_record(&lab, &scan_id).await;
    assert_eq!(record["found"], 1, "its tables were read all the same");
    assert_eq!(record["devices_read"], 1, "{record:#}");
    assert!(
        job.log.iter().any(|line| line.level == "warn"
            && line
                .message
                .starts_with("`SW1`: the addresses of its own interfaces could not be read")),
        "{:?}",
        job.log
    );
}

#[tokio::test]
async fn devices_a_crawl_adds_under_one_name_are_told_apart_by_their_address() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    let fake = FakeDevice::new("SW1");
    let ports: Vec<String> = (2..=8)
        .map(|last| format!("GigabitEthernet0/{last}"))
        .collect();
    let addresses: Vec<String> = (2..=8).map(|last| format!("10.0.0.{last}")).collect();
    let entries: Vec<(&str, &str, &str, &str)> = ports
        .iter()
        .zip(&addresses)
        .map(|(port, address)| (port.as_str(), "Switch", address.as_str(), "Switch IGMP"))
        .collect();
    neighbours(&fake, &entries);
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    // Two switches with the factory's name, two that reverse DNS calls by the
    // name of a wildcard record, one with a name of its own, and one that
    // shares its name with a host no profile knows, which is not added.
    for address in ["10.0.0.2", "10.0.0.3"] {
        probes.host(
            address,
            FakeHost::alive().snmp("public", support::ios_sysinfo("Switch")),
        );
    }
    for address in ["10.0.0.4", "10.0.0.5"] {
        probes.host(
            address,
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .ptr("host.pool.example"),
        );
    }
    probes.host(
        "10.0.0.6",
        FakeHost::alive().snmp("public", support::ios_sysinfo("EDGE6")),
    );
    probes.host(
        "10.0.0.7",
        FakeHost::alive()
            .port(22, Some("SSH-2.0-TestIOS"))
            .ptr("nat.pool.example"),
    );
    probes.host("10.0.0.8", FakeHost::alive().ptr("nat.pool.example"));

    let (scan_id, job) = crawl(
        &lab,
        json!({
            "seed_device_ids": [sw1], "depth": 1, "credential_ids": [community],
            "add": true, "use_arp": false,
        }),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let devices: Vec<Device> = lab.app.store().list(DEVICES).unwrap();
    let added = |address: &str| {
        devices
            .iter()
            .find(|device| device.address == address)
            .unwrap_or_else(|| panic!("{address} was added: {:?}", job.log))
    };
    let hosts = support::hosts(&lab.app, &scan_id).await;
    for (address, name) in [
        ("10.0.0.2", "Switch (10.0.0.2)"),
        ("10.0.0.3", "Switch (10.0.0.3)"),
        ("10.0.0.4", "host (10.0.0.4)"),
        ("10.0.0.5", "host (10.0.0.5)"),
        ("10.0.0.6", "EDGE6"),
        ("10.0.0.7", "nat (10.0.0.7)"),
    ] {
        assert_eq!(added(address).name, name);
        assert_eq!(support::host_at(&hosts, address)["device_name"], name);
    }
    assert!(
        added("10.0.0.2")
            .notes
            .contains("2 of the devices being added would be named `Switch`"),
        "the device says where its name comes from:\n{}",
        added("10.0.0.2").notes
    );
    assert_eq!(
        support::evidence_for(support::host_at(&hosts, "10.0.0.4"), "suggested.name"),
        [
            "dns: reverse DNS gives 2 addresses of this scan the name `host`, so the address is part of it"
        ]
    );
}

// ------------------------------------------------- how a crawl runs and ends

#[tokio::test]
async fn a_crawl_that_is_stopped_keeps_what_it_found_and_says_it_was_stopped() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 40);
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    // Two at a time, and each probe slow enough that the crawl cannot be over
    // before it is stopped, however fast the machine is.
    probes.delay(std::time::Duration::from_millis(40));
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"concurrency": 2, "ports": "22"}}),
        )
        .await
        .unwrap();
    let mut events = support::Events::new(&lab.app);

    let started = lab
        .app
        .rpc(
            "discovery.crawl",
            json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": true}),
        )
        .await
        .unwrap();
    let (scan_id, job_id) = (
        started["scan_id"].as_str().unwrap().to_string(),
        started["job_id"].as_str().unwrap().to_string(),
    );
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let found = support::hosts(&lab.app, &scan_id).await.len();
        if found > 0 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the crawl never got as far as a find"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    lab.app
        .rpc("jobs.cancel", json!({"id": job_id}))
        .await
        .unwrap();
    // Counted here and not when the job has ended: a crawl that first finished
    // the addresses it was at would send the rest of their probes meanwhile.
    let sent = probes.sent().len();
    let job = nocturne_app::jobs::wait(&lab.app, &job_id).await.unwrap();
    assert_eq!(job.state, JobState::Cancelled);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(
        probes.sent().len(),
        sent,
        "a crawl that was stopped sends nothing more, not even the rest of a probe"
    );
    assert!(sent < 80, "it was stopped before the end: {sent} of 80");

    let record = scan_record(&lab, &scan_id).await;
    assert_eq!(
        record["state"], "cancelled",
        "a crawl that was stopped is not running for ever: {record:#}"
    );
    assert!(record["finished_at"].as_i64().is_some(), "{record:#}");
    let kept = support::hosts(&lab.app, &scan_id).await.len();
    assert!(kept > 0 && kept < 40, "what it had found is kept: {kept}");
    assert_eq!(record["found"], kept as u64);
    assert_eq!(record["probed"], kept as u64);
    let finished = events.of("discovery.finished");
    assert_eq!(finished.len(), 1, "a screen that watches it is told");
    assert_eq!(finished[0]["summary"]["state"], "cancelled");
}

#[tokio::test]
async fn a_crawl_that_cannot_go_on_is_recorded_as_failed_with_the_reason() {
    let chain = chain().await;
    let lab = &chain.lab;
    // What was read of another device's interfaces cannot be read any more, so
    // which addresses are managed already is not known.
    lab.app
        .store()
        .put("collected.interfaces", "broken", &json!({"rows": 5}))
        .unwrap();
    let mut events = support::Events::new(&lab.app);
    let (scan_id, job) = crawl(
        lab,
        json!({"seed_device_ids": [chain.sw1], "depth": 1, "use_arp": false}),
    )
    .await;
    assert_eq!(job.state, JobState::Failed, "{:?}", job.log);
    let scans = lab.app.rpc("discovery.scans", json!({})).await.unwrap();
    assert_eq!(scans[0]["id"], scan_id);
    assert_eq!(scans[0]["state"], "failed");
    let why = scans[0]["error"].as_str().unwrap();
    assert!(why.contains("collected.interfaces/broken"), "{why}");
    assert_eq!(
        events.of("discovery.finished")[0]["summary"]["state"],
        "failed"
    );
    assert_eq!(chain.probes.sent(), [], "nothing is claimed to be new");
}

#[tokio::test]
async fn a_crawl_probes_as_many_at_once_as_the_settings_allow_and_reports_them_in_order() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 12);
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    probes.delay(std::time::Duration::from_millis(60));
    // The first in the table is the last of its four to answer.
    probes.host(
        "10.0.4.1",
        FakeHost::alive().slow(std::time::Duration::from_millis(300)),
    );
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"concurrency": 4, "ports": "22"}}),
        )
        .await
        .unwrap();
    let mut events = support::Events::new(&lab.app);

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(support::hosts(&lab.app, &scan_id).await.len(), 12);
    assert_eq!(
        probes.most_at_once(),
        4,
        "four at a time: not one after another, and never more than allowed"
    );
    let announced: Vec<String> = events
        .of("discovery.found")
        .iter()
        .map(|event| event["host"]["address"].as_str().unwrap().to_string())
        .collect();
    let in_order: Vec<String> = (1..=12).map(|last| format!("10.0.4.{last}")).collect();
    assert_eq!(
        announced, in_order,
        "in the order of the table, whichever answered first"
    );
}

#[tokio::test]
async fn a_crawl_from_a_machine_that_can_send_no_echo_says_so_once_and_claims_no_silence() {
    for (ports, probed, field, evidence) in [
        (
            "22",
            12,
            "alive",
            "neighbor: no echo request could be sent to it, and it ignored every other probe; `SW1` has it in its arp table",
        ),
        (
            "",
            0,
            // No `alive` line: the screen shows it as not probed, not as silent.
            "address",
            "default: this machine can send no echo request, and this crawl was given no other way to ask, so nothing was sent to it",
        ),
    ] {
        let (lab, probes) = support::lab(&[]).await;
        let fake = FakeDevice::new("SW1");
        arp_table(&fake, 12);
        let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
        probes.without_echo("no way is left to send one");
        lab.app
            .rpc(
                "settings.set",
                json!({"section": "discovery", "value": {"ports": ports}}),
            )
            .await
            .unwrap();

        let (scan_id, job) = crawl(
            &lab,
            json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": true, "add": true}),
        )
        .await;
        assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
        let told = job
            .log
            .iter()
            .filter(|line| line.message.contains("no way is left to send one"))
            .count();
        assert_eq!(told, 1, "{:?}", job.log);
        // Why each was not added, and no answer is missed that nobody asked for.
        let why = match ports {
            "" => "nothing could be sent to `10.0.4.1`",
            _ => "`10.0.4.1` did not answer",
        };
        let of_the_first: Vec<_> = job
            .log
            .iter()
            .filter(|line| line.message.contains("`10.0.4.1`"))
            .collect();
        assert_eq!(of_the_first.len(), 1, "{:?}", job.log);
        assert!(of_the_first[0].message.starts_with(why), "{of_the_first:?}");
        let read = lab
            .app
            .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
            .await
            .unwrap();
        assert_eq!(read["scan"]["no_echo"], "no way is left to send one");
        assert_eq!(read["scan"]["probed"], probed, "with ports `{ports}`");
        assert_eq!(read["scan"]["probes_sent"], probed);
        assert_eq!(read["scan"]["found"], 12);
        assert_eq!(support::evidence_for(&read["hosts"][0], field), [evidence]);
    }
}

#[tokio::test]
async fn a_crawl_does_not_ask_a_resolver_for_hundreds_of_names_at_once() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 200);
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    probes.slow_resolver(std::time::Duration::from_millis(300));
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"concurrency": 400, "rate": 20_000, "ports": ""}}),
        )
        .await
        .unwrap();
    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(support::hosts(&lab.app, &scan_id).await.len(), 200);
    assert_eq!(probes.most_lookups_at_once(), 64);
}

// ------------------------------------------------------------------- labs

/// The same chain inside a lab: SW1, SW2 and SW3 are lab devices, reached
/// through the simulator, and SW1 also knows PRN1 — a node of the lab that has
/// no command line, so it is no device of the inventory. The probe layer
/// would answer for every one of their addresses, as this machine's egress
/// proxy answers TCP 80 and 443 for any address: whatever is sent, a reply
/// comes back, so the only honest outcome is that nothing is sent.
async fn lab_chain() -> (Lab, Arc<FakeProbes>, String) {
    let (lab, probes) = support::lab(&["SW1", "SW2", "SW3"]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    for (name, address) in [
        ("SW1", "10.0.0.1"),
        ("SW2", "10.0.0.2"),
        ("SW3", "10.0.0.3"),
    ] {
        support::readdress(lab.fake(name), address);
    }
    neighbours(
        lab.fake("SW1"),
        &[
            (
                "GigabitEthernet0/1",
                "SW2.campus.example",
                "10.0.0.2",
                "Switch IGMP",
            ),
            ("GigabitEthernet0/24", "PRN1", "10.0.0.50", "Host"),
        ],
    );
    neighbours(
        lab.fake("SW2"),
        &[
            (
                "GigabitEthernet0/1",
                "SW1.campus.example",
                "10.0.0.1",
                "Switch IGMP",
            ),
            (
                "GigabitEthernet0/2",
                "SW3.campus.example",
                "10.0.0.3",
                "Switch IGMP",
            ),
        ],
    );
    neighbours(
        lab.fake("SW3"),
        &[(
            "GigabitEthernet0/1",
            "SW2.campus.example",
            "10.0.0.2",
            "Switch IGMP",
        )],
    );
    for address in ["10.0.0.1", "10.0.0.2", "10.0.0.3", "10.0.0.50"] {
        probes.host(
            address,
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .port(80, Some("HTTP/1.1 426 Upgrade Required"))
                .snmp("public", support::ios_sysinfo("REAL"))
                .ptr("somebody-else.example"),
        );
    }
    (lab, probes, community)
}

#[tokio::test]
async fn a_crawl_from_a_lab_device_sends_nothing_and_names_the_lab_devices_it_meets() {
    let (lab, probes, community) = lab_chain().await;
    let mut events = support::Events::new(&lab.app);

    let (scan_id, job) = crawl(
        &lab,
        json!({
            "seed_device_ids": [lab.id("SW1")],
            "depth": 3,
            "credential_ids": [community],
            "use_arp": false,
        }),
    )
    .await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "{:?} {:?}",
        job.error,
        job.log
    );
    assert_eq!(
        probes.sent(),
        [],
        "not an echo, a connection, an SNMP GET or a reverse lookup: the addresses exist only inside the lab"
    );

    let read = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(read["scan"]["probes_sent"], 0);
    assert_eq!(read["scan"]["probed"], 0);
    let hosts = read["hosts"].as_array().unwrap().clone();
    let addresses: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(addresses, ["10.0.0.1", "10.0.0.2", "10.0.0.3", "10.0.0.50"]);

    let announced = events.of("discovery.found").len();
    assert_eq!(
        announced,
        hosts.len(),
        "every address is announced as it is met, managed or not"
    );

    // Each address a lab device reported is matched to the lab device that
    // holds it, read through the simulator.
    for (address, name) in [
        ("10.0.0.1", "SW1"),
        ("10.0.0.2", "SW2"),
        ("10.0.0.3", "SW3"),
    ] {
        let host = support::host_at(&hosts, address);
        assert_eq!(host["device_id"], lab.id(name), "{host:#}");
        assert_eq!(host["device_name"], name);
        assert_eq!(host["lab_id"], "testlab");
        assert_eq!(host["via"], "neighbor");
        assert_eq!(
            host["alive"], false,
            "nothing it sent proved it alive, so nothing says it is"
        );
        assert!(support::evidence_for(host, "alive").is_empty(), "{host:#}");
        assert_eq!(host["open_ports"], json!([]));
        assert_eq!(host["snmp"], json!(null));
        assert_eq!(
            host["hostname"],
            json!(null),
            "no resolver was asked about a lab address"
        );
    }
    let sw3 = support::host_at(&hosts, "10.0.0.3");
    assert_eq!(
        sw3["path"],
        json!(["SW1", "SW2"]),
        "the crawl went through SW2"
    );

    // PRN1 is in the lab but is none of its devices: it is named by the
    // table that told us, and said to exist only inside the lab.
    let printer = support::host_at(&hosts, "10.0.0.50");
    assert_eq!(printer["device_id"], json!(null));
    assert_eq!(printer["lab_id"], "testlab");
    assert_eq!(printer["alive"], false);
    assert_eq!(printer["via"], "neighbor");
    assert_eq!(printer["told_by"]["reported_name"], "PRN1");
    assert!(support::evidence_for(printer, "alive").is_empty());
    let lab_line = support::evidence_for(printer, "lab_id");
    assert!(
        lab_line.len() == 1
            && lab_line[0].starts_with("lab: ")
            && lab_line[0].contains("only inside")
            && lab_line[0].contains("nothing was sent to it on the real network"),
        "{lab_line:?}"
    );
    assert_eq!(
        read["scan"]["new"], 0,
        "an address inside a lab is nothing discovery could add"
    );
    let new = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": scan_id, "only_new": true}),
        )
        .await
        .unwrap();
    assert_eq!(new["hosts"], json!([]));
}

#[tokio::test]
async fn a_lab_device_that_does_not_show_its_addresses_is_named_as_one_nothing_can_match() {
    let (lab, _probes, _community) = lab_chain().await;
    lab.fake("SW2").with(|state| {
        state
            .outputs
            .insert("show ip interface brief".to_string(), REFUSED.to_string())
    });

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [lab.id("SW1")], "depth": 1, "use_arp": false}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let unmatched = support::host_at(&hosts, "10.0.0.2");
    assert_eq!(unmatched["device_id"], json!(null));
    let warned: Vec<&str> = job
        .log
        .iter()
        .filter(|line| line.level == "warn")
        .map(|line| line.message.as_str())
        .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(
        warned[0].starts_with("`SW2`: its addresses could not be read through the simulator")
            && warned[0].contains("show ip interface brief"),
        "{warned:?}"
    );
}

#[tokio::test]
async fn a_crawl_that_reports_a_great_many_addresses_stops_announcing_them_one_by_one() {
    let (lab, probes) = support::lab(&["SW1"]).await;
    arp_table(lab.fake("SW1"), 230);
    let mut events = support::Events::new(&lab.app);

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [lab.id("SW1")], "depth": 1, "use_arp": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(probes.sent(), []);
    assert_eq!(
        support::hosts(&lab.app, &scan_id).await.len(),
        230,
        "every find is in the results"
    );
    assert_eq!(
        events.of("discovery.found").len() as u64,
        crate::scan::FOUND_EVENTS,
        "but the bus every window shares carries no more than a sweep's share"
    );
    let progress = events.of("discovery.progress");
    assert!(
        progress
            .last()
            .is_some_and(|last| last["streaming"] == false
                && last["found"] == 230
                && last["scan_id"] == scan_id.as_str()),
        "and a screen is told to read the rest: {progress:?}"
    );
    assert!(
        job.log
            .iter()
            .any(|line| line.message.contains("rather than in events")),
        "{:?}",
        job.log
    );
}

/// Stands in for the lab feature's `labs.exposed`: rows as it lists them
/// (`crates/nocturne-lab/src/expose.rs`, `ExposedRow`), or `None` for a lab
/// feature that cannot say.
struct Exposed(parking_lot::Mutex<Option<Vec<Value>>>);

fn labs_exposed(builder: &mut AppBuilder) {
    builder.state(Exposed(parking_lot::Mutex::new(Some(Vec::new()))));
    builder.router.add(
        "labs.exposed",
        |app: App, _: nocturne_app::NoParams| async move {
            app.state::<Exposed>()
                .0
                .lock()
                .clone()
                .ok_or_else(|| AppError::internal("the labs cannot be read"))
        },
    );
}

/// The console of the lab's `node` is served at `address`, and one of another
/// lab on a port of its own.
fn serve_console(lab: &Lab, node: &str, address: &str) {
    let row = |lab_id: &str, node: &str, address: &str| {
        json!({
            "id": format!("{lab_id}-{node}"), "lab_id": lab_id, "lab": lab_id,
            "node": node, "protocol": "ssh", "address": address, "opened_at": 1,
        })
    };
    *lab.app.state::<Exposed>().0.lock() = Some(vec![
        row("otherlab", "R1", "0.0.0.0:2221"),
        row("testlab", node, address),
    ]);
}

#[tokio::test]
async fn a_crawl_that_cannot_tell_which_devices_are_simulated_does_not_start() {
    let (lab, probes) = support::lab_with(&[], labs_exposed).await;
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[("GigabitEthernet0/1", "SW2", "10.0.0.2", "Switch IGMP")],
    );
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    *lab.app.state::<Exposed>().0.lock() = None;

    let error = lab
        .app
        .rpc("discovery.crawl", json!({"seed_device_ids": [sw1]}))
        .await
        .unwrap_err();
    assert_eq!(error.code, "internal");
    assert_eq!(probes.sent(), []);
    assert_eq!(
        lab.app.rpc("discovery.scans", json!({})).await.unwrap(),
        json!([]),
        "nothing was started"
    );
}

#[tokio::test]
async fn finds_can_be_read_and_added_while_the_labs_cannot_say_what_they_serve() {
    let (lab, probes) = support::lab_with(&["SW1"], labs_exposed).await;
    support::readdress(lab.fake("SW1"), "10.0.0.2");
    collect::run(&lab.app, &lab.id("SW1"), &[Kind::Interfaces])
        .await
        .expect("the simulated device answers");
    *lab.app.state::<Exposed>().0.lock() = None;
    probes.host("10.0.0.2", FakeHost::alive().port(80, None));

    let (scan_id, job) = support::scan(&lab.app, json!({"targets": "10.0.0.2", "ports": "80"}))
        .await
        .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(
        hosts[0]["device_id"],
        Value::Null,
        "what the records say of labs still holds"
    );
    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.2"]}),
        )
        .await
        .unwrap();
    let created = added["created"].as_array().unwrap();
    assert_eq!(created.len(), 1, "{added:#}");
    let device = lab
        .app
        .rpc("devices.get", json!({"id": created[0]}))
        .await
        .unwrap();
    assert_eq!(device["address"], "10.0.0.2", "{device:#}");
}

#[tokio::test]
async fn a_lab_console_served_over_ssh_is_crawled_as_the_lab_device_it_is() {
    let (lab, probes) = support::lab_with(&["SW2"], labs_exposed).await;
    support::readdress(lab.fake("SW2"), "10.0.0.2");
    // SW1's console is served on loopback with `labs.expose` and was joined to
    // the inventory like any SSH device: its record names no lab.
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[
            ("GigabitEthernet0/1", "SW2", "10.0.0.2", "Switch IGMP"),
            ("GigabitEthernet0/24", "PRN1", "10.0.0.50", "Host"),
        ],
    );
    let (console, server) = support::on_the_network(&lab, &fake, "HQ").await;
    serve_console(&lab, "SW1", &server.local_addr().to_string());
    for address in ["10.0.0.2", "10.0.0.50"] {
        probes.host(address, FakeHost::alive().port(80, None));
    }

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [console], "depth": 1, "use_arp": false}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(
        probes.sent(),
        [],
        "what a simulated device knows is simulated, however it was read"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(hosts.len(), 2);
    for host in &hosts {
        assert_eq!(host["lab_id"], "testlab", "{host:#}");
    }
    assert_eq!(
        support::host_at(&hosts, "10.0.0.2")["device_id"],
        lab.id("SW2"),
        "matched to the lab's own device"
    );

    // Once the console is no longer served there, whatever answers at that
    // address and port is an ordinary device, and so are its neighbours.
    *lab.app.state::<Exposed>().0.lock() = Some(Vec::new());
    let (real, _) = crawl(
        &lab,
        json!({"seed_device_ids": [console], "depth": 1, "use_arp": false}),
    )
    .await;
    assert!(!probes.sent().is_empty());

    // What each scan found stays what it was, whatever is served there later.
    for (served, scan, lab_id) in [
        (true, &real, Value::Null),
        (false, &scan_id, json!("testlab")),
    ] {
        if served {
            serve_console(&lab, "SW1", &server.local_addr().to_string());
        } else {
            *lab.app.state::<Exposed>().0.lock() = Some(Vec::new());
        }
        for host in support::hosts(&lab.app, scan).await {
            assert_eq!(host["lab_id"], lab_id, "served now: {served}: {host:#}");
        }
    }
}

#[tokio::test]
async fn a_lab_console_is_known_by_every_address_and_name_that_reach_it() {
    let (lab, probes) = support::lab_with(&[], labs_exposed).await;
    let fake = FakeDevice::new("SW1");
    neighbours(
        &fake,
        &[("GigabitEthernet0/1", "SW2", "10.0.0.2", "Switch IGMP")],
    );
    let (console, server) = support::on_the_network(&lab, &fake, "HQ").await;
    let port = server.local_addr().port();

    // `labs.expose` serves one on loopback or, for others to use, on every
    // address of this machine; the inventory reaches it by address or by name.
    for (served, reached) in [
        ("127.0.0.1", "127.0.0.1"),
        ("127.0.0.1", "localhost"),
        ("0.0.0.0", "127.0.0.1"),
        ("0.0.0.0", "localhost"),
        ("[::]", "127.0.0.1"),
    ] {
        serve_console(&lab, "SW1", &format!("{served}:{port}"));
        lab.app
            .rpc("devices.update", json!({"id": console, "address": reached}))
            .await
            .expect("the device has another address");
        let (scan_id, job) = crawl(
            &lab,
            json!({"seed_device_ids": [console], "depth": 1, "use_arp": false}),
        )
        .await;
        assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
        let hosts = support::hosts(&lab.app, &scan_id).await;
        assert_eq!(hosts.len(), 1, "it was read at {reached}");
        assert_eq!(
            hosts[0]["lab_id"], "testlab",
            "served on {served}, reached at {reached}"
        );
        assert_eq!(
            probes.sent(),
            [],
            "served on {served}, reached at {reached}: its neighbours are simulated"
        );
    }

    // No test can count on an address of this machine's own to connect to, so
    // for those the question is put the way the crawl puts it.
    probes
        .interface("eth0", "192.0.2.10/24", true)
        .name("bench.campus.example", "192.0.2.10")
        .name("sw7.campus.example", "192.0.2.11");
    let testlab = Some("testlab");
    for (served, reached, port, jump, inside) in [
        ("0.0.0.0", "192.0.2.10", Some(2222), None, testlab),
        ("0.0.0.0", "bench.campus.example", Some(2222), None, testlab),
        ("0.0.0.0", "192.0.2.10", Some(2221), None, Some("otherlab")),
        // Served on one address only, it is not at the others.
        ("127.0.0.1", "192.0.2.10", Some(2222), None, None),
        ("127.0.0.1", "bench.campus.example", Some(2222), None, None),
        // Another machine on the same network, and other ports of this one.
        ("0.0.0.0", "192.0.2.11", Some(2222), None, None),
        ("0.0.0.0", "sw7.campus.example", Some(2222), None, None),
        ("0.0.0.0", "192.0.2.10", Some(2223), None, None),
        ("0.0.0.0", "192.0.2.10", None, None, None),
        // Through a jump host, loopback is that host's own; the network is
        // the same one.
        ("127.0.0.1", "127.0.0.1", Some(2222), Some("bastion"), None),
        ("0.0.0.0", "localhost", Some(2222), Some("bastion"), None),
        (
            "0.0.0.0",
            "192.0.2.10",
            Some(2222),
            Some("bastion"),
            testlab,
        ),
    ] {
        serve_console(&lab, "SW1", &format!("{served}:2222"));
        let consoles = Consoles::served(&lab.app).await.unwrap();
        let device = Device {
            address: reached.into(),
            port,
            transport: Transport::Ssh,
            jump_device_id: jump.map(String::from),
            ..Device::default()
        };
        assert_eq!(
            consoles.behind(&*probes, &device).await.as_deref(),
            inside,
            "served on {served}, reached at {reached} port {port:?} through {jump:?}"
        );
    }
    // The resolver is asked only for a name on a port where one is served.
    probes.looked_up();
    let consoles = Consoles::served(&lab.app).await.unwrap();
    let device = Device {
        address: "core1.campus.example".into(),
        transport: Transport::Ssh,
        ..Device::default()
    };
    assert_eq!(consoles.behind(&*probes, &device).await, None);
    assert!(probes.looked_up().is_empty());
}

#[tokio::test]
async fn the_interfaces_of_a_served_console_hide_no_host_of_the_real_network() {
    let (lab, probes) = support::lab_with(&["SW2"], labs_exposed).await;
    let fake = FakeDevice::new("SW1");
    support::readdress(&fake, "10.0.0.1");
    neighbours(
        lab.fake("SW2"),
        &[("GigabitEthernet0/1", "SW1", "10.0.0.1", "Switch IGMP")],
    );
    let (console, server) = support::on_the_network(&lab, &fake, "HQ").await;
    serve_console(&lab, "SW1", &server.local_addr().to_string());
    // Collected like any device's: 10.0.0.1 is on its Vlan1, in the simulation.
    collect::run(&lab.app, &console, &[Kind::Interfaces])
        .await
        .expect("the console answers");
    probes.host("10.0.0.1", FakeHost::alive().port(80, None));

    let (swept, job) = support::scan(&lab.app, json!({"targets": "10.0.0.1", "ports": "80"}))
        .await
        .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": swept}))
        .await
        .unwrap();
    assert_eq!(scan["scan"]["new"], 1, "when it was found");
    assert_eq!(
        scan["hosts"][0]["device_id"],
        Value::Null,
        "and when it is read: a simulated interface says nothing about the host that answers at its address out here"
    );
    let preview = lab
        .app
        .rpc(
            "discovery.preview",
            json!({"scan_id": swept, "addresses": ["10.0.0.1"]}),
        )
        .await
        .unwrap();
    assert_eq!(preview["rows"][0]["status"], "new", "it can be added");

    // Inside the lab the address is that device's.
    let (crawled, _) = crawl(
        &lab,
        json!({"seed_device_ids": [lab.id("SW2")], "depth": 1, "use_arp": false}),
    )
    .await;
    let hosts = support::hosts(&lab.app, &crawled).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.1")["device_id"], console);
}

#[tokio::test]
async fn a_lab_crawl_that_may_add_adds_nothing_and_says_why() {
    let (lab, probes, community) = lab_chain().await;
    let before = lab.app.store().list::<Device>(DEVICES).unwrap().len();

    let (scan_id, job) = crawl(
        &lab,
        json!({
            "seed_device_ids": [lab.id("SW1")],
            "depth": 1,
            "credential_ids": [community],
            "add": true,
            "use_arp": false,
        }),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(probes.sent(), []);
    assert_eq!(
        lab.app.store().list::<Device>(DEVICES).unwrap().len(),
        before,
        "nothing inside a lab is added as a device on the real network"
    );
    assert!(
        job.log
            .iter()
            .any(|line| line.message.contains("10.0.0.50") && line.message.contains("inside")),
        "the job log says why PRN1 was not added: {:?}",
        job.log
    );

    // And asking for it by hand is refused with the same reason.
    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.50"]}),
        )
        .await
        .unwrap();
    assert_eq!(added["created"], json!([]));
    assert!(
        added["skipped"][0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("inside a lab")),
        "{added}"
    );
}

#[tokio::test]
async fn a_lab_address_is_never_taken_for_a_device_on_the_real_network() {
    let (lab, probes, community) = lab_chain().await;
    // Two devices on the real network that happen to use addresses the lab
    // uses too: one that a lab device holds, and one (PRN1's) that none does.
    // They are monitor-only, so nothing could log into them anyway.
    let mut real = String::new();
    for (name, address) in [
        ("REAL-10-0-0-50", "10.0.0.50"),
        ("REAL-10-0-0-2", "10.0.0.2"),
    ] {
        real = lab
            .app
            .rpc(
                "devices.create",
                json!({"name": name, "address": address, "transport": "none"}),
            )
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
    }

    // A crawl inside the lab: 10.0.0.2 is SW2 there, not the real device —
    // which is never read on the strength of a simulated table.
    let (scan_id, job) = crawl(
        &lab,
        json!({
            "seed_device_ids": [lab.id("SW1")], "depth": 2,
            "credential_ids": [community], "use_arp": false,
        }),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(probes.sent(), []);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(
        support::host_at(&hosts, "10.0.0.2")["device_id"],
        lab.id("SW2")
    );
    let printer = support::host_at(&hosts, "10.0.0.50");
    assert_eq!(
        printer["device_id"],
        json!(null),
        "no lab device holds it, and the real device at that address is another one: {printer:#}"
    );
    assert_eq!(printer["lab_id"], "testlab");
    assert!(
        !job.log.iter().any(|line| line.message.contains("REAL-")),
        "neither real device was read: {:?}",
        job.log
    );

    // A sweep of the real network: whatever answers at 10.0.0.2 is the real
    // device, and whatever answers at 10.0.0.3 is new, although SW3's
    // interfaces hold that address inside the lab.
    nocturne_app::collect::store(
        &lab.app,
        &lab.id("SW3"),
        nocturne_drivers::model::Kind::Interfaces,
        vec![json!({"name": "Vlan1", "ipv4": ["10.0.0.3/24"]})],
        "lab",
    )
    .unwrap();
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.2, 10.0.0.3", "ports": ""}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.2")["device_id"], real);
    assert_eq!(
        support::host_at(&hosts, "10.0.0.3")["device_id"],
        json!(null),
        "SW3 holds 10.0.0.3 only inside the lab"
    );
    assert_eq!(support::host_at(&hosts, "10.0.0.3")["lab_id"], json!(null));
}

#[tokio::test]
async fn a_lab_find_recorded_before_the_lab_rule_is_never_added_to_the_real_network() {
    let (lab, _probes) = support::lab(&["SW1"]).await;
    // What a crawl from a lab device stored before it kept lab addresses off
    // the real network: SW1's neighbour, probed for real, and "answering" on
    // port 80 because this machine's egress proxy answers any address there.
    let scan = Scan {
        id: "legacy".into(),
        kind: "crawl".into(),
        targets: "SW1".into(),
        state: "finished".into(),
        started_at: 1,
        finished_at: Some(2),
        found: 1,
        new: 1,
        ..Scan::default()
    };
    lab.app.store().put(db::SCANS, &scan.id, &scan).unwrap();
    let mut probed = Found {
        address: "10.0.0.50".into(),
        alive: true,
        via: "tcp/80".into(),
        told_by: Some(ToldBy {
            device_id: lab.id("SW1"),
            device_name: "SW1".into(),
            protocol: "cdp".into(),
            ..ToldBy::default()
        }),
        path: vec!["SW1".into()],
        ..Found::default()
    };
    probed.say("alive", "tcp/80", "accepted a TCP connection on port 80");
    db::put_hosts(&lab.app, &scan.id, &[probed]).unwrap();

    let hosts = support::hosts(&lab.app, "legacy").await;
    let host = support::host_at(&hosts, "10.0.0.50");
    assert_eq!(host["lab_id"], "testlab");
    let said = support::evidence_for(host, "lab_id");
    assert!(
        said.len() == 1 && said[0].contains("earlier version"),
        "the record says its answers were not the lab's: {said:?}"
    );
    let new = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": "legacy", "only_new": true}),
        )
        .await
        .unwrap();
    assert_eq!(new["hosts"], json!([]));

    let added = lab
        .app
        .rpc(
            "discovery.add",
            json!({"scan_id": "legacy", "addresses": ["10.0.0.50"]}),
        )
        .await
        .unwrap();
    assert_eq!(added["created"], json!([]));
    assert!(
        added["skipped"][0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("inside a lab")),
        "{added}"
    );
    assert_eq!(lab.app.store().list::<Device>(DEVICES).unwrap().len(), 1);
}

// ---------------------------------------------------------------- the leash

#[tokio::test]
async fn a_crawl_never_probes_what_a_sweep_may_not_touch() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("EDGE1");
    neighbours(
        &fake,
        &[
            ("GigabitEthernet0/1", "PLC-1", "10.9.0.5", "Host"),
            ("GigabitEthernet0/2", "isp-gw", "203.0.113.1", "Router"),
            (
                "GigabitEthernet0/3",
                "SW2.campus.example",
                "10.0.0.2",
                "Switch",
            ),
        ],
    );
    let (edge, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    for address in ["10.9.0.5", "203.0.113.1", "10.0.0.2"] {
        probes.host(address, FakeHost::alive());
    }
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"never_scan": ["10.9.0.0/16"]}}),
        )
        .await
        .unwrap();

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [edge], "depth": 1, "use_arp": false}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let probed: Vec<String> = probes.sent().into_iter().map(|sent| sent.address).collect();
    assert!(
        probed.iter().all(|address| address == "10.0.0.2"),
        "only the private address outside the never-scan list was probed: {probed:?}"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.2")["alive"], true);
    for (address, why) in [("10.9.0.5", "never-scan"), ("203.0.113.1", "public")] {
        let host = support::host_at(&hosts, address);
        assert_eq!(host["alive"], false, "{host:#}");
        assert_eq!(host["via"], "neighbor");
        assert!(support::evidence_for(host, "alive").is_empty(), "{host:#}");
        let reason = support::evidence_for(host, "address");
        assert!(
            reason.len() == 1
                && reason[0].starts_with("settings: ")
                && reason[0].contains(why)
                && reason[0].contains("nothing was sent to it"),
            "{reason:?}"
        );
    }
    assert_eq!(
        scan_record(&lab, &scan_id).await["allow_public"],
        false,
        "nothing was sent to a public address"
    );

    // Public space is probed only when the crawl asks and the settings allow.
    let refused = lab
        .app
        .rpc(
            "discovery.crawl",
            json!({"seed_device_ids": [edge], "depth": 1, "use_arp": false, "allow_public": true}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, "forbidden");
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"never_scan": ["10.9.0.0/16"], "allow_public": true}}),
        )
        .await
        .unwrap();
    // Allowed by the settings and not asked for: the crawl's own choice, and
    // the reason says so instead of pointing at the settings.
    let (scan_id, _) = crawl(
        &lab,
        json!({"seed_device_ids": [edge], "depth": 1, "use_arp": false}),
    )
    .await;
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let reason = support::evidence_for(support::host_at(&hosts, "203.0.113.1"), "address");
    assert!(
        reason.len() == 1
            && reason[0].starts_with("user: ")
            && reason[0].contains("was not asked to probe public"),
        "{reason:?}"
    );

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [edge], "depth": 1, "use_arp": false, "allow_public": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(
        scan_record(&lab, &scan_id).await["allow_public"],
        true,
        "the record says that public address space was probed"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "203.0.113.1")["alive"], true);
    assert_eq!(
        support::host_at(&hosts, "10.9.0.5")["alive"],
        false,
        "the never-scan list holds whatever a request says"
    );
    assert!(
        !probes.sent().iter().any(|sent| sent.address == "10.9.0.5"),
        "{:?}",
        probes.sent()
    );
}

#[tokio::test]
async fn what_a_table_names_that_is_no_hosts_address_is_neither_probed_nor_listed() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    let named = [
        "224.0.0.10",
        "255.255.255.255",
        "0.0.0.0",
        "127.0.0.1",
        "ff02::1",
        "10.0.0.2",
    ];
    let entries: Vec<(&str, &str, &str, &str)> = named
        .iter()
        .map(|address| ("GigabitEthernet0/1", "someone", *address, "Switch"))
        .collect();
    neighbours(&fake, &entries);
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    // Public space is allowed, so it is only what they are that keeps them out.
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"allow_public": true}}),
        )
        .await
        .unwrap();
    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": false, "allow_public": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let listed: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ["10.0.0.2"]);
    let probed: std::collections::BTreeSet<String> =
        probes.sent().into_iter().map(|sent| sent.address).collect();
    assert_eq!(probed, ["10.0.0.2".to_string()].into());
}

#[tokio::test]
async fn a_table_cannot_hide_a_kept_out_address_behind_another_spelling() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("EDGE1");
    // 10.9.0.5 and 203.0.113.1, as IPv6 spells them: a packet to either goes
    // to that IPv4 host.
    neighbours(
        &fake,
        &[
            ("GigabitEthernet0/1", "PLC-1", "::ffff:10.9.0.5", "Host"),
            (
                "GigabitEthernet0/2",
                "isp-gw",
                "::ffff:203.0.113.1",
                "Router",
            ),
        ],
    );
    let (edge, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"never_scan": ["10.9.0.0/16"], "allow_public": true}}),
        )
        .await
        .unwrap();

    let ask = json!({"seed_device_ids": [edge], "depth": 1, "use_arp": false});
    let (scan_id, _) = crawl(&lab, ask).await;
    assert_eq!(probes.sent(), []);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    for (address, why) in [("10.9.0.5", "never-scan"), ("203.0.113.1", "public")] {
        let reason = support::evidence_for(support::host_at(&hosts, address), "address");
        assert!(reason.len() == 1 && reason[0].contains(why), "{reason:?}");
    }

    // Asked for, public space is probed; the never-scan list holds all the same.
    let ask =
        json!({"seed_device_ids": [edge], "depth": 1, "use_arp": false, "allow_public": true});
    crawl(&lab, ask).await;
    let probed: std::collections::BTreeSet<String> =
        probes.sent().into_iter().map(|sent| sent.address).collect();
    assert_eq!(probed, ["203.0.113.1".to_string()].into());
}

#[tokio::test]
async fn a_crawl_probes_no_more_than_a_scan_may_cover_and_still_reads_what_is_managed() {
    let (lab, probes) = support::lab(&[]).await;
    let fakes = [FakeDevice::new("SW1"), FakeDevice::new("SW2")];
    // SW1 knows six addresses, and the last of them is SW2's.
    arp_table(&fakes[0], 6);
    arp_table(&fakes[1], 0);
    let (sw1, _first) = support::on_the_network(&lab, &fakes[0], "HQ").await;
    let (sw2, _second) = support::on_the_network(&lab, &fakes[1], "HQ").await;
    collect::store(
        &lab.app,
        &sw2,
        Kind::Interfaces,
        vec![json!({"name": "Vlan1", "ipv4": ["10.0.4.6/24"]})],
        "cli",
    )
    .unwrap();
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"max_hosts": 2, "ports": "22"}}),
        )
        .await
        .unwrap();

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 2, "use_arp": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let probed: Vec<String> = probes
        .sent_of("echo")
        .into_iter()
        .map(|sent| sent.address)
        .collect();
    assert_eq!(probed, ["10.0.4.1", "10.0.4.2"]);

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let listed: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ["10.0.4.1", "10.0.4.2", "10.0.4.6"]);
    assert_eq!(
        support::host_at(&hosts, "10.0.4.6")["device_id"],
        sw2,
        "a managed device costs no probe, so the limit does not hide it"
    );
    let record = scan_record(&lab, &scan_id).await;
    assert_eq!(record["devices_read"], 2, "and it is read in its turn");
    assert_eq!(record["probed"], 2);
    assert_eq!(record["found"], 3);
    assert_eq!(
        record["planned"], 6,
        "the record says how many addresses were named: {record:#}"
    );
    let left_out: Vec<&str> = job
        .log
        .iter()
        .filter(|line| line.level == "warn")
        .map(|line| line.message.as_str())
        .collect();
    assert!(
        left_out.len() == 1
            && left_out[0].starts_with("3 more address(es) were named")
            && left_out[0].contains("at most 2 (`max_hosts`"),
        "once, with how many and what to do: {left_out:?}"
    );
}

#[tokio::test]
async fn a_crawl_tries_no_port_when_the_settings_name_none() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 1);
    let (sw1, _served) = support::on_the_network(&lab, &fake, "HQ").await;
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"ports": ""}}),
        )
        .await
        .unwrap();
    let (_scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(probes.sent_of("echo").len(), 1);
    assert_eq!(probes.sent_of("tcp"), [], "none is a list too");
}

#[tokio::test]
async fn a_crawl_from_a_great_many_devices_names_the_first_and_counts_the_rest() {
    let (lab, _probes) = support::lab(&[]).await;
    let mut ids = Vec::new();
    for index in 1..=25 {
        let created = lab
            .app
            .rpc(
                "devices.create",
                json!({"name": format!("seed-{index:02}"), "address": format!("10.0.9.{index}"), "transport": "none"}),
            )
            .await
            .unwrap();
        ids.push(created["id"].as_str().unwrap().to_string());
    }
    let (scan_id, _) = crawl(&lab, json!({"seed_device_ids": ids, "depth": 1})).await;
    let targets = scan_record(&lab, &scan_id).await["targets"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        targets.starts_with("seed-01, seed-02, ") && targets.ends_with("seed-20 and 5 more"),
        "{targets}"
    );
    let audits = support::audit_entries(&lab.app, "discovery.crawl");
    assert_eq!(audits.len(), 1);
    let (message, body) = &audits[0];
    assert!(message.chars().count() < 200, "{message}");
    assert_eq!(body["seeds"], 25);
    assert_eq!(
        body["seed_device_ids"],
        json!(ids),
        "what was asked for is on record in full"
    );
}

#[tokio::test]
async fn a_next_hop_is_met_only_when_routes_are_asked_for_and_not_named_after_where_they_lead() {
    let (lab, probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    neighbours(&fake, &[]);
    fake.with(|state| {
        state.outputs.insert(
            "show ip route".to_string(),
            "Codes: C - connected, S - static, O - OSPF, * - candidate default\n\n\
             Gateway of last resort is 10.0.0.254 to network 0.0.0.0\n\n\
             S*    0.0.0.0/0 [1/0] via 10.0.0.254, Vlan1\n\
             C     10.0.0.0/24 is directly connected, Vlan1\n\
             O     10.20.0.0/16 [110/20] via 10.0.0.9, 01:02:03, Vlan1\n\
             O     10.30.0.0/16 [110/20] via 10.0.0.9, 01:02:03, Vlan1\n"
                .to_string(),
        );
    });
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    let from_sw1 = |routes: bool| json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": false, "use_routes": routes});

    let (without, job) = crawl(&lab, from_sw1(false)).await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert!(support::hosts(&lab.app, &without).await.is_empty());
    assert_eq!(probes.sent(), []);

    let (with, job) = crawl(&lab, from_sw1(true)).await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &with).await;
    let hops: Vec<(&str, &str)> = hosts
        .iter()
        .map(|host| {
            (
                host["address"].as_str().unwrap(),
                host["told_by"]["prefix"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        hops,
        [("10.0.0.9", "10.20.0.0/16"), ("10.0.0.254", "0.0.0.0/0")],
        "each once, with the first network that leads through it"
    );

    let hop = support::host_at(&hosts, "10.0.0.9");
    assert_eq!(hop["told_by"]["protocol"], "route");
    assert_eq!(hop["told_by"]["local_interface"], "Vlan1");
    assert_eq!(
        hop["told_by"]["reported_name"], "",
        "a routing table names networks, not the devices behind them"
    );
    assert_eq!(
        support::evidence_for(hop, "told_by"),
        ["neighbor: `SW1` has it as the next hop to `10.20.0.0/16` in its route table on Vlan1"]
    );
    assert_eq!(hop["suggested"]["name"], "10.0.0.9");
}

#[tokio::test]
async fn the_next_hop_of_a_route_that_is_switched_off_is_nobody_to_look_for() {
    let (lab, _probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    neighbours(&fake, &[]);
    fake.with(|state| {
        state.outputs.insert(
            "show ip route".to_string(),
            " 0 X  dst-address=10.20.0.0/16 gateway=10.0.0.9 \n\n 1  S dst-address=10.30.0.0/16 gateway=10.0.0.8 \n"
                .to_string(),
        );
    });
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;
    // A device type whose listing says such a thing.
    lab.app
        .rpc(
            "profiles.save",
            json!({"yaml": "id: says_off\nname: Says what is off\nextends: cisco_ios\nmaturity: experimental\ncollect:\n  routes:\n    - command: show ip route\n      parser: kv\n      map: {prefix: dst_address, next_hop: gateway, disabled: \"'X' in flags\", active: \"'A' in flags\"}\n"}),
        )
        .await
        .unwrap();
    lab.app
        .rpc("devices.update", json!({"id": sw1, "profile": "says_off"}))
        .await
        .unwrap();

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "use_arp": false, "use_routes": true}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let met: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(met, ["10.0.0.8"], "the one that stands by is there");
}

#[tokio::test]
async fn a_switch_with_more_arp_entries_than_a_crawl_follows_is_reported_as_one() {
    let (lab, _probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    arp_table(&fake, 260);
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;

    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [sw1], "depth": 1, "ports": ""}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(support::hosts(&lab.app, &scan_id).await.len(), 256);
    let said: Vec<&str> = job
        .log
        .iter()
        .map(|line| line.message.as_str())
        .filter(|message| message.contains("ARP entries"))
        .collect();
    assert_eq!(
        said,
        ["`SW1` knows 260 ARP entries; only the first 256 are candidates"]
    );
}

#[tokio::test]
async fn a_router_with_more_next_hops_than_a_crawl_follows_is_reported_as_one() {
    let (lab, _probes) = support::lab(&[]).await;
    let fake = FakeDevice::new("SW1");
    neighbours(&fake, &[]);
    let mut table = String::from("Codes: S - static\n\n");
    for index in 1..=130 {
        table.push_str(&format!(
            "S     10.{index}.0.0/16 [1/0] via 10.0.6.{index}, Vlan1\n"
        ));
    }
    fake.with(|state| state.outputs.insert("show ip route".to_string(), table));
    let (sw1, _server) = support::on_the_network(&lab, &fake, "HQ").await;

    let (scan_id, job) = crawl(
        &lab,
        json!({
            "seed_device_ids": [sw1], "depth": 1, "ports": "22",
            "use_arp": false, "use_routes": true,
        }),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(support::hosts(&lab.app, &scan_id).await.len(), 128);
    let said: Vec<&str> = job
        .log
        .iter()
        .map(|line| line.message.as_str())
        .filter(|message| message.contains("next hops"))
        .collect();
    assert_eq!(
        said,
        ["`SW1` routes through 130 next hops; only the first 128 are candidates"]
    );
}

#[tokio::test]
async fn a_next_hop_recorded_with_a_network_for_a_name_is_read_as_what_it_is() {
    let (lab, _probes) = support::lab(&[]).await;
    let scan = Scan {
        id: "legacy".into(),
        kind: "crawl".into(),
        state: "finished".into(),
        ..Scan::default()
    };
    lab.app.store().put(db::SCANS, &scan.id, &scan).unwrap();
    let told_by = |protocol: &str, reported_name: &str| {
        Some(ToldBy {
            device_name: "SW1".into(),
            protocol: protocol.into(),
            reported_name: reported_name.into(),
            ..ToldBy::default()
        })
    };
    let recorded = [
        Found {
            address: "10.0.0.2".into(),
            told_by: told_by("cdp", "SW2"),
            ..Found::default()
        },
        Found {
            address: "10.0.0.9".into(),
            told_by: told_by("route", "10.20.0.0/16"),
            ..Found::default()
        },
    ];
    db::put_hosts(&lab.app, &scan.id, &recorded).unwrap();

    let hosts = support::hosts(&lab.app, "legacy").await;
    let hop = &support::host_at(&hosts, "10.0.0.9")["told_by"];
    assert_eq!(hop["reported_name"], "");
    assert_eq!(hop["prefix"], "10.20.0.0/16");
    let neighbour = &support::host_at(&hosts, "10.0.0.2")["told_by"];
    assert_eq!(neighbour["reported_name"], "SW2", "a name stays a name");
    assert_eq!(neighbour["prefix"], "");
}

#[tokio::test]
async fn the_finds_of_a_crawl_are_searched_by_every_name_their_rows_show() {
    let (lab, _probes) = support::lab(&["SW1", "SW2"]).await;
    support::readdress(lab.fake("SW1"), "10.0.0.1");
    support::readdress(lab.fake("SW2"), "10.0.0.2");
    neighbours(
        lab.fake("SW1"),
        &[
            (
                "GigabitEthernet0/1",
                "stairs.lan",
                "10.0.0.2",
                "Switch IGMP",
            ),
            ("GigabitEthernet0/2", "PRN1", "10.0.0.50", "Host"),
        ],
    );
    neighbours(
        lab.fake("SW2"),
        &[("GigabitEthernet0/3", "PHONE7", "10.0.0.70", "Host Phone")],
    );
    let (scan_id, job) = crawl(
        &lab,
        json!({"seed_device_ids": [lab.id("SW1")], "depth": 2, "use_arp": false}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let search = async |query: &str| -> Vec<String> {
        let found = lab
            .app
            .rpc(
                "discovery.scan_get",
                json!({"scan_id": scan_id, "query": query}),
            )
            .await
            .unwrap();
        found["hosts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|host| host["address"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(search("prn1").await, ["10.0.0.50"]);
    assert_eq!(
        search("stairs").await,
        ["10.0.0.2"],
        "what SW2 calls itself to its neighbour"
    );
    assert_eq!(
        search("sw2").await,
        ["10.0.0.2", "10.0.0.70"],
        "SW2 by its name in the inventory, and what it told us about"
    );
    assert_eq!(search("sw2 phone7").await, ["10.0.0.70"]);
    assert!(search("sw9").await.is_empty());
}
