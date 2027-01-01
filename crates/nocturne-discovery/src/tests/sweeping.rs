//! Sweeping a range: what answers, what is made of it, and what is refused.

use std::time::Duration;

use nocturne_app::jobs::JobState;
use serde_json::{Value, json};

use super::support::{self, FakeHost};
use crate::probe::SysInfo;

#[tokio::test]
async fn a_sweep_reports_what_each_host_answered_and_nothing_else() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    probes
        .host(
            "10.0.0.1",
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .port(23, None)
                .snmp("public", support::ios_sysinfo("CORE1"))
                .ptr("core1.campus.example"),
        )
        .host(
            "10.0.0.2",
            FakeHost::alive().port(80, Some("HTTP/1.0 200 OK")),
        )
        // 10.0.0.3 answers nothing at all.
        .host("10.0.0.4", FakeHost::default().port(22, None));

    let (scan_id, job) = support::scan(
        &lab.app,
        json!({
            "targets": "10.0.0.1-10.0.0.4",
            "ports": "22,23,80",
            "snmp_credential_ids": [community],
        }),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let addresses: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(
        addresses,
        ["10.0.0.1", "10.0.0.2", "10.0.0.4"],
        "an address that answered nothing is not a find"
    );

    let core = support::host_at(&hosts, "10.0.0.1");
    assert_eq!(core["via"], "icmp");
    assert_eq!(core["hostname"], "core1.campus.example");
    assert_eq!(core["snmp"]["sys_name"], "CORE1");
    assert_eq!(core["snmp"]["credential_id"], community);
    assert_eq!(core["ssh_banner"], "SSH-2.0-TestIOS");
    assert_eq!(core["profile"]["id"], "test_ios");
    assert_eq!(core["profile"]["method"], "snmp");
    assert_eq!(core["suggested"]["name"], "CORE1");
    assert_eq!(core["suggested"]["transport"], "ssh");
    assert_eq!(core["suggested"]["profile"], "test_ios");
    assert_eq!(core["device_id"], json!(null));
    let ports: Vec<u64> = core["open_ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|port| port["port"].as_u64().unwrap())
        .collect();
    assert_eq!(ports, [22, 23]);

    // A host that answers but matches no profile keeps its "unknown".
    let web = support::host_at(&hosts, "10.0.0.2");
    assert_eq!(web["profile"], json!(null));
    assert_eq!(web["snmp"], json!(null));
    assert_eq!(web["suggested"]["profile"], "");
    assert_eq!(
        web["suggested"]["transport"], "none",
        "no SSH and no Telnet means Nocturne would only monitor it"
    );
    assert_eq!(
        web["suggested"]["name"], "10.0.0.2",
        "nothing named it, so the address is the name"
    );

    // A host that ignores ICMP but accepts a connection is still a find.
    let quiet = support::host_at(&hosts, "10.0.0.4");
    assert_eq!(quiet["via"], "tcp/22");
    assert_eq!(quiet["ssh_banner"], json!(null), "it volunteered nothing");

    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(scan["scan"]["planned"], 4);
    assert_eq!(scan["scan"]["probed"], 4);
    assert_eq!(scan["scan"]["found"], 3);
    assert_eq!(scan["scan"]["identified"], 1);
    assert_eq!(scan["scan"]["new"], 3);
    assert_eq!(scan["scan"]["state"], "finished");
    let last = &job.log.last().expect("the job wrote a log").message;
    assert_eq!(
        last,
        "3 of 4 addresses answered: 1 identified, 3 new (neither in the inventory nor ignored)"
    );
}

#[tokio::test]
async fn every_field_of_a_find_carries_the_probe_that_produced_it() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    probes
        .host(
            "10.0.0.1",
            FakeHost::alive()
                .port(22, Some("SSH-2.0-TestIOS"))
                .snmp("public", support::ios_sysinfo("CORE1"))
                .ptr("core1.campus.example"),
        )
        .neighbour("10.0.0.1", "00:1b:21:3c:4d:5e", "reachable");

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1", "ports": "22", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let core = support::host_at(&hosts, "10.0.0.1");

    let alive = support::evidence_for(core, "alive");
    assert_eq!(alive.len(), 1);
    assert!(
        alive[0].starts_with("icmp: answered an echo request"),
        "{alive:?}"
    );

    assert!(
        support::evidence_for(core, "hostname")[0]
            .contains("reverse DNS says `core1.campus.example`")
    );
    assert!(
        support::evidence_for(core, "snmp")[0]
            .contains("the agent on UDP port 161 answered the credential `campus-ro`")
    );
    assert!(support::evidence_for(core, "ssh_banner")[0].contains("before any login"));
    assert!(
        support::evidence_for(core, "profile")[0].contains("sysDescr"),
        "the profile match must quote what matched: {:?}",
        support::evidence_for(core, "profile")
    );
    assert!(support::evidence_for(core, "mac")[0].contains("00:1b:21:3c:4d:5e"));
    assert!(
        support::evidence_for(core, "suggested.name")[0].contains("sysName"),
        "{:?}",
        support::evidence_for(core, "suggested.name")
    );

    // The MAC's vendor comes from the OUI registry and says so.
    assert_eq!(core["mac"], "00:1b:21:3c:4d:5e");
    let vendor = support::evidence_for(core, "vendor");
    assert!(
        vendor.iter().any(|line| line.starts_with("oui: ")),
        "{vendor:?}"
    );
}

#[tokio::test]
async fn a_host_that_answers_only_arp_is_found_and_labelled_as_such() {
    let (lab, probes) = support::lab(&[]).await;
    probes
        .host("10.0.0.1", FakeHost::alive())
        // 10.0.0.9 drops every probe but its MAC is in the neighbour table.
        .neighbour("10.0.0.9", "00:1b:21:aa:bb:cc", "stale")
        .neighbour("10.0.0.1", "00:1b:21:11:22:33", "stale")
        // Typed in by somebody, as Linux and Windows call it: no host said so.
        .neighbour("10.0.0.7", "00:1b:21:aa:bb:07", "permanent")
        .neighbour("10.0.0.8", "00:1b:21:aa:bb:08", "static");

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.10", "ports": ""}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let listed: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ["10.0.0.1", "10.0.0.9"]);
    let silent = support::host_at(&hosts, "10.0.0.9");
    assert_eq!(silent["via"], "arp");
    assert_eq!(silent["alive"], true);
    assert_eq!(silent["rtt_ms"], json!(null), "nothing measured a time");
    assert_eq!(
        support::evidence_for(silent, "alive"),
        [
            "arp: it ignored every probe, but has answered for its address on eth0: this machine's neighbour table has it as `stale`"
        ]
    );
}

