//! The shift handover through `App::rpc`: what a period holds, whose doing a
//! configuration change was, who wrote a handover and who took it over, and
//! what it does when a source is missing. A whole night on one sheet is in
//! `tests/night.rs`.

mod common;

use common::{
    With, alert, audited, backdate, backup_at, change, fixture, lab, planned_change, reachability,
    resolved, rpc, take_alert, wrote,
};
use nocturne_app::App;
use nocturne_app::util::now_ms;
use nocturne_ops::timefmt::Zone;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 3_600_000;

fn utc() -> Zone {
    Zone::resolve(Some(0)).unwrap()
}

/// What is written in the very millisecond in which a handover is made
/// belongs to the next one. Nobody types that fast; a test does.
async fn a_moment_later() {
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
}

/// A line of a sheet as somebody whose clock is `zone` reads it.
fn words(line: &Value, zone: &Zone) -> String {
    line["parts"]
        .as_array()
        .expect("a line has parts")
        .iter()
        .map(|part| match part["text"].as_str() {
            Some(text) => text.to_string(),
            None => {
                let at = part["at"].as_i64().expect("a moment");
                if part["day"] == json!(true) {
                    zone.datetime(at)
                } else {
                    zone.time(at)
                }
            }
        })
        .collect()
}

/// The lines of one section of a handover's sheet; empty when it has none.
fn section(handover: &Value, id: &str) -> Vec<Value> {
    handover["sheet"]["sections"]
        .as_array()
        .expect("a handover has its sheet")
        .iter()
        .find(|section| section["id"] == json!(id))
        .map(|section| section["lines"].as_array().cloned().unwrap_or_default())
        .unwrap_or_default()
}

fn told(handover: &Value, id: &str) -> Vec<String> {
    section(handover, id)
        .iter()
        .map(|line| words(line, &utc()))
        .collect()
}

async fn refused(app: &App, method: &str, params: Value) -> nocturne_app::AppError {
    match app.rpc(method, params).await {
        Ok(answer) => panic!("`{method}` should have refused, and answered {answer}"),
        Err(err) => err,
    }
}

fn audit_messages(audit: &Value) -> Vec<String> {
    audit["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["message"].as_str().unwrap().to_string())
        .collect()
}

// ------------------------------------------------------------ what it holds

#[tokio::test]
async fn the_handover_is_the_shift_and_only_the_shift() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let now = now_ms();
    let since = now - 8 * HOUR;
    let until = now;

    // Inside the shift.
    fixture(app).alerts.lock().extend([
        resolved(
            alert("inside-resolved", &one, "high", since + HOUR),
            since + HOUR + 60_000,
            since + 2 * HOUR,
        ),
        alert("inside-open", &two, "critical", since + 3 * HOUR),
        // Before the shift, still open, and silent ever since: not "fired on
        // my shift", but certainly still open. The alert list does not have
        // it when it is asked what was heard since the shift began.
        alert("before-open", &one, "medium", since - 5 * HOUR),
        // Entirely before the shift.
        resolved(
            alert("before-done", &one, "low", since - 6 * HOUR),
            since - 6 * HOUR,
            since - 5 * HOUR,
        ),
    ]);
    fixture(app).changes.lock().extend([
        change(
            "in-applied",
            "Shut Gi0/3",
            "applied",
            &one,
            since,
            since + HOUR,
        ),
        change(
            "in-failed",
            "Add VLAN 9",
            "failed",
            &two,
            since + HOUR,
            since + 2 * HOUR,
        ),
        // Finished before the shift began.
        change(
            "before",
            "Old work",
            "applied",
            &one,
            since - 3 * HOUR,
            since - 2 * HOUR,
        ),
    ]);
    fixture(app).config_devices.lock().extend([
        json!({"device_id": one, "name": "SW1", "versions": 2,
               "last_error": "authentication failed"}),
        json!({"device_id": two, "name": "SW2", "versions": 1}),
    ]);

    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": until}),
    )
    .await;

    assert_eq!(handover["period"], json!({"since": since, "until": until}));
    assert_eq!(handover["alerts"]["fired"], 2, "only the two inside");
    assert_eq!(handover["alerts"]["resolved"], 1);
    let open: Vec<&str> = handover["alerts"]["still_open"]
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| alert["id"].as_str().unwrap())
        .collect();
    assert_eq!(open.len(), 2, "{open:?}");
    assert!(open.contains(&"inside-open") && open.contains(&"before-open"));

    let applied: Vec<&str> = handover["changes"]["applied"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        applied,
        ["in-applied"],
        "the one before the shift is not mine"
    );
    assert_eq!(
        handover["changes"]["failed_or_rolled_back"][0]["id"],
        "in-failed"
    );

    // Backups that failed come from the configuration feature, which is the
    // only thing that knows a backup was attempted and did not work.
    assert_eq!(handover["backups"]["failed"].as_array().unwrap().len(), 1);
    assert_eq!(handover["backups"]["failed"][0]["device"], "SW1");
    assert_eq!(
        handover["backups"]["failed"][0]["error"],
        "authentication failed"
    );
    assert_eq!(handover["unavailable"], json!([]));
    assert_eq!(handover["notes"], "");
    assert!(
        handover.get("last").is_none(),
        "there was no handover before this one: {handover}"
    );

    // Two consecutive handovers share no item and leave no gap.
    let earlier = rpc(
        app,
        "handover.generate",
        json!({"since": since - 8 * HOUR, "until": since}),
    )
    .await;
    assert_eq!(earlier["alerts"]["fired"], 2, "the two before the shift");
    let open: Vec<&str> = earlier["alerts"]["still_open"]
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| alert["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        open,
        ["before-open"],
        "what began after that shift is nothing it can hand over"
    );
    let earlier_applied: Vec<&str> = earlier["changes"]["applied"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["id"].as_str().unwrap())
        .collect();
    assert_eq!(earlier_applied, ["before"]);

    assert_eq!(
        app.rpc("handover.generate", json!({"since": until, "until": since}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[tokio::test]
async fn a_reload_that_takes_a_change_away_is_not_told_as_somebody_on_the_console() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let now = now_ms();
    let ago = |minutes: i64| now - minutes * MINUTE;
    let before = backup_at(app, &one, "hostname SW1\n", "scheduled", ago(50));
    let after = backup_at(app, &one, "hostname SW1\nvlan 20\n", "post-change", ago(20));
    // It is in and passed its checks, and the device would not cancel its
    // reload timer.
    let mut left = wrote(
        change("c1", "Add VLAN 20", "failed", &one, ago(22), ago(20)),
        before,
        Some(after),
    );
    left["targets"][0]["result"]["state"] = json!("guard_fired");
    fixture(app).changes.lock().push(left);

    let told = async || -> Vec<String> {
        let handover = rpc(app, "handover.generate", json!({"since": now - HOUR})).await;
        section(&handover, "changes")
            .iter()
            .map(|line| words(line, &utc()))
            .collect()
    };
    let armed = "SW1 was changed (+1 −0 lines) by Add VLAN 20, and its dead-man switch \
                 takes it back"
        .to_string();
    let read = told().await;
    assert!(
        read.contains(&armed) && read.contains(&"Add VLAN 20 failed (CHG-42)".to_string()),
        "the change is listed, and that it will go away is said as well: {read:#?}"
    );

    // The timer fired, and the next backup finds what was there before.
    backup_at(app, &one, "hostname SW1\n", "scheduled", ago(5));
    let read = told().await;
    assert!(
        !read
            .iter()
            .any(|line| line.contains("by hand") || line.contains("takes it back")),
        "nobody was on the console, and it is over: {read:#?}"
    );
    for line in [
        "SW1 was changed (+1 −0 lines) by Add VLAN 20, which was taken back since",
        "SW1 was changed (+0 −1 lines) by Add VLAN 20, whose dead-man switch put back what was \
         there before",
    ] {
        assert!(read.contains(&line.to_string()), "{line}: {read:#?}");
    }
}

#[tokio::test]
async fn a_reload_that_brings_back_something_else_leaves_open_whose_doing_it_was() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let now = now_ms();
    let ago = |minutes: i64| now - minutes * MINUTE;
    let before = backup_at(app, &one, "hostname SW1\nvlan 10\n", "scheduled", ago(50));
    let after = backup_at(
        app,
        &one,
        "hostname SW1\nvlan 10\nvlan 20\n",
        "post-change",
        ago(20),
    );
    let mut left = wrote(
        change("c1", "Add VLAN 20", "failed", &one, ago(22), ago(20)),
        before,
        Some(after),
    );
    left["targets"][0]["result"]["state"] = json!("guard_fired");
    fixture(app).changes.lock().push(left);
    // What was running before had never been saved on the device.
    backup_at(app, &one, "hostname SW1\n", "scheduled", ago(5));

    let handover = rpc(app, "handover.generate", json!({"since": now - HOUR})).await;
    let read = told(&handover, "changes");
    assert!(
        read.iter().any(|line| line.contains(
            "is not known (the dead-man switch of the change “Add VLAN 20” was left armed and may \
             have put it back)"
        )),
        "{read:#?}"
    );
    assert!(
        !read.iter().any(|line| line.contains("by hand")),
        "{read:#?}"
    );
}

/// A job that ended at `at`, as the core keeps it.
fn job(app: &App, id: &str, state: &str, at: i64, more: Value) {
    let mut job = json!({
        "id": id, "kind": "config.backup", "title": format!("Backup {id}"), "state": state,
        "origin": "schedule", "started_at": at - MINUTE, "finished_at": at,
    });
    for (key, value) in more.as_object().unwrap() {
        job[key] = value.clone();
    }
    app.store().put("jobs", id, &job).unwrap();
}

#[tokio::test]
async fn a_job_that_failed_for_some_devices_is_told_in_its_own_words_after_those_that_did_nothing()
{
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let now = now_ms();
    let both = json!([one, two]);
    job(
        app,
        "some",
        "succeeded",
        now - 10 * MINUTE,
        json!({"device_ids": both, "failed": [two], "message": "1 of 2 failed"}),
    );
    job(
        app,
        "all",
        "failed",
        now - 20 * MINUTE,
        json!({"device_ids": both, "failed": both, "error": "all 2 failed"}),
    );
    job(
        app,
        "fine",
        "succeeded",
        now - 5 * MINUTE,
        json!({"device_ids": both, "message": "done"}),
    );

    let handover = rpc(app, "handover.generate", json!({"since": now - HOUR})).await;
    assert_eq!(
        told(&handover, "failed"),
        [
            "Backup all failed: all 2 failed",
            "Backup some: 1 of 2 failed"
        ],
        "the one that did nothing stands first"
    );
    let overview = rpc(app, "overview.get", json!({})).await;
    assert_eq!(
        (
            &overview["jobs"]["failed_24h"],
            &overview["jobs"]["partly_failed_24h"]
        ),
        (&json!(1), &json!(1))
    );
}

#[tokio::test]
async fn jobs_that_were_given_up_for_newer_ones_are_not_told_as_none_failed() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    for index in 0..nocturne_app::jobs::HISTORY as i64 - 1 {
        job(
            app,
            &format!("j{index:03}"),
            "succeeded",
            now - (index + 1) * 10_000,
            json!({}),
        );
    }
    let looked = async || rpc(app, "handover.generate", json!({"since": now - 9 * HOUR})).await;
    let nothing = |handover: &Value| told(handover, "nothing").join(" ");
    let all_kept = looked().await;
    assert!(
        nothing(&all_kept).contains("failed jobs") && told(&all_kept, "failed").is_empty(),
        "fewer than are kept are all there ever were"
    );

    let oldest = now - 2 * HOUR;
    job(app, "oldest", "succeeded", oldest, json!({}));
    let cut = looked().await;
    assert!(!nothing(&cut).contains("failed jobs"), "{}", nothing(&cut));
    assert_eq!(
        told(&cut, "failed"),
        [format!(
            "The oldest job that is still kept ended at {}: whether one that ended before it \
             failed is not known",
            utc().time(oldest)
        )]
    );
    // A shift that began after it has them all.
    let short = rpc(app, "handover.generate", json!({"since": now - HOUR})).await;
    assert!(
        nothing(&short).contains("failed jobs"),
        "{}",
        nothing(&short)
    );
}

