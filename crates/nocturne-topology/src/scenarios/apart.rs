//! A lab is another world.
//!
//! Every test here has a real network and a lab side by side that share their
//! names, their addresses, their MAC addresses and their VLANs, because that
//! is what a twin is for, and asks through `App::rpc` for something the lab
//! could spoil.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::App;
use nocturne_app::util::now_ms;
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use super::*;
use crate::model::Position;
use crate::{history, layout};

const CAMPUS: &[(&str, &str)] = &[("campus", "Campus")];
const TWO_LABS: &[(&str, &str)] = &[("campus", "Campus"), ("branch", "Branch")];

const HOST_IP: &str = "10.1.10.55";
const HOST_MAC: &str = "00:1b:21:aa:00:55";
const SERVER_IP: &str = "10.20.0.9";
const SERVER_MAC: &str = "00:1b:21:bb:00:09";
const CORE_MAC: &str = "00:1b:21:c0:00:01";

/// Where a campus stands.
#[derive(Clone, Copy)]
pub enum In {
    TheRealWorld,
    Lab(&'static str, &'static str),
}

impl In {
    pub fn device(self, app: &App, name: &str, address: &str, role: &str) -> String {
        match self {
            In::TheRealWorld => device(app, name, address, role, "HQ"),
            In::Lab(lab_id, lab) => lab_device(app, lab_id, lab, name, role),
        }
    }
}

const REAL: In = In::TheRealWorld;
const TWIN: In = In::Lab("campus", "Campus");
const BRANCH: In = In::Lab("branch", "Branch");

struct Small {
    core1: String,
    sw1: String,
    sw2: String,
    r1: String,
}

impl Small {
    fn ids(&self) -> BTreeSet<&str> {
        BTreeSet::from([&*self.core1, &*self.sw1, &*self.sw2, &*self.r1])
    }
}

/// A core switch with two access switches, a router behind it, an access point
/// nobody manages, a host on SW1 and a server behind the router. The same
/// wherever it stands, down to the last MAC address.
fn small_campus(app: &App, stands: In) -> Small {
    let core1 = stands.device(app, "CORE1", "10.0.0.1", "core");
    let sw1 = stands.device(app, "SW1", "10.0.0.2", "access");
    let sw2 = stands.device(app, "SW2", "10.0.0.3", "access");
    let r1 = stands.device(app, "R1", "10.10.0.2", "router");
    let hostname = |name: &str| (Kind::Facts, vec![json!({"hostname": name})]);
    let vlan99 = |address: &str, mac: &str| json!({"name": "Vlan99", "mode": "routed", "oper_up": true, "ipv4": [address], "mac": mac});
    store(
        app,
        &core1,
        vec![
            hostname("CORE1"),
            (
                Kind::Neighbors,
                vec![
                    neighbor("Gi1/0/1", "SW1", "Gi1/0/48", "lldp"),
                    neighbor("Gi1/0/2", "SW2.example.net", "Gi1/0/48", "lldp"),
                    neighbor("Gi1/0/3", "R1", "Gi0/0", "lldp"),
                ],
            ),
            (
                Kind::Interfaces,
                vec![
                    trunk("Gi1/0/1", 1_000_000_000),
                    trunk("Gi1/0/2", 1_000_000_000),
                    routed("Gi1/0/3", "10.10.0.1/30"),
                    routed("Vlan10", "10.1.10.1/24"),
                    vlan99("10.0.0.1/24", CORE_MAC),
                ],
            ),
            (
                Kind::Routes,
                vec![
                    route("10.0.0.0/24", "connected", "", "Vlan99"),
                    route("10.1.10.0/24", "connected", "", "Vlan10"),
                    route("10.10.0.0/30", "connected", "", "Gi1/0/3"),
                    route("10.20.0.0/24", "ospf", "10.10.0.2", "Gi1/0/3"),
                ],
            ),
            (Kind::Arp, vec![arp_entry(HOST_IP, HOST_MAC, "Vlan10")]),
            (Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/1", 10)]),
        ],
    );
    store(
        app,
        &sw1,
        vec![
            hostname("SW1"),
            (
                Kind::Neighbors,
                vec![
                    neighbor("Gi1/0/48", "CORE1", "Gi1/0/1", "lldp"),
                    neighbor("Gi1/0/20", "AP-LOBBY", "Gi0", "cdp"),
                ],
            ),
            (
                Kind::Interfaces,
                vec![
                    trunk("Gi1/0/48", 1_000_000_000),
                    trunk("Gi1/0/20", 1_000_000_000),
                    access_port("Gi1/0/5", 10),
                    vlan99("10.0.0.2/24", "00:1b:21:ac:c0:01"),
                ],
            ),
            (
                Kind::Routes,
                vec![route("0.0.0.0/0", "static", "10.0.0.1", "Vlan99")],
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
        app,
        &sw2,
        vec![
            hostname("SW2"),
            (
                Kind::Neighbors,
                // This one announces its core by its chassis address.
                vec![neighbor("Gi1/0/48", CORE_MAC, "Gi1/0/2", "lldp")],
            ),
            (
                Kind::Interfaces,
                vec![
                    trunk("Gi1/0/48", 1_000_000_000),
                    vlan99("10.0.0.3/24", "00:1b:21:ac:c0:02"),
                ],
            ),
            (Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/48", 10)]),
        ],
    );
    store(
        app,
        &r1,
        vec![
            hostname("R1"),
            (
                Kind::Neighbors,
                vec![neighbor("Gi0/0", "CORE1", "Gi1/0/3", "lldp")],
            ),
            (
                Kind::Interfaces,
                vec![
                    routed("Gi0/0", "10.10.0.2/30"),
                    routed("Gi0/1", "10.20.0.1/24"),
                ],
            ),
            (
                Kind::Routes,
                vec![
                    route("10.10.0.0/30", "connected", "", "Gi0/0"),
                    route("10.20.0.0/24", "connected", "", "Gi0/1"),
                    route("0.0.0.0/0", "static", "10.10.0.1", "Gi0/0"),
                ],
            ),
            (Kind::Arp, vec![arp_entry(SERVER_IP, SERVER_MAC, "Gi0/1")]),
        ],
    );
    Small {
        core1,
        sw1,
        sw2,
        r1,
    }
}

pub async fn call(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method} failed: {err}"))
}

/// The answer to a question, or the whole refusal.
pub async fn asked(app: &App, method: &str, params: Value) -> Value {
    match app.rpc(method, params).await {
        Ok(answer) => answer,
        Err(err) => json!({"code": err.code, "message": err.message, "details": err.details}),
    }
}

fn rows<'a>(value: &'a Value, field: &str) -> &'a Vec<Value> {
    value[field]
        .as_array()
        .unwrap_or_else(|| panic!("`{field}` is not a list in {value:#}"))
}

/// The id of the lab each node is in; `None` for the real network.
fn networks(graph: &Value) -> BTreeMap<&str, Option<&str>> {
    rows(graph, "nodes")
        .iter()
        .map(|node| {
            (
                node["id"].as_str().expect("an id"),
                node["network"]["lab_id"].as_str(),
            )
        })
        .collect()
}

/// What a graph has of one network: its nodes where they are drawn, its links,
/// the groups they are in, and what is said about it.
pub fn part_of(graph: &Value, lab_id: Option<&str>) -> Value {
    let networks = networks(graph);
    let here = |id: &Value| networks.get(id.as_str().expect("an id")) == Some(&lab_id);
    let only = |field: &str, keep: &dyn Fn(&Value) -> bool| -> Vec<Value> {
        rows(graph, field)
            .iter()
            .filter(|row| keep(row))
            .cloned()
            .collect()
    };
    let of_a_lab = |warning: &Value| {
        let text = warning.as_str().expect("a sentence");
        text.starts_with("in the lab ") || text.starts_with("lab `")
    };
    json!({
        "nodes": only("nodes", &|node| here(&node["id"])),
        "links": only("links", &|link| here(&link["a"]["node"]) && here(&link["b"]["node"])),
        "groups": only("groups", &|group| rows(group, "nodes").iter().all(here)),
        "warnings": only("warnings", &|warning| of_a_lab(warning) == lab_id.is_some()),
    })
}

/// The links that lead from one network into another.
pub fn crossing(graph: &Value) -> Vec<&Value> {
    let networks = networks(graph);
    let of = |end: &Value| networks[end["node"].as_str().expect("a node")];
    rows(graph, "links")
        .iter()
        .filter(|link| of(&link["a"]) != of(&link["b"]))
        .collect()
}

/// An answer without the two things a second network may change in it: which
/// others could have answered, and the step that says where was looked.
pub fn but_for_the_offer(mut answer: Value) -> Value {
    for holder in ["/also_in", "/details/also_in"] {
        if let Some(also_in) = answer.pointer_mut(holder) {
            *also_in = Value::Null;
        }
    }
    if let Some(how) = answer.get_mut("how").and_then(Value::as_array_mut) {
        let says_where = |step: &Value| {
            let step = step.as_str().expect("a sentence");
            step.starts_with("looked in the ")
        };
        if how.first().is_some_and(says_where) {
            how.remove(0);
        }
    }
    answer
}

fn node_named<'a>(graph: &'a Value, name: &str) -> Vec<&'a Value> {
    rows(graph, "nodes")
        .iter()
        .filter(|node| node["name"] == name)
        .collect()
}

fn mentions(graph: &Value, words: &str) -> bool {
    rows(graph, "warnings")
        .iter()
        .any(|warning| warning.as_str().is_some_and(|text| text.contains(words)))
}

// ----------------------------------------------------------------- the map

#[tokio::test]
async fn a_twin_takes_no_link_off_the_real_map() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    let with_hosts = json!({"include_endpoints": true});
    let alone = call(&app, "topology.get", with_hosts.clone()).await;
    // CORE1 to SW1, SW2 and R1; SW1 to the access point and to the host.
    assert_eq!(rows(&alone, "links").len(), 5, "{:#}", alone["links"]);
    assert_eq!(rows(&alone, "warnings").len(), 0, "{:#}", alone["warnings"]);

    small_campus(&app, TWIN);
    let both = call(&app, "topology.get", with_hosts).await;
    assert_eq!(part_of(&both, None), part_of(&alone, None));
    assert_eq!(
        rows(&part_of(&both, Some("campus")), "links").len(),
        5,
        "the twin has the cables of the original: {:#}",
        both["links"]
    );
    assert_eq!(crossing(&both), Vec::<&Value>::new());
    assert!(
        !mentions(&both, "more than one device answers to that name"),
        "{:#}",
        both["warnings"]
    );
}

