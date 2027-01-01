//! What was written or read once and is no longer so: a camera moved after
//! somebody said where it is, a router's table older than the switch's, a wrong
//! MAC address put right. And the port of a thing that speaks a neighbour
//! protocol without being a switch.

mod common;

use common::*;
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const DAY: i64 = 24 * 60;

async fn place(net: &Net, camera: &str) -> Value {
    net.row(camera).await["where"].clone()
}

/// The building of a place, `~` before it where it is not sure.
fn building(place: &Value) -> Option<String> {
    let building = place.get("building")?;
    let sure = building["sure"].as_bool().unwrap();
    let name = building["name"].as_str().unwrap();
    Some(format!("{}{name}", if sure { "" } else { "~" }))
}

fn doubt(place: &Value) -> &str {
    place["doubt"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn two_ports_in_one_building_are_that_building_only_where_neither_leads_on() {
    let net = net();
    let one = net.switch("SW-B1", "Building B").await;
    let two = net.switch("SW-B2", "Building B").await;
    net.read(
        &two,
        Kind::Interfaces,
        vec![json!({"name": "49", "kind": "1000BaseLX SFP"})],
    );
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let seen = async |ports: [Learnt; 2]| {
        net.learn(&mac(14), ports.to_vec());
        let place = place(&net, &camera).await;
        assert_eq!(place["word"], "conflict", "{place:#}");
        building(&place)
    };
    let sure = Some("Building B".to_string());
    let perhaps = Some("~Building B".to_string());
    assert_eq!(seen([alone(&one, "7"), alone(&two, "3")]).await, sure);
    // The second cable may leave the building.
    assert_eq!(seen([alone(&one, "7"), with(&two, "3", 3)]).await, perhaps);
    assert_eq!(seen([alone(&one, "7"), alone(&two, "49")]).await, perhaps);
    // And so may both: behind two ports with several there is no building.
    assert_eq!(seen([with(&one, "7", 2), with(&two, "3", 3)]).await, None);

    // Somebody named the box at the end of one of them.
    net.add(json!({"boxes": [
        {"name": "SHED", "building": "Shed", "hangs_on": "SW-B1 port 7"},
    ]}))
    .await;
    assert_eq!(seen([alone(&one, "7"), alone(&two, "3")]).await, None);
}

#[tokio::test]
async fn a_camera_on_a_box_that_is_seen_elsewhere_is_said_to_be_doubtful() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let c1 = net.switch("SW-C1", "Building C").await;
    let core = net.switch("SW-CORE", "Building A").await;
    net.add(json!({"boxes": [
        {"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"},
    ]}))
    .await;
    let camera = net
        .camera(json!({"name": "Gate", "mac": mac(14), "hangs_on": "ATTIC-B port 3"}))
        .await;
    let seen = async |ports: Vec<Learnt>| {
        net.learn(&mac(14), ports);
        place(&net, &camera).await
    };
    let as_written = |place: &Value| {
        assert_eq!(place["exact"], true, "{place:#}");
        assert_eq!(doubt(place), "");
        assert_eq!(building(place).as_deref(), Some("Attic"));
    };
    let doubtful = |place: &Value, port: &str| {
        assert_eq!(place["exact"], false, "{place:#}");
        assert!(
            doubt(place).contains(&format!("but it is seen on {port} since")),
            "{place:#}"
        );
        assert_eq!(building(place).as_deref(), Some("~Attic"));
    };

    as_written(&seen(vec![with(&b2, "12", 5)]).await);
    doubtful(&seen(vec![alone(&c1, "3")]).await, "SW-C1 port 3");
    // Both tables hold it; the one of its box is the older one.
    doubtful(
        &seen(vec![ago(10, with(&b2, "12", 5)), alone(&c1, "3")]).await,
        "SW-C1 port 3",
    );
    as_written(&seen(vec![with(&b2, "12", 5), ago(10, alone(&c1, "3"))]).await);
    // Every switch on the way lists it, some of them read later and with no
    // word on which port leads where.
    as_written(&seen(vec![ago(10, with(&b2, "12", 5)), with(&core, "24", 40)]).await);

    // It is behind a switch its box does not hang on.
    net.read(
        &core,
        Kind::Neighbors,
        vec![
            json!({"local_interface": "1", "device": "SW-B2"}),
            json!({"local_interface": "2", "device": "SW-C1"}),
        ],
    );
    doubtful(&seen(vec![uplink(&core, "2", 40)]).await, "SW-CORE port 2");
    as_written(&seen(vec![uplink(&core, "1", 40)]).await);
}

/// Nobody wrote what the box hangs on, so its cameras say it, as far as they
/// agree.
#[tokio::test]
async fn one_camera_of_a_box_that_moved_does_not_move_the_box() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    net.add(json!({
        "boxes": [{"name": "ATTIC-B", "building": "Attic"}],
        "rows": [
            {"name": "Stairs", "mac": mac(1), "hangs_on": "ATTIC-B port 3"},
            {"name": "Roof", "mac": mac(2), "hangs_on": "ATTIC-B port 4"},
            {"name": "Yard", "mac": mac(3), "hangs_on": "ATTIC-B port 5"},
        ],
    }))
    .await;
    let place = async |name: &str| {
        net.rpc("cameras.list", json!({"q": name})).await["rows"][0]["where"].clone()
    };
    net.learn(&mac(1), vec![with(&b2, "12", 3)]);
    net.learn(&mac(2), vec![with(&b2, "12", 3)]);
    net.learn(&mac(3), vec![alone(&b2, "13")]);
    let stairs = place("stairs").await;
    assert_eq!(
        stairs["line"],
        "ATTIC-B port 3 (written today) · seen on SW-B2 port 12 · Attic"
    );
    let yard = place("yard").await;
    assert_eq!(yard["exact"], false);
    assert!(
        doubt(&yard).contains("but it is seen on SW-B2 port 13"),
        "{yard:#}"
    );
    assert_eq!(building(&yard).as_deref(), Some("~Attic"));

    // One here, one there, one nowhere: which of them was moved?
    net.learn(&mac(2), Vec::new());
    let stairs = place("stairs").await;
    assert_eq!(
        stairs["line"],
        "ATTIC-B port 3 (written today), the cameras written on ATTIC-B are seen on 2 different \
         ports · ~Attic"
    );
    assert_eq!(stairs["exact"], false);
}

