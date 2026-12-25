//! The dead-man switch when something goes wrong with the switch itself, or
//! with the session that has to cancel it — and what the next change on a
//! device makes of one that was left armed.
//!
//! A device whose switch is armed is going to reload. Whatever became of the
//! change, the record has to say so, when, and what a person can do about it;
//! and a session that is lost is not a reason to leave a device half way back.
//! (`tests/failed_rollback.rs` has the rollback that cannot finish, on a lab
//! router whose reload then puts it back.)

mod common;

use common::*;
use nocturne_app::util::now_ms;
use serde_json::{Value, json};

/// A low-risk change to a port.
fn desk_change() -> Value {
    json!({"type": "lines", "lines": [
        "interface GigabitEthernet0/2",
        "description desk 14",
        "exit",
    ]})
}

/// Options that arm the switch and make the change fail its checks once it is
/// in: nothing answers there.
fn doomed() -> Value {
    json!({"guard_minutes": 10, "verify": {"pings": ["192.0.2.7"]}})
}

/// Every step of the first target with its detail, for a failure message.
fn story(change: &Value) -> String {
    let result = &change["targets"][0]["result"];
    let mut out = String::new();
    for step in result["steps"].as_array().cloned().unwrap_or_default() {
        out.push_str(&format!(
            "\n  {} {} — {}",
            step["name"].as_str().unwrap_or_default(),
            if step["ok"] == true { "ok" } else { "FAILED" },
            step["detail"].as_str().unwrap_or_default()
        ));
    }
    out.push_str(&format!("\n  error: {}", result["error"]));
    out
}

fn error_of(change: &Value) -> String {
    change["targets"][0]["result"]["error"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn says(text: &str, wanted: &[&str]) {
    for part in wanted {
        assert!(text.contains(part), "`{part}` is not in: {text}");
    }
}

fn warnings(change: &Value) -> String {
    plan(change)["warnings"].to_string()
}

// --------------------------------------------- a switch that stays armed

/// The rollback put the device back, and then the device would not cancel its
/// reload timer. The record used to say `rolled_back` and why, and nothing of
/// the reload that was still to come: a device in good order went down ten
/// minutes later and nobody had been told.
#[tokio::test]
async fn a_device_put_back_whose_switch_will_not_be_cancelled_is_said_to_reload_all_the_same() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let before = lab.fake("SW1").running_config();
    let change = planned(app, &lab.id("SW1"), desk_change(), doomed()).await;
    lab.fake("SW1").with(|state| {
        state.unreachable.push("192.0.2.7".into());
        state
            .outputs
            .insert("reload cancel".into(), "% Unable to do that now".into());
    });
    let applied = apply(app, &change).await;

    assert_eq!(target_state(&applied), "rolled_back", "{}", story(&applied));
    assert_eq!(lab.fake("SW1").running_config(), before);
    says(
        &error_of(&applied),
        &[
            // Why it was rolled back, first.
            "0%",
            "`SW1` is back as it was before the change",
            "its reload timer could not be cancelled (`reload cancel`: % Unable to do that now)",
            "fires at about ",
            " UTC by Nocturne's clock, 10 minutes after it was armed",
            "`Reload scheduled in 10 minutes`",
            "cancel it by hand (`reload cancel`)",
        ],
    );
    let names = steps(&applied);
    assert_eq!(names.last().map(String::as_str), Some("guard"), "{names:?}");
}

/// A change that passed its checks, on a device that will not cancel its
/// reload timer: the timer takes the change away again. It used to be recorded
/// as applied, with a `save` step that failed.
#[tokio::test]
async fn a_verified_change_the_switch_will_take_away_is_not_recorded_as_applied() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("reload cancel".into(), "% Unable to do that now".into());
    });
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    let applied = apply(app, &change).await;

    assert_eq!(target_state(&applied), "guard_fired", "{}", story(&applied));
    assert_eq!(applied["state"], "failed");
    says(
        &error_of(&applied),
        &[
            "The change is in and passed its checks",
            "its reload timer could not be cancelled (`reload cancel`: % Unable to do that now)",
            "fires at about ",
            "Nothing has been saved, so that takes the change away again",
            "cancel the reload timer by hand (`reload cancel`) and then save the configuration (`write memory`)",
        ],
    );
    assert!(
        !lab.fake("SW1")
            .seen()
            .iter()
            .any(|line| line == "write memory"),
        "saved under an armed switch, the change would outlive the reload"
    );
    // It can be undone like any change that was left on a device.
    let undo = app
        .rpc("changes.rollback", json!({"id": applied["id"]}))
        .await
        .expect("an undo");
    assert_eq!(undo["change"]["undoes"], applied["id"]);
    finish(app, &undo).await;
}

