//! What hands out addresses, read from stored configurations, and how full it
//! is, through `App::rpc`.

mod common;

use std::sync::{Arc, Mutex};

use common::network::{DAY, HOUR, LAB, MINUTE, Network, minutes_ago, says_an_epoch};
use common::{Campus, LAB_ID};
use serde_json::{Value, json};

const A: &str = "00:1b:21:00:00:0a";
const B: &str = "00:1b:21:00:00:0b";
const C: &str = "00:1b:21:00:00:0c";

/// A branch router that hands out four addresses for eight hours.
const BRANCH: &str = "hostname BR1\n!\nip dhcp excluded-address 10.20.0.1 10.20.0.100\n\
    ip dhcp excluded-address 10.20.0.105 10.20.0.254\n!\n\
    ip dhcp pool OFFICE\n network 10.20.0.0 255.255.255.0\n default-router 10.20.0.1\n \
    dns-server 10.20.0.53 10.20.0.54\n lease 0 8\n!\n\
    vlan 20\n name OFFICE-PCS\n!\n\
    interface Vlan20\n ip address 10.20.0.1 255.255.255.0\n!\nend\n";

fn list(value: &Value) -> &Vec<Value> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list, got {value:#}"))
}

/// One field of every row of a list.
fn each(value: &Value, field: &str) -> Vec<String> {
    list(value)
        .iter()
        .map(|row| row[field].as_str().unwrap_or_default().to_string())
        .collect()
}

/// `start-end` of every range.
fn spans(ranges: &Value) -> Vec<String> {
    list(ranges)
        .iter()
        .map(|range| {
            format!(
                "{}-{}",
                range["start"].as_str().unwrap_or_default(),
                range["end"].as_str().unwrap_or_default()
            )
        })
        .collect()
}

async fn documented(network: &Network, input: Value) -> String {
    network.ok("ipam.prefix.save", input).await["prefix"]["id"]
        .as_str()
        .expect("an id")
        .to_string()
}

async fn facts(network: &Network, id: &str) -> Value {
    network.ok("ipam.prefix.get", json!({"id": id})).await["facts"].clone()
}

/// The conflicts of one kind.
async fn conflicts(network: &Network, kind: &str) -> Vec<Value> {
    list(&network.ok("ipam.conflicts", json!({})).await)
        .iter()
        .filter(|conflict| conflict["kind"] == kind)
        .cloned()
        .collect()
}

async fn kept(network: &Network, name: &str, text: &str) {
    network.keep_configuration(name, text);
    network.ok("ipam.sync", json!({})).await;
}

// --------------------------------------------------------- what a block is

/// The demo campus: DS1 leaves .1 to .99 out of every pool, and its own
/// `show ip dhcp pool` still says "Total addresses: 254".
#[tokio::test]
async fn excluded_addresses_are_not_free_ones() {
    let mut campus = Campus::start(&["DS1", "DS2"]).await;
    campus.keep_configuration("DS1");
    campus.keep_configuration("DS2");
    campus.ok("ipam.sync", json!({})).await;
    let rows = campus.ok("ipam.prefixes", json!({})).await;
    let id_of = |cidr: &str| {
        let row = list(&rows).iter().find(|row| row["cidr"] == cidr);
        row.unwrap_or_else(|| panic!("{cidr} was discovered: {rows:#}"))["id"].clone()
    };
    let facts = campus
        .ok("ipam.prefix.get", json!({"id": id_of("10.10.10.0/24")}))
        .await["facts"]
        .clone();
    assert_eq!(
        spans(&facts["range"]["value"]),
        ["10.10.10.100-10.10.10.254"]
    );
    assert_eq!(facts["range"]["from"], "configuration");
    assert_eq!(facts["fill"]["size"], 155, "{facts:#}");
    assert_eq!(facts["fill"]["basis"], "arp", "counted, and not read");
    assert_eq!(facts["gateway"]["value"], json!(["10.10.10.1"]));
    assert_eq!(facts["dns"]["value"], json!(["8.8.8.8"]));
    assert_eq!(facts["vlan"]["value"]["vid"], 10);
    assert_eq!(facts["served_by"]["value"], "DS1 (STAFF)");
    let source = &facts["range"]["read_from"][0];
    assert_eq!(
        (&source["device"], &source["place"]),
        (&json!("DS1"), &json!("STAFF"))
    );
    assert!(source["read_at"].as_i64().unwrap_or(0) > 0, "{source:#}");
    // DS2 sends the questions of its clients on to DS1.
    assert_eq!(each(&facts["relays"], "device"), ["DS2"]);
    assert_eq!(facts["relays"][0]["to"], "10.255.0.2");
    assert_eq!(facts["relays"][0]["to_device"], "DS1");

    // Guests keep an address for eight hours, and everybody else for a day.
    let guests = campus
        .ok("ipam.prefix.get", json!({"id": id_of("10.10.20.0/24")}))
        .await["facts"]["fill"]
        .clone();
    assert_eq!(
        (&guests["window_s"], &guests["lease"]),
        (&json!(8 * 3600), &json!("stated"))
    );
    assert_eq!(
        (&facts["fill"]["window_s"], &facts["fill"]["lease"]),
        (&json!(24 * 3600), &json!("usual"))
    );
    // Hosts that took a lease in this lab are seen in the routers' tables.
    assert!(
        guests["seen"].as_u64().is_some_and(|seen| seen > 0),
        "{guests:#}"
    );
    // And nothing contradicts anything in a network that works.
    let wrong = campus.ok("ipam.conflicts", json!({})).await;
    let told: Vec<String> = each(&wrong, "kind")
        .into_iter()
        .filter(|kind| kind.contains("dhcp") || kind.contains("nowhere"))
        .collect();
    assert_eq!(told, Vec::<String>::new(), "{wrong:#}");
    assert_eq!(rows[0]["site"], format!("lab:{LAB_ID}"));
}

