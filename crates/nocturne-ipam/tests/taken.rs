//! Addresses that are taken although nothing answers on them, and labs that
//! are gone, through `App::rpc`.

mod common;

use common::network::{LAB, Network, minutes_ago, says_an_epoch};
use common::{Campus, LAB_ID};
use nocturne_app::App;
use nocturne_app::AppBuilder;
use serde_json::{Value, json};

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list, got {value:#}"))
        .iter()
        .map(|item| item.as_str().unwrap_or_default().to_string())
        .collect()
}

/// One field of every row of a list.
fn each(value: &Value, field: &str) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list, got {value:#}"))
        .iter()
        .map(|row| row[field].as_str().unwrap_or_default().to_string())
        .collect()
}

async fn ok(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err}"))
}

/// The id of the block with this CIDR in this namespace.
async fn block(app: &App, cidr: &str, site: Option<&str>) -> Option<String> {
    ok(app, "ipam.prefixes", json!({}))
        .await
        .as_array()
        .expect("a list")
        .iter()
        .find(|row| row["cidr"] == cidr && row["site"].as_str() == site)
        .map(|row| row["id"].as_str().expect("an id").to_string())
}

async fn documented(app: &App, input: Value) -> String {
    ok(app, "ipam.prefix.save", input).await["prefix"]["id"]
        .as_str()
        .expect("an id")
        .to_string()
}

// ------------------------------------------------------ what never answers

#[tokio::test]
async fn nobody_is_sent_for_a_configuration_that_cannot_be_stored() {
    let network = Network::with(&["R1", "Door opener", "UPS"]).await;
    for change in [
        json!({"id": network.id("Door opener"), "profile": "generic"}),
        json!({"id": network.id("UPS"), "transport": "none"}),
    ] {
        network.ok("devices.update", change).await;
    }
    for (name, cidr) in [
        ("R1", "10.60.0.1/24"),
        ("Door opener", "10.60.0.7/24"),
        ("UPS", "10.60.0.9/24"),
    ] {
        network
            .configured(name, minutes_ago(5), &[("eth0", cidr)])
            .await;
    }
    let row = network.ok("ipam.prefixes", json!({})).await[0].clone();
    assert_eq!(row["cidr"], "10.60.0.0/24");
    let next = network
        .ok("ipam.next_address", json!({"prefix_id": row["id"]}))
        .await;
    let known: Vec<(String, Value)> = each(&next["not_read"], "device")
        .into_iter()
        .zip(next["not_read"].as_array().unwrap())
        .map(|(device, missing)| (device, missing["can_be_stored"].clone()))
        .collect();
    assert_eq!(
        known,
        [
            ("Door opener".to_string(), json!(false)),
            ("R1".to_string(), json!(true)),
            ("UPS".to_string(), json!(false)),
        ],
        "all three are named, and one backup would help: {next:#}"
    );
    let reasons = each(&next["not_read"], "reason");
    assert!(
        reasons[0].contains("no command that shows a configuration")
            && reasons[2].contains("only watched"),
        "{reasons:?}"
    );
}

