//! Tasks: a saved "what to run, and where", and the one name a schedule or a
//! trigger points at.

mod common;

use std::sync::atomic::Ordering;

use common::{Changes, Gate, app_on, crash_copy, eventually, lab, results, state_of, until};
use serde_json::{Value, json};

async fn task(lab: &nocturne_app::testing::Lab, action: Value, select: Value) -> Value {
    lab.app
        .rpc(
            "tasks.save",
            json!({"name": "Nightly versions", "description": "what everything is running",
                   "select": select, "action": action}),
        )
        .await
        .expect("tasks.save")
}

#[tokio::test]
async fn a_task_keeps_a_filter_and_resolves_it_every_time_it_runs() {
    let lab = lab(&["SW1"]).await;
    let saved = task(
        &lab,
        json!({"type": "commands", "commands": ["show version"]}),
        json!({"filter": {"site": "Lab"}}),
    )
    .await;
    let id = saved["id"].as_str().expect("an id").to_string();
    assert_eq!(saved["select"]["filter"]["site"], json!("Lab"));
    assert!(saved["last_run_at"].is_null());

    let started = lab
        .app
        .rpc("tasks.run", json!({"id": id}))
        .await
        .expect("tasks.run");
    let run_id = started["run_id"].as_str().expect("a run id").to_string();
    common::finished(&lab.app, &started).await;
    let first = results(&lab.app, &run_id).await;
    assert_eq!(first.len(), 1, "one device matched when it ran");

    // A second device appears in the same site; the same task now covers it.
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "SW2", "address": "10.0.0.2", "site": "Lab"}),
        )
        .await
        .expect("devices.create");
    let started = lab
        .app
        .rpc("tasks.run", json!({"id": id}))
        .await
        .expect("tasks.run");
    let run_id = started["run_id"].as_str().expect("a run id").to_string();
    common::finished(&lab.app, &started).await;
    let results = results(&lab.app, &run_id).await;
    assert_eq!(results.len(), 2, "the list was never written down");
    assert_eq!(state_of(&results, "SW1"), "ok");
    assert_eq!(
        state_of(&results, "SW2"),
        "unreached",
        "and the new one, which is not really there, says so"
    );
}

#[tokio::test]
async fn a_task_records_how_its_last_run_went() {
    let lab = lab(&["SW1"]).await;
    let saved = task(
        &lab,
        json!({"type": "commands", "commands": ["show version"]}),
        json!({"device_ids": [lab.id("SW1")]}),
    )
    .await;
    let id = saved["id"].as_str().expect("an id").to_string();
    let started = lab
        .app
        .rpc("tasks.run", json!({"id": id}))
        .await
        .expect("tasks.run");
    let run_id = started["run_id"].as_str().expect("a run id").to_string();
    common::finished(&lab.app, &started).await;

    // The outcome is recorded once the run is in.
    let id_for_wait = id.clone();
    let app = lab.app.clone();
    until(move || {
        app.store()
            .get::<Value>("automation.tasks", &id_for_wait)
            .ok()
            .flatten()
            .map(|task| !task["last_ok"].is_null())
            .unwrap_or(false)
    })
    .await;
    let stored = lab
        .app
        .rpc("tasks.get", json!({"id": id}))
        .await
        .expect("tasks.get");
    assert_eq!(stored["last_run_id"], json!(run_id));
    assert_eq!(stored["last_ok"], json!(true));
    assert!(stored["last_run_at"].as_i64().is_some());

    // A run with an unreachable device is not a run that went well.
    lab.app
        .rpc(
            "devices.create",
            json!({"name": "GHOST", "profile": "test_ios", "credential_id": lab.credential_id,
                   "lab": {"lab_id": "testlab", "node": "NOPE"}}),
        )
        .await
        .expect("the ghost");
    lab.app
        .rpc(
            "tasks.save",
            json!({"id": id, "name": "Nightly versions",
                   "select": {"filter": {}},
                   "action": {"type": "commands", "commands": ["show version"]}}),
        )
        .await
        .expect("tasks.save");
    let started = lab
        .app
        .rpc("tasks.run", json!({"id": id}))
        .await
        .expect("tasks.run");
    common::finished(&lab.app, &started).await;
    let app = lab.app.clone();
    let id_for_wait = id.clone();
    until(move || {
        app.store()
            .get::<Value>("automation.tasks", &id_for_wait)
            .ok()
            .flatten()
            .map(|task| task["last_ok"] == json!(false))
            .unwrap_or(false)
    })
    .await;
}