#[tokio::test]
async fn nobody_has_to_type_what_a_configuration_says() {
    let network = Network::with(&["BR1"]).await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    let before = facts(&network, &id).await;
    for fact in ["range", "gateway", "vlan", "dns", "served_by", "fill"] {
        assert_eq!(before[fact], Value::Null, "{fact} is not known: {before:#}");
    }

    kept(&network, "BR1", BRANCH).await;
    let after = facts(&network, &id).await;
    assert_eq!(spans(&after["range"]["value"]), ["10.20.0.101-10.20.0.104"]);
    assert_eq!(after["gateway"]["value"], json!(["10.20.0.1"]));
    assert_eq!(
        after["vlan"]["value"],
        json!({"vid": 20, "name": "OFFICE-PCS"})
    );
    assert_eq!(after["dns"]["value"], json!(["10.20.0.53", "10.20.0.54"]));
    assert_eq!(after["served_by"]["value"], "BR1 (OFFICE)");
    for fact in ["range", "gateway", "vlan", "dns", "served_by"] {
        assert_eq!(after[fact]["from"], "configuration", "{fact}");
        assert_eq!(after[fact]["differs"], json!([]), "{fact}");
        assert_eq!(after[fact]["read_from"][0]["device"], "BR1", "{fact}");
    }
    // The record is as somebody typed it: nothing was written into it.
    let record = network.ok("ipam.prefix.get", json!({"id": id})).await["prefix"].clone();
    for field in ["gateway", "vlan_id", "dhcp"] {
        assert_eq!(record[field], Value::Null, "{field}");
    }

    // A device that leaves takes its word along.
    network
        .ok("devices.delete", json!({"ids": [network.id("BR1")]}))
        .await;
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(facts(&network, &id).await, before);
}

#[tokio::test]
async fn what_a_person_typed_wins_and_the_difference_is_shown() {
    let network = Network::with(&["BR1"]).await;
    kept(&network, "BR1", BRANCH).await;
    let id = documented(
        &network,
        json!({
            "cidr": "10.20.0.0/24", "gateway": "10.20.0.254", "vlan_id": 21,
            "dns": ["10.20.0.54", "10.20.0.53"], "served_by": "the server in the cellar",
            "dhcp": {"start": "10.20.0.50", "end": "10.20.0.104"},
        }),
    )
    .await;
    let found = facts(&network, &id).await;
    assert_eq!(spans(&found["range"]["value"]), ["10.20.0.50-10.20.0.104"]);
    assert_eq!(
        spans(&found["range"]["differs"][0]["value"]),
        ["10.20.0.101-10.20.0.104"]
    );
    assert_eq!(found["gateway"]["value"], json!(["10.20.0.254"]));
    assert_eq!(
        found["gateway"]["differs"][0]["value"],
        json!(["10.20.0.1"])
    );
    assert_eq!(found["vlan"]["value"]["vid"], 21);
    assert_eq!(found["vlan"]["differs"][0]["value"]["vid"], 20);
    assert_eq!(found["served_by"]["value"], "the server in the cellar");
    assert_eq!(found["served_by"]["differs"][0]["value"], "BR1 (OFFICE)");
    // The order name servers are written in is no difference.
    assert_eq!(found["dns"]["from"], "plan");
    assert_eq!(found["dns"]["differs"], json!([]));
    assert_eq!(found["dns"]["read_from"][0]["device"], "BR1");
    assert_eq!(
        found["fill"]["size"], 55,
        "how full the range is that somebody typed"
    );

    // Taken back, and the configuration speaks for itself again.
    network
        .ok(
            "ipam.prefix.save",
            json!({"id": id, "cidr": "10.20.0.0/24", "gateway": "", "vlan_id": 0, "dns": [],
                   "served_by": "", "dhcp": {"start": "", "end": ""}}),
        )
        .await;
    let found = facts(&network, &id).await;
    for fact in ["range", "gateway", "vlan", "dns", "served_by"] {
        assert_eq!(found[fact]["from"], "configuration", "{fact}: {found:#}");
    }
}

