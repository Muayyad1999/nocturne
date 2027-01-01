//! Deleting by age when the computer's clock has run ahead. There is one
//! clock in a process, so this file holds one test.

mod support;

use nocturne_app::store::LogEntry;
use nocturne_app::testing::{builder_closed_for, confirm_clock};
use pretty_assertions::assert_eq;
use serde_json::json;
use support::*;

const DAY: i64 = 86_400_000;

#[tokio::test]
async fn a_computer_that_runs_ahead_costs_no_line_no_trap_and_no_audit_entry() {
    let dir = tempfile::tempdir().unwrap();
    // It says fifty days have gone by since the last run. That may be a
    // holiday, so it is believed; it may also be a wrong clock, so nothing
    // becomes old by it.
    let lab = lab_with(builder_closed_for(dir.path(), 50), &["SW1"]).await;
    let app = &lab.app;
    let computer = nocturne_app::util::now_ms();
    assert!(nocturne_app::clock::believed().is_ok());
    app.rpc(
        "settings.set",
        json!({"section": "logs", "value": {"retention_days": 30, "max_rows": 1_000}}),
    )
    .await
    .unwrap();

    let entry = |stream: &str, days: i64| LogEntry {
        id: 0,
        ts: computer - days * DAY,
        stream: stream.into(),
        device_id: None,
        severity: Some(6),
        source: "test.before".into(),
        message: format!("{days} days ago"),
        body: None,
    };
    // By the count of the last run these are a day and a month old, and more
    // than a month and the days deleting always waits.
    for stream in ["syslog", "trap", "audit"] {
        for days in [100, 80, 51] {
            app.store().log_append(&entry(stream, days)).unwrap();
        }
    }
    let count = |stream: &str| -> i64 {
        app.store()
            .with(|conn| {
                conn.query_row(
                    "SELECT COUNT(*) FROM logs WHERE stream = ?1 AND source = 'test.before'",
                    [stream],
                    |row| row.get(0),
                )
            })
            .unwrap()
    };
    let pruned = nocturne_logs::ingest::prune_once(app).unwrap();
    assert_eq!(pruned.by_age, 3, "only what the count made old");
    for stream in ["syslog", "trap", "audit"] {
        assert_eq!(count(stream), 2, "{stream}");
    }

    // The disk does not fill meanwhile: the cap counts rows, not days.
    let many: Vec<(&str, &str, i64)> = (0..1_010)
        .map(|index| {
            (
                "<189>1: %SYS-5-CONFIG_I: Configured",
                "127.0.0.1",
                computer - index,
            )
        })
        .collect();
    seed(app, &many);
    let pruned = nocturne_logs::ingest::prune_once(app).unwrap();
    assert!(pruned.by_rows > 0);
    assert_eq!(count("audit"), 2, "and never pushes the audit trail out");

    // Somebody says the date is right: then a month is a month again.
    confirm_clock(app).await;
    nocturne_logs::ingest::prune_once(app).unwrap();
    assert_eq!(count("audit"), 0);
}