#[tokio::test]
async fn the_address_two_routers_share_is_never_offered_as_free() {
    let mut campus = Campus::start(&["DS1", "DS2"]).await;
    campus.ok("ipam.sync", json!({})).await;
    let lab = format!("lab:{LAB_ID}");
    let voice = block(&campus.app, "10.10.30.0/24", Some(&lab))
        .await
        .expect("the voice network was discovered");
    let wish = json!({"prefix_id": voice, "count": 3});

    // Nobody has stored their configurations: whatever they share is not
    // known, and the answer says whose it is.
    let next = campus.ok("ipam.next_address", wish.clone()).await;
    assert_eq!(each(&next["not_read"], "device"), ["DS1", "DS2"]);
    for missing in next["not_read"].as_array().unwrap() {
        assert!(
            missing["reason"]
                .as_str()
                .unwrap_or_default()
                .contains("configuration"),
            "{missing:#}"
        );
        assert_eq!(missing["can_be_stored"], true, "a backup tells it");
    }

    campus.keep_configuration("DS1");
    campus.keep_configuration("DS2");
    campus.ok("ipam.sync", json!({})).await;
    let next = campus.ok("ipam.next_address", wish).await;
    assert_eq!(
        texts(&next["addresses"]),
        ["10.10.30.4", "10.10.30.5", "10.10.30.6"],
        ".1 is shared, .2 and .3 are the routers' own: {next:#}"
    );
    assert_eq!(next["not_read"], json!([]));
    assert_eq!(next["skipped"]["taken"], 1);
    // And why, in words, from both routers and from the pool that hands it
    // out as the way out of this network.
    let says = each(&next["taken"], "says").join("\n");
    assert!(
        says.contains("the shared HSRP address of group 30 on DS1 (Vlan30)")
            && says.contains("on DS2 (Vlan30)")
            && says.contains("the gateway that the DHCP pool VOICE on DS1 hands out"),
        "{says}"
    );
    assert!(!says_an_epoch(&says), "{says}");

    // The block says the same, and the address itself is no free one.
    let detail = campus.ok("ipam.prefix.get", json!({"id": voice})).await;
    let cell = detail["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["ip"] == "10.10.30.1")
        .unwrap()
        .clone();
    assert_eq!(cell["status"], "taken", "{cell:#}");
    assert_eq!(cell["observed"], false, "nothing answered on it");
    assert_eq!(
        each(&detail["taken"], "why")
            .iter()
            .filter(|why| *why == "hsrp")
            .count(),
        2
    );
    let free: Vec<String> = each(&detail["free_ranges"], "start");
    assert_eq!(free.first().map(String::as_str), Some("10.10.30.4"));
    // Reserving it by hand is refused with the reason.
    let refused = campus
        .rpc(
            "ipam.address.reserve",
            json!({"prefix_id": voice, "ip": "10.10.30.1"}),
        )
        .await
        .expect_err("it is the gateway of every phone");
    assert_eq!(refused.code, "conflict");
    assert!(refused.message.contains("HSRP"), "{refused}");
    let details = refused.details.expect("details");
    assert_eq!(
        (&details["kind"], &details["field"]),
        (&json!("taken"), &json!("ip"))
    );
}

#[tokio::test]
async fn an_interface_that_is_shut_down_keeps_its_address_for_itself() {
    let mut campus = Campus::start(&["DS1", "DS2"]).await;
    // No configuration is stored: the interface table alone says it.
    campus
        .configure("DS2", &["interface Vlan30", "shutdown"])
        .await;
    campus.ok("ipam.sync", json!({})).await;
    let lab = format!("lab:{LAB_ID}");
    let voice = block(&campus.app, "10.10.30.0/24", Some(&lab))
        .await
        .expect("DS1 still has it");
    let detail = campus.ok("ipam.prefix.get", json!({"id": voice})).await;
    let cell = detail["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["ip"] == "10.10.30.3")
        .unwrap()
        .clone();
    assert_eq!(cell["status"], "taken", "{cell:#}");
    assert_eq!(
        each(&cell["taken"], "says"),
        ["configured on DS2 (Vlan30), which is shut down"]
    );
    let next = campus
        .ok("ipam.next_address", json!({"prefix_id": voice, "count": 4}))
        .await;
    assert!(
        !texts(&next["addresses"]).contains(&"10.10.30.3".to_string()),
        "it answers again the moment somebody brings the interface up: {next:#}"
    );
    // It is counted as what it is, and not as an address in use.
    let row = &detail["prefix"];
    assert_eq!(row["taken"], 1, "{row:#}");
    // The other router's table still has it, from before. That is shown, and
    // it is nobody who uses the address.
    let remembered = cell["observations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|sighting| sighting["kind"] == "arp")
        .unwrap_or_else(|| panic!("{cell:#}"));
    assert_eq!(remembered["device"], "DS1");
    assert_eq!(remembered["left_over"], true, "{cell:#}");

    // Learned into the plan, it is held back and not said to be in use.
    let learned = campus.ok("ipam.learn", json!({"dry_run": false})).await;
    assert!(learned["created_addresses"].as_u64().unwrap_or(0) > 0);
    let after = campus
        .ok(
            "ipam.address.get",
            json!({"ip": "10.10.30.3", "scope": lab}),
        )
        .await;
    assert_eq!(after["address"]["status"], "reserved", "{after:#}");
}

const BRANCH: &str = "\
hostname BR1
ip dhcp excluded-address 10.20.0.1 10.20.0.200
ip dhcp excluded-address 10.20.0.254
ip dhcp pool OFFICE
 network 10.20.0.0 255.255.255.0
 default-router 10.20.0.254
interface GigabitEthernet0/0
 ip address 10.20.0.1 255.255.255.0
 no shutdown
interface GigabitEthernet0/1
 ip address 10.20.0.9 255.255.255.0 secondary
 shutdown
ip nat pool OUTSIDE 10.20.0.32 10.20.0.63 netmask 255.255.255.0
end
";

#[tokio::test]
async fn a_pools_gateway_and_what_a_router_translates_to_are_taken() {
    let network = Network::with(&["BR1"]).await;
    let office = documented(
        &network.app,
        json!({"cidr": "10.20.0.0/24", "name": "Office"}),
    )
    .await;
    network
        .configured("BR1", minutes_ago(5), &[("Gi0/0", "10.20.0.1/24")])
        .await;
    network.keep_configuration("BR1", BRANCH);
    network.ok("ipam.sync", json!({})).await;

    let detail = network.ok("ipam.prefix.get", json!({"id": office})).await;
    let taken: Vec<(String, String, String)> = detail["taken"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["why"].as_str().unwrap_or_default().to_string(),
                row["first"].as_str().unwrap_or_default().to_string(),
                row["last"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let run =
        |why: &str, first: &str, last: &str| (why.to_string(), first.to_string(), last.to_string());
    assert_eq!(
        taken,
        [
            run("shut_interface", "10.20.0.9", "10.20.0.9"),
            run("nat_pool", "10.20.0.32", "10.20.0.63"),
            run("dhcp_gateway", "10.20.0.254", "10.20.0.254"),
        ],
        "{detail:#}"
    );
    assert_eq!(detail["prefix"]["taken"], 34);
    // Thirty addresses side by side: the pool is in the way of the first gap.
    let next = network
        .ok(
            "ipam.next_address",
            json!({"prefix_id": office, "count": 30, "together": true}),
        )
        .await;
    assert_eq!(texts(&next["addresses"])[0], "10.20.0.64", "{next:#}");
    assert_eq!(next["skipped"]["taken"], 33, "all but the one behind them");
    // The gateway a pool hands out is an alarm to the one who types it in.
    let one = network
        .ok("ipam.address.get", json!({"ip": "10.20.0.254"}))
        .await;
    assert_eq!(
        each(&one["address"]["taken"], "says"),
        ["the gateway that the DHCP pool OFFICE on BR1 hands out"]
    );
}

/// A poll over SNMP lists the interfaces of some routers without their
/// addresses, and the plan then offered the router's own address.
#[tokio::test]
async fn a_routers_own_address_is_not_offered_when_its_table_lost_it() {
    let network = Network::with(&["BR1"]).await;
    let office = documented(
        &network.app,
        json!({"cidr": "10.20.0.0/24", "name": "Office"}),
    )
    .await;
    network.keep_configuration("BR1", BRANCH);
    let first = || async {
        let next = network
            .ok("ipam.next_address", json!({"prefix_id": office}))
            .await;
        texts(&next["addresses"])[0].clone()
    };
    let later = minutes_ago(-5);
    network.configured("BR1", later, &[("Gi0/0", "")]).await;
    assert_eq!(first().await, "10.20.0.2");
    let address = network.address("10.20.0.1").await;
    assert_eq!(address["address"]["status"], "taken", "{address:#}");
    assert_eq!(
        each(&address["address"]["taken"], "says"),
        ["configured on BR1 (GigabitEthernet0/0)"]
    );

    // Nor when the table lost only this one.
    network
        .configured("BR1", later + 60_000, &[("Gi0/0", "10.20.0.3/24")])
        .await;
    assert_eq!(first().await, "10.20.0.2");
    // A table that shows it makes it an address in use, as ever.
    network
        .configured("BR1", later + 120_000, &[("Gi0/0", "10.20.0.1/24")])
        .await;
    let address = network.address("10.20.0.1").await;
    assert_eq!(address["address"]["status"], "active", "{address:#}");
    assert_eq!(address["address"]["taken"], json!([]));

    // The router has another address now, and its configuration says so.
    network
        .configured("BR1", later + 180_000, &[("Gi0/0", "10.20.0.3/24")])
        .await;
    network.keep_configuration(
        "BR1",
        &BRANCH.replace("ip address 10.20.0.1 ", "ip address 10.20.0.3 "),
    );
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(first().await, "10.20.0.1");
}

/// A lease of a machine that is switched off is in no table that is read here.
#[tokio::test]
async fn a_block_a_router_serves_by_dhcp_in_words_nobody_knows_says_so() {
    // The pool is narrowed by a class, which is not read: which of the
    // addresses it hands out is not known.
    let branch = BRANCH.replace(
        " default-router 10.20.0.254\n",
        " default-router 10.20.0.254\n class PHONES\n",
    );
    assert_ne!(branch, BRANCH);
    let network = Network::with(&["BR1"]).await;
    let block_of = async |cidr: &str| documented(&network.app, json!({"cidr": cidr})).await;
    let office = block_of("10.20.0.0/24").await;
    let beside = block_of("10.20.1.0/24").await;
    let half = block_of("10.20.0.128/25").await;
    let served = async |method: &str, params: Value| {
        each(&network.ok(method, params).await["dhcp_not_read"], "cidr")
    };
    assert!(
        served("ipam.prefix.get", json!({"id": office}))
            .await
            .is_empty()
    );

    network.keep_configuration("BR1", &branch);
    network.ok("ipam.sync", json!({})).await;
    for id in [&office, &half] {
        for (method, params) in [
            ("ipam.prefix.get", json!({"id": id})),
            ("ipam.next_address", json!({"prefix_id": id})),
        ] {
            assert_eq!(
                served(method, params).await,
                ["10.20.0.0/24"],
                "{method} of the block and of a part of it"
            );
        }
    }
    assert!(
        served("ipam.next_address", json!({"prefix_id": beside}))
            .await
            .is_empty(),
        "nobody hands out addresses there"
    );
    let next = network
        .ok("ipam.next_address", json!({"prefix_id": office}))
        .await;
    assert_eq!(next["dhcp_not_read"][0]["device"], "BR1", "{next:#}");
    assert_eq!(next["dhcp_not_read"][0]["pool"], "OFFICE");
    let reserved = network
        .ok("ipam.address.reserve", json!({"prefix_id": office}))
        .await;
    assert!(
        texts(&reserved["warnings"])
            .iter()
            .any(|text| text.contains("nobody knows which") && text.contains("BR1")),
        "{reserved:#}"
    );

    network
        .ok("devices.delete", json!({"ids": [network.id("BR1")]}))
        .await;
    network.ok("ipam.sync", json!({})).await;
    assert!(
        served("ipam.prefix.get", json!({"id": office}))
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn a_configuration_that_changes_is_read_again_by_itself() {
    let network = Network::with(&["BR1"]).await;
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"sync_delay_ms": 50}}),
        )
        .await;
    let office = documented(
        &network.app,
        json!({"cidr": "10.20.0.0/24", "name": "Office"}),
    )
    .await;
    let why = || async {
        each(
            &network.ok("ipam.prefix.get", json!({"id": office})).await["taken"],
            "why",
        )
    };
    assert!(why().await.is_empty());
    let tell = |topic: &str| {
        network.app.publish(
            topic,
            &json!({"device_id": network.id("BR1"), "kind": "running"}),
        );
    };
    network.keep_configuration("BR1", BRANCH);
    tell("config.first_backup");
    network
        .until("the first backup is read", || async {
            why().await.len() == 4
        })
        .await;
    // The pool is gone from the configuration, and so from the block.
    network.keep_configuration(
        "BR1",
        &BRANCH.replace(
            "ip nat pool OUTSIDE 10.20.0.32 10.20.0.63 netmask 255.255.255.0\n",
            "",
        ),
    );
    tell("config.changed");
    network
        .until("the changed one as well", || async {
            why().await == ["configured", "shut_interface", "dhcp_gateway"]
        })
        .await;
}

#[tokio::test]
async fn a_router_that_leaves_takes_its_word_along() {
    let network = Network::with(&["BR1"]).await;
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"sync_delay_ms": 50}}),
        )
        .await;
    let office = documented(
        &network.app,
        json!({"cidr": "10.20.0.0/24", "name": "Office"}),
    )
    .await;
    network.keep_configuration("BR1", BRANCH);
    network.ok("ipam.sync", json!({})).await;
    let taken = || async {
        network.ok("ipam.prefix.get", json!({"id": office})).await["taken"]
            .as_array()
            .map_or(0, Vec::len)
    };
    assert_eq!(taken().await, 4);
    network
        .ok("devices.delete", json!({"ids": [network.id("BR1")]}))
        .await;
    network
        .until("nothing speaks for them any more", || async {
            taken().await == 0
        })
        .await;
}