#[tokio::test]
async fn a_configuration_change_belongs_to_the_change_that_wrote_it_and_to_no_other() {
    let lab = lab(&["SW1", "SW2", "SW3"], With::all()).await;
    let app = &lab.app;
    let (one, two, three) = (lab.id("SW1"), lab.id("SW2"), lab.id("SW3"));
    let now = now_ms();
    let ago = |minutes: i64| now - minutes * MINUTE;

    // SW1: a change of ours, and somebody on the console right behind it.
    let before = backup_at(app, &one, "hostname SW1\n", "scheduled", ago(50));
    let after = backup_at(app, &one, "hostname SW1\nvlan 20\n", "post-change", ago(20));
    backup_at(
        app,
        &one,
        "hostname SW1\nvlan 20\nvlan 666\n",
        "event",
        ago(10),
    );
    // SW2: only somebody on the console, in the very minutes of the change.
    backup_at(app, &two, "hostname SW2\n", "scheduled", ago(50));
    backup_at(
        app,
        &two,
        "hostname SW2\nno ip routing\n",
        "manual",
        ago(21),
    );
    // SW3: a change of ours that was taken back since.
    let clean = backup_at(app, &three, "hostname SW3\n", "scheduled", ago(50));
    let left = backup_at(
        app,
        &three,
        "hostname SW3\nvlan 30\n",
        "post-change",
        ago(20),
    );
    fixture(app).changes.lock().extend([
        wrote(
            change("c1", "Add VLAN 20", "applied", &one, ago(22), ago(20)),
            before,
            Some(after),
        ),
        wrote(
            change("c3", "Add VLAN 30", "rolled_back", &three, ago(22), ago(20)),
            clean,
            Some(left),
        ),
    ]);
    fixture(app).changes.lock()[1]["targets"][0]["result"]["state"] = json!("rolled_back");

    let handover = rpc(app, "handover.generate", json!({"since": now - HOUR})).await;
    let moved: Vec<(String, Value, Value, Value)> = handover["config_changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|change| change["first"] == json!(false))
        .map(|change| {
            (
                change["device"].as_str().unwrap().to_string(),
                change["made_by"].clone(),
                change["unplanned"].clone(),
                change["checked"].clone(),
            )
        })
        .collect();
    let of = |device: &str| -> Vec<(Value, Value, Value)> {
        moved
            .iter()
            .filter(|(name, ..)| name == device)
            .map(|(_, made_by, unplanned, checked)| {
                (made_by.clone(), unplanned.clone(), checked.clone())
            })
            .collect()
    };
    let mut first = of("SW1");
    first.sort_by_key(|(made_by, ..)| made_by.is_null());
    assert_eq!(
        first,
        [
            (
                json!({"id": "c1", "title": "Add VLAN 20"}),
                json!(false),
                json!(true)
            ),
            // A minute later is not "covered": the change wrote down which
            // version it left, and this is another one.
            (Value::Null, json!(true), json!(true)),
        ]
    );
    assert_eq!(of("SW2"), [(Value::Null, json!(true), json!(true))]);
    assert_eq!(
        of("SW3"),
        [(
            json!({"id": "c3", "title": "Add VLAN 30", "undone": true}),
            json!(false),
            json!(true)
        )],
        "its lines are not in force any more, and nobody may read them as if they were"
    );

    // What a person reads names the change, and leads to that very device.
    let lines = section(&handover, "changes");
    let read: Vec<String> = lines.iter().map(|line| words(line, &utc())).collect();
    let by_hand_after = |device: &str, minutes: i64| {
        format!(
            "{device} was changed by hand after {} (+1 −0 lines): no change made here did it",
            utc().time(ago(minutes))
        )
    };
    for expected in [
        // When a line is seen is not when it was typed: some time after the
        // capture before it is all that is known.
        by_hand_after("SW1", 20),
        by_hand_after("SW2", 50),
        "SW3 was changed (+1 −0 lines) by Add VLAN 30, which was taken back since".to_string(),
    ] {
        assert!(read.contains(&expected), "{read:#?}");
    }
    let by_hand = lines
        .iter()
        .find(|line| words(line, &utc()).starts_with("SW2 was changed"))
        .unwrap();
    assert_eq!(by_hand["parts"][0]["ref"]["type"], "config_version");
    assert_eq!(
        by_hand["parts"][0]["ref"]["device_id"],
        json!(two),
        "the line opens the history of that device, not the first of the list"
    );
}

#[tokio::test]
async fn the_configuration_page_and_the_handover_tell_one_story() {
    let lab = lab(&["SW1", "SW2", "SW3", "SW4"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let ids: Vec<String> = ["SW1", "SW2", "SW3", "SW4"].map(|name| lab.id(name)).into();
    let versions: Vec<i64> = ids
        .iter()
        .map(|id| {
            backup_at(app, id, "hostname SW\n", "scheduled", now - 50 * MINUTE);
            backup_at(
                app,
                id,
                "hostname SW\nvlan 20\n",
                "event",
                now - 10 * MINUTE,
            )
        })
        .collect();
    // From the log of the device and from its own numbering, the feature that
    // keeps the configurations knows more than the versions themselves tell.
    // What it says nothing about (SW4) is worked out here.
    let row = |index: usize, said: Value| {
        let mut row = said;
        row["device_id"] = json!(ids[index]);
        row["version_id"] = json!(versions[index]);
        row["at"] = json!(now - 10 * MINUTE);
        row
    };
    *fixture(app).config_changes.lock() = vec![
        row(
            0,
            json!({"by_hand": true, "who": "sara", "added": 3, "removed": 1}),
        ),
        row(
            1,
            json!({"change": {"id": "c1", "title": "Add VLAN 20", "state": "applied"}}),
        ),
        row(2, json!({"why": "its log was full"})),
    ];
    let period = json!({"since": now - HOUR, "until": now - MINUTE});
    let after = utc().time(now - 50 * MINUTE);
    let by_hand = |device: &str, size: &str, who: &str| {
        format!(
            "{device} was changed by hand after {after} ({size} lines): no change made here did it{who}"
        )
    };
    let handover = rpc(app, "handover.generate", period.clone()).await;
    let read = told(&handover, "changes");
    for expected in [
        by_hand("SW1", "+3 −1", "; its log names sara"),
        "SW2 was changed (+1 −0 lines) by Add VLAN 20".to_string(),
        format!(
            "SW3 was changed after {after} (+1 −0 lines); whether a change made here did it is not known (its log was full)"
        ),
        by_hand("SW4", "+1 −0", ""),
    ] {
        assert!(read.contains(&expected), "{expected}\n{read:#?}");
    }
    // One that reached some of its devices only is still in force on those.
    for (state, since_then) in [
        ("partially_applied", ""),
        ("rolled_back", ", which was taken back since"),
    ] {
        fixture(app).config_changes.lock()[1]["change"]["state"] = json!(state);
        let handover = rpc(app, "handover.generate", period.clone()).await;
        let expected = format!("SW2 was changed (+1 −0 lines) by Add VLAN 20{since_then}");
        let read = told(&handover, "changes");
        assert!(read.contains(&expected), "{expected}\n{read:#?}");
    }
    let mut asked = fixture(app).params("config.changes").unwrap();
    assert_eq!(asked["since"], period["since"]);
    assert_eq!(asked["until"], period["until"]);
    let mut wanted = ids.clone();
    wanted.sort();
    assert_eq!(asked["device_ids"].take(), json!(wanted));

    // An incident on that device is told the same.
    let incident = rpc(
        app,
        "incidents.create",
        json!({"title": "SW1 lost VLAN 10", "device_ids": [ids[0]], "started_at": now - MINUTE}),
    )
    .await;
    let suggested = rpc(
        app,
        "incidents.suggest_links",
        json!({"id": incident["id"]}),
    )
    .await;
    assert_eq!(suggested["config_changes"][0]["who"], "sara");
    assert_eq!(suggested["config_changes"][0]["lines_added"], 3);

    // Whatever keeps the page from answering, the handover has the movements
    // and says of them what the versions tell.
    let alone = [
        by_hand("SW1", "+1 −0", ""),
        by_hand("SW2", "+1 −0", ""),
        by_hand("SW3", "+1 −0", ""),
        by_hand("SW4", "+1 −0", ""),
        "SW1 to SW4 were backed up for the first time".to_string(),
    ];
    // A row that says nobody's name and no reason is an answer this version
    // cannot read, and not one that means "not known".
    *fixture(app).config_changes.lock() = vec![row(0, json!({"made_by": "c1"}))];
    let unread = rpc(app, "handover.generate", period.clone()).await;
    fixture(app).garble("config.changes");
    let garbled = rpc(app, "handover.generate", period.clone()).await;
    fixture(app).fail("config.changes");
    let failed = rpc(app, "handover.generate", period).await;
    for handover in [unread, garbled, failed] {
        assert_eq!(told(&handover, "changes"), alone);
        assert_eq!(handover["unavailable"], json!([]));
    }
}

#[tokio::test]
async fn whose_doing_it_was_is_not_known_rather_than_assumed() {
    // The change was applied by a version that wrote down no version ids.
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let now = now_ms();
    let ago = |minutes: i64| now - minutes * MINUTE;
    backup_at(app, &one, "hostname SW1\n", "scheduled", ago(50));
    backup_at(app, &one, "hostname SW1\nvlan 20\n", "scheduled", ago(10));
    let mut old = change("c1", "Add VLAN 20", "applied", &one, ago(22), ago(20));
    old["targets"][0]["result"]["before_version_id"] = Value::Null;
    old["targets"][0]["result"]["after_version_id"] = Value::Null;
    fixture(app).changes.lock().push(old);
    let period = json!({"since": now - HOUR, "until": now});
    let moved = |handover: &Value| -> Value {
        handover["config_changes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|change| change["first"] == json!(false))
            .expect("the movement is reported")
            .clone()
    };
    let handover = rpc(app, "handover.generate", period.clone()).await;
    let row = moved(&handover);
    assert_eq!(
        (&row["made_by"], &row["unplanned"], &row["checked"]),
        (&Value::Null, &json!(false), &json!(false)),
        "{row}"
    );
    assert!(
        told(&handover, "changes")
            .iter()
            .any(|line| line.contains("whether a change made here did it is not known")),
        "{:#?}",
        told(&handover, "changes")
    );

    // The change that may have done it cannot be read.
    fixture(app).fail("changes.get");
    let handover = rpc(app, "handover.generate", period).await;
    let row = moved(&handover);
    assert_eq!(row["checked"], false);
    assert!(
        row["why"].as_str().unwrap().contains("“Add VLAN 20”"),
        "the reason names it: {row}"
    );

    // And without a change feature, nothing can be called unplanned.
    let blind = common::lab(&["SW1"], With::nothing()).await;
    let switch = blind.id("SW1");
    backup_at(&blind.app, &switch, "a\n", "scheduled", ago(50));
    backup_at(&blind.app, &switch, "a\nb\n", "manual", ago(10));
    let handover = rpc(
        &blind.app,
        "handover.generate",
        json!({"since": now - HOUR, "until": now}),
    )
    .await;
    let row = moved(&handover);
    assert_eq!(
        (&row["unplanned"], &row["checked"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(handover["changes"], Value::Null);
}

#[tokio::test]
async fn the_first_backup_of_a_device_is_nobodys_change() {
    let names: Vec<String> = (1..=18).map(|index| format!("SW{index}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let lab = lab(&names, With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    for name in &names {
        backup_at(
            app,
            &lab.id(name),
            &format!("hostname {name}\n"),
            "manual",
            now - MINUTE,
        );
    }
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": now - HOUR, "until": now}),
    )
    .await;
    let moved = handover["config_changes"].as_array().unwrap();
    assert_eq!(moved.len(), 18);
    assert!(
        moved
            .iter()
            .all(|change| change["first"] == json!(true) && change["unplanned"] == json!(false)),
        "{moved:#?}"
    );
    assert_eq!(
        told(&handover, "changes"),
        ["18 devices were backed up for the first time"]
    );
    assert_eq!(
        fixture(app).called("changes.get"),
        0,
        "nobody is asked who made a first backup"
    );
}

#[tokio::test]
async fn devices_that_went_down_come_from_the_reachability_samples() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let now = now_ms();
    let since = now - 60 * 60_000;
    // Both devices were in the inventory before the shift began.
    backdate(app, &one, since - 60_000);
    backdate(app, &two, since - 60_000);
    // SW1: up for 20 minutes, down for 5, up again. SW2: never monitored.
    reachability(
        app,
        &one,
        since,
        &format!("{}{}{}", "1".repeat(20), "0".repeat(5), "1".repeat(34)),
    );
    nocturne_app::inventory::update_state(app, &two, |state| state.reachable = Some(false))
        .unwrap();

    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    let went_down = handover["devices"]["went_down"].as_array().unwrap();
    assert_eq!(went_down.len(), 1, "{went_down:#?}");
    assert_eq!(went_down[0]["name"], "SW1");
    // The time is the sample bucket the store answered with, so it is
    // accurate to the bucket width rather than to the millisecond.
    let at = went_down[0]["at"].as_i64().unwrap();
    assert!(
        (at - (since + 20 * 60_000)).abs() < 1_000,
        "{at} is not around {}",
        since + 20 * 60_000
    );
    assert_eq!(went_down[0]["down_ms"], json!(5 * 60_000));
    assert_eq!(went_down[0]["ongoing"], false);
    assert!(
        went_down[0]["from"]
            .as_str()
            .unwrap()
            .contains("`up` samples of device"),
        "the line says which samples it came from: {}",
        went_down[0]
    );
    assert_eq!(
        told(&handover, "happened"),
        ["SW1 at Lab was down for 5 min"]
    );
    // SW2 is unreachable now, but nothing ever measured it, so it cannot be
    // said to have gone down during the shift.
    assert_eq!(
        handover["devices"]["without_reachability_samples"], 1,
        "SW2 has never been measured, so nothing can be said about it"
    );
    assert_eq!(handover["devices"]["unreachable_now"][0]["name"], "SW2");
    let devices = told(&handover, "devices");
    assert!(
        devices.contains(&"SW2 does not answer now".to_string())
            && devices.contains(
                &"1 device has never been watched, so whether it went down is not known"
                    .to_string()
            ),
        "{devices:#?}"
    );
}

#[tokio::test]
async fn a_device_that_was_down_when_the_shift_began_is_down_since_it_went_down() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let since = now - HOUR;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    for id in [&one, &two] {
        backdate(app, id, since - 10 * HOUR);
    }
    // SW1 stopped answering three hours before the shift and still does not
    // answer; SW2 came back ten minutes into the shift.
    reachability(
        app,
        &one,
        since - 4 * HOUR,
        &format!("{}{}", "1".repeat(60), "0".repeat(239)),
    );
    reachability(
        app,
        &two,
        since - 4 * HOUR,
        &format!("{}{}{}", "1".repeat(220), "0".repeat(30), "1".repeat(49)),
    );
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    let row = |name: &str| -> Value {
        handover["devices"]["went_down"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == json!(name))
            .unwrap_or_else(|| panic!("{name} is not there: {handover:#}"))
            .clone()
    };
    let near = |value: &Value, wanted: i64| (value.as_i64().unwrap() - wanted).abs() <= 5 * MINUTE;
    let dead = row("SW1");
    assert!(near(&dead["at"], since - 3 * HOUR), "{dead}");
    assert_eq!(dead["ongoing"], true);
    assert!(near(&dead["down_ms"], 4 * HOUR), "{dead}");
    let back = row("SW2");
    assert!(near(&back["at"], since - 20 * MINUTE), "{back}");
    assert!(near(&back["down_ms"], 30 * MINUTE), "{back}");
    assert_eq!(back["ongoing"], false);
}

/// Polled every minute, and only ever logged in to, which is done every five:
/// four minutes in five say nothing of it, and nothing was missed.
#[tokio::test]
async fn a_device_that_is_only_logged_in_to_is_told_by_its_logins() {
    let lab = lab(&[], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let since = now - HOUR;
    // One has been down since three hours before the shift. The other two lost
    // one uplink, and were logged in to four minutes after each other.
    for (name, site, seen) in [
        ("OLD", "Attic", "1....".repeat(12) + &"0....".repeat(48)),
        (
            "SW1",
            "Annex",
            "1....".repeat(50) + &"0....".repeat(3) + &"1....".repeat(7),
        ),
        (
            "SW2",
            "Annex",
            "....1".repeat(50) + &"....0".repeat(3) + &"....1".repeat(7),
        ),
    ] {
        let device = rpc(
            app,
            "devices.create",
            json!({"name": name, "address": "10.0.0.1", "transport": "ssh", "site": site,
                   "monitor": {"enabled": true, "icmp": false, "snmp": false, "interval_s": 60}}),
        )
        .await;
        let id = device["id"].as_str().unwrap();
        backdate(app, id, since - 10 * HOUR);
        reachability(app, id, since - 4 * HOUR, &seen);
    }

    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    let went_down = handover["devices"]["went_down"].as_array().unwrap();
    assert_eq!(
        went_down.len(),
        3,
        "each of them went down once, not once a login: {went_down:#?}"
    );
    let old = went_down.iter().find(|row| row["name"] == "OLD").unwrap();
    assert!(
        (old["at"].as_i64().unwrap() - (since - 3 * HOUR)).abs() <= 5 * MINUTE,
        "{old}"
    );
    assert_eq!(old["ongoing"], true);
    let happened = handover["happened"].as_array().unwrap();
    assert!(
        happened
            .iter()
            .any(|event| event["devices"].as_array().unwrap().len() == 2),
        "one cut, noticed by two logins: {happened:#?}"
    );
}

/// The beginning is looked for a day back first. The first login of that day
/// comes minutes into it, and those minutes are no sign that it was well
/// before them.
#[tokio::test]
async fn a_device_seen_by_its_logins_that_is_down_for_more_than_a_day_is_down_since_then() {
    let lab = lab(&[], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let since = now - HOUR;
    let device = rpc(
        app,
        "devices.create",
        json!({"name": "OLD", "address": "10.0.0.1", "transport": "ssh",
               "monitor": {"enabled": true, "icmp": false, "snmp": false, "interval_s": 60}}),
    )
    .await;
    let id = device["id"].as_str().unwrap();
    backdate(app, id, since - 40 * HOUR);
    reachability(
        app,
        id,
        since - 31 * HOUR,
        &format!(
            "{}{}{}",
            "....1".repeat(12),
            "....0".repeat(18 * 12),
            "0....".repeat(13 * 12)
        ),
    );
    app.store().samples_maintain(now).unwrap();

    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    let old = &handover["devices"]["went_down"][0];
    assert!(
        (old["at"].as_i64().unwrap() - (since - 30 * HOUR)).abs() <= 10 * MINUTE,
        "{} h before the shift: {old}",
        (since - old["at"].as_i64().unwrap()) as f64 / HOUR as f64
    );
}

#[tokio::test]
async fn a_removed_device_is_recovered_from_the_audit_trail() {
    let lab = lab(&["SW1", "SW2"], With::nothing()).await;
    let app = &lab.app;
    let two = lab.id("SW2");
    let since = now_ms() - HOUR;
    rpc(app, "devices.delete", json!({"ids": [two]})).await;
    a_moment_later().await;

    let handover = rpc(app, "handover.generate", json!({"since": since})).await;
    let removed = handover["devices"]["removed"].as_array().unwrap();
    assert_eq!(removed.len(), 1);
    assert_eq!(
        removed[0]["name"], "SW2",
        "the name is in the audit message"
    );
    assert_eq!(removed[0]["device_id"], json!(two));
    assert!(
        removed[0]["from"]
            .as_str()
            .unwrap()
            .starts_with("audit entry "),
        "the line says where it came from: {}",
        removed[0]
    );
    // The device still there was added in this process, inside the period.
    assert_eq!(handover["devices"]["added"].as_array().unwrap().len(), 1);
    let devices = told(&handover, "devices");
    assert!(
        devices.contains(&"SW1 is new in the inventory".to_string())
            && devices.contains(&"SW2 was deleted from the inventory".to_string()),
        "{devices:#?}"
    );
}

#[tokio::test]
async fn what_people_wrote_as_they_took_an_alert_is_told_in_their_words() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let now = now_ms();
    let since = now - 8 * HOUR;
    let mut noisy = alert("a1", &one, "high", since + HOUR);
    noisy["title"] = json!("Input errors on Gi0/3");
    fixture(app).alerts.lock().extend([
        noisy,
        alert("a2", &two, "critical", since + 2 * HOUR),
        // Taken, and over by now: it was raised by nothing that is on the
        // sheet, so what was said about it is said here.
        alert("a3", &two, "medium", since + 3 * HOUR),
    ]);
    // Two people took one alert: the alert keeps the last note only.
    take_alert(
        app,
        "a1",
        since + HOUR + MINUTE,
        "I am on it, cable is being changed",
    );
    take_alert(app, "a1", since + 2 * HOUR, "I take it");
    take_alert(app, "a3", since + 3 * HOUR, "PoE budget, moved the camera");
    fixture(app).alerts.lock()[2]["state"] = json!("resolved");
    fixture(app).alerts.lock()[2]["resolved_at"] = json!(since + 4 * HOUR);

    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    assert_eq!(handover["alerts"]["taken"].as_array().unwrap().len(), 3);
    assert_eq!(
        told(&handover, "taken"),
        [
            "Input errors on Gi0/3 on SW1: “I am on it, cable is being changed”, then “I take it”"
                .to_string(),
            format!("{two} is not answering on SW2, over by now: “PoE budget, moved the camera”"),
        ]
    );
    let open = section(&handover, "open");
    assert_eq!(open.len(), 1, "the one nobody took: {open:#?}");
    assert_eq!(
        open[0]["parts"][0]["ref"],
        json!({"type": "alert", "id": "a2"})
    );
}

#[tokio::test]
async fn a_snooze_that_ends_in_the_next_shift_says_when() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let now = now_ms();
    let since = now - 8 * HOUR;
    let mut quiet = alert("a1", &one, "high", since + HOUR);
    quiet["snoozed_until"] = json!(now + HOUR);
    let mut over = alert("a2", &one, "high", since + HOUR);
    over["snoozed_until"] = json!(now - HOUR);
    fixture(app).alerts.lock().extend([quiet, over]);
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    let taken = told(&handover, "taken");
    assert_eq!(taken.len(), 1, "{taken:#?}");
    assert!(
        taken[0].starts_with(&format!("Quiet until {}: ", utc().time(now + HOUR))),
        "{taken:#?}"
    );
    // A snooze that has run out keeps nothing quiet.
    assert_eq!(told(&handover, "open").len(), 1);

    // Taken with a word first and made quiet afterwards: the word is told
    // with it, for whoever sees it come back.
    take_alert(app, "a1", since + 2 * HOUR, "UPS battery, Ali brings one");
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    let taken = told(&handover, "taken");
    assert_eq!(taken.len(), 1, "{taken:#?}");
    assert!(
        taken[0].starts_with("Quiet until ")
            && taken[0].ends_with(": “UPS battery, Ali brings one”"),
        "{taken:#?}"
    );
}

// ------------------------------------------------------------ who wrote it

#[tokio::test]
async fn saving_a_handover_makes_its_data_and_keeps_only_the_prose() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let now = now_ms();
    let since = now - 8 * HOUR;
    fixture(app)
        .alerts
        .lock()
        .push(alert("a1", &one, "critical", since + HOUR));

    let generated = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": now}),
    )
    .await;
    assert_eq!(generated["alerts"]["fired"], 1);

    // A client sends the document back with its data sections rewritten.
    let mut tampered = generated.clone();
    tampered["alerts"] = json!({"fired": 999, "resolved": 999, "still_open": []});
    tampered["devices"] = json!({"added": [], "removed": [], "went_down": [],
                                 "unreachable_now": []});
    tampered["sheet"] = json!({"sections": []});
    let saved = rpc(
        app,
        "handover.save",
        json!({"handover": tampered, "notes": "Watch SW1. The optic is on order.",
               "author": "mo"}),
    )
    .await;
    assert_eq!(
        saved["data"]["alerts"]["fired"], 1,
        "the data sections are the server's own, not the ones sent"
    );
    assert_eq!(told(&saved["data"], "open").len(), 1);
    assert_eq!(saved["notes"], "Watch SW1. The optic is on order.");
    assert_eq!(saved["period"], json!({"since": since, "until": now}));
    assert_eq!(saved["author"], "mo");

    let id = saved["id"].as_str().unwrap().to_string();
    let listed = rpc(app, "handover.list", json!({})).await;
    assert_eq!(listed["handovers"].as_array().unwrap().len(), 1);
    assert_eq!(listed["handovers"][0]["alerts_fired"], 1);
    assert_eq!(listed["handovers"][0]["has_notes"], true);
    assert_eq!(listed["handovers"][0]["id"], json!(id));

    let fetched = rpc(app, "handover.get", json!({"id": id})).await;
    assert_eq!(fetched["notes"], saved["notes"]);
    assert_eq!(fetched["data"]["sheet"], saved["data"]["sheet"]);
    // The prose is searchable, and so is the name.
    for (query, found) in [("optic", 1), ("mo", 1), ("nonsense", 0)] {
        assert_eq!(
            rpc(app, "handover.list", json!({"query": query})).await["handovers"]
                .as_array()
                .unwrap()
                .len(),
            found,
            "{query}"
        );
    }

    assert_eq!(
        rpc(app, "handover.delete", json!({"id": id})).await["deleted"],
        true
    );
    assert_eq!(
        app.rpc("handover.get", json!({"id": id}))
            .await
            .unwrap_err()
            .code,
        "not_found"
    );
    assert_eq!(
        app.rpc(
            "handover.save",
            json!({"notes": "no period", "author": "mo"})
        )
        .await
        .unwrap_err()
        .code,
        "invalid"
    );
}

#[tokio::test]
async fn a_handover_says_who_wrote_it() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let until = now_ms();
    let since = until - 8 * HOUR;

    let err = refused(
        app,
        "handover.save",
        json!({"since": since, "until": until, "notes": "Quiet night.", "author": "  "}),
    )
    .await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("who writes it"), "{}", err.message);

    let saved = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "notes": "Quiet night.",
               "author": " Hasan\n(night) ", "utc_offset_minutes": 60}),
    )
    .await;
    assert_eq!(saved["author"], "Hasan (night)", "a name is one line");
    let id = saved["id"].clone();
    let listed = rpc(app, "handover.list", json!({})).await;
    assert_eq!(listed["handovers"][0]["author"], "Hasan (night)");
    let exported = rpc(
        app,
        "handover.export",
        json!({"id": id, "format": "markdown", "utc_offset_minutes": 60}),
    )
    .await;
    let zone = Zone::resolve(Some(60)).unwrap();
    let written = format!(
        "- **Written by:** Hasan (night), saved {}",
        zone.datetime(saved["created_at"].as_i64().unwrap())
    );
    let content = exported["content"].as_str().unwrap();
    assert!(
        content.contains(&written.replace('(', "\\(").replace(')', "\\)"))
            || content.contains(&written),
        "{content}"
    );

    // The trail says it in a sentence, on a clock it names, and not in
    // milliseconds.
    let audit = rpc(app, "audit.search", json!({"action": "handover."})).await;
    assert_eq!(
        audit_messages(&audit),
        [format!(
            "Saved the shift handover from Hasan (night) for {} to {} (UTC+01:00)",
            zone.datetime(since),
            zone.datetime(until)
        )]
    );
    let entry = &audit["entries"][0];
    let reference = entry["refs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|reference| reference["type"] == json!("handover"))
        .unwrap_or_else(|| panic!("the entry leads to the handover: {entry}"));
    assert_eq!(reference["id"], id);
    let title = reference["title"].as_str().unwrap();
    assert!(
        title.starts_with("handover from Hasan (night), ") && !title.contains(&until.to_string()),
        "{title}"
    );
}