#[tokio::test]
async fn a_range_written_down_with_the_routers_own_address_in_it_is_the_same_range() {
    let network = Network::with(&["BR1"]).await;
    let whole = "ip dhcp excluded-address 10.20.0.1\nip dhcp pool OFFICE\n \
                 network 10.20.0.0 255.255.255.0\n default-router 10.20.0.1\n!\n\
                 interface Vlan20\n ip address 10.20.0.1 255.255.255.0\n";
    kept(&network, "BR1", whole).await;
    let of = async |start: &str| {
        let id = documented(
            &network,
            json!({"cidr": "10.20.0.0/24", "dhcp": {"start": start, "end": "10.20.0.254"}}),
        )
        .await;
        list(&facts(&network, &id).await["range"]["differs"]).len()
    };
    assert_eq!(of("10.20.0.1").await, 0);
    let id = list(&network.ok("ipam.prefixes", json!({})).await)[0]["id"].clone();
    network
        .ok(
            "ipam.prefix.save",
            json!({"id": id, "cidr": "10.20.0.0/24",
                   "dhcp": {"start": "10.20.0.3", "end": "10.20.0.254"}}),
        )
        .await;
    let found = facts(&network, id.as_str().expect("an id")).await;
    assert_eq!(list(&found["range"]["differs"]).len(), 1, "{found:#}");
}

#[tokio::test]
async fn what_is_typed_wrong_is_refused_and_says_which_field_it_was() {
    let network = Network::with(&[]).await;
    for (field, value, says) in [
        ("dns", json!(["10.0.0.53", "dns1"]), "dns1"),
        ("dhcp_alert_pct", json!(101), "100"),
        ("vlan_id", json!(4095), "4094"),
    ] {
        let err = network
            .app
            .rpc(
                "ipam.prefix.save",
                json!({"cidr": "10.20.0.0/24", field: value}),
            )
            .await
            .expect_err(field);
        assert_eq!(err.code, "invalid", "{err}");
        assert!(err.message.contains(says), "{field}: {err}");
        assert!(!err.message.contains("  "), "{err}");
    }
}

/// An export that was recorded from RouterOS 7.16.2 and one from 6.49.17,
/// both on 1 January 2027: the lines about addresses.
#[tokio::test]
async fn a_router_of_another_make_is_read_in_its_own_words() {
    const EXPORT: &str = "\
/interface vlan add comment=users interface=bridge1 name=vlan10 vlan-id=10
/ip pool add name=pool10 ranges=10.20.10.100-10.20.10.200
/ip address add address=10.20.10.1/24 comment=\"users gw\" interface=vlan10 network=10.20.10.0
/ip dhcp-server add address-pool=pool10 interface=vlan10 name=dhcp10
/ip dhcp-server network add address=10.20.10.0/24 dns-server=10.20.10.1 gateway=10.20.10.1
";
    let network = Network::with(&["MT7", "MT6"]).await;
    for name in ["MT7", "MT6"] {
        network
            .ok(
                "devices.update",
                json!({"id": network.id(name), "profile": "mikrotik_routeros"}),
            )
            .await;
    }
    let seven = documented(&network, json!({"cidr": "10.20.10.0/24"})).await;
    let six = documented(&network, json!({"cidr": "10.20.11.0/24"})).await;
    network.keep_configuration("MT7", EXPORT);
    let older = EXPORT
        .replace("10.20.10.", "10.20.11.")
        .replace("address-pool=pool10 ", "address-pool=pool10 disabled=no ");
    network.keep_configuration("MT6", &older);
    network.ok("ipam.sync", json!({})).await;
    for (id, device, net) in [(&seven, "MT7", "10.20.10"), (&six, "MT6", "10.20.11")] {
        let found = facts(&network, id).await;
        assert_eq!(
            spans(&found["range"]["value"]),
            [format!("{net}.100-{net}.200")],
            "{found:#}"
        );
        assert_eq!(found["fill"]["size"], 101);
        assert_eq!(found["gateway"]["value"], json!([format!("{net}.1")]));
        assert_eq!(found["vlan"]["value"]["vid"], 10);
        assert_eq!(found["served_by"]["value"], format!("{device} (dhcp10)"));
        assert_eq!(found["fill"]["window_s"], 30 * 60);
    }
}

/// A switch that answers DHCP in words nobody has taught Nocturne.
#[tokio::test]
async fn a_range_that_is_not_read_is_not_known_and_never_called_free() {
    let network = Network::with(&["CORE"]).await;
    let id = documented(&network, json!({"cidr": "10.10.30.0/24"})).await;
    kept(
        &network,
        "CORE",
        "dhcp server\n   subnet 10.10.30.0/24\n      range 10.10.30.100 10.10.30.200\n      \
         default-gateway 10.10.30.1\n",
    )
    .await;
    let detail = network.ok("ipam.prefix.get", json!({"id": id})).await;
    assert_eq!(detail["facts"]["range"], Value::Null);
    assert_eq!(detail["facts"]["fill"], Value::Null);
    assert_eq!(detail["facts"]["gateway"]["value"], json!(["10.10.30.1"]));
    assert_eq!(each(&detail["dhcp_not_read"], "device"), ["CORE"]);
    let next = network
        .ok("ipam.next_address", json!({"prefix_id": id}))
        .await;
    assert_eq!(each(&next["dhcp_not_read"], "cidr"), ["10.10.30.0/24"]);

    // The field to type it is there, and then it is known.
    network
        .ok(
            "ipam.prefix.save",
            json!({"id": id, "cidr": "10.10.30.0/24",
                   "dhcp": {"start": "10.10.30.100", "end": "10.10.30.200"}}),
        )
        .await;
    assert_eq!(facts(&network, &id).await["fill"]["size"], 101);
}

