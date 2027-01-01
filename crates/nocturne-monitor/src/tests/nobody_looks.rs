//! Monitoring switched off for the whole installation: nobody looks, so
//! nothing is known — neither that an alert still holds nor that it is over.

use std::time::Duration;

use serde_json::{Value, json};

use crate::model::AlertState;
use crate::testing::Harness;

async fn switch(harness: &Harness, enabled: bool) {
    harness
        .rpc(
            "settings.set",
            json!({"section": "monitoring", "value": {"enabled": enabled}}),
        )
        .await;
}

async fn off(harness: &Harness) -> Value {
    harness.rpc("alerts.summary", json!({})).await["monitoring_off"].clone()
}

#[tokio::test(start_paused = true)]
async fn switched_off_it_says_since_when_nothing_was_looked_at_and_ends_no_alert() {
    let harness = Harness::new().await;
    harness.only_rule("builtin.device_down").await;
    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.probe.down("10.0.0.1");
    for _ in 0..2 {
        harness.poll_and_evaluate(&device).await;
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    let looked_at = harness.now() - 60_000;
    let open = harness.open_alerts();
    assert_eq!(open.len(), 1);
    assert_eq!(off(&harness).await, Value::Null, "while it is on");

    switch(&harness, false).await;
    crate::scheduler::spawn(&harness.app);
    // The switch comes back, and nobody is there to see it.
    harness.probe.up("10.0.0.1");
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    assert_eq!(
        harness.open_alerts(),
        open,
        "neither counted again nor called over"
    );
    assert_eq!(off(&harness).await, json!({"last_look_at": looked_at}));

    // On again, the next look decides.
    switch(&harness, true).await;
    assert_eq!(off(&harness).await, Value::Null);
    tokio::time::sleep(Duration::from_secs(180)).await;
    assert!(harness.open_alerts().is_empty());
    assert_eq!(
        crate::alerts::get(&harness.app, &open[0].id).unwrap().state,
        AlertState::Resolved
    );
}

#[tokio::test(start_paused = true)]
async fn the_last_look_is_a_service_checks_run_where_that_came_later_and_unknown_where_there_was_none()
 {
    let harness = Harness::new().await;
    harness.silence_rules().await;
    switch(&harness, false).await;
    assert_eq!(off(&harness).await, json!({"last_look_at": null}));

    let device = harness.device("SW1", "10.0.0.1", json!({})).await;
    harness.poll(&device).await;
    let polled = harness.now();
    assert_eq!(off(&harness).await, json!({"last_look_at": polled}));

    tokio::time::sleep(Duration::from_secs(30)).await;
    let check = harness
        .check_on(&device, "ping", json!({"kind": "icmp"}), json!({}))
        .await;
    harness.run_check(&check).await;
    let ran = harness.now();
    assert!(ran > polled);
    assert_eq!(off(&harness).await, json!({"last_look_at": ran}));

    // Polled while this machine's clock was a day ahead: that says nothing
    // about when, and the screens would speak of tomorrow.
    let later = harness.device("SW2", "10.0.0.2", json!({})).await;
    harness.poll(&later).await;
    let changed = harness
        .app
        .store()
        .with(|conn| {
            conn.execute(
                "UPDATE docs SET body = json_set(body, '$.last_poll_at', ?1)
             WHERE collection = ?2 AND id = ?3",
                rusqlite::params![ran + 86_400_000, crate::db::collections::DEVICES, later],
            )
        })
        .unwrap();
    assert_eq!(changed, 1);
    assert_eq!(off(&harness).await, json!({"last_look_at": ran}));
}
