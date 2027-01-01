//! What a person approves is what the device's console takes, letter for
//! letter: a line that could not be typed as it stands is refused before
//! anybody reads a plan of it, with the letter and what it would have done.

mod common;

use common::*;
use nocturne_app::error::AppError;
use nocturne_app::testing::Lab;
use serde_json::{Value, json};

/// A change of these lines for `SW1`, as `changes.create` answers it.
async fn create(lab: &Lab, lines: &[&str]) -> Result<Value, AppError> {
    lab.app
        .rpc(
            "changes.create",
            json!({
                "title": "a description",
                "targets": [{"device_id": lab.id("SW1"), "intent": {"type": "lines", "lines": lines}}],
            }),
        )
        .await
}

/// `^U` takes back everything typed before it.
const HIDDEN: [&str; 2] = [
    "interface GigabitEthernet0/2",
    "description x\u{15}do erase startup-config",
];

#[tokio::test]
async fn a_key_press_hidden_in_a_line_is_refused_before_there_is_a_change() {
    let lab = lab(&["SW1"]).await;
    let refused = create(&lab, &HIDDEN).await.expect_err("a refusal");
    assert_eq!(refused.code, "invalid");
    assert!(
        refused.message.contains("`^U` (letter 14)")
            && refused.message.contains("`SW1`")
            && refused
                .message
                .contains("description x^Udo erase startup-config"),
        "{}",
        refused.message
    );
    let details = refused.details.expect("where it is");
    assert_eq!(details["index"], 1);
    assert_eq!(details["letter"], 14);
    assert_eq!(details["character"], "^U");
    assert_eq!(details["code"], "U+0015");
    assert_eq!(details["line"], "description x^Udo erase startup-config");
    let changes = lab.app.rpc("changes.list", json!({})).await.unwrap();
    assert_eq!(changes.as_array().map(Vec::len), Some(0), "{changes}");
    assert!(lab.fake("SW1").seen().is_empty());
}

#[tokio::test]
async fn an_edit_that_brings_a_key_press_in_leaves_the_change_as_it_was() {
    let lab = lab(&["SW1"]).await;
    let change = create(
        &lab,
        &["interface GigabitEthernet0/2", "description till 4"],
    )
    .await
    .unwrap();
    let refused = lab
        .app
        .rpc(
            "changes.update",
            json!({
                "id": change["id"],
                "title": "another title",
                "targets": [{"device_id": lab.id("SW1"), "intent": {"type": "lines", "lines": HIDDEN}}],
            }),
        )
        .await
        .expect_err("a refusal");
    assert!(refused.message.contains("`^U`"), "{}", refused.message);
    let kept = lab
        .app
        .rpc("changes.get", json!({"id": change["id"]}))
        .await
        .unwrap();
    assert_eq!(kept["title"], "a description");
    assert_eq!(
        kept["targets"][0]["intent"]["lines"],
        json!(["interface GigabitEthernet0/2", "description till 4"])
    );
}

#[tokio::test]
async fn a_change_stored_with_a_key_press_in_it_is_not_planned() {
    let lab = lab(&["SW1"]).await;
    let created = create(
        &lab,
        &["interface GigabitEthernet0/2", "description till 4"],
    )
    .await
    .unwrap();
    let id = created["id"].as_str().unwrap();
    // As a version before this one stored it.
    let mut change = nocturne_changes::db::get(&lab.app, id).unwrap();
    change.targets[0].intent = nocturne_changes::Intent::Lines {
        lines: HIDDEN.map(String::from).to_vec(),
    };
    nocturne_changes::db::save(&lab.app, &mut change).unwrap();

    let job = try_job(&lab.app, "changes.plan", json!({"id": id}))
        .await
        .unwrap();
    let error = job.error.expect("a planning that failed");
    assert!(error.contains("`^U` (letter 14)"), "{error}");
    let change = lab.app.rpc("changes.get", json!({"id": id})).await.unwrap();
    assert_eq!(change["state"], "draft");
    assert!(change["targets"][0]["plan"].is_null());
}

#[tokio::test]
async fn a_preview_refuses_a_key_press_without_logging_in() {
    let lab = lab(&["SW1"]).await;
    for intent in [
        json!({"type": "lines", "lines": HIDDEN}),
        json!({"type": "intended", "config": HIDDEN.join("\n ")}),
    ] {
        let refused = lab
            .app
            .rpc(
                "changes.preview",
                json!({"device_id": lab.id("SW1"), "intent": intent}),
            )
            .await
            .expect_err("a refusal");
        assert!(refused.message.contains("`^U`"), "{}", refused.message);
        assert_eq!(refused.details.expect("where it is")["index"], 1);
    }
    assert!(lab.fake("SW1").seen().is_empty());
}

#[tokio::test]
async fn a_tab_between_words_is_a_blank_in_the_plan_and_on_the_device() {
    let lab = lab(&["SW1"]).await;
    let change = planned(
        &lab.app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": ["interface GigabitEthernet0/2", "\tdescription\ttill \t 4"]}),
        json!({}),
    )
    .await;
    // The change itself says what the plan says: nobody approves one text
    // and reads another.
    assert_eq!(
        change["targets"][0]["intent"]["lines"][1],
        " description till 4"
    );
    assert_eq!(
        commands(&change),
        ["interface GigabitEthernet0/2", "description till 4"]
    );
    lab.fake("SW1").clear_seen();
    let done = apply(&lab.app, &change).await;
    assert_eq!(target_state(&done), "verified", "{done:#}");
    let seen = lab.fake("SW1").seen();
    assert!(
        seen.iter().any(|line| line == "description till 4"),
        "{seen:?}"
    );
}

#[tokio::test]
async fn a_secret_is_not_told_by_the_refusal_of_the_line_it_stands_in() {
    let lab = lab(&["SW1"]).await;
    let refused = create(&lab, &["username admin secret Hunter\u{15}2-is-long"])
        .await
        .expect_err("a refusal");
    let said = format!(
        "{} {}",
        refused.message,
        refused.details.clone().unwrap_or_default()
    );
    assert!(said.contains("^U"), "{said}");
    assert!(
        !said.contains("Hunter") && !said.contains("2-is-long"),
        "{said}"
    );
}