#[tokio::test]
async fn what_answers_arp_for_a_whole_network_makes_no_host_of_each_address() {
    let (lab, probes) = support::lab(&[]).await;
    // A router that does proxy ARP, or a VPN's adapter: there is an entry for
    // every address asked for, and all of them have the one hardware address.
    for last in 1..=30u8 {
        probes.neighbour(&format!("10.0.0.{last}"), "00:11:22:33:44:55", "reachable");
    }
    probes
        // Behind it, one host that answers for itself.
        .host("10.0.0.3", FakeHost::alive())
        // On this segment, one that drops every probe. It has IPv6 as well,
        // so its hardware address is in the table three times.
        .neighbour("10.0.0.40", "00:1b:21:aa:bb:cc", "stale")
        .neighbour("fe80::21b:21ff:feaa:bbcc", "00:1b:21:aa:bb:cc", "stale")
        .neighbour("2001:db8::40", "00:1b:21:aa:bb:cc", "stale")
        // Somebody typed its hardware address in for another address, which is
        // not an answer either.
        .neighbour("10.0.0.41", "00:1b:21:aa:bb:cc", "permanent");

    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.50", "ports": ""}),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let listed: Vec<(&str, &str)> = hosts
        .iter()
        .map(|host| {
            (
                host["address"].as_str().unwrap(),
                host["via"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(listed, [("10.0.0.3", "icmp"), ("10.0.0.40", "arp")]);
    assert_eq!(
        support::evidence_for(support::host_at(&hosts, "10.0.0.3"), "mac"),
        [
            "arp: this machine's neighbour table has 10.0.0.3 at 00:11:22:33:44:55 on eth0, and 29 other address(es) at the same one: a router or a VPN may be answering for them"
        ]
    );
    assert_eq!(
        support::evidence_for(support::host_at(&hosts, "10.0.0.40"), "mac"),
        ["arp: this machine's neighbour table has 10.0.0.40 at 00:1b:21:aa:bb:cc on eth0"]
    );
    // What is not in the list is said, or the network would look empty.
    assert!(
        job.log
            .iter()
            .any(|line| line.message.starts_with("29 address(es) answered no probe")),
        "{:?}",
        job.log
    );
}

#[tokio::test]
async fn hosts_only_the_neighbour_table_knows_share_the_limit_on_announcements() {
    let (lab, probes) = support::lab(&[]).await;
    // A segment full of machines that drop every probe and answer ARP.
    for last in 1..=230u8 {
        probes.neighbour(
            &format!("10.0.0.{last}"),
            &format!("00:1b:21:aa:bb:{last:02x}"),
            "reachable",
        );
    }
    let mut events = support::Events::new(&lab.app);
    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.0/24", "ports": "", "rate": 20_000}),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(support::hosts(&lab.app, &scan_id).await.len(), 230);
    assert_eq!(
        events.of("discovery.found").len() as u64,
        crate::scan::FOUND_EVENTS,
        "the bus every window shares carries no more than a scan's share"
    );
    assert!(
        job.log
            .iter()
            .any(|line| line.message.contains("rather than in events")),
        "{:?}",
        job.log
    );
}

#[tokio::test]
async fn a_screen_is_told_to_read_the_finds_a_running_sweep_no_longer_announces() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=230u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    // This one keeps the sweep running for as long as the test needs it to.
    probes.host(
        "10.0.0.240",
        FakeHost::alive().slow(Duration::from_secs(3_600)),
    );
    let mut events = support::Events::new(&lab.app);
    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.0/24", "ports": "", "rate": 20_000}),
        )
        .await
        .unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let told = loop {
        let progress = events.of("discovery.progress");
        if let Some(told) = progress.into_iter().find(|told| told["streaming"] == false) {
            break told;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "nothing says that there is more to read than was announced"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(told["scan_id"], started["scan_id"]);
    let found = told["found"].as_u64().unwrap();
    assert!(found >= crate::scan::FOUND_EVENTS, "{told}");
    // And they can be read, while the scan is still running.
    let scan = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": started["scan_id"], "limit": 1}),
        )
        .await
        .unwrap();
    assert_eq!(scan["scan"]["state"], "running");
    assert!(
        scan["total"].as_u64().unwrap() >= found,
        "{}",
        scan["total"]
    );

    lab.app
        .rpc("jobs.cancel", json!({"id": started["job_id"]}))
        .await
        .unwrap();
    nocturne_app::jobs::wait(&lab.app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_sweep_can_be_stopped_while_it_asks_what_silent_hosts_are_called() {
    let (lab, probes) = support::lab(&[]).await;
    // Every host here is known from the neighbour table alone. The resolver
    // knows the first of them; for the others it lets the time run out, which
    // is how many a resolver says that it does not know.
    probes.host(
        "10.0.0.1",
        FakeHost::default().ptr("printer.campus.example"),
    );
    for last in 1..=40u8 {
        probes.neighbour(
            &format!("10.0.0.{last}"),
            &format!("00:1b:21:aa:bb:{last:02x}"),
            "reachable",
        );
    }
    probes.slow_resolver(Duration::from_secs(3_600));
    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.40", "ports": "", "rate": 20_000, "concurrency": 8}),
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    // The first is named and in the list, and eight more are being asked for.
    while probes.sent_of("dns").len() < 9 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "eight at a time were never asked for: {:?}",
            probes.sent_of("dns")
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        probes.most_lookups_at_once(),
        8,
        "as many at a time as the scan may probe, and no more"
    );
    let scan_id = started["scan_id"].as_str().unwrap();
    let hosts = support::hosts(&lab.app, scan_id).await;
    assert_eq!(hosts.len(), 1, "what is known already can be read already");

    lab.app
        .rpc("jobs.cancel", json!({"id": started["job_id"]}))
        .await
        .unwrap();
    let job = tokio::time::timeout(
        Duration::from_secs(60),
        nocturne_app::jobs::wait(&lab.app, started["job_id"].as_str().unwrap()),
    )
    .await
    .expect("a scan that is stopped does not wait for the resolver")
    .unwrap();
    assert_eq!(job.state, JobState::Cancelled);
    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(
        scan["scan"]["state"], "cancelled",
        "it was stopped before it was done, and says so"
    );
    assert_eq!(scan["scan"]["found"], 1);
    assert_eq!(scan["hosts"][0]["hostname"], "printer.campus.example");
    assert_eq!(scan["hosts"][0]["mac"], "00:1b:21:aa:bb:01");
}

#[tokio::test]
async fn a_find_that_is_already_in_the_inventory_is_matched_by_address_and_by_interface() {
    let (lab, probes) = support::lab(&[]).await;
    // A device on the real network: a lab device's addresses are only ever
    // matched inside its lab (`tests::crawling::a_lab_address_is_never_…`).
    let sw1 = lab
        .app
        .rpc(
            "devices.create",
            json!({"name": "SW1", "address": "10.0.0.2", "transport": "ssh", "profile": "test_ios"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // The same device also answers on a loopback address, which Nocturne only
    // knows because it collected the interface. The address it is managed at
    // is on one of its interfaces too.
    nocturne_app::collect::store(
        &lab.app,
        &sw1,
        nocturne_drivers::model::Kind::Interfaces,
        vec![
            json!({"name": "Vlan1", "ipv4": ["10.0.0.2/24"]}),
            json!({"name": "Loopback0", "ipv4": ["10.255.0.2/32"]}),
        ],
        "cli",
    )
    .unwrap();

    probes
        .host("10.0.0.2", FakeHost::alive())
        .host("10.255.0.2", FakeHost::alive())
        .host("10.0.0.3", FakeHost::alive());

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.2, 10.0.0.3, 10.255.0.2", "ports": ""}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(support::host_at(&hosts, "10.0.0.2")["device_id"], sw1);
    assert_eq!(
        support::host_at(&hosts, "10.255.0.2")["device_id"],
        sw1,
        "an address on a collected interface is the same device, not a new find"
    );
    assert_eq!(support::host_at(&hosts, "10.255.0.2")["device_name"], "SW1");
    // And each says how it was matched: by the address the device is managed
    // at, or by the interface that holds the address.
    assert_eq!(
        support::evidence_for(support::host_at(&hosts, "10.0.0.2"), "device_id"),
        ["inventory: `SW1` is in the inventory at this address"]
    );
    let by_interface = support::evidence_for(support::host_at(&hosts, "10.255.0.2"), "device_id");
    assert!(
        by_interface[0].starts_with("inventory: ") && by_interface[0].contains("Loopback0"),
        "{by_interface:?}"
    );
    assert_eq!(
        support::host_at(&hosts, "10.0.0.3")["device_id"],
        json!(null)
    );

    let only_new = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": scan_id, "only_new": true}),
        )
        .await
        .unwrap();
    let addresses: Vec<&str> = only_new["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(addresses, ["10.0.0.3"]);

    // Once the device is gone, its addresses are nobody's again.
    lab.app
        .rpc("devices.delete", json!({"ids": [sw1]}))
        .await
        .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    for address in ["10.0.0.2", "10.255.0.2"] {
        let host = support::host_at(&hosts, address);
        assert_eq!(host["device_id"], json!(null), "{address}");
        assert_eq!(host["device_name"], json!(null), "{address}");
        assert!(support::evidence_for(host, "device_id").is_empty());
    }
}

#[tokio::test]
async fn the_credentials_offered_are_the_ones_the_request_named_and_no_others() {
    let (lab, probes) = support::lab(&[]).await;
    let offered = support::snmp_credential(&lab.app, "offered", "public").await;
    let _withheld = support::snmp_credential(&lab.app, "withheld", "s3cret").await;
    probes.host(
        "10.0.0.1",
        FakeHost::alive().snmp("s3cret", support::ios_sysinfo("CORE1")),
    );

    // Named twice, it is still one credential to try.
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1", "ports": "", "snmp_credential_ids": [offered, offered]}),
    )
    .await
    .unwrap();

    let tried: Vec<String> = probes
        .sent_of("snmp")
        .into_iter()
        .map(|sent| sent.credential)
        .collect();
    assert_eq!(
        tried,
        ["public"],
        "only the credential the request named may be sent anywhere, and once"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(
        support::host_at(&hosts, "10.0.0.1")["snmp"],
        json!(null),
        "the agent only answers the credential that was not offered, so there is no SNMP"
    );
    assert!(
        probes.sent_of("tcp").is_empty() && probes.sent_of("echo").len() == 1,
        "nothing beyond the asked-for probes was sent"
    );
}

#[tokio::test]
async fn once_an_agent_has_answered_it_is_offered_no_further_credential() {
    let (lab, probes) = support::lab(&[]).await;
    let mut offered = Vec::new();
    for (name, community) in [
        ("access-ro", "acc"),
        ("campus-ro", "cam"),
        ("core-ro", "cor"),
    ] {
        offered.push(support::snmp_credential(&lab.app, name, community).await);
    }
    // It would take the third one too. That one is still a secret, and there
    // is nothing left to learn from telling it to a host nobody knows.
    probes.host(
        "10.0.0.7",
        FakeHost::alive()
            .snmp("cam", support::ios_sysinfo("SW-7"))
            .snmp("cor", support::ios_sysinfo("SW-7")),
    );

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.7", "ports": "", "snmp_credential_ids": offered}),
    )
    .await
    .unwrap();

    let tried: Vec<String> = probes
        .sent_of("snmp")
        .into_iter()
        .map(|sent| sent.credential)
        .collect();
    assert_eq!(
        tried,
        ["acc", "cam"],
        "in the order named, up to the answer"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let switch = support::host_at(&hosts, "10.0.0.7");
    assert_eq!(switch["snmp"]["credential_name"], "campus-ro");
    assert_eq!(support::evidence_for(switch, "snmp").len(), 1);
}

#[tokio::test]
async fn an_agent_that_tells_a_credential_nothing_is_asked_with_the_next_one() {
    let (lab, probes) = support::lab(&[]).await;
    let barred = support::snmp_credential(&lab.app, "billing-ro", "bil").await;
    let reader = support::snmp_credential(&lab.app, "campus-ro", "cam").await;
    // The agent lets the first one in, and its view holds nothing of what
    // describes a system: every one of the four objects is "no such object".
    probes.host(
        "10.0.0.7",
        FakeHost::alive()
            .snmp("bil", SysInfo::default())
            .snmp("cam", support::ios_sysinfo("SW-7")),
    );

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.7", "ports": "", "snmp_credential_ids": [barred, reader]}),
    )
    .await
    .unwrap();

    let hosts = support::hosts(&lab.app, &scan_id).await;
    let switch = support::host_at(&hosts, "10.0.0.7");
    assert_eq!(switch["snmp"]["sys_name"], "SW-7");
    // The credential it is added with is the one that can read it.
    assert_eq!(switch["snmp"]["credential_name"], "campus-ro");
    assert_eq!(switch["suggested"]["snmp_credential_id"], reader.as_str());
}

#[tokio::test]
async fn no_name_is_looked_up_when_the_scan_asks_for_none() {
    let (lab, probes) = support::lab(&[]).await;
    // One answers the sweep, the other only the neighbour table knows: their
    // names are asked for in two places.
    probes
        .host("10.0.0.7", FakeHost::alive().ptr("printer-7.example.net"))
        .host("10.0.0.8", FakeHost::default().ptr("ups-8.example.net"))
        .neighbour("10.0.0.8", "00:1b:21:aa:bb:cc", "reachable");
    let names = |hosts: &[Value]| -> Vec<Value> {
        ["10.0.0.7", "10.0.0.8"]
            .iter()
            .map(|address| support::host_at(hosts, address)["hostname"].clone())
            .collect()
    };

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.7-10.0.0.8", "ports": "", "resolve_names": false}),
    )
    .await
    .unwrap();
    // The resolver may be somebody else's, and a lookup tells it what is here.
    assert!(probes.sent_of("dns").is_empty());
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(names(&hosts), [json!(null), json!(null)]);

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.7-10.0.0.8", "ports": ""}),
    )
    .await
    .unwrap();
    assert_eq!(probes.sent_of("dns").len(), 2);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(
        names(&hosts),
        ["printer-7.example.net", "ups-8.example.net"]
    );
}

#[tokio::test]
async fn a_credential_without_an_snmp_community_is_refused_before_anything_is_sent() {
    let (lab, probes) = support::lab(&[]).await;
    let login = lab
        .app
        .rpc(
            "credentials.create",
            json!({"name": "cli-only", "username": "admin", "password": "pw"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    probes.host("10.0.0.1", FakeHost::alive());

    let error = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1", "snmp_credential_ids": [login]}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid");
    assert!(
        error.message.contains("no SNMP access"),
        "{}",
        error.message
    );
    assert!(
        probes.sent().is_empty(),
        "a refused scan sends nothing at all"
    );
}

#[tokio::test]
async fn a_scan_streams_its_finds_and_announces_when_it_is_done() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host("10.0.0.1", FakeHost::alive());
    let mut events = support::Events::new(&lab.app);

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.3", "ports": ""}),
    )
    .await
    .unwrap();

    let found = events.of("discovery.found");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["scan_id"], scan_id);
    assert_eq!(found[0]["host"]["address"], "10.0.0.1");

    let finished = events.of("discovery.finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["summary"]["found"], 1);
    assert_eq!(finished[0]["summary"]["probed"], 3);
    assert_eq!(finished[0]["summary"]["state"], "finished");
}

#[tokio::test]
async fn cancelling_a_scan_stops_it_sending_and_keeps_what_it_already_found() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=40u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    // Each probe takes long enough that the scan is still going when it is cancelled.
    probes.delay(Duration::from_millis(40));

    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.40", "ports": "", "concurrency": 2}),
        )
        .await
        .unwrap();
    let (scan_id, job_id) = (
        started["scan_id"].as_str().unwrap().to_string(),
        started["job_id"].as_str().unwrap().to_string(),
    );
    // Cancel in the middle, and make "the middle" a condition rather than a
    // guess at the clock: wait until the scan has found something and is
    // still going. A fixed sleep here decided both of the assertions below by
    // how busy the machine was — too slow and nothing had been found yet, too
    // fast and the scan was already over, and both read as a broken cancel.
    // The fake probe sleeps 40 ms and the scan runs two at a time, so 40
    // addresses cannot be done inside 800 ms however fast the machine is.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let scan = lab
            .app
            .rpc("discovery.scan_get", json!({"scan_id": &scan_id}))
            .await
            .unwrap();
        let found = scan["hosts"].as_array().unwrap().len();
        let sent = probes.sent_of("echo").len();
        // Half way at the outside, so that the probes still in flight when
        // the cancel lands cannot take the total to 40 either.
        if found > 0 && sent <= 20 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "waited for the scan to be underway and to have found something to keep, \
             and it never was: {found} found, {sent} of 40 probes sent, state {}",
            scan["scan"]["state"]
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        lab.app
            .rpc("jobs.cancel", json!({"id": job_id}))
            .await
            .unwrap()["cancelled"],
        true
    );
    let job = nocturne_app::jobs::wait(&lab.app, &job_id).await.unwrap();
    assert_eq!(job.state, JobState::Cancelled);

    let sent_at_cancel = probes.sent_of("echo").len();
    // The job has already reported Cancelled, so nothing more is coming; this
    // window is there to catch a cancel that only stopped the reporting and
    // left the queue draining. Widening it can only make the check stricter.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        probes.sent_of("echo").len(),
        sent_at_cancel,
        "a cancelled scan stops sending rather than draining its queue"
    );
    assert!(sent_at_cancel < 40, "it was cancelled before the end");

    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(scan["scan"]["state"], "cancelled");
    let found = scan["hosts"].as_array().unwrap().len();
    assert!(
        found > 0 && found < 40,
        "what was found before the stop is kept: {found}"
    );
    assert_eq!(scan["scan"]["found"], found as u64);
}