#[tokio::test]
async fn no_cable_is_drawn_between_a_real_switch_and_a_simulated_one() {
    let mac = "00:1b:21:00:00:33";
    // However a neighbour is recognised, the lab's AS3 is the only device that
    // answers to it, and it is not the one the real switch has seen.
    for (reported, address) in [
        ("AS3", ""),
        ("AS3.example.net", ""),
        ("AS3(FOC1234X5)", ""),
        (mac, ""),
        ("", "10.0.0.33"),
    ] {
        let app = with_labs(CAMPUS).build();
        let real = device(&app, "DS1", "10.0.0.1", "distribution", "HQ");
        store(
            &app,
            &real,
            vec![(
                Kind::Neighbors,
                vec![neighbor_full(
                    "Gi1/0/1", reported, "Gi1/0/48", "lldp", address, "", "",
                )],
            )],
        );
        let simulated = lab_device(&app, "campus", "Campus", "AS3", "access");
        store(
            &app,
            &simulated,
            vec![
                (Kind::Facts, vec![json!({"hostname": "AS3"})]),
                (
                    Kind::Interfaces,
                    vec![json!({"name": "Vlan99", "ipv4": ["10.0.0.33/24"], "mac": mac})],
                ),
                (
                    Kind::Neighbors,
                    vec![neighbor("Gi1/0/48", "DS1", "Gi1/0/1", "lldp")],
                ),
            ],
        );

        let graph = call(&app, "topology.get", Value::Null).await;
        assert_eq!(crossing(&graph), Vec::<&Value>::new(), "`{reported}`");
        // Both reports are drawn, each as what it is: something seen by a
        // device of that network, and managed by nobody.
        let links = rows(&graph, "links");
        assert_eq!(links.len(), 2, "`{reported}`: {links:#?}");
        for lab_id in [None, Some("campus")] {
            let part = part_of(&graph, lab_id);
            let unmanaged: Vec<&Value> = rows(&part, "nodes")
                .iter()
                .filter(|node| node["unmanaged"] == true)
                .collect();
            assert_eq!(unmanaged.len(), 1, "`{reported}` in {lab_id:?}: {part:#}");
        }
    }
}

#[tokio::test]
async fn an_access_point_two_networks_have_seen_is_two_access_points() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let graph = call(&app, "topology.get", Value::Null).await;
    let points = node_named(&graph, "ap-lobby");
    assert_eq!(points.len(), 2, "{:#}", graph["nodes"]);
    let of = |lab: bool| {
        points
            .iter()
            .find(|node| node["lab"] == lab)
            .unwrap_or_else(|| panic!("one of them in a lab: {lab}"))
    };
    assert_eq!(of(false)["id"], "u:ap-lobby", "the real one keeps its id");
    assert!(of(false)["network"].is_null());
    assert_eq!(
        of(true)["network"],
        json!({"lab_id": "campus", "name": "Campus"})
    );
    for (switch, point) in [(&real.sw1, of(false)), (&twin.sw1, of(true))] {
        let linked = rows(&graph, "links").iter().any(|link| {
            let ends = [&link["a"]["node"], &link["b"]["node"]];
            ends.contains(&&json!(switch)) && ends.contains(&&point["id"])
        });
        assert!(linked, "{switch} is linked to the access point it has seen");
    }
}

#[tokio::test]
async fn a_host_on_the_same_mac_address_is_drawn_once_in_each_network() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    // In the lab the host moved to the other switch.
    store(
        &app,
        &twin.sw2,
        vec![
            (Kind::Interfaces, vec![access_port("Gi1/0/9", 10)]),
            (Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/9", 10)]),
        ],
    );
    store(&app, &twin.sw1, vec![(Kind::MacTable, vec![])]);
    let graph = call(&app, "topology.get", json!({"include_endpoints": true})).await;
    let hosts: Vec<&Value> = rows(&graph, "nodes")
        .iter()
        .filter(|node| node["kind"] == "host")
        .collect();
    assert_eq!(hosts.len(), 2, "{hosts:#?}");
    let port_of = |host: &Value| {
        let link = rows(&graph, "links")
            .iter()
            .find(|link| link["a"]["node"] == host["id"] || link["b"]["node"] == host["id"])
            .expect("the host is on a port");
        let port = [&link["a"], &link["b"]]
            .into_iter()
            .find(|end| end["node"] != host["id"])
            .expect("the other end");
        (port["node"].clone(), port["interface"].clone())
    };
    let of = |lab: bool| hosts.iter().find(|host| host["lab"] == lab).expect("one");
    assert_eq!(
        port_of(of(false)),
        (json!(real.sw1), json!("GigabitEthernet1/0/5"))
    );
    assert_eq!(
        port_of(of(true)),
        (json!(twin.sw2), json!("GigabitEthernet1/0/9"))
    );
    assert!(
        !mentions(&graph, "is learnt on 2 access ports"),
        "a port of the lab is no second place of the real host: {:#}",
        graph["warnings"]
    );
}

#[tokio::test]
async fn a_twin_is_in_no_subnet_of_the_original() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let layer3 = json!({"layer": "l3"});
    let alone = call(&app, "topology.get", layer3.clone()).await;
    // The /30 between CORE1 and R1 is a link, the management /24 a group.
    assert_eq!(rows(&alone, "links").len(), 1, "{:#}", alone["links"]);
    let subnets = |graph: &Value| -> Vec<Value> {
        rows(graph, "groups")
            .iter()
            .filter(|group| group["kind"] == "subnet")
            .cloned()
            .collect()
    };
    assert_eq!(subnets(&alone).len(), 1, "{:#}", alone["groups"]);
    assert_eq!(rows(&alone, "warnings").len(), 0, "{:#}", alone["warnings"]);

    let twin = small_campus(&app, TWIN);
    let both = call(&app, "topology.get", layer3).await;
    assert_eq!(part_of(&both, None), part_of(&alone, None));
    assert_eq!(crossing(&both), Vec::<&Value>::new());
    assert!(
        !mentions(&both, "shared virtual address"),
        "an address the twin has too is not shared: {:#}",
        both["warnings"]
    );
    let of_the_twin = subnets(&both)
        .into_iter()
        .find(|group| rows(group, "nodes").contains(&json!(twin.core1)))
        .expect("the twin has a management network of its own");
    assert_eq!(of_the_twin["label"], "10.0.0.0/24 (3 devices) · lab Campus");
    assert!(!rows(&of_the_twin, "nodes").contains(&json!(real.core1)));
    assert_ne!(of_the_twin["id"], subnets(&alone)[0]["id"]);
}

#[tokio::test]
async fn what_is_said_of_a_lab_names_the_lab_and_what_is_said_of_the_real_network_stays() {
    let app = with_labs(CAMPUS).build();
    device(&app, "SW7", "10.0.0.7", "access", "HQ");
    let alone = call(&app, "topology.get", Value::Null).await;
    let said = "no neighbour data has been collected from 1 device(s), so anything connected only \
                to them is missing: SW7";
    assert_eq!(alone["warnings"], json!([said]));

    lab_device(&app, "campus", "Campus", "SW7", "access");
    let both = call(&app, "topology.get", Value::Null).await;
    assert_eq!(
        both["warnings"],
        json!([
            said,
            "in the lab Campus: no neighbour data has been collected from 1 device(s), so \
             anything connected only to them is missing: Campus/SW7"
        ])
    );
}

#[tokio::test]
async fn the_age_of_a_drawing_is_that_of_the_oldest_and_the_newest_in_any_network() {
    // Once with the older table in the real network and once in the lab.
    for hours in [[9, 2], [2, 9]] {
        let app = with_labs(CAMPUS).build();
        let switches = [
            device(&app, "SW1", "10.0.0.1", "access", "HQ"),
            lab_device(&app, "campus", "Campus", "SW1", "access"),
        ];
        let now = now_ms();
        for (switch, hours) in switches.iter().zip(hours) {
            store(&app, switch, vec![(Kind::Neighbors, vec![])]);
            let mut stored = collect::latest(&app, switch, Kind::Neighbors)
                .expect("the store answers")
                .expect("a table");
            stored.collected_at = now - hours * 3_600_000;
            app.store()
                .put("collected.neighbors", switch, &stored)
                .expect("stored");
        }
        let graph = call(&app, "topology.get", Value::Null).await;
        let ages = json!({
            "oldest_at": now - 9 * 3_600_000,
            "newest_at": now - 2 * 3_600_000,
        });
        assert_eq!(graph["data_age"], ages);
    }
}

#[tokio::test]
async fn the_frame_of_a_lab_is_around_its_devices() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let graph = call(&app, "topology.get", Value::Null).await;
    let frames: Vec<&Value> = rows(&graph, "groups")
        .iter()
        .filter(|group| group["kind"] == "lab")
        .collect();
    assert_eq!(frames.len(), 1, "the real network has none");
    assert_eq!(frames[0]["id"], "lab:campus");
    let inside: BTreeSet<&str> = rows(frames[0], "nodes")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // Not the access point, which a switch of the lab has only heard of.
    assert_eq!(inside, twin.ids());
}

#[tokio::test]
async fn a_view_of_one_lab_shows_that_lab_and_nothing_real() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    small_campus(&app, TWIN);
    // A note about the real network: neither end is a device.
    call(
        &app,
        "topology.manual.save",
        json!({"a": {"name": "Internet"}, "b": {"name": "Carrier"}}),
    )
    .await;
    let lab = call(
        &app,
        "topology.get",
        json!({"filter": {"lab_id": "campus"}}),
    )
    .await;
    assert!(
        rows(&lab, "nodes")
            .iter()
            .all(|node| node["network"]["lab_id"] == "campus"),
        "{:#}",
        lab["nodes"]
    );
    assert_eq!(rows(&lab, "links").len(), 4);
    let real = call(&app, "topology.get", json!({"filter": {"site": "HQ"}})).await;
    assert!(
        rows(&real, "nodes")
            .iter()
            .all(|node| node["network"].is_null()),
        "{:#}",
        real["nodes"]
    );
}

