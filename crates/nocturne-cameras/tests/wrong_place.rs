//! Ways to make the program name a wrong switch, port or building. Each of
//! them has to end in the truth or in the reason why it is not known.

mod common;

use common::*;
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The place of a camera, and that nothing of it is a claim.
async fn not_known(net: &Net, camera: &str) -> String {
    let place = net.row(camera).await["where"].clone();
    assert!(place.get("building").is_none(), "{place:#}");
    assert_eq!(place["exact"], false, "{place:#}");
    place["line"].as_str().unwrap().to_string()
}

fn interface(name: &str, mac: &str) -> Value {
    json!({"name": name, "mac": mac})
}

/// The address a switch answers with itself.
fn switch_mac(n: u8) -> String {
    format!("00:1b:54:00:00:{n:02x}")
}

fn learnt(port: &str, mac: &str) -> Value {
    json!({"vlan": 10, "mac": mac, "interface": port, "kind": "dynamic"})
}

#[tokio::test]
async fn an_unmanaged_switch_behind_a_port_is_never_taken_for_the_camera_itself() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    // One living camera on it: the table looks as if it were plugged in there.
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    let place = net.row(&camera).await["where"].clone();
    assert_eq!(place["exact"], false);
    assert!(
        place["line"]
            .as_str()
            .unwrap()
            .contains("alone there: directly, or through something nobody can read"),
        "{place:#}"
    );
    // A second one comes alive on it.
    net.learn(&mac(14), vec![with(&b2, "7", 2)]);
    assert_eq!(
        not_known(&net, &camera).await,
        "Behind SW-B2 port 7 with 1 other; nobody has named what is there"
    );
}

#[tokio::test]
async fn a_fibre_or_a_trunk_may_leave_the_building_of_its_switch() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    net.read(
        &b2,
        Kind::Interfaces,
        vec![
            json!({"name": "GigabitEthernet1/0/49", "kind": "1000BaseLX SFP"}),
            json!({"name": "GigabitEthernet1/0/7", "kind": "10/100/1000BaseTX"}),
        ],
    );
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let sure = async |learnt: Learnt| {
        net.learn(&mac(14), vec![learnt]);
        net.row(&camera).await["where"]["building"]["sure"]
            .as_bool()
            .unwrap()
    };
    assert!(sure(alone(&b2, "Gi1/0/7")).await, "copper ends nearby");
    assert!(!sure(alone(&b2, "Gi1/0/49")).await);
    assert!(
        !sure(Learnt {
            kind: "trunk",
            ..alone(&b2, "Gi1/0/8")
        })
        .await
    );
    assert!(net.line(&camera).await.ends_with("· ~Building B"));
}

/// The attic hangs on the switch and the shed on the attic: only the way there
/// is known, until somebody writes on which of the two the camera is.
#[tokio::test]
async fn two_boxes_in_a_chain_give_the_building_of_the_first_only_to_what_is_on_it() {
    let net = net();
    net.switch("SW-B2", "Building B").await;
    net.add(json!({"boxes": [
        {"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"},
    ]}))
    .await;
    net.add(json!({"boxes": [
        {"name": "SHED", "building": "Shed", "hangs_on": "ATTIC-B port 5"},
    ]}))
    .await;
    let b2 = net.rpc("devices.list", json!({})).await;
    let b2 = b2
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "SW-B2")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![with(&b2, "12", 3)]);
    let line = not_known(&net, &camera).await;
    assert_eq!(line, "On ATTIC-B or SHED · both hang on SW-B2 port 12");

    let shed = net.rpc("cameras.switches", json!({})).await;
    let shed = shed
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "SHED")
        .unwrap()["device_id"]
        .clone();
    net.save(&camera, json!({"on_box": {"box": shed, "port": "2"}}))
        .await;
    let place = net.row(&camera).await["where"].clone();
    assert_eq!(place["building"]["name"], "Shed");
    assert!(place.get("doubt").is_none(), "{place:#}");
}