#[tokio::test(start_paused = true)]
async fn a_scan_that_is_stopped_counts_only_the_probes_it_sent() {
    let (lab, probes) = support::lab(&[]).await;
    // Forty addresses at once, two probes a second: nearly all of them are
    // still waiting for their turn when the scan is stopped.
    let started = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1-10.0.0.40", "ports": "", "rate": 2, "concurrency": 40}),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(1_900)).await;
    let job_id = started["job_id"].as_str().unwrap();
    lab.app
        .rpc("jobs.cancel", json!({"id": job_id}))
        .await
        .unwrap();
    nocturne_app::jobs::wait(&lab.app, job_id).await.unwrap();

    let sent = probes.sent_of("echo").len();
    assert!(
        (1..=6).contains(&sent),
        "two a second for two seconds: {sent}"
    );
    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": started["scan_id"]}))
        .await
        .unwrap();
    assert_eq!(scan["scan"]["state"], "cancelled");
    assert_eq!(
        scan["scan"]["probes_sent"], sent as u64,
        "what was still queued up was never sent, and is not on the record as sent"
    );
}

#[tokio::test(start_paused = true)]
async fn the_probe_rate_is_what_the_scan_was_given() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=20u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }

    // 20 addresses, echo only, at 10 probes a second.
    let started = tokio::time::Instant::now();
    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.20", "ports": "", "rate": 10, "concurrency": 20}),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded);
    let elapsed = started.elapsed();

    let sent = probes.sent_of("echo");
    assert_eq!(sent.len(), 20);
    assert!(
        elapsed >= Duration::from_millis(1900),
        "20 probes at 10/s cannot take less than ~2 s, took {elapsed:?}"
    );
    // No second of the scan may hold more than the rate allows.
    for window in sent.windows(11) {
        let span = window[10].at.duration_since(window[0].at);
        assert!(
            span >= Duration::from_millis(990),
            "11 probes inside {span:?} is faster than 10 per second"
        );
    }

    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(
        scan["scan"]["probes_sent"], 20,
        "the record says how many packets the scan sent"
    );
}