// ---------------------------------------------------- several side by side

#[tokio::test]
async fn several_addresses_are_held_back_side_by_side_or_not_at_all() {
    let network = Network::with(&[]).await;
    let cameras = documented(
        &network.app,
        json!({"cidr": "10.1.10.0/28", "name": "Cameras"}),
    )
    .await;
    for ip in ["10.1.10.3", "10.1.10.8"] {
        network
            .ok("ipam.address.save", json!({"ip": ip, "hostname": "taken"}))
            .await;
    }
    let none = network
        .app
        .rpc(
            "ipam.address.reserve",
            json!({"prefix_id": cameras, "count": 0}),
        )
        .await
        .expect_err("nobody asked for one");
    assert_eq!(none.details.expect("the field")["field"], "count");
    let reserved = network
        .ok(
            "ipam.address.reserve",
            json!({"prefix_id": cameras, "count": 5, "hostname": "cam", "description": "Yard"}),
        )
        .await;
    assert_eq!(
        each(&reserved["addresses"], "ip"),
        [
            "10.1.10.9",
            "10.1.10.10",
            "10.1.10.11",
            "10.1.10.12",
            "10.1.10.13"
        ],
        "the first gap that is wide enough"
    );
    assert_eq!(
        each(&reserved["addresses"], "hostname"),
        ["cam-1", "cam-2", "cam-3", "cam-4", "cam-5"],
        "five rows with one name are five rows nobody can tell apart"
    );
    assert_eq!(reserved["address"]["ip"], "10.1.10.9");
    for row in reserved["addresses"].as_array().unwrap() {
        assert_eq!(
            (&row["status"], &row["description"]),
            (&json!("reserved"), &json!("Yard"))
        );
    }

    let records = || async { network.ok("ipam.summary", json!({})).await["addresses"].clone() };
    let before = records().await;
    let refuse = async |params: Value| {
        let refused = network
            .app
            .rpc("ipam.address.reserve", params)
            .await
            .expect_err("there is no room");
        (
            refused.code,
            refused.message,
            refused.details.unwrap_or_default(),
        )
    };
    // Five more do not fit in one gap, and the refusal says what does.
    let (code, message, details) = refuse(json!({"prefix_id": cameras, "count": 5})).await;
    assert_eq!(code, "conflict");
    assert!(message.contains("the widest gap has 4"), "{message}");
    assert_eq!(details["field"], "count");
    assert_eq!(
        (&details["widest"]["start"], &details["widest"]["end"]),
        (&json!("10.1.10.4"), &json!("10.1.10.7"))
    );
    // From an address on, with somebody in the way.
    let (code, message, details) =
        refuse(json!({"prefix_id": cameras, "ip": "10.1.10.6", "count": 3})).await;
    assert_eq!(
        (code, &details["ip"]),
        ("conflict", &json!("10.1.10.8")),
        "{message}"
    );
    // Past the end of the block.
    let (code, _, details) =
        refuse(json!({"prefix_id": cameras, "ip": "10.1.10.14", "count": 2})).await;
    assert_eq!((code, &details["field"]), ("invalid", &json!("ip")));
    assert_eq!(records().await, before, "not one of them was written");

    // The gap that was found is one of them, asked for as such.
    let next = network
        .ok(
            "ipam.next_address",
            json!({"prefix_id": cameras, "count": 6, "together": true}),
        )
        .await;
    assert_eq!(next["addresses"], json!([]));
    assert_eq!(next["exhausted"], true);
    assert_eq!(next["widest"]["count"], 4);
    let next = network
        .ok(
            "ipam.next_address",
            json!({"prefix_id": cameras, "count": 2, "skip_first": 4}),
        )
        .await;
    assert_eq!(
        texts(&next["addresses"]),
        ["10.1.10.5", "10.1.10.6"],
        "the first four are left alone"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_people_who_reserve_at_one_moment_get_two_addresses() {
    let network = Network::with(&[]).await;
    let cameras = documented(
        &network.app,
        json!({"cidr": "10.1.10.0/24", "name": "Cameras"}),
    )
    .await;
    let together = std::sync::Arc::new(tokio::sync::Barrier::new(16));
    let wishes: Vec<_> = (0..16)
        .map(|number| {
            let (app, cameras) = (network.app.clone(), cameras.clone());
            let together = together.clone();
            tokio::spawn(async move {
                together.wait().await;
                let wish = json!({"prefix_id": cameras, "hostname": format!("cam-{number}")});
                ok(&app, "ipam.address.reserve", wish).await["address"]["ip"].clone()
            })
        })
        .collect();
    let mut given = std::collections::BTreeSet::new();
    for wish in wishes {
        given.insert(wish.await.expect("an address").to_string());
    }
    assert_eq!(given.len(), 16, "one each: {given:?}");
}

/// A sync, a reservation, a block and a conflict each wait for one another in
/// some place. Whoever waits twice, or in another order, waits for ever.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn everything_at_one_moment_comes_to_an_end() {
    let network = Network::with(&["DS1", "DS2"]).await;
    let cameras = documented(
        &network.app,
        json!({"cidr": "10.1.10.0/24", "name": "Cameras"}),
    )
    .await;
    // One address on two routers: a conflict to put aside.
    for name in ["DS1", "DS2"] {
        network
            .configured(name, minutes_ago(5), &[("Vlan10", "10.1.10.1/24")])
            .await;
    }
    let quarrel = network.ok("ipam.conflicts", json!({})).await[0]["id"].clone();
    assert!(quarrel.is_string());
    let calls: Vec<(&str, Value)> = (0..12)
        .flat_map(|round| {
            [
                ("ipam.sync", json!({})),
                (
                    "ipam.address.reserve",
                    json!({"prefix_id": cameras, "count": 2}),
                ),
                (
                    "ipam.prefix.save",
                    json!({"cidr": format!("10.2.{round}.0/24"), "name": "Office"}),
                ),
                ("ipam.conflict.dismiss", json!({"id": quarrel})),
                ("ipam.conflict.reopen", json!({"id": quarrel})),
                ("ipam.prefix.get", json!({"id": cameras})),
                ("ipam.learn", json!({"dry_run": false})),
            ]
        })
        .collect();
    let together = std::sync::Arc::new(tokio::sync::Barrier::new(calls.len()));
    let running: Vec<_> = calls
        .into_iter()
        .map(|(method, params)| {
            let (app, together) = (network.app.clone(), together.clone());
            tokio::spawn(async move {
                together.wait().await;
                let answer = app.rpc(method, params).await;
                (method, answer.map_err(|err| err.code))
            })
        })
        .collect();
    let all = async {
        let mut given = std::collections::BTreeSet::new();
        for call in running {
            let (method, answer) = call.await.expect("nobody panics");
            match (method, answer) {
                ("ipam.address.reserve", Ok(answer)) => {
                    for ip in each(&answer["addresses"], "ip") {
                        assert!(given.insert(ip.clone()), "{ip} was given twice");
                    }
                }
                // Put aside before, or taken up before: somebody was faster.
                ("ipam.conflict.dismiss" | "ipam.conflict.reopen", _) | (_, Ok(_)) => {}
                (method, Err(code)) => panic!("{method}: {code}"),
            }
        }
        given.len()
    };
    let given = tokio::time::timeout(std::time::Duration::from_secs(60), all)
        .await
        .expect("nobody waits for ever");
    assert_eq!(given, 24);
}

#[tokio::test]
async fn nobody_can_write_down_what_only_the_network_can_say() {
    let network = Network::with(&["DS1"]).await;
    for status in ["taken", "conflict", "free"] {
        let err = network
            .app
            .rpc(
                "ipam.address.save",
                json!({"ip": "10.10.10.9", "status": status}),
            )
            .await
            .expect_err(status);
        assert_eq!(err.code, "invalid", "{status}: {err}");
    }
    assert_eq!(
        network.ok("ipam.summary", json!({})).await["addresses"],
        0,
        "and nothing was written"
    );
}

// ----------------------------------------------------------- labs that go

/// The labs there are, for `labs.list` of the neighbour that keeps them.
#[derive(Clone, Default)]
struct Labs(std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>);

impl Labs {
    fn set(&self, labs: &[(&str, &str)]) {
        *self.0.lock().unwrap() = labs
            .iter()
            .map(|(id, name)| ((*id).to_string(), (*name).to_string()))
            .collect();
    }

    fn register(&self, builder: &mut AppBuilder) {
        let labs = self.clone();
        builder.router.add("labs.list", move |_app: App, _: Value| {
            let labs = labs.clone();
            async move {
                Ok(Value::from(
                    labs.0
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|(id, name)| json!({"id": id, "name": name, "running": true}))
                        .collect::<Vec<_>>(),
                ))
            }
        });
    }
}