#[tokio::test]
async fn a_camera_moved_while_only_one_switch_was_read_again_is_in_two_places() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let c1 = net.switch("SW-C1", "Building C").await;
    let core = net.switch("SW-CORE", "Building A").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;

    // Both of its ports are read, the old one ten minutes before.
    net.learn(
        &mac(14),
        vec![ago(10, alone(&b2, "7")), ago(0, alone(&c1, "3"))],
    );
    let line = not_known(&net, &camera).await;
    assert!(line.contains("SW-C1 port 3") && line.contains("SW-B2 port 7"));
    assert!(line.ends_with("one of them is old"), "{line}");

    // Only the core was: it has it at a port that leads to SW-C1 now.
    net.read(
        &core,
        Kind::Neighbors,
        vec![
            json!({"local_interface": "1", "device": "SW-B2"}),
            json!({"local_interface": "2", "device": "SW-C1"}),
        ],
    );
    net.learn(
        &mac(14),
        vec![ago(10, alone(&b2, "7")), ago(0, uplink(&core, "2", 40))],
    );
    let line = not_known(&net, &camera).await;
    assert!(
        line.starts_with("On SW-B2 port 7 and on SW-CORE port 2; the second was read later"),
        "{line}"
    );
    assert!(line.ends_with("and does not lead to the first"), "{line}");

    // At the port that leads to SW-B2 it is on the way there.
    net.learn(
        &mac(14),
        vec![ago(10, alone(&b2, "7")), ago(0, uplink(&core, "1", 40))],
    );
    let place = net.row(&camera).await["where"].clone();
    assert_eq!(place["switch"]["name"], "SW-B2");
    assert_eq!(place["building"]["name"], "Building B");
}

/// The far switch knows the whole network by the port that leads back. A chain
/// of switches is not followed through that one.
#[tokio::test]
async fn a_port_leads_to_a_switch_only_if_it_lies_beyond_it() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let c1 = net.switch("SW-C1", "Building C").await;
    let core = net.switch("SW-CORE", "Building A").await;
    net.read(
        &core,
        Kind::Neighbors,
        vec![json!({"local_interface": "2", "device": "SW-C1"})],
    );
    net.read(
        &b2,
        Kind::Interfaces,
        vec![interface("Vlan1", &switch_mac(2))],
    );
    net.read(
        &core,
        Kind::Interfaces,
        vec![interface("Vlan1", &switch_mac(1))],
    );
    net.read(
        &c1,
        Kind::MacTable,
        vec![learnt("48", &switch_mac(1)), learnt("48", &switch_mac(2))],
    );
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(
        &mac(14),
        vec![ago(10, alone(&b2, "7")), ago(0, uplink(&core, "2", 40))],
    );
    let line = not_known(&net, &camera).await;
    assert!(line.contains("SW-CORE port 2"), "{line}");
}

#[tokio::test]
async fn an_uplink_nobody_has_labelled_is_no_place_for_a_camera() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let core = net.switch("SW-CORE", "Building A").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;

    // Seen from the small switch the whole network is at the end of one port,
    // with fewer addresses than the port the camera is really behind.
    let sightings = || vec![with(&b2, "48", 3), with(&core, "8", 9)];
    net.learn(&mac(14), sightings());
    let line = not_known(&net, &camera).await;
    assert_eq!(
        line,
        "Behind SW-B2 port 48 or behind SW-CORE port 8; which of these ports leads to the other \
         is not known"
    );
    assert_eq!(
        net.row(&camera).await["where"]["offers"][0]["does"]["method"],
        "collect.run"
    );

    // The core's own address, learnt there, says that 48 is the uplink. No
    // neighbour protocol is needed for it.
    net.read(
        &core,
        Kind::Interfaces,
        vec![interface("Vlan1", &switch_mac(1))],
    );
    net.read(&b2, Kind::MacTable, vec![learnt("48", &switch_mac(1))]);
    net.learn(&mac(14), sightings());
    assert_eq!(
        not_known(&net, &camera).await,
        "Behind SW-CORE port 8 with 8 others; nobody has named what is there"
    );

    // And the camera alone on a port that leads to a switch is not on it.
    net.learn(&mac(14), vec![uplink(&b2, "47", 1)]);
    assert_eq!(
        not_known(&net, &camera).await,
        "Behind SW-B2 port 47, which leads to another switch"
    );
}