#[tokio::test]
async fn saving_never_writes_over_a_colleagues_handover() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let until = now_ms();
    let since = until - 8 * HOUR;
    let hers = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "notes": "Fibre cut 04:20.", "author": "Sara"}),
    )
    .await;
    // The same night, by somebody else: a second one, whatever the period.
    let his = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "notes": "Mine.", "author": "Hasan"}),
    )
    .await;
    assert_ne!(hers["id"], his["id"]);
    let read = rpc(app, "handover.get", json!({"id": hers["id"]})).await;
    assert_eq!(
        (&read["notes"], &read["author"]),
        (&json!("Fibre cut 04:20."), &json!("Sara"))
    );

    // To change one takes the moment it was opened with.
    let err = refused(
        app,
        "handover.save",
        json!({"id": hers["id"], "notes": "Overwritten", "author": "Hasan"}),
    )
    .await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("seen_at"), "{}", err.message);
    // And a name: without one it would read as if she had changed it.
    let err = refused(
        app,
        "handover.save",
        json!({"id": hers["id"], "seen_at": hers["updated_at"], "notes": "Overwritten"}),
    )
    .await;
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("say who"), "{}", err.message);
    let read = rpc(app, "handover.get", json!({"id": hers["id"]})).await;
    assert_eq!(read["notes"], "Fibre cut 04:20.");
}

