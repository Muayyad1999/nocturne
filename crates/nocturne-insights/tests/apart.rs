//! A lab is another world.
//!
//! A twin of the real network has its names, its addresses, its MAC addresses
//! and its VLANs, because that is what a twin is for. None of it is a finding
//! about the original, and nothing in a lab changes one.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Recorder, With, builder, collected, config, scan};
use nocturne_app::error::AppResult;
use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::model::{LabRef, Transport};
use nocturne_app::{App, util};
use nocturne_drivers::model::Kind;
use parking_lot::Mutex;
use serde_json::{Value, json};

/// Where a network stands.
#[derive(Clone, Copy)]
enum In {
    TheRealWorld,
    Lab(&'static str, &'static str),
}

const REAL: In = In::TheRealWorld;
const TWIN: In = In::Lab("campus", "Campus");
const BRANCH: In = In::Lab("branch", "Branch");

/// A device the way a person adds it, or the way the lab feature does.
fn device(app: &App, stands: In, name: &str, address: &str) -> String {
    let placed = match stands {
        In::TheRealWorld => DeviceInput {
            name: Some(name.to_string()),
            address: Some(address.to_string()),
            transport: Some(Transport::Ssh),
            ..DeviceInput::default()
        },
        In::Lab(lab_id, lab) => DeviceInput {
            name: Some(format!("{lab}/{name}")),
            transport: Some(Transport::Sim),
            site: Some(format!("Lab: {lab}")),
            lab: Some(LabRef {
                lab_id: lab_id.to_string(),
                node: name.to_string(),
            }),
            ..DeviceInput::default()
        },
    };
    let input = DeviceInput {
        profile: Some("cisco_ios".to_string()),
        ..placed
    };
    let created = inventory::create(app, input).expect("the device is created");
    created.device.id
}

/// A configuration with nothing to say against it but what is in `extra`.
fn configuration(hostname: &str, extra: &str) -> String {
    format!(
        "hostname {hostname}\n\
         no ip http server\n\
         ntp server 192.0.2.1\n\
         logging host 10.0.0.9\n\
         snmp-server community n0t-a-gu3ss RO 10\n\
         enable secret 9 $9$abcdefghij$klmnopqrstuvwxyz\n\
         {extra}\
         line vty 0 4\n transport input ssh\n access-class 10 in\nend\n"
    )
}

fn managed(address: &str, mac: &str) -> Value {
    json!({
        "name": "Vlan99", "admin_up": true, "oper_up": true,
        "ipv4": [format!("{address}/24")], "mac": mac,
    })
}

fn on_vlan99(address: &str) -> String {
    format!("interface Vlan99\n ip address {address} 255.255.255.0\n")
}

/// Three switches and a host, the same wherever they stand. Only the host's
/// MAC address is the network's own: a lab invents one.
fn campus(app: &App, stands: In) -> BTreeMap<&'static str, String> {
    let host = match stands {
        In::TheRealWorld => "aabb.cc00.0050",
        In::Lab("campus", _) => "aabb.cc00.0051",
        In::Lab(..) => "aabb.cc00.0052",
    };
    [
        ("CORE1", "10.0.0.1"),
        ("SW1", "10.0.0.2"),
        ("SW2", "10.0.0.3"),
    ]
    .into_iter()
    .map(|(name, address)| {
        let id = device(app, stands, name, address);
        collected(
            app,
            &id,
            Kind::Interfaces,
            vec![managed(address, &format!("0011.2233.000{}", &address[7..]))],
        );
        let entry = json!({"ip": "10.0.0.50", "mac": host, "interface": "Vlan99"});
        collected(app, &id, Kind::Arp, vec![entry]);
        config(
            app.store(),
            &id,
            "running",
            &configuration(name, &on_vlan99(address)),
        );
        (name, id)
    })
    .collect()
}