/// What a machine without any way to send an echo request is told.
const NO_WAY: &str =
    "this program may not send echo requests itself, and the system's `ping` program was not found";

/// The lines of a job's log that say so.
fn told_no_way(job: &nocturne_app::jobs::Job) -> Vec<&str> {
    job.log
        .iter()
        .filter(|line| line.message.contains(NO_WAY))
        .map(|line| line.level.as_str())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_machine_that_can_send_no_echo_says_so_once_and_still_finds_what_answers_otherwise() {
    let (lab, probes) = support::lab(&[]).await;
    probes
        .without_echo(NO_WAY)
        .host("10.0.0.5", FakeHost::alive().port(22, None))
        .host("10.0.0.6", FakeHost::alive())
        .neighbour("10.0.0.7", "00:1b:21:aa:bb:07", "reachable");

    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.100", "ports": "22"}),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    assert_eq!(told_no_way(&job), ["warn"], "{:?}", job.log);
    assert_eq!(
        probes.sent_of("echo").len(),
        1,
        "the first shows that no other need be tried"
    );

    let read = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(read["scan"]["state"], "finished");
    assert_eq!(read["scan"]["no_echo"], NO_WAY);
    assert_eq!(
        read["scan"]["probes_sent"], 100,
        "a connection to each, and the echo request that did not leave is not counted"
    );
    assert_eq!(read["scan"]["probed"], 100);
    let hosts = read["hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 2, "{hosts:#?}");
    assert_eq!(support::host_at(hosts, "10.0.0.5")["via"], "tcp/22");
    let silent = support::evidence_for(support::host_at(hosts, "10.0.0.7"), "alive");
    assert!(
        silent[0].starts_with(
            "arp: no echo request could be sent to it, and it ignored every other probe, but"
        ),
        "{silent:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_search_by_echo_alone_that_can_send_none_fails_with_the_reason_and_is_no_empty_network() {
    let (lab, probes) = support::lab(&[]).await;
    probes
        .without_echo(NO_WAY)
        .neighbour("10.0.0.7", "00:1b:21:aa:bb:07", "reachable");
    let mut events = support::Events::new(&lab.app);

    let started = tokio::time::Instant::now();
    let (scan_id, job) = support::scan(&lab.app, json!({"targets": "10.0.0.0/20", "ports": ""}))
        .await
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "four thousand addresses at the rate of a scan take eight seconds; nothing is sent here: {:?}",
        started.elapsed()
    );
    assert_eq!(job.state, JobState::Failed);
    let error = job.error.clone().unwrap_or_default();
    assert!(error.contains(NO_WAY), "{error}");

    let read = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    let scan = &read["scan"];
    assert_eq!(scan["state"], "failed");
    assert!(
        scan["error"].as_str().unwrap().contains(NO_WAY),
        "{scan:#?}"
    );
    assert_eq!(
        (&scan["probed"], &scan["probes_sent"]),
        (&json!(0), &json!(0))
    );
    // What this machine knew of itself is still true.
    assert_eq!(scan["found"], 1);
    let silent = support::evidence_for(&read["hosts"][0], "alive");
    assert!(
        silent[0].starts_with("arp: nothing could be sent to it, but"),
        "{silent:?}"
    );
    let finished = events.of("discovery.finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["summary"]["state"], "failed");
}

#[tokio::test(start_paused = true)]
async fn what_only_snmp_finds_is_not_said_to_have_ignored_an_echo_that_was_never_sent() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    probes.without_echo(NO_WAY).host(
        "10.0.0.8",
        FakeHost::default().snmp("public", support::ios_sysinfo("SW8")),
    );
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.8", "ports": "", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    assert_eq!(
        support::evidence_for(support::host_at(&hosts, "10.0.0.8"), "alive"),
        ["snmp: answered SNMP; no echo request could be sent, and no TCP port was tried"]
    );
}

#[tokio::test(start_paused = true)]
async fn at_the_default_of_windows_a_search_is_held_back_by_its_rate_alone() {
    use crate::settings::{DiscoverySettings, default_concurrency};
    let (lab, probes) = support::lab(&[]).await;
    let settings = || DiscoverySettings::load(&lab.app).unwrap();
    assert_eq!(
        settings().concurrency,
        default_concurrency(cfg!(windows)),
        "what nobody has chosen is the default of this system"
    );
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"concurrency": default_concurrency(true)}}),
        )
        .await
        .unwrap();
    // Nobody is there, so each address takes the whole waiting time.
    probes.delay(Duration::from_millis(settings().timeout_ms));
    let started = tokio::time::Instant::now();
    support::scan(&lab.app, json!({"targets": "10.0.0.0/21", "ports": ""}))
        .await
        .unwrap();
    let took = started.elapsed();
    let sent = probes.sent_of("echo");
    assert_eq!(sent.len(), 2046);
    // 2046 at 500 a second, and the last one's 800 ms. Sixty-four at a time
    // would take 25 seconds.
    assert!(
        (Duration::from_millis(4_800)..Duration::from_millis(5_500)).contains(&took),
        "{took:?}"
    );

    // And a number somebody has chosen stays, on every system.
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"concurrency": 48}}),
        )
        .await
        .unwrap();
    assert_eq!(settings().concurrency, 48);
}