/// The switch at the end of the port was never read, and nobody speaks a
/// neighbour protocol: its address is enough to name it.
#[tokio::test]
async fn a_managed_switch_that_was_not_read_is_named_before_anything_is_called_unmanaged() {
    let net = net();
    let core = net.switch("SW-CORE", "Building A").await;
    let c1 = net.unread_switch("SW-C1", "Building C").await;
    net.read(
        &c1,
        Kind::Interfaces,
        vec![interface("Vlan1", &switch_mac(3))],
    );
    net.read(&core, Kind::MacTable, vec![learnt("5", &switch_mac(3))]);
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![with(&core, "5", 2)]);
    assert_eq!(
        net.line(&camera).await,
        "On SW-C1 or behind it; SW-C1 was never read · ~Building C"
    );

    // Somebody wrote a box on that port as well: it is on one of the two.
    net.add(json!({"boxes": [
        {"name": "ATTIC-A", "building": "Attic", "hangs_on": "SW-CORE port 5"},
    ]}))
    .await;
    assert_eq!(
        not_known(&net, &camera).await,
        "On ATTIC-A or SW-C1 · both hang on SW-CORE port 5"
    );
    // That switch is read, and does not list it.
    net.read(&c1, Kind::MacTable, Vec::new());
    assert_eq!(
        net.line(&camera).await,
        "On ATTIC-A, port not known · hangs on SW-CORE port 5 · Attic"
    );
}

#[tokio::test]
async fn a_building_corrected_on_the_switch_is_right_at_once_and_an_old_place_stays_old() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    assert_eq!(
        net.row(&camera).await["where"]["building"]["name"],
        "Building B"
    );
    net.rpc("devices.update", json!({"id": b2, "site": "Building C"}))
        .await;
    assert!(net.line(&camera).await.ends_with("· Building C"));
    // Silent now. What is remembered is the port, and not a building of then.
    net.learn(&mac(14), Vec::new());
    let line = net.line(&camera).await;
    assert!(line.starts_with("Not seen now. Until "), "{line}");
    assert!(line.ends_with("on SW-B2 port 7 · ~Building C"), "{line}");
}

#[tokio::test]
async fn a_last_place_in_a_crowd_has_no_building_either() {
    let net = net();
    let core = net.switch("SW-CORE", "Building A").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![with(&core, "8", 9)]);
    not_known(&net, &camera).await;
    net.learn(&mac(14), Vec::new());
    let line = not_known(&net, &camera).await;
    assert!(line.starts_with("Not seen now. Until "), "{line}");

    net.add(json!({"boxes": [
        {"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-CORE port 8"},
    ]}))
    .await;
    assert!(net.line(&camera).await.ends_with("· ~Attic"));
}

/// A recorder with sockets of its own answers for the cameras plugged into it.
/// The port of the recorder is not theirs.
#[tokio::test]
async fn a_camera_its_recorder_answers_for_is_not_on_the_recorders_port() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let nvr = net
        .camera(json!({"name": "NVR-1", "kind": "recorder", "address": "192.0.2.100"}))
        .await;
    let gate = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    for ip in ["192.0.2.100", "192.0.2.14"] {
        net.arp(ip, &mac(100));
    }
    net.learn(&mac(100), vec![alone(&b2, "7")]);

    let place = net.row(&gate).await["where"].clone();
    assert_eq!(
        place["line"],
        "192.0.2.14 is answered by NVR-1, so it is somewhere behind it · ~Building B"
    );
    assert!(place.get("switch").is_none(), "{place:#}");
    assert_eq!(place["exact"], false);
    assert_eq!(net.row(&nvr).await["where"]["switch"]["port"], "7");

    // A list made by a search gave that address to the camera.
    net.save(&gate, json!({"label": {"mac": mac(100)}})).await;
    assert_eq!(net.row(&gate).await["where"]["word"], "recorder");
}

