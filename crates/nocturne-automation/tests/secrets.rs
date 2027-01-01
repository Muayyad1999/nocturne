//! What devices answered, read without the secrets in it.
//!
//! Every test asks the methods a person, a screen or a script asks, and looks
//! for the values themselves in whatever comes back. That every maker's
//! secrets are recognised is shown elsewhere (`nocturne-ai`, and over the
//! whole program in `nocturne-suite/tests/secrets_stay_hidden.rs`); here it is
//! that no way out of a run goes round the recognising.

mod common;
#[path = "../../nocturne-ai/tests/secrets/mod.rs"]
mod secrets;

use common::{lab, results, state_of};
use nocturne_app::testing::Lab;
use nocturne_automation::db;
use nocturne_automation::model::{CommandResult, DeviceResult, DeviceState, Run, RunKind};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const COMMUNITY: &str = "Cedar-Fallow-88";
const OTHER_COMMUNITY: &str = "Maple-Hollow-31";
const KEY: &str = "R4dius.Harbour";

fn configuration(community: &str) -> String {
    format!(
        "hostname SWITCH\n\
         snmp-server community {community} RO\n\
         snmp-server location Building 2\n\
         radius-server key 0 {KEY}\n\
         end\n"
    )
}

/// Devices that answer `show running-config` with the configuration of their
/// own community.
async fn network(devices: &[(&str, &str)]) -> Lab {
    let names: Vec<&str> = devices.iter().map(|(name, _)| *name).collect();
    let lab = lab(&names).await;
    for (name, community) in devices {
        let text = configuration(community);
        lab.fake(name).with(|state| {
            state
                .outputs
                .insert("show running-config".into(), text.clone());
            state.outputs.insert(
                "show logging".into(),
                format!("walk refused for {community}\n"),
            );
        });
    }
    lab
}

async fn ask(lab: &Lab, method: &str, params: Value) -> Value {
    lab.app
        .rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err:?}"))
}

async fn run(lab: &Lab, params: Value) -> String {
    let started = ask(lab, "runner.run", params).await;
    common::finished(&lab.app, &started).await;
    started["run_id"].as_str().expect("a run id").to_string()
}

fn shows_no_secret(what: &str, answer: &Value) {
    let text = answer.to_string();
    for value in [COMMUNITY, OTHER_COMMUNITY, KEY] {
        assert!(!text.contains(value), "{what} shows {value}: {answer:#}");
    }
}

/// The audit entries a look at secrets leaves: the device, and what it says.
async fn looks(lab: &Lab) -> Vec<(String, Value)> {
    let trail = ask(lab, "audit.list", json!({"limit": 1000})).await;
    let entries = trail
        .as_array()
        .or_else(|| trail["entries"].as_array())
        .expect("the trail");
    entries
        .iter()
        .filter(|entry| entry["source"] == "config.view_unredacted")
        .map(|entry| {
            (
                entry["device_id"].as_str().unwrap_or_default().to_string(),
                entry["body"]["method"].clone(),
            )
        })
        .collect()
}

#[tokio::test]
async fn whatever_way_an_answer_leaves_its_secrets_stay_behind() {
    let lab = network(&[("SW1", COMMUNITY), ("SW2", OTHER_COMMUNITY)]).await;
    let mut events = lab.app.subscribe();
    let started = ask(
        &lab,
        "runner.run",
        json!({"filter": {}, "commands": ["show running-config", "show logging"]}),
    )
    .await;
    let run_id = started["run_id"].as_str().expect("a run").to_string();
    common::finished(&lab.app, &started).await;

    let detail = ask(&lab, "runner.get", json!({"run_id": run_id})).await;
    shows_no_secret("runner.get", &detail);
    assert_eq!(detail["redacted"], true);
    assert_eq!(detail["hidden"], 3, "two communities and one key");
    let first = &detail["results"][0]["outputs"];
    // The rest is what the device wrote, line for line. The same value is the
    // same placeholder, also where only its first appearance says what it is.
    let text = first[0]["output"].as_str().expect("the output");
    assert!(
        text.contains("snmp-server community <secret:1> RO"),
        "{text}"
    );
    assert!(text.contains("snmp-server location Building 2"), "{text}");
    assert_eq!(first[1]["output"], "walk refused for <secret:1>");

    for (method, params) in [
        ("runner.get", json!({"device_id": lab.id("SW2")})),
        ("playbooks.run_get", json!({})),
        ("runner.compare", json!({"command": "show running-config"})),
        ("runner.search", json!({"query": "community"})),
        (
            "runner.search",
            json!({"query": "refused|key", "regex": true}),
        ),
        ("runner.export", json!({})),
        ("runner.export", json!({"format": "csv"})),
        ("runner.export", json!({"format": "json"})),
    ] {
        let mut params = params;
        params["run_id"] = json!(run_id);
        let answer = ask(&lab, method, params).await;
        shows_no_secret(method, &answer);
        let text = answer.to_string();
        assert!(
            text.contains("<secret:"),
            "{method} hides something: {text}"
        );
    }
    shows_no_secret(
        "jobs.get",
        &ask(&lab, "jobs.get", json!({"id": started["job_id"]})).await,
    );
    assert!(looks(&lab).await.is_empty(), "nobody saw anything");

    let mut told = 0;
    while let Ok(event) = events.try_recv() {
        shows_no_secret(&event.topic, &event.payload);
        told += 1;
    }
    assert!(told > 3, "the run was announced");
}

