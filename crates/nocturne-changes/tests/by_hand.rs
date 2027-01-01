//! Device types Nocturne works nothing out for (`config.computed: false`,
//! RouterOS): what would have to be worked out is refused, lines a person
//! typed go through and stay, and the record says what is on the device.
//!
//! The fake device keeps any line it does not know as a line of its own,
//! which is enough of a RouterOS export for the pipeline; what real routers
//! do with the same cases was tried by hand on 7.16.2 and 6.49.17.

mod common;

use common::*;
use nocturne_app::App;
use nocturne_app::jobs::JobState;
use nocturne_app::testing::Lab;
use serde_json::{Value, json};

const CONFIG: &str = "\
/interface bridge add name=bridge1
/ip address add address=192.168.88.1/24 interface=bridge1
/ip firewall filter add action=accept chain=input src-address=10.0.0.0/8
/ip firewall filter add action=drop chain=input
";

const WHY: &str = "Nocturne cannot yet work out by itself how to bring a MikroTik to a given configuration. Type the lines you want, or compare the two versions and do it by hand.";

const DNS: &str = "/ip dns static add address=10.0.0.40 name=printer.lab";
const NTP: &str = "/system ntp client set enabled=yes";
const QUEUE: &str = "/queue simple add max-limit=10M/10M name=desk target=10.0.0.9/32";

fn lines(lines: &[&str]) -> Value {
    json!({"type": "lines", "lines": lines})
}

/// The fake has no CDP neighbours to lose and its ports are not read.
fn plain() -> Value {
    json!({"verify": {"neighbors": false, "interfaces": false}})
}

fn result(change: &Value) -> &Value {
    &change["targets"][0]["result"]
}

fn check<'a>(change: &'a Value, name: &str) -> &'a Value {
    result(change)["verification"]
        .as_array()
        .expect("checks")
        .iter()
        .find(|check| check["name"] == name)
        .unwrap_or_else(|| panic!("no check `{name}` in {change:#}"))
}

fn step<'a>(change: &'a Value, name: &str) -> &'a Value {
    result(change)["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .find(|step| step["name"] == name)
        .unwrap_or_else(|| panic!("no step `{name}` in {:#}", result(change)["steps"]))
}

fn error(change: &Value) -> &str {
    result(change)["error"].as_str().expect("an error")
}

/// The configuration lines (not reads) the device was sent.
fn sent(lab: &Lab) -> Vec<String> {
    lab.fake("R1")
        .seen()
        .into_iter()
        .filter(|line| line.starts_with('/'))
        .collect()
}

/// The lines of `result.difference` with this tag.
fn different(change: &Value, tag: &str) -> Vec<String> {
    result(change)["difference"]["lines"]
        .as_array()
        .expect("a difference")
        .iter()
        .filter(|line| line["tag"] == tag)
        .map(|line| line["text"].as_str().unwrap().to_string())
        .collect()
}

async fn refused_plan(app: &App, device: &str, intent: Value, options: Value) -> String {
    let created = app
        .rpc(
            "changes.create",
            json!({"title": "refused", "targets": [{"device_id": device, "intent": intent}], "options": options}),
        )
        .await
        .expect("create");
    let id = created["id"].clone();
    let job = try_job(app, "changes.plan", json!({"id": id}))
        .await
        .expect("a job");
    assert_eq!(job.state, JobState::Failed);
    let change = app.rpc("changes.get", json!({"id": id})).await.unwrap();
    assert_eq!(change["state"], "draft");
    assert!(plan(&change).is_null(), "there is nothing to approve");
    job.error.expect("why")
}

#[tokio::test]
async fn nothing_that_would_have_to_be_worked_out_is_planned_and_the_person_is_told_what_to_do() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    let id = lab.id("R1");
    for exact in [true, false] {
        let intent =
            json!({"type": "intended", "config": format!("{CONFIG}{DNS}\n"), "exact": exact});
        let said = refused_plan(app, &id, intent.clone(), json!({})).await;
        assert!(said.ends_with(WHY), "{said}");
        let err = app
            .rpc(
                "changes.preview",
                json!({"device_id": id, "intent": intent}),
            )
            .await
            .unwrap_err();
        assert_eq!(err.message, WHY);
    }
    assert!(sent(&lab).is_empty(), "{:?}", sent(&lab));
}