// --------------------------------------------------------------- how full

#[tokio::test]
async fn who_was_there_in_the_last_lease_time_still_holds_an_address() {
    let network = Network::with(&["BR1"]).await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    kept(&network, "BR1", BRANCH).await;
    let unknown = facts(&network, &id).await["fill"].clone();
    assert_eq!(
        (&unknown["seen"], &unknown["pct"], &unknown["size"]),
        (&Value::Null, &Value::Null, &json!(4)),
        "no table was read, so nobody knows: {unknown:#}"
    );
    assert!(
        unknown["says"]
            .as_str()
            .is_some_and(|says| says.contains("not known") && says.contains("BR1")),
        "{unknown:#}"
    );
    assert_eq!(
        network.ok("ipam.prefixes", json!({})).await[0]["fill"],
        Value::Null
    );

    // One left nine hours ago, one seven hours ago, one is there, and one is
    // there that has an address of its own.
    for (ago, seen) in [
        (9 * HOUR, vec![("10.20.0.101", A, "0")]),
        (7 * HOUR, vec![("10.20.0.102", B, "0")]),
        (
            MINUTE,
            vec![
                ("10.20.0.103", C, "0"),
                ("10.20.0.9", "00:1b:21:00:00:0d", "0"),
            ],
        ),
    ] {
        network.arp("BR1", minutes_ago(0) - ago, &seen).await;
    }
    let fill = facts(&network, &id).await["fill"].clone();
    assert_eq!(
        (&fill["seen"], &fill["size"], &fill["pct"]),
        (&json!(2), &json!(4), &json!(50.0)),
        "{fill:#}"
    );
    assert_eq!(fill["says"], "2 of 4 seen in use");
    assert_eq!(fill["tables_of"], json!(["BR1"]));
    let estimate = fill["estimate"].as_str().unwrap_or_default();
    assert!(
        estimate.starts_with("An estimate from the ARP table of BR1")
            && estimate.contains("8 hours"),
        "{estimate}"
    );
    assert!(!says_an_epoch(estimate), "{estimate}");
    let row = network.ok("ipam.prefixes", json!({})).await[0]["fill"].clone();
    assert_eq!(
        row,
        json!({"pct": 50.0, "over": false, "says": "2 of 4 seen in use"})
    );
}

#[tokio::test]
async fn a_table_of_last_week_says_who_was_there_last_week() {
    let network = Network::with(&["BR1"]).await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    kept(&network, "BR1", BRANCH).await;
    let then = minutes_ago(0) - 7 * DAY;
    network.arp("BR1", then, &[("10.20.0.101", A, "0")]).await;
    let fill = facts(&network, &id).await["fill"].clone();
    assert_eq!((&fill["seen"], &fill["as_of"]), (&json!(1), &json!(then)));
}

/// The address a pool keeps for one client is given away, whether that client
/// is there or not.
#[tokio::test]
async fn an_address_that_is_kept_for_a_client_is_not_left_for_another() {
    let network = Network::with(&["BR1"]).await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    let with_host = format!(
        "{BRANCH}!\nip dhcp pool PRINTER\n host 10.20.0.104 255.255.255.0\n hardware-address 001b.2100.000f\n"
    );
    kept(&network, "BR1", &with_host).await;
    network
        .arp("BR1", minutes_ago(1), &[("10.20.0.101", A, "0")])
        .await;
    let fill = facts(&network, &id).await["fill"].clone();
    assert_eq!(
        (&fill["seen"], &fill["kept"], &fill["pct"]),
        (&json!(1), &json!(1), &json!(50.0))
    );
    assert_eq!(
        fill["says"],
        "1 of 4 seen in use and 1 kept for a client each"
    );
    let row = network.address("10.20.0.104").await;
    assert_eq!(row["handed_out_by"], json!(["the DHCP pool OFFICE on BR1"]));
}

/// A way to see what is raised and cleared.
type Told = Arc<Mutex<Vec<(String, Value)>>>;

async fn with_alerts() -> (Network, Told) {
    let told: Told = Arc::default();
    let keep = told.clone();
    let network = Network::build(&["BR1"], move |builder| {
        for method in ["alerts.raise", "alerts.clear"] {
            let keep = keep.clone();
            builder
                .router
                .add(method, move |_: nocturne_app::App, params: Value| {
                    keep.lock()
                        .expect("no test thread panicked with it")
                        .push((method.to_string(), params));
                    async move { Ok(json!({"id": "a1"})) }
                });
        }
    })
    .await;
    (network, told)
}