// ------------------------------------------- a session lost on the way out

/// The session dies between the checks and `reload cancel`. Until the switch
/// is off the change has not proved that it leaves the way in open, so it is
/// treated like a session lost during the checks: the switch reached again,
/// the change is undone and the timer cancelled. (It used to read `applied`,
/// with the timer still running.)
#[tokio::test]
async fn a_session_lost_before_the_switch_is_cancelled_undoes_the_change_and_cancels_it() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let before = lab.fake("SW1").running_config();
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    cut_at(&lab, "SW1", "reload cancel", 1, true);
    let applied = apply(app, &change).await;

    assert_eq!(target_state(&applied), "rolled_back", "{}", story(&applied));
    says(
        &error_of(&applied),
        &[
            "the session was lost after the change had passed its checks, before its reload timer was cancelled",
            "`SW1` was reached again and put back as it was",
        ],
    );
    assert_eq!(lab.fake("SW1").running_config(), before);
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, None, "the timer is cancelled");
        assert_eq!(state.reload_cancelled, 1);
        assert!(!state.seen.iter().any(|line| line == "write memory"));
    });
}

/// The same, and the switch does not answer again: its timer is what is left,
/// and the record says when it fires, by both clocks.
#[tokio::test]
async fn a_device_that_goes_silent_before_its_switch_is_cancelled_is_left_to_the_switch() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    cut_at(&lab, "SW1", "reload cancel", 1, false);
    let applied = apply(app, &change).await;

    assert_eq!(target_state(&applied), "guard_fired", "{}", story(&applied));
    let error = error_of(&applied);
    says(
        &error,
        &[
            "before its reload timer was cancelled",
            "`SW1` could not be reached again. Its reload timer fires at about ",
            "10 minutes after it was armed",
            "`Reload scheduled in 10 minutes`",
            "Nothing has been saved, so the device comes back as it was last saved.",
        ],
    );
    assert!(!error.contains(".."), "two sentences run into one: {error}");
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10));
        assert_eq!(state.reload_cancelled, 0);
    });
}

/// A session lost while the change is being undone was the end of it: the
/// device stayed half way back, although it answered again a moment later. It
/// is reached again, and what is left to undo is worked out from what it holds
/// (the plan's own rollback is not sent a second time).
#[tokio::test]
async fn a_session_lost_while_a_change_is_being_undone_is_reached_again_and_the_undo_finished() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let before = lab.fake("SW1").running_config();
    let change = planned(
        app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": [
            "vlan 30",
            "name printers",
            "exit",
            "interface GigabitEthernet0/2",
            "description desk 14",
            "exit",
        ]}),
        // No switch: nothing but the pipeline would put this device back.
        json!({"guard_minutes": 0, "verify": {"pings": ["192.0.2.7"]}}),
    )
    .await;
    lab.fake("SW1")
        .with(|state| state.unreachable.push("192.0.2.7".into()));
    let back = rollback(&change);
    assert!(
        back.contains(&"description desk 12".to_string()),
        "{back:#?}"
    );
    cut_at(&lab, "SW1", "description desk 12", 1, true);
    let applied = apply(app, &change).await;

    assert_eq!(target_state(&applied), "rolled_back", "{}", story(&applied));
    assert_eq!(lab.fake("SW1").running_config(), before);
    says(
        &error_of(&applied),
        &[
            // What was wrong with the change is still the first thing said.
            "0%",
            "Then the session was lost while it was being undone",
            "`SW1` was reached again and put back as it was",
        ],
    );
    assert!(
        story(&applied).contains("working out what is left to undo from what the device holds now"),
        "{}",
        story(&applied)
    );
    assert!(steps(&applied).iter().any(|name| name == "reconnect"));
}

/// Lost a second time, the undo ends there, and the switch is left armed.
#[tokio::test]
async fn a_session_lost_twice_while_a_change_is_being_undone_leaves_the_switch_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let change = planned(app, &lab.id("SW1"), desk_change(), doomed()).await;
    lab.fake("SW1")
        .with(|state| state.unreachable.push("192.0.2.7".into()));
    cut_at(&lab, "SW1", "description desk 12", 2, true);
    let applied = apply(app, &change).await;

    assert_eq!(
        target_state(&applied),
        "rollback_failed",
        "{}",
        story(&applied)
    );
    says(
        &error_of(&applied),
        &[
            "The rollback failed: what `SW1` holds now is not known: the session was lost again while it was being put back",
            "Its reload timer is left armed and fires at about ",
            "Nothing has been saved",
            "Cancel it (`reload cancel`) only once the configuration has been put right by hand",
        ],
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10));
        assert_eq!(state.reload_cancelled, 0);
    });
}