#[tokio::test]
async fn a_changed_word_leaves_the_night_as_it_was() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let until = now_ms();
    let since = until - 8 * HOUR;
    fixture(app)
        .alerts
        .lock()
        .push(alert("a1", &one, "critical", since + HOUR));
    let saved = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "notes": "Watch SW1.", "author": "Sara"}),
    )
    .await;
    // In the morning the alert is over, and the notes get a word more.
    {
        let fixture = fixture(app);
        let mut alerts = fixture.alerts.lock();
        alerts[0]["state"] = json!("resolved");
        alerts[0]["resolved_at"] = json!(until + 1);
    }
    let changed = rpc(
        app,
        "handover.save",
        json!({"id": saved["id"], "seen_at": saved["updated_at"], "since": since, "until": until,
               "notes": "Watch SW1 closely.", "author": "sara "}),
    )
    .await;
    assert_eq!(changed["id"], saved["id"]);
    assert_eq!(changed["notes"], "Watch SW1 closely.");
    assert_eq!(changed["author"], "Sara");
    assert!(
        changed.get("changed_by").is_none(),
        "she changed her own: {changed}"
    );
    assert!(changed["updated_at"].as_i64() > saved["updated_at"].as_i64());
    assert_eq!(
        changed["data"]["alerts"], saved["data"]["alerts"],
        "what was open that night was open that night"
    );

    // Somebody else's word in it is somebody else's.
    let changed = rpc(
        app,
        "handover.save",
        json!({"id": saved["id"], "seen_at": changed["updated_at"],
               "notes": "Watch SW1 closely. Optic changed 07:10.", "author": "Ali"}),
    )
    .await;
    assert_eq!(
        (&changed["author"], &changed["changed_by"]),
        (&json!("Sara"), &json!("Ali"))
    );
    let document = rpc(
        app,
        "handover.export",
        json!({"id": saved["id"], "format": "markdown", "utc_offset_minutes": 0}),
    )
    .await;
    assert!(
        document["content"].as_str().unwrap().contains(" by Ali"),
        "{}",
        document["content"].as_str().unwrap()
    );

    // Other hours are other data: this shift goes on until the alert is over.
    a_moment_later().await;
    let moved = rpc(
        app,
        "handover.save",
        json!({"id": saved["id"], "seen_at": changed["updated_at"],
               "since": since - MINUTE, "until": now_ms(), "author": "Sara"}),
    )
    .await;
    assert_eq!(moved["data"]["alerts"]["still_open"], json!([]));
    assert_eq!(moved["data"]["alerts"]["resolved"], 1);
    assert_eq!(
        moved["notes"], "Watch SW1 closely. Optic changed 07:10.",
        "the words nobody sent are the words that were there"
    );
}

