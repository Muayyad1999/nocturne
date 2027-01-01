//! What a person approves is what the device's console takes, letter for
//! letter: a line that could not be typed as it stands is refused before
//! anybody reads a plan of it, with the letter and what it would have done.

mod common;

use common::*;
use nocturne_app::error::AppError;
use nocturne_app::testing::Lab;
use nocturne_changes::ChangeState;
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
        as_typed: Vec::new(),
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
    assert_eq!(target_state(&done), "applied", "{done:#}");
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

#[tokio::test]
async fn a_letter_the_switch_would_take_for_enter_is_refused_with_the_way_out() {
    let lab = lab(&["SW1"]).await;
    let refused = create(
        &lab,
        &["interface GigabitEthernet0/2", "description مكتب علي"],
    )
    .await
    .expect_err("a refusal");
    assert!(
        refused.message.starts_with(
            "`م` (letter 13) cannot be typed on `SW1`: it reads only plain Latin letters, digits and signs, and may take it for Ctrl+E. Write the description in Latin letters."
        ),
        "{}",
        refused.message
    );
    // What a document puts in is named with the sign to write instead.
    let refused = create(
        &lab,
        &[
            "interface GigabitEthernet0/2",
            "description Ali\u{2019}s desk",
        ],
    )
    .await
    .expect_err("a refusal");
    assert!(
        refused.message.contains("A curly apostrophe (letter 16)")
            && refused.message.contains("Write `'` instead."),
        "{}",
        refused.message
    );
    let details = refused.details.unwrap();
    assert_eq!(details["instead"], "'");
    // The whole line as it can be typed, for a person with more than one.
    assert_eq!(details["instead_line"], "description Ali's desk");
    let refused = create(
        &lab,
        &[
            "interface GigabitEthernet0/2",
            "description Ali\u{2019}s caf\u{e9}",
        ],
    )
    .await
    .expect_err("a refusal");
    assert!(
        refused
            .message
            .contains("All of it can be typed as `description Ali's cafe`."),
        "{}",
        refused.message
    );
    // A comment is never sent.
    create(
        &lab,
        &[
            "! مكتب علي",
            "interface GigabitEthernet0/2",
            "description Ali",
        ],
    )
    .await
    .expect("a change");
}

#[tokio::test]
async fn a_letter_in_a_secret_is_refused_without_telling_it() {
    let lab = lab(&["SW1"]).await;
    let refused = create(&lab, &["username admin secret Hunt\u{e9}r2-is-long"])
        .await
        .expect_err("a refusal");
    let said = format!(
        "{} {}",
        refused.message,
        refused.details.clone().unwrap_or_default()
    );
    assert!(
        said.contains("The secret value in this line") && said.contains("`SW1`"),
        "{said}"
    );
    for part in ["Hunt", "r2-is", "\u{e9}", "E9", "letter\":", "instead"] {
        assert!(!said.contains(part), "{part}: {said}");
    }
}

#[tokio::test]
async fn a_line_worked_out_from_an_intended_configuration_is_held_to_the_same() {
    let lab = lab(&["SW1"]).await;
    let refused = lab
        .app
        .rpc(
            "changes.preview",
            json!({
                "device_id": lab.id("SW1"),
                "intent": {"type": "intended", "config": "interface GigabitEthernet0/2\n description caf\u{e9}\n"},
            }),
        )
        .await
        .expect_err("a refusal");
    assert_eq!(refused.code, "invalid");
    assert!(
        refused.message.contains("`\u{e9}` (letter 16)")
            && refused.message.contains("Write `e` instead.")
            && refused
                .message
                .contains("worked out from the configurations: `description caf\u{e9}`"),
        "{}",
        refused.message
    );

    // Of a banner only the line it is about is quoted.
    let refused = lab
        .app
        .rpc(
            "changes.preview",
            json!({
                "device_id": lab.id("SW1"),
                "intent": {"type": "intended", "config": "banner motd ^C\nWelcome\n  caf\u{e9}\n^C\n"},
            }),
        )
        .await
        .expect_err("a refusal");
    assert!(
        refused.message.contains("(letter 6 of line 3)")
            && refused.message.ends_with(": `caf\u{e9}`."),
        "{}",
        refused.message
    );
}

/// `SW1` with a description on a port that came there another way than over
/// its console.
async fn with_a_letter_on_the_device() -> Lab {
    let lab = lab(&["SW1"]).await;
    load(
        &lab,
        "SW1",
        &BASE_CONFIG.replace(" description desk 12", " description caf\u{e9}"),
    );
    lab
}

