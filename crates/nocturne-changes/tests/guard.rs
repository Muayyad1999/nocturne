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

// ------------------------------------------- a session lost on the way in

/// The switch takes `reload in 10` and the session dies before it is heard to
/// say so. Nothing of the change was sent — and in ten minutes the switch
/// would reload over nothing, with a record that read "nothing was sent" and
/// said no more. It is reached again and its timer cancelled.
#[tokio::test]
async fn a_switch_whose_answer_was_never_heard_is_cancelled_because_nothing_was_sent() {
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
    cut_after(&lab, "SW1", "reload in 10", 1, true);
    let applied = apply(app, &change).await;

    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_armed, 1, "the switch did take it");
        assert_eq!(state.reload_in, None, "and it is cancelled");
        assert_eq!(state.reload_cancelled, 1);
    });
    assert_eq!(lab.fake("SW1").running_config(), before);
    assert_eq!(target_state(&applied), "failed", "{}", story(&applied));
    says(
        &error_of(&applied),
        &[
            "nothing was sent: the reload timer could not be armed (",
            "`SW1` may have taken the command all the same, so it was cancelled there.",
        ],
    );
}

/// The same, and the switch does not answer again. Whether its timer runs is
/// not known, so it is told as one that does: when it would fire, that
/// nothing is there for it to undo, and how to stop it — and the next plan
/// for the switch knows of it.
#[tokio::test]
async fn a_switch_that_may_have_been_armed_and_does_not_answer_again_is_said_to_reload_perhaps() {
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
    cut_after(&lab, "SW1", "reload in 10", 1, false);
    let applied = apply(app, &change).await;

    lab.fake("SW1")
        .with(|state| assert_eq!(state.reload_in, Some(10), "it does run"));
    assert_eq!(target_state(&applied), "guard_fired", "{}", story(&applied));
    let error = error_of(&applied);
    says(
        &error,
        &[
            "nothing was sent: the reload timer could not be armed (",
            "`SW1` may have taken the command all the same, and that could not be cancelled (the session was lost, ",
            "the device could not be reached again): if it did, the reload timer fires at about ",
            "10 minutes after it was armed",
            "There is nothing for it to undo: cancel it by hand (`reload cancel`) before then, or the device reloads all the same.",
        ],
    );
    assert!(!error.contains(".."), "two sentences run into one: {error}");

    // It answers again, for whoever looks at it next.
    cut_at(&lab, "SW1", "", 0, true);
    let next = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    says(&warnings(&next), &["left the reload timer of `SW1` armed"]);
}

/// A switch that takes two commands and is refused the second: what the first
/// one armed is running, on a device that was not changed.
#[tokio::test]
async fn a_switch_armed_half_way_is_cancelled_because_nothing_was_sent() {
    let profile = format!(
        "{}\nmaturity: verified\n",
        nocturne_app::testing::LAB_IOS
            .replace("id: test_ios", "id: test_ios_two_steps")
            .replace(
                "arm: ['reload in {minutes}']",
                "arm: ['reload in {minutes}', 'reload after {minutes}']"
            )
    );
    assert!(profile.contains("'reload after {minutes}'"), "{profile}");
    let lab = lab_with(&["SW1"], &[profile]).await;
    let app = &lab.app;
    app.rpc(
        "devices.update",
        json!({"id": lab.id("SW1"), "profile": "test_ios_two_steps"}),
    )
    .await
    .expect("the device type");
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    let applied = apply(app, &change).await;

    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_armed, 1, "the first command armed it");
        assert_eq!(state.reload_in, None, "and it is cancelled");
        assert_eq!(state.sessions, 2, "in the session that armed it");
    });
    assert_eq!(target_state(&applied), "failed", "{}", story(&applied));
    says(
        &error_of(&applied),
        &[
            "nothing was sent: the reload timer could not be armed (`reload after 10`: % Invalid input detected at '^' marker.)",
            "so it was cancelled there.",
        ],
    );
}