#[tokio::test]
async fn whoever_asks_sees_the_answers_as_they_came_and_the_trail_says_so() {
    let lab = network(&[("SW1", COMMUNITY), ("SW2", OTHER_COMMUNITY)]).await;
    // A device with nothing to hide is not one whose secrets were seen.
    lab.fake("SW2").with(|state| {
        state
            .outputs
            .insert("show running-config".into(), "hostname SW2\nend\n".into());
    });
    let run_id = run(
        &lab,
        json!({"filter": {}, "commands": ["show running-config"]}),
    )
    .await;
    let sw1 = lab.id("SW1");
    let methods = [
        ("runner.get", json!({})),
        ("playbooks.run_get", json!({})),
        ("runner.compare", json!({"command": "show running-config"})),
        ("runner.search", json!({"query": COMMUNITY})),
        ("runner.export", json!({"format": "csv"})),
    ];
    let mut seen = Vec::new();
    for (method, params) in methods {
        let mut params = params;
        params["run_id"] = json!(run_id);
        params["redact"] = json!(false);
        let answer = ask(&lab, method, params).await;
        assert!(answer.to_string().contains(COMMUNITY), "{method}: {answer}");
        if method != "runner.search" {
            assert_eq!(answer["redacted"], false, "{method}");
        }
        seen.push((sw1.clone(), json!(method)));
    }
    let mut trail = looks(&lab).await;
    trail.sort_by_key(|(_, method)| method.to_string());
    seen.sort_by_key(|(_, method)| method.to_string());
    assert_eq!(trail, seen);

    // Looking for something that is no secret, with the secrets showing, shows
    // none.
    ask(
        &lab,
        "runner.search",
        json!({"run_id": run_id, "query": "hostname", "redact": false}),
    )
    .await;
    assert_eq!(looks(&lab).await.len(), seen.len());
}

#[tokio::test]
async fn a_hidden_value_is_not_found_and_nothing_says_that_it_was_there() {
    let lab = network(&[("SW1", COMMUNITY)]).await;
    let run_id = run(
        &lab,
        json!({"filter": {}, "commands": ["show running-config", "show logging"]}),
    )
    .await;
    let search = |query: &str, regex: bool| {
        let params = json!({"run_id": run_id, "query": query, "regex": regex});
        let lab = &lab;
        async move { ask(lab, "runner.search", params).await }
    };
    // Whole, in part, as a pattern, and with the words beside it: the same
    // answer as for what was never there.
    let nothing = search("zanzibar", false).await;
    assert_eq!(nothing, json!([]));
    for (query, regex) in [
        (COMMUNITY, false),
        ("fallow", false),
        ("community Cedar", false),
        ("Cedar.Fallow", true),
        ("community C", true),
        ("R4dius", false),
    ] {
        assert_eq!(search(query, regex).await, nothing, "{query}");
    }
    // The line itself is found by everything that is shown of it, where it
    // stands.
    let found = search("server community", false).await;
    assert_eq!(found[0]["line"], "snmp-server community <secret:1> RO");
    assert_eq!(found[0]["line_no"], 2);
}