#[tokio::test]
async fn a_wire_that_cannot_be_drawn_is_said_once_and_only_of_its_own_lab() {
    let mut builder = with_labs(TWO_LABS);
    builder
        .router
        .add("labs.links", |_: App, _: NoParams| async move {
            Ok(json!([{
                "lab_id": "branch", "lab": "Branch", "link": 1, "up": true, "running": true,
                "a": {"device_id": null, "node": "R8", "interface": "Gi0/1"},
                "b": {"device_id": null, "node": "R9", "interface": "Gi0/2"},
            }]))
        });
    let app = builder.build();
    small_campus(&app, REAL);
    small_campus(&app, TWIN);
    small_campus(&app, BRANCH);
    let not_drawn = async |params: Value| -> Vec<Value> {
        rows(&call(&app, "topology.get", params).await, "warnings")
            .iter()
            .filter(|text| text.as_str().expect("a sentence").contains("not drawn"))
            .cloned()
            .collect()
    };
    let said = [json!(
        "lab `Branch` has a link to a node that is not in the inventory, so it is not drawn"
    )];
    assert_eq!(not_drawn(Value::Null).await, said);
    let of = |lab_id: &str| json!({"filter": {"lab_id": lab_id}});
    assert_eq!(not_drawn(of("branch")).await, said);
    assert_eq!(not_drawn(of("campus")).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_lab_goes_by_its_id_when_nobody_can_say_its_name() {
    // A build without the lab feature, over an inventory that has its devices.
    let app = app();
    small_campus(&app, REAL);
    small_campus(&app, TWIN);
    let graph = call(&app, "topology.get", Value::Null).await;
    assert_eq!(crossing(&graph), Vec::<&Value>::new());
    assert_eq!(rows(&graph, "links").len(), 8);
    let lab = rows(&graph, "groups")
        .iter()
        .find(|group| group["kind"] == "lab")
        .expect("the lab is a group");
    assert_eq!(lab["label"], "Lab campus");
}

#[tokio::test]
async fn a_simulated_device_of_no_lab_is_a_network_of_its_own() {
    let app = app();
    small_campus(&app, REAL);
    let alone = call(&app, "topology.get", Value::Null).await;
    let row = inventory::create(
        &app,
        DeviceInput {
            name: Some("Spare".to_string()),
            transport: Some(Transport::Sim),
            ..DeviceInput::default()
        },
    )
    .expect("the device is created");
    store(
        &app,
        &row.device.id,
        vec![
            (Kind::Facts, vec![json!({"hostname": "SW1"})]),
            (
                Kind::Neighbors,
                vec![neighbor("Gi1/0/48", "CORE1", "Gi1/0/1", "lldp")],
            ),
        ],
    );
    let both = call(&app, "topology.get", Value::Null).await;
    assert_eq!(part_of(&both, None), part_of(&alone, None));
    assert_eq!(crossing(&both), Vec::<&Value>::new());
    let spare = node_named(&both, "Spare");
    assert_eq!(
        spare[0]["network"],
        json!({"lab_id": format!("sim:{}", row.device.id), "name": "Spare"})
    );

    // The id an answer gives for it can be asked with, as a lab's can.
    let lab_id = &spare[0]["network"]["lab_id"];
    let view = call(&app, "topology.get", json!({"filter": {"lab_id": lab_id}})).await;
    assert_eq!(view["stats"]["devices"], 1, "{:#}", view["nodes"]);
    assert_eq!(node_named(&view, "Spare").len(), 1);
}

// ------------------------------------------------- one device's neighbours

#[tokio::test]
async fn the_neighbours_of_a_real_switch_are_real() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let alone = call(&app, "topology.neighbors", json!({"device_id": real.core1})).await;
    let twin = small_campus(&app, TWIN);
    let both = call(&app, "topology.neighbors", json!({"device_id": real.core1})).await;
    assert_eq!(both["rows"], alone["rows"]);
    assert_eq!(both["warnings"], alone["warnings"]);

    let of_the_twin = call(&app, "topology.neighbors", json!({"device_id": twin.core1})).await;
    let peers: Vec<&str> = rows(&of_the_twin, "rows")
        .iter()
        .map(|row| row["peer"]["name"].as_str().expect("a name"))
        .collect();
    assert_eq!(peers, ["Campus/SW1", "Campus/SW2", "Campus/R1"]);
}

#[tokio::test]
async fn a_device_is_looked_for_among_the_real_ones_first_and_no_reference_means_none() {
    let app = with_labs(CAMPUS).build();
    // Both simulated devices were there first: one somebody gave the address of
    // a real switch, and one of a lab, which has none.
    let copy = inventory::create(
        &app,
        DeviceInput {
            name: Some("Copy of SW1".to_string()),
            address: Some("10.0.0.2".to_string()),
            transport: Some(Transport::Sim),
            ..DeviceInput::default()
        },
    )
    .expect("the device is created")
    .device;
    lab_device(&app, "campus", "Campus", "SPARE", "access");
    let next = now_ms() + 1;
    while now_ms() < next {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let real = small_campus(&app, REAL);
    let whose = async |reference: &str| {
        asked(&app, "topology.neighbors", json!({"device_id": reference})).await
    };
    assert_eq!(whose("10.0.0.2").await["device_id"], json!(real.sw1));
    assert_eq!(whose(&copy.name).await["device_id"], json!(copy.id));
    assert_eq!(whose(&copy.id).await["device_id"], json!(copy.id));
    for nothing in ["", "  "] {
        let refused = whose(nothing).await;
        assert_eq!(refused["message"], "say which device", "{refused:#}");
    }
    let drawn = call(
        &app,
        "topology.manual.save",
        json!({"a": {"device": "10.0.0.2"}, "b": {"device": "CORE1"}}),
    )
    .await;
    assert_eq!(drawn["a"]["device"], json!(real.sw1), "{drawn:#}");
}

#[tokio::test]
async fn a_warning_is_shown_with_the_devices_it_is_about_and_not_with_a_name_like_theirs() {
    let app = with_labs(CAMPUS).build();
    // Two switches that call themselves the same, so a report of `CORE` is
    // about nobody in particular.
    let one = device(&app, "HALL-A", "10.0.0.11", "access", "HQ");
    let other = device(&app, "HALL-B", "10.0.0.12", "access", "HQ");
    for id in [&one, &other] {
        store(
            &app,
            id,
            vec![(Kind::Facts, vec![json!({"hostname": "CORE"})])],
        );
        store(&app, id, vec![(Kind::Neighbors, vec![])]);
    }
    let sw1 = device(&app, "SW1", "10.0.0.1", "access", "HQ");
    let sw10 = device(&app, "SW10", "10.0.0.10", "access", "HQ");
    store(&app, &sw1, vec![(Kind::Neighbors, vec![])]);
    store(
        &app,
        &sw10,
        vec![(
            Kind::Neighbors,
            vec![neighbor("Gi1/0/1", "CORE", "Gi1/0/2", "lldp")],
        )],
    );
    let warned = async |id: &str| {
        let answer = call(&app, "topology.neighbors", json!({"device_id": id})).await;
        mentions(&answer, "more than one device answers to that name")
    };
    assert!(warned(&sw10).await, "the one that reported it");
    assert!(
        warned(&one).await && warned(&other).await,
        "the two it could mean may each be short of a link"
    );
    assert!(!warned(&sw1).await, "`SW1` is only the start of `SW10`");
}

// ------------------------------------------------------ drawn by hand

#[tokio::test]
async fn a_link_drawn_between_two_networks_is_refused_and_an_old_one_is_said_to_be_left_out() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let link = json!({
        "a": {"device": real.sw1, "interface": "Gi1/0/9"},
        "b": {"device": twin.sw2, "interface": "Gi1/0/9"},
    });
    let refused = app
        .rpc("topology.manual.save", link.clone())
        .await
        .unwrap_err();
    assert_eq!(refused.code, "invalid");
    assert!(
        refused.message.contains("`SW1` and `Campus/SW2`")
            && refused.message.contains("a lab is a network of its own"),
        "{refused}"
    );

    // One from before that was refused.
    let mut old = link;
    old["id"] = json!("old");
    app.store().put("topology.manual", "old", &old).unwrap();
    let graph = call(&app, "topology.get", Value::Null).await;
    assert_eq!(crossing(&graph), Vec::<&Value>::new());
    let said = "the link drawn by hand between SW1 and Campus/SW2 is left out";
    assert!(mentions(&graph, said), "{:#}", graph["warnings"]);
    let near = call(&app, "topology.neighbors", json!({"device_id": real.sw1})).await;
    assert!(mentions(&near, said), "its table is short of one: {near:#}");
    let near = call(&app, "topology.neighbors", json!({"device_id": real.sw2})).await;
    assert!(!mentions(&near, said), "SW2 has nothing to do with it");
}

#[tokio::test]
async fn a_link_drawn_in_a_lab_belongs_to_the_lab() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    for (device, port) in [(&real.sw1, "Gi1/0/9"), (&twin.sw1, "Gi1/0/9")] {
        call(
            &app,
            "topology.manual.save",
            json!({"a": {"device": device, "interface": port}, "b": {"name": "Riser switch"}}),
        )
        .await;
    }
    let graph = call(&app, "topology.get", Value::Null).await;
    assert_eq!(crossing(&graph), Vec::<&Value>::new());
    let risers = node_named(&graph, "Riser switch");
    assert_eq!(risers.len(), 2, "one in each network: {risers:#?}");
    assert_ne!(risers[0]["id"], risers[1]["id"]);
}

// ---------------------------------------------------------------- the path

#[tokio::test]
async fn a_path_follows_the_real_devices_when_a_lab_has_the_same_addresses() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let questions = [
        // To a server behind the router: two next hops the twin has as well.
        (json!({"from": "SW1", "to": SERVER_IP}), true),
        (json!({"from": "10.0.0.2", "to": HOST_IP}), true),
        (json!({"from": "R1", "to": "CORE1"}), true),
        // Nobody has this address, in the lab either.
        (json!({"from": "SW1", "to": "198.51.100.7"}), false),
        // An id is a device, and that device is in one network.
        (json!({"from": real.sw1, "to": SERVER_IP}), false),
    ];
    let mut alone = Vec::new();
    for (question, _) in &questions {
        let answer = call(&app, "topology.path", question.clone()).await;
        assert!(answer["network"].is_null());
        assert_eq!(answer["also_in"], json!([]));
        alone.push(answer);
    }
    assert_eq!(alone[0]["complete"], true, "{:#}", alone[0]);
    let through: Vec<&str> = rows(&alone[0], "hops")
        .iter()
        .map(|hop| hop["node"].as_str().expect("a node"))
        .collect();
    assert_eq!(through, ["SW1", "CORE1", "R1", SERVER_IP]);

    small_campus(&app, TWIN);
    for ((question, offered), before) in questions.into_iter().zip(alone) {
        let after = call(&app, "topology.path", question.clone()).await;
        assert!(after["network"].is_null(), "{question}");
        assert_eq!(
            after["also_in"],
            if offered {
                json!([{"lab_id": "campus", "name": "Campus"}])
            } else {
                json!([])
            },
            "{question}"
        );
        for hop in rows(&after, "hops") {
            if let Some(id) = hop["device_id"].as_str() {
                assert!(real.ids().contains(id), "{question} went into the lab");
            }
        }
        assert_eq!(
            but_for_the_offer(after),
            but_for_the_offer(before),
            "{question}"
        );
    }
}