#[tokio::test]
async fn a_lab_that_is_deleted_takes_what_was_only_seen_in_it_along() {
    let labs = Labs::default();
    labs.set(&[(LAB, "Branch test")]);
    let mut network = Network::build(&["DS1"], |builder| labs.register(builder)).await;
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"sync_delay_ms": 50}}),
        )
        .await;
    network.add("Branch test/R1", Some(LAB)).await;
    network
        .app
        .publish("labs.changed", &json!({"lab_id": LAB, "reason": "saved"}));
    let site = format!("lab:{LAB}");
    documented(
        &network.app,
        json!({"cidr": "10.9.2.0/24", "name": "Drawn by hand", "site": site}),
    )
    .await;
    for (device, cidr) in [("DS1", "10.10.10.2/24"), ("Branch test/R1", "10.9.1.1/24")] {
        network
            .configured(device, minutes_ago(10), &[("Vlan10", cidr)])
            .await;
        let client = cidr.replace(".1/24", ".50").replace(".2/24", ".50");
        network
            .arp(
                device,
                minutes_ago(9),
                &[(client.as_str(), "00:1b:21:06:01:01", "0")],
            )
            .await;
    }
    let discovered = block(&network.app, "10.9.1.0/24", Some(&site)).await;
    assert!(discovered.is_some());
    // While it is there, its rows carry its name.
    network
        .until("the lab's name is known", || async {
            let rows = network.ok("ipam.prefixes", json!({"site": site})).await;
            rows[0]["lab"]["name"] == "Branch test"
        })
        .await;
    labs.set(&[(LAB, "Branch of Ghent")]);
    network
        .app
        .publish("labs.changed", &json!({"lab_id": LAB, "reason": "renamed"}));
    network
        .until("they carry its new name", || async {
            let rows = network.ok("ipam.prefixes", json!({"site": site})).await;
            rows[0]["lab"]["name"] == "Branch of Ghent"
        })
        .await;

    labs.set(&[]);
    network
        .ok(
            "devices.delete",
            json!({"ids": [network.id("Branch test/R1")]}),
        )
        .await;
    network
        .app
        .publish("labs.changed", &json!({"lab_id": LAB, "reason": "deleted"}));
    network
        .until("its discovered block is gone", || async {
            block(&network.app, "10.9.1.0/24", Some(&site))
                .await
                .is_none()
        })
        .await;
    // What a person drew stays and says whose it was, by name.
    let left = network.ok("ipam.prefixes", json!({"site": site})).await;
    assert_eq!(each(&left, "cidr"), ["10.9.2.0/24"]);
    assert_eq!(
        left[0]["lab"],
        json!({"id": LAB, "name": "Branch of Ghent", "gone": true})
    );
    // The history of a machine that never was goes; the real one stays.
    let history = network
        .ok(
            "ipam.address.history",
            json!({"address": "10.9.1.50", "scope": site}),
        )
        .await;
    assert_eq!(history["total"], 0, "{history:#}");
    assert!(
        block(&network.app, "10.10.10.0/24", Some("Campus"))
            .await
            .is_some()
            || block(&network.app, "10.10.10.0/24", None).await.is_some()
    );
    let history = network
        .ok("ipam.address.history", json!({"address": "10.10.10.50"}))
        .await;
    assert_eq!(history["total"], 1);

    // And it is in the audit trail, under the name somebody knows it by.
    let audit = network.ok("audit.list", json!({})).await;
    let line = audit["entries"]
        .as_array()
        .unwrap_or_else(|| panic!("{audit:#}"))
        .iter()
        .find(|entry| entry["source"] == "ipam.lab.gone")
        .unwrap_or_else(|| panic!("{audit:#}"))["message"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        line.contains("the lab Branch of Ghent, which was deleted")
            && line.contains("1 discovered block"),
        "{line}"
    );
}

