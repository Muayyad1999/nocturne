//! Real RouterOS, as it was recorded.
//!
//! `fixtures/routeros-*.snmp` are the answers of RouterOS 6.49.17 and 7.16.2
//! (Cloud Hosted Router in a virtual machine, 1 January 2027), each with a
//! bridge that filters VLANs: `trunk1` is tagged in VLANs 10 and 20, `access1`
//! is in 10 and `access2` in 20. The agent here behaves as the real one did
//! while it was recorded, in the two ways that no recording shows.

use nocturne_snmp::Oid;
use pretty_assertions::assert_eq;

use super::*;
use crate::collect;

const RECORDED: [(&str, &str); 2] = [
    ("6.49.17", include_str!("fixtures/routeros-6.49.17.snmp")),
    ("7.16.2", include_str!("fixtures/routeros-7.16.2.snmp")),
];

fn oid(object: &str) -> Oid {
    object.parse().unwrap()
}

/// The router that gave these answers, and how it gives them.
async fn router(mib: &Mib) -> Setup {
    let setup = with_profile(mib, "mikrotik_routeros").await;
    let agent = setup.host.agent();
    agent.stumble_over(oid(oids::DOT1Q_VLAN_STATIC_TABLE).parent().unwrap(), 4);
    // Shorter than the quarter of a minute it takes the real one to forget.
    agent.doze_over(
        oid(oids::DOT1Q_TP_FDB_TABLE),
        Duration::from_secs(4),
        Duration::from_millis(200),
    );
    setup
}

/// The stations that were heard on the three ports.
fn heard(vlans: [Option<u64>; 3]) -> Vec<Entry> {
    let [untagged, ten, twenty] = vlans;
    vec![
        entry(untagged, "02:00:00:00:b0:01", "trunk1"),
        entry(untagged, "02:00:00:00:c0:53", "trunk1"),
        entry(ten, "02:00:00:00:c0:31", "access1"),
        entry(ten, "02:00:00:00:c0:51", "trunk1"),
        entry(twenty, "02:00:00:00:c0:41", "access2"),
        entry(twenty, "02:00:00:00:c0:52", "trunk1"),
    ]
}

/// The columns `keys` of the rows of a stored kind.
async fn columns(setup: &Setup, kind: &str, keys: [&str; 3]) -> Vec<[Json; 3]> {
    let stored = setup.stored(kind).await;
    let rows = stored["rows"].as_array().unwrap();
    rows.iter()
        .map(|row| keys.map(|key| row[key].clone()))
        .collect()
}

#[tokio::test]
async fn every_table_of_a_real_router_is_read_or_said_to_be_absent() {
    for (version, answers) in RECORDED {
        let setup = router(&Mib::recorded(answers)).await;
        let outcome = setup.collect(json!([])).await;
        assert_eq!(
            outcome["collected"],
            json!([
                "facts",
                "interfaces",
                "neighbors",
                "mac_table",
                "arp",
                "routes",
                "inventory"
            ]),
            "{version}: {outcome}"
        );
        assert_eq!(setup.failures().await, json!([]), "{version}");
        let absent = setup
            .app
            .rpc("collect.absent", json!({"id": setup.id}))
            .await
            .unwrap();
        let mut absent: Vec<&str> = absent
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["kind"].as_str())
            .collect();
        absent.sort_unstable();
        assert_eq!(absent, ["poe", "poe_budget", "vlans"], "{version}");

        assert_eq!(
            on(&setup.stored("mac_table").await["rows"]),
            heard([Some(1), Some(10), Some(20)]),
            "{version}"
        );
        let carried = columns(&setup, "interfaces", ["name", "vlan", "mac"]).await;
        for (port, vlan) in [("trunk1", 1), ("access1", 10), ("access2", 20)] {
            let of_port = carried.iter().find(|row| row[0] == port).unwrap();
            assert_eq!(of_port[1], json!(vlan), "{version}: {port}");
        }
        assert_eq!(
            columns(
                &setup,
                "neighbors",
                ["local_interface", "device", "address"]
            )
            .await,
            [[json!("trunk1"), json!("SW-NEXT"), json!("192.0.2.77")]],
            "{version}"
        );
        let arp = columns(&setup, "arp", ["ip", "mac", "interface"]).await;
        assert_eq!(
            arp.last().unwrap(),
            &[
                json!("192.0.2.30"),
                json!("02:00:00:00:c0:30"),
                json!("vlan10")
            ],
            "{version}"
        );
        assert_eq!(arp.len(), 2, "{version}: {arp:?}");
        // The newer one does not say which interface a static route leads to.
        let static_on = if version == "7.16.2" { "" } else { "vlan10" };
        let routes = columns(&setup, "routes", ["prefix", "protocol", "interface"]).await;
        assert_eq!(
            routes[1..],
            [
                [json!("192.0.2.0/24"), json!("connected"), json!("vlan10")],
                [
                    json!("198.51.100.0/24"),
                    json!("connected"),
                    json!("vlan20")
                ],
                [json!("203.0.113.0/24"), json!("static"), json!(static_on)],
            ],
            "{version}"
        );
    }
}

#[tokio::test]
async fn the_vlans_of_a_switch_that_has_them_tagged_alone_are_known_too() {
    let (_, answers) = RECORDED[1];
    let mut mib = Mib::recorded(answers);
    // VLANs 10 and 20 are on no port untagged now, and nothing the agent
    // serves names them but the numbers of its databases.
    mib.pvid(2, 1).pvid(3, 1);
    let setup = router(&mib).await;
    assert_eq!(
        setup.mac_table().await,
        heard([Some(1), Some(10), Some(20)])
    );
}