#[tokio::test]
async fn a_way_back_that_cannot_be_typed_is_said_before_the_approval_and_never_low() {
    let lab = with_a_letter_on_the_device().await;
    let change = planned(
        &lab.app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": ["interface GigabitEthernet0/2", "description till 4"]}),
        json!({}),
    )
    .await;
    let plan = &change["targets"][0]["plan"];
    assert_ne!(plan["risk"]["level"], "low", "{plan:#}");
    let warnings = plan["warnings"].to_string();
    assert!(
        warnings.contains("cannot put this back on `SW1`")
            && warnings.contains(
                "`interface GigabitEthernet0/2 / description caf\u{e9}` (`\u{e9}`, letter 16)"
            ),
        "{warnings}"
    );
    let rollback = plan["rollback"].to_string();
    assert!(!rollback.contains('\u{e9}'), "{rollback}");
    // It can still be approved and applied: the warning was the point.
    let done = apply(&lab.app, &change).await;
    assert_eq!(target_state(&done), "applied", "{done:#}");

    // Nor is the undo of it refused for the one line nobody can edit in it.
    let undo = lab
        .app
        .rpc("changes.rollback", json!({"id": change["id"]}))
        .await
        .unwrap();
    let job = finish(&lab.app, &undo).await;
    assert_eq!(job.error, None, "{job:#?}");
    let undo = lab
        .app
        .rpc("changes.get", json!({"id": undo["change"]["id"]}))
        .await
        .unwrap();
    let plan = &undo["targets"][0]["plan"];
    assert!(!commands(&undo).join(" ").contains('\u{e9}'), "{plan:#}");
    assert!(
        plan["warnings"]
            .to_string()
            .contains("cannot put this back"),
        "{plan:#}"
    );
    assert_ne!(plan["risk"]["level"], "low");
    assert!(
        plan["risk"]["reasons"]
            .to_string()
            .contains("does not put everything back"),
        "{plan:#}"
    );
}

#[tokio::test]
async fn a_line_that_cannot_be_typed_does_not_keep_the_others_from_being_put_back() {
    let lab = with_a_letter_on_the_device().await;
    lab.fake("SW1")
        .with(|state| state.reject.push("storm-control".into()));
    let change = planned(
        &lab.app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": [
            "ntp server 192.0.2.77",
            "interface GigabitEthernet0/2",
            "description till 4",
            "storm-control broadcast level 1",
        ]}),
        json!({}),
    )
    .await;
    let done = apply(&lab.app, &change).await;
    assert_ne!(target_state(&done), "applied", "{done:#}");
    // Refused half way, so the way back is worked out from what the device
    // holds: all of it but the one line.
    let now = lab.fake("SW1").running_config();
    assert!(!now.contains("192.0.2.77"), "{now}");
    let steps = done["targets"][0]["result"]["steps"].to_string();
    assert!(
        steps.contains("cannot put this back on `SW1`") && steps.contains("description caf\u{e9}"),
        "{steps}"
    );
    // And nobody is told that the device is as it was.
    assert_ne!(target_state(&done), "rolled_back", "{done:#}");
}

/// `SW1` with a console on which Ctrl+V makes the next key a letter.
async fn quoting() -> Lab {
    let profile = verified_profile()
        .replace(VERIFIED_PROFILE, "test_ios_quoting")
        .replace("  typing: {", "  typing: {help_as: \"\\x16?\", ");
    let lab = lab_with(&["SW1"], &[profile]).await;
    lab.app
        .rpc(
            "devices.update",
            json!({"id": lab.id("SW1"), "profile": "test_ios_quoting"}),
        )
        .await
        .expect("another device type");
    lab
}

#[tokio::test]
async fn a_question_mark_in_a_description_is_planned_sent_and_verified_as_written() {
    let lab = quoting().await;
    let change = planned(
        &lab.app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": ["interface GigabitEthernet0/2", "description who?"]}),
        json!({}),
    )
    .await;
    assert_eq!(commands(&change)[1], "description who?");
    let done = apply(&lab.app, &change).await;
    assert_eq!(target_state(&done), "applied", "{done:#}");
    assert!(
        lab.fake("SW1")
            .running_config()
            .contains(" description who?\n"),
    );
}