#[tokio::test]
async fn one_address_that_answers_for_several_is_the_place_of_none_of_them() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let gate = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    let yard = net
        .camera(json!({"name": "Yard", "address": "192.0.2.15"}))
        .await;
    for ip in ["192.0.2.14", "192.0.2.15"] {
        net.arp(ip, &mac(100));
    }
    net.learn(&mac(100), vec![alone(&b2, "7")]);
    assert_eq!(
        not_known(&net, &gate).await,
        "Behind SW-B2 port 7: one MAC address answers there for it and Yard"
    );
    // One of them is known to have it. Then the other one is behind that.
    net.save(&yard, json!({"label": {"mac": mac(100)}})).await;
    assert_eq!(net.row(&yard).await["where"]["word"], "port");
    assert_eq!(
        not_known(&net, &gate).await,
        "192.0.2.14 is answered by the MAC address of Yard, so its own is not known"
    );
}

/// A router answers for an address of another network, and its own address is
/// in every table.
#[tokio::test]
async fn a_router_that_answers_for_a_camera_is_not_the_camera() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let router = net.rpc(
        "devices.create",
        json!({"name": "RT-1", "address": "198.51.100.77", "site": "Building A", "role": "router"}),
    );
    let router = router.await["id"].as_str().unwrap().to_string();
    net.read(
        &router,
        Kind::Interfaces,
        vec![interface("ether1", &mac(100))],
    );
    let gate = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    net.arp("192.0.2.14", &mac(100));
    net.learn(&mac(100), vec![alone(&b2, "1")]);
    assert_eq!(
        not_known(&net, &gate).await,
        "192.0.2.14 is answered by the MAC address of RT-1, so its own is not known"
    );
}

/// The camera was taken away and its address given to something else.
#[tokio::test]
async fn the_place_of_whoever_has_its_address_now_is_not_its_place() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let gate = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14", "mac": mac(14)}))
        .await;
    net.arp("192.0.2.14", &mac(15));
    net.learn(&mac(15), vec![alone(&b2, "7")]);
    assert_eq!(
        not_known(&net, &gate).await,
        "192.0.2.14 is answered by another MAC address than its own, which is in no table"
    );

    // It was seen once: that is said, and who has its address now too.
    net.learn(&mac(14), vec![alone(&b2, "9")]);
    assert_eq!(net.row(&gate).await["where"]["switch"]["port"], "9");
    net.learn(&mac(14), Vec::new());
    let line = net.line(&gate).await;
    assert!(
        line.contains("on SW-B2 port 9, and 192.0.2.14 is answered by another MAC address"),
        "{line}"
    );
}

/// A twin has the addresses of the original on purpose, its cameras included.
#[tokio::test]
async fn the_same_address_in_a_lab_and_outside_has_two_places() {
    let net = net();
    let real = net.switch("SW-B2", "Building B").await;
    let copy = net.switch("SW-B2 twin", "Lab room").await;
    net.put_into_lab(&copy, "twin");
    let gate = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    let twin = net
        .camera(json!({"name": "Gate twin", "address": "192.0.2.99"}))
        .await;
    net.put_into_lab(&twin, "twin");
    net.rpc(
        "devices.update",
        json!({"id": twin, "address": "192.0.2.14"}),
    )
    .await;
    net.arp("192.0.2.14", &mac(14));
    net.arp_in("twin", "192.0.2.14", &mac(14));
    net.learn(&mac(14), vec![alone(&copy, "9"), alone(&real, "7")]);
    let place = net.row(&gate).await["where"].clone();
    assert_eq!(place["switch"]["name"], "SW-B2");
    assert_eq!(place["switch"]["port"], "7");
    let place = net.row(&twin).await["where"].clone();
    assert_eq!(place["switch"]["name"], "SW-B2 twin");
    assert_eq!(place["switch"]["port"], "9");

    // The neighbour the real one names is the real one of that name.
    let far = net.unread_switch("SW-C1", "Building C").await;
    net.put_into_lab(&far, "twin");
    net.read(
        &real,
        Kind::Neighbors,
        vec![json!({"local_interface": "48", "device": "SW-C1"})],
    );
    net.learn(&mac(14), vec![uplink(&real, "48", 30)]);
    let line = not_known(&net, &gate).await;
    assert!(!line.contains("Building C"), "{line}");
}