#[tokio::test]
async fn a_task_can_be_a_template_and_then_it_produces_a_change() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "templates.save",
            json!({"id": "ntp", "name": "NTP", "kind": "config",
                   "body": "ntp server {{ server }}",
                   "variables": [{"name": "server", "kind": "ip", "required": true}]}),
        )
        .await
        .expect("templates.save");
    let saved = task(
        &lab,
        json!({"type": "template", "template_id": "ntp", "vars": {"server": "192.0.2.1"}}),
        json!({"filter": {}}),
    )
    .await;
    let result = lab
        .app
        .rpc("tasks.run", json!({"id": saved["id"]}))
        .await
        .expect("tasks.run");
    assert_eq!(result["change_id"], json!("chg-1"));
    let created = lab.app.state::<Changes>();
    assert_eq!(created.created.lock().expect("lock").len(), 1);
    assert!(!lab.fake("SW1").running_config().contains("ntp server"));
}

#[tokio::test]
async fn a_dry_run_of_a_task_changes_nothing_and_is_not_recorded_as_a_run() {
    let lab = lab(&["SW1"]).await;
    let saved = task(
        &lab,
        json!({"type": "commands", "commands": ["show version"]}),
        json!({"filter": {}}),
    )
    .await;
    let started = lab
        .app
        .rpc("tasks.run", json!({"id": saved["id"], "dry_run": true}))
        .await
        .expect("tasks.run");
    common::finished(&lab.app, &started).await;
    assert!(lab.fake("SW1").seen().is_empty());
    let stored = lab
        .app
        .rpc("tasks.get", json!({"id": saved["id"]}))
        .await
        .expect("tasks.get");
    assert!(
        stored["last_run_at"].is_null(),
        "a dry run is not the task's last run: {stored:?}"
    );
}

#[tokio::test]
async fn one_run_can_be_narrowed_to_one_device_without_changing_the_task() {
    let lab = lab(&["SW1", "SW2"]).await;
    let saved = task(
        &lab,
        json!({"type": "commands", "commands": ["show version"]}),
        json!({"filter": {"site": "Lab"}}),
    )
    .await;
    let started = lab
        .app
        .rpc(
            "tasks.run",
            json!({"id": saved["id"], "device_ids": [lab.id("SW2")]}),
        )
        .await
        .expect("tasks.run");
    let run_id = started["run_id"].as_str().expect("a run id").to_string();
    common::finished(&lab.app, &started).await;
    let results = results(&lab.app, &run_id).await;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["name"], json!("SW2"));
    assert!(lab.fake("SW1").seen().is_empty());

    // The task itself still says what it said.
    let stored = lab
        .app
        .rpc("tasks.get", json!({"id": saved["id"]}))
        .await
        .expect("tasks.get");
    assert_eq!(stored["select"]["filter"]["site"], json!("Lab"));
}

#[tokio::test]
async fn a_task_that_could_never_run_is_not_saved() {
    let lab = lab(&["SW1"]).await;
    for (name, select, action, wanted) in [
        (
            "no devices",
            json!({}),
            json!({"type": "commands", "commands": ["show version"]}),
            "a task needs devices",
        ),
        (
            "no commands",
            json!({"filter": {}}),
            json!({"type": "commands", "commands": []}),
            "needs commands",
        ),
        (
            "no such playbook",
            json!({"filter": {}}),
            json!({"type": "playbook", "playbook_id": "nope"}),
            "playbook `nope`",
        ),
        (
            "no such template",
            json!({"filter": {}}),
            json!({"type": "template", "template_id": "nope"}),
            "template `nope`",
        ),
        (
            "no playbook path",
            json!({"filter": {}}),
            json!({"type": "ansible", "playbook_path": "  "}),
            "needs a playbook path",
        ),
        (
            "a playbook that does not validate",
            json!({"filter": {}}),
            json!({"type": "playbook", "yaml": "steps:\n  - commands: [reload]\n"}),
            "does not validate",
        ),
    ] {
        let err = lab
            .app
            .rpc(
                "tasks.save",
                json!({"name": "Bad", "select": select, "action": action}),
            )
            .await
            .err()
            .unwrap_or_else(|| panic!("`{name}` should not be saved"));
        assert!(
            err.message.contains(wanted),
            "`{name}`: {} does not mention {wanted}",
            err.message
        );
    }
    assert!(
        lab.app
            .rpc("tasks.list", json!({}))
            .await
            .expect("tasks.list")
            .as_array()
            .expect("array")
            .is_empty()
    );

    let err = lab
        .app
        .rpc(
            "tasks.save",
            json!({"name": "  ", "action": {"type": "commands"}}),
        )
        .await
        .expect_err("a task needs a name");
    assert_eq!(err.code, "invalid");
}