#[tokio::test]
async fn an_address_table_that_is_filled_when_it_is_asked_for_is_read_when_it_is_full() {
    let (_, answers) = RECORDED[1];
    let setup = router(&Mib::recorded(answers)).await;
    let all = heard([Some(1), Some(10), Some(20)]);
    assert_eq!(setup.mac_table().await, all);
    // By the next round it has forgotten all of it again.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(setup.mac_table().await, all);
}

#[tokio::test]
async fn what_the_older_table_numbers_is_told_from_the_numbers_in_it() {
    for (version, answers) in RECORDED {
        // Published recordings of older versions have ifIndexes there, and the
        // type says so; this router has the numbers of its bridge ports.
        let mut mib = Mib::recorded(answers);
        mib.without(oids::DOT1Q_TP_FDB_TABLE);
        let mut expected = heard([None; 3]);
        expected.sort_by(|one, other| one.1.cmp(&other.1));
        let setup = router(&mib).await;
        assert_eq!(setup.mac_table().await, expected, "{version}");

        // And where the newer table has some of the addresses only, they tell
        // it: port 3 is an interface's number too, on the older of the two.
        let mut mib = Mib::recorded(answers);
        mib.without(oids::DOT1D_TP_FDB_TABLE)
            .learned_plain("02:00:00:00:c0:41", 3)
            .learned_plain("02:00:00:00:c0:99", 3);
        let setup = router(&mib).await;
        let table = setup.mac_table().await;
        assert!(
            table.contains(&entry(None, "02:00:00:00:c0:99", "access2")),
            "{version}: {table:?}"
        );
    }

    // Port 3 and interface 3 are both members of the bridge on the older one,
    // and nothing else says which is meant: the type does.
    let mut mib = Mib::recorded(RECORDED[0].1);
    mib.without(oids::DOT1Q_TP_FDB_TABLE)
        .without(oids::DOT1D_TP_FDB_TABLE)
        .learned_plain("02:00:00:00:c0:99", 3);
    let setup = router(&mib).await;
    assert_eq!(
        setup.mac_table().await,
        [entry(None, "02:00:00:00:c0:99", "trunk1")]
    );
}

#[tokio::test]
async fn what_the_command_line_of_a_router_said_is_not_wiped_by_its_agent() {
    let (version, answers) = RECORDED[1];
    let setup = router(&Mib::recorded(answers)).await;
    let store = |kind, rows: Json| {
        let rows = rows.as_array().unwrap().clone();
        collect::store(&setup.app, &setup.id, kind, rows, "cli").unwrap();
    };
    // As the profile reads them off `/interface print` and its like.
    let by_line = json!([
        {"name": "ether1", "kind": "ether", "mtu": 1500, "ipv4": ["10.213.3.2/24"],
         "ipv6": ["2001:db8::1/64"]},
        {"name": "vlan10", "kind": "vlan", "vlan": 10, "parent": "bridge1",
         "ipv4": ["192.0.2.1/24"]},
        {"name": "access1", "kind": "eoip"},
        {"name": "wireguard1", "kind": "wg", "ipv6": ["2001:db8:9::1/64"]},
    ]);
    store(Kind::Interfaces, by_line.clone());
    store(
        Kind::Facts,
        json!([{"hostname": "MikroTik", "os": "RouterOS", "os_version": version}]),
    );
    // Long enough ago for the agent to bring them, on a router that has run
    // for longer than that.
    for kind in [Kind::Interfaces, Kind::Facts] {
        let mut stored = collect::latest(&setup.app, &setup.id, kind)
            .unwrap()
            .unwrap();
        stored.collected_at -= 1_000;
        setup
            .app
            .store()
            .put(&format!("collected.{}", kind.as_str()), &setup.id, &stored)
            .unwrap();
    }
    for round in 1..=2 {
        setup.collect(json!(["interfaces", "facts"])).await;
        let stored = setup.stored("interfaces").await;
        assert_eq!(stored["source"], "snmp");
        let rows = stored["rows"].as_array().unwrap();
        let named = |name: &str| rows.iter().find(|row| row["name"] == name);
        let ether1 = named("ether1").unwrap();
        assert_eq!(ether1["ipv6"], json!(["2001:db8::1/64"]), "round {round}");
        assert_eq!(ether1["ipv4"], json!(["10.213.3.2/24"]), "its own word");
        let vlan10 = named("vlan10").unwrap();
        assert_eq!(
            (&vlan10["vlan"], &vlan10["parent"]),
            (&json!(10), &json!("bridge1")),
            "round {round}"
        );
        assert_eq!(named("access1").unwrap()["vlan"], 10, "the agent's word");
        assert_eq!(named("wireguard1"), None, "it is not there any more");
        let kept = stored["kept"].as_array().unwrap();
        let fields: Vec<&str> = kept.iter().filter_map(|it| it["field"].as_str()).collect();
        assert_eq!(fields, ["ipv6", "parent", "vlan"]);
        assert!(kept.iter().all(|it| it["source"] == "cli"));
        let facts = setup.stored("facts").await;
        assert_eq!(facts["rows"][0]["os_version"], version, "round {round}");
    }

    // And somebody logs in again: what only the agent said is there still.
    store(Kind::Interfaces, by_line);
    let stored = setup.stored("interfaces").await;
    assert_eq!(stored["source"], "cli");
    assert_eq!(stored["rows"][2]["vlan"], 10);
    assert_eq!(stored["rows"].as_array().unwrap().len(), 4);
}