/// Where an earlier change left the device to its switch, the one that runs
/// there — that one, or this one in its place — is the way back of what it
/// left. It is not cancelled because this change could not be made.
#[tokio::test]
async fn a_switch_an_earlier_change_needs_is_not_cancelled_because_another_could_not_be_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    left_to_its_switch(&lab).await;
    let cancelled = lab.fake("SW1").with(|state| state.reload_cancelled);

    let change = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    cut_after(&lab, "SW1", "reload in 10", 1, true);
    let applied = apply(app, &change).await;

    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10), "still armed");
        assert_eq!(state.reload_cancelled, cancelled, "nobody cancelled it");
    });
    assert_eq!(target_state(&applied), "failed", "{}", story(&applied));
    says(
        &error_of(&applied),
        &[
            "nothing was sent: the reload timer could not be armed (",
            "The reload timer `test change` left armed on `SW1` is not cancelled",
            "fires at about ",
            "at the latest",
        ],
    );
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
    assert!(
        applied["targets"][0]["result"]["after_version_id"].is_null(),
        "what was kept after the checks is not what the change left"
    );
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
            // Nobody heard whether it took the command.
            "If the device did take `reload cancel`, that does not happen and it keeps the change, which is not saved.",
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

/// `SW1` left by a change that failed its checks and could not be put back:
/// half changed, its reload timer running, and the cause then gone.
async fn left_to_its_switch(lab: &nocturne_app::testing::Lab) {
    let change = planned(&lab.app, &lab.id("SW1"), desk_change(), doomed()).await;
    lab.fake("SW1").with(|state| {
        state.unreachable.push("192.0.2.7".into());
        state.reject.push("desk 12".into());
    });
    let failed = apply(&lab.app, &change).await;
    assert_eq!(
        target_state(&failed),
        "rollback_failed",
        "{}",
        story(&failed)
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10));
        state.reject.clear();
    });
}

/// The line that puts `SW1` right again.
fn put_right() -> Value {
    json!({"type": "lines", "lines": [
        "interface GigabitEthernet0/2",
        "description desk 12",
        "exit",
    ]})
}

/// A change whose rollback failed left the reload timer running, as it should.
/// The next change on the device — somebody putting it right, through Nocturne
/// — verified, was saved, and the device then reloaded all the same. The plan
/// says that a timer is running, arms its own in its place whatever its lines
/// are, and cancels it.
#[tokio::test]
async fn the_next_change_on_a_device_takes_over_a_switch_that_was_left_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    left_to_its_switch(&lab).await;

    let next = planned(app, &lab.id("SW1"), put_right(), json!({})).await;
    assert_eq!(
        plan(&next)["risk"]["level"],
        "high",
        "a description, on a device that is waiting for its reload"
    );
    says(
        &plan(&next)["risk"]["reasons"][0].to_string(),
        &["`test change` left the reload timer of this device armed"],
    );
    assert_eq!(
        plan(&next)["guard"]["arm"],
        json!(["reload in 10"]),
        "armed again, it takes the place of the one that is running"
    );
    says(
        &warnings(&next),
        &[
            "`test change` left the reload timer of `SW1` armed",
            "it fires at about ",
            "This change arms its own before it sends anything, which takes the place of that one, and cancels it once it has passed its checks, and saves.",
            "make sure that this change puts it right",
        ],
    );

    // Told not to arm one, the plan says what that means.
    let without = planned(
        app,
        &lab.id("SW1"),
        put_right(),
        json!({"guard_minutes": 0}),
    )
    .await;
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
    assert_eq!(plan(&after)["risk"]["level"], "low");
    assert!(!warnings(&after).contains("armed"), "{}", warnings(&after));
}