/// What was said since it was asked last: `raise severity` or `clear`.
fn said(told: &Told) -> Vec<String> {
    told.lock()
        .expect("no test thread panicked with it")
        .drain(..)
        .map(|(method, params)| {
            assert_eq!(params["dedup_key"], "ipam:dhcp_full:10.20.0.0/24");
            let text = params["detail"].as_str().or(params["note"].as_str());
            assert!(!says_an_epoch(text.unwrap_or_default()), "{params:#}");
            format!(
                "{} {}{}",
                method.trim_start_matches("alerts."),
                params["severity"].as_str().unwrap_or_default(),
                text.unwrap_or_default().lines().next().unwrap_or_default()
            )
        })
        .collect()
}

const ALL: [&str; 4] = ["10.20.0.101", "10.20.0.102", "10.20.0.103", "10.20.0.104"];

/// Let so many of the four addresses be in use at this moment, and nobody else.
async fn in_use(network: &Network, at: i64, count: usize) {
    let seen: Vec<(&str, &str, &str)> = ALL[..count].iter().map(|ip| (*ip, A, "0")).collect();
    network.arp("BR1", at, &seen).await;
}

#[tokio::test]
async fn a_range_that_runs_out_is_told_once_and_taken_back_when_there_is_room() {
    let (network, told) = with_alerts().await;
    let id = documented(
        &network,
        json!({"cidr": "10.20.0.0/24", "name": "Office", "dhcp_alert_pct": 75}),
    )
    .await;
    kept(&network, "BR1", BRANCH).await;
    let day = |day: i64| minutes_ago(0) - (10 - day) * DAY;
    in_use(&network, day(1), 2).await;
    assert_eq!(said(&told), Vec::<String>::new(), "half of it is not full");

    in_use(&network, day(2), 3).await;
    assert_eq!(said(&told), ["raise medium3 of 4 seen in use"]);
    in_use(&network, day(3), 3).await;
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(said(&told), Vec::<String>::new(), "once is enough");

    // Nothing is left at all: that is worse, and worth a second word.
    in_use(&network, day(4), 4).await;
    assert_eq!(
        said(&told),
        ["raise high4 of 4 seen in use: nobody new will get an address"]
    );
    let fill = facts(&network, &id).await["fill"].clone();
    assert_eq!(
        (&fill["pct"], &fill["limit_pct"]),
        (&json!(100.0), &json!(75))
    );
    assert_eq!(
        network.ok("ipam.prefixes", json!({})).await[0]["fill"]["over"],
        true
    );
    in_use(&network, day(5), 3).await;
    assert_eq!(said(&told), Vec::<String>::new(), "still at the limit");

    in_use(&network, day(6), 1).await;
    assert_eq!(
        said(&told),
        ["clear There is room again: 1 of 4 seen in use"]
    );
    in_use(&network, day(7), 4).await;
    assert_eq!(said(&told).len(), 1, "and it is told again the next time");
}

#[tokio::test]
async fn a_limit_of_a_block_wins_over_the_setting_and_nought_means_never() {
    let (network, told) = with_alerts().await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    kept(&network, "BR1", BRANCH).await;
    in_use(&network, minutes_ago(5), 3).await;
    assert_eq!(said(&told), Vec::<String>::new(), "75 of 90 per cent");

    let limit = async |value: Value| {
        let save = json!({"id": id, "cidr": "10.20.0.0/24", "dhcp_alert_pct": value});
        network.ok("ipam.prefix.save", save).await;
        // Saving has the alerts follow beside it; a sync waits for them.
        network.ok("ipam.sync", json!({})).await;
    };
    limit(json!(50)).await;
    assert_eq!(said(&told), ["raise medium3 of 4 seen in use"]);
    limit(json!(0)).await;
    assert_eq!(
        said(&told),
        ["clear Alerts about the DHCP range of 10.20.0.0/24 were switched off"]
    );
    limit(Value::Null).await;
    assert_eq!(
        facts(&network, &id).await["fill"]["limit_pct"],
        90,
        "the setting counts again"
    );
    assert_eq!(said(&told), Vec::<String>::new());

    // The setting for everybody.
    network
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"dhcp_full_pct": 60}}),
        )
        .await;
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(said(&told).len(), 1);
    // A range that is gone cannot be full.
    kept(&network, "BR1", "hostname BR1\n").await;
    assert_eq!(
        said(&told),
        ["clear No DHCP range of 10.20.0.0/24 is known any more"]
    );
}