#[tokio::test]
async fn before_approval_the_plan_says_that_nothing_takes_a_line_back_and_the_name_is_typed_out() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    // A line no rule about protected resources knows.
    let change = planned(app, &lab.id("R1"), lines(&[DNS]), plain()).await;
    let warnings = plan(&change)["warnings"].as_array().unwrap();
    let first = warnings[0].as_str().unwrap();
    assert!(
        first.starts_with("There is no dead-man switch on this device type")
            && first.contains("cannot be taken back from here"),
        "the first thing it says: {warnings:#?}"
    );
    assert_eq!(hit_kinds(&change), vec!["no_dead_man_switch"]);
    assert_eq!(plan(&change)["no_way_back"], WHY);
    assert!(rollback(&change).is_empty());

    let id = change["id"].clone();
    let hash = plan(&change)["plan_hash"].clone();
    let err = app
        .rpc("changes.approve", json!({"id": id, "plan_hashes": [hash]}))
        .await
        .unwrap_err();
    assert!(
        err.message.contains("no dead-man switch") && err.message.contains("`R1`"),
        "{}",
        err.message
    );
    assert!(!err.message.contains("protected"), "{}", err.message);
    app.rpc(
        "changes.approve",
        json!({"id": id, "plan_hashes": [hash], "confirm": {"R1": "R1"}}),
    )
    .await
    .expect("with the name typed out");

    // A list counts the protected resources a change touches, and this is none.
    let listed = app.rpc("changes.list", json!({})).await.unwrap();
    assert_eq!(listed[0]["protected_hits"], 0, "{listed:#}");

    // A device type with a switch is asked for nothing of the kind.
    app.rpc(
        "devices.update",
        json!({"id": lab.id("R1"), "profile": VERIFIED_PROFILE}),
    )
    .await
    .unwrap();
    load(
        &lab,
        "R1",
        &BASE_CONFIG.replace("hostname SW1", "hostname R1"),
    );
    let other = planned(
        app,
        &lab.id("R1"),
        lines(&["interface GigabitEthernet0/2", "description desk 14"]),
        json!({}),
    )
    .await;
    assert!(hit_kinds(&other).is_empty(), "{:?}", hit_kinds(&other));
    assert_eq!(plan(&other)["no_way_back"], "");
}

#[tokio::test]
async fn a_dead_man_switch_that_was_asked_for_and_does_not_exist_is_not_passed_over() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    let id = lab.id("R1");
    let said = refused_plan(app, &id, lines(&[DNS]), json!({"guard_minutes": 10})).await;
    assert!(said.contains("asks for a dead-man switch"), "{said}");
    assert!(said.contains("cannot be taken back from here"), "{said}");
    // Saying that none is wanted is an answer, and the change is planned.
    planned(app, &id, lines(&[DNS]), json!({"guard_minutes": 0})).await;
    assert!(sent(&lab).is_empty(), "{:?}", sent(&lab));
}

#[tokio::test]
async fn an_accepted_line_is_kept_and_what_nobody_predicted_is_neither_a_failure_nor_a_pass() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    let change = planned(app, &lab.id("R1"), lines(&[DNS, NTP]), plain()).await;
    assert_eq!(plan(&change)["predicted_sha256"], "");
    let applied = apply(app, &change).await;

    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    assert_eq!(applied["state"], "applied");
    assert_eq!(
        sent(&lab),
        vec![DNS, NTP],
        "the typed lines and nothing else"
    );
    let configuration = check(&applied, "configuration");
    assert_eq!(configuration["not_run"], true, "{configuration}");
    assert!(
        configuration["detail"]
            .as_str()
            .unwrap()
            .starts_with("not checked against a prediction"),
        "{configuration}"
    );
    let verified = step(&applied, "verify")["detail"].as_str().unwrap();
    assert!(
        verified.contains("0 checks passed")
            && verified.contains("not checked against a prediction"),
        "{verified}"
    );
    assert_eq!(different(&applied, "+"), vec![DNS, NTP]);
    assert!(different(&applied, "-").is_empty());

    // Nothing to save is no failure to save.
    let save = step(&applied, "save");
    assert_eq!(save["ok"], true, "{save}");
    assert!(
        save["detail"].as_str().unwrap().contains("by itself"),
        "{save}"
    );
}