#[tokio::test]
async fn a_table_of_last_week_says_that_it_is_of_last_week() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![ago(3 * 24 * 60, alone(&b2, "7"))]);
    let place = net.row(&camera).await["where"].clone();
    let line = place["line"].as_str().unwrap();
    assert!(line.contains(" (table of "), "{line}");
    assert_eq!(place["offers"][0]["label"], "Read SW-B2");
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    assert!(!net.line(&camera).await.contains("table of"));
}

/// A small switch between them passes on what each of them says of itself, so
/// one port has two neighbours.
#[tokio::test]
async fn of_two_switches_on_one_port_neither_is_said_to_have_the_camera() {
    let net = net();
    let core = net.switch("SW-CORE", "Building A").await;
    net.unread_switch("SW-C1", "Building C").await;
    net.unread_switch("SW-D1", "Building D").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let line = async |second: &str| {
        net.read(
            &core,
            Kind::Neighbors,
            vec![
                json!({"local_interface": "5", "device": "SW-C1"}),
                json!({"local_interface": "5", "device": second}),
            ],
        );
        net.learn(&mac(14), vec![uplink(&core, "5", 9)]);
        net.line(&camera).await
    };
    for second in ["SW-OTHER", "SW-D1"] {
        assert_eq!(
            line(second).await,
            "Behind SW-CORE port 5, which leads to another switch"
        );
    }
    // The same one by two protocols.
    assert_eq!(
        line("SW-C1.campus.example").await,
        "On SW-C1 or behind it; SW-C1 was never read · ~Building C"
    );
}

/// A box somebody named stands between the port and two managed switches that
/// were never read: the camera may be on any of the three.
#[tokio::test]
async fn a_box_with_unread_switches_behind_it_is_not_the_place_of_what_is_listed_there() {
    let net = net();
    let core = net.switch("SW-CORE", "Building A").await;
    let c1 = net.unread_switch("SW-C1", "Building C").await;
    let d1 = net.unread_switch("SW-D1", "Building D").await;
    net.read(
        &core,
        Kind::Neighbors,
        vec![
            json!({"local_interface": "5", "device": "SW-C1"}),
            json!({"local_interface": "5", "device": "SW-D1"}),
        ],
    );
    net.add(json!({"boxes": [
        {"name": "ATTIC-A", "building": "Attic", "hangs_on": "SW-CORE port 5"},
    ]}))
    .await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    net.learn(&mac(14), vec![uplink(&core, "5", 9)]);
    let line = not_known(&net, &camera).await;
    assert!(
        line.starts_with("Behind SW-CORE port 5, which leads to another switch"),
        "{line}"
    );
    let offers = net.row(&camera).await["where"]["offers"].clone();
    let asked = offers[0]["does"]["params"]["device_ids"].to_string();
    assert!(asked.contains(&c1) && asked.contains(&d1), "{offers:#}");

    // Both are read and neither lists it: then it is on the box.
    for id in [&c1, &d1] {
        net.read(id, Kind::MacTable, Vec::new());
    }
    net.learn(&mac(14), vec![uplink(&core, "5", 9)]);
    let place = net.row(&camera).await["where"].clone();
    assert_eq!(place["building"]["name"], "Attic", "{place:#}");
}

/// Two of three ports would leave out the third, and that may be the one.
#[tokio::test]
async fn a_camera_listed_on_three_ports_is_not_said_to_be_on_one_of_two() {
    let net = net();
    let a = net.switch("SW-A", "Building A").await;
    let b = net.switch("SW-B", "Building A").await;
    let c = net.switch("SW-C", "Building C").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    for ports in [
        vec![with(&a, "1", 3), with(&b, "2", 5), with(&c, "3", 9)],
        vec![alone(&a, "1"), alone(&b, "2"), alone(&c, "3")],
    ] {
        net.learn(&mac(14), ports);
        let line = not_known(&net, &camera).await;
        for port in ["SW-A port 1", "SW-B port 2", "SW-C port 3"] {
            assert!(line.contains(port), "{line}");
        }
    }
}