#[tokio::test]
async fn a_lab_that_had_no_reply_from_an_address_does_not_have_it_too() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let question = json!({"from": "SW1", "to": SERVER_IP});
    let campus = json!([{"lab_id": "campus", "name": "Campus"}]);
    let path = call(&app, "topology.path", question.clone()).await;
    assert_eq!(path["also_in"], campus);

    let unanswered = arp_entry(SERVER_IP, "Incomplete", "Gi0/1");
    store(&app, &twin.r1, vec![(Kind::Arp, vec![unanswered])]);
    let path = call(&app, "topology.path", question).await;
    assert!(path["network"].is_null());
    assert_eq!(path["complete"], true);
    assert_eq!(path["also_in"], json!([]));
}

#[tokio::test]
async fn a_path_stops_where_the_real_data_ends_and_does_not_go_on_in_the_lab() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    // Nothing has been collected from the real router: its addresses are not
    // known, and those of its twin are.
    app.rpc("devices.delete", json!({"ids": [real.r1]}))
        .await
        .expect("the router is taken out of the inventory");
    let question = json!({"from": "SW1", "to": SERVER_IP});
    let before = call(&app, "topology.path", question.clone()).await;
    small_campus(&app, TWIN);
    let after = call(&app, "topology.path", question).await;
    assert_eq!(after["complete"], false);
    let because = after["stopped_because"].as_str().expect("a reason");
    assert_eq!(
        because,
        "the next hop 10.10.0.2 is not an address of any device Nocturne manages in this network \
         (or `interfaces` has not been collected from it), so the path cannot be followed past \
         CORE1"
    );
    assert_eq!(but_for_the_offer(after), but_for_the_offer(before));
}

#[tokio::test]
async fn a_next_hop_two_devices_have_is_said_to_be_two_devices() {
    let app = app();
    small_campus(&app, REAL);
    // Not a lab: another router of the same network, with the same address.
    device(&app, "R2", "10.10.0.2", "router", "HQ");
    let trace = call(
        &app,
        "topology.path",
        json!({"from": "SW1", "to": SERVER_IP}),
    )
    .await;
    assert_eq!(trace["complete"], false);
    let because = trace["stopped_because"].as_str().expect("a reason");
    assert!(
        because.contains("10.10.0.2 is an address of R1 and R2")
            && !because.contains("not an address"),
        "{because}"
    );
}

#[tokio::test]
async fn there_is_no_path_from_the_real_network_into_a_lab_and_the_answer_says_so() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let answer = call(
        &app,
        "topology.path",
        json!({"from": real.sw2, "to": twin.r1}),
    )
    .await;
    assert_eq!(answer["complete"], false);
    assert_eq!(answer["hops"], json!([]));
    assert_eq!(
        answer["stopped_because"],
        "SW2 is in the real network and Campus/R1 is in the lab Campus: a lab is a network of its \
         own, and no path leads from one into another"
    );
    assert_eq!(answer["also_in"], json!([]));

    // Asked in the lab, a real switch is still a real switch.
    let answer = call(
        &app,
        "topology.path",
        json!({"from": real.sw2, "to": SERVER_IP, "lab_id": "campus"}),
    )
    .await;
    assert_eq!(answer["network"]["lab_id"], "campus");
    assert_eq!(
        answer["stopped_because"],
        "SW2 is in the real network, and the path was asked for in the lab Campus: a lab is a \
         network of its own, and no path leads from one into another"
    );
    assert_eq!(answer["also_in"], json!([null]), "where it can be followed");

    // A name both networks have is the one of the network that was asked.
    let answer = call(
        &app,
        "topology.path",
        json!({"from": "SW1", "to": real.r1, "lab_id": "campus"}),
    )
    .await;
    assert_eq!(
        answer["stopped_because"],
        "Campus/SW1 is in the lab Campus and R1 is in the real network: a lab is a network of its \
         own, and no path leads from one into another"
    );
}

#[tokio::test]
async fn a_name_nobody_has_is_said_to_be_missing_where_it_was_looked_for() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    small_campus(&app, TWIN);
    for (params, place) in [
        (json!({"query": "SW9"}), "is in the inventory."),
        (
            json!({"query": "SW9", "lab_id": "campus"}),
            "is in the lab Campus.",
        ),
    ] {
        let error = app.rpc("locate.host", params).await.expect_err("no SW9");
        assert!(error.message.contains(place), "{}", error.message);
    }
}

// -------------------------------------------------------------- find a host

#[tokio::test]
async fn a_host_is_found_on_a_real_port_when_a_lab_knows_it_too() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    // The real switches only know the host on their uplinks today, so there
    // is no edge port to beat the one the lab is about to offer.
    store(
        &app,
        &real.sw1,
        vec![(Kind::MacTable, vec![mac_entry(HOST_MAC, "Gi1/0/48", 10)])],
    );
    let queries = [HOST_IP, HOST_MAC, "001b.21aa.0055", "SW1", "CORE1"];
    let mut alone = Vec::new();
    for query in queries {
        alone.push(call(&app, "locate.host", json!({"query": query})).await);
    }

    // In the lab it is on an edge port, read later than anything real.
    small_campus(&app, TWIN);
    for (query, before) in queries.into_iter().zip(alone) {
        let after = call(&app, "locate.host", json!({"query": query})).await;
        assert!(after["network"].is_null(), "{query}");
        assert_eq!(
            after["also_in"],
            json!([{"lab_id": "campus", "name": "Campus"}]),
            "{query}"
        );
        assert_eq!(after["how"][0], "looked in the real network", "{query}");
        for location in rows(&after, "locations") {
            let id = location["device_id"].as_str().expect("an id");
            assert!(real.ids().contains(id), "{query}: {location:#}");
        }
        assert_eq!(
            but_for_the_offer(after),
            but_for_the_offer(before),
            "{query}"
        );
    }
}

#[tokio::test]
async fn an_address_only_a_lab_knows_is_not_found_in_the_real_network_and_the_lab_is_offered() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    store(&app, &real.core1, vec![(Kind::Arp, vec![])]);
    let question = json!({"query": HOST_IP});
    let before = asked(&app, "locate.host", question.clone()).await;
    assert_eq!(before["code"], "not_found");
    assert_eq!(
        before["message"],
        "no collected ARP table of this network has an entry for 10.1.10.55. Collect `arp` from \
         the router or switch that owns that subnet, then ask again"
    );
    assert_eq!(before["details"]["also_in"], json!([]));

    // A lab that has asked for the address and had no reply cannot say where
    // it is either.
    let twin = small_campus(&app, TWIN);
    let known = arp_entry(HOST_IP, HOST_MAC, "Vlan10");
    let unanswered = arp_entry(HOST_IP, "Incomplete", "Vlan10");
    store(&app, &twin.core1, vec![(Kind::Arp, vec![unanswered])]);
    let after = asked(&app, "locate.host", question.clone()).await;
    assert_eq!(after["details"]["also_in"], json!([]));

    store(&app, &twin.core1, vec![(Kind::Arp, vec![known])]);
    let after = asked(&app, "locate.host", question).await;
    assert_eq!(
        after["details"]["also_in"],
        json!([{"lab_id": "campus", "name": "Campus"}])
    );
    assert!(after["details"]["network"].is_null());
    assert_eq!(but_for_the_offer(after), but_for_the_offer(before));

    // A MAC address is known where a table of either kind names it, although
    // no switch of the lab has learnt this one on a port.
    let question = json!({"query": "00:1b:21:aa:00:77"});
    let unseen = call(&app, "locate.host", question.clone()).await;
    assert_eq!(unseen["also_in"], json!([]));
    let heard = arp_entry("10.1.10.77", "001b.21aa.0077", "Vlan10");
    store(&app, &twin.core1, vec![(Kind::Arp, vec![heard])]);
    let offered = call(&app, "locate.host", question).await;
    assert!(offered["network"].is_null());
    assert_eq!(
        offered["also_in"],
        json!([{"lab_id": "campus", "name": "Campus"}])
    );
}

// ------------------------------------------------- which network is asked

#[tokio::test]
async fn a_question_can_be_asked_in_one_lab() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let campus = json!({"lab_id": "campus", "name": "Campus"});

    let found = call(
        &app,
        "locate.host",
        json!({"query": HOST_IP, "lab_id": "campus"}),
    )
    .await;
    assert_eq!(found["network"], campus);
    assert_eq!(
        found["also_in"],
        json!([null]),
        "the real network has it too"
    );
    assert_eq!(found["how"][0], "looked in the lab Campus");
    let best = &found["locations"][found["best"].as_u64().expect("a port") as usize];
    assert_eq!(best["device_id"], json!(twin.sw1));
    assert!(
        rows(&found, "locations")
            .iter()
            .all(|location| twin.ids().contains(location["device_id"].as_str().unwrap())),
        "{:#}",
        found["locations"]
    );

    let path = call(
        &app,
        "topology.path",
        json!({"from": "SW1", "to": SERVER_IP, "lab_id": "campus"}),
    )
    .await;
    assert_eq!(path["network"], campus);
    assert_eq!(path["also_in"], json!([null]));
    assert_eq!(path["complete"], true, "{path:#}");
    assert_eq!(path["from"], "Campus/SW1");
    assert_eq!(path["hops"][0]["device_id"], json!(twin.sw1));

    // Nothing in the field is as good as no field.
    for lab_id in [json!(""), json!(" "), Value::Null] {
        let found = call(
            &app,
            "locate.host",
            json!({"query": HOST_IP, "lab_id": lab_id}),
        )
        .await;
        assert!(found["network"].is_null(), "{lab_id}");
    }
    for (method, mut params) in [
        ("locate.host", json!({"query": HOST_IP})),
        ("topology.path", json!({"from": "SW1", "to": "R1"})),
        ("topology.changes", json!({"since": 0})),
    ] {
        params["lab_id"] = json!("gone");
        let refused = asked(&app, method, params).await;
        assert_eq!(refused["code"], "not_found", "{method}");
        assert_eq!(
            refused["message"], "no lab with the id `gone` has a device in the inventory",
            "{method}"
        );
    }
}

