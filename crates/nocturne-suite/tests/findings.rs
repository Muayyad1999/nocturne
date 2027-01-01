//! A finding and its alert, from a cable that is wrong to one that is right,
//! with everything in between as it ships.
//!
//! `nocturne-insights` raises and ends its alerts through methods it knows by
//! name only, and its own tests answer them with a stand-in. What the real
//! monitor makes of them — whether the key that raised an alert is the key
//! that ends it — is asked here, over two simulated switches that really
//! disagree about the duplex of their link, and a repair that goes through
//! the change engine like any other.

use nocturne_suite::{App, AppConfig};
use serde_json::{Value, json};

async fn rpc(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err:?}"))
}

/// Start a job by its method and wait until it has succeeded.
async fn job(app: &App, method: &str, params: Value) -> Value {
    let started = rpc(app, method, params).await;
    let id = started["job_id"].as_str().expect("a job");
    let job = nocturne_app::jobs::wait(app, id).await.expect("it ends");
    assert_eq!(
        job.state,
        nocturne_app::jobs::JobState::Succeeded,
        "{method}: {:?}",
        job.error
    );
    job.result.unwrap_or_default()
}

/// A switch whose uplink has its speed and duplex set by hand.
fn switch(name: &str, duplex: &str) -> String {
    format!(
        "hostname {name}\n\
         interface GigabitEthernet0/1\n switchport mode trunk\n speed 100\n duplex {duplex}\n \
         no shutdown\n"
    )
}

/// The open alerts this feature has raised about duplex.
async fn open_alerts(app: &App) -> Vec<Value> {
    let listed = rpc(app, "alerts.list", json!({"state": "open"})).await;
    let listed = listed.as_array().expect("a list").iter();
    listed
        .filter(|alert| alert["rule_name"] == "insight: duplex_mismatch")
        .cloned()
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_duplex_mismatch_raises_an_alert_and_its_repair_ends_it() {
    let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
    // The scans below are counted, so none may come by itself.
    rpc(
        &app,
        "settings.set",
        json!({"section": "insights", "value": {"auto_scan": false}}),
    )
    .await;
    let lab = rpc(
        &app,
        "labs.import",
        json!({"spec": {
            "name": "Campus",
            "nodes": [
                {"name": "SW1", "model": "switch", "x": 0, "y": 0,
                 "startup_config": switch("SW1", "half")},
                {"name": "SW2", "model": "switch", "x": 200, "y": 0,
                 "startup_config": switch("SW2", "full")},
            ],
            "links": [{
                "a": {"node": "SW1", "interface": "GigabitEthernet0/1"},
                "b": {"node": "SW2", "interface": "GigabitEthernet0/1"},
            }],
        }}),
    )
    .await;
    let lab = rpc(&app, "labs.start", json!({"id": lab["id"]})).await;
    let devices: Vec<&Value> = ["SW1", "SW2"]
        .iter()
        .map(|node| &lab["devices"][node])
        .collect();
    let read = || job(&app, "collect.run", json!({"device_ids": devices}));

    read().await;
    job(&app, "insights.scan", json!({})).await;
    let alerts = open_alerts(&app).await;
    assert_eq!(alerts.len(), 1, "{alerts:#?}");
    let alert = &alerts[0];
    let title = alert["title"].as_str().unwrap_or_default();
    assert!(title.contains("SW1") && title.contains("half"), "{title}");
    let finding = rpc(
        &app,
        "insights.get",
        json!({"id": alert["dedup_key"].as_str().expect("the finding's id")}),
    )
    .await;
    assert_eq!(finding["title"], alert["title"]);

    // Seen again, it is the same alert, and not one more sighting of it.
    job(&app, "insights.scan", json!({})).await;
    assert_eq!(open_alerts(&app).await[0]["count"], 1);

    // The repair, planned, approved as it was planned, and applied.
    let change = rpc(
        &app,
        "changes.create",
        json!({
            "title": "Full duplex on the uplink",
            "targets": [{
                "device_id": devices[0],
                "intent": {"type": "lines", "lines": [
                    "interface GigabitEthernet0/1", "duplex full",
                ]},
            }],
        }),
    )
    .await;
    let change = json!({"id": change["id"]});
    job(&app, "changes.plan", change.clone()).await;
    let planned = rpc(&app, "changes.get", change.clone()).await;
    let target = &planned["targets"][0];
    let name = finding["device"].as_str().expect("a name");
    rpc(
        &app,
        "changes.approve",
        json!({
            "id": change["id"],
            "plan_hashes": [target["plan"]["plan_hash"]],
            "confirm": {name: name},
        }),
    )
    .await;
    job(&app, "changes.apply", change.clone()).await;
    let applied = rpc(&app, "changes.get", change).await;
    assert_eq!(applied["state"], "applied", "{applied:#}");

    // One clean reading is not the end of it, however often it is scanned,
    // and two are.
    read().await;
    for _ in 0..2 {
        job(&app, "insights.scan", json!({})).await;
        assert_eq!(open_alerts(&app).await.len(), 1);
    }
    read().await;
    job(&app, "insights.scan", json!({})).await;
    assert!(open_alerts(&app).await.is_empty());
    let over = rpc(&app, "alerts.get", json!({"id": alert["id"]})).await;
    assert_eq!(over["state"], "resolved");
    assert_eq!(
        over["detail"],
        "The finding is over: two readings in a row did not show it any more."
    );
}