/// The next change fails too, and is rolled back: to what the device held
/// before it, which is what the first one left there. Its reload is still the
/// way back, so it is not cancelled with the second change's.
#[tokio::test]
async fn a_second_change_that_is_rolled_back_leaves_the_switch_the_first_one_needs() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    left_to_its_switch(&lab).await;
    let half_way = lab.fake("SW1").running_config();

    // The address still does not answer.
    let second = planned(
        app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": ["ntp server 192.0.2.1"]}),
        json!({"guard_minutes": 20, "verify": {"pings": ["192.0.2.7"]}}),
    )
    .await;
    let second = apply(app, &second).await;
    assert_eq!(target_state(&second), "rolled_back", "{}", story(&second));
    assert_eq!(lab.fake("SW1").running_config(), half_way);
    says(
        &error_of(&second),
        &[
            "`SW1` is back as it was before this change, which is as `test change` left it",
            "Its reload timer is left armed to undo that",
            "20 minutes after it was armed",
            "only once the configuration has been put right by hand",
        ],
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(20), "still armed, by the later one");
        assert_eq!(state.reload_cancelled, 0);
    });
    // And the change after that is told of it.
    let third = planned(app, &lab.id("SW1"), put_right(), json!({})).await;
    says(
        &warnings(&third),
        &["`test change` left the reload timer of `SW1` armed"],
    );
}

/// Somebody has put the device right at its console, as the words asked, and
/// left the timer. It is as it was before the change that failed: a change to
/// it is an ordinary one again, and only has the timer to take away.
#[tokio::test]
async fn a_device_put_right_by_hand_has_nothing_left_for_its_switch_to_undo() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let before = lab.fake("SW1").running_config();
    left_to_its_switch(&lab).await;
    lab.fake("SW1").with(|state| {
        state
            .apply(&["interface GigabitEthernet0/2", "description desk 12"])
            .expect("by hand");
    });
    assert_eq!(lab.fake("SW1").running_config(), before);

    let next = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    assert_eq!(plan(&next)["risk"]["level"], "low");
    assert!(plan(&next)["guard"].is_object());
    says(
        &warnings(&next),
        &[
            "The running configuration is as it was before `test change`, so nothing is left for it to undo.",
        ],
    );
    // Rolled back or applied, the timer goes with it.
    let doomed = planned(app, &lab.id("SW1"), desk_change(), doomed()).await;
    let undone = apply(app, &doomed).await;
    assert_eq!(target_state(&undone), "rolled_back", "{}", story(&undone));
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, None);
        assert_eq!(state.reload_cancelled, 1);
    });
}

/// What the device held before the failed change is not there to compare with
/// any more. That does not say that the device is back.
#[tokio::test]
async fn a_switch_is_still_the_way_back_when_nobody_can_tell_what_it_goes_back_to() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    left_to_its_switch(&lab).await;
    app.store()
        .config_delete_device(&lab.id("SW1"))
        .expect("the versions are gone");
    let next = planned(app, &lab.id("SW1"), put_right(), json!({})).await;
    assert_eq!(plan(&next)["risk"]["level"], "high", "{}", plan(&next));
    let warnings = warnings(&next);
    says(
        &warnings,
        &["From then on nothing takes away what `test change` left on the device"],
    );
    assert!(
        !warnings.contains("nothing is left for it to undo"),
        "{warnings}"
    );
}

