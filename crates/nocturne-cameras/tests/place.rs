//! Where a camera hangs, and why that is not known.

mod common;

use common::*;
use nocturne_app::collect;
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::json;

#[tokio::test]
async fn a_camera_nobody_signed_in_to_has_its_switch_port_and_building() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    let camera = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    // Nobody said where it is, no login was given, and it was not asked.
    net.arp("192.0.2.14", &mac(14));
    net.learn(&mac(14), vec![alone(&switch, "GigabitEthernet1/0/7")]);

    let row = net.row(&camera).await;
    let place = &row["where"];
    assert_eq!(place["switch"]["name"], "SW-B2");
    assert_eq!(place["switch"]["port"], "Gi1/0/7");
    assert_eq!(place["building"]["name"], "Building B");
    assert_eq!(place["building"]["sure"], true);
    assert!(
        row["sentence"]
            .as_str()
            .unwrap()
            .contains("Building B. On SW-B2 Gi1/0/7"),
        "{row:#}"
    );

    // One building corrected on the switch is right on the camera.
    net.rpc(
        "devices.update",
        json!({"id": switch, "site": "Building C"}),
    )
    .await;
    assert_eq!(
        net.row(&camera).await["where"]["building"]["name"],
        "Building C"
    );
    let device = net.rpc("devices.get", json!({"id": camera})).await;
    assert_eq!(
        device["site"], "",
        "the building is not copied to the camera"
    );
}

#[tokio::test]
async fn the_row_says_where_it_hangs_or_why_that_is_not_known() {
    let net = net();
    let camera = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    assert_eq!(
        net.line(&camera).await,
        "Not known: no switch has been read yet"
    );

    let b2 = net.switch("SW-B2", "Building B").await;
    assert_eq!(
        net.line(&camera).await,
        "No router that was read lists 192.0.2.14, so its MAC address is not known"
    );

    net.arp("192.0.2.14", &mac(14));
    net.unread_switch("SW-9", "Building D").await;
    assert_eq!(
        net.line(&camera).await,
        "In no table. 1 of 2 switches were read; not SW-9 (never)"
    );

    // Alone there is not the same as plugged in directly.
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    let row = net.row(&camera).await;
    assert_eq!(
        row["where"]["line"],
        "SW-B2 port 7, alone there: directly, or through something nobody can read · Building B"
    );
    assert_eq!(row["where"]["exact"], false);

    // Most small switches cannot be asked. The second offer opens the form
    // that writes one down, with the switch and the port in it.
    let between = &row["where"]["offers"][1];
    assert_eq!(between["label"], "A small switch stands between: name it");
    // In a list it is one press, beside the line.
    assert_eq!(between["beside"], "Small switch");
    assert!(row["where"]["offers"][0].get("beside").is_none(), "{row:#}");
    assert_eq!(
        between["does"]["go"],
        format!("/cameras?box={b2}&port=7"),
        "{between:#}"
    );

    // The offer beside it is the whole call: pressing it proves the port.
    let offer = &row["where"]["offers"][0];
    assert_eq!(offer["label"], "Plugged in directly");
    net.rpc(
        offer["does"]["method"].as_str().unwrap(),
        offer["does"]["params"].clone(),
    )
    .await;
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["line"], "SW-B2 port 7 · Building B");
    assert_eq!(row["where"]["exact"], true);

    // A person's word falls when a second device shows on that port.
    net.learn(&mac(14), vec![with(&b2, "7", 2)]);
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["word"], "behind");
    assert_eq!(row["where"]["exact"], false);
    assert!(
        row["where"]["doubt"]
            .as_str()
            .unwrap()
            .contains("another device is on 7"),
        "{row:#}"
    );
}

#[tokio::test]
async fn a_port_with_several_and_no_name_gives_no_building_until_it_is_named() {
    let net = net();
    let core = net.switch("SW-CORE", "Building A").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![with(&core, "GigabitEthernet1/0/8", 9)]);
    let row = net.row(&camera).await;
    assert_eq!(
        row["where"]["line"],
        "Behind SW-CORE Gi1/0/8 with 8 others; nobody has named what is there"
    );
    assert!(row["where"].get("building").is_none(), "{row:#}");

    // Somebody names the box there, and where it stands.
    let outcome = net
        .add(json!({"boxes": [{
            "name": "ATTIC-B", "building": "Building B", "hangs_on": "SW-CORE Gi1/0/8",
        }]}))
        .await;
    assert!(outcome["step"].is_string());
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["word"], "box");
    assert_eq!(
        row["where"]["line"],
        "On ATTIC-B, port not known · hangs on SW-CORE Gi1/0/8 · Building B"
    );

    // A second box on the same port: one of the two, and only what they share.
    net.add(json!({"boxes": [{
        "name": "ATTIC-EAST", "building": "Building C", "hangs_on": "SW-CORE Gi1/0/8",
    }]}))
    .await;
    assert_eq!(
        net.line(&camera).await,
        "On ATTIC-B or ATTIC-EAST · both hang on SW-CORE Gi1/0/8"
    );
}