#[tokio::test(start_paused = true)]
async fn a_resolver_is_not_asked_for_hundreds_of_names_at_once() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=200u8 {
        probes.neighbour(
            &format!("10.0.0.{last}"),
            &format!("00:1b:21:aa:bb:{last:02x}"),
            "reachable",
        );
    }
    probes.slow_resolver(Duration::from_millis(1_500));
    // What Windows starts with; a request alone may only ask for less.
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"concurrency": 400}}),
        )
        .await
        .unwrap();
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.200", "ports": ""}),
    )
    .await
    .unwrap();
    assert_eq!(support::hosts(&lab.app, &scan_id).await.len(), 200);
    assert_eq!(probes.most_lookups_at_once(), 64);
}

#[tokio::test(start_paused = true)]
async fn a_long_list_of_ports_is_tried_in_parts_at_the_rate_of_the_scan() {
    let (lab, probes) = support::lab(&[]).await;
    probes.delay(Duration::from_millis(1)).host(
        "10.0.0.5",
        FakeHost::default().port(22, None).port(1999, None),
    );
    let started = tokio::time::Instant::now();
    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.5", "icmp": false, "ports": "1-2000", "rate": 100}),
    )
    .await
    .unwrap();

    let sent = probes.sent_of("tcp");
    let ports: std::collections::BTreeSet<u16> = sent.iter().map(|sent| sent.port).collect();
    assert_eq!((sent.len(), ports.len()), (2000, 2000), "each of them once");
    assert!(
        probes.most_connections_at_once() <= 256,
        "{} connections at once to one host",
        probes.most_connections_at_once()
    );
    // At 100 a second the second half is not sent before ten seconds are over,
    // and the first half does not wait for it.
    let halfway = sent[999].at.duration_since(started);
    assert!(
        (Duration::from_secs(9)..Duration::from_secs(12)).contains(&halfway),
        "the thousandth port was tried after {halfway:?}"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let host = support::host_at(&hosts, "10.0.0.5");
    assert_eq!(host["via"], "tcp/22", "the first of the list that is open");
    assert_eq!(host["open_ports"][1]["port"], 1999);
}