/// The reload is the way back a person was told not to take away. Applied by
/// the assistant, which may apply such a change to any other lab device, the
/// next change would cancel it and save what the failed one left.
#[tokio::test]
async fn the_assistant_may_not_change_a_device_that_was_left_to_its_switch() {
    let lab = lab(&["SW1", "SW2"]).await;
    let app = &lab.app;
    app.rpc(
        "settings.set",
        json!({"section": "assistant", "value": {"autonomy": "lab"}}),
    )
    .await
    .expect("the autonomy setting");
    left_to_its_switch(&lab).await;
    lab.fake("SW1").clear_seen();

    let on = |name: &str| {
        let device_id = lab.id(name);
        async move { planned(app, &device_id, put_right(), json!({})).await }
    };
    let refused = app
        .rpc(
            "changes.assistant_apply",
            json!({"id": on("SW1").await["id"]}),
        )
        .await
        .expect_err("a person decides that");
    assert_eq!(refused.code, "forbidden", "{refused}");
    assert_eq!(refused.details.as_ref().unwrap()["needs"], "human_approval");
    says(
        &refused.message,
        &["high risk", "left the reload timer of this device armed"],
    );
    lab.fake("SW1").with(|state| {
        assert_eq!(state.reload_in, Some(10));
        assert!(
            !state.seen.iter().any(|line| line == "configure terminal"),
            "{:?}",
            state.seen
        );
    });

    let started = app
        .rpc(
            "changes.assistant_apply",
            json!({"id": on("SW2").await["id"]}),
        )
        .await
        .expect("a lab device with nothing the matter");
    finish(app, &started).await;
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
            "If the dead-man switch fires, it comes back with its saved configuration: without `ntp server 192.0.2.99`",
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

/// The IOS family prints a certificate by the name of its file in the saved
/// configuration and by its bytes in the running one: every switch with a
/// self-signed certificate would read as one with unsaved changes.
#[tokio::test]
async fn a_certificate_the_device_prints_two_ways_is_not_an_unsaved_change() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let with = |certificate: &str, more: &str| {
        format!(
            "{BASE_CONFIG}crypto pki certificate chain TP-self-signed-1\n certificate self-signed 01{certificate}\n{more}end\n"
        )
    };
    let show = |running: String| {
        lab.fake("SW1").with(|state| {
            state.outputs.insert(
                "show startup-config".into(),
                with(" nvram:IOS-Self-Sig#1.cer", ""),
            );
            state.outputs.insert("show running-config".into(), running);
        });
    };
    let options = json!({"guard_minutes": 10});

    show(with("\n  3082022B 30820194 A0030201\n  \tquit", ""));
    let change = planned(app, &lab.id("SW1"), desk_change(), options.clone()).await;
    assert!(
        !warnings(&change).contains("saved"),
        "{}",
        warnings(&change)
    );

    // Anything else is one.
    show(with(
        "\n  3082022B 30820194 A0030201\n  \tquit",
        "ntp server 192.0.2.99\n",
    ));
    let change = planned(app, &lab.id("SW1"), desk_change(), options).await;
    says(
        &warnings(&change),
        &["comes back with its saved configuration: without `ntp server 192.0.2.99`. Save"],
    );
}

/// A saved configuration that somebody typed or copied to the device, or that
/// another release wrote, differs from the running one in lines nobody
/// changed (`no shutdown`, defaults one of them writes out). To name those as
/// unsaved work would be a false alarm on every such device — every lab that
/// starts from a written configuration is one — so the plan says that it
/// cannot tell, and what to do. The device's own are compared line by line.
#[tokio::test]
async fn a_saved_configuration_the_device_did_not_write_is_not_called_unsaved_work() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let options = json!({"guard_minutes": 10});
    load(&lab, "SW1", &format!("version 15.2\n{BASE_CONFIG}"));
    for saved in [
        // Written by hand.
        format!("{BASE_CONFIG}interface GigabitEthernet0/3\n no shutdown\n"),
        // Saved before the software was upgraded.
        format!("version 12.2\n{BASE_CONFIG}ip subnet-zero\n"),
    ] {
        lab.fake("SW1").with(|state| {
            state.outputs.insert("show startup-config".into(), saved);
        });
        let change = planned(app, &lab.id("SW1"), desk_change(), options.clone()).await;
        assert!(plan(&change)["guard"].is_object(), "{}", plan(&change));
        let said = warnings(&change);
        says(
            &said,
            &[
                "Nocturne cannot tell whether everything `SW1` runs is saved: the software it runs now did not write its saved configuration.",
                "If the dead-man switch fires, the device comes back with the saved one.",
                "Save the running one before this change",
            ],
        );
        assert!(
            !said.contains("runs is not what it has saved")
                && !said.contains("no shutdown")
                && !said.contains("ip subnet-zero"),
            "nobody changed those: {said}"
        );
    }

    lab.fake("SW1").with(|state| {
        state.outputs.insert(
            "show startup-config".into(),
            format!("version 15.2\n{BASE_CONFIG}ntp server 192.0.2.99\n"),
        );
    });
    let change = planned(app, &lab.id("SW1"), desk_change(), options).await;
    says(
        &warnings(&change),
        &["comes back with its saved configuration: with `ntp server 192.0.2.99`. Save"],
    );
}