#[tokio::test]
async fn a_device_that_only_one_network_has_decides_where_to_look() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let only = lab_device(&app, "campus", "Campus", "PROBE", "access");
    store(
        &app,
        &only,
        vec![
            (
                Kind::Interfaces,
                vec![
                    json!({"name": "Vlan99", "ipv4": ["10.0.0.9/24"], "mac": "00:1b:21:00:00:99"}),
                ],
            ),
            (
                Kind::Routes,
                vec![route("0.0.0.0/0", "static", "10.0.0.1", "Vlan99")],
            ),
        ],
    );
    // By the name in the lab, by the name in the inventory, and by id.
    for name in ["PROBE", "probe", "Campus/PROBE", &only] {
        let found = call(&app, "locate.host", json!({"query": name})).await;
        assert_eq!(found["network"]["lab_id"], "campus", "{name}");
        assert_eq!(found["also_in"], json!([]), "{name}");
        // `CORE1` is in both networks, and the other end says which is meant.
        let path = call(&app, "topology.path", json!({"from": name, "to": "CORE1"})).await;
        assert_eq!(path["network"]["lab_id"], "campus", "{name}");
        assert_eq!(path["complete"], true, "{path:#}");
        let last = rows(&path, "hops").last().expect("a hop");
        assert_eq!(last["device_id"], json!(twin.core1));
    }
    // A real switch may be in the inventory by its address, and still be the
    // one that is meant by the name it gives itself.
    let by_address = device(&app, "10.0.0.8", "10.0.0.8", "access", "HQ");
    lab_device(&app, "campus", "Campus", "ATTIC", "access");
    store(
        &app,
        &by_address,
        vec![
            (Kind::Facts, vec![json!({"hostname": "ATTIC.example.net"})]),
            (
                Kind::Interfaces,
                vec![json!({"name": "Vlan99", "mac": "00:1b:21:00:00:88"})],
            ),
        ],
    );
    let found = call(&app, "locate.host", json!({"query": "attic"})).await;
    assert!(found["network"].is_null(), "{found:#}");
    assert_eq!(found["also_in"][0]["lab_id"], "campus");
}

#[tokio::test]
async fn two_labs_do_not_see_each_other() {
    let app = with_labs(TWO_LABS).build();
    let campus = small_campus(&app, TWIN);
    let hosts = json!({"include_endpoints": true, "filter": {"lab_id": "campus"}});
    let alone = call(&app, "topology.get", hosts.clone()).await;
    let question = json!({"from": "SW1", "to": SERVER_IP, "lab_id": "campus"});
    let path = call(&app, "topology.path", question.clone()).await;
    assert_eq!(path["complete"], true, "{path:#}");

    let branch = small_campus(&app, BRANCH);
    let both = call(&app, "topology.get", json!({"include_endpoints": true})).await;
    assert_eq!(crossing(&both), Vec::<&Value>::new());
    assert_eq!(rows(&both, "links").len(), 2 * rows(&alone, "links").len());
    assert!(
        !mentions(&both, "more than one device answers"),
        "{:#}",
        both["warnings"]
    );
    let again = call(&app, "topology.get", hosts).await;
    assert_eq!(again["nodes"], alone["nodes"]);
    assert_eq!(again["links"], alone["links"]);
    let layer3 = call(&app, "topology.get", json!({"layer": "l3"})).await;
    assert_eq!(crossing(&layer3), Vec::<&Value>::new());
    assert!(!mentions(&layer3, "shared virtual address"));

    let after = call(&app, "topology.path", question).await;
    assert_eq!(after["also_in"][0]["lab_id"], "branch");
    assert_eq!(but_for_the_offer(after), but_for_the_offer(path));

    // With no real network a question goes to the first lab that can answer
    // it, and says which that is, now that there are two.
    let found = call(&app, "locate.host", json!({"query": HOST_IP})).await;
    assert_eq!(found["network"]["lab_id"], "branch");
    assert_eq!(found["how"][0], "looked in the lab Branch");
    assert_eq!(found["also_in"][0]["lab_id"], "campus");
    store(&app, &branch.core1, vec![(Kind::Arp, vec![])]);
    let found = call(&app, "locate.host", json!({"query": HOST_IP})).await;
    assert_eq!(
        found["network"]["lab_id"], "campus",
        "Branch has not seen it"
    );
    assert_eq!(found["also_in"], json!([]));
    let best = &found["locations"][found["best"].as_u64().unwrap() as usize];
    assert_eq!(best["device_id"], json!(campus.sw1));
}

#[tokio::test]
async fn with_only_a_lab_nothing_is_different() {
    // The same campus, once real and once in a lab, each the only one there
    // is. What is said about the second is what is said about the first.
    let real = app();
    let one = small_campus(&real, REAL);
    let demo = with_labs(CAMPUS).build();
    let other = small_campus(&demo, TWIN);
    let translated = |answer: Value| {
        let mut text = answer.to_string();
        for (id, name) in [
            (&one.core1, "CORE1"),
            (&one.sw1, "SW1"),
            (&one.sw2, "SW2"),
            (&one.r1, "R1"),
            (&other.core1, "CORE1"),
            (&other.sw1, "SW1"),
            (&other.sw2, "SW2"),
            (&other.r1, "R1"),
        ] {
            text = text.replace(id.as_str(), &format!("id of {name}"));
        }
        // The names a lab gives its things, and the times of day.
        text = text.replace("Campus/", "").replace("@campus", "");
        serde_json::from_str::<Value>(&text).expect("still JSON")
    };
    let essence = |graph: Value| {
        let graph = translated(graph);
        let nodes: BTreeSet<String> = rows(&graph, "nodes")
            .iter()
            .map(|node| {
                json!([
                    node["id"],
                    node["name"],
                    node["kind"],
                    node["role"],
                    node["unmanaged"],
                    node["x"],
                    node["y"],
                    node["status"],
                ])
                .to_string()
            })
            .collect();
        let links: BTreeSet<String> = rows(&graph, "links")
            .iter()
            .map(|link| {
                let mut ends = [link["a"].to_string(), link["b"].to_string()];
                ends.sort();
                json!([
                    ends,
                    link["kind"],
                    link["confidence"],
                    link["label"],
                    link["vlans"]
                ])
                .to_string()
            })
            .collect();
        let subnets: Vec<Value> = rows(&graph, "groups")
            .iter()
            .filter(|group| group["kind"] == "subnet")
            .map(|group| json!([group["id"], group["label"]]))
            .collect();
        json!({"nodes": nodes, "links": links, "subnets": subnets, "warnings": graph["warnings"]})
    };
    for params in [
        json!({}),
        json!({"include_endpoints": true}),
        json!({"layer": "l3"}),
    ] {
        assert_eq!(
            essence(call(&demo, "topology.get", params.clone()).await),
            essence(call(&real, "topology.get", params.clone()).await),
            "{params}"
        );
    }

    let without_times = |answer: Value| {
        let mut answer = translated(answer);
        answer["network"] = Value::Null;
        if let Some(at) = answer.get_mut("mac_at") {
            *at = Value::Null;
        }
        for location in answer["locations"].as_array_mut().into_iter().flatten() {
            location["seen_at"] = Value::Null;
        }
        for step in answer["how"].as_array_mut().into_iter().flatten() {
            let text = step.as_str().expect("a sentence");
            *step = json!(text.split(" (collected ").next());
        }
        answer
    };
    for (method, params) in [
        ("topology.path", json!({"from": "SW1", "to": SERVER_IP})),
        ("topology.path", json!({"from": "R1", "to": HOST_IP})),
        ("locate.host", json!({"query": HOST_IP})),
        ("locate.host", json!({"query": HOST_MAC})),
    ] {
        let in_the_lab = call(&demo, method, params.clone()).await;
        assert_eq!(in_the_lab["network"]["lab_id"], "campus");
        assert_eq!(in_the_lab["also_in"], json!([]));
        assert_eq!(
            without_times(in_the_lab),
            without_times(call(&real, method, params.clone()).await),
            "{method} {params}"
        );
    }

    // No box around all there is either.
    for format in ["mermaid", "dot"] {
        let export = call(&demo, "topology.export", json!({"format": format})).await;
        let text = export["text"].as_str().expect("a drawing");
        assert!(text.contains("Campus/SW1"), "{text}");
        assert!(!text.contains("subgraph"), "{text}");
    }
}

// ------------------------------------------------------------ what changed
//
// The clock stands still in these: a second after a change the feature stores
// a snapshot by itself, and here the test says when.

#[tokio::test(start_paused = true)]
async fn a_lab_that_comes_and_goes_is_no_change_in_the_real_network() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    assert!(history::record(&app).await.unwrap());
    let start = history::snapshots(&app).unwrap()[0].at;

    let twin = small_campus(&app, TWIN);
    assert!(history::record(&app).await.unwrap(), "the lab is new");
    let since = json!({"since": start});
    let real = call(&app, "topology.changes", since.clone()).await;
    assert!(real["network"].is_null());
    assert_eq!(real["snapshots"], 1, "{real:#}");
    assert_eq!(real["nodes_added"], json!([]));
    assert_eq!(real["links_added"], json!([]));
    assert_eq!(
        real["also_in"],
        json!([]),
        "its first snapshot is no change"
    );

    // A cable is pulled in the lab.
    store(&app, &twin.sw1, vec![(Kind::Neighbors, vec![])]);
    store(
        &app,
        &twin.core1,
        vec![(
            Kind::Neighbors,
            vec![
                neighbor("Gi1/0/2", "SW2", "Gi1/0/48", "lldp"),
                neighbor("Gi1/0/3", "R1", "Gi0/0", "lldp"),
            ],
        )],
    );
    assert!(history::record(&app).await.unwrap());
    let real = call(&app, "topology.changes", since.clone()).await;
    assert_eq!(real["snapshots"], 1);
    assert_eq!(real["links_removed"], json!([]));
    assert_eq!(
        real["also_in"],
        json!([{"lab_id": "campus", "name": "Campus"}]),
        "and something did change in the lab"
    );
    let mut in_the_lab = since.clone();
    in_the_lab["lab_id"] = json!("campus");
    let lab = call(&app, "topology.changes", in_the_lab).await;
    assert_eq!(lab["network"]["lab_id"], "campus");
    let removed: Vec<&str> = rows(&lab, "links_removed")
        .iter()
        .map(|link| link["signature"].as_str().expect("a signature"))
        .collect();
    assert_eq!(
        removed.len(),
        2,
        "the uplink and the access point: {removed:#?}"
    );
    assert_eq!(
        rows(&lab, "nodes_removed")
            .iter()
            .map(|node| node["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["ap-lobby"]
    );

    // The lab is deleted, and its past with it.
    app.rpc("devices.delete", json!({"ids": twin.ids()}))
        .await
        .expect("the lab's devices are deleted");
    history::record(&app).await.unwrap();
    let kept = history::snapshots(&app).unwrap();
    assert_eq!(kept.len(), 1, "{kept:#?}");
    let real = call(&app, "topology.changes", since).await;
    assert_eq!(real["nodes_removed"], json!([]));
    assert_eq!(real["also_in"], json!([]));
}

#[tokio::test]
async fn a_neighbour_is_known_by_the_name_of_its_node_before_its_lab_was_read_out() {
    let app = with_labs(CAMPUS).build();
    device(&app, "SW2", "10.0.0.2", "access", "HQ");
    let one = lab_device(&app, "campus", "Campus", "SW1", "access");
    let other = lab_device(&app, "campus", "Campus", "SW2", "access");
    // No `facts` yet, so no device has said what it calls itself.
    let row = neighbor("Gi1/0/1", "SW2", "Gi1/0/2", "lldp");
    store(&app, &one, vec![(Kind::Neighbors, vec![row])]);

    let graph = call(&app, "topology.get", json!({})).await;
    let links = rows(&graph, "links");
    assert_eq!(links.len(), 1, "{links:#?}");
    let ends =
        BTreeSet::from([&links[0]["a"]["node"], &links[0]["b"]["node"]].map(Value::to_string));
    assert_eq!(
        ends,
        BTreeSet::from([json!(one), json!(other)].map(|id| id.to_string()))
    );
    assert_eq!(graph["stats"]["unmanaged"], 0, "nobody is drawn twice");
}

#[tokio::test(start_paused = true)]
async fn that_every_real_device_was_taken_out_is_said_of_the_real_network_and_not_by_a_lab() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    small_campus(&app, TWIN);
    history::record(&app).await.unwrap();
    let since = json!({"since": history::snapshots(&app).unwrap()[0].at});
    app.rpc("devices.delete", json!({"ids": real.ids()}))
        .await
        .expect("the devices are deleted");
    history::record(&app).await.unwrap();

    let changes = call(&app, "topology.changes", since).await;
    assert!(changes["network"].is_null(), "{changes:#}");
    let removed: BTreeSet<&str> = rows(&changes, "nodes_removed")
        .iter()
        .filter_map(|node| node["device_id"].as_str())
        .collect();
    assert_eq!(removed, real.ids());

    // Once that is long ago, the lab is all there is to ask about.
    let now = json!({"since": now_ms() + 1_000});
    let changes = call(&app, "topology.changes", now).await;
    assert_eq!(changes["network"]["lab_id"], "campus");
}