#[tokio::test]
async fn a_comparison_sees_that_a_password_differs_and_shows_neither() {
    let lab = network(&[
        ("SW1", COMMUNITY),
        ("SW2", COMMUNITY),
        ("SW3", OTHER_COMMUNITY),
    ])
    .await;
    lab.fake("SW2").with(|state| {
        let text = configuration(COMMUNITY).replace("Building 2", "Building 9");
        state.outputs.insert("show running-config".into(), text);
    });
    let run_id = run(
        &lab,
        json!({"filter": {}, "commands": ["show running-config"]}),
    )
    .await;
    let compare = |ignore: Value| {
        let params = json!({"run_id": run_id, "command": "show running-config", "ignore": ignore});
        let lab = &lab;
        async move { ask(lab, "runner.compare", params).await }
    };
    let compared = compare(json!([])).await;
    shows_no_secret("runner.compare", &compared);
    let groups = compared["groups"].as_array().expect("groups");
    assert_eq!(groups.len(), 3);
    let group = |name: &str| {
        groups
            .iter()
            .find(|group| group["devices"][0]["name"] == name)
            .expect("its group")
    };
    assert_eq!(group("SW2")["hidden_differs"], false, "another building");
    assert_eq!(group("SW3")["hidden_differs"], true, "another community");
    let changed: Vec<&Value> = group("SW3")["diff"]
        .as_array()
        .expect("a diff")
        .iter()
        .filter(|line| line["op"] != "=")
        .collect();
    assert_eq!(
        changed,
        [
            &json!({"op": "-", "text": "snmp-server community <secret:1> RO"}),
            &json!({"op": "+", "text": "snmp-server community <secret:3> RO"}),
        ]
    );
    // Lines can be left out by what is shown of them. A pattern that guesses
    // at a value leaves out nothing, or it would say whether the guess is
    // right.
    let guessed = compare(json!(["community Maple", OTHER_COMMUNITY])).await;
    assert_eq!(guessed["groups"], compared["groups"]);
    let without = compare(json!(["^snmp-server community"])).await;
    assert_eq!(without["groups"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn a_value_one_device_printed_is_hidden_where_another_names_it() {
    let lab = network(&[("SW1", COMMUNITY), ("SW2", OTHER_COMMUNITY)]).await;
    lab.fake("SW2").with(|state| {
        state.outputs.insert(
            "show logging".into(),
            format!("SW1 refused the walk for {COMMUNITY}\n"),
        );
    });
    let run_id = run(
        &lab,
        json!({"filter": {}, "commands": ["show running-config", "show logging"]}),
    )
    .await;
    let detail = ask(&lab, "runner.get", json!({"run_id": run_id})).await;
    shows_no_secret("runner.get", &detail);
    assert_eq!(
        detail["results"][1]["outputs"][1]["output"],
        "SW1 refused the walk for <secret:1>"
    );
}

#[tokio::test]
async fn a_command_that_names_a_value_is_told_without_it_and_can_still_be_compared() {
    let asked = format!("show running-config | include {COMMUNITY}");
    let lab = network(&[("SW1", COMMUNITY), ("SW2", COMMUNITY)]).await;
    for name in ["SW1", "SW2"] {
        lab.fake(name).with(|state| {
            state.outputs.insert(
                asked.clone(),
                format!("snmp-server community {COMMUNITY} RO\n"),
            );
        });
    }
    let run_id = run(&lab, json!({"filter": {}, "commands": [asked]})).await;
    let detail = ask(&lab, "runner.get", json!({"run_id": run_id})).await;
    shows_no_secret("runner.get", &detail);
    let told = "show running-config | include <secret:1>";
    assert_eq!(detail["run"]["commands"], json!([told]));
    assert_eq!(detail["run"]["name"], told);
    shows_no_secret(
        "runner.export",
        &ask(&lab, "runner.export", json!({"run_id": run_id})).await,
    );
    let compare = |command: String| {
        let params = json!({"run_id": run_id, "command": command});
        let lab = &lab;
        async move { ask(lab, "runner.compare", params).await }
    };
    // The command is asked for as it is shown. A guess at what is hidden in it
    // is answered like any other command that was never sent.
    let compared = compare(told.into()).await;
    assert_eq!(compared["devices"], 2, "{compared:#}");
    assert_eq!(compared["missing"], json!([]));
    let guessed = compare(asked.clone()).await;
    let never_sent = compare("show clock".into()).await;
    assert_eq!(guessed["groups"], never_sent["groups"]);
    assert_eq!(guessed["missing"], never_sent["missing"]);
}

#[tokio::test]
async fn a_secret_that_is_only_in_a_command_is_seen_in_clear_with_an_entry_too() {
    let lab = lab(&["SW1"]).await;
    let command = format!("test aaa group radius probe password {KEY}");
    db::save_run(
        &lab.app,
        &Run {
            id: "never-began".into(),
            name: command.clone(),
            commands: vec![command],
            started_at: 1,
            finished_at: Some(2),
            ..Run::default()
        },
    )
    .expect("stored");
    db::save_results(&lab.app, "never-began", &[]).expect("stored");
    for method in ["runner.get", "runner.export"] {
        let hidden = ask(&lab, method, json!({"run_id": "never-began"})).await;
        shows_no_secret(method, &hidden);
        assert!(looks(&lab).await.len() < 2, "hidden, nobody saw it");
        let clear = ask(
            &lab,
            method,
            json!({"run_id": "never-began", "redact": false}),
        )
        .await;
        assert!(clear.to_string().contains(KEY), "{clear}");
    }
    let mut seen = looks(&lab).await;
    seen.sort_by_key(|(_, method)| method.to_string());
    assert_eq!(
        seen,
        [
            (String::new(), json!("runner.export")),
            (String::new(), json!("runner.get")),
        ]
    );
}

/// What only one device type's own rule recognises: `squeak <password>`.
fn cat(id: &str, rule: &str) -> String {
    format!(
        "id: {id}\nname: {id}\nvendor: Test\nos: Cat\n\
         cli:\n  prompt: '^cat# '\n\
         config:\n  running: 'show run'\n  secrets: ['{rule}']\n"
    )
}

#[tokio::test]
async fn a_run_is_read_by_what_its_devices_were_and_not_only_by_what_they_are() {
    let lab = lab(&["SW1"]).await;
    let sw1 = lab.id("SW1");
    nocturne_app::profiles::save(&lab.app, &cat("tabby", r"squeak (?P<secret>\S+)"))
        .expect("a device type");
    let keep = |id: &str, device_type: Option<&str>| {
        let run = Run {
            id: id.into(),
            commands: vec!["show run".into()],
            started_at: 1,
            finished_at: Some(2),
            ..Run::default()
        };
        db::save_run(&lab.app, &run).expect("stored");
        let result = DeviceResult {
            device_id: sw1.clone(),
            device_type: device_type.map(str::to_string),
            outputs: vec![CommandResult {
                command: "show run".into(),
                output: "squeak Wh1skers\n".into(),
                ..CommandResult::default()
            }],
            ..DeviceResult::default()
        };
        // Beside one that says what it was: that is not enough to go by.
        let beside = DeviceResult {
            device_id: "another".into(),
            device_type: Some("cisco_ios".into()),
            ..DeviceResult::default()
        };
        let results = [result, beside].map(|result| result.with_state(DeviceState::Ok));
        db::save_results(&lab.app, id, &results).expect("stored");
    };
    // The device is a Cisco switch today. Once it was driven as a tabby; what
    // an earlier version stored does not say; and one type is gone.
    keep("tabby-then", Some("tabby"));
    keep("nobody-knows", None);
    keep("type-gone", Some("siamese"));
    for run_id in ["tabby-then", "nobody-knows", "type-gone"] {
        let detail = ask(&lab, "runner.get", json!({"run_id": run_id})).await;
        assert_eq!(
            detail["results"][0]["outputs"][0]["output"], "squeak <secret:1>\n",
            "{run_id}"
        );
    }
    // And a run of today says what its devices are.
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("show version".into(), "version 15\n".into());
    });
    let today = run(&lab, json!({"filter": {}, "commands": ["show version"]})).await;
    let detail = ask(&lab, "runner.get", json!({"run_id": today})).await;
    let now = ask(&lab, "devices.get", json!({"id": sw1})).await;
    let profile = now["profile"]
        .as_str()
        .or(now["device"]["profile"].as_str())
        .expect("its type");
    assert_eq!(detail["results"][0]["device_type"], profile);
}

/// What a version before this one stored: the answer, its table and its error
/// as the device gave them, a run whose command has a password in it, and a
/// job whose title and lines quote both.
fn stored_by_an_earlier_version(lab: &Lab) -> String {
    let app = &lab.app;
    let command = format!("test aaa group radius probe password {KEY}");
    let run = Run {
        id: "old-run".into(),
        kind: RunKind::Commands,
        name: format!("show running-config; {command}"),
        job_id: "old-job".into(),
        commands: vec!["show running-config".into(), command.clone()],
        started_at: 1,
        finished_at: Some(2),
        devices: 1,
        failed: 1,
        ..Run::default()
    };
    let result = DeviceResult {
        device_id: lab.id("SW1"),
        name: "SW1".into(),
        error: Some(format!("`{command}`: % rejected for {COMMUNITY}")),
        outputs: vec![
            CommandResult {
                command: "show running-config".into(),
                output: configuration(COMMUNITY),
                parsed: Some(vec![
                    json!({"NAME": COMMUNITY, "HOSTS": [COMMUNITY, "192.0.2.1"],
                           "AUTH_KEY": "ab", "VLAN": "20"}),
                ]),
                ..CommandResult::default()
            },
            CommandResult {
                command: command.clone(),
                error: Some(format!("% rejected for {COMMUNITY}")),
                ..CommandResult::default()
            },
        ],
        ..DeviceResult::default()
    }
    .with_state(DeviceState::Failed);
    db::save_run(app, &run).expect("stored");
    db::save_results(app, &run.id, &[result]).expect("stored");
    app.store()
        .put(
            "jobs",
            "old-job",
            &json!({
                "id": "old-job", "kind": "automation.runner", "state": "failed",
                "title": format!("{} (SW1)", run.name), "started_at": 1, "finished_at": 2,
                "error": format!("`{command}` failed"),
                "log": [
                    {"ts": 1, "level": "error", "message": format!("SW1 failed: `{command}`: % no")},
                    {"ts": 1, "level": "info", "message": format!("snmp-server community {COMMUNITY} RO")},
                    {"ts": 2, "level": "info", "message": format!("0 ok, 1 failed; asked for {COMMUNITY}")},
                ],
            }),
        )
        .expect("stored");
    run.id
}

#[tokio::test]
async fn what_an_earlier_version_stored_is_hidden_when_it_is_read_and_not_rewritten() {
    let lab = lab(&["SW1"]).await;
    let run_id = stored_by_an_earlier_version(&lab);
    let stored = |lab: &Lab| -> Vec<Value> {
        let store = lab.app.store();
        [
            ("automation.runs", "old-run"),
            ("automation.run_results", "old-run"),
            ("jobs", "old-job"),
        ]
        .map(|(collection, id)| store.require(collection, id, "record").expect("there"))
        .to_vec()
    };
    let before = stored(&lab);

    let detail = ask(&lab, "runner.get", json!({"run_id": run_id})).await;
    shows_no_secret("runner.get", &detail);
    let result = &detail["results"][0];
    // Sentences still say what they said, around what is hidden in them.
    let error = result["error"].as_str().expect("the error");
    assert!(
        error.starts_with("`test aaa group radius probe password <secret:"),
        "{error}"
    );
    assert!(error.contains("`: % rejected for <secret:"), "{error}");
    let row = &result["outputs"][0]["parsed"][0];
    let placeholder = row["NAME"].as_str().expect("a cell");
    assert!(placeholder.starts_with("<secret:"), "{row}");
    assert_eq!(row["HOSTS"], json!([placeholder, "192.0.2.1"]));
    assert_eq!(row["AUTH_KEY"], "<hidden>", "the column says what it is");
    assert_eq!(row["VLAN"], "20");

    for (method, params) in [
        ("runner.runs", json!({})),
        ("runner.export", json!({"run_id": run_id, "format": "json"})),
        (
            "runner.compare",
            json!({"run_id": run_id, "command": "show version"}),
        ),
        ("jobs.list", json!({})),
    ] {
        shows_no_secret(method, &ask(&lab, method, params).await);
    }
    let job = ask(&lab, "jobs.get", json!({"id": "old-job"})).await;
    shows_no_secret("jobs.get", &job);
    assert_eq!(
        job["title"],
        "show running-config; test aaa group radius probe password <hidden> (SW1)"
    );
    assert_eq!(
        job["log"][1]["message"],
        "snmp-server community <hidden> RO"
    );
    assert_eq!(
        job["log"][2]["message"],
        "0 ok, 1 failed; asked for <hidden>"
    );

    assert_eq!(stored(&lab), before, "reading rewrites nothing");
}

/// Every string of an answer, one below the other.
fn strings(value: &Value, out: &mut String) {
    match value {
        Value::String(text) => {
            out.push_str(text);
            out.push('\n');
        }
        Value::Array(items) => items.iter().for_each(|item| strings(item, out)),
        Value::Object(fields) => fields.values().for_each(|item| strings(item, out)),
        _ => {}
    }
}

/// What two real routers printed, kept by a version that did not write down
/// what type of device it was, and the device is gone since.
#[tokio::test]
async fn what_real_routers_answered_to_an_earlier_version_is_hidden_by_every_method() {
    use secrets::hides_what_routeros_prints;
    let lab = lab(&[]).await;
    let mut answers = Vec::new();
    hides_what_routeros_prints("gathering them", |answer| {
        answers.push(answer.to_string());
        String::new()
    });
    answers.push(answers.join("\n"));
    let outputs = answers.iter().enumerate().map(|(n, answer)| CommandResult {
        command: format!("question {n}"),
        output: answer.clone(),
        ..CommandResult::default()
    });
    let outputs: Vec<CommandResult> = outputs.collect();
    let run = Run {
        id: "routers".into(),
        commands: outputs
            .iter()
            .map(|output| output.command.clone())
            .collect(),
        started_at: 1,
        finished_at: Some(2),
        devices: 1,
        ..Run::default()
    };
    db::save_run(&lab.app, &run).expect("stored");
    let result = DeviceResult {
        device_id: "gone".into(),
        name: "R1".into(),
        outputs,
        ..DeviceResult::default()
    };
    db::save_results(&lab.app, "routers", &[result.with_state(DeviceState::Ok)]).expect("stored");

    let all = format!("question {}", answers.len() - 1);
    for (method, params) in [
        ("runner.get", json!({})),
        ("playbooks.run_get", json!({})),
        ("runner.compare", json!({"command": all})),
        ("runner.search", json!({"query": ".", "regex": true})),
        ("runner.export", json!({"format": "text"})),
        ("runner.export", json!({"format": "csv"})),
        ("runner.export", json!({"format": "json"})),
    ] {
        let mut params = params;
        params["run_id"] = json!("routers");
        let mut shown = String::new();
        strings(&ask(&lab, method, params).await, &mut shown);
        assert!(shown.matches("<secret:").count() > 20, "{method}: {shown}");
        // All of it the first time it asks, and nothing after that.
        hides_what_routeros_prints(method, |_| std::mem::take(&mut shown));
    }
}

#[tokio::test]
async fn a_secret_typed_into_a_command_is_announced_to_nobody() {
    let lab = network(&[("SW1", COMMUNITY)]).await;
    let asked = format!("show running-config | include radius-server key 0 {KEY}");
    lab.fake("SW1").with(|state| {
        state.outputs.insert(asked.clone(), String::new());
    });
    let mut events = lab.app.subscribe();
    let started = ask(
        &lab,
        "runner.run",
        json!({"filter": {}, "commands": [asked]}),
    )
    .await;
    let job = common::finished(&lab.app, &started).await;
    shows_no_secret("the job", &serde_json::to_value(&job).expect("a job"));
    let mut announced = 0;
    while let Ok(event) = events.try_recv() {
        shows_no_secret(&event.topic, &event.payload);
        if event.topic == "automation.runs.changed" {
            announced += 1;
            let command = event.payload["commands"][0].as_str().expect("a command");
            assert!(
                command.starts_with("show running-config | include radius-server key 0 <"),
                "{command}"
            );
        }
    }
    assert_eq!(announced, 2, "when it began and when it ended");
    let runs = ask(&lab, "runner.runs", json!({})).await;
    shows_no_secret("runner.runs", &runs);
}

#[tokio::test]
async fn an_error_that_quotes_a_secret_is_written_down_without_it() {
    let lab = network(&[("SW1", COMMUNITY)]).await;
    lab.fake("SW1").with(|state| {
        state.outputs.insert(
            "show snmp".into(),
            format!("% Invalid community {COMMUNITY} at marker\n"),
        );
    });
    let started = ask(
        &lab,
        "runner.run",
        json!({"filter": {}, "commands": ["show running-config", "show snmp"]}),
    )
    .await;
    let job = common::finished(&lab.app, &started).await;
    let run_id = started["run_id"].as_str().expect("a run");
    let told = results(&lab.app, run_id).await;
    assert_eq!(state_of(&told, "SW1"), "failed");
    let record = serde_json::to_value(&job).expect("a job");
    shows_no_secret("the job's record", &record);
    let line = job
        .log
        .iter()
        .find(|line| line.message.contains("SW1 failed"))
        .expect("the line about the device");
    assert!(line.message.contains("<hidden>"), "{}", line.message);
    assert!(line.message.contains("`show snmp`"), "{}", line.message);
    // And it is so in the store, where there is nobody to ask.
    let kept: Value = lab
        .app
        .store()
        .require("jobs", &job.id, "job")
        .expect("kept");
    shows_no_secret("the stored job", &kept);
}

#[tokio::test]
async fn a_playbook_keeps_what_its_steps_read_to_itself() {
    let lab = network(&[("SW1", COMMUNITY)]).await;
    let yaml = "name: Look\nsteps:\n  \
                - commands: [show running-config]\n    register: seen\n  \
                - assert:\n      that: \"false\"\n      \
                message: \"found {{ seen[0].output }}\"\n";
    let started = ask(
        &lab,
        "playbooks.run",
        json!({"device_ids": [lab.id("SW1")], "yaml": yaml}),
    )
    .await;
    let job = common::finished(&lab.app, &started).await;
    let detail = ask(
        &lab,
        "playbooks.run_get",
        json!({"run_id": started["run_id"]}),
    )
    .await;
    shows_no_secret("playbooks.run_get", &detail);
    let steps = &detail["results"][0]["steps"];
    assert!(
        steps[0]["outputs"][0]["output"]
            .as_str()
            .expect("output")
            .contains("<secret:1>")
    );
    assert!(
        steps[1]["detail"]
            .as_str()
            .expect("detail")
            .contains("<secret:1>"),
        "{steps}"
    );
    shows_no_secret("the job", &serde_json::to_value(&job).expect("a job"));
    assert!(job.log.iter().any(|line| line.message.contains("<hidden>")));
    shows_no_secret(
        "playbooks.runs",
        &ask(&lab, "playbooks.runs", json!({})).await,
    );
}

#[tokio::test]
async fn a_command_copied_out_of_a_hidden_answer_is_not_sent() {
    let lab = lab(&["SW1"]).await;
    for command in [
        "show snmp community <secret:4>",
        "show snmp community <hidden>",
    ] {
        let refused = lab
            .app
            .rpc("runner.run", json!({"filter": {}, "commands": [command]}))
            .await
            .expect_err("a placeholder is not a value");
        assert_eq!(refused.code, "invalid");
        assert!(
            refused.message.contains("Nothing was sent"),
            "{}",
            refused.message
        );
    }
    assert!(lab.fake("SW1").seen().is_empty());
}

#[tokio::test]
async fn a_private_key_cut_off_by_the_cap_is_hidden_as_far_as_it_was_kept() {
    let lab = lab(&["SW1"]).await;
    let line = "MIIEpAIBAAKCAQEAyf0xQ3mY7pZrT4kVd9sWgLhN2bXcJ8uFqEoRi5tGvHnKzMwP";
    let key = format!(
        "crypto pki\n-----BEGIN RSA PRIVATE KEY-----\n{}",
        format!("{line}\n").repeat(100)
    );
    lab.fake("SW1").with(|state| {
        state.outputs.insert("show key".into(), key.clone());
    });
    ask(
        &lab,
        "settings.set",
        json!({"section": "automation", "value": {"output_cap_bytes": 4096}}),
    )
    .await;
    let run_id = run(&lab, json!({"filter": {}, "commands": ["show key"]})).await;
    let detail = ask(&lab, "runner.get", json!({"run_id": run_id})).await;
    let output = &detail["results"][0]["outputs"][0];
    let text = output["output"].as_str().expect("the output");
    assert!(!text.contains("MIIEpAIB"), "{text}");
    assert!(text.contains("crypto pki\n"), "{text}");
}

#[tokio::test]
async fn what_a_schedule_remembers_of_a_failure_has_no_secret_in_it() {
    let lab = lab(&["SW1"]).await;
    // Kept by an earlier version.
    lab.app
        .store()
        .put(
            "automation.schedules",
            "nightly",
            &json!({
                "id": "nightly", "name": "Nightly", "enabled": false,
                "when": {"type": "interval", "every_s": 3600},
                "action": {"method": "insights.scan", "params": {}},
                "last_run_at": 5, "last_ok": false, "created_at": 1,
                "last_error": format!("refused: snmp-server community {COMMUNITY} RO"),
            }),
        )
        .expect("stored");
    let listed = ask(&lab, "schedules.list", json!({})).await;
    shows_no_secret("schedules.list", &listed);
    assert!(
        listed
            .to_string()
            .contains("snmp-server community <hidden> RO"),
        "{listed}"
    );
}

#[cfg(unix)]
mod process {
    use super::*;
    use pretty_assertions::assert_eq;

    /// The lines of a program nobody here wrote: what a task registered and
    /// printed is a device's answer all the same.
    #[tokio::test]
    async fn what_ansible_prints_of_a_device_is_written_down_without_its_secrets() {
        use std::os::unix::fs::PermissionsExt;
        let lab = lab(&["SIM"]).await;
        let dir = tempfile::tempdir().expect("a folder");
        let script = dir.path().join("ansible-playbook");
        let body = format!(
            "#!/bin/sh\ncat <<'END'\n\
             ok: [CORE] => {{\"stdout\": [\"snmp-server community {COMMUNITY} RO\\nend\"]}}\n\
             asked again for {COMMUNITY}\n\
             -----BEGIN RSA PRIVATE KEY-----\n\
             MIIEpAIBAAKCAQEAyf0xQ3mY7pZrT4kVd9sWgLhN2bXcJ8uF\n\
             -----END RSA PRIVATE KEY-----\n\
             PLAY RECAP *****\n\
             CORE : ok=1 changed=0 unreachable=0 failed=0 skipped=0\n\
             END\n\
             echo 'radius-server key 0 {KEY}' >&2\n"
        );
        std::fs::write(&script, body).expect("written");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let playbook = dir.path().join("site.yml");
        std::fs::write(&playbook, "- hosts: all\n").expect("written");
        ask(
            &lab,
            "settings.set",
            json!({"section": "automation", "value": {"ansible_path": script}}),
        )
        .await;
        let core = ask(
            &lab,
            "devices.create",
            json!({"name": "CORE", "address": "192.0.2.10", "profile": "cisco_ios"}),
        )
        .await;
        let id = core["id"].as_str().or(core["device"]["id"].as_str());
        let mut events = lab.app.subscribe();
        let started = ask(
            &lab,
            "ansible.run",
            json!({"playbook_path": playbook, "device_ids": [id.expect("its id")]}),
        )
        .await;
        let job = common::finished(&lab.app, &started).await;
        let log: Vec<&str> = job.log.iter().map(|line| line.message.as_str()).collect();
        let text = log.join("\n");
        for value in [COMMUNITY, KEY, "MIIEpAIB"] {
            assert!(!text.contains(value), "{text}");
        }
        assert!(log.contains(&"asked again for <hidden>"), "{text}");
        assert!(log.contains(&"radius-server key 0 <hidden>"), "{text}");
        assert!(
            text.contains("CORE : ok=1"),
            "what is no secret is there: {text}"
        );
        // Reading hides as well. What was said while it ran, and what lies in
        // the store, went past that.
        let kept: Value = lab
            .app
            .store()
            .require("jobs", &job.id, "job")
            .expect("kept");
        let mut said = kept.to_string();
        let mut lines = 0;
        while let Ok(event) = events.try_recv() {
            lines += usize::from(event.topic == "jobs.log");
            said.push_str(&event.payload.to_string());
        }
        assert!(lines > 0, "the log was followed while it ran");
        for value in [COMMUNITY, KEY, "MIIEpAIB"] {
            assert!(!said.contains(value), "{said}");
        }
        let run = job.result.expect("the run")["run_id"].clone();
        let run = results(&lab.app, run.as_str().expect("its id")).await;
        assert_eq!(state_of(&run, "CORE"), "ok");
    }
}