#[tokio::test]
async fn a_line_refused_in_the_middle_stops_there_says_which_are_in_and_sends_nothing_back() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    lab.fake("R1").with(|state| state.reject.push("ntp".into()));
    let change = planned(app, &lab.id("R1"), lines(&[DNS, NTP, QUEUE]), plain()).await;
    let applied = apply(app, &change).await;

    assert_eq!(sent(&lab), vec![DNS, NTP], "nothing after the refusal");
    assert_eq!(target_state(&applied), "left_as_is", "{applied:#}");
    assert_eq!(
        applied["state"], "partially_applied",
        "a failed change could be planned again, over the lines that are in"
    );
    let said = error(&applied);
    for part in [
        "the device rejected `/system ntp client",
        "The device accepted line 1 of 3 and has it.",
        "It refused line 2.",
        "Line 3 was not sent.",
        "Nothing was sent to undo the change.",
    ] {
        assert!(said.contains(part), "`{part}` is not in: {said}");
    }
    assert_eq!(different(&applied, "+"), vec![DNS]);
    assert!(result(&applied)["after_version_id"].is_i64());
    let way_back = step(&applied, "way back");
    assert_eq!(way_back["ok"], false);
    assert!(way_back["detail"].as_str().unwrap().ends_with(WHY));
    assert!(!steps(&applied).contains(&"rollback".to_string()));
    let id = applied["id"].clone();
    let err = app
        .rpc("changes.plan", json!({"id": id}))
        .await
        .unwrap_err();
    assert_eq!(err.code, "conflict", "{}", err.message);
    // It counts as changed: what is refused is working out the way back.
    let err = app
        .rpc("changes.rollback", json!({"id": applied["id"]}))
        .await
        .unwrap_err();
    assert_eq!(err.message, WHY);
}

#[tokio::test]
async fn a_first_line_refused_leaves_nothing_and_the_record_says_it_looked() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    lab.fake("R1")
        .with(|state| state.reject.push("static".into()));
    let change = planned(app, &lab.id("R1"), lines(&[DNS, NTP]), plain()).await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "failed");
    assert_eq!(applied["state"], "failed");
    let said = error(&applied);
    assert!(
        said.contains("None of the lines was accepted.")
            && said.contains("reads the same as before"),
        "{said}"
    );
    assert_eq!(sent(&lab), vec![DNS]);

    // Unless the device is different all the same: then it is not clean.
    let fake = lab.fake("R1").clone();
    when_step(app, "apply", move || {
        fake.with(|state| state.apply(&[QUEUE]).expect("somebody else's line"));
    });
    let change = planned(app, &lab.id("R1"), lines(&[DNS]), plain()).await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "left_as_is", "{applied:#}");
    assert_eq!(different(&applied, "+"), vec![QUEUE]);
}

#[tokio::test]
async fn a_check_that_fails_after_the_lines_were_taken_sends_nothing_back() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    lab.fake("R1")
        .with(|state| state.unreachable.push("192.0.2.7".into()));
    let options =
        json!({"verify": {"neighbors": false, "interfaces": false, "pings": ["192.0.2.7"]}});
    let change = planned(app, &lab.id("R1"), lines(&[DNS]), options).await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "left_as_is", "{applied:#}");
    assert_eq!(sent(&lab), vec![DNS]);
    let said = error(&applied);
    assert!(
        said.starts_with("ping 192.0.2.7:")
            && said.contains("The line was accepted and is on the device."),
        "{said}"
    );
    assert_eq!(different(&applied, "+"), vec![DNS]);
    assert_eq!(check(&applied, "ping 192.0.2.7")["ok"], false);
    // In the device type's own words: a bare ping never ends on some, and the
    // change would wait for it for ever.
    assert!(
        lab.fake("R1")
            .seen()
            .contains(&"ping 192.0.2.7 count=4".to_string())
    );
}

#[tokio::test]
async fn an_interface_the_lines_switch_off_is_meant_to_be_down() {
    let config = "interface GigabitEthernet0/1\n switchport mode trunk\ninterface GigabitEthernet0/2\n switchport mode access\n";
    let lab = routers(&["R1"], config).await;
    let app = &lab.app;
    let checked = json!({"verify": {"neighbors": false, "interfaces": true}});
    // The fake does not know RouterOS's own words for it, so what they do is
    // done to it while the change runs.
    let fake = lab.fake("R1").clone();
    when_step(app, "apply", move || {
        fake.with(|state| {
            state
                .apply(&["interface GigabitEthernet0/2", "shutdown"])
                .expect("switched off")
        });
    });
    let change = planned(
        app,
        &lab.id("R1"),
        lines(&["/interface disable [find name=\"GigabitEthernet0/2\"]"]),
        checked.clone(),
    )
    .await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    let ports = check(&applied, "interfaces")["detail"].as_str().unwrap();
    assert!(
        ports.contains("switched off") && ports.contains("0/2"),
        "{ports}"
    );

    // One that lost its link and is still switched on was not meant to.
    let fake = lab.fake("R1").clone();
    when_step(app, "apply", move || {
        fake.with(|state| state.link_down.push("GigabitEthernet0/1".into()));
    });
    let change = planned(app, &lab.id("R1"), lines(&[DNS]), checked).await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "left_as_is", "{applied:#}");
    assert!(error(&applied).contains("GigabitEthernet0/1"));
}