#[tokio::test(start_paused = true)]
async fn a_busy_lab_does_not_push_the_past_of_the_real_network_out() {
    let app = with_labs(CAMPUS).build();
    call(
        &app,
        "settings.set",
        json!({"section": "topology", "value": {"max_snapshots": 3}}),
    )
    .await;
    small_campus(&app, REAL);
    history::record(&app).await.unwrap();
    device(&app, "SW9", "10.0.0.9", "access", "HQ");
    history::record(&app).await.unwrap();
    let of = |lab: bool| {
        history::snapshots(&app)
            .unwrap()
            .into_iter()
            .filter(|snapshot| snapshot.lab_id.is_some() == lab)
            .count()
    };
    assert_eq!(of(false), 2);

    let twin = small_campus(&app, TWIN);
    for port in 1..=8 {
        store(
            &app,
            &twin.sw2,
            vec![(
                Kind::Neighbors,
                vec![neighbor("Gi1/0/9", &format!("PROBE{port}"), "Gi0", "lldp")],
            )],
        );
        assert!(history::record(&app).await.unwrap());
    }
    assert_eq!(of(false), 2);
    assert_eq!(of(true), 3, "the lab keeps as many of its own");
}

#[tokio::test(start_paused = true)]
async fn a_snapshot_from_before_the_networks_were_apart_is_taken_apart() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    // As it was stored then: everything in one drawing, the one access point
    // both had seen, and a cable that never was.
    let node =
        |id: &str, name: &str| json!({"id": id, "name": name, "device_id": id, "kind": "switch"});
    let link = |kind: &str, a: &str, a_if: &str, b: &str, b_if: &str| {
        json!({
            "signature": format!("{kind}::{a}|{a_if}::{b}|{b_if}"),
            "a_node": a, "a_name": a, "a_interface": a_if,
            "b_node": b, "b_name": b, "b_interface": b_if,
            "kind": kind, "confidence": "one_sided",
        })
    };
    app.store()
        .put(
            "topology.snapshots",
            "old",
            &json!({
                "id": "old",
                "at": 1_000,
                "nodes": [
                    node(&real.sw1, "SW1"),
                    node(&twin.sw1, "Campus/SW1"),
                    {"id": "u:ap-lobby", "name": "ap-lobby", "kind": "unknown", "unmanaged": true},
                    node("long-gone", "SW0"),
                    node("old-lab-1", "Old/SW1"),
                    node("old-lab-2", "Old/SW2"),
                    {"id": "u:old-phone", "name": "old-phone", "kind": "unknown", "unmanaged": true},
                ],
                "links": [
                    link("cdp", &real.sw1, "GigabitEthernet1/0/20", "u:ap-lobby", "GigabitEthernet0"),
                    link("cdp", &twin.sw1, "GigabitEthernet1/0/20", "u:ap-lobby", "GigabitEthernet0"),
                    link("lldp", &real.sw1, "GigabitEthernet1/0/9", &twin.sw1, "GigabitEthernet1/0/9"),
                    // Of a lab that was deleted since: its devices are not in
                    // the inventory, but a wire of a lab is between them.
                    link("lab", "old-lab-1", "GigabitEthernet0/1", "old-lab-2", "GigabitEthernet0/1"),
                    link("cdp", "old-lab-1", "GigabitEthernet0/2", "u:old-phone", "Port 1"),
                ],
            }),
        )
        .unwrap();
    // The application may end between any two writes of it. What is not
    // written yet is then still in the drawing of everything.
    for refused in ["NEW.id <> 'old'", "NEW.id = 'old'"] {
        let sql = |sql: String| {
            app.store()
                .with(|conn| conn.execute_batch(&sql))
                .expect("the statement runs")
        };
        sql(format!(
            "CREATE TRIGGER stopped BEFORE INSERT ON docs
             WHEN NEW.collection = 'topology.snapshots' AND {refused}
             BEGIN SELECT RAISE(ABORT, 'stopped'); END"
        ));
        assert!(history::snapshots(&app).is_err(), "{refused}");
        sql("DROP TRIGGER stopped".to_string());
    }
    assert_eq!(
        history::snapshots(&app).unwrap().len(),
        2,
        "one of the real network and one of the lab"
    );
    history::record(&app).await.unwrap();

    let names = |changes: &Value, field: &str| -> BTreeSet<String> {
        rows(changes, field)
            .iter()
            .map(|node| node["name"].as_str().expect("a name").to_string())
            .collect()
    };
    let of_the_real = call(&app, "topology.changes", json!({"since": 1_000})).await;
    assert_eq!(of_the_real["snapshots"], 2);
    assert_eq!(
        names(&of_the_real, "nodes_removed"),
        BTreeSet::from(["SW0".to_string()]),
        "no device of the lab was taken out of the real network"
    );
    assert_eq!(
        names(&of_the_real, "nodes_added"),
        BTreeSet::from(["CORE1", "R1", "SW2"].map(String::from))
    );
    assert_eq!(of_the_real["links_removed"], json!([]), "{of_the_real:#}");

    let of_the_lab = call(
        &app,
        "topology.changes",
        json!({"since": 1_000, "lab_id": "campus"}),
    )
    .await;
    assert_eq!(of_the_lab["snapshots"], 2);
    assert_eq!(of_the_lab["nodes_removed"], json!([]), "{of_the_lab:#}");
    assert_eq!(
        of_the_lab["links_removed"],
        json!([]),
        "the access point is still on the same port"
    );
    assert_eq!(
        history::snapshots(&app).unwrap().len(),
        4,
        "taken apart once, and stored that way"
    );
}

// ------------------------------------------------------------ the drawing

fn places(graph: &Value, lab: bool) -> BTreeMap<String, Position> {
    rows(graph, "nodes")
        .iter()
        .filter(|node| node["lab"] == lab)
        .map(|node| {
            let position = serde_json::from_value(json!({
                "x": node["x"], "y": node["y"], "pinned": node["pinned"],
            }));
            (
                node["id"].as_str().expect("an id").to_string(),
                position.expect("a position"),
            )
        })
        .collect()
}

/// Left, top, right and bottom of a drawing, by the centres of its nodes.
fn extent(places: &BTreeMap<String, Position>) -> [f64; 4] {
    let mut extent = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for at in places.values() {
        extent = [
            extent[0].min(at.x),
            extent[1].min(at.y),
            extent[2].max(at.x),
            extent[3].max(at.y),
        ];
    }
    extent
}

fn beside(one: [f64; 4], other: [f64; 4]) -> bool {
    one[2] < other[0] || other[2] < one[0] || one[3] < other[1] || other[3] < one[1]
}

#[tokio::test]
async fn a_lab_is_drawn_beside_the_real_network_and_moves_nothing_in_it() {
    let app = with_labs(TWO_LABS).build();
    small_campus(&app, REAL);
    let mut drawn = BTreeMap::new();
    for algorithm in ["layered", "force", "radial"] {
        let params = json!({"algorithm": algorithm, "save": false, "include_endpoints": true});
        let answer = call(&app, "topology.autolayout", params).await;
        drawn.insert(algorithm, answer["positions"].clone());
    }
    small_campus(&app, TWIN);
    small_campus(&app, BRANCH);
    for (algorithm, alone) in drawn {
        let params = json!({"algorithm": algorithm, "save": false, "include_endpoints": true});
        let answer = call(&app, "topology.autolayout", params).await;
        let positions: BTreeMap<String, Position> =
            serde_json::from_value(answer["positions"].clone()).expect("positions");
        for (id, place) in alone.as_object().expect("positions") {
            assert_eq!(&answer["positions"][id], place, "{algorithm} moved {id}");
        }
        assert_eq!(layout::overlapping(&positions), None, "{algorithm}");
    }

    let graph = call(&app, "topology.get", json!({"include_endpoints": true})).await;
    let of_lab = |lab_id: &str| {
        let part = part_of(&graph, Some(lab_id));
        extent(&places(&part, true))
    };
    let (real, campus, branch) = (
        extent(&places(&graph, false)),
        of_lab("campus"),
        of_lab("branch"),
    );
    assert!(
        beside(real, campus) && beside(real, branch) && beside(campus, branch),
        "real {real:?}, Campus {campus:?}, Branch {branch:?}"
    );
}

#[tokio::test]
async fn a_lab_built_after_the_map_was_arranged_is_drawn_as_a_whole_and_moves_nothing() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    call(
        &app,
        "topology.layout.save",
        json!({"positions": {
            real.core1.as_str(): {"x": 5000.0, "y": 100.0, "pinned": true},
            real.sw1.as_str(): {"x": 4000.0, "y": 700.0},
            real.sw2.as_str(): {"x": 6000.0, "y": 700.0},
            real.r1.as_str(): {"x": 5000.0, "y": -400.0},
            "u:ap-lobby": {"x": 3000.0, "y": 900.0},
        }}),
    )
    .await;
    let alone = call(&app, "topology.get", Value::Null).await;
    let twin = small_campus(&app, TWIN);
    let both = call(&app, "topology.get", Value::Null).await;
    assert_eq!(places(&both, false), places(&alone, false));
    let lab = places(&both, true);
    assert_eq!(lab.len(), 5);
    assert!(
        beside(extent(&places(&both, false)), extent(&lab)),
        "{lab:#?}"
    );
    // A drawing, not a row of leftovers: the core above its access switches.
    assert!(lab[&twin.core1].y < lab[&twin.sw1].y, "{lab:#?}");
}