#[tokio::test]
async fn a_camera_on_a_box_nobody_can_ask_has_the_building_of_the_box() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    net.add(json!({
        "how": "import",
        "boxes": [{"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"}],
        "rows": [
            {"name": "Stairs", "mac": mac(1), "hangs_on": "ATTIC-B port 3"},
            {"name": "Roof", "mac": mac(2), "hangs_on": "ATTIC-B"},
        ],
    }))
    .await;
    let list = net.rpc("cameras.list", json!({"sort": "-name"})).await;
    let (stairs, roof) = (&list["rows"][0]["where"], &list["rows"][1]["where"]);
    assert_eq!(
        stairs["line"],
        "ATTIC-B port 3 (list, today) · hangs on SW-B2 port 12 · Attic"
    );
    assert_eq!(stairs["exact"], true);
    assert_eq!(
        roof["line"],
        "On ATTIC-B, port not known · hangs on SW-B2 port 12 · Attic"
    );
    assert_eq!(roof["exact"], false);

    // Seen on another port than its box hangs on: one of the two has moved,
    // and the written word is doubted, not corrected.
    let stairs_id = list["rows"][0]["device_id"].as_str().unwrap();
    net.learn(&mac(1), vec![with(&b2, "20", 1)]);
    let row = net.row(stairs_id).await;
    assert_eq!(row["where"]["exact"], false);
    assert!(
        row["where"]["doubt"]
            .as_str()
            .unwrap()
            .contains("seen on SW-B2 port 20"),
        "{row:#}"
    );
    assert_eq!(row["where"]["box"]["port"], "3");
}

/// Nobody wrote where the box hangs, and all of its cameras are seen on one
/// port: then it hangs there, and the line says how that is known.
#[tokio::test]
async fn a_box_hangs_where_all_of_its_cameras_are_seen() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    net.add(json!({
        "boxes": [{"name": "ATTIC-B"}],
        "rows": [
            {"name": "Stairs", "mac": mac(1), "hangs_on": "ATTIC-B port 3"},
            {"name": "Roof", "mac": mac(2), "hangs_on": "ATTIC-B port 4"},
        ],
    }))
    .await;
    net.learn(&mac(1), vec![with(&b2, "12", 2)]);
    net.learn(&mac(2), vec![with(&b2, "12", 2)]);
    let list = net.rpc("cameras.list", json!({"q": "stairs"})).await;
    assert_eq!(
        list["rows"][0]["where"]["line"],
        "ATTIC-B port 3 (written today) · seen on SW-B2 port 12 · ~Building B"
    );
    // They no longer agree: nothing follows, and that is said.
    net.learn(&mac(2), vec![with(&b2, "13", 2)]);
    let list = net.rpc("cameras.list", json!({"q": "stairs"})).await;
    assert_eq!(
        list["rows"][0]["where"]["line"],
        "ATTIC-B port 3 (written today), the cameras written on ATTIC-B are seen on 2 different \
         ports"
    );
}

#[tokio::test]
async fn two_places_and_a_switch_read_without_it_are_said_as_they_are() {
    let net = net();
    let core = net.switch("SW-CORE", "Building A").await;
    let b2 = net.switch("SW-B2", "Building B").await;
    let c1 = net.unread_switch("SW-C1", "Building C").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;

    net.learn(&mac(14), vec![alone(&b2, "7"), alone(&core, "3")]);
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["word"], "conflict");
    assert!(row["where"].get("building").is_none());
    assert_eq!(row["where"]["offers"][0]["does"]["method"], "collect.run");

    // The only port that holds it leads to a switch that was never read.
    collect::store(
        &net.app,
        &core,
        Kind::Neighbors,
        vec![json!({"local_interface": "1", "device": "SW-C1.campus.example"})],
        "test",
    )
    .unwrap();
    net.learn(&mac(14), vec![uplink(&core, "1", 30)]);
    let row = net.row(&camera).await;
    assert_eq!(
        row["where"]["line"],
        "On SW-C1 or behind it; SW-C1 was never read · ~Building C"
    );
    assert_eq!(
        row["where"]["offers"][0]["does"]["params"]["device_ids"],
        json!([c1])
    );
}

