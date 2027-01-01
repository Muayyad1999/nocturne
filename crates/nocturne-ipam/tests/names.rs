//! `ipam.names`: what addresses are called, who says so, and since when.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use nocturne_app::{App, AppResult, collect};
use nocturne_drivers::model::Kind;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// IPAM, and beside it a Discovery that has finished these scans. Counts how
/// often one of them is read.
fn app(scans: Value) -> (App, Arc<AtomicUsize>) {
    let mut builder = nocturne_app::testing::builder();
    nocturne_ipam::init(&mut builder);
    let read = Arc::new(AtomicUsize::new(0));
    let list = scans.clone();
    builder
        .router
        .add("discovery.scans", move |_: App, _: Value| {
            let list = list.clone();
            async move { AppResult::Ok(list) }
        });
    let count = read.clone();
    builder
        .router
        .add("discovery.scan_get", move |_: App, params: Value| {
            count.fetch_add(1, Ordering::SeqCst);
            let scan = scans
                .as_array()
                .unwrap()
                .iter()
                .find(|scan| scan["id"] == params["scan_id"])
                .cloned()
                .expect("a scan that was listed");
            async move {
                AppResult::Ok(json!({"scan": scan, "hosts": scan["hosts"], "total": scan["hosts"].as_array().unwrap().len()}))
            }
        });
    (builder.build(), read)
}

async fn ok(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err}"))
}

fn host(address: &str, name: Option<&str>, at: i64) -> Value {
    json!({"address": address, "hostname": name, "lab_id": null, "found_at": at})
}

#[tokio::test]
async fn a_written_name_comes_before_the_one_of_the_name_service_and_each_says_since_when() {
    let (app, _) = app(json!([{"id": "s1", "finished_at": 9, "hosts": [
        host("10.20.4.14", Some("hr-pc-12.campus.example"), 1_000),
        host("10.20.4.15", Some("reception.campus.example"), 1_001),
        host("10.20.4.16", None, 1_002),
    ]}]));
    let saved = ok(
        &app,
        "ipam.address.save",
        json!({"ip": "10.20.4.14", "hostname": "Payroll", "mac": "00:1b:21:aa:bb:cc"}),
    )
    .await;
    let names = ok(
        &app,
        "ipam.names",
        json!({"ips": ["10.20.4.14", "10.20.4.15", "10.20.4.16"], "macs": []}),
    )
    .await;
    assert_eq!(
        names,
        json!([
            {"ip": "10.20.4.14", "mac": "00:1b:21:aa:bb:cc", "name": "Payroll", "from": "written",
             "at": saved["address"]["record"]["updated_at"].as_i64().or(names[0]["at"].as_i64())},
            {"ip": "10.20.4.15", "name": "reception.campus.example", "from": "dns", "at": 1_001},
        ]),
        "and for 10.20.4.16 nobody has a name, which is no row"
    );
    assert!(names[0]["at"].as_i64().unwrap() > 1_700_000_000_000);
}

#[tokio::test]
async fn a_name_that_is_the_address_or_belongs_to_a_whole_pool_is_none() {
    let (app, _) = app(json!([{"id": "s1", "finished_at": 9, "hosts": [
        host("10.0.7.6", Some("10-0-7-6.pool.example"), 1),
        host("10.0.7.7", Some("pool.example"), 1),
        host("10.0.7.8", Some("POOL.example"), 1),
        host("10.0.7.9", Some("nvr-gate.example"), 1),
    ]}]));
    let names = ok(
        &app,
        "ipam.names",
        json!({"ips": ["10.0.7.6", "10.0.7.7", "10.0.7.8", "10.0.7.9"]}),
    )
    .await;
    assert_eq!(names.as_array().unwrap().len(), 1, "{names}");
    assert_eq!(names[0]["name"], "nvr-gate.example");
}

#[tokio::test]
async fn the_youngest_scan_says_it_and_a_scan_is_read_once() {
    let (app, read) = app(json!([
        {"id": "new", "finished_at": 9, "hosts": [host("10.0.7.9", Some("new-name.example"), 900)]},
        {"id": "old", "finished_at": 5, "hosts": [host("10.0.7.9", Some("old-name.example"), 500)]},
        {"id": "running", "finished_at": null, "hosts": [host("10.0.7.9", Some("half.example"), 999)]},
    ]));
    for _ in 0..3 {
        let names = ok(&app, "ipam.names", json!({"ips": ["10.0.7.9"]})).await;
        assert_eq!(
            names,
            json!([{"ip": "10.0.7.9", "name": "new-name.example", "from": "dns", "at": 900}])
        );
    }
    assert_eq!(
        read.load(Ordering::SeqCst),
        2,
        "a finished scan never changes"
    );
}

#[tokio::test]
async fn a_network_card_leads_to_its_address_and_the_network_says_its_site() {
    let (app, _) = app(json!([]));
    ok(
        &app,
        "ipam.prefix.save",
        json!({"cidr": "10.20.0.0/16", "name": "campus"}),
    )
    .await;
    ok(
        &app,
        "ipam.prefix.save",
        json!({"cidr": "10.20.4.0/24", "name": "cameras", "site": "HQ"}),
    )
    .await;
    let router = ok(
        &app,
        "devices.create",
        json!({"name": "R1", "address": "10.20.0.1", "transport": "none"}),
    )
    .await;
    collect::store(
        &app,
        router["id"].as_str().unwrap(),
        Kind::Arp,
        vec![json!({"ip": "10.20.4.14", "mac": "001b.21aa.bbcc", "interface": "Vlan4"})],
        "cli",
    )
    .unwrap();
    ok(&app, "ipam.sync", json!({})).await;
    let names = ok(
        &app,
        "ipam.names",
        json!({"macs": ["00-1B-21-AA-BB-CC", "00:00:00:00:00:09"]}),
    )
    .await;
    assert_eq!(names.as_array().unwrap().len(), 1, "{names}");
    assert_eq!(names[0]["ip"], "10.20.4.14");
    assert_eq!(names[0].get("name"), None, "nobody has one: {names}");
    assert_eq!(
        names[0]["network"],
        json!({"cidr": "10.20.4.0/24", "site": "HQ"}),
        "the smallest one it is in"
    );
    // Inside a lab the same address is another machine.
    let in_lab = ok(
        &app,
        "ipam.names",
        json!({"ips": ["10.20.4.14"], "lab_id": "twin"}),
    )
    .await;
    assert_eq!(in_lab, json!([]));
}

#[tokio::test]
async fn a_thousand_at_once_and_no_more() {
    let (app, _) = app(json!([]));
    let ips = |count: usize| -> Vec<String> {
        (0..count)
            .map(|n| format!("10.9.{}.{}", n / 250, n % 250 + 1))
            .collect()
    };
    let csv = std::iter::once("ip,hostname,description".to_owned())
        .chain(ips(1_000).iter().map(|ip| format!("{ip},pc-{ip},")))
        .collect::<Vec<_>>()
        .join("\n");
    ok(
        &app,
        "ipam.import",
        json!({"format": "csv", "kind": "addresses", "text": csv, "dry_run": false}),
    )
    .await;
    let started = Instant::now();
    let names = ok(&app, "ipam.names", json!({"ips": ips(1_000)})).await;
    println!("a thousand names in {:?}", started.elapsed());
    assert_eq!(names.as_array().unwrap().len(), 1_000);
    assert_eq!(names[999]["name"], "pc-10.9.3.250");
    let err = app
        .rpc("ipam.names", json!({"ips": ips(999), "macs": ["a", "b"]}))
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("1001"), "{err}");
}