/// Everything a view has a place for, as it is drawn without any filter.
async fn whole_map(app: &App) -> (BTreeMap<String, Position>, BTreeMap<String, Position>) {
    let graph = call(app, "topology.get", Value::Null).await;
    (places(&graph, false), places(&graph, true))
}

#[tokio::test]
async fn a_lab_arranged_in_a_view_of_it_alone_takes_no_place_from_the_real_network() {
    for algorithm in ["layered", "force", "radial"] {
        let app = with_labs(TWO_LABS).build();
        let real = small_campus(&app, REAL);
        call(&app, "topology.autolayout", json!({})).await;
        let chosen = json!({"positions": {
            real.core1.as_str(): {"x": 900.0, "y": 700.0, "pinned": true},
            "u:ap-lobby": {"x": 1700.0, "y": 40.0},
        }});
        call(&app, "topology.layout.save", chosen).await;
        let campus = small_campus(&app, TWIN);
        let branch = small_campus(&app, BRANCH);
        let (before, _) = whole_map(&app).await;

        // Somebody chose the lab in the list of sites and had it arranged.
        let only_the_lab = json!({"filter": {"lab_id": "campus"}, "algorithm": algorithm});
        call(&app, "topology.autolayout", only_the_lab).await;
        let (after, arranged) = whole_map(&app).await;
        assert_eq!(after, before, "{algorithm}");
        let mut of_campus = arranged.clone();
        of_campus.retain(|id, _| campus.ids().contains(&**id) || id.ends_with("@campus"));
        assert_eq!(of_campus.len(), 5);
        assert!(
            beside(extent(&after), extent(&of_campus)),
            "{algorithm}: {of_campus:#?} is on {after:#?}"
        );

        // The same of a lab that stands there by now: it is not moved either.
        let standing = arranged[&branch.sw1];
        let places = json!({branch.sw1.as_str(): {"x": standing.x, "y": standing.y}});
        call(&app, "topology.layout.save", json!({"positions": places})).await;
        let only_the_lab = json!({"filter": {"lab_id": "campus"}, "algorithm": algorithm});
        call(&app, "topology.autolayout", only_the_lab).await;
        let (last, labs) = whole_map(&app).await;
        assert_eq!(last, before, "{algorithm}");
        assert_eq!(labs[&branch.sw1], standing, "{algorithm}");
        let everything: BTreeMap<String, Position> = last.into_iter().chain(labs).collect();
        assert_eq!(layout::overlapping(&everything), None, "{algorithm}");
    }
}

#[tokio::test]
async fn a_lab_moved_in_a_view_of_it_alone_does_not_end_on_the_real_network() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    call(&app, "topology.autolayout", json!({})).await;
    small_campus(&app, TWIN);
    let (before, _) = whole_map(&app).await;
    // The screen stores every place it shows with the one that was moved.
    let filter = json!({"filter": {"site": "Lab: Campus"}});
    let shown = places(&call(&app, "topology.get", filter.clone()).await, true);
    // Nothing that was deleted since keeps a place from it.
    let free = shown.values().next().expect("a place");
    let gone = json!({
        "long-gone": {"x": free.x, "y": free.y},
        "u:ap-attic@old-lab": {"x": free.x, "y": free.y},
    });
    call(&app, "topology.layout.save", json!({"positions": gone})).await;
    let again = places(&call(&app, "topology.get", filter).await, true);
    assert_eq!(again, shown);
    assert_eq!(shown.len(), 5);
    let alone = with_labs(CAMPUS).build();
    small_campus(&alone, TWIN);
    let (_, as_ever) = whole_map(&alone).await;
    let size = |places: &BTreeMap<String, Position>| {
        let [left, top, right, bottom] = extent(places);
        (right - left, bottom - top)
    };
    assert_eq!(size(&shown), size(&as_ever), "a drawing, not leftovers");
    call(&app, "topology.layout.save", json!({"positions": shown})).await;
    let (after, lab) = whole_map(&app).await;
    assert_eq!(after, before);
    assert!(
        beside(extent(&after), extent(&lab)),
        "{lab:#?} is on {after:#?}"
    );
}

#[tokio::test]
async fn a_lab_with_something_pinned_in_it_is_not_arranged_on_the_real_network() {
    for algorithm in ["layered", "force", "radial"] {
        let app = with_labs(CAMPUS).build();
        small_campus(&app, REAL);
        call(&app, "topology.autolayout", json!({})).await;
        let twin = small_campus(&app, TWIN);
        let (before, _) = whole_map(&app).await;
        // Somebody looks at the lab alone and drags one switch, which the
        // screen pins, and then has the rest arranged around it.
        let filter = json!({"lab_id": "campus"});
        let only_the_lab = json!({"filter": filter});
        let mut shown = places(&call(&app, "topology.get", only_the_lab).await, true);
        let dragged = shown.get_mut(&twin.sw1).expect("the switch is drawn");
        *dragged = Position {
            x: dragged.x + 30.0,
            y: dragged.y + 10.0,
            pinned: true,
        };
        let dragged = *dragged;
        call(&app, "topology.layout.save", json!({"positions": shown})).await;
        let arrange = json!({"filter": filter, "algorithm": algorithm});
        call(&app, "topology.autolayout", arrange).await;

        let (after, lab) = whole_map(&app).await;
        assert_eq!(after, before, "{algorithm}");
        assert_eq!(lab[&twin.sw1], dragged, "{algorithm} moved a pin");
        // The switch was drawn in rows with the others. Arranged in rows again
        // they stay where they were; another arrangement may reach past the
        // switch, between the real cards but on none of them.
        assert!(
            algorithm != "layered" || beside(extent(&after), extent(&lab)),
            "{lab:#?} is on {after:#?}"
        );
        let everything: BTreeMap<String, Position> = after.into_iter().chain(lab).collect();
        assert_eq!(layout::overlapping(&everything), None, "{algorithm}");
    }
}

#[tokio::test]
async fn arranging_a_view_that_finds_nothing_takes_no_place_away() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let chosen = json!({"positions": {
        real.core1.as_str(): {"x": 900.0, "y": 700.0, "pinned": true},
    }});
    call(&app, "topology.layout.save", chosen).await;
    let before = call(&app, "topology.get", Value::Null).await;
    // The lab the view was narrowed to has been deleted since.
    let nothing = json!({"filter": {"lab_id": "campus"}});
    let answer = call(&app, "topology.autolayout", nothing).await;
    assert_eq!(answer["positions"], json!({}));
    let after = call(&app, "topology.get", Value::Null).await;
    assert_eq!(after["nodes"], before["nodes"]);
    assert_eq!(places(&after, false)[&real.core1].x, 900.0);
}

#[tokio::test]
async fn placing_something_in_a_lab_moves_nothing_in_the_real_network() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    let before = call(&app, "topology.get", Value::Null).await;
    let core = places(&before, true)[&twin.core1];
    call(
        &app,
        "topology.layout.save",
        json!({"positions": {twin.core1.as_str(): {"x": core.x + 40.0, "y": core.y}}}),
    )
    .await;
    let after = call(&app, "topology.get", Value::Null).await;
    assert_eq!(places(&after, false), places(&before, false));
    assert_eq!(places(&after, true)[&twin.core1].x, core.x + 40.0);
}

#[tokio::test]
async fn a_new_real_switch_does_not_land_on_a_lab_that_stands_where_it_would_go() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, REAL);
    call(&app, "topology.autolayout", json!({})).await;
    let arranged = places(&call(&app, "topology.get", Value::Null).await, false);
    let new = device(&app, "SW9", "10.0.0.9", "access", "HQ");
    let uplink = neighbor("Gi1/0/48", "CORE1", "Gi1/0/9", "lldp");
    store(&app, &new, vec![(Kind::Neighbors, vec![uplink])]);
    let wanted = places(&call(&app, "topology.get", Value::Null).await, false)[&new];

    let in_the_way = lab_device(&app, "campus", "Campus", "SW1", "access");
    let positions = json!({in_the_way.as_str(): {"x": wanted.x, "y": wanted.y}});
    call(
        &app,
        "topology.layout.save",
        json!({"positions": positions}),
    )
    .await;
    let both = call(&app, "topology.get", Value::Null).await;
    let (mut real, lab) = (places(&both, false), places(&both, true)[&in_the_way]);
    let now = real.remove(&new).expect("the new switch is drawn");
    assert_eq!((lab.x, lab.y), (wanted.x, wanted.y), "nothing placed moves");
    assert!(
        (now.x - lab.x).abs() >= layout::NODE_WIDTH || (now.y - lab.y).abs() >= layout::NODE_HEIGHT,
        "{now:?} is on top of {lab:?}"
    );
    assert_eq!(real, arranged);
}

#[tokio::test]
async fn nothing_is_arranged_on_top_of_what_somebody_pinned_in_another_network() {
    for algorithm in ["layered", "force", "radial"] {
        let app = with_labs(TWO_LABS).build();
        let real = small_campus(&app, REAL);
        let branch = small_campus(&app, BRANCH);
        let campus = small_campus(&app, TWIN);
        let arranged = async || -> BTreeMap<String, Position> {
            let params = json!({"algorithm": algorithm, "save": false});
            let answer = call(&app, "topology.autolayout", params).await;
            serde_json::from_value(answer["positions"].clone()).expect("positions")
        };
        // Right where something of another network is drawn at that moment:
        // two switches of the lab that is drawn last, on the core of the real
        // network and on that of the other lab, and a real one in that lab.
        let mut pinned: BTreeMap<String, Position> = BTreeMap::new();
        for (switch, on) in [
            (&campus.core1, &real.core1),
            (&campus.sw1, &branch.core1),
            (&real.sw2, &branch.sw1),
        ] {
            let place = arranged().await[on];
            pinned.insert(
                switch.clone(),
                Position {
                    pinned: true,
                    ..place
                },
            );
            let params = json!({"positions": pinned});
            call(&app, "topology.layout.save", params).await;
            let after = arranged().await;
            for (id, at) in &pinned {
                assert_eq!(
                    (after[id].x, after[id].y),
                    (at.x, at.y),
                    "{algorithm} moved a pin"
                );
            }
            assert_eq!(
                layout::overlapping(&after),
                None,
                "{algorithm}: {on} is where {switch} was pinned"
            );
        }
    }
}

