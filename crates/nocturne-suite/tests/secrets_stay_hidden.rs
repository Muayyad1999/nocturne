//! Every maker's secrets, through the whole program.
//!
//! Each crate that shows a configuration has a redactor of its own — rules
//! shared, what goes round them not: what is a prompt, what is a page, what
//! is counted as a line. Every one is held to the same corpus where it lives.
//! What only the assembled application can show is that the corpus stays
//! hidden on the way from the store to a person, a model, a job, an event or
//! the audit trail: a feature that answers without asking its redactor is
//! green in all of those tests.
//!
//! So a network is filled with the corpus, every method that answers with
//! text out of a configuration is asked, and the answers are searched for
//! the values themselves. And for the placeholders: an answer with nothing
//! in it hides everything.

#[path = "../../nocturne-ai/tests/secrets/mod.rs"]
mod secrets;

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use nocturne_app::testing::{self, Lab};
use nocturne_changes::redact::Hider;
use nocturne_suite::{App, AppBuilder, AppConfig};
use secrets::{
    Entry, PIECE, PLACES, Place, Wanted, corpus, hides_what_routeros_prints, hold,
    leaves_ordinary_lines, survivor,
};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::TryRecvError;
use tokio::task::JoinSet;

/// One device for every platform of the corpus, with everything the corpus
/// has of it stored as its configuration: the startup one, the running one,
/// and a running one before that, so that there is a difference to show.
struct Network {
    lab: Lab,
    devices: Vec<Filled>,
}

struct Filled {
    platform: &'static str,
    id: String,
    entries: Vec<Entry>,
    /// The running configuration, and the one before it.
    versions: (i64, i64),
}

fn configuration(entries: &[Entry], name: &str) -> String {
    let mut text = format!("hostname {name}\n");
    for entry in entries {
        text.push_str(&entry.text);
        text.push_str("\n!\n");
    }
    text
}

/// The ids of every device type Nocturne ships.
async fn device_types(app: &App) -> Vec<String> {
    let types = ask(app, "profiles.list", Value::Null).await;
    let types = types["profiles"]
        .as_array()
        .expect("a list of device types");
    let ids = types.iter().filter_map(|entry| entry["id"].as_str());
    ids.map(str::to_string).collect()
}

async fn network() -> Network {
    let mut builder = AppBuilder::new(AppConfig::in_memory()).expect("an in-memory app");
    nocturne_suite::init(&mut builder);
    let mut by_platform: BTreeMap<&'static str, Vec<Entry>> = BTreeMap::new();
    for entry in corpus() {
        by_platform.entry(entry.platform).or_default().push(entry);
    }
    let names: Vec<&str> = by_platform.keys().copied().collect();
    let lab = testing::lab(builder, &names).await;
    let types = device_types(&lab.app).await;
    let mut devices = Vec::new();
    for (platform, entries) in by_platform {
        let id = lab.id(platform);
        // A maker Nocturne has no device type for is a device nobody set a
        // type on.
        if types.iter().any(|known| known == platform) {
            lab.app
                .rpc("devices.update", json!({"id": id, "profile": platform}))
                .await
                .expect("the device type");
        }
        let store = lab.app.store();
        let half = entries.len() / 2;
        let insert = |kind: &str, entries: &[Entry], name: &str| {
            store
                .config_insert(&id, kind, &configuration(entries, name), "test", "")
                .expect("a configuration is stored")
                .0
                .id
        };
        insert("startup", &entries[..half], "OLD");
        let before = insert("running", &entries[half..], "OLD");
        let now = insert("running", &entries, "NEW");
        devices.push(Filled {
            platform,
            id,
            entries,
            versions: (now, before),
        });
    }
    Network { lab, devices }
}