/// "Nothing is saved" and "I may not see what is saved" are different
/// answers. The first takes the switch away (a reload would bring the device
/// back empty); the second leaves it, and is said.
#[tokio::test]
async fn what_a_device_has_saved_is_empty_only_when_it_says_so() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let options = json!({"guard_minutes": 10});
    let answers = |text: &str| {
        lab.fake("SW1").with(|state| {
            state
                .outputs
                .insert("show startup-config".into(), text.to_string());
        });
    };

    // A configuration without one statement in it is none.
    answers("!\nend\n");
    let change = planned(app, &lab.id("SW1"), desk_change(), options.clone()).await;
    assert!(plan(&change)["guard"].is_null(), "{}", plan(&change));
    says(
        &warnings(&change),
        &["Nothing is saved on `SW1`: its reload timer would bring it back empty"],
    );

    // Command authorization keeps the account from seeing it.
    answers("% Authorization failed.\n");
    let change = planned(app, &lab.id("SW1"), desk_change(), options).await;
    assert!(plan(&change)["guard"].is_object(), "{}", plan(&change));
    says(
        &warnings(&change),
        &[
            "Nocturne could not read what `SW1` has saved (the device rejected `show startup-config`: % Authorization failed.)",
            "and empty if nothing was ever saved: make sure that its configuration is saved before this change",
        ],
    );
}

// --------------------------------- a switch whose time comes meanwhile

/// The way the session goes in these tests: it dies over the second line of
/// the change, and the device is reached again only at the second attempt, two
/// minutes apart.
async fn slow_to_come_back(app: &nocturne_app::App, attempts: u32) {
    app.rpc(
        "settings.set",
        json!({"section": "changes", "value": {
            "reconnect_attempts": attempts, "reconnect_interval_s": 120, "connect_wait_s": 2,
        }}),
    )
    .await
    .expect("settings");
}

/// What the device holds after the reload its switch caused.
fn reloaded(lab: &nocturne_app::testing::Lab) {
    lab.fake("SW1").with(|state| {
        state.load(BASE_CONFIG);
        state.reload_in = None;
    });
}

/// The switch fires while Nocturne is still trying to reach the device, and
/// the device comes back as it was saved. There is no reload left to cancel,
/// and one that says so in the words of a refusal is not "still armed": a
/// person was told to hurry and cancel a reload that had already been.
#[tokio::test]
async fn a_switch_that_fired_while_the_device_was_out_of_reach_is_not_said_to_be_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    slow_to_come_back(app, 2).await;
    let before = lab.fake("SW1").running_config();
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 1}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    lab.fake("SW1").with(|state| {
        state.outputs.insert(
            "reload cancel".into(),
            "% No reload is scheduled, unable to cancel".into(),
        );
    });
    cut_at(&lab, "SW1", "description desk 14", 1, true);
    reloaded(&lab);
    tokio::time::pause();
    let applied = {
        run_job(app, "changes.apply", json!({"id": change["id"]})).await;
        app.rpc("changes.get", json!({"id": change["id"]}))
            .await
            .expect("get")
    };

    assert_eq!(target_state(&applied), "rolled_back", "{}", story(&applied));
    assert_eq!(lab.fake("SW1").running_config(), before);
    let error = error_of(&applied);
    says(&error, &["`SW1` was reached again and put back as it was"]);
    assert!(
        !error.contains("armed") && !error.contains("cancel"),
        "{error}"
    );
    says(
        &story(&applied),
        &["reload timer no longer armed: it was due at about "],
    );
    assert!(
        app.store()
            .get::<Value>("changes.guards", &lab.id("SW1"))
            .unwrap()
            .is_none(),
        "nothing waits there for the next change"
    );
}