/// A block inside a served network shows the range and leaves the alert to the
/// network's own block: one trouble is one alert.
#[tokio::test]
async fn a_part_of_a_network_raises_nothing_of_its_own() {
    let (network, told) = with_alerts().await;
    documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    let part = documented(&network, json!({"cidr": "10.20.0.64/26"})).await;
    kept(&network, "BR1", BRANCH).await;
    in_use(&network, minutes_ago(5), 4).await;
    assert_eq!(said(&told).len(), 1, "and its key is the network's");
    assert_eq!(facts(&network, &part).await["fill"]["seen"], 4);

    // Nor does it need a server to know its router: a range that was typed is
    // asked of whoever routes the network around it.
    let routes = "interface Vlan20\n ip address 10.20.0.1 255.255.255.0\n";
    kept(&network, "BR1", routes).await;
    let typed = json!({
        "id": part, "cidr": "10.20.0.64/26",
        "dhcp": {"start": "10.20.0.101", "end": "10.20.0.110"}
    });
    network.ok("ipam.prefix.save", typed).await;
    let fill = facts(&network, &part).await["fill"].clone();
    assert_eq!(
        (&fill["seen"], &fill["size"]),
        (&json!(4), &json!(10)),
        "{fill:#}"
    );
}

/// A plan that says "10.20.0.0/16: HQ" and no more: the full network in it is
/// told, its gateway is not the gateway of everything, and the room in the
/// other one does not hide it.
#[tokio::test]
async fn a_full_network_in_a_wider_block_is_not_hidden_by_the_room_around_it() {
    let (network, told) = with_alerts().await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/16", "name": "HQ"})).await;
    let more = "ip dhcp pool GUEST\n network 10.20.9.0 255.255.255.0\n!\n\
                interface Vlan90\n ip address 10.20.9.1 255.255.255.0\n!\nend\n";
    kept(&network, "BR1", &BRANCH.replace("end\n", more)).await;
    in_use(&network, minutes_ago(5), 4).await;

    let found = facts(&network, &id).await;
    for field in ["range", "gateway", "vlan", "dns", "served_by", "fill"] {
        assert_eq!(found[field], Value::Null, "{field} is that of a part");
    }
    assert_eq!(
        each(&found["within"], "cidr"),
        ["10.20.0.0/24", "10.20.9.0/24"]
    );
    assert_eq!(
        each(&json!([found["within"][0]["fill"]]), "says"),
        ["4 of 4 seen in use: nobody new will get an address"]
    );
    assert_eq!(
        said(&told),
        ["raise high4 of 4 seen in use: nobody new will get an address"]
    );
    let row = network
        .ok("ipam.prefix.get", json!({"id": id, "addresses": false}))
        .await["prefix"]["fill"]
        .clone();
    assert_eq!(
        (&row["over"], &row["says"]),
        (
            &json!(true),
            &json!("10.20.0.0/24: 4 of 4 seen in use: nobody new will get an address")
        )
    );

    // Somebody makes a block of it: the same alert goes on, and it has the facts.
    let own = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    network.ok("ipam.sync", json!({})).await;
    assert_eq!(said(&told), Vec::<String>::new());
    assert_eq!(
        each(&facts(&network, &id).await["within"], "cidr"),
        ["10.20.9.0/24"]
    );
    assert_eq!(
        facts(&network, &own).await["gateway"]["value"],
        json!(["10.20.0.1"])
    );
}

// ------------------------------------------------------------ a fixed address

#[tokio::test]
async fn a_printer_gets_an_address_outside_the_range_and_hears_why() {
    let network = Network::with(&["BR1"]).await;
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    // Everything from .2 on is handed out, without a word about the plan.
    let config = BRANCH
        .replace("10.20.0.1 10.20.0.100", "10.20.0.1 10.20.0.1")
        .replace("10.20.0.105 10.20.0.254", "10.20.0.240 10.20.0.254");
    kept(&network, "BR1", &config).await;
    let next = network
        .ok("ipam.next_address", json!({"prefix_id": id, "count": 2}))
        .await;
    assert_eq!(next["addresses"], json!(["10.20.0.240", "10.20.0.241"]));
    assert_eq!(spans(&next["handed_out"]), ["10.20.0.2-10.20.0.239"]);
    assert_eq!(next["skipped"]["dhcp_range"], 238, "{next:#}");

    let reserved = network
        .ok(
            "ipam.address.reserve",
            json!({"prefix_id": id, "hostname": "printer"}),
        )
        .await;
    assert_eq!(reserved["address"]["ip"], "10.20.0.240");
    // Asked for by name it is given, and the pool has to hear of it.
    let inside = network
        .ok(
            "ipam.address.reserve",
            json!({"prefix_id": id, "ip": "10.20.0.50"}),
        )
        .await;
    let warnings = inside["warnings"].to_string();
    assert!(
        warnings.contains("the DHCP pool OFFICE on BR1") && warnings.contains("leave it out"),
        "{warnings}"
    );

    // What is free in the block is what nobody hands out.
    let free = network.ok("ipam.prefix.get", json!({"id": id})).await["free_ranges"].clone();
    assert_eq!(spans(&free), ["10.20.0.241-10.20.0.254"]);

    // Nothing at all outside it: it says so, and why.
    let whole = "ip dhcp pool OFFICE\n network 10.20.0.0 255.255.255.0\n!\n\
                 interface Vlan20\n ip address 10.20.0.1 255.255.255.0\n";
    kept(&network, "BR1", whole).await;
    let err = network
        .app
        .rpc("ipam.address.reserve", json!({"prefix_id": id}))
        .await
        .expect_err("everything is handed out");
    assert!(err.message.contains("DHCP"), "{err}");
}