#[tokio::test]
async fn a_shift_ends_when_it_is_told_and_not_later() {
    // Saved at a quarter to eight for a shift until eight. What happens in
    // that quarter has to be somebody's, and it is the next one's.
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let told_at = now_ms();
    let saved = rpc(
        app,
        "handover.save",
        json!({"since": told_at - 8 * HOUR, "until": told_at + 15 * MINUTE, "author": "Sara"}),
    )
    .await;
    let until = saved["period"]["until"].as_i64().unwrap();
    assert!((told_at..=now_ms()).contains(&until), "{saved:#}");

    a_moment_later().await;
    rpc(
        app,
        "ops.log.add",
        json!({"text": "Called the guard", "at": until, "author": "Hasan"}),
    )
    .await;
    let next = rpc(app, "handover.generate", json!({"since": until})).await;
    assert_eq!(next["log"][0]["text"], "Called the guard");

    // And one that has not begun has nothing to tell yet.
    let err = app
        .rpc(
            "handover.generate",
            json!({"since": now_ms() + HOUR, "until": now_ms() + 2 * HOUR}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid");
    assert!(err.message.contains("has passed"), "{}", err.message);
}

#[tokio::test]
async fn two_people_in_one_handover_lose_nothing() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let until = now_ms();
    let saved = rpc(
        app,
        "handover.save",
        json!({"since": until - HOUR, "until": until, "notes": "As it was.", "author": "Sara"}),
    )
    .await;
    let opened_with = saved["updated_at"].clone();
    rpc(
        app,
        "handover.save",
        json!({"id": saved["id"], "seen_at": opened_with, "notes": "Ali's words.", "author": "Ali"}),
    )
    .await;
    // Sara still has the form open that she opened before.
    let err = refused(
        app,
        "handover.save",
        json!({"id": saved["id"], "seen_at": opened_with, "notes": "Sara's words.",
               "author": "Sara"}),
    )
    .await;
    assert_eq!(err.code, "conflict");
    assert!(
        err.message.starts_with("Ali has changed"),
        "{}",
        err.message
    );
    let as_it_is = err.details.expect("the record as it is")["handover"].clone();
    assert_eq!(as_it_is["notes"], "Ali's words.");
    assert!(as_it_is["data"]["sheet"]["sections"].is_array());
    assert_eq!(
        rpc(app, "handover.get", json!({"id": saved["id"]})).await["notes"],
        "Ali's words.",
        "nothing was written over"
    );
    // With what she has now seen, hers goes in.
    rpc(
        app,
        "handover.save",
        json!({"id": saved["id"], "seen_at": as_it_is["updated_at"],
               "notes": "Ali's words. Sara's words.", "author": "Sara"}),
    )
    .await;
}

#[tokio::test]
async fn i_have_taken_over_keeps_the_name_and_the_time() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let until = now_ms();
    let since = until - 8 * HOUR;
    let waiting = async || rpc(app, "overview.get", json!({})).await["handover"]["waiting"].clone();
    assert_eq!(waiting().await, Value::Null, "nobody has written one");

    let older = rpc(
        app,
        "handover.save",
        json!({"since": since - 8 * HOUR, "until": since, "author": "Rami"}),
    )
    .await;
    let saved = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "notes": "Quiet.", "author": "Hasan"}),
    )
    .await;
    // The first page asks at once, not when its cache has run out, and about
    // the latest only.
    let asked = waiting().await;
    assert_eq!(asked["id"], saved["id"]);
    assert_eq!(
        (&asked["author"], &asked["period"]["until"]),
        (&json!("Hasan"), &json!(until))
    );

    let err = refused(app, "handover.take_over", json!({"id": saved["id"]})).await;
    assert_eq!(err.code, "invalid");

    let before = now_ms();
    let taken = rpc(
        app,
        "handover.take_over",
        json!({"id": saved["id"], "author": "Sara"}),
    )
    .await;
    assert_eq!(taken["taken_over"]["by"], "Sara");
    let at = taken["taken_over"]["at"].as_i64().unwrap();
    assert!((before..=now_ms()).contains(&at));
    assert_eq!(
        taken["updated_at"], saved["updated_at"],
        "reading a colleague's handover changes nothing in it"
    );
    assert_eq!(waiting().await, Value::Null, "nobody is asked any more");
    let head = rpc(app, "handover.list", json!({})).await["handovers"][0].clone();
    assert_eq!(head["taken_over"], taken["taken_over"]);

    // Pressed twice it is taken over once, and nobody takes it from her.
    let again = rpc(
        app,
        "handover.take_over",
        json!({"id": saved["id"], "author": "sara"}),
    )
    .await;
    assert_eq!(again["taken_over"], taken["taken_over"]);
    let err = refused(
        app,
        "handover.take_over",
        json!({"id": saved["id"], "author": "Ali"}),
    )
    .await;
    assert_eq!(err.code, "conflict");
    assert!(err.message.starts_with("Sara has taken"), "{}", err.message);
    assert_eq!(
        err.details.unwrap()["handover"]["taken_over"],
        taken["taken_over"]
    );

    // On paper as well.
    let document = rpc(
        app,
        "handover.export",
        json!({"id": saved["id"], "format": "markdown", "utc_offset_minutes": 0}),
    )
    .await;
    let content = document["content"].as_str().unwrap();
    assert!(
        content.contains(&format!("**Taken over by:** Sara, {}", utc().datetime(at))),
        "{content}"
    );

    // Pressed by mistake: it waits again.
    let back = rpc(app, "handover.give_back", json!({"id": saved["id"]})).await;
    assert!(back.get("taken_over").is_none(), "{back}");
    assert_eq!(waiting().await["id"], saved["id"]);
    rpc(app, "handover.delete", json!({"id": saved["id"]})).await;
    assert_eq!(
        waiting().await["id"],
        older["id"],
        "the latest one there is now"
    );

    let audit = rpc(app, "audit.search", json!({"action": "handover."})).await;
    let said = audit_messages(&audit);
    assert!(
        said.iter()
            .any(|line| line.starts_with("Sara took over the shift handover from Hasan for ")),
        "{said:#?}"
    );
    assert_eq!(
        said.iter()
            .filter(|line| line.contains("took over"))
            .count(),
        1,
        "twice pressed is once taken over"
    );
    // Each under its own action and with the record it is about: that is what
    // somebody looks for who wants to know how a name got off a handover.
    let of_this_one: Vec<(&str, &str)> = audit["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["detail"]["handover_id"] == saved["id"])
        .map(|entry| {
            let message = entry["message"].as_str().unwrap();
            (
                entry["action"].as_str().unwrap(),
                message.split(" the shift handover").next().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        of_this_one,
        [
            ("handover.delete", "Deleted"),
            ("handover.give_back", "Sara has not taken over"),
            ("handover.take_over", "Sara took over"),
            ("handover.save", "Saved"),
        ]
    );
    // Nobody is asked who deletes one, so the trail names whose it was and
    // does not say that he did it.
    let deleted = &audit["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["action"] == "handover.delete")
        .expect("it is in the trail")["detail"];
    assert_eq!(
        (&deleted["written_by"], &deleted["by"]),
        (&json!("Hasan"), &Value::Null)
    );
}

#[tokio::test]
async fn a_handover_from_before_there_was_a_button_asks_nobody() {
    use nocturne_ops::records::{self, Kind, Record};
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let until = now_ms() - HOUR;
    let since = until - 8 * HOUR;
    // As the version before this one stored it: no `happened`, no `planned`,
    // outages without what puts them together, an evidence list, a grace
    // period's `unplanned`.
    let one = lab.id("SW1");
    let device = |name: &str| json!({"id": one, "name": name, "site": "Building B", "lab": false});
    let mut down: Vec<Value> = Vec::new();
    for index in 0..5 {
        let mut row = device(&format!("B-SW{index}"));
        row["id"] = json!(format!("d{index}"));
        row["at"] = json!(since + HOUR);
        row["down_ms"] = json!(5 * MINUTE);
        row["ongoing"] = json!(false);
        row["from"] = json!("`up` samples");
        down.push(row);
    }
    let body = json!({
        "id": "old1",
        "period": {"since": since, "until": until},
        "data": {
            "period": {"since": since, "until": until},
            "alerts": {"fired": 1, "resolved": 0, "still_open": [
                {"id": "a1", "severity": "high", "title": "SW1 is not answering",
                 "state": "firing", "started_at": since + HOUR, "device_id": one,
                 "device": "SW1", "lab": false}
            ], "truncated": false},
            "incidents": {"opened": [], "resolved": [], "open": []},
            "devices": {"added": [], "removed": [], "went_down": down, "unreachable_now": [],
                        "without_reachability_samples": 0, "not_measured": 0},
            "changes": null,
            "backups": {"failed": []},
            "jobs_failed": [],
            "notes": "",
            "generated_at": until,
            "unavailable": [{"section": "changes", "reason": "not_installed",
                             "message": "`changes.list` is not part of this build"}],
        },
        "notes": "As it was.",
        "author": "",
        "created_at": until,
        "updated_at": until,
    });
    records::save(
        app.store(),
        Kind::Handover,
        &Record {
            id: "old1".into(),
            sort: until,
            head: json!({"id": "old1", "period": {"since": since, "until": until}, "author": "",
                         "has_notes": true, "alerts_fired": 1, "incidents_opened": 0,
                         "created_at": until, "updated_at": until})
            .to_string(),
            body: body.to_string(),
            ..Record::default()
        },
    )
    .unwrap();
    assert_eq!(
        rpc(app, "overview.get", json!({})).await["handover"]["waiting"],
        Value::Null,
        "nobody could say it then, so nobody is asked now"
    );
    // It opens as what it was, on a sheet like any other.
    let read = rpc(app, "handover.get", json!({"id": "old1"})).await;
    assert_eq!(read["notes"], "As it was.");
    assert_eq!(
        told(&read["data"], "happened"),
        [
            "5 devices (B-SW0 to B-SW4) at Building B were down for 5 min (together by time and place)"
        ]
    );
    assert_eq!(told(&read["data"], "open").len(), 1);
    let sections: Vec<&str> = read["data"]["sheet"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|section| section["id"].as_str().unwrap())
        .collect();
    assert!(
        !sections.contains(&"planned") && !sections.contains(&"evidence"),
        "what that version never looked for is not called empty: {sections:?}"
    );
    assert!(
        sections.contains(&"changes"),
        "what it looked for and could not read is still said: {sections:?}"
    );
    // A word put right in it today writes its line in the list again, and
    // does not turn it into one that waits for somebody.
    rpc(
        app,
        "handover.save",
        json!({"id": "old1", "seen_at": read["updated_at"], "notes": "As it was, and more.",
               "author": "Hasan"}),
    )
    .await;
    let listed = rpc(app, "handover.list", json!({})).await;
    assert_eq!(
        (
            &listed["handovers"][0]["changed_by"],
            &listed["handovers"][0]["waiting"]
        ),
        (&json!("Hasan"), &json!(false))
    );
    assert_eq!(
        rpc(app, "overview.get", json!({})).await["handover"]["waiting"],
        Value::Null
    );
    // And can be taken over all the same.
    rpc(
        app,
        "handover.take_over",
        json!({"id": "old1", "author": "Sara"}),
    )
    .await;
}

#[tokio::test]
async fn what_the_last_handover_told_is_one_line_until_it_moves() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let until = now_ms();
    let first_end = until - 4 * HOUR;
    let mut old = alert("old", &one, "medium", first_end - 2 * HOUR);
    old["title"] = json!("Telnet is on");
    old["rule_name"] = json!("Telnet");
    let mut moves = alert("moves", &one, "medium", first_end - 2 * HOUR);
    moves["title"] = json!("Fan is loud");
    moves["rule_name"] = json!("Fan");
    fixture(app).alerts.lock().extend([old, moves]);
    take_alert(app, "old", first_end - HOUR, "Known, not tonight");
    take_alert(app, "moves", first_end - HOUR, "Known, not tonight");
    fixture(app).changes.lock().push(planned_change(
        "c1",
        "Rename port Fa0/5",
        &two,
        first_end - HOUR,
    ));
    let first = rpc(
        app,
        "handover.save",
        json!({"since": first_end - 8 * HOUR, "until": first_end, "author": "Hasan"}),
    )
    .await;
    assert_eq!(
        told(&first["data"], "taken"),
        ["2 alerts on SW1: “Known, not tonight”"]
    );

    // Somebody says something new about one of them; the other stands where
    // it stood.
    take_alert(app, "moves", until - HOUR, "Fan ordered");
    let second = rpc(
        app,
        "handover.save",
        json!({"since": first_end, "until": until, "author": "Sara"}),
    )
    .await;
    assert_eq!(second["data"]["last"]["id"], first["id"]);
    assert_eq!(
        told(&second["data"], "taken"),
        ["Fan is loud on SW1: “Fan ordered”"]
    );
    let known = section(&second["data"], "known");
    assert_eq!(
        known
            .iter()
            .map(|line| words(line, &utc()))
            .collect::<Vec<_>>(),
        [format!(
            "The handover from Hasan of {} has it already, and it has not changed since: \
             1 alert that somebody has",
            utc().time(first_end)
        )]
    );
    assert_eq!(
        known[0]["parts"][0]["ref"],
        json!({"type": "handover", "id": first["id"]})
    );
    assert_eq!(
        words(&known[0]["more"][0], &utc()),
        "Telnet is on on SW1: “Known, not tonight”",
        "it is folded, not left out"
    );
    // What waits for somebody is told until it does not wait any more.
    assert_eq!(
        told(&second["data"], "changes"),
        ["Rename port Fa0/5 waits for approval"]
    );

    // The words are only to be found there as long as it is there.
    rpc(app, "handover.delete", json!({"id": first["id"]})).await;
    let read = rpc(app, "handover.get", json!({"id": second["id"]})).await;
    assert_eq!(section(&read["data"], "known").len(), 0);
    assert_eq!(
        told(&read["data"], "taken"),
        [
            "Telnet is on on SW1: “Known, not tonight”",
            "Fan is loud on SW1: “Fan ordered”",
        ]
    );
}

#[tokio::test]
async fn two_people_who_write_about_one_night_both_have_all_of_it() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let until = now_ms();
    let since = until - 8 * HOUR;
    let evening = rpc(
        app,
        "handover.save",
        json!({"since": since - 8 * HOUR, "until": since, "author": "Rami"}),
    )
    .await;
    let mut fan = alert("fan", &lab.id("SW1"), "medium", since + HOUR);
    fan["title"] = json!("Fan is loud");
    fan["rule_name"] = json!("Fan");
    fixture(app).alerts.lock().push(fan);
    take_alert(app, "fan", since + 2 * HOUR, "Fan ordered");

    let hers = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until - MINUTE, "author": "Sara"}),
    )
    .await;
    // He began "the last eight hours" a little later than she did.
    let his = rpc(
        app,
        "handover.save",
        json!({"since": since + 5 * MINUTE, "until": until, "author": "Ali"}),
    )
    .await;
    for handover in [&hers, &his] {
        assert_eq!(
            told(&handover["data"], "taken"),
            ["Fan is loud on SW1: “Fan ordered”"]
        );
        assert_eq!(
            handover["data"]["last"]["id"], evening["id"],
            "the one before both of them is the evening's"
        );
    }
    // His is the one the Overview calls for, and it does not send whoever
    // comes in to hers for what happened.
    assert_eq!(
        rpc(app, "overview.get", json!({})).await["handover"]["waiting"]["id"],
        his["id"]
    );

    // Whoever goes on from there has read it.
    let next = rpc(
        app,
        "handover.generate",
        json!({"since": until - 2 * MINUTE, "until": until + MINUTE}),
    )
    .await;
    assert_eq!(next["last"]["id"], his["id"]);
    assert_eq!(told(&next, "taken").len(), 0);
}