/// A switch forgets a silent camera in minutes, and that is the one somebody
/// is sent to look for.
#[tokio::test]
async fn a_camera_no_table_lists_any_more_has_the_port_it_was_last_on() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    assert_eq!(net.row(&camera).await["where"]["word"], "port");
    net.learn(&mac(14), Vec::new());
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["word"], "last");
    assert_eq!(row["where"]["switch"]["port"], "7");
    assert_eq!(row["where"]["building"]["sure"], false);
    assert!(
        row["where"]["line"]
            .as_str()
            .unwrap()
            .starts_with("Not seen now. Until "),
        "{row:#}"
    );
}

/// A building somebody wrote on the camera does not vanish because the network
/// says another one, and it does not win either.
#[tokio::test]
async fn a_written_building_stands_beside_the_one_of_the_switch() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net
        .camera(json!({"name": "Gate", "mac": mac(14), "building": "Building C"}))
        .await;
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["building"]["from"], "written");
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    let row = net.row(&camera).await;
    assert_eq!(row["where"]["building"]["name"], "Building B");
    assert_eq!(row["where"]["written"], "Building C");
    assert!(
        row["where"]["line"]
            .as_str()
            .unwrap()
            .ends_with("Building B (written: Building C)"),
        "{row:#}"
    );
}

#[tokio::test]
async fn without_a_map_of_the_network_what_is_written_still_counts() {
    let mut builder = nocturne_app::testing::builder();
    nocturne_cameras::init(&mut builder);
    let app = builder.build();
    let net = Net {
        app,
        wires: Default::default(),
    };
    let camera = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14", "building": "Building B"}))
        .await;
    let list = net.rpc("cameras.list", json!({})).await;
    assert!(
        list["reading"]["missing"].is_string(),
        "it says who is missing: {list:#}"
    );
    assert_eq!(
        net.row(&camera).await["where"]["building"]["name"],
        "Building B"
    );
}

/// Every camera in one number and in one only, and each number leads to
/// exactly those.
#[tokio::test]
async fn the_counting_line_adds_up_and_every_number_is_a_filter() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let bare = net.switch("SW-X", "").await;
    net.add(json!({
        "boxes": [{"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"}],
        "rows": [
            {"name": "On a port", "mac": mac(1)},
            {"name": "On its port", "mac": mac(2), "hangs_on": "SW-B2 port 8"},
            {"name": "On a box", "mac": mac(3), "hangs_on": "ATTIC-B"},
            {"name": "No building", "mac": mac(4)},
            {"name": "In a crowd", "mac": mac(5)},
            {"name": "In the crowd", "mac": mac(6)},
            {"name": "Nowhere", "mac": mac(7)},
            {"name": "Written", "mac": mac(8), "building": "Gatehouse"},
            {"name": "Unknown", "address": "192.0.2.99"},
            {"name": "On the shelf", "mac": mac(9)},
            {"name": "NVR-1", "kind": "recorder", "address": "192.0.2.100"},
        ],
    }))
    .await;
    net.learn(&mac(1), vec![alone(&b2, "7")]);
    net.learn(&mac(2), vec![alone(&b2, "8")]);
    net.learn(&mac(4), vec![alone(&bare, "1")]);
    net.learn(&mac(5), vec![with(&b2, "20", 9)]);
    net.learn(&mac(6), vec![with(&b2, "20", 9)]);
    let spare = net.rpc("cameras.list", json!({"q": "shelf"})).await["rows"][0]["device_id"]
        .as_str()
        .unwrap()
        .to_string();
    net.save(&spare, json!({"state": "spare"})).await;

    let list = net.rpc("cameras.list", json!({})).await;
    let coverage = &list["coverage"];
    assert_eq!(
        coverage["total"], 10,
        "a recorder is not counted: {coverage:#}"
    );
    let groups = coverage["groups"].as_array().unwrap();
    let sum: u64 = groups
        .iter()
        .map(|group| group["count"].as_u64().unwrap())
        .sum();
    assert_eq!(sum, 10, "{coverage:#}");
    let mut met = std::collections::BTreeSet::new();
    for group in groups {
        let names = net.names(json!({"group": group["group"]})).await;
        assert_eq!(
            names.len() as u64,
            group["count"].as_u64().unwrap(),
            "{group}"
        );
        for name in names {
            assert!(met.insert(name.clone()), "{name} is in two groups");
        }
    }
    // The screen shows the first sentence and the groups, the assistant all.
    let text = coverage["text"].as_str().unwrap();
    assert!(text.starts_with(coverage["head"].as_str().unwrap()));
    assert_eq!(
        coverage["text"],
        "10 cameras: 3 have switch and building, 1 of them the exact port as well. \
         1 hangs on a port directly or through something nobody can read, 1 is on a box, \
         the port not known or in doubt, 1 hangs on a switch whose building nobody has written, 2 are behind \
         SW-B2 port 20, which nobody has named yet, 1 has only the building somebody wrote, 1 is \
         in no table of a switch, 1 has no MAC address of its own to be looked for by and 1 \
         is spare, not mounted or retired."
    );
}