/// A block as an earlier version discovered it in a lab, straight in the
/// store: nobody was listening when the lab went.
fn left_behind(builder: &AppBuilder, lab: &str) {
    builder
        .store()
        .put(
            "ipam_prefixes",
            "left-behind",
            &json!({
                "id": "left-behind",
                "cidr": "10.66.0.0/24",
                "site": format!("lab:{lab}"),
                "source": "discovered",
                "discovered_from": [{
                    "device_id": "gone",
                    "device": "Old lab/R1",
                    "interface": "Gi0/0",
                    "address": "10.66.0.1/24",
                    "collected_at": 1_700_000_000_000_i64,
                }],
            }),
        )
        .expect("the store");
}

#[tokio::test]
async fn what_a_lab_left_behind_goes_at_the_next_start() {
    let labs = Labs::default();
    labs.set(&[(LAB, "Another")]);
    let network = Network::build(&[], |builder| {
        left_behind(builder, "wasdeletedlongago");
        labs.register(builder);
    })
    .await;
    network
        .until("nobody has to clean it up by hand", || async {
            network.ok("ipam.prefixes", json!({})).await == json!([])
        })
        .await;
    let audit = network.ok("audit.list", json!({})).await;
    assert!(
        audit
            .to_string()
            .contains("of the lab Old lab, which was deleted"),
        "named after its devices, because nobody noted its name: {audit:#}"
    );
}