// ----------------------------------------------------------------- on paper

#[tokio::test]
async fn the_paper_has_every_line_the_page_has() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let until = now_ms();
    let since = until - 2 * HOUR;
    for id in [&one, &two] {
        backdate(app, id, since - HOUR);
    }
    reachability(
        app,
        &one,
        since,
        &format!("{}{}{}", "1".repeat(20), "0".repeat(5), "1".repeat(94)),
    );
    // Opened and resolved in the shift: the incident a report asks for first.
    let mut incident: nocturne_ops::model::Incident = serde_json::from_value(
        rpc(
            app,
            "incidents.create",
            json!({"title": "Building B dark | fibre cut", "severity": "sev1",
                   "started_at": since + 21 * MINUTE, "device_ids": [one]}),
        )
        .await,
    )
    .unwrap();
    incident.state = nocturne_ops::model::State::Resolved;
    incident.resolved_at = Some(since + 40 * MINUTE);
    incident.root_cause = "A digger cut the fibre at the gate.".into();
    common::put_incident(app, &incident);
    let mut errors = alert("a1", &two, "high", since + HOUR);
    errors["title"] = json!("Input errors on Gi0/3");
    fixture(app).alerts.lock().push(errors);
    let ago = |minutes: i64| until - minutes * MINUTE;
    backup_at(app, &two, "hostname SW2\n", "scheduled", ago(40));
    backup_at(app, &two, "hostname SW2\nvlan 40\n", "event", ago(10));

    let saved = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "author": "Sara",
               "notes": "First line.\nSecond line."}),
    )
    .await;
    let zone = utc();
    let mut lines = 0;
    let mut documents = Vec::new();
    for format in ["markdown", "html", "csv", "json"] {
        let exported = rpc(
            app,
            "handover.export",
            json!({"id": saved["id"], "format": format, "utc_offset_minutes": 0}),
        )
        .await;
        documents.push((format, exported["content"].as_str().unwrap().to_string()));
        lines = exported["rows"].as_u64().unwrap();
    }
    let on_the_page: Vec<String> = saved["data"]["sheet"]["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|section| section["lines"].as_array().unwrap())
        // The page puts a mark behind a line that is only about simulated
        // devices; the paper writes it out.
        .map(|line| match line["lab"] == json!(true) {
            true => format!("{} (lab)", words(line, &zone)),
            false => words(line, &zone),
        })
        .collect();
    assert!(on_the_page.len() >= 5, "{on_the_page:#?}");
    assert_eq!(lines as usize, on_the_page.len());
    // The JSON has the words as they are; the others escape them each in
    // their own way, which is what their own tests are about.
    let json = &documents[3].1;
    let document: Value = serde_json::from_str(json).unwrap();
    let printed: Vec<String> = document["sections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|section| section["kind"] == json!("lines"))
        .flat_map(|section| section["lines"].as_array().unwrap())
        .map(|line| line["text"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(printed, on_the_page);
    assert_eq!(document["record"]["devices"], saved["data"]["devices"]);
    assert!(
        document["record"].get("sheet").is_none(),
        "the record is what was stored"
    );

    for (format, content) in &documents {
        for said in [
            "Building B dark",
            "A digger cut the fibre at the gate.",
            "SW1",
            "First line.",
            "Second line.",
        ] {
            assert!(content.contains(said), "{format} lacks `{said}`: {content}");
        }
        if *format == "json" {
            continue;
        }
        // No ids and no milliseconds in what a person reads.
        for (what, id) in [
            ("a device", one.as_str()),
            ("a device", two.as_str()),
            ("the incident", incident.id.as_str()),
            ("the handover", saved["id"].as_str().unwrap()),
            ("the period", &since.to_string()),
        ] {
            assert!(
                !content.contains(id),
                "{format} spells out {what}'s number: {content}"
            );
        }
    }
    let html = &documents[1].1;
    assert!(html.contains("<body class=\"sheet\">"), "{html}");
    assert!(html.contains("<p>First line.</p>") && html.contains("<p>Second line.</p>"));
}

#[tokio::test]
async fn a_document_carries_the_readers_times() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let until = now_ms();
    let since = until - 8 * HOUR;
    let mut noted = alert("a1", &one, "high", since + 3 * HOUR);
    noted["title"] = json!("Input errors on Gi0/3");
    fixture(app).alerts.lock().push(noted);
    let saved = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": until, "author": "Sara"}),
    )
    .await;
    let incident = rpc(
        app,
        "incidents.create",
        json!({"title": "Errors", "started_at": since + 3 * HOUR, "device_ids": [one]}),
    )
    .await;
    // The reader's clock is two hours from this one.
    for minutes in [120, -120] {
        let zone = Zone::resolve(Some(minutes)).unwrap();
        for (method, id) in [
            ("handover.export", &saved["id"]),
            ("incidents.export", &incident["id"]),
        ] {
            let exported = rpc(
                app,
                method,
                json!({"id": id, "format": "html", "utc_offset_minutes": minutes}),
            )
            .await;
            let content = exported["content"].as_str().unwrap();
            let there = if method == "handover.export" {
                zone.time(since + 3 * HOUR)
            } else {
                zone.datetime(since + 3 * HOUR)
            };
            assert!(
                content.contains(&there),
                "{method} at {minutes}: no {there} in {content}"
            );
            assert!(
                content.contains(&zone.label()),
                "{method} does not name the clock: {content}"
            );
        }
    }
}

#[tokio::test]
async fn the_export_says_what_it_could_not_read() {
    let lab = lab(&["SW1"], With::nothing()).await;
    let app = &lab.app;
    let now = now_ms();
    let since = now - 8 * HOUR;
    rpc(
        app,
        "incidents.create",
        json!({"title": "HQ outage", "severity": "sev1", "started_at": since + HOUR,
               "device_ids": [lab.id("SW1")], "assignee": "mo"}),
    )
    .await;

    let exported = rpc(
        app,
        "handover.export",
        json!({"since": since, "until": now, "notes": "Watch SW1.", "author": "mo",
               "format": "markdown", "utc_offset_minutes": 0}),
    )
    .await;
    let markdown = exported["content"].as_str().unwrap();
    assert_eq!(exported["title"], "Shift handover");
    assert!(
        exported["filename"]
            .as_str()
            .unwrap()
            .starts_with("handover-")
    );
    assert!(markdown.contains("# Shift handover"));
    assert!(markdown.contains("**Shift:** "));
    assert!(
        markdown.contains("**Written by:** mo, not saved yet"),
        "{markdown}"
    );
    assert!(markdown.contains("Watch SW1."));
    assert!(
        markdown.contains("HQ outage (Sev 1, open), mo has it")
            || markdown.contains("HQ outage \\(Sev 1, open\\), mo has it"),
        "{markdown}"
    );
    // The features that are missing say so, each with its reason, in words.
    for heading in ["Alerts", "Planned work", "Changes", "Backups"] {
        assert!(
            markdown.contains(&format!(
                "## {heading}\n\n*Not available — This build of Nocturne has no such part.*"
            )),
            "{heading}: {markdown}"
        );
    }

    // And in the other formats.
    for format in ["html", "csv", "json"] {
        let exported = rpc(
            app,
            "handover.export",
            json!({"since": since, "until": now, "format": format,
                   "utc_offset_minutes": 0}),
        )
        .await;
        let content = exported["content"].as_str().unwrap();
        assert!(!content.is_empty(), "{format} is empty");
        assert!(
            content.to_lowercase().contains("not available") || content.contains("unavailable"),
            "{format} does not say what was missing"
        );
    }
    assert_eq!(
        app.rpc("handover.export", json!({"format": "markdown"}))
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
}

#[tokio::test]
async fn planned_work_does_not_deny_an_outage_that_took_more_than_it_covers() {
    let lab = lab(&["SW1", "SW2", "SW3"], With::all()).await;
    let app = &lab.app;
    let until = now_ms();
    let since = until - 2 * HOUR;
    // All three go down in the same minutes, at one site; the window has two.
    let silent: String = (0..119)
        .map(|minute| if (62..66).contains(&minute) { '0' } else { '1' })
        .collect();
    for name in ["SW1", "SW2", "SW3"] {
        let id = lab.id(name);
        backdate(app, &id, since - HOUR);
        rpc(
            app,
            "devices.update",
            json!({"id": id, "site": "Building B"}),
        )
        .await;
        reachability(app, &id, since, &silent);
    }
    let (starts_at, ends_at) = (since + HOUR, since + HOUR + 10 * MINUTE);
    fixture(app).maintenance.lock().push(json!({
        "id": "w1", "name": "New power supplies", "recurring": null, "note": "",
        "scope": {"device_ids": [lab.id("SW1"), lab.id("SW2")]},
        "starts_at": starts_at, "ends_at": ends_at,
    }));
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": until}),
    )
    .await;
    assert_eq!(handover["planned"][0]["also_down"], json!(2));
    assert_eq!(
        told(&handover, "planned"),
        [format!(
            "New power supplies, agreed {} to {}. 2 of the 2 devices it covers were down while \
             it ran",
            utc().time(starts_at),
            utc().time(ends_at)
        )]
    );
    let happened = told(&handover, "happened");
    assert_eq!(happened.len(), 1, "{happened:?}");
    assert!(
        happened[0].contains("“New power supplies”, which does not cover all of them"),
        "{happened:?}"
    );
}

#[tokio::test]
async fn an_outage_partly_outside_its_window_is_told_once() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let until = now_ms();
    let since = until - 4 * HOUR;
    backdate(app, &one, since - HOUR);
    // Down for three hours, and the work in the middle of it took one.
    let silent: String = (0..239)
        .map(|minute| {
            if (31..211).contains(&minute) {
                '0'
            } else {
                '1'
            }
        })
        .collect();
    reachability(app, &one, since, &silent);
    let (starts_at, ends_at) = (since + 90 * MINUTE, since + 150 * MINUTE);
    fixture(app).maintenance.lock().push(json!({
        "id": "w1", "name": "New power supply", "recurring": null, "note": "",
        "scope": {"device_ids": [one]}, "starts_at": starts_at, "ends_at": ends_at,
    }));
    // Its rule waited for an hour and rang a moment before the work began.
    // The word somebody wrote for it stands at one of the three.
    let rang = starts_at - 20_000;
    fixture(app)
        .alerts
        .lock()
        .push(alert("down", &one, "critical", rang));
    take_alert(app, "down", rang + MINUTE, "The supply is dead");

    let period = json!({"since": since, "until": until, "author": "Sara"});
    let saved = rpc(app, "handover.save", period).await;
    let handover = &saved["data"];
    let at = |minute: i64| utc().time(since + minute * MINUTE);
    let happened = told(handover, "happened");
    let planned = told(handover, "planned");
    assert_eq!((happened.len(), planned.len()), (2, 1), "{happened:#?}");
    assert!(
        happened[0]
            .contains("and did not answer yet when the planned work “New power supply” began")
            && happened[0].contains("The supply is dead"),
        "{happened:#?}"
    );
    assert!(
        happened[1].contains(", on from the planned work “New power supply”")
            && !happened[1].contains("The supply is dead"),
        "{happened:#?}"
    );
    assert_eq!(
        planned,
        [format!(
            "New power supply, agreed {} to {}. SW1 at Lab was still down when it ended, and had been \
             down before it began",
            at(90),
            at(150)
        )]
    );
    // Every minute of it once.
    let minutes: i64 = handover["happened"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["longest_ms"].as_i64().unwrap())
        .sum();
    assert!((179..=181).contains(&(minutes / MINUTE)), "{minutes}");
    assert_eq!(handover["planned"][0].get("also_down"), None);

    // And whoever comes after has read all three.
    let next = rpc(
        app,
        "handover.generate",
        json!({"since": since + 20 * MINUTE, "until": until + MINUTE}),
    )
    .await;
    assert_eq!(told(&next, "happened").len(), 0, "{next:#}");
    assert_eq!(told(&next, "planned").len(), 0, "{next:#}");
}