#[tokio::test]
async fn a_lost_session_is_followed_by_a_look_and_not_by_commands() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    impatient(app).await;
    lab.fake("R1")
        .with(|state| state.drop_on = Some(NTP.into()));
    let change = planned(app, &lab.id("R1"), lines(&[DNS, NTP, QUEUE]), plain()).await;
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "left_as_is", "{applied:#}");
    assert_eq!(sent(&lab), vec![DNS, NTP], "reached again, and only read");
    assert!(error(&applied).contains("How many of the lines reached the device is not known"));
    assert_eq!(different(&applied, "+"), vec![DNS]);

    // Gone for good: what is on it is not known, and that is what it says.
    lab.fake("R1").clear_seen();
    let change = planned(app, &lab.id("R1"), lines(&[QUEUE, NTP]), plain()).await;
    let gone = app.clone();
    when_step(app, "backup", move || {
        gone.state::<nocturne_app::connect::ConnectState>()
            .set_sim_connector(std::sync::Arc::new(nocturne_app::testing::FakeSim {
                devices: Vec::new(),
            }));
    });
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "left_as_is", "{applied:#}");
    assert!(result(&applied)["difference"].is_null());
    assert!(
        error(&applied).contains("may be half-changed"),
        "{}",
        error(&applied)
    );
}

#[tokio::test]
async fn a_dead_man_switch_is_left_armed_over_lines_that_nothing_takes_back() {
    // A device type nothing is worked out for that has a switch all the same:
    // it is then the only way back there is.
    let guarded = routeros_profile().replacen(
        "policy:\n",
        "  guard:\n    name: reload timer\n    arm: ['reload in {minutes}']\n    disarm: ['reload cancel']\n    effect: The device goes back to what it held before.\npolicy:\n",
        1,
    );
    let lab = lab_with(&["R1"], &[guarded]).await;
    let app = &lab.app;
    let id = lab.id("R1");
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros"}),
    )
    .await
    .unwrap();
    load(&lab, "R1", CONFIG);
    let armed = |lab: &Lab| lab.fake("R1").with(|state| state.reload_in.is_some());
    let options = json!({"guard_minutes": 10, "verify": {"neighbors": false, "interfaces": false}});

    lab.fake("R1").with(|state| state.reject.push("ntp".into()));
    let change = planned(app, &id, lines(&[DNS, NTP]), options.clone()).await;
    let applied = apply(app, &change).await;
    assert_eq!(
        target_state(&applied),
        "left_as_is",
        "{}",
        common::story(&applied)
    );
    assert!(armed(&lab), "it was cancelled over a line that is still in");
    says(
        error(&applied),
        &[
            "It refused line 2.",
            "Nothing was sent to undo the change.",
            "Its reload timer is left armed and fires at about",
            "`reload cancel`",
        ],
    );
    assert!(
        step(&applied, "guard")["detail"]
            .as_str()
            .unwrap()
            .starts_with("left armed")
    );

    // With no line taken and the device the same, there is nothing for it to
    // take back, and it would only go off over a device that is right.
    load(&lab, "R1", CONFIG);
    lab.fake("R1").with(|state| state.reload_in = None);
    let change = planned(app, &id, lines(&[NTP]), options).await;
    let applied = apply(app, &change).await;
    assert!(!armed(&lab), "{}", common::story(&applied));
    assert!(
        ["failed", "rolled_back"].contains(&target_state(&applied).as_str()),
        "{}",
        common::story(&applied)
    );
    says(
        error(&applied),
        &[
            "None of the lines was accepted",
            "reads the same as before the change",
        ],
    );
}