#[tokio::test]
async fn a_real_network_found_after_the_lab_was_arranged_is_not_drawn_on_top_of_it() {
    let app = with_labs(CAMPUS).build();
    small_campus(&app, TWIN);
    call(&app, "topology.autolayout", json!({})).await;
    let demo = call(&app, "topology.get", Value::Null).await;
    small_campus(&app, REAL);
    let both = call(&app, "topology.get", Value::Null).await;
    assert_eq!(places(&both, true), places(&demo, true));
    assert!(beside(
        extent(&places(&both, false)),
        extent(&places(&both, true))
    ));
}

#[tokio::test]
async fn what_somebody_placed_in_a_lab_before_stays_where_it_was_put() {
    let app = with_labs(CAMPUS).build();
    let twin = small_campus(&app, TWIN);
    // Stored when the access point of a lab had the id a real one has.
    let positions = json!({
        twin.core1.as_str(): {"x": 100.0, "y": 100.0},
        twin.sw1.as_str(): {"x": 100.0, "y": 400.0},
        twin.sw2.as_str(): {"x": 500.0, "y": 400.0},
        twin.r1.as_str(): {"x": 500.0, "y": 100.0},
        "u:ap-lobby": {"x": 77.0, "y": 900.0, "pinned": true},
    });
    call(
        &app,
        "topology.layout.save",
        json!({"positions": positions}),
    )
    .await;
    let graph = call(&app, "topology.get", Value::Null).await;
    let point = node_named(&graph, "ap-lobby")[0].clone();
    assert_eq!(
        (&point["x"], &point["y"], &point["pinned"]),
        (&json!(77.0), &json!(900.0), &json!(true))
    );

    // With a real one there too, it is the real one the id has always meant.
    small_campus(&app, REAL);
    let graph = call(&app, "topology.get", Value::Null).await;
    for point in node_named(&graph, "ap-lobby") {
        assert_eq!(
            point["x"] == json!(77.0),
            point["lab"] == false,
            "{point:#}"
        );
    }
}

#[tokio::test]
async fn the_middle_of_a_radial_drawing_is_the_real_device_of_that_name() {
    let app = with_labs(TWO_LABS).build();
    let real = small_campus(&app, REAL);
    small_campus(&app, TWIN);
    // In this lab an `SW1` is something a device has seen.
    let edge = BRANCH.device(&app, "EDGE", "", "access");
    store(
        &app,
        &edge,
        vec![(
            Kind::Neighbors,
            vec![neighbor("Gi1/0/1", "SW1", "Gi1/0/2", "lldp")],
        )],
    );
    let radial = async |root: &str| {
        let params = json!({"algorithm": "radial", "save": false, "root": root});
        call(&app, "topology.autolayout", params).await["positions"].clone()
    };
    assert_eq!(radial("sw1").await, radial(&real.sw1).await);
    let refused = app
        .rpc(
            "topology.autolayout",
            json!({"algorithm": "radial", "root": "SW77"}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.message, "node `SW77` is not in this view");
}

#[tokio::test]
async fn a_lab_takes_no_outline_off_the_real_sites_in_an_export() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    for (index, name) in ["EAST1", "EAST2"].into_iter().enumerate() {
        let id = device(&app, name, &format!("10.0.9.{index}"), "access", "East");
        store(&app, &id, vec![(Kind::Neighbors, vec![])]);
    }
    let outlines = async |format: &str, close: &str| -> BTreeSet<String> {
        let export = call(&app, "topology.export", json!({"format": format})).await;
        let text = export["text"].as_str().expect("a drawing").to_string();
        ["HQ", "East", "Lab Campus", "Lab: Campus"]
            .into_iter()
            .filter(|label| text.contains(&format!("{label}{close}")))
            .map(String::from)
            .collect()
    };
    let formats = [
        ("svg", "</text>"),
        ("drawio", "\" style=\"rounded=1;whiteSpace"),
    ];
    for (format, close) in formats {
        assert_eq!(
            outlines(format, close).await,
            BTreeSet::from(["East", "HQ"].map(String::from)),
            "{format}"
        );
    }
    let twin = small_campus(&app, TWIN);
    for (format, close) in formats {
        assert_eq!(
            outlines(format, close).await,
            BTreeSet::from(["East", "HQ", "Lab Campus"].map(String::from)),
            "{format}"
        );
    }
    // The formats without positions put the lab in a box.
    let mermaid = call(&app, "topology.export", json!({"format": "mermaid"})).await;
    let text = mermaid["text"].as_str().unwrap();
    assert!(text.contains("subgraph lab0[\"Lab Campus\"]"), "{text}");
    assert_eq!(exports::check_mermaid(text), Ok(12), "{text}");
    let dot = call(&app, "topology.export", json!({"format": "dot"})).await;
    let text = dot["text"].as_str().unwrap();
    assert!(text.contains("subgraph cluster_lab0 {"), "{text}");
    assert!(text.contains("label=\"Lab Campus\";"), "{text}");
    exports::check_dot(text).unwrap_or_else(|err| panic!("{err}: {text}"));

    // Somebody drags the lab over the main building. Outlines that cut each
    // other are not drawn, and the ones to stay are those of the real sites.
    let mut dragged = places(&call(&app, "topology.get", Value::Null).await, false);
    let core = dragged[&real.core1];
    for (index, id) in [&twin.core1, &twin.sw1, &twin.sw2, &twin.r1]
        .into_iter()
        .enumerate()
    {
        let at = Position {
            x: core.x - 95.0 + 190.0 * (index % 2) as f64,
            y: core.y + 50.0 + 60.0 * (index / 2) as f64,
            pinned: false,
        };
        dragged.insert(id.clone(), at);
    }
    call(&app, "topology.layout.save", json!({"positions": dragged})).await;
    for (format, close) in formats {
        assert_eq!(
            outlines(format, close).await,
            BTreeSet::from(["East", "HQ"].map(String::from)),
            "{format}"
        );
    }
}

/// The text nodes of the SVG export.
async fn written(app: &App, params: Value) -> Vec<String> {
    let mut params = params;
    params["format"] = json!("svg");
    let export = call(app, "topology.export", params).await;
    let text = export["text"].as_str().expect("a drawing");
    exports::parse_xml(text).expect("the SVG parses")
}

#[tokio::test]
async fn the_heading_of_an_export_says_how_many_of_its_devices_are_simulated() {
    let app = with_labs(TWO_LABS).build();
    let counts = async |params: Value| {
        let texts = written(&app, params).await;
        let line = texts.into_iter().find(|text| text.contains(" devices"));
        line.expect("a line of counts")
    };
    small_campus(&app, REAL);
    let line = counts(json!({})).await;
    assert!(line.starts_with("4 devices · 4 links · 1 not"), "{line}");
    let campus = small_campus(&app, TWIN);
    let line = counts(json!({})).await;
    assert!(
        line.starts_with("8 devices, 4 of them in the lab Campus · 8 links"),
        "{line}"
    );
    let branch = small_campus(&app, BRANCH);
    let labs: Vec<&str> = campus.ids().into_iter().chain(branch.ids()).collect();
    let line = counts(json!({})).await;
    assert!(
        line.starts_with("12 devices, 8 of them in 2 labs · 12 links"),
        "{line}"
    );
    // Where every device is simulated, one lab or two, there is nothing to
    // tell apart, and somebody trying the demo reads nothing about it.
    let line = counts(json!({"filter": {"lab_id": "campus"}})).await;
    assert!(line.starts_with("4 devices · 4 links · 1 not"), "{line}");
    let line = counts(json!({"filter": {"device_ids": labs}})).await;
    assert!(line.starts_with("8 devices · 8 links"), "{line}");
}

#[tokio::test]
async fn an_export_has_room_for_the_name_of_a_lab_or_cuts_it() {
    const LONG: &str = "Twin of the main building, spring rebuild with the new switches";
    const NAMED: &[(&str, &str)] = &[("twin", LONG)];
    let app = with_labs(NAMED).build();
    let real = device(&app, "CORE1", "10.0.0.1", "core", "HQ");
    store(&app, &real, vec![(Kind::Neighbors, vec![])]);
    let core = lab_device(&app, "twin", LONG, "CORE9", "core");
    lab_device(&app, "twin", LONG, "SW9", "access");
    let wire = neighbor("Gi1/0/1", "SW9", "Gi1/0/48", "lldp");
    store(&app, &core, vec![(Kind::Neighbors, vec![wire])]);

    let export = call(&app, "topology.export", json!({"format": "svg"})).await;
    let svg = export["text"].as_str().expect("a drawing");
    let texts = exports::parse_xml(svg).expect("the SVG parses");
    // The lab's two cards stand one above the other. Its outline is one card
    // wide, which is room for about thirty letters.
    let name = texts.iter().find(|text| text.starts_with("Lab Twin of"));
    let name = name.expect("the name of the outline");
    assert!(name.ends_with('…'), "{name}");
    assert!(name.chars().count() <= 31, "{name}");
    // The line of counts names the lab too, and the drawing is as wide as it.
    let line = texts.iter().find(|text| text.contains(" devices"));
    let line = line.expect("a line of counts").chars().count();
    let width = svg
        .split("width=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next());
    let width: usize = width.expect("a width").parse().expect("a number");
    assert!(width > 6 * line, "{width} for {line} letters");
}

/// A page shows the cameras of a lab beside those it was copied from: each
/// list is asked in its own network, and no address is answered out of the
/// other one.
#[tokio::test]
async fn many_hosts_are_looked_for_in_the_network_they_are_asked_in() {
    let app = with_labs(CAMPUS).build();
    let real = small_campus(&app, REAL);
    let twin = small_campus(&app, TWIN);
    for (lab_id, sw1, sw2) in [
        (None, &real.sw1, &real.sw2),
        (Some("campus"), &twin.sw1, &twin.sw2),
    ] {
        let mut params = json!({"queries": [HOST_MAC, HOST_IP]});
        if let Some(lab_id) = lab_id {
            params["lab_id"] = json!(lab_id);
        }
        let answer = call(&app, "locate.hosts", params).await;
        for row in answer.as_array().unwrap() {
            let best = row["found"]["best"].as_u64().unwrap() as usize;
            let locations = rows(&row["found"], "locations");
            assert_eq!(locations[best]["device_id"], *sw1, "{row:#}");
            assert!(
                locations
                    .iter()
                    .any(|location| location["device_id"] == *sw2),
                "{row:#}"
            );
            let here = if lab_id.is_none() { &real } else { &twin };
            assert!(
                locations
                    .iter()
                    .all(|location| here.ids().contains(location["device_id"].as_str().unwrap())),
                "{lab_id:?}: {row:#}"
            );
        }
    }
    // A lab nobody has is not the real network.
    let answer = asked(
        &app,
        "locate.hosts",
        json!({"queries": [HOST_MAC], "lab_id": "gone"}),
    )
    .await;
    assert!(!answer.to_string().contains(&real.sw1), "{answer:#}");
}