#[tokio::test]
async fn plugged_in_directly_was_said_of_one_port_and_not_of_the_next() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let press = async || {
        let offer = place(&net, &camera).await["offers"][0].clone();
        assert_eq!(offer["label"], "Plugged in directly");
        net.rpc(
            offer["does"]["method"].as_str().unwrap(),
            offer["does"]["params"].clone(),
        )
        .await
    };
    net.learn(&mac(14), vec![alone(&b2, "GigabitEthernet1/0/7")]);
    press().await;
    assert_eq!(net.line(&camera).await, "SW-B2 Gi1/0/7 · Building B");

    // It is moved, and a small switch may stand where it is now.
    net.learn(&mac(14), vec![alone(&b2, "GigabitEthernet1/0/9")]);
    let moved = place(&net, &camera).await;
    assert_eq!(moved["exact"], false);
    assert_eq!(
        doubt(&moved),
        "said to be plugged in directly on SW-B2 Gi1/0/7 since today"
    );
    // Somebody looks, and says it of this port too.
    press().await;
    let place = place(&net, &camera).await;
    assert_eq!(place["exact"], true, "{place:#}");
    assert_eq!(place["line"], "SW-B2 Gi1/0/9 · Building B");

    let rev = net.row(&camera).await["rev"].clone();
    let refused = net
        .refused(
            "cameras.save",
            json!({"rows": [{"device_id": camera, "rev": rev,
                             "set": {"direct": {"switch": "gone", "port": "7"}}}]}),
        )
        .await;
    assert_eq!(refused.details.unwrap()["field"], "direct");
}

/// The routers were read last week and the switches today. Since then the
/// address may have been given to something else.
#[tokio::test]
async fn what_a_router_said_last_week_does_not_place_a_camera_today() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14"}))
        .await;
    net.arp("192.0.2.14", &mac(14));
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    assert_eq!(
        building(&place(&net, &camera).await).as_deref(),
        Some("Building B")
    );

    net.routers("192.0.2.14", 7 * DAY, &[]);
    let old = place(&net, &camera).await;
    assert_eq!(building(&old).as_deref(), Some("~Building B"));
    assert!(
        doubt(&old).starts_with("the table that says which device has 192.0.2.14 is of "),
        "{old:#}"
    );

    // Read at the same time, and they do not agree. An old one that says
    // something else is only old.
    net.routers("192.0.2.14", 0, &[(mac(15), 7 * DAY)]);
    assert_eq!(doubt(&place(&net, &camera).await), "");
    net.routers("192.0.2.14", 0, &[(mac(15), 1)]);
    let split = place(&net, &camera).await;
    assert_eq!(building(&split).as_deref(), Some("~Building B"));
    assert_eq!(
        doubt(&split),
        "two routers say that different devices have 192.0.2.14"
    );

    // Its own MAC address is its own, whatever the routers say.
    net.save(&camera, json!({"label": {"mac": mac(14)}})).await;
    let own = place(&net, &camera).await;
    assert_eq!(doubt(&own), "", "{own:#}");
    assert_eq!(building(&own).as_deref(), Some("Building B"));
}