// ----------------------------------------------- the next change on a device

/// A change whose rollback failed left the reload timer running, as it should.
/// The next change on the device — somebody putting it right, through Nocturne
/// — verified, was saved, and the device then reloaded all the same. The plan
/// says that a timer is running, arms its own in its place whatever its risk,
/// and cancels it.
#[tokio::test]
async fn the_next_change_on_a_device_takes_over_a_switch_that_was_left_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = planned(app, &lab.id("SW1"), desk_change(), doomed()).await;
    lab.fake("SW1").with(|state| {
        state.unreachable.push("192.0.2.7".into());
        state.reject.push("desk 12".into());
    });
    let failed = apply(app, &change).await;
    assert_eq!(target_state(&failed), "rollback_failed");
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10));
        state.reject.clear();
    });

    // A low-risk change that asks for no switch gets one.
    let put_right = json!({"type": "lines", "lines": [
        "interface GigabitEthernet0/2",
        "description desk 12",
        "exit",
    ]});
    let next = planned(app, &lab.id("SW1"), put_right.clone(), json!({})).await;
    assert_eq!(plan(&next)["risk"]["level"], "low");
    assert_eq!(
        plan(&next)["guard"]["arm"],
        json!(["reload cancel", "reload in 10"]),
        "the one that is running is taken off first"
    );
    says(
        &warnings(&next),
        &[
            "`test change` left the reload timer of `SW1` armed",
            "it fires at about ",
            "This change cancels it and arms its own",
        ],
    );

    // Told not to arm one, the plan says what that means.
    let without = planned(app, &lab.id("SW1"), put_right, json!({"guard_minutes": 0})).await;
    assert!(plan(&without)["guard"].is_null());
    says(
        &warnings(&without),
        &[
            "arms none of its own",
            "cancel it by hand first (`reload cancel`)",
        ],
    );

    let applied = apply(app, &next).await;
    assert_eq!(target_state(&applied), "applied", "{}", story(&applied));
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, None, "no timer is left on the device");
        assert!(state.saved(), "and the configuration is saved after that");
    });

    // Nothing is said of a timer once it is cancelled.
    let after = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    assert!(plan(&after)["guard"].is_null(), "{}", plan(&after));
    assert!(!warnings(&after).contains("armed"), "{}", warnings(&after));
}

/// A switch whose time has passed has fired: it is not a reason to arm one.
#[tokio::test]
async fn a_switch_whose_time_has_passed_is_not_taken_for_one_that_is_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let guard = |armed_at: i64| {
        json!({"change_id": "c1", "title": "an earlier change", "armed_at": armed_at,
               "guard": {"name": "reload timer", "minutes": 10, "arm": ["reload in 10"],
                         "disarm": ["reload cancel"], "effect": "the device reloads"}})
    };
    for (armed_at, expected) in [
        (now_ms() - 11 * 60_000, false),
        (now_ms() - 9 * 60_000, true),
    ] {
        app.store()
            .put("changes.guards", &lab.id("SW1"), &guard(armed_at))
            .unwrap();
        let change = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
        assert_eq!(
            plan(&change)["guard"].is_object(),
            expected,
            "{}",
            plan(&change)
        );
        assert_eq!(
            warnings(&change).contains("`an earlier change` left"),
            expected,
            "{}",
            warnings(&change)
        );
    }
}

// ------------------------------------------------ what a reload brings back

/// The switch reloads a device into its *saved* configuration. Somebody's
/// unsaved work is in the running one, and would go with the change: the plan
/// says so while it can still be saved, and only when a switch will be armed.
#[tokio::test]
async fn a_plan_that_arms_a_switch_names_the_unsaved_lines_a_reload_would_take_away() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let guarded = json!({"guard_minutes": 10});
    let change = planned(app, &lab.id("SW1"), desk_change(), guarded.clone()).await;
    assert!(
        !warnings(&change).contains("saved"),
        "{}",
        warnings(&change)
    );

    // Typed at the switch and never saved.
    lab.fake("SW1").with(|state| {
        state
            .apply(&["ntp server 192.0.2.99", "snmp-server community N0tSaved RO"])
            .expect("two lines");
    });
    let change = planned(app, &lab.id("SW1"), desk_change(), guarded).await;
    let said = warnings(&change);
    says(
        &said,
        &[
            "What `SW1` runs is not what it has saved",
            "If its reload timer fires it comes back with its saved configuration: without `ntp server 192.0.2.99`",
            "Save the running one before this change",
        ],
    );
    assert!(!said.contains("N0tSaved"), "a secret is not named: {said}");

    let unguarded = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    assert!(
        !warnings(&unguarded).contains("saved"),
        "nothing reloads it: {}",
        warnings(&unguarded)
    );
}
