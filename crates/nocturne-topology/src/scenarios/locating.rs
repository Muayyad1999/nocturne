//! `locate.host`: which switch port is this plugged into, and how we know.

use nocturne_app::App;
use nocturne_app::error::AppResult;
use nocturne_drivers::model::Kind;

use super::*;
use crate::locate::{self, Located, Params};

const HOST_MAC: &str = "00:1b:21:aa:00:55";
const HOST_IP: &str = "10.1.10.55";

/// A core switch and two access switches. The host is on ACC01 Gi1/0/5; the
/// core and ACC02 only see the MAC on their trunks.
struct Campus3 {
    app: App,
    core: String,
    acc1: String,
    acc2: String,
}

fn three_switches() -> Campus3 {
    let app = app();
    let core = device(&app, "CORE1", "10.1.10.1", "core", "HQ");
    let acc1 = device(&app, "ACC01", "10.1.10.11", "access", "HQ");
    let acc2 = device(&app, "ACC02", "10.1.10.12", "access", "HQ");

    store(
        &app,
        &core,
        vec![
            (
                Kind::Neighbors,
                vec![
                    neighbor("Gi1/0/1", "ACC01", "Gi1/0/48", "lldp"),
                    neighbor("Gi1/0/2", "ACC02", "Gi1/0/48", "lldp"),
                ],
            ),
            (
                Kind::Interfaces,
                vec![
                    trunk("Gi1/0/1", 1_000_000_000),
                    trunk("Gi1/0/2", 1_000_000_000),
                    routed("Vlan10", "10.1.10.1/24"),
                ],
            ),
            (Kind::Arp, vec![arp_entry(HOST_IP, HOST_MAC, "Vlan10")]),
            (Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/1", 10)]),
        ],
    );
    store(
        &app,
        &acc1,
        vec![
            (
                Kind::Neighbors,
                vec![neighbor("Gi1/0/48", "CORE1", "Gi1/0/1", "lldp")],
            ),
            (
                Kind::Interfaces,
                vec![trunk("Gi1/0/48", 1_000_000_000), access_port("Gi1/0/5", 10)],
            ),
            (
                Kind::MacTable,
                vec![
                    mac_entry(HOST_MAC, "Gi1/0/5", 10),
                    mac_entry(HOST_MAC, "Gi1/0/48", 10),
                ],
            ),
        ],
    );
    store(
        &app,
        &acc2,
        vec![
            (
                Kind::Neighbors,
                vec![neighbor("Gi1/0/48", "CORE1", "Gi1/0/2", "lldp")],
            ),
            (Kind::Interfaces, vec![trunk("Gi1/0/48", 1_000_000_000)]),
            (Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/48", 10)]),
        ],
    );
    Campus3 {
        app,
        core,
        acc1,
        acc2,
    }
}

async fn ask(app: &App, query: &str) -> AppResult<Located> {
    let query = query.to_string();
    locate::locate(
        app,
        &Params {
            query,
            lab_id: None,
        },
    )
    .await
}

async fn locate(app: &App, query: &str) -> Located {
    ask(app, query).await.expect("the search runs")
}

#[tokio::test]
async fn an_ip_is_followed_through_arp_to_the_edge_port() {
    let net = three_switches();
    let found = locate(&net.app, HOST_IP).await;
    assert_eq!(found.mac.as_deref(), Some("00:1b:21:aa:00:55"));
    assert_eq!(found.ip.as_deref(), Some(HOST_IP));
    assert_eq!(found.locations.len(), 4, "{:#?}", found.locations);

    let best = found.best.expect("a best port");
    let chosen = &found.locations[best];
    assert_eq!(chosen.device, "ACC01");
    assert_eq!(chosen.interface, "GigabitEthernet1/0/5");
    assert_eq!(chosen.kind, "access");
    assert_eq!(chosen.vlan, Some(10));
    assert_eq!(chosen.macs_on_port, 1);
    assert_eq!(chosen.device_id, net.acc1);

    // Everything else is a trunk or an uplink, and is reported as the path.
    let others: Vec<&str> = found
        .locations
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != best)
        .map(|(_, location)| location.kind.as_str())
        .collect();
    assert_eq!(
        others,
        ["uplink", "uplink", "uplink"],
        "{:#?}",
        found.locations
    );

    let how = found.how.join("\n");
    assert!(
        how.contains("is at 00:1b:21:aa:00:55 in the ARP table of CORE1"),
        "{how}"
    );
    assert!(how.contains("in the MAC table of 4 ports"), "{how}");
    assert!(
        how.contains("ACC01 GigabitEthernet1/0/5 is the answer"),
        "{how}"
    );
    assert!(
        how.contains("path frames take to reach it, not where it is plugged in"),
        "{how}"
    );
    let _ = (&net.core, &net.acc2);
}

#[tokio::test]
async fn a_mac_in_any_notation_finds_the_same_port() {
    let net = three_switches();
    for query in [
        "00:1b:21:aa:00:55",
        "001b.21aa.0055",
        "00-1B-21-AA-00-55",
        "001b21aa0055",
    ] {
        let found = locate(&net.app, query).await;
        let best = found.best.expect("a best port");
        assert_eq!(
            (
                found.locations[best].device.as_str(),
                found.locations[best].interface.as_str()
            ),
            ("ACC01", "GigabitEthernet1/0/5"),
            "{query}"
        );
        assert_eq!(found.ip.as_deref(), Some(HOST_IP), "{query}");
        assert!(found.how[0].contains("read as the MAC address"), "{query}");
    }
}

#[tokio::test]
async fn a_port_with_many_macs_is_not_the_answer() {
    let net = three_switches();
    // ACC02 learns the MAC on an unconfigured port that carries 40 others.
    let mut rows = vec![
        mac_entry(HOST_MAC, "Gi1/0/48", 10),
        mac_entry(HOST_MAC, "Gi1/0/24", 10),
    ];
    for index in 0..40u16 {
        rows.push(mac_entry(
            &format!("00:1b:21:bb:{:02x}:{:02x}", index / 256, index % 256),
            "Gi1/0/24",
            10,
        ));
    }
    store(&net.app, &net.acc2, vec![(Kind::MacTable, rows)]);

    let found = locate(&net.app, HOST_IP).await;
    let best = found.best.expect("a best port");
    assert_eq!(found.locations[best].device, "ACC01");
    let crowded = found
        .locations
        .iter()
        .find(|location| location.interface == "GigabitEthernet1/0/24")
        .expect("the crowded port is still listed");
    assert_eq!(crowded.kind, "trunk");
    assert!(
        crowded.why.contains("41 MAC addresses are learnt here"),
        "{}",
        crowded.why
    );
}

#[tokio::test]
async fn with_no_edge_port_the_best_guess_says_it_is_a_guess() {
    let net = three_switches();
    // ACC01 forgets its access port: the MAC is only on trunks now.
    store(
        &net.app,
        &net.acc1,
        vec![(Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/48", 10)])],
    );
    let found = locate(&net.app, HOST_IP).await;
    let best = found.best.expect("a best guess");
    assert_eq!(found.locations[best].kind, "uplink");
    let how = found.how.join("\n");
    assert!(
        how.contains("best guess, not an answer") && how.contains("collect `neighbors`"),
        "{how}"
    );
}

#[tokio::test]
async fn an_address_with_no_arp_entry_says_what_to_collect() {
    let net = three_switches();
    let error = ask(&net.app, "10.1.10.200").await.unwrap_err();
    assert_eq!(error.code, "not_found");
    assert!(
        error.message.contains("no collected ARP table") && error.message.contains("`arp`"),
        "{error}"
    );
    assert_eq!(error.details.as_ref().expect("details")["step"], "arp");

    // A MAC nobody has seen is not an error: it is an answer with no locations.
    let found = locate(&net.app, "00:1b:21:ff:ff:ff").await;
    assert!(found.locations.is_empty() && found.best.is_none());
    assert!(
        found
            .how
            .iter()
            .any(|step| step.contains("is in no collected MAC table")
                && step.contains("`mac_table`")),
        "{:#?}",
        found.how
    );
}

#[tokio::test]
async fn a_device_name_finds_where_that_device_is_plugged_in() {
    let net = three_switches();
    store(
        &net.app,
        &net.acc1,
        vec![(
            Kind::Interfaces,
            vec![
                trunk("Gi1/0/48", 1_000_000_000),
                access_port("Gi1/0/5", 10),
                serde_json::json!({"name": "Vlan1", "mac": "00:1b:21:ac:c0:01"}),
            ],
        )],
    );
    store(
        &net.app,
        &net.core,
        vec![(
            Kind::MacTable,
            vec![
                mac_entry(HOST_MAC, "Gi1/0/1", 10),
                mac_entry("00:1b:21:ac:c0:01", "Gi1/0/1", 1),
            ],
        )],
    );

    let found = locate(&net.app, "ACC01").await;
    assert_eq!(found.mac.as_deref(), Some("00:1b:21:ac:c0:01"));
    let how = found.how.join("\n");
    assert!(
        how.contains("is the device ACC01 in the inventory"),
        "{how}"
    );
    assert!(
        found
            .locations
            .iter()
            .any(|location| location.device == "CORE1"
                && location.interface == "GigabitEthernet1/0/1"),
        "{:#?}",
        found.locations
    );

    // Anything that is neither an address nor a device is refused plainly.
    let error = ask(&net.app, "printer-upstairs").await.unwrap_err();
    assert_eq!(error.code, "not_found");
    assert!(error.message.contains("does not resolve names"), "{error}");
    assert_eq!(ask(&net.app, "  ").await.unwrap_err().code, "invalid");
}

#[tokio::test]
async fn ports_that_are_equally_likely_are_named_in_the_order_of_their_switches() {
    let app = app();
    // Added in another order, and with ids that are random.
    for (host, name) in ["ACC10", "ACC2", "acc7", "ACC1", "ACC3", "ACC9"]
        .into_iter()
        .enumerate()
    {
        let id = device(&app, name, &format!("10.1.10.{host}"), "access", "HQ");
        store(
            &app,
            &id,
            vec![
                (Kind::Interfaces, vec![access_port("Gi1/0/5", 10)]),
                (Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/5", 10)]),
            ],
        );
    }
    let found = locate(&app, HOST_MAC).await;
    let switches: Vec<&str> = found
        .locations
        .iter()
        .map(|location| location.device.as_str())
        .collect();
    assert_eq!(switches, ["ACC1", "ACC2", "ACC3", "acc7", "ACC9", "ACC10"]);
    assert_eq!(found.best, Some(0));
}

#[tokio::test]
async fn the_vendor_of_the_card_is_reported() {
    let net = three_switches();
    let found = locate(&net.app, HOST_IP).await;
    // 00:1b:21 is a real IEEE assignment, so the registry has a name for it.
    assert!(found.vendor.is_some(), "{found:#?}");
}

/// A page that shows forty rows asks once, and one address nobody knows is
/// that row's answer, not the end of the other thirty-nine.
#[tokio::test]
async fn many_hosts_are_found_in_one_call_and_one_unknown_spoils_no_other() {
    let net = three_switches();
    let rows = net
        .app
        .rpc(
            "locate.hosts",
            serde_json::json!({"queries": [HOST_IP, "10.99.0.1", HOST_MAC]}),
        )
        .await
        .unwrap();
    let one = net
        .app
        .rpc("locate.host", serde_json::json!({"query": HOST_IP}))
        .await
        .unwrap();
    assert_eq!(rows[0]["found"], one, "the same rule answers both");
    assert_eq!(rows[1]["query"], "10.99.0.1");
    assert_eq!(rows[1]["error"]["code"], "not_found");
    assert_eq!(rows[1]["error"]["details"]["step"], "arp");
    assert!(rows[1].get("found").is_none());
    let best = rows[2]["found"]["best"].as_u64().unwrap() as usize;
    assert_eq!(
        rows[2]["found"]["locations"][best]["device_id"], net.acc1,
        "{rows:#}"
    );

    let many = vec![HOST_IP; locate::MOST_QUERIES + 1];
    let refused = net
        .app
        .rpc("locate.hosts", serde_json::json!({"queries": many}))
        .await
        .unwrap_err();
    assert!(refused.message.contains("1000 at most"), "{refused:?}");
}

/// An address changes hands. Whoever builds on the answer has to see how old
/// the word of the router is, and that another one disagrees.
#[tokio::test]
async fn who_had_an_address_comes_with_its_age_and_with_what_others_say() {
    let net = three_switches();
    let now = nocturne_app::util::now_ms();
    let put = |device: &str, mac: &str, days: i64| {
        let rows = vec![arp_entry(HOST_IP, mac, "Vlan10")];
        store(&net.app, device, vec![(Kind::Arp, rows)]);
        let mut stored = nocturne_app::collect::latest(&net.app, device, Kind::Arp)
            .expect("the store answers")
            .expect("a table");
        stored.collected_at = now - days * 86_400_000;
        net.app
            .store()
            .put("collected.arp", device, &stored)
            .expect("stored");
    };
    put(&net.core, HOST_MAC, 2);
    put(&net.acc1, "00:1b:21:aa:00:99", 9);
    put(&net.acc2, HOST_MAC, 3);

    let found = locate(&net.app, HOST_IP).await;
    assert_eq!(found.mac.as_deref(), Some(HOST_MAC));
    assert_eq!(found.mac_at, Some(now - 2 * 86_400_000));
    let others: Vec<(&str, i64)> = found
        .other_macs
        .iter()
        .map(|other| (other.mac.as_str(), other.at))
        .collect();
    assert_eq!(others, [("00:1b:21:aa:00:99", now - 9 * 86_400_000)]);

    // A MAC address asked for is what it is, and no router had to say so.
    let found = locate(&net.app, HOST_MAC).await;
    assert_eq!((found.mac_at, found.other_macs.len()), (None, 0));
}