/// The same device, which could not be put back either: the reload has been,
/// so it is not "the way back" that is left, and nobody is told to leave it
/// alone.
#[tokio::test]
async fn a_rollback_that_fails_after_the_switch_was_due_does_not_send_a_person_to_wait_for_it() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    slow_to_come_back(app, 2).await;
    let change = planned(
        app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": [
            "interface GigabitEthernet0/2",
            "description desk 14",
            "switchport voice vlan 20",
            "exit",
        ]}),
        json!({"guard_minutes": 1}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    lab.fake("SW1")
        .with(|state| state.reject.push("desk 12".into()));
    cut_at(&lab, "SW1", "switchport voice vlan 20", 1, true);
    tokio::time::pause();
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let applied = app
        .rpc("changes.get", json!({"id": change["id"]}))
        .await
        .expect("get");

    assert_eq!(
        target_state(&applied),
        "rollback_failed",
        "{}",
        story(&applied)
    );
    let error = error_of(&applied);
    says(
        &error,
        &[
            "Its reload timer was due at about ",
            "The device has answered since, so that is over, and nothing has been saved: `SW1` stays like this until somebody puts it right.",
        ],
    );
    assert!(!error.contains("the way back"), "{error}");
}

/// Never reached again, and its time has come and gone: it is not said to be
/// about to fire.
#[tokio::test]
async fn a_switch_whose_time_has_come_is_said_to_have_been_due() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    slow_to_come_back(app, 2).await;
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 1}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    cut_at(&lab, "SW1", "description desk 14", 1, false);
    tokio::time::pause();
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let applied = app
        .rpc("changes.get", json!({"id": change["id"]}))
        .await
        .expect("get");
    assert_eq!(target_state(&applied), "guard_fired", "{}", story(&applied));
    let error = error_of(&applied);
    says(
        &error,
        &["could not be reached again. Its reload timer was due at about "],
    );
    assert!(!error.contains(" fires at "), "{error}");
}

/// The clock of the PC is set back (here: it stands still) while two minutes
/// pass on the device. The time a person is given, and the one kept for the
/// next change, are by the clock as it is now: the device counts its minutes
/// whatever the PC says.
#[tokio::test]
async fn a_clock_that_was_set_while_the_change_ran_does_not_move_the_time_the_switch_fires() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    slow_to_come_back(app, 1).await;
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    cut_at(&lab, "SW1", "description desk 14", 1, false);
    tokio::time::pause();
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let applied = app
        .rpc("changes.get", json!({"id": change["id"]}))
        .await
        .expect("get");
    assert_eq!(target_state(&applied), "guard_fired", "{}", story(&applied));
    let kept: Value = app
        .store()
        .get("changes.guards", &lab.id("SW1"))
        .unwrap()
        .expect("the switch is on record");
    let ago = now_ms() - kept["armed_at"].as_i64().expect("a time");
    assert!(
        (115_000..180_000).contains(&ago),
        "armed two minutes ago by the device, {ago} ms by the record"
    );
}

// ------------------------------- a switch somebody else's change left