#[tokio::test]
async fn an_apply_nocturne_did_not_live_to_finish_promises_no_way_back_here() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    let change = planned(app, &lab.id("R1"), lines(&[DNS, NTP]), plain()).await;
    let id = change["id"].as_str().unwrap();
    let (version, _) = app
        .store()
        .config_insert(&lab.id("R1"), "running", CONFIG, "pre-change", "before")
        .unwrap();
    let mut stored: Value = app.store().get("changes", id).unwrap().unwrap();
    stored["state"] = json!("applying");
    stored["targets"][0]["result"] =
        json!({"state": "applying", "started_at": 5_000, "before_version_id": version.id});
    app.store().put("changes", id, &stored).unwrap();
    assert_eq!(nocturne_changes::db::recover_interrupted(app).unwrap(), 1);

    let after = app.rpc("changes.get", json!({"id": id})).await.unwrap();
    assert_eq!(target_state(&after), "left_as_is", "{after:#}");
    assert_eq!(after["state"], "partially_applied");
    says(
        error(&after),
        &[
            "Nocturne was closed",
            "may be half-changed",
            "Nothing was sent to undo it",
            &format!("version {}", version.id),
        ],
    );
    for promise in ["Roll back", "works out", "saved"] {
        assert!(!error(&after).contains(promise), "{}", error(&after));
    }
}

#[tokio::test]
async fn a_device_still_busy_with_a_read_is_sent_no_line() {
    // Seen on RouterOS 7.16.2: a listing stood at its pager when the change
    // went on, and the router took the start of the line for keys and the rest
    // of it for another command.
    let hurried = routeros_profile().replacen("cli:\n", "cli:\n  timeout_s: 3\n", 1);
    let lab = lab_with(&["R1"], &[hurried]).await;
    let app = &lab.app;
    let id = lab.id("R1");
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros"}),
    )
    .await
    .unwrap();
    load(&lab, "R1", CONFIG);
    let change = planned(
        app,
        &id,
        lines(&[DNS]),
        json!({"verify": {"neighbors": false}}),
    )
    .await;
    lab.fake("R1")
        .with(|state| state.hang_on = Some("show ip interface brief".into()));
    let applied = apply(app, &change).await;
    assert!(
        lab.fake("R1")
            .seen()
            .contains(&"show ip interface brief".into()),
        "{:?}",
        lab.fake("R1").seen()
    );
    assert!(sent(&lab).is_empty(), "{:?}", sent(&lab));
    assert_eq!(target_state(&applied), "failed", "{applied:#}");
    assert!(
        error(&applied).contains("nothing was sent"),
        "{}",
        error(&applied)
    );
}

#[tokio::test]
async fn an_undo_is_refused_at_the_door_and_leaves_no_draft_behind() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    let change = planned(app, &lab.id("R1"), lines(&[DNS]), plain()).await;
    let applied = apply(app, &change).await;
    let id = applied["id"].clone();
    for device_ids in [json!([]), json!(["R1"])] {
        let err = app
            .rpc(
                "changes.rollback",
                json!({"id": id, "device_ids": device_ids}),
            )
            .await
            .unwrap_err();
        assert_eq!(err.message, WHY);
    }
    let after = app.rpc("changes.get", json!({"id": id})).await.unwrap();
    assert!(after["undone_by"].is_null());
    let listed = app.rpc("changes.list", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed:#}");
    assert_eq!(sent(&lab), vec![DNS]);
}

#[tokio::test]
async fn an_undo_over_two_makes_takes_back_the_one_it_can_and_names_the_other() {
    let lab = routers(&["R1", "SW1"], CONFIG).await;
    let app = &lab.app;
    app.rpc(
        "devices.update",
        json!({"id": lab.id("SW1"), "profile": VERIFIED_PROFILE}),
    )
    .await
    .unwrap();
    load(&lab, "SW1", BASE_CONFIG);
    let created = app
        .rpc(
            "changes.create",
            json!({"title": "both", "options": plain(), "targets": [
                {"device_id": lab.id("R1"), "intent": lines(&[DNS])},
                {"device_id": lab.id("SW1"), "intent": lines(&["interface GigabitEthernet0/2", "description desk 14"])},
            ]}),
        )
        .await
        .unwrap();
    run_job(app, "changes.plan", json!({"id": created["id"]})).await;
    let change = app
        .rpc("changes.get", json!({"id": created["id"]}))
        .await
        .unwrap();
    let applied = apply(app, &change).await;
    assert_eq!(applied["state"], "applied", "{applied:#}");

    let answer = app
        .rpc("changes.rollback", json!({"id": created["id"]}))
        .await
        .unwrap();
    finish(app, &answer).await;
    let undo = &answer["change"];
    assert_eq!(undo["targets"].as_array().unwrap().len(), 1, "{undo:#}");
    assert_eq!(undo["targets"][0]["device_id"], lab.id("SW1"));
    let said = undo["description"].as_str().unwrap();
    assert!(said.contains(&format!("`R1`: {WHY}")), "{said}");
}