#[tokio::test]
async fn a_lab_that_is_there_or_that_nobody_can_ask_about_keeps_its_blocks() {
    // There, and stopped or not makes no difference.
    let labs = Labs::default();
    labs.set(&[(LAB, "Branch test")]);
    let there = Network::build(&[], |builder| {
        left_behind(builder, LAB);
        labs.register(builder);
    })
    .await;
    // Without the feature that keeps the labs, one that cannot be found is
    // not one that is gone.
    let alone = Network::build(&[], |builder| left_behind(builder, LAB)).await;
    for network in [there, alone] {
        // What the start has to clear away it clears away at once.
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        assert_eq!(
            each(&network.ok("ipam.prefixes", json!({})).await, "cidr"),
            ["10.66.0.0/24"]
        );
    }
}

// --------------------------------------------------------------- the search

#[tokio::test]
async fn a_search_for_an_address_says_which_block_of_which_network_holds_it() {
    let labs = Labs::default();
    labs.set(&[(LAB, "Branch test")]);
    let mut network = Network::build(&["DS1"], |builder| labs.register(builder)).await;
    network.add("Branch test/R1", Some(LAB)).await;
    // The same address in the real network and in a lab, and a bigger block
    // around the real one.
    documented(
        &network.app,
        json!({"cidr": "10.0.0.0/8", "name": "Everything"}),
    )
    .await;
    let staff = documented(
        &network.app,
        json!({"cidr": "10.10.10.0/24", "name": "Staff"}),
    )
    .await;
    network
        .configured(
            "Branch test/R1",
            minutes_ago(5),
            &[("Gi0/0", "10.10.10.1/24")],
        )
        .await;
    network
        .arp(
            "DS1",
            minutes_ago(4),
            &[("10.10.10.50", "00:1b:21:06:01:01", "0")],
        )
        .await;
    let found = network
        .ok("ipam.search", json!({"query": "10.10.10.50"}))
        .await;
    let real = found["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["scope"] == "")
        .unwrap_or_else(|| panic!("{found:#}"))
        .clone();
    assert_eq!(
        real["prefix_id"], staff,
        "the block that holds it, and not the first one of the answer"
    );
    let site = format!("lab:{LAB}");
    let simulated = found["addresses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["scope"] == site)
        .unwrap_or_else(|| panic!("the lab has a block for it as well: {found:#}"))
        .clone();
    assert_eq!(
        simulated["prefix_id"].as_str().map(str::to_string),
        block(&network.app, "10.10.10.0/24", Some(&site)).await
    );
    assert_ne!(simulated["prefix_id"], staff);
}