// ------------------------------------------------------------ contradictions

#[tokio::test]
async fn a_pool_that_gives_its_gateway_away_is_named() {
    let network = Network::with(&["BR1"]).await;
    let forgot = BRANCH.replace("10.20.0.1 10.20.0.100", "10.20.0.10 10.20.0.100");
    // The router keeps its own address to itself, whatever is left out.
    kept(&network, "BR1", &forgot).await;
    assert_eq!(
        conflicts(&network, "dhcp_gives_gateway").await,
        [] as [Value; 0]
    );

    // The gateway is another router's, and nobody left it out.
    let other = forgot.replace("default-router 10.20.0.1", "default-router 10.20.0.2");
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    kept(&network, "BR1", &other).await;
    let found = conflicts(&network, "dhcp_gives_gateway").await;
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(
        found[0]["id"],
        format!(
            "ipam:dhcp_gives_gateway:{}:10.20.0.0/24:10.20.0.2",
            network.id("BR1")
        )
    );
    assert_eq!(found[0]["prefix_id"], json!(id));
    let detail = found[0]["detail"].as_str().unwrap_or_default();
    assert!(
        detail.starts_with("The DHCP pool OFFICE on BR1 hands out 10.20.0.2")
            && !detail.contains("  "),
        "{detail}"
    );
    // The plan says which one is the gateway, and the pool does not know it.
    network
        .ok(
            "ipam.prefix.save",
            json!({"id": id, "cidr": "10.20.0.0/24", "gateway": "10.20.0.3"}),
        )
        .await;
    assert_eq!(conflicts(&network, "dhcp_gives_gateway").await.len(), 2);

    // Put aside like any other, and back when it changes.
    network
        .ok(
            "ipam.conflict.dismiss",
            json!({"id": found[0]["id"], "reason": "a lab"}),
        )
        .await;
    assert_eq!(conflicts(&network, "dhcp_gives_gateway").await.len(), 1);

    network
        .ok(
            "ipam.prefix.save",
            json!({"id": id, "cidr": "10.20.0.0/24", "gateway": ""}),
        )
        .await;
    kept(&network, "BR1", BRANCH).await;
    assert_eq!(
        conflicts(&network, "dhcp_gives_gateway").await,
        [] as [Value; 0]
    );
}

/// Two distribution switches, each with its own address in the network.
fn half(own: u8, left_out: &str) -> String {
    format!(
        "{left_out}\nip dhcp pool OFFICE\n network 10.20.0.0 255.255.255.0\n!\n\
         interface Vlan20\n ip address 10.20.0.{own} 255.255.255.0\n"
    )
}

#[tokio::test]
async fn two_servers_that_hand_out_the_same_addresses_are_named() {
    let mut network = Network::with(&["DS1", "DS2"]).await;
    let (low, high) = (
        "ip dhcp excluded-address 10.20.0.101 10.20.0.254",
        "ip dhcp excluded-address 10.20.0.1 10.20.0.90",
    );
    network.keep_configuration("DS1", &half(2, low));
    kept(&network, "DS2", &half(3, high)).await;
    let found = conflicts(&network, "dhcp_overlap").await;
    assert_eq!(found.len(), 1, "{found:#?}");
    let detail = found[0]["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("10.20.0.91 to 10.20.0.100")
            && detail.contains("DS1")
            && detail.contains("DS2"),
        "{detail}"
    );
    assert_eq!(
        found[0]["id"],
        format!(
            "ipam:dhcp_overlap:{}:{}:10.20.0.0/24",
            network.id("DS1"),
            network.id("DS2")
        )
    );

    // Half each is how it is meant to be.
    let high = "ip dhcp excluded-address 10.20.0.1 10.20.0.100";
    kept(&network, "DS2", &half(3, high)).await;
    assert_eq!(conflicts(&network, "dhcp_overlap").await, [] as [Value; 0]);
    let id = documented(&network, json!({"cidr": "10.20.0.0/24"})).await;
    let found = facts(&network, &id).await;
    assert_eq!(
        found["fill"]["size"], 253,
        "one range from two servers; DS1 knows nothing of .3, which is DS2's own: {found:#}"
    );

    // A lab is numbered like the real network, and is not in its way.
    network.add("VDS", Some(LAB)).await;
    kept(&network, "VDS", &half(9, "")).await;
    assert_eq!(conflicts(&network, "dhcp_overlap").await, [] as [Value; 0]);
}