/// Plans are kept, and so are approvals: one given before the device type
/// said that nothing worked out is sent to it must not be carried out after.
#[tokio::test]
async fn a_computed_plan_approved_before_the_device_type_said_no_is_not_sent() {
    let lab = lab_with(
        &["R1"],
        &[
            routeros_profile(),
            routeros_profile()
                .replace("id: test_routeros", "id: test_routeros_before")
                .replace("computed: false", "computed: true"),
        ],
    )
    .await;
    let app = &lab.app;
    let id = lab.id("R1");
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros_before"}),
    )
    .await
    .unwrap();
    load(&lab, "R1", CONFIG);
    let change = planned(
        app,
        &id,
        json!({"type": "intended", "config": format!("{CONFIG}{DNS}\n"), "exact": true}),
        plain(),
    )
    .await;
    assert_eq!(commands(&change), vec![DNS]);
    approve(app, &change).await.expect("approve");

    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros"}),
    )
    .await
    .unwrap();
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let after = app
        .rpc("changes.get", json!({"id": change["id"]}))
        .await
        .unwrap();
    assert_eq!(target_state(&after), "failed", "{after:#}");
    assert_eq!(error(&after), format!("nothing was sent: {WHY}"));
    assert!(sent(&lab).is_empty(), "{:?}", sent(&lab));
    assert!(
        !steps(&after).contains(&"apply".to_string()),
        "that step says that the device may hold some of it: {:?}",
        steps(&after)
    );

    // Typed lines of that time go through, and no way back is sent for them
    // either, whatever their plan had worked out.
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros_before"}),
    )
    .await
    .unwrap();
    let change = planned(app, &id, lines(&[DNS, NTP]), plain()).await;
    assert_eq!(plan(&change)["no_way_back"], "");
    approve(app, &change).await.expect("approve");
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros"}),
    )
    .await
    .unwrap();
    lab.fake("R1").with(|state| state.reject.push("ntp".into()));
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let after = app
        .rpc("changes.get", json!({"id": change["id"]}))
        .await
        .unwrap();
    assert_eq!(target_state(&after), "left_as_is", "{after:#}");
    assert_eq!(sent(&lab), vec![DNS, NTP]);
}

/// Junos could say `computed: false` tomorrow, and there a line that was taken
/// is not in force before the commit.
#[tokio::test]
async fn lines_that_were_never_committed_are_not_said_to_be_on_the_device() {
    let candidate = routeros_profile().replacen(
        "  save: []\n",
        "  save: []\n  commit: ['commit']\n  abort: ['rollback 0']\n",
        1,
    );
    assert!(candidate.contains("rollback 0"), "{candidate}");
    let lab = lab_with(&["R1"], &[candidate]).await;
    let app = &lab.app;
    let id = lab.id("R1");
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_routeros"}),
    )
    .await
    .unwrap();
    load(&lab, "R1", CONFIG);
    lab.fake("R1").with(|state| state.reject.push("ntp".into()));
    let change = planned(app, &id, lines(&[DNS, NTP, QUEUE]), plain()).await;
    let applied = apply(app, &change).await;
    let said = error(&applied);
    // (The fake holds no candidate and keeps line 1 all the same, which is
    // why the target does not end `failed` here.)
    says(
        said,
        &[
            "The lines were never committed, so none of them took effect.",
            "It refused line 2. Line 3 was not sent.",
        ],
    );
    assert!(!said.contains("accepted line 1"), "{said}");
}

#[tokio::test]
async fn the_assistant_does_not_start_typed_lines_nothing_can_take_back() {
    let lab = routers(&["R1"], CONFIG).await;
    let app = &lab.app;
    app.rpc(
        "settings.set",
        json!({"section": "assistant", "value": {"autonomy": "lab"}}),
    )
    .await
    .expect("settings");
    let change = planned(app, &lab.id("R1"), lines(&[DNS]), plain()).await;
    let err = app
        .rpc("changes.assistant_apply", json!({"id": change["id"]}))
        .await
        .unwrap_err();
    assert_eq!(err.code, "forbidden");
    assert!(
        err.message.contains("no dead-man switch") && err.message.contains("needs a human"),
        "{}",
        err.message
    );
    assert!(sent(&lab).is_empty());
}