/// Every open finding about the devices given, but for when it was seen last
/// and how often: that is what another scan of the same data may change.
async fn about(app: &App, devices: &BTreeSet<String>) -> Vec<Value> {
    let listed = app
        .rpc("insights.list", json!({"limit": 500, "include_lab": true}))
        .await
        .expect("list");
    let rows = listed["insights"].as_array().expect("insights");
    assert!(rows.len() < 500, "there may be more than were asked for");
    let mut about: Vec<Value> = rows
        .iter()
        .filter(|row| devices.contains(row["device_id"].as_str().expect("an id")))
        .cloned()
        .collect();
    for row in &mut about {
        row["last_seen"] = Value::Null;
        row["occurrences"] = Value::Null;
    }
    about.sort_by_key(|row| row["id"].to_string());
    about
}

fn ids(devices: &BTreeMap<&'static str, String>) -> BTreeSet<String> {
    devices.values().cloned().collect()
}

/// The row of a check in the coverage of the last scan.
async fn coverage_of(app: &App, check: &str) -> Value {
    let coverage = app
        .rpc("insights.coverage", json!({}))
        .await
        .expect("coverage");
    let rows = coverage["checks"].as_array().expect("checks");
    let row = rows.iter().find(|row| row["check"] == check);
    row.expect("a row of the check").clone()
}

fn alerts(app: &App, rule: &str) -> usize {
    let raised = app.state::<Recorder>();
    let raised = raised.alerts.lock();
    raised.iter().filter(|alert| alert["rule"] == rule).count()
}

#[tokio::test]
async fn a_twin_is_no_duplicate_of_its_original() {
    let app = builder(With {
        alerts: true,
        ..With::default()
    })
    .build();
    let real = campus(&app, REAL);
    scan(&app, json!({})).await;
    let before = about(&app, &ids(&real)).await;

    let twin = campus(&app, TWIN);
    let branch = campus(&app, BRANCH);
    scan(&app, json!({})).await;
    assert_eq!(about(&app, &ids(&real)).await, before);
    assert_eq!(common::open_subjects(&app, "duplicate_ip").await, [""; 0]);
    assert_eq!(alerts(&app, "insight: duplicate_ip"), 0, "nobody is woken");
    let row = coverage_of(&app, "duplicate_ip").await;
    assert_eq!(row["evaluated"], 9, "every device was judged: {row:#}");

    // Two switches of the twin on one address: that is a clash, there.
    collected(
        &app,
        &twin["SW2"],
        Kind::Interfaces,
        vec![managed("10.0.0.2", "0011.2233.0077")],
    );
    config(
        app.store(),
        &twin["SW2"],
        "running",
        &configuration("SW2", &on_vlan99("10.0.0.2")),
    );
    scan(&app, json!({})).await;
    assert_eq!(about(&app, &ids(&real)).await, before);
    let in_the_twin = about(&app, &ids(&twin)).await;
    let clash: Vec<&Value> = in_the_twin
        .iter()
        .filter(|row| row["check"] == "duplicate_ip")
        .collect();
    assert_eq!(clash.len(), 1, "{clash:#?}");
    assert_eq!(
        clash[0]["title"],
        "10.0.0.2/24 is configured on both Campus/SW1 and Campus/SW2"
    );
    assert_eq!(clash[0]["lab"], true);
    let named: BTreeSet<&str> = [&clash[0]["device_id"], &clash[0]["related"][0]["device_id"]]
        .into_iter()
        .map(|id| id.as_str().expect("an id"))
        .collect();
    assert_eq!(named, BTreeSet::from([&*twin["SW1"], &*twin["SW2"]]));
    let others = about(&app, &ids(&branch)).await;
    assert!(others.iter().all(|row| row["check"] != "duplicate_ip"));
}