#[tokio::test]
async fn planned_work_is_not_called_quiet_when_nobody_could_have_seen_it() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let (one, two) = (lab.id("SW1"), lab.id("SW2"));
    let until = now_ms();
    let since = until - 2 * HOUR;
    for id in [&one, &two] {
        backdate(app, id, since - HOUR);
    }
    // SW1 is watched and never went down; nobody has ever watched SW2.
    reachability(app, &one, since, &"1".repeat(119));
    let window = |id: &str, name: &str, ids: Value| {
        json!({"id": id, "name": name, "scope": {"device_ids": ids}, "recurring": null, "note": "",
               "starts_at": since + HOUR, "ends_at": since + HOUR + 10 * MINUTE})
    };
    fixture(app).maintenance.lock().extend([
        window("w1", "New power supplies", json!([one, two])),
        window("w2", "Firmware", json!([two])),
    ]);
    audited(
        app,
        since,
        "maintenance.save",
        None,
        "Saved the maintenance window `New power supplies`",
        json!({"id": "w1", "starts_at": since + HOUR, "ends_at": since + HOUR + 10 * MINUTE}),
    );
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": until}),
    )
    .await;
    let (from, to) = (
        utc().time(since + HOUR),
        utc().time(since + HOUR + 10 * MINUTE),
    );
    assert_eq!(
        told(&handover, "planned"),
        [
            format!(
                "Firmware, agreed {from} to {to}. Whether anything it covers went down is not \
                 known: none of it is watched"
            ),
            format!(
                "New power supplies, agreed {from} to {to}. Of the 2 devices it covers 1 did not \
                 go down, 1 is not watched"
            ),
        ]
    );

    // And without the samples, not a word about how it went.
    fixture(app).fail("maintenance.list");
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": until}),
    )
    .await;
    assert_eq!(handover["planned"], Value::Null);
    assert!(
        handover["unavailable"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["section"] == json!("planned")),
        "{}",
        handover["unavailable"]
    );
}