/// A run of commands as the store holds it: the answers of every device with
/// everything in them, which is how this version keeps them too. Each device
/// says the whole corpus of its platform, once as its configuration and once
/// quoted line by line, as the output of a command, of a step, in an error
/// and in the log of the job.
fn a_run_of_commands(network: &Network) -> String {
    let store = network.lab.app.store();
    let mut results = Vec::new();
    let mut log = Vec::new();
    for device in &network.devices {
        let quoted: Vec<String> = device
            .entries
            .iter()
            .filter_map(|entry| entry.at(Place::Log, &entry.text))
            .collect();
        let one = device.entries.iter().find(|entry| entry.is_one_line());
        let error = one.map(|entry| format!("`{}`: % rejected", entry.text));
        let outputs = json!([
            {"command": "show running-config", "output": configuration(&device.entries, "NEW")},
            {"command": "show logging", "output": quoted.join("\n"), "error": error},
        ]);
        log.extend(quoted.iter().map(
            |line| json!({"ts": 1, "level": "error", "message": line, "device_id": device.id}),
        ));
        results.push(json!({
            "device_id": device.id, "name": device.platform, "state": "failed",
            "error": error, "outputs": outputs,
            "steps": [{"name": "look", "state": "failed", "detail": error, "outputs": outputs}],
        }));
    }
    let run = json!({"id": "run", "name": "show running-config", "job_id": "job",
                     "commands": ["show running-config", "show logging"],
                     "devices": results.len(), "started_at": 1, "finished_at": 2});
    let job = json!({"id": "job", "kind": "automation.runner", "title": "show running-config",
                     "state": "failed", "started_at": 1, "finished_at": 2, "log": log});
    store.put("automation.runs", "run", &run).expect("the run");
    store
        .put("automation.run_results", "run", &results)
        .expect("its results");
    store.put("jobs", "job", &job).expect("its job");
    "run".into()
}

/// Every string of an answer, one to a line.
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

/// Every piece of `PIECE` characters in a row there is in `text`.
fn pieces(text: &str) -> HashSet<&str> {
    let starts = text.char_indices().map(|(at, _)| at);
    let ends = text.char_indices().map(|(at, ch)| at + ch.len_utf8());
    starts
        .zip(ends.skip(PIECE - 1))
        .map(|(start, end)| &text[start..end])
        .collect()
}

/// What is wrong with the answers, one line each, until they are all in.
#[derive(Default)]
struct Judge {
    wrong: Vec<String>,
}

impl Judge {
    /// `answer` shows none of the values.
    fn shows_none(&mut self, what: &str, answer: &Value, entries: &[Entry]) {
        let mut text = String::new();
        strings(answer, &mut text);
        // A thousand values are looked for in a megabyte, answer after
        // answer. One with no piece in the text has not survived in it, and
        // only the others are worth reading it for.
        let there = pieces(&text);
        for entry in entries {
            for value in &entry.values {
                // A PIN of four digits is also a port or a year.
                if value.len() < 6 {
                    continue;
                }
                let too_short = value.lines().any(|line| line.chars().count() < PIECE);
                if !too_short && pieces(value).is_disjoint(&there) {
                    continue;
                }
                // Six digits of a long hexadecimal key turn up in the random
                // ids of an answer too; twelve in a row do not.
                let hexadecimal =
                    value.len() > 12 && value.chars().all(|ch| ch.is_ascii_hexdigit());
                if hexadecimal
                    && !(12..=value.len()).any(|end| text.contains(&value[end - 12..end]))
                {
                    continue;
                }
                if let Some(piece) = survivor(value, &text) {
                    let at = text.lines().find(|line| line.contains(piece));
                    self.wrong
                        .push(format!("{what}: `{piece}` of {:?} in {at:?}", entry.text));
                }
            }
        }
    }

    /// As above, and something was there to hide.
    fn hides(&mut self, what: &str, answer: &Value, entries: &[Entry]) {
        self.shows_none(what, answer, entries);
        let text = answer.to_string();
        if !text.contains("<secret:") && !text.contains("<hidden>") {
            self.wrong
                .push(format!("{what}: nothing was hidden in {text:.200}"));
        }
    }

    fn done(self) {
        let first: Vec<&String> = self.wrong.iter().take(60).collect();
        assert!(first.is_empty(), "{} wrong: {first:#?}", self.wrong.len());
    }
}

async fn ask(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err:?}"))
}