#[tokio::test(start_paused = true)]
async fn the_settings_bound_what_a_request_may_ask_for() {
    let (lab, probes) = support::lab(&[]).await;
    for last in 1..=6u8 {
        probes.host(&format!("10.0.0.{last}"), FakeHost::alive());
    }
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"rate": 4, "max_hosts": 6}}),
        )
        .await
        .unwrap();

    // Asking for a faster rate than the settings allow gets the settings'.
    let started = tokio::time::Instant::now();
    support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1-10.0.0.6", "ports": "", "rate": 10_000}),
    )
    .await
    .unwrap();
    assert!(
        started.elapsed() >= Duration::from_millis(1200),
        "6 probes at the settings' 4/s take at least 1.25 s, took {:?}",
        started.elapsed()
    );

    // Asking for more addresses than the settings allow is refused.
    let error = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.0/24", "max_hosts": 60_000}),
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("at most 6"), "{}", error.message);
}

#[tokio::test]
async fn settings_are_declared_with_the_documented_defaults_and_clamped() {
    let (lab, _probes) = support::lab(&[]).await;
    let stored = lab
        .app
        .rpc("settings.get", json!({"section": "discovery"}))
        .await
        .unwrap();
    assert_eq!(
        stored,
        json!({
            "max_hosts": 4096,
            "rate": 500,
            "concurrency": if cfg!(windows) { 400 } else { 64 },
            "timeout_ms": 800,
            "ports": "22,23,80,443,161,8291",
            "allow_public": false,
            "never_scan": [],
            "keep_scans": 20,
            "max_crawl_depth": 3,
        })
    );

    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {
                "rate": 0, "concurrency": 0, "max_hosts": 10_000_000, "timeout_ms": 1, "keep_scans": 0,
            }}),
        )
        .await
        .unwrap();
    let settings = crate::settings::DiscoverySettings::load(&lab.app).unwrap();
    assert_eq!(settings.rate, 1);
    assert_eq!(settings.concurrency, 1);
    assert_eq!(settings.max_hosts, 65_536);
    assert_eq!(settings.timeout_ms, 50);
    // A longer wait sends nothing more, so a request may ask for one.
    let patient = crate::model::ScanRequest {
        timeout_ms: 5_000,
        rate: 50,
        ..Default::default()
    };
    let limits = settings.limits(&patient);
    assert_eq!((limits.timeout_ms, limits.rate), (5_000, 1));
    assert_eq!(settings.keep_scans, 1);

    // Nor does a slip of the finger the other way open the floodgates.
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {
                "rate": 1_000_000, "concurrency": 1_000_000, "timeout_ms": 1_000_000,
                "keep_scans": 1_000_000, "max_crawl_depth": 1_000,
            }}),
        )
        .await
        .unwrap();
    let settings = crate::settings::DiscoverySettings::load(&lab.app).unwrap();
    assert_eq!(settings.rate, 20_000);
    assert_eq!(settings.concurrency, 512);
    assert_eq!(settings.timeout_ms, 30_000);
    assert_eq!(settings.keep_scans, 200);
    assert_eq!(settings.max_crawl_depth, 8);
}

#[tokio::test]
async fn a_write_that_would_leave_the_limits_unreadable_is_refused() {
    let (lab, _probes) = support::lab(&[]).await;
    let write = |value: serde_json::Value| {
        lab.app.rpc(
            "settings.set",
            json!({"section": "discovery", "value": value}),
        )
    };
    write(json!({"never_scan": ["10.9.0.0/16"], "rate": 100}))
        .await
        .unwrap();
    for (value, why) in [
        // Text where a list belongs, as a hand would type it.
        (json!({"never_scan": "10.9.0.0/16"}), "sequence"),
        (json!({"never_scan": ["10.9.0.0/99"]}), "10.9.0.0/99"),
        (json!({"rate": "fast"}), "fast"),
        (json!({"rate": -1}), "-1"),
        (json!({"ports": "22,ftelp"}), "ftelp"),
    ] {
        let refused = write(value.clone()).await.unwrap_err();
        assert_eq!(refused.code, "invalid", "{value}");
        assert!(
            refused.message.contains(why),
            "{value}: {}",
            refused.message
        );
    }
    let stored = lab
        .app
        .rpc("settings.get", json!({"section": "discovery"}))
        .await
        .unwrap();
    assert_eq!(stored["never_scan"], json!(["10.9.0.0/16"]));
    assert_eq!(stored["rate"], 100);
}

#[tokio::test]
async fn limits_that_cannot_be_read_stop_a_scan_instead_of_letting_it_loose() {
    let (lab, probes) = support::lab(&["SW1"]).await;
    // As stored before writes were checked: one value of the wrong kind next
    // to a list of what must never be probed.
    lab.app
        .store()
        .kv_set(
            "settings.discovery",
            &json!({"never_scan": ["10.9.0.0/16"], "rate": "fast", "keep_scans": 200}),
        )
        .unwrap();
    for id in 0..30 {
        let scan = crate::model::Scan {
            id: format!("kept-{id}"),
            state: "finished".into(),
            ..Default::default()
        };
        crate::db::put_scan(&lab.app, &scan).unwrap();
    }

    for (method, params) in [
        (
            "discovery.scan",
            json!({"targets": "10.9.0.5", "ports": ""}),
        ),
        (
            "discovery.crawl",
            json!({"seed_device_ids": [lab.id("SW1")]}),
        ),
    ] {
        let refused = lab.app.rpc(method, params).await.unwrap_err();
        assert_eq!(refused.code, "invalid", "{method}");
        assert!(
            refused.message.contains("none can start") && refused.message.contains("fast"),
            "{method}: {}",
            refused.message
        );
    }
    assert_eq!(probes.sent(), []);
    assert_eq!(
        crate::db::prune(&lab.app).unwrap(),
        0,
        "nor is a scan let go of while nobody knows how many to keep"
    );
}

#[tokio::test]
async fn a_long_list_of_targets_is_named_in_short_and_recorded_in_full() {
    let (lab, _probes) = support::lab(&[]).await;
    let targets = (1..=120)
        .map(|last| format!("10.0.0.{last}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": targets, "ports": "", "rate": 20_000}),
    )
    .await
    .unwrap();
    assert!(
        job.title.starts_with("Scanning 10.0.0.1 10.0.0.2 ")
            && job.title.ends_with("… (120 addresses)")
            && job.title.chars().count() < 200,
        "{}",
        job.title
    );
    let audits = support::audit_entries(&lab.app, "discovery.scan");
    assert_eq!(audits.len(), 1);
    let (message, body) = &audits[0];
    assert!(
        message.chars().count() < 200 && !message.contains('\n'),
        "{message}"
    );
    assert_eq!(body["targets"], targets, "nothing of it is lost");
    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    assert_eq!(scan["scan"]["targets"], targets);
}