#[tokio::test]
async fn a_night_has_the_changes_that_a_long_history_pushed_down_the_list() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let one = lab.id("SW1");
    let now = now_ms();
    let since = now - HOUR;
    let before = backup_at(app, &one, "hostname SW1\n", "scheduled", now - 50 * MINUTE);
    let after = backup_at(
        app,
        &one,
        "hostname SW1\nvlan 20\n",
        "post-change",
        now - 10 * MINUTE,
    );
    // Drafted weeks ago and applied tonight; six hundred were made since.
    let old = now - 500 * HOUR;
    {
        let fixture = fixture(app);
        let mut changes = fixture.changes.lock();
        changes.push(wrote(
            change(
                "c-old",
                "Add VLAN 20",
                "applied",
                &one,
                old,
                now - 10 * MINUTE,
            ),
            before,
            Some(after),
        ));
        for index in 0..600 {
            let at = old + index * MINUTE;
            changes.push(change(
                &format!("c{index}"),
                "Something else",
                "applied",
                "another device",
                at + 1,
                at + 2,
            ));
        }
    }
    let period = json!({"since": since, "until": now});
    let handover = rpc(app, "handover.generate", period.clone()).await;
    assert_eq!(handover["changes"]["applied"][0]["id"], "c-old");
    assert_eq!(handover["changes"]["truncated"], false);
    let moved = handover["config_changes"].as_array().unwrap();
    let row = moved
        .iter()
        .find(|row| row["version_id"] == json!(after))
        .unwrap();
    assert_eq!(row["made_by"]["id"], "c-old", "{row}");
    assert_eq!(row["unplanned"], false);

    // Past what one handover reads, it says so and accuses nobody.
    {
        let fixture = fixture(app);
        let mut changes = fixture.changes.lock();
        for index in 0..5_000 {
            let at = old + HOUR + index * 1_000;
            changes.push(change(
                &format!("d{index}"),
                "Something else",
                "applied",
                "another device",
                at + 1,
                now - 20 * MINUTE,
            ));
        }
    }
    let handover = rpc(app, "handover.generate", period).await;
    assert_eq!(handover["changes"]["truncated"], true);
    let moved = handover["config_changes"].as_array().unwrap();
    let row = moved
        .iter()
        .find(|row| row["version_id"] == json!(after))
        .unwrap();
    assert_eq!(
        (&row["made_by"], &row["unplanned"], &row["checked"]),
        (&Value::Null, &json!(false), &json!(false)),
        "{row}"
    );
    assert!(
        told(&handover, "changes")
            .iter()
            .any(|line| line.starts_with("There are more changes than one handover reads")),
        "{:#?}",
        told(&handover, "changes")
    );
}

#[tokio::test]
async fn planned_work_whose_window_was_tidied_away_in_the_morning_is_still_told() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let (since, until) = (now - 9 * HOUR, now - HOUR);
    let (starts_at, ends_at) = (since + HOUR, since + 2 * HOUR);
    audited(
        app,
        since,
        "maintenance.save",
        None,
        "Saved the maintenance window `Fibre cleaning`",
        json!({"id": "w1", "starts_at": starts_at, "ends_at": ends_at}),
    );
    audited(
        app,
        until + 10 * MINUTE,
        "maintenance.delete",
        None,
        "Deleted the maintenance window `Fibre cleaning`",
        json!({"id": "w1"}),
    );
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": until}),
    )
    .await;
    let planned = told(&handover, "planned");
    assert_eq!(planned.len(), 1, "{planned:#?}");
    assert!(
        planned[0].starts_with("Fibre cleaning, agreed ")
            && planned[0].contains(&format!(
                "It was removed at {}",
                utc().time(until + 10 * MINUTE)
            )),
        "{planned:#?}"
    );
}

#[tokio::test]
async fn a_weekly_window_that_was_deleted_is_told_for_the_week_it_was_in() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let (since, until) = (now - 9 * HOUR, now - HOUR);
    let first = since + HOUR - 3 * 7 * 24 * HOUR;
    audited(
        app,
        first - HOUR,
        "maintenance.save",
        None,
        "Saved the maintenance window `Saturday updates`",
        json!({"id": "w1", "starts_at": first, "ends_at": first + HOUR, "recurring": "weekly"}),
    );
    audited(
        app,
        until + 10 * MINUTE,
        "maintenance.delete",
        None,
        "Deleted the maintenance window `Saturday updates`",
        json!({"id": "w1"}),
    );
    let handover = rpc(
        app,
        "handover.generate",
        json!({"since": since, "until": until}),
    )
    .await;
    let planned = &handover["planned"];
    assert_eq!(planned.as_array().unwrap().len(), 1, "{planned}");
    assert_eq!(
        (&planned[0]["agreed_from"], &planned[0]["agreed_until"]),
        (&json!(since + HOUR), &json!(since + 2 * HOUR)),
        "its hours of this week, not those it was first given"
    );
}

#[tokio::test]
async fn a_night_nobody_recorded_is_not_a_quiet_night() {
    let lab = lab(&["SW1", "SW2"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let since = now - 4 * HOUR;
    // Watched until an hour before the shift, and then Nocturne was closed.
    for name in ["SW1", "SW2"] {
        let id = lab.id(name);
        backdate(app, &id, since - 10 * HOUR);
        reachability(app, &id, since - 2 * HOUR, &"1".repeat(60));
    }
    let period = json!({"since": since, "until": now});
    let handover = rpc(app, "handover.generate", period.clone()).await;
    assert_eq!(
        (
            &handover["devices"]["measured"],
            &handover["devices"]["not_recorded"],
            &handover["devices"]["without_reachability_samples"],
        ),
        (&json!(0), &json!(2), &json!(0)),
        "{}",
        handover["devices"]
    );
    assert!(told(&handover, "devices").contains(
        &"Nothing was recorded of 2 devices in this shift, so whether they went down is not known"
            .to_string()
    ));
    assert!(
        !told(&handover, "nothing")
            .iter()
            .any(|line| line.contains("outages")),
        "{:#?}",
        told(&handover, "nothing")
    );

    // One that was observed and stayed up is enough to have looked.
    reachability(app, &lab.id("SW1"), since, &"1".repeat(239));
    let handover = rpc(app, "handover.generate", period).await;
    assert!(
        told(&handover, "nothing")[0].contains("outages"),
        "{:#?}",
        told(&handover, "nothing")
    );
    assert!(
        told(&handover, "devices").contains(
            &"Nothing was recorded of 1 device in this shift, so whether it went down is not known"
                .to_string()
        )
    );
}

#[tokio::test]
async fn alerts_made_quiet_for_weeks_are_one_line_once_and_come_back_when_they_end() {
    let lab = lab(&["SW1", "SW2", "SW3"], With::all()).await;
    let app = &lab.app;
    let now = now_ms();
    let since = now - 8 * HOUR;
    let long = now + 21 * 24 * HOUR;
    for (index, name) in ["SW1", "SW2", "SW3"].into_iter().enumerate() {
        let mut quiet = alert(
            &format!("a{index}"),
            &lab.id(name),
            "low",
            since + index as i64 * MINUTE,
        );
        quiet["device"] = json!(name);
        quiet["rule_name"] = json!("Old firmware");
        quiet["snoozed_until"] = json!(long);
        fixture(app).alerts.lock().push(quiet);
    }
    let first = rpc(
        app,
        "handover.save",
        json!({"since": since, "until": now - HOUR, "author": "Sara"}),
    )
    .await;
    let taken = told(&first["data"], "taken");
    assert_eq!(taken.len(), 1, "{taken:#?}");
    assert!(
        taken[0].starts_with("Quiet until ")
            && taken[0].ends_with(": 3 × Old firmware: SW1 to SW3"),
        "{taken:#?}"
    );
    let line = &section(&first["data"], "taken")[0];
    assert_eq!(line["more"].as_array().unwrap().len(), 3, "{line}");

    // The next shift has read it.
    let next = json!({"since": now - HOUR, "until": now});
    let handover = rpc(app, "handover.generate", next.clone()).await;
    assert!(
        told(&handover, "taken").is_empty(),
        "{:#?}",
        told(&handover, "taken")
    );
    assert!(
        told(&handover, "known")
            .iter()
            .any(|line| line.contains("3 alerts that are quiet")),
        "{:#?}",
        told(&handover, "known")
    );

    // One that gets worse while it is quiet rings nowhere, so it is told.
    fixture(app).alerts.lock()[1]["severity"] = json!("critical");
    let handover = rpc(app, "handover.generate", next.clone()).await;
    let taken = told(&handover, "taken");
    assert_eq!(taken.len(), 1, "{taken:#?}");
    assert!(
        taken[0].starts_with("Quiet until ")
            && taken[0].ends_with(" on SW2, critical now and low in the last handover"),
        "{taken:#?}"
    );
    assert!(
        told(&handover, "known")
            .iter()
            .any(|line| line.contains("2 alerts that are quiet")),
        "{:#?}",
        told(&handover, "known")
    );
    fixture(app).alerts.lock()[1]["severity"] = json!("low");

    // And the night before they come back, it stands there again.
    let soon = now + 3 * HOUR;
    for row in fixture(app).alerts.lock().iter_mut() {
        row["snoozed_until"] = json!(soon);
    }
    rpc(
        app,
        "handover.save",
        json!({"since": now - 2 * HOUR, "until": now - HOUR, "author": "Sara"}),
    )
    .await;
    let handover = rpc(app, "handover.generate", next).await;
    let taken = told(&handover, "taken");
    assert_eq!(taken.len(), 1, "{taken:#?}");
    assert!(
        taken[0].contains("3 × Old firmware"),
        "the last handover has it too, and they ring in this shift: {taken:#?}"
    );
}

#[tokio::test]
async fn a_time_no_shift_ever_had_is_refused_and_breaks_nothing() {
    let lab = lab(&["SW1"], With::all()).await;
    let app = &lab.app;
    fixture(app).maintenance.lock().push(json!({
        "id": "w1", "name": "Weekly", "recurring": "weekly", "note": "", "scope": {},
        "starts_at": now_ms(), "ends_at": now_ms() + HOUR,
    }));
    for since in [i64::MIN, i64::MIN + 1, -1] {
        for params in [
            json!({"since": since}),
            json!({"since": since, "until": since + 1}),
        ] {
            assert_eq!(
                refused(app, "handover.generate", params).await.code,
                "invalid"
            );
        }
        let export = json!({"since": since, "format": "html"});
        assert_eq!(
            refused(app, "handover.export", export).await.code,
            "invalid"
        );
        let save = json!({"since": since, "author": "Sara"});
        assert_eq!(refused(app, "handover.save", save).await.code, "invalid");
        let line = json!({"text": "x", "author": "Sara", "at": since});
        assert_eq!(refused(app, "ops.log.add", line).await.code, "invalid");
    }
    // All there is, is asked for with the beginning of time.
    rpc(
        app,
        "handover.export",
        json!({"since": 0, "format": "html"}),
    )
    .await;
}