#[tokio::test]
async fn the_switches_are_listed_with_what_each_of_them_still_lacks() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let nine = net.unread_switch("SW-9", "").await;
    net.rpc(
        "devices.create",
        json!({"name": "web-1", "address": "198.51.100.7", "role": "server"}),
    )
    .await;
    let camera = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    net.arp("192.0.2.14", &mac(14));
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    net.add(json!({"boxes": [{"name": "ATTIC-B", "building": "Building B"}]}))
        .await;

    let rows = net.rpc("cameras.switches", json!({})).await;
    let said: Vec<(&str, &str, &str, u64)> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap(),
                row["what"].as_str().unwrap(),
                row["building"].as_str().unwrap(),
                row["cameras"].as_u64().unwrap(),
            )
        })
        .collect();
    // No server and no camera; the box that cannot be asked is one of them.
    assert_eq!(
        said,
        [
            ("SW-9", "switch", "", 0),
            ("SW-B2", "switch", "Building B", 1),
            ("ATTIC-B", "box", "Building B", 0),
        ]
    );
    assert_eq!(rows[0]["device_id"], nine);
    assert!(rows[0].get("read_at").is_none(), "never read is not read");
    assert!(rows[1]["read_at"].is_i64());

    // And a building written here is the one of its cameras.
    net.rpc("devices.update", json!({"id": b2, "site": "Building C"}))
        .await;
    assert_eq!(
        net.row(&camera).await["where"]["building"]["name"],
        "Building C"
    );
}

#[tokio::test]
async fn a_switch_whose_type_nobody_knows_yet_is_asked_for_its_building_all_the_same() {
    let net = net();
    net.rpc(
        "devices.create",
        json!({"name": "SW-NEW", "address": "198.51.100.9", "role": "switch"}),
    )
    .await;
    let rows = net.rpc("cameras.switches", json!({})).await;
    assert_eq!(rows[0]["name"], "SW-NEW");
    assert_eq!(rows[0]["what"], "switch");
    assert!(rows[0].get("read_at").is_none());
    // And it is counted among those that could say where a camera hangs.
    let list = net.rpc("cameras.list", json!({})).await;
    assert_eq!(list["reading"]["of"], 1);
}

#[tokio::test]
async fn without_a_switch_nobody_is_told_to_read_the_switches() {
    let net = net();
    net.camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    let list = net.rpc("cameras.list", json!({})).await;
    let group = &list["coverage"]["groups"][0];
    assert_eq!(
        group["text"],
        "1 has no place, because no switch here can say it"
    );
    assert_eq!(group["fix"][0]["label"], "Add the switches");
}