#[tokio::test]
async fn a_plan_older_than_this_is_neither_approved_nor_applied() {
    let lab = lab(&["SW1"]).await;
    let change = planned(
        &lab.app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": ["interface GigabitEthernet0/2", "description till 4"]}),
        json!({}),
    )
    .await;
    let id = change["id"].as_str().unwrap();
    let hash = change["targets"][0]["plan"]["plan_hash"].clone();
    let store = |rollback: bool, state: ChangeState| {
        let mut change = nocturne_changes::db::get(&lab.app, id).unwrap();
        let plan = change.targets[0].plan.as_mut().unwrap();
        let lines = if rollback {
            &mut plan.rollback
        } else {
            &mut plan.commands
        };
        lines[1] = HIDDEN[1].to_string();
        change.state = state;
        change.approval =
            (state == ChangeState::Approved).then(|| nocturne_changes::model::Approval {
                plan_hashes: vec![plan.plan_hash.clone()],
                ..Default::default()
            });
        nocturne_changes::db::save(&lab.app, &mut change).unwrap();
    };
    lab.fake("SW1").clear_seen();
    for rollback in [true, false] {
        store(rollback, ChangeState::Planned);
        let refused = lab
            .app
            .rpc("changes.approve", json!({"id": id, "plan_hashes": [hash]}))
            .await
            .expect_err("a refusal");
        assert_eq!(refused.code, "conflict");
        assert!(
            refused.message.starts_with("Plan `") && refused.message.contains("`^U` (letter 14)"),
            "{}",
            refused.message
        );
        store(rollback, ChangeState::Approved);
        let refused = lab
            .app
            .rpc("changes.apply", json!({"id": id}))
            .await
            .expect_err("a refusal");
        assert!(refused.message.contains("`^U`"), "{}", refused.message);
    }
    assert!(lab.fake("SW1").seen().is_empty());
}

#[tokio::test]
async fn a_banner_over_several_lines_is_one_command_and_its_text_is_kept() {
    let lab = quoting().await;
    // As the built-in template for it renders it, and with a text that
    // would be a comment or another command if it stood alone.
    for (lines, command) in [
        (
            vec!["banner login ^C", "Authorised use only.", "^C"],
            "banner login ^C\nAuthorised use only.\n^C",
        ),
        (
            vec!["banner motd %", "! private", "  # no shutdown?", "%"],
            "banner motd %\n! private\n  # no shutdown?\n%",
        ),
    ] {
        let mut lines = lines;
        lines.push("ntp server 192.0.2.1");
        let change = planned(
            &lab.app,
            &lab.id("SW1"),
            json!({"type": "lines", "lines": lines}),
            json!({}),
        )
        .await;
        assert_eq!(commands(&change), [command, "ntp server 192.0.2.1"]);
    }
    // Something in its text that cannot be typed is said about that line.
    let refused = create(&lab, &["banner login ^C", "Welcome", "caf\u{e9}", "^C"])
        .await
        .expect_err("a refusal");
    let details = refused.details.unwrap();
    assert_eq!(
        (&details["index"], &details["letter"]),
        (&json!(2), &json!(4))
    );
    // A kind of banner this switch does not have: its lines would be run.
    let refused = create(&lab, &["banner exec #", "reload", "#"])
        .await
        .expect_err("a refusal");
    let details = refused.details.unwrap();
    assert_eq!(
        (&details["index"], &details["reason"]),
        (&json!(0), &json!("banner")),
        "{}",
        refused.message
    );
    // Without its end the commands after it would be its text.
    let refused = create(
        &lab,
        &["banner login ^C", "Welcome", "ntp server 192.0.2.1"],
    )
    .await
    .expect_err("a refusal");
    assert!(
        refused.message.contains("does not end where it should"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn a_configuration_saved_on_windows_has_no_enter_key_in_its_lines() {
    let lab = lab(&["SW1"]).await;
    for intent in [
        json!({"type": "intended", "config": "interface GigabitEthernet0/2\r\n\tdescription till 4\r\n"}),
        json!({"type": "lines", "lines": ["interface GigabitEthernet0/2\r\n", "description till 4\r"]}),
    ] {
        let change = planned(&lab.app, &lab.id("SW1"), intent, json!({})).await;
        assert_eq!(
            commands(&change)[..2],
            ["interface GigabitEthernet0/2", "description till 4"]
        );
    }
    // One in the middle of a line is the Enter key.
    let refused = lab
        .app
        .rpc(
            "changes.preview",
            json!({
                "device_id": lab.id("SW1"),
                "intent": {"type": "intended", "config": "hostname x\rreload\n"},
            }),
        )
        .await
        .expect_err("a refusal");
    assert!(
        refused.message.contains("`^M` (letter 11)"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn of_a_device_of_unknown_type_only_a_key_press_is_refused_before_it_is_read() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "devices.update",
            json!({"id": lab.id("SW1"), "profile": "generic"}),
        )
        .await
        .expect("a device nobody has told the type of");
    // Its console may well take this; what it is will be known at planning.
    create(&lab, &["interface GigabitEthernet0/2", "description who?"])
        .await
        .expect("a change");
    let refused = create(&lab, &HIDDEN).await.expect_err("a refusal");
    assert!(refused.message.contains("`^U`"), "{}", refused.message);
}