/// Two people with a change each for one switch. The first is rolled back and
/// its reload timer will not be cancelled; the second was planned before that,
/// arms none, verifies and is saved — and the switch reloads minutes later
/// with nobody told. Its plan does not hold any more.
#[tokio::test]
async fn a_change_planned_before_a_switch_was_left_armed_is_sent_back_to_planning() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let first = planned(app, &lab.id("SW1"), desk_change(), doomed()).await;
    let second = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    assert!(plan(&second)["guard"].is_null());
    lab.fake("SW1").with(|state| {
        state.unreachable.push("192.0.2.7".into());
        state
            .outputs
            .insert("reload cancel".into(), "% Unable to do that now".into());
    });
    let first = apply(app, &first).await;
    assert_eq!(target_state(&first), "rolled_back", "{}", story(&first));
    lab.fake("SW1").clear_seen();

    let second = apply(app, &second).await;
    assert_eq!(target_state(&second), "failed", "{}", story(&second));
    says(
        &error_of(&second),
        &[
            "`test change` left the reload timer of `SW1` armed: unless somebody has cancelled it since, it fires at about ",
            "planned before that and arms none of its own, so nothing was sent: plan again",
        ],
    );
    assert!(
        !lab.fake("SW1")
            .seen()
            .iter()
            .any(|line| line == "configure terminal" || line == "write memory")
    );

    // Planned again, it knows.
    run_job(app, "changes.plan", json!({"id": second["id"]})).await;
    let again = app
        .rpc("changes.get", json!({"id": second["id"]}))
        .await
        .expect("get");
    assert!(plan(&again)["guard"].is_object(), "{}", plan(&again));
}

/// A person was told of the earlier change's timer and chose to arm none. What
/// the change says at its end says it again: the device does reload.
#[tokio::test]
async fn a_change_that_arms_none_says_at_its_end_that_the_earlier_switch_still_fires() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    left_to_its_switch(&lab).await;
    let options = json!({"guard_minutes": 0, "verify": {"pings": ["192.0.2.7"]}});
    let line = || json!({"type": "lines", "lines": ["ntp server 192.0.2.1"]});

    let undone = planned(app, &lab.id("SW1"), line(), options.clone()).await;
    let undone = apply(app, &undone).await;
    assert_eq!(target_state(&undone), "rolled_back", "{}", story(&undone));
    says(
        &error_of(&undone),
        &[
            "`SW1` is back as it was before this change",
            "The reload timer `test change` left armed on `SW1` was not cancelled",
            "it fires at about ",
        ],
    );

    let stuck = planned(app, &lab.id("SW1"), line(), options).await;
    lab.fake("SW1")
        .with(|state| state.reject.push("no ntp server".into()));
    let stuck = apply(app, &stuck).await;
    assert_eq!(target_state(&stuck), "rollback_failed", "{}", story(&stuck));
    let error = error_of(&stuck);
    says(
        &error,
        &[
            "This change armed no dead-man switch and nothing has been saved",
            "The reload timer `test change` left armed on `SW1` was not cancelled",
        ],
    );
    assert!(
        !error.contains("stays like this"),
        "it does not: it reloads: {error}"
    );
}

/// A switch that refuses to be armed again: the earlier change's is still
/// running, and still on record for whoever comes next.
#[tokio::test]
async fn a_switch_that_is_refused_leaves_the_earlier_one_on_record() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    left_to_its_switch(&lab).await;
    let next = planned(app, &lab.id("SW1"), put_right(), json!({})).await;
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("reload in 10".into(), "% Unable to do that now".into());
    });
    let applied = apply(app, &next).await;
    assert_eq!(target_state(&applied), "failed", "{}", story(&applied));
    let after = planned(app, &lab.id("SW1"), put_right(), json!({})).await;
    says(
        &warnings(&after),
        &["`test change` left the reload timer of `SW1` armed"],
    );
}