#[tokio::test]
async fn a_task_is_listed_edited_and_deleted() {
    let lab = lab(&["SW1"]).await;
    let saved = task(
        &lab,
        json!({"type": "commands", "commands": ["show version"]}),
        json!({"filter": {}}),
    )
    .await;
    let id = saved["id"].as_str().expect("an id").to_string();
    assert_eq!(
        lab.app
            .rpc("tasks.list", json!({}))
            .await
            .expect("tasks.list")
            .as_array()
            .expect("array")
            .len(),
        1
    );
    let edited = lab
        .app
        .rpc(
            "tasks.save",
            json!({"id": id, "name": "Renamed", "select": {"filter": {}},
                   "action": {"type": "commands", "commands": ["show clock"]}}),
        )
        .await
        .expect("tasks.save");
    assert_eq!(edited["name"], json!("Renamed"));
    assert_eq!(edited["created_at"], saved["created_at"], "same task");
    assert_eq!(
        lab.app
            .rpc("tasks.delete", json!({"id": id}))
            .await
            .expect("tasks.delete")["deleted"],
        json!(true)
    );
    assert_eq!(
        lab.app
            .rpc("tasks.get", json!({"id": id}))
            .await
            .expect_err("gone")
            .code,
        "not_found"
    );
}

#[tokio::test]
async fn a_task_that_runs_a_playbook_runs_it() {
    let lab = lab(&["SW1"]).await;
    let saved = task(
        &lab,
        json!({"type": "playbook",
               "yaml": "name: Read\nsteps:\n  - name: Read\n    commands: [show version]\n"}),
        json!({"filter": {}}),
    )
    .await;
    let started = lab
        .app
        .rpc("tasks.run", json!({"id": saved["id"]}))
        .await
        .expect("tasks.run");
    let run_id = started["run_id"].as_str().expect("a run id").to_string();
    common::finished(&lab.app, &started).await;
    let run = lab
        .app
        .rpc("runner.get", json!({"run_id": run_id}))
        .await
        .expect("runner.get")["run"]
        .clone();
    assert_eq!(run["kind"], json!("playbook"));
    assert_eq!(run["task_id"], saved["id"]);
    assert_eq!(
        lab.app
            .rpc("runner.runs", json!({"task_id": saved["id"]}))
            .await
            .expect("runner.runs")
            .as_array()
            .expect("array")
            .len(),
        1,
        "history can be read back by task"
    );
}

// ------------------------------------------- what a run in flight leaves