/// Wait for a job and give back all there is to read of it.
async fn finished(app: &App, started: &Value) -> Value {
    let id = started["job_id"].as_str().expect("a job");
    for _ in 0..600 {
        let job = ask(app, "jobs.get", json!({"id": id})).await;
        if !matches!(
            job["state"].as_str(),
            Some("running" | "queued" | "pending")
        ) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the job did not end");
}

#[tokio::test]
async fn no_method_answers_with_a_secret_of_any_maker() {
    let network = network().await;
    let app = &network.lab.app;
    let mut events = app.subscribe();
    let mut judge = Judge::default();

    for device in &network.devices {
        let Filled {
            platform,
            id,
            entries,
            versions: (now, before),
        } = device;
        for (method, params) in [
            ("config.get", json!({"version_id": now})),
            ("config.latest", json!({"device_id": id})),
            ("config.diff", json!({"a": before, "b": now})),
            ("config.diff", json!({"device_id": id, "context": 0})),
            (
                "config.search",
                json!({"query": ".", "regex": true, "device_ids": [id], "limit": 5000}),
            ),
        ] {
            let answer = ask(app, method, params).await;
            judge.hides(&format!("{method} of {platform}"), &answer, entries);
        }
        // The values themselves as the question: an answer would confirm them.
        let values: Vec<String> = entries
            .iter()
            .flat_map(|entry| &entry.values)
            .filter(|value| value.len() >= 8)
            .filter(|value| value.chars().all(|ch| ch.is_ascii_alphanumeric()))
            .cloned()
            .collect();
        for some in values.chunks(50) {
            let found = ask(
                app,
                "config.search",
                json!({"query": some.join("|"), "regex": true, "case": true, "device_ids": [id]}),
            )
            .await;
            assert_eq!(
                found["matches"],
                json!([]),
                "one of them on {platform} was confirmed: {some:?}"
            );
        }
        let text = configuration(entries, "NEW");
        let kept = ask(
            app,
            "evidence.add_text",
            json!({"title": "what the device said", "text": text, "device_id": id}),
        )
        .await;
        judge.hides(&format!("evidence of {platform}"), &kept, entries);
        let kept = ask(app, "evidence.get", json!({"id": kept["id"]})).await;
        judge.hides(&format!("evidence.get of {platform}"), &kept, entries);

        let quoted: Vec<String> = entries
            .iter()
            .filter_map(|entry| entry.at(Place::Log, &entry.text))
            .collect();
        ask(
            app,
            "logs.ingest",
            json!({"device_id": id, "lines": quoted}),
        )
        .await;
        let logged = ask(app, "logs.query", json!({"device_id": id, "limit": 1000})).await;
        judge.hides(&format!("the log of {platform}"), &logged, entries);
    }

    let all: Vec<Entry> = corpus();
    let run = a_run_of_commands(&network);
    for (method, params) in [
        ("runner.get", json!({})),
        ("playbooks.run_get", json!({})),
        ("runner.compare", json!({"command": "show running-config"})),
        ("runner.search", json!({"query": ".", "regex": true})),
        ("runner.export", json!({"format": "text"})),
        ("runner.export", json!({"format": "csv"})),
        ("runner.export", json!({"format": "json"})),
    ] {
        let mut params = params;
        params["run_id"] = json!(run);
        judge.hides(method, &ask(app, method, params).await, &all);
    }
    for device in &network.devices {
        let one = json!({"run_id": run, "device_id": device.id});
        let answer = ask(app, "runner.get", one).await;
        judge.hides(
            &format!("runner.get of {}", device.platform),
            &answer,
            &device.entries,
        );
    }
    judge.hides(
        "jobs.get of a run",
        &ask(app, "jobs.get", json!({"id": "job"})).await,
        &all,
    );
    judge.shows_none(
        "runner.runs",
        &ask(app, "runner.runs", json!({})).await,
        &all,
    );
    // As with the search of configurations: no value is confirmed. Many at
    // once: each search reads the whole run again.
    let values: Vec<String> = all
        .iter()
        .flat_map(|entry| &entry.values)
        .filter(|value| value.len() >= 8)
        .filter(|value| value.chars().all(|ch| ch.is_ascii_alphanumeric()))
        .cloned()
        .collect();
    for some in values.chunks(300) {
        let query = json!({"run_id": run, "query": some.join("|"), "regex": true});
        let found = ask(app, "runner.search", query).await;
        assert_eq!(found, json!([]), "one of them was confirmed: {some:?}");
    }

    let ids: Vec<&String> = network.devices.iter().map(|device| &device.id).collect();
    let pair = json!({"a": {"device_id": ids[0]}, "b": {"device_id": ids[1]}});
    judge.hides(
        "config.compare",
        &ask(app, "config.compare", pair).await,
        &all,
    );
    judge.shows_none(
        "config.unsaved",
        &ask(app, "config.unsaved", json!({})).await,
        &all,
    );
    for (method, params) in [
        ("insights.scan", json!({})),
        ("labs.twin", json!({"device_ids": ids, "name": "twin"})),
    ] {
        let started = ask(app, method, params).await;
        judge.shows_none(method, &finished(app, &started).await, &all);
    }
    let found = ask(app, "insights.list", json!({"limit": 500})).await;
    assert!(
        found.to_string().contains("unsaved_config"),
        "startup and running differ, and nothing says so"
    );
    judge.shows_none("insights.list", &found, &all);
    for lab in ask(app, "labs.list", json!({}))
        .await
        .as_array()
        .into_iter()
        .flatten()
    {
        let text = ask(
            app,
            "labs.export",
            json!({"id": lab["id"], "format": "yaml"}),
        )
        .await;
        judge.shows_none("labs.export", &text, &all);
    }
    // Changes come last: to plan one the device is read, and what it answers
    // is its newest configuration from then on. Only commands of one line
    // are held here: a change shows its lines one by one, each read by
    // itself, and a line out of the middle of a key says nothing of itself.
    // All devices at once, because most of the time goes by waiting for them.
    let mut asked = JoinSet::new();
    for device in &network.devices {
        let (app, platform, id) = (app.clone(), device.platform, device.id.clone());
        asked.spawn(async move {
            let entries: Vec<Entry> = corpus()
                .into_iter()
                .filter(|entry| entry.platform == platform && entry.is_one_line())
                .collect();
            let lines: Vec<&str> = entries.iter().map(|entry| entry.text.as_str()).collect();
            let intent = json!({"type": "lines", "lines": lines});
            // What a change says about lines a planner may well refuse: the
            // refusal quotes them.
            let mut said = Vec::new();
            for (method, params) in [
                (
                    "changes.create",
                    json!({"title": "t", "targets": [{"device_id": id, "intent": intent}]}),
                ),
                (
                    "changes.preview",
                    json!({"device_id": id, "intent": intent}),
                ),
            ] {
                said.push(match app.rpc(method, params).await {
                    Ok(view) => view,
                    Err(err) => json!({"message": err.message, "details": err.details}),
                });
            }
            (platform, entries, said)
        });
    }
    while let Some(answered) = asked.join_next().await {
        let (platform, entries, said) = answered.expect("a change is planned or refused");
        for said in said {
            judge.shows_none(&format!("a change on {platform}"), &said, &entries);
        }
    }
    for (method, params) in [
        ("changes.list", json!({})),
        ("evidence.list", json!({})),
        ("audit.list", json!({"limit": 1000})),
        ("audit.search", json!({"text": "enable secret"})),
        ("jobs.list", json!({})),
        ("search.query", json!({"q": "secret"})),
    ] {
        // A method that wants other words is no reason to look away.
        match app.rpc(method, params).await {
            Ok(answer) => judge.shows_none(method, &answer, &all),
            Err(err) => panic!("{method}: {err:?}"),
        }
    }
    let mut heard = 0;
    loop {
        match events.try_recv() {
            Ok(event) => {
                heard += 1;
                judge.shows_none(&format!("the event {}", event.topic), &event.payload, &all);
            }
            // More was said than is kept for a listener this slow.
            Err(TryRecvError::Lagged(_)) => continue,
            Err(_) => break,
        }
    }
    assert!(heard > 0, "nobody said anything");
    judge.done();
}

#[tokio::test]
async fn what_a_change_says_about_a_line_of_any_maker_holds_no_value() {
    let lab = testing::lab(testing::builder(), &[]).await;
    let types = device_types(&lab.app).await;
    assert!(types.len() >= 9, "{types:?}");
    let hider = Hider::for_profiles(&lab.app, &types);
    hold("a change", &corpus(), PLACES, Wanted::NoValue, |text| {
        hider.text(text)
    });
    hold(
        "a session of a change",
        &corpus(),
        &[Place::Middle, Place::Prompt, Place::Log],
        Wanted::NoValue,
        |text| hider.transcript(text),
    );
    leaves_ordinary_lines("a change", |text| {
        Hider::for_profiles(&lab.app, &types).text(text)
    });
    // `text` shows the lines of a change one by one; what a device answered
    // goes through `transcript`, which reads them together.
    hides_what_routeros_prints("a session of a change", |text| {
        Hider::for_profiles(&lab.app, &types).transcript(text)
    });
}