/// Topology counts everything a neighbour protocol sees as a device of the
/// network. A camera is the end of its port, and not behind itself.
#[tokio::test]
async fn a_camera_or_a_telephone_that_speaks_lldp_is_no_switch() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let camera = net
        .camera(json!({"name": "Gate", "address": "192.0.2.14", "mac": mac(14)}))
        .await;
    let speaks = |neighbours: Vec<Value>| net.read(&b2, Kind::Neighbors, neighbours);
    net.learn(&mac(14), vec![uplink(&b2, "7", 1)]);
    let alone_there =
        "SW-B2 port 7, alone there: directly, or through something nobody can read · Building B";
    for known_by in [
        json!({"local_interface": "7", "device": "IPC-HFW", "address": "192.0.2.14"}),
        json!({"local_interface": "7", "device": "3cef.8c00.010e", "capabilities": "B, W, R, S"}),
        json!({"local_interface": "7", "device": "IPC", "remote_interface": mac(14)}),
        json!({"local_interface": "7", "device": "gate"}),
        json!({"local_interface": "7", "device": "x", "capabilities": "S", "protocol": "lldp"}),
    ] {
        speaks(vec![known_by.clone()]);
        assert_eq!(net.line(&camera).await, alone_there, "{known_by}");
    }

    // One that is kept here as a switch is a switch, whatever it says it is.
    net.unread_switch("SW-ODD", "Building C").await;
    speaks(vec![json!({"local_interface": "7", "device": "SW-ODD",
                       "capabilities": "S", "protocol": "lldp"})]);
    assert_eq!(
        net.line(&camera).await,
        "On SW-ODD or behind it; SW-ODD was never read · ~Building C"
    );

    // A telephone with the camera in its second socket.
    let phone = json!({"local_interface": "7", "device": "TEL-12", "protocol": "lldp",
                       "capabilities": "B, T"});
    speaks(vec![phone.clone()]);
    net.learn(&mac(14), vec![uplink(&b2, "7", 2)]);
    assert_eq!(
        net.line(&camera).await,
        "SW-B2 port 7, through TEL-12 · Building B"
    );

    // A switch nobody manages is one, whoever else speaks behind it.
    let other = json!({"local_interface": "7", "device": "SW-SMALL", "protocol": "lldp",
                       "capabilities": "B"});
    speaks(vec![phone, other]);
    assert_eq!(
        net.line(&camera).await,
        "On SW-SMALL or behind it; SW-SMALL was never read"
    );
}

/// The port remembered for a silent camera is the one its address was seen on.
/// Once somebody has put that address right, it is the port of something else.
#[tokio::test]
async fn a_place_remembered_under_a_wrong_address_is_forgotten_with_it() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let by_mac = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let by_ip = net
        .camera(json!({"name": "Yard", "address": "192.0.2.15"}))
        .await;
    net.arp("192.0.2.15", &mac(15));
    net.learn(&mac(14), vec![alone(&b2, "7")]);
    net.learn(&mac(15), vec![alone(&b2, "8")]);
    assert_eq!(place(&net, &by_mac).await["word"], "port");
    net.learn(&mac(14), Vec::new());
    net.learn(&mac(15), Vec::new());
    for camera in [&by_mac, &by_ip] {
        assert_eq!(place(&net, camera).await["word"], "last");
    }

    net.save(&by_mac, json!({"label": {"mac": mac(44)}})).await;
    net.save(&by_ip, json!({"address": "192.0.2.45"})).await;
    for camera in [&by_mac, &by_ip] {
        let place = place(&net, camera).await;
        assert!(place["word"] != "last", "{place:#}");
        assert!(place.get("switch").is_none(), "{place:#}");
    }
}

/// Somebody is sent to a camera because it is silent. That is not the moment
/// to forget that it was seen somewhere else than on the box it is written on.
#[tokio::test]
async fn a_camera_that_moved_does_not_move_back_by_falling_silent() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let c1 = net.switch("SW-C1", "Building C").await;
    net.add(json!({"boxes": [
        {"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"},
    ]}))
    .await;
    let boxed = net
        .camera(json!({"name": "Gate", "mac": mac(14), "hangs_on": "ATTIC-B port 3"}))
        .await;
    let ported = net
        .camera(json!({"name": "Yard", "mac": mac(15), "hangs_on": "SW-B2 port 7"}))
        .await;
    let silent_after = async |camera: &str, address: String, port: Learnt| {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let at = nocturne_app::util::now_ms();
        net.learn(&address, vec![Learnt { at, ..port }]);
        place(&net, camera).await;
        net.learn(&address, Vec::new());
        place(&net, camera).await
    };

    // Where it is written, and gone: nothing says it is anywhere else.
    let there = silent_after(&boxed, mac(14), with(&b2, "12", 5)).await;
    assert_eq!(building(&there).as_deref(), Some("Attic"), "{there:#}");
    let there = silent_after(&ported, mac(15), alone(&b2, "7")).await;
    assert_eq!(building(&there).as_deref(), Some("Building B"), "{there:#}");
    assert_eq!(doubt(&there), "no table lists it now");

    for (camera, address, written) in [
        (&boxed, mac(14), "~Attic"),
        (&ported, mac(15), "~Building B"),
    ] {
        let moved = silent_after(camera, address, alone(&c1, "3")).await;
        assert!(
            doubt(&moved).contains("but it was last seen on SW-C1 port 3"),
            "{moved:#}"
        );
        assert_eq!(moved["exact"], false, "{moved:#}");
        assert_eq!(building(&moved).as_deref(), Some(written));
    }

    // Somebody went there and writes where it is now.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    net.save(&ported, json!({"on_box": {"box": c1, "port": "3"}}))
        .await;
    let said = place(&net, &ported).await;
    assert_eq!(building(&said).as_deref(), Some("Building C"), "{said:#}");
    assert_eq!(doubt(&said), "no table lists it now");
}

