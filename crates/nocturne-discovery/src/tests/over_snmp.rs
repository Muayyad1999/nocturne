//! From a sweep to a switch that is read, where nothing but SNMP answers.
//!
//! The sweep's probes are the scripted ones; what is read afterwards comes
//! from an agent on a loopback socket, whose tables are written by hand. No
//! device type matches either switch: that is the case this is about.

use nocturne_app::testing::snmp::{Announces, COMMUNITY, Mib, Network};
use serde_json::{Value, json};

use super::support::{self, FakeHost};
use crate::probe::SysInfo;

const CAMERA: &str = "3c:ef:8c:10:20:07";
const BRIDGE: u8 = 0x20;

/// A switch of a make no profile knows, with a camera on its second port and
/// `neighbour` on its first.
fn switch(name: &str, neighbour: &Announces<'_>) -> Mib {
    let mut mib = Mib::named(name, "Synthetic 8-port switch");
    mib.port(1, "port1", "Port 1")
        .port(2, "port2", "Port 2")
        .bridge(&[(1, 1), (2, 2)])
        .vlan_database(30, 3)
        .learned(3, CAMERA, 2)
        .neighbour(&[0, 1, 1], neighbour);
    mib
}

fn answers_snmp_alone(name: &str) -> FakeHost {
    FakeHost::alive().snmp(
        COMMUNITY,
        SysInfo {
            sys_descr: Some("Synthetic 8-port switch".into()),
            sys_object_id: Some("1.3.6.1.4.1.99998.1".into()),
            sys_name: Some(name.into()),
            uptime_s: Some(86_400),
        },
    )
}

async fn rows(app: &nocturne_app::App, id: &str, kind: &str) -> Value {
    let stored = app
        .rpc("collect.get", json!({"id": id, "kind": kind}))
        .await
        .unwrap();
    assert_eq!(stored["source"], "snmp", "{kind}: {stored}");
    stored["rows"].clone()
}

#[tokio::test]
async fn a_switch_of_an_unknown_make_is_found_added_read_and_leads_to_the_next() {
    let (lab, probes) = support::lab(&[]).await;
    let app = &lab.app;
    let community = support::snmp_credential(app, "campus-ro", COMMUNITY).await;
    probes
        .host("10.0.0.8", answers_snmp_alone("SW-GATE"))
        .host("10.0.0.9", answers_snmp_alone("SW-NEXT"));
    let network = Network::of(app);
    let _agent = network
        .host(
            "10.0.0.8",
            &switch(
                "SW-GATE",
                &Announces {
                    mac: "02:00:00:00:09:00",
                    name: "SW-NEXT",
                    port: "port8",
                    capabilities: BRIDGE,
                    address: "10.0.0.9",
                    ..Announces::default()
                },
            ),
        )
        .await;

    let (scan_id, _) = support::scan(
        app,
        json!({"targets": "10.0.0.8", "ports": "22,23", "snmp_credential_ids": [community]}),
    )
    .await
    .unwrap();
    let added = app
        .rpc(
            "discovery.add",
            json!({"scan_id": scan_id, "addresses": ["10.0.0.8"]}),
        )
        .await
        .unwrap();
    let id = added["created"][0]
        .as_str()
        .expect("it was added")
        .to_string();
    let device = app.rpc("devices.get", json!({"id": id})).await.unwrap();
    assert_eq!(
        (&device["name"], &device["profile"], &device["transport"]),
        (&json!("SW-GATE"), &json!(""), &json!("none"))
    );

    // Everything there is to read, as the button on its page asks for it.
    let started = app.rpc("collect.run", json!({"id": id})).await.unwrap();
    nocturne_app::jobs::wait(app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    let camera = &rows(app, &id, "mac_table").await[0];
    assert_eq!(
        (&camera["mac"], &camera["interface"], &camera["vlan"]),
        (&json!(CAMERA), &json!("port2"), &json!(30))
    );
    assert_eq!(rows(app, &id, "facts").await[0]["hostname"], "SW-GATE");

    // And a crawl goes on from it by what its agent says of its neighbours.
    let started = app
        .rpc(
            "discovery.crawl",
            json!({"seed_device_ids": [id], "depth": 1, "credential_ids": [community],
                   "use_arp": false}),
        )
        .await
        .unwrap();
    nocturne_app::jobs::wait(app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();
    let hosts = support::hosts(app, started["scan_id"].as_str().unwrap()).await;
    let next = support::host_at(&hosts, "10.0.0.9");
    assert_eq!(next["told_by"]["device_name"], "SW-GATE");
    assert_eq!(next["told_by"]["local_interface"], "port1");
    assert_eq!(next["suggested"]["role"], "switch");
}