#[tokio::test]
async fn a_relay_that_asks_nobody_is_named() {
    let network = Network::with(&["DS1", "BR1"]).await;
    let asks = |whom: &str| {
        format!(
            "interface Vlan20\n ip address 10.20.0.1 255.255.255.0\n ip helper-address {whom}\n!\n\
             interface Vlan99\n ip address 10.99.0.1 255.255.255.0\n"
        )
    };
    let serves = "ip dhcp pool OFFICE\n network 10.20.0.0 255.255.255.0\n!\n\
                  interface Loopback0\n ip address 10.255.0.1 255.255.255.255\n";
    network.keep_configuration("BR1", serves);
    kept(&network, "DS1", &asks("10.255.0.1")).await;
    assert_eq!(
        conflicts(&network, "helper_nowhere").await,
        [] as [Value; 0]
    );

    // A device that hands out nothing for that network.
    kept(&network, "BR1", &serves.replace("10.20.0.0", "10.30.0.0")).await;
    let found = conflicts(&network, "helper_nowhere").await;
    assert_eq!(found.len(), 1, "{found:#?}");
    let detail = found[0]["detail"].as_str().unwrap_or_default();
    assert!(
        detail.contains("DS1 (Vlan20)") && detail.contains("that is BR1"),
        "{detail}"
    );
    assert_eq!(
        found[0]["id"],
        format!(
            "ipam:helper_nowhere:{}:Vlan20:10.255.0.1",
            network.id("DS1")
        )
    );

    // An address nobody is known to have may be any server in the world.
    kept(&network, "DS1", &asks("172.20.1.1")).await;
    assert_eq!(
        conflicts(&network, "helper_nowhere").await,
        [] as [Value; 0]
    );
    // One in a network that was looked at, where nobody has it, may not.
    kept(&network, "DS1", &asks("10.99.0.5")).await;
    assert_eq!(
        conflicts(&network, "helper_nowhere").await,
        [] as [Value; 0],
        "nobody has looked yet"
    );
    network
        .arp("DS1", minutes_ago(1), &[("10.99.0.7", A, "0")])
        .await;
    assert_eq!(conflicts(&network, "helper_nowhere").await.len(), 1);
    network
        .arp("DS1", minutes_ago(0), &[("10.99.0.5", A, "0")])
        .await;
    assert_eq!(
        conflicts(&network, "helper_nowhere").await,
        [] as [Value; 0]
    );
}

#[tokio::test]
async fn a_pool_for_a_network_no_interface_has_is_named() {
    let network = Network::with(&["BR1", "R2"]).await;
    let old = format!("{BRANCH}!\nip dhcp pool OLD\n network 10.77.0.0 255.255.255.0\n");
    kept(&network, "BR1", &old).await;
    let found = conflicts(&network, "pool_nowhere").await;
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(
        found[0]["id"],
        format!("ipam:pool_nowhere:{}:10.77.0.0/24", network.id("BR1"))
    );
    assert_eq!(found[0]["involved"][0]["pool"], "OLD");
    // Another router has it: then it is a server for somebody else's network.
    network
        .configured("R2", minutes_ago(1), &[("Gi0/1", "10.77.0.1/24")])
        .await;
    assert_eq!(conflicts(&network, "pool_nowhere").await, [] as [Value; 0]);
}

// ------------------------------------------------------------- in and out

#[tokio::test]
async fn a_plan_goes_out_and_comes_back_with_all_of_it() {
    let network = Network::with(&[]).await;
    let save = json!({
        "cidr": "10.20.0.0/24", "dns": ["10.20.0.53", "1.1.1.1"], "served_by": "the firewall",
        "dhcp_alert_pct": 80, "dhcp": {"start": "10.20.0.100", "end": "10.20.0.200"},
    });
    let id = documented(&network, save).await;
    let out = network.ok("ipam.export", json!({"kind": "prefixes"})).await;
    let text = out["text"]
        .as_str()
        .unwrap_or_else(|| panic!("the file: {out:#}"))
        .to_string();
    assert!(text.contains("10.20.0.53;1.1.1.1"), "{text}");
    network
        .ok(
            "ipam.prefix.save",
            json!({"id": id, "cidr": "10.20.0.0/24", "dns": [], "served_by": "", "dhcp_alert_pct": null}),
        )
        .await;
    network
        .ok(
            "ipam.import",
            json!({"kind": "prefixes", "text": text, "dry_run": false}),
        )
        .await;
    let back = network.ok("ipam.prefix.get", json!({"id": id})).await["prefix"].clone();
    assert_eq!(back["dns"], json!(["10.20.0.53", "1.1.1.1"]), "{back:#}");
    assert_eq!(back["served_by"], "the firewall");
    assert_eq!(back["dhcp_alert_pct"], 80);

    let wrong = "cidr,dns,dhcp_alert_pct\n10.21.0.0/24,dns1,\n10.22.0.0/24,,viel\n";
    let preview = network
        .ok(
            "ipam.import",
            json!({"kind": "prefixes", "text": wrong, "dry_run": true}),
        )
        .await;
    assert_eq!(each(&preview["rows"], "status"), ["invalid", "invalid"]);
}