/// The core lists every camera, with more devices on the port than the small
/// switch has. Where it is known to reach that switch by another port, the
/// camera has left.
#[tokio::test]
async fn a_camera_listed_behind_another_way_than_to_its_box_has_left_it() {
    let net = net();
    let b2 = net.switch("SW-B2", "Building B").await;
    let core = net.switch("SW-CORE", "Building A").await;
    net.add(json!({"boxes": [
        {"name": "ATTIC-B", "building": "Attic", "hangs_on": "SW-B2 port 12"},
    ]}))
    .await;
    let camera = net
        .camera(json!({"name": "Gate", "mac": mac(14), "hangs_on": "ATTIC-B port 3"}))
        .await;
    let listed = async |port: &'static str| {
        net.learn(
            &mac(14),
            vec![ago(10, with(&b2, "12", 5)), with(&core, port, 40)],
        );
        place(&net, &camera).await
    };
    // Which port of the core leads where is not known: it may be the way.
    assert_eq!(building(&listed("2").await).as_deref(), Some("Attic"));
    net.read(
        &core,
        Kind::Neighbors,
        vec![json!({"local_interface": "1", "device": "SW-B2"})],
    );
    assert_eq!(building(&listed("1").await).as_deref(), Some("Attic"));
    let left = listed("2").await;
    assert_eq!(building(&left).as_deref(), Some("~Attic"), "{left:#}");
    assert!(
        doubt(&left).contains("but it is seen on SW-CORE port 2 since"),
        "{left:#}"
    );
}

/// Where no switch speaks a neighbour protocol, a camera is listed on the port
/// of its box and on the uplink of every other switch. The name of the box
/// helps there, and only as far as the other ports allow.
#[tokio::test]
async fn a_named_box_is_the_place_until_another_port_has_listed_the_camera_since() {
    let net = net();
    let a = net.switch("SW-A", "Building A").await;
    let core = net.switch("SW-CORE", "Data centre").await;
    let other = net.switch("SW-D", "Building D").await;
    net.add(json!({"boxes": [
        {"name": "ATTIC-A", "building": "Attic", "hangs_on": "SW-A port 5"},
    ]}))
    .await;
    let camera = net.camera(json!({"name": "Gate", "mac": mac(14)})).await;
    let seen = async |ports: Vec<Learnt>| {
        net.learn(&mac(14), ports);
        place(&net, &camera).await
    };
    let three = |late| {
        vec![
            ago(late, with(&a, "5", 4)),
            with(&core, "8", 30),
            with(&other, "24", 60),
        ]
    };
    let now = seen(three(0)).await;
    assert_eq!(now["box"]["name"], "ATTIC-A", "{now:#}");
    assert_eq!(building(&now).as_deref(), Some("Attic"));
    // Two switches are as good as three.
    let two = seen(three(0)[..2].to_vec()).await;
    assert_eq!(two["box"]["name"], "ATTIC-A", "{two:#}");
    assert_eq!(building(&two).as_deref(), Some("Attic"));

    // It was unplugged, and what lists it since may lead anywhere.
    for ports in [three(10), three(10)[..2].to_vec()] {
        let old = seen(ports).await;
        assert_ne!(building(&old).as_deref(), Some("Attic"), "{old:#}");
        assert_eq!(old["exact"], false, "{old:#}");
        assert!(old.to_string().contains("SW-CORE port 8"), "{old:#}");
    }
    // The port with the box has more behind it than another one.
    let crowded = seen(vec![
        with(&a, "5", 9),
        with(&core, "8", 3),
        with(&other, "24", 60),
    ])
    .await;
    assert_ne!(building(&crowded).as_deref(), Some("Attic"), "{crowded:#}");
    assert!(
        crowded.to_string().contains("SW-CORE port 8"),
        "{crowded:#}"
    );
}