/// And where there was no earlier one, there is none: the next change must
/// not be told of a reload that nobody asked the device for.
#[tokio::test]
async fn a_switch_that_is_refused_is_not_one_that_was_left_armed() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = planned(
        app,
        &lab.id("SW1"),
        desk_change(),
        json!({"guard_minutes": 10}),
    )
    .await;
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("reload in 10".into(), "% Unable to do that now".into());
    });
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "failed", "{}", story(&applied));
    let after = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    assert!(!warnings(&after).contains("armed"), "{}", warnings(&after));
    assert_eq!(plan(&after)["risk"]["level"], "low");
}

// --------------------------------- no switch, and the way in is gone

/// The change passes its configuration check and then cuts the way in, while
/// the neighbours are read. A read that fails only says "not run", so the
/// change read `applied` on a switch nobody could reach any more.
#[tokio::test]
async fn a_session_lost_during_the_checks_is_not_a_change_that_passed_them() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let before = lab.fake("SW1").running_config();
    for (reachable, state) in [(true, "rolled_back"), (false, "failed")] {
        let change = planned(
            app,
            &lab.id("SW1"),
            desk_change(),
            json!({"guard_minutes": 0, "save": false}),
        )
        .await;
        // Read once before the change, and once after it.
        cut_at_later(&lab, "SW1", "show cdp neighbors detail", 1, reachable);
        let applied = apply(app, &change).await;
        assert_eq!(target_state(&applied), state, "{}", story(&applied));
        says(
            &error_of(&applied),
            &["the session was lost while the change was being checked"],
        );
        if reachable {
            assert_eq!(lab.fake("SW1").running_config(), before);
            continue;
        }
        // It may hold the change, so once it answers the way back is a click
        // away. It used to be refused: "the change did not leave it changed".
        assert!(
            lab.fake("SW1")
                .running_config()
                .contains("description desk 14")
        );
        says(&error_of(&applied), &["Roll back…"]);
        cut_at(&lab, "SW1", "", 0, true);
        let undo = undo_of(app, applied["id"].as_str().unwrap(), json!([])).await;
        assert!(
            commands(&undo).contains(&"description desk 12".to_string()),
            "{:?}",
            commands(&undo)
        );
    }
}

/// A device that failed before anything was sent to it has nothing to undo.
#[tokio::test]
async fn a_device_nothing_was_sent_to_is_not_offered_a_way_back() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    lab.fake("SW1").with(|state| {
        state.apply(&["ntp server 192.0.2.9"]).expect("by hand");
    });
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "failed", "{}", story(&applied));
    let refused = app
        .rpc("changes.rollback", json!({"id": applied["id"]}))
        .await
        .expect_err("nothing was sent");
    assert_eq!(refused.code, "invalid");
}

// ------------------------------------------- a change that is not saved

/// The change is good and the device will not save it. Applied is what it is,
/// and it used to say no more: the next restart takes the change away, and the
/// only trace was a step in a list.
#[tokio::test]
async fn a_change_the_device_will_not_save_says_that_a_restart_takes_it_away() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let change = planned(app, &lab.id("SW1"), desk_change(), json!({})).await;
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("write memory".into(), "% Unable to write to NVRAM".into());
    });
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{}", story(&applied));
    says(
        &error_of(&applied),
        &[
            "could not be saved (% Unable to write to NVRAM): `SW1` loses it when it restarts",
            "Save the configuration by hand (`write memory`).",
        ],
    );

    // And where the session dies over it, nobody knows.
    lab.fake("SW1").with(|state| state.outputs.clear());
    let change = planned(
        app,
        &lab.id("SW1"),
        json!({"type": "lines", "lines": ["ntp server 192.0.2.1"]}),
        json!({}),
    )
    .await;
    cut_after(&lab, "SW1", "write memory", 1, true);
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{}", story(&applied));
    says(&error_of(&applied), &["whether it is saved is not known"]);

    // One that is saved has nothing to say.
    cut_at(&lab, "SW1", "", 0, true);
    let change = planned(app, &lab.id("SW1"), put_right(), json!({})).await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "applied");
    assert_eq!(error_of(&applied), "");
}