#[tokio::test]
async fn a_clash_found_before_labs_were_kept_apart_is_resolved() {
    let app = builder(With::default()).build();
    campus(&app, REAL);
    let other = device(&app, REAL, "SW1-COPY", "10.0.0.2");
    collected(
        &app,
        &other,
        Kind::Interfaces,
        vec![managed("10.0.0.2", "0011.2233.0077")],
    );
    config(
        app.store(),
        &other,
        "running",
        &configuration("SW1", &on_vlan99("10.0.0.2")),
    );
    scan(&app, json!({})).await;
    assert_eq!(common::open_subjects(&app, "duplicate_ip").await.len(), 1);

    // What was compared with the real switch was one of a lab all along.
    let moved = DeviceInput {
        transport: Some(Transport::Sim),
        lab: Some(LabRef {
            lab_id: "campus".to_string(),
            node: "SW1".to_string(),
        }),
        ..DeviceInput::default()
    };
    inventory::update(&app, &other, moved).expect("the device moves into a lab");
    // A finding is resolved by two readings that do not show it any more.
    scan(&app, json!({})).await;
    common::read_again(&app).await;
    scan(&app, json!({})).await;
    assert_eq!(common::open_subjects(&app, "duplicate_ip").await, [""; 0]);
    let resolved = app
        .rpc(
            "insights.list",
            json!({"check": "duplicate_ip", "state": "resolved"}),
        )
        .await
        .expect("list");
    assert_eq!(resolved["insights"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn whoever_wants_no_labs_in_a_scan_wants_no_other_simulated_device_either() {
    let app = builder(With::default()).build();
    campus(&app, REAL);
    campus(&app, TWIN);
    let of_no_lab = DeviceInput {
        name: Some("Spare".to_string()),
        transport: Some(Transport::Sim),
        profile: Some("cisco_ios".to_string()),
        ..DeviceInput::default()
    };
    inventory::create(&app, of_no_lab).expect("the device is created");
    assert_eq!(scan(&app, json!({})).await["devices"], 7);
    app.rpc(
        "settings.set",
        json!({"section": "insights", "value": {"include_lab": false}}),
    )
    .await
    .expect("the setting is stored");
    assert_eq!(scan(&app, json!({})).await["devices"], 3);
}

#[tokio::test]
async fn the_links_of_the_whole_map_are_asked_for_and_not_those_of_a_view() {
    let app = builder(With {
        topology: true,
        ..With::default()
    })
    .build();
    campus(&app, REAL);
    scan(&app, json!({})).await;
    let asked = app.state::<Recorder>().topology.lock().clone();
    assert_eq!(asked, [json!({"layer": "physical", "filter": {}})]);
}

/// The changes there are, as the change engine lists them: newest first, at
/// most five hundred at a time, on from the change `cursor` names.
#[derive(Default)]
struct Changes(Mutex<Vec<Value>>);

async fn list_changes(app: App, params: Value) -> AppResult<Value> {
    let changes = app.state::<Changes>();
    let changes = changes.0.lock();
    let from = match params["cursor"].as_str() {
        None => 0,
        Some(cursor) => {
            let at = changes.iter().position(|change| change["id"] == cursor);
            at.expect("the cursor names a change") + 1
        }
    };
    let limit = params["limit"].as_u64().unwrap_or(50).clamp(1, 500) as usize;
    Ok(changes.iter().skip(from).take(limit).cloned().collect())
}

#[tokio::test]
async fn a_busy_lab_makes_no_change_of_a_real_device_one_from_outside() {
    let mut builder = builder(With::default());
    builder.state(Changes::default());
    builder.router.add("changes.list", list_changes);
    let app = builder.build();
    let real = campus(&app, REAL);
    let twin = campus(&app, TWIN);
    for id in [&real["SW1"], &real["SW2"]] {
        let text = configuration("SW", "vlan 77\n");
        config(app.store(), id, "running", &text);
    }
    let change = |id: String, device: &str| {
        let at = util::now_ms();
        json!({
            "id": id, "title": "a VLAN", "state": "applied", "updated_at": at,
            "devices": [{"device_id": device}],
        })
    };
    let only_real = vec![change("of-a-switch".to_string(), &real["SW1"])];
    let outside = || common::open_subjects(&app, "config_changed_outside_nocturne");

    *app.state::<Changes>().0.lock() = only_real.clone();
    scan(&app, json!({})).await;
    let before = outside().await;
    assert_eq!(before.len(), 1, "nobody changed SW2 from here: {before:?}");
    assert!(before[0].starts_with("SW2:"), "{before:?}");

    // Somebody practises in the twin for an afternoon.
    let mut all: Vec<Value> = (0..1_100)
        .map(|number| change(format!("practice-{number}"), &twin["SW1"]))
        .collect();
    all.extend(only_real);
    *app.state::<Changes>().0.lock() = all;
    scan(&app, json!({})).await;
    assert_eq!(outside().await, before);
}

#[tokio::test]
async fn no_device_is_not_the_first_simulated_one() {
    let app = builder(With::default()).build();
    campus(&app, TWIN);
    for (method, params) in [
        ("insights.list", json!({"device_id": " "})),
        ("insights.scan", json!({"device_ids": [""]})),
        ("insights.scan", json!({"id": ""})),
    ] {
        let refused = app.rpc(method, params).await.expect_err(method);
        assert_eq!(refused.code, "invalid", "{method}: {refused}");
    }
}

// ------------------------------------------------ any network, any others

/// How many networks are thrown.
const SEEDS: u64 = 24;

// So few of each that two networks can hardly miss each other.
const NAMES: &[&str] = &["SW1", "SW2", "SW3", "SW4", "CORE1", "CORE2", "R1", "R2"];
const PORTS: &[&str] = &[
    "GigabitEthernet0/1",
    "GigabitEthernet0/2",
    "GigabitEthernet0/3",
];
const MODELS: &[&str] = &["WS-C2960X-48FPD-L", "WS-C3850-24T"];
const VERSIONS: &[&str] = &["15.2(7)E7", "15.2(4)E10"];
const VLAN_NAMES: &[&str] = &["voice", "printers", "VLAN0020"];

/// SplitMix64. A seed is a network, so one that fails can be looked at again.
struct Dice(u64);

impl Dice {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        usize::try_from(mixed % limit as u64).expect("it is below a usize")
    }

    fn one_in(&mut self, chances: usize) -> bool {
        self.below(chances) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

fn mac(place: usize) -> String {
    format!("0011.2233.44{place:02x}")
}

fn port(dice: &mut Dice, name: &str) -> Value {
    json!({
        "name": name, "admin_up": true, "oper_up": true,
        "speed_bps": dice.pick(&[100_000_000u64, 1_000_000_000]),
        "duplex": dice.pick(&["full", "full", "half"]),
        "mtu": dice.pick(&[1500, 1500, 9000]),
        "mode": "trunk",
        "vlan": dice.pick(&[1, 1, 99]),
    })
}

/// What a neighbour protocol says about a device in one of the places.
fn report(dice: &mut Dice, local: &str) -> Value {
    let place = dice.below(NAMES.len());
    let (name, address) = match dice.below(4) {
        0 => (String::new(), format!("10.0.0.{}", place + 1)),
        1 => (format!("{}.example.net", NAMES[place]), String::new()),
        _ => (NAMES[place].to_string(), String::new()),
    };
    json!({
        "local_interface": local, "remote_interface": dice.pick(PORTS),
        "device": name, "address": address, "protocol": "cdp",
    })
}

/// A network out of the dice; the ids of its devices.
fn furnish(app: &App, dice: &mut Dice, stands: In) -> BTreeSet<String> {
    let mut devices = BTreeSet::new();
    for (place, name) in NAMES.iter().enumerate() {
        if dice.one_in(4) {
            continue;
        }
        // One address in a few is taken twice in the same network.
        let held = if dice.one_in(5) {
            dice.below(NAMES.len())
        } else {
            place
        };
        let address = format!("10.0.0.{}", held + 1);
        let id = device(app, stands, name, &address);
        let facts = json!({
            "hostname": name, "vendor": "Cisco", "os": "IOS", "uptime_s": 5_000_000,
            "model": dice.pick(MODELS), "os_version": dice.pick(VERSIONS),
        });
        collected(app, &id, Kind::Facts, vec![facts]);
        if !dice.one_in(6) {
            let mut rows: Vec<Value> = PORTS.iter().map(|name| port(dice, name)).collect();
            rows.push(managed(&address, &mac(place)));
            collected(app, &id, Kind::Interfaces, rows);
        }
        let rows = PORTS.iter().map(|local| report(dice, local)).collect();
        collected(app, &id, Kind::Neighbors, rows);
        if !dice.one_in(4) {
            let rows = [20, 30]
                .into_iter()
                .map(|vlan| json!({"id": vlan, "name": dice.pick(VLAN_NAMES), "status": "active"}))
                .collect();
            collected(app, &id, Kind::Vlans, rows);
        }
        if !dice.one_in(3) {
            let rows = (50..53)
                .map(|host| {
                    // A MAC address of a switch is one that nobody clashes with.
                    let place = dice.below(NAMES.len() + 40);
                    json!({
                        "ip": format!("10.0.0.{host}"), "mac": mac(place), "interface": "Vlan99",
                    })
                })
                .collect();
            collected(app, &id, Kind::Arp, rows);
        }
        if !dice.one_in(4) {
            let mut extra = on_vlan99(&address);
            if dice.one_in(6) {
                extra.push_str(&format!(" standby 1 ip {address}\n"));
            }
            config(app.store(), &id, "running", &configuration(name, &extra));
        }
        devices.insert(id);
    }
    devices
}

/// Throw a network where `stands` says, scan, throw the others beside it, and
/// scan again. Returns the checks that found something about the first.
async fn one_network(seed: u64, stands: In, others: &[In]) -> Vec<String> {
    let dice = &mut Dice(seed);
    let app = builder(With::default()).build();
    let devices = furnish(&app, dice, stands);
    scan(&app, json!({})).await;
    let before = about(&app, &devices).await;

    let count = 1 + dice.below(others.len());
    for other in &others[..count] {
        furnish(&app, dice, *other);
    }
    scan(&app, json!({})).await;
    let after = about(&app, &devices).await;
    assert_eq!(after, before, "seed {seed}");
    for row in &after {
        // It names nobody who is not of this network.
        for other in row["related"].as_array().into_iter().flatten() {
            let id = other["device_id"].as_str().expect("an id");
            assert!(devices.contains(id), "seed {seed}: {row:#}");
        }
    }
    after
        .iter()
        .map(|row| row["check"].as_str().expect("a check").to_string())
        .collect()
}

fn nothing_changes(stands: In, others: &[In]) {
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for seed in 0..SEEDS {
        // A runtime each: what an application does in the background goes on
        // for as long as its runtime, and all of these at once are more than a
        // machine has memory for.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        for check in runtime.block_on(one_network(seed, stands, others)) {
            *found.entry(check).or_default() += 1;
        }
    }
    // A test of nothing is seen to be one.
    for check in [
        "duplicate_ip",
        "vlan_name_inconsistent",
        "software_inconsistent",
        "duplex_mismatch",
        "speed_mismatch",
        "mtu_mismatch",
        "native_vlan_mismatch",
    ] {
        let count = found.get(check).copied().unwrap_or_default();
        assert!(count >= 5, "only {count} of {check}: {found:?}");
    }
}

#[test]
fn whatever_lab_is_built_nothing_changes_in_a_finding_about_a_real_device() {
    nothing_changes(REAL, &[TWIN, BRANCH, In::Lab("twin", "Twin of HQ")]);
}

#[test]
fn whatever_is_built_beside_a_lab_nothing_changes_in_a_finding_about_the_lab() {
    nothing_changes(TWIN, &[REAL, BRANCH]);
}