/// A lab is often a copy of the network, addresses and all.
#[tokio::test]
async fn a_switch_of_a_lab_says_nothing_about_a_camera_of_the_real_network() {
    let net = net();
    let real = net.switch("SW-B2", "Building B").await;
    let copy = net.switch("SW-B2 copy", "Nowhere").await;
    net.put_into_lab(&copy, "twin");
    let gate = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    net.arp("192.0.2.14", &mac(14));
    // Newer and nearer than the real one, and still the wrong network.
    net.learn(&mac(14), vec![alone(&copy, "9"), with(&real, "7", 2)]);
    assert!(net.line(&gate).await.contains("SW-B2 port 7"));

    // And one that only the lab knows hangs nowhere.
    let yard = net
        .camera(json!({"name": "Yard", "address": "192.0.2.15"}))
        .await;
    net.arp("192.0.2.15", &mac(15));
    net.learn(&mac(15), vec![alone(&copy, "9")]);
    let place = net.row(&yard).await["where"].clone();
    assert!(place["switch"].is_null(), "{place:#}");
    assert!(place["building"].is_null(), "{place:#}");
}

#[tokio::test]
async fn the_network_is_asked_once_for_a_camera_and_by_its_ip_address_only_where_that_helps() {
    let net = net();
    let switch = net.switch("SW-B2", "Building B").await;
    let listed = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14", "mac": mac(14)}))
        .await;
    // The camera was exchanged: the MAC address on the list is the old one's.
    let exchanged = net
        .camera(json!({"name": "Yard", "address": "192.0.2.15", "mac": mac(15)}))
        .await;
    net.arp("192.0.2.14", &mac(14));
    net.arp("192.0.2.15", &mac(99));
    net.learn(&mac(14), vec![alone(&switch, "7")]);
    net.learn(&mac(99), vec![alone(&switch, "8")]);
    net.wires.lock().asked.clear();

    assert_eq!(net.row(&listed).await["where"]["switch"]["port"], "7");
    let line = net.line(&exchanged).await;
    let mut asked = std::mem::take(&mut net.wires.lock().asked);
    asked.sort();
    assert_eq!(asked, ["192.0.2.15", &mac(14), &mac(15)], "{line}");

    // Nothing was read since, so nobody is asked again.
    net.rpc("cameras.list", json!({})).await;
    net.rpc("cameras.switches", json!({})).await;
    assert_eq!(net.wires.lock().asked, Vec::<String>::new());
}

/// In a list by places the heading names the building and the switch. Each
/// row says the rest, and never less than the port.
#[tokio::test]
async fn below_a_heading_a_row_says_only_what_the_heading_does_not() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    net.add(json!({
        "how": "import",
        "boxes": [{"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"}],
        "rows": [
            {"name": "Stairs", "mac": mac(1), "hangs_on": "ATTIC-B port 3"},
            {"name": "Roof", "mac": mac(2), "hangs_on": "ATTIC-B"},
            {"name": "Gate", "mac": mac(3)},
            {"name": "Yard", "mac": mac(4)},
            {"name": "Gone", "mac": mac(5)},
            {"name": "Nobody", "mac": mac(6)},
        ],
    }))
    .await;
    net.learn(&mac(3), vec![alone(&b2, "GigabitEthernet1/0/7")]);
    net.learn(&mac(4), vec![with(&b2, "20", 9)]);
    net.learn(&mac(5), vec![alone(&b2, "8")]);
    let places = async || net.rpc("cameras.list", json!({"sort": "number"})).await["rows"].clone();
    let under = |rows: &serde_json::Value, name: &str| {
        let rows = rows.as_array().unwrap();
        let row = rows.iter().find(|row| row["name"] == name).unwrap();
        row["where"]["under"].as_str().map(str::to_string)
    };
    let rows = places().await;
    assert_eq!(under(&rows, "Stairs").unwrap(), "port 3 (list, today)");
    assert_eq!(under(&rows, "Roof").unwrap(), "Port not known");
    assert_eq!(
        under(&rows, "Gate").unwrap(),
        "Gi1/0/7, alone there: directly, or through something nobody can read"
    );
    assert_eq!(
        under(&rows, "Yard").unwrap(),
        "Behind port 20 with 8 others; nobody has named what is there"
    );
    assert_eq!(under(&rows, "Nobody"), None, "no heading names anything");

    // What speaks against it is in no heading.
    net.learn(&mac(5), Vec::new());
    net.learn(&mac(1), vec![alone(&b2, "9")]);
    let rows = places().await;
    let gone = under(&rows, "Gone").unwrap();
    assert!(gone.starts_with("Not seen now. Until "), "{gone}");
    assert!(gone.ends_with(" on port 8"), "{gone}");
    let stairs = under(&rows, "Stairs").unwrap();
    assert!(
        stairs.starts_with("port 3 (list, today), written today, but it is seen on SW-B2 port 9"),
        "{stairs}"
    );
}