#[tokio::test]
async fn scans_are_listed_searchable_deletable_and_pruned() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    probes
        .host(
            "10.0.0.1",
            FakeHost::alive()
                .snmp("public", support::ios_sysinfo("CORE1"))
                .ptr("core1.campus.example"),
        )
        .host("10.0.0.2", FakeHost::alive().ptr("printer.campus.example"));
    lab.app
        .rpc(
            "settings.set",
            json!({"section": "discovery", "value": {"keep_scans": 2}}),
        )
        .await
        .unwrap();

    let mut ids = Vec::new();
    for _ in 0..3 {
        let (scan_id, _) = support::scan(
            &lab.app,
            json!({"targets": "10.0.0.1-10.0.0.2", "ports": "", "snmp_credential_ids": [community]}),
        )
        .await
        .unwrap();
        ids.push(scan_id);
    }

    let listed = lab.app.rpc("discovery.scans", json!({})).await.unwrap();
    let kept: Vec<&str> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|scan| scan["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        kept,
        [&ids[2], &ids[1]],
        "keep_scans = 2 keeps the newest two, and the newest is listed first"
    );

    // The oldest scan's finds went with it.
    assert_eq!(
        lab.app
            .rpc("discovery.scan_get", json!({"scan_id": ids[0]}))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );

    let searched = lab
        .app
        .rpc(
            "discovery.scan_get",
            json!({"scan_id": ids[2], "query": "printer"}),
        )
        .await
        .unwrap();
    let addresses: Vec<&str> = searched["hosts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(addresses, ["10.0.0.2"]);

    assert_eq!(
        lab.app
            .rpc("discovery.scan_delete", json!({"scan_ids": [ids[2]]}))
            .await
            .unwrap()["deleted"],
        1
    );
    assert_eq!(
        lab.app
            .rpc("discovery.scans", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn a_scan_with_no_way_to_find_anything_is_refused() {
    let (lab, _probes) = support::lab(&[]).await;
    let error = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1", "icmp": false, "ports": ""}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid");
    assert!(
        error.message.contains("no way to find"),
        "{}",
        error.message
    );

    let error = lab
        .app
        .rpc(
            "discovery.scan",
            json!({"targets": "10.0.0.1", "ports": "not-a-port"}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "invalid");
}

#[tokio::test]
async fn an_ssh_banner_identifies_a_device_that_does_not_answer_snmp() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host(
        "10.0.0.5",
        FakeHost::alive().port(22, Some("SSH-2.0-TestIOS")),
    );

    let (scan_id, _) = support::scan(&lab.app, json!({"targets": "10.0.0.5", "ports": "22"}))
        .await
        .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let found = support::host_at(&hosts, "10.0.0.5");
    assert_eq!(found["profile"]["id"], "test_ios");
    assert_eq!(found["profile"]["method"], "banner");
    assert!(
        found["profile"]["evidence"]
            .as_str()
            .unwrap()
            .contains("SSH-2.0-TestIOS")
    );
}

#[tokio::test]
async fn what_an_ssh_server_says_on_another_port_is_never_put_down_to_port_22() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host(
        "10.0.0.5",
        FakeHost::alive().port(2222, Some("SSH-2.0-TestIOS")),
    );

    let (scan_id, _) = support::scan(&lab.app, json!({"targets": "10.0.0.5", "ports": "22,2222"}))
        .await
        .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let found = support::host_at(&hosts, "10.0.0.5");
    assert_eq!(
        support::evidence_for(found, "open_ports"),
        ["tcp/2222: port 2222 is open and said `SSH-2.0-TestIOS`"]
    );
    assert_eq!(found["ssh_banner"], json!(null));
    assert_eq!(
        found["suggested"]["transport"], "none",
        "a login would go to port 22, and nothing answered there"
    );
}

#[tokio::test]
async fn what_port_22_says_is_an_ssh_banner_only_when_it_is_one() {
    let (lab, probes) = support::lab(&[]).await;
    probes.host(
        "10.0.0.6",
        FakeHost::alive().port(22, Some("421 too many connections")),
    );
    let (scan_id, _) = support::scan(&lab.app, json!({"targets": "10.0.0.6", "ports": "22"}))
        .await
        .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let found = support::host_at(&hosts, "10.0.0.6");
    assert_eq!(found["ssh_banner"], json!(null));
    assert!(support::evidence_for(found, "ssh_banner").is_empty());
    assert_eq!(
        support::evidence_for(found, "open_ports"),
        ["tcp/22: port 22 is open and said `421 too many connections`"],
        "what it did say is kept"
    );
}

#[tokio::test]
async fn an_unknown_banner_and_a_known_port_are_not_turned_into_a_device_type() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    probes.host(
        "10.0.0.6",
        FakeHost::alive()
            // The ports a well-known vendor uses, and an SNMP agent that
            // describes a platform no profile knows.
            .port(22, Some("SSH-2.0-Unlisted_1.2"))
            .port(8291, None)
            .snmp(
                "public",
                SysInfo {
                    sys_descr: Some("Some Unlisted OS 1.2".into()),
                    sys_object_id: Some("1.3.6.1.4.1.6527001.1".into()),
                    sys_name: Some("edge-1".into()),
                    uptime_s: Some(42),
                },
            ),
    );

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.6", "ports": "22,8291", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let found = support::host_at(&hosts, "10.0.0.6");
    assert_eq!(
        found["profile"],
        json!(null),
        "no profile's detect rules matched, so there is no device type"
    );
    assert_eq!(found["suggested"]["role"], "", "a role is never guessed");
    assert_eq!(
        found["suggested"]["name"], "edge-1",
        "the device's own sysName is still its name"
    );
    assert_eq!(found["snmp"]["sys_descr"], "Some Unlisted OS 1.2");
}

#[tokio::test]
async fn the_community_that_answered_appears_in_nothing_a_user_can_read() {
    const SECRET: &str = "s3cr3t-c0mmun1ty";
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", SECRET).await;
    probes.host(
        "10.0.0.1",
        FakeHost::alive()
            .port(22, Some("SSH-2.0-TestIOS"))
            .snmp(SECRET, support::ios_sysinfo("CORE1")),
    );
    let mut events = support::Events::new(&lab.app);

    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.1", "ports": "22", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    lab.app
        .rpc("discovery.add", json!({"scan_id": scan_id, "all": true}))
        .await
        .unwrap();

    // Everything a person, a log reader or a model could get at.
    let scan = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    let devices = lab.app.rpc("devices.list", json!({})).await.unwrap();
    let audit = lab.app.rpc("audit.list", json!({})).await.unwrap();
    let mut readable = vec![
        serde_json::to_string(&scan).unwrap(),
        serde_json::to_string(&devices).unwrap(),
        serde_json::to_string(&audit).unwrap(),
        serde_json::to_string(&job).unwrap(),
    ];
    readable.extend(
        events
            .drain()
            .iter()
            .map(|event| serde_json::to_string(event).unwrap()),
    );
    for text in &readable {
        assert!(
            !text.contains(SECRET),
            "the community leaked into something readable:\n{text}"
        );
    }
    // What is kept is which credential answered, by id and by name.
    assert_eq!(scan["hosts"][0]["snmp"]["credential_id"], community);
    assert_eq!(scan["hosts"][0]["snmp"]["credential_name"], "campus-ro");
}

