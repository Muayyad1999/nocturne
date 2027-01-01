//! Forgetting who had an address when the computer's clock has run ahead.
//! There is one clock in a process, so this file holds one test.

mod common;

use common::Campus;
use nocturne_app::testing::{builder_closed_for, confirm_clock};
use serde_json::json;

#[tokio::test]
async fn a_computer_that_runs_ahead_forgets_no_address_that_was_seen() {
    let dir = tempfile::tempdir().unwrap();
    // The computer says that fifty days have gone by, which may be a holiday
    // and may be a wrong clock.
    let campus = Campus::start_with(builder_closed_for(dir.path(), 50), &["DS1"]).await;
    campus
        .ok(
            "settings.set",
            json!({"section": "ipam", "value": {"arp_stale_days": 30}}),
        )
        .await;
    campus.arp_was_read_days_ago("DS1", 40);
    let synced = campus.ok("ipam.sync", json!({})).await;
    assert_eq!(
        synced["addresses_aged_out"], 0,
        "forty days only by a clock nobody has confirmed"
    );

    confirm_clock(&campus.app).await;
    let synced = campus.ok("ipam.sync", json!({})).await;
    assert!(
        synced["addresses_aged_out"].as_u64().unwrap() > 0,
        "{synced:#}"
    );
}
