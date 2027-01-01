//! Changes to real MikroTik routers, from the request to the undo, over SSH.
//!
//! Skips unless `NOCTURNE_ROUTEROS` names routers that may be changed at will
//! (`10.0.0.2,10.0.0.3`) and `NOCTURNE_ROUTEROS_LOGIN` how to log in
//! (`user:password`). Every router is left as it was found; the test fails if
//! it is not.

mod common;

use common::{apply, commands, lab, plan, planned, target_state, undo_of};
use nocturne_app::App;
use nocturne_drivers::routeros::{Config, differences};
use serde_json::{Value, json};

/// What people ask for, every kind of thing that used to go wrong: an item
/// another one names, a rule in the middle of others, one that shares its
/// properties with another, a value the console reads as code, text that is
/// not ASCII.
const WANTED: &str = r#"/interface bridge add name=zz-bridge
/interface vlan add interface=zz-bridge name=zz-vlan60 vlan-id=60
/ip pool add name=zz-pool ranges=10.60.0.10-10.60.0.20
/ip address add address=10.60.0.1/24 interface=zz-vlan60 network=10.60.0.0
/ip dhcp-server network add address=10.60.0.0/24 gateway=10.60.0.1
/ip firewall filter add action=accept chain=zz-chain comment="what? \$5 [x] \D9\85" src-address=10.60.0.0/24
/ip firewall filter add action=drop chain=zz-chain src-address=10.60.0.0/24
/ip firewall filter add action=drop chain=zz-chain
/queue simple add max-limit=10M/20M name=zz-queue target=10.60.0.0/24
"#;

async fn export(app: &App, id: &str) -> String {
    // A preview reads the router and stores what it read.
    app.rpc(
        "changes.preview",
        json!({"device_id": id, "intent": {"type": "intended", "config": "/ip dns set servers=\"\"\n", "exact": false}}),
    )
    .await
    .expect("the router answers");
    let latest = app
        .store()
        .config_latest(id, "running")
        .expect("the store")
        .expect("a version");
    app.store().config_get(latest.id).expect("its text").1
}

async fn exactly(app: &App, id: &str, config: &str) -> Value {
    planned(
        app,
        id,
        json!({"type": "intended", "config": config, "exact": true}),
        json!({"guard_minutes": 0, "verify": {"neighbors": false, "interfaces": false, "ping": []}}),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_real_router_is_changed_checked_and_taken_back() {
    let (Ok(hosts), Ok(login)) = (
        std::env::var("NOCTURNE_ROUTEROS"),
        std::env::var("NOCTURNE_ROUTEROS_LOGIN"),
    ) else {
        eprintln!("skipped: NOCTURNE_ROUTEROS and NOCTURNE_ROUTEROS_LOGIN name no router to try");
        return;
    };
    let (user, password) = login.split_once(':').expect("user:password");
    let lab = lab(&["unused"]).await;
    let app = &lab.app;
    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": "routers", "username": user, "password": password}),
        )
        .await
        .expect("a credential");
    for host in hosts.split(',') {
        let device = app
            .rpc(
                "devices.create",
                json!({"name": host, "address": host, "profile": "mikrotik_routeros", "credential_id": credential["id"]}),
            )
            .await
            .expect("a device");
        let id = device["id"].as_str().unwrap().to_string();
        let before = export(app, &id).await;
        let same = |expected: &str, actual: &str| {
            let found = differences(&Config::read(expected), &Config::read(actual));
            assert!(found.is_empty(), "{host}: {found:#?}");
        };

        let options = json!({"guard_minutes": 0, "verify": {"neighbors": false, "interfaces": false, "ping": []}});
        let change = planned(
            app,
            &id,
            json!({"type": "intended", "config": WANTED, "exact": false}),
            options,
        )
        .await;
        assert_eq!(commands(&change).len(), 9, "{host}: {change:#}");
        let applied = apply(app, &change).await;
        assert_eq!(target_state(&applied), "applied", "{host}: {applied:#}");
        let after = export(app, &id).await;
        assert!(after.contains("zz-queue"), "{host}");

        // Two rules that drop, one of them general: the general one goes.
        let wanted: String = after
            .lines()
            .filter(|line| {
                !(line.contains("action=drop chain=zz-chain") && !line.contains("10.60"))
            })
            .map(|line| format!("{line}\n"))
            .collect();
        let change = exactly(app, &id, &wanted).await;
        assert_eq!(commands(&change).len(), 1, "{host}: {change:#}");
        let removed = apply(app, &change).await;
        assert_eq!(target_state(&removed), "applied", "{host}: {removed:#}");
        same(&wanted, &export(app, &id).await);
        let undo = undo_of(app, removed["id"].as_str().unwrap(), json!([id])).await;
        let undone = apply(app, &undo).await;
        assert_eq!(target_state(&undone), "applied", "{host}: {undone:#}");
        same(&after, &export(app, &id).await);

        // The whole of it is taken back, and the router is what it was.
        let undo = undo_of(app, applied["id"].as_str().unwrap(), json!([id])).await;
        let undone = apply(app, &undo).await;
        assert_eq!(target_state(&undone), "applied", "{host}: {undone:#}");
        same(&before, &export(app, &id).await);
        let nothing = exactly(app, &id, &before).await;
        assert_eq!(
            commands(&nothing),
            Vec::<String>::new(),
            "{host}: {:#}",
            plan(&nothing)
        );
    }
}