#[tokio::test]
async fn a_task_deleted_or_edited_while_it_runs_is_not_put_back_as_it_was() {
    let lab = lab(&["SW1"]).await;
    lab.app
        .rpc(
            "templates.save",
            json!({"id": "ntp", "name": "NTP", "kind": "config",
                   "body": "ntp server {{ server }}",
                   "variables": [{"name": "server", "kind": "ip", "required": true}]}),
        )
        .await
        .expect("templates.save");
    let gate = lab.app.state::<Gate>();
    gate.hold_changes.store(true, Ordering::SeqCst);

    for (what, edit) in [
        ("deleted", None),
        (
            "edited",
            Some(
                json!({"name": "Renamed while it ran", "select": {"filter": {}},
                        "action": {"type": "template", "template_id": "ntp",
                                   "vars": {"server": "192.0.2.9"}}}),
            ),
        ),
    ] {
        let saved = task(
            &lab,
            json!({"type": "template", "template_id": "ntp", "vars": {"server": "192.0.2.1"}}),
            json!({"filter": {}}),
        )
        .await;
        let id = saved["id"].as_str().expect("an id").to_string();
        let calls = gate.calls();
        let app = lab.app.clone();
        let running = {
            let id = id.clone();
            tokio::spawn(async move { app.rpc("tasks.run", json!({"id": id})).await })
        };
        // The template is rendered and `changes.create` has the lines.
        eventually(10, || gate.calls() == calls + 1).await;
        match &edit {
            None => {
                lab.app
                    .rpc("tasks.delete", json!({"id": id}))
                    .await
                    .expect("tasks.delete");
            }
            Some(edit) => {
                let mut params = edit.clone();
                params["id"] = json!(id);
                lab.app.rpc("tasks.save", params).await.expect("tasks.save");
            }
        }
        gate.open(1);
        running.await.expect("the run finished").expect("tasks.run");

        let stored: Option<Value> = lab
            .app
            .store()
            .get("automation.tasks", &id)
            .expect("the store answers");
        match edit {
            None => assert!(
                stored.is_none(),
                "{what}: the run brought it back: {stored:?}"
            ),
            Some(_) => {
                let stored = stored.expect("still there");
                assert_eq!(stored["name"], json!("Renamed while it ran"), "{what}");
                assert_eq!(
                    stored["action"]["vars"]["server"],
                    json!("192.0.2.9"),
                    "{what}: the edit was kept"
                );
                assert!(
                    stored["last_run_at"].as_i64().is_some(),
                    "{what}: the run is recorded"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_run_the_process_did_not_live_through_is_closed_when_it_comes_back() {
    let dir = tempfile::tempdir().expect("a data directory");
    let app = app_on(dir.path());
    let device = app
        .rpc(
            "devices.create",
            json!({"name": "SW9", "address": "192.0.2.9"}),
        )
        .await
        .expect("devices.create");
    // A playbook that waits an hour holds its run open the whole time.
    let saved = app
        .rpc(
            "tasks.save",
            json!({"name": "Slow", "select": {"device_ids": [device["id"]]},
                   "action": {"type": "playbook",
                              "yaml": "name: Slow\nsteps:\n  - name: Wait\n    pause: 3600\n"}}),
        )
        .await
        .expect("tasks.save");
    let started = app
        .rpc("tasks.run", json!({"id": saved["id"]}))
        .await
        .expect("tasks.run");
    let run_id = started["run_id"].as_str().expect("a run id").to_string();

    // The process ends while it waits.
    let left = crash_copy(dir.path());
    let restarted = app_on(left.path());

    let detail = restarted
        .rpc("runner.get", json!({"run_id": run_id}))
        .await
        .expect("runner.get");
    let run = &detail["run"];
    assert!(
        run["finished_at"].as_i64().is_some(),
        "it is no longer running: {run}"
    );
    assert_eq!(run["cancelled"], json!(true));
    assert_eq!(run["devices"], json!(1));
    assert_eq!(run["skipped"], json!(1), "{run}");
    assert_eq!(detail["results"].as_array().expect("results").len(), 1);
    let result = &detail["results"][0];
    assert_eq!(result["device_id"], device["id"]);
    assert_eq!(result["name"], json!("SW9"));
    assert_eq!(result["state"], json!("skipped"));
    assert!(
        result["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("Nocturne was closed")),
        "it says why there is nothing from this device: {result}"
    );

    let task = restarted
        .rpc("tasks.get", json!({"id": saved["id"]}))
        .await
        .expect("tasks.get");
    assert_eq!(task["last_run_id"], json!(run_id));
    assert_eq!(
        task["last_ok"],
        json!(false),
        "a run cut short did not go well: {task}"
    );
}

#[tokio::test]
async fn an_earlier_run_that_ends_later_does_not_overwrite_how_the_last_one_went() {
    // Two runs of one task: the first waits on SW1 and then fails there; the
    // second, on SW2 alone, goes well and is over first. The task's last run
    // is the second one, so the first one's outcome is not the task's.
    let lab = lab(&["SW1", "SW2"]).await;
    let yaml = "name: Slow on SW1\nsteps:\n  - name: Wait\n    when: \"device.name == 'SW1'\"\n    \
                pause: 2\n  - name: Fail on SW1\n    when: \"device.name == 'SW1'\"\n    assert:\n      \
                that: \"false\"\n";
    let saved = task(
        &lab,
        json!({"type": "playbook", "yaml": yaml}),
        json!({"filter": {}}),
    )
    .await;
    let run = |device: &str| {
        let app = lab.app.clone();
        let params = json!({"id": saved["id"], "device_ids": [lab.id(device)]});
        async move { app.rpc("tasks.run", params).await.expect("tasks.run") }
    };
    let first = run("SW1").await;
    let second = run("SW2").await;
    common::finished(&lab.app, &second).await;
    let app = lab.app.clone();
    let id = saved["id"].as_str().expect("an id").to_string();
    let last_ok = move || {
        app.store()
            .get::<Value>("automation.tasks", &id)
            .ok()
            .flatten()
            .map(|task| task["last_ok"].clone())
            .unwrap_or(Value::Null)
    };
    eventually(10, || last_ok() == json!(true)).await;

    let job = common::finished(&lab.app, &first).await;
    assert_eq!(job.state, nocturne_app::jobs::JobState::Succeeded);
    let first_run = results(&lab.app, first["run_id"].as_str().expect("a run id")).await;
    assert_eq!(
        state_of(&first_run, "SW1"),
        "failed",
        "the first run did not go well"
    );
    // Its outcome is written, if at all, the moment its job ends.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let stored = lab
        .app
        .rpc("tasks.get", json!({"id": saved["id"]}))
        .await
        .expect("tasks.get");
    assert_eq!(stored["last_run_id"], second["run_id"]);
    assert_eq!(stored["last_ok"], json!(true), "{stored}");
}