/// The sources a find's evidence may name: a probe that was sent, a table, a
/// record, the person, the address itself, or the fallback.
const SOURCES: &[&str] = &[
    "icmp",
    "tcp",
    "snmp",
    "arp",
    "neighbor",
    "dns",
    "oui",
    "inventory",
    "lab",
    "settings",
    "user",
    "address",
    "default",
];

fn sources_of(host: &serde_json::Value) -> Vec<String> {
    host["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["source"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_name_nothing_gave_rests_on_the_address_and_no_line_cites_a_probe_never_sent() {
    let (lab, probes) = support::lab(&[]).await;
    // It ignores echo requests and accepts a connection on 443; nothing names it.
    probes.host("10.0.0.3", FakeHost::default().port(443, None));

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.3", "icmp": false, "ports": "443"}),
    )
    .await
    .unwrap();
    assert!(
        probes.sent_of("echo").is_empty(),
        "no echo request was sent"
    );
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let host = support::host_at(&hosts, "10.0.0.3");
    assert_eq!(host["via"], "tcp/443");
    assert_eq!(
        support::evidence_for(host, "suggested.name"),
        ["address: nothing named it, so the address is the name"]
    );
    // Neither 22 nor 23 was tried, so nothing may say they are closed.
    let transport = support::evidence_for(host, "suggested.transport");
    assert_eq!(transport.len(), 1, "{transport:?}");
    assert!(
        transport[0].starts_with("default: ") && transport[0].contains("was tried"),
        "{transport:?}"
    );
    for source in sources_of(host) {
        assert_ne!(source, "icmp", "no echo request was sent: {host:#}");
        let base = source.split('/').next().unwrap_or_default();
        assert!(
            SOURCES.contains(&base),
            "`{source}` is not a source: {host:#}"
        );
    }
}

#[tokio::test]
async fn what_the_suggested_transport_rests_on_is_the_ports_that_were_tried() {
    let (lab, probes) = support::lab(&[]).await;
    probes
        // SSH open: its banner names the device type too.
        .host(
            "10.0.0.5",
            FakeHost::default().port(22, Some("SSH-2.0-TestIOS")),
        )
        // Both tried, both closed.
        .host("10.0.0.6", FakeHost::default().port(443, None))
        // Telnet open, SSH closed.
        .host("10.0.0.7", FakeHost::default().port(23, None));

    let (scan_id, _) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.5-10.0.0.7", "icmp": false, "ports": "22,23,443"}),
    )
    .await
    .unwrap();
    let hosts = support::hosts(&lab.app, &scan_id).await;

    let ssh = support::host_at(&hosts, "10.0.0.5");
    assert_eq!(
        support::evidence_for(ssh, "suggested.transport"),
        ["tcp/22: port 22 is open"]
    );
    let profile = support::evidence_for(ssh, "profile");
    assert!(
        profile[0].starts_with("tcp/22: "),
        "the device type rests on what port 22 volunteered: {profile:?}"
    );
    assert_eq!(ssh["profile"]["method"], "banner");

    let closed = support::evidence_for(support::host_at(&hosts, "10.0.0.6"), "suggested.transport");
    assert!(
        closed[0].starts_with("tcp: ")
            && closed[0].contains("neither port 22 nor port 23 accepted"),
        "{closed:?}"
    );
    let telnet = support::evidence_for(support::host_at(&hosts, "10.0.0.7"), "suggested.transport");
    assert!(
        telnet[0].starts_with("tcp/23: ") && telnet[0].contains("port 22 did not accept"),
        "{telnet:?}"
    );
}

#[tokio::test]
async fn a_sweep_with_snmp_credentials_finds_a_host_that_answers_only_snmp() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;
    // Echo and TCP filtered, SNMP open: a printer, a UPS, a switch behind an ACL.
    probes.host(
        "10.0.0.7",
        FakeHost::default().snmp("public", support::ios_sysinfo("UPS-7")),
    );

    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.6-10.0.0.8", "ports": "22", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);

    let read = lab
        .app
        .rpc("discovery.scan_get", json!({"scan_id": scan_id}))
        .await
        .unwrap();
    let hosts = read["hosts"].as_array().unwrap().clone();
    let addresses: Vec<&str> = hosts
        .iter()
        .map(|host| host["address"].as_str().unwrap())
        .collect();
    assert_eq!(addresses, ["10.0.0.7"]);
    let ups = support::host_at(&hosts, "10.0.0.7");
    assert_eq!(ups["alive"], true);
    assert_eq!(ups["via"], "snmp");
    assert_eq!(ups["rtt_ms"], json!(null), "nothing measured a time");
    assert_eq!(ups["snmp"]["sys_name"], "UPS-7");
    let alive = support::evidence_for(ups, "alive");
    assert_eq!(alive.len(), 1, "{alive:?}");
    assert!(
        alive[0].starts_with("snmp: answered SNMP")
            && alive[0].contains("neither an echo request nor a connection"),
        "{alive:?}"
    );

    // Every address was asked once over SNMP, and each GET counts as a probe.
    assert_eq!(probes.sent_of("snmp").len(), 3);
    assert_eq!(read["scan"]["probes_sent"], 9, "3 echo + 3 TCP + 3 SNMP");

    // With SNMP to ask, a sweep without echo requests or ports can find
    // something, so it is no longer refused.
    let (scan_id, job) = support::scan(
        &lab.app,
        json!({"targets": "10.0.0.7", "icmp": false, "ports": "", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let hosts = support::hosts(&lab.app, &scan_id).await;
    let ups = support::host_at(&hosts, "10.0.0.7");
    assert_eq!(ups["via"], "snmp");
    assert!(
        support::evidence_for(ups, "alive")[0].contains("no echo request was sent"),
        "{:?}",
        support::evidence_for(ups, "alive")
    );
}

#[tokio::test(start_paused = true)]
async fn snmp_on_every_address_is_paced_like_every_other_probe() {
    let (lab, probes) = support::lab(&[]).await;
    let community = support::snmp_credential(&lab.app, "campus-ro", "public").await;

    // Ten addresses, SNMP only, at 5 probes a second.
    let started = tokio::time::Instant::now();
    let (_scan_id, job) = support::scan(
        &lab.app,
        json!({
            "targets": "10.0.0.1-10.0.0.10", "icmp": false, "ports": "",
            "snmp_credential_ids": [community], "rate": 5, "concurrency": 10,
        }),
    )
    .await
    .unwrap();
    assert_eq!(job.state, JobState::Succeeded, "{:?}", job.error);
    let sent = probes.sent_of("snmp");
    assert_eq!(sent.len(), 10);
    assert!(
        started.elapsed() >= Duration::from_millis(1750),
        "10 GETs at 5/s cannot take less than ~2 s, took {:?}",
        started.elapsed()
    );
    for window in sent.windows(6) {
        let span = window[5].at.duration_since(window[0].at);
        assert!(
            span >= Duration::from_millis(990),
            "6 GETs inside {span:?} is faster than 5 per second"
        );
    }
}
