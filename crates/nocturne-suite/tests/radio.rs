//! Radio links in the whole application.
//!
//! `nocturne-radio` tests itself against stand-ins for its neighbours. What
//! only the assembled application can show is asked here: that nothing starts
//! its work but a person, and that it goes on telling the truth when the
//! rest of the application does what it does. A lab is deleted under a link,
//! the vault is locked, Nocturne is closed in the middle of a reading, and a
//! data directory comes from a version that had never heard of radio links.
//!
//! No built-in device type reads radios yet. The radios here are two routers
//! of a lab whose device type is one's own, which is what a person has to do
//! today as well; what they say of themselves is made up by that type.

use std::path::Path;
use std::time::Duration;

use nocturne_app::testing;
use nocturne_suite::{App, AppBuilder, AppConfig};
use serde_json::{Value, json};

const PATIENCE: Duration = Duration::from_secs(60);

async fn rpc(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {err:?}"))
}

/// The job once it has ended.
async fn ended(app: &App, started: &Value) -> Value {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        let job = rpc(app, "jobs.get", json!({"id": started["job_id"]})).await;
        if job["state"] != "running" {
            return job;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the job did not end: {job:#}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Reads the radios of every device that has a type for it. What came of each
/// is in the result, whichever way a reading that worked for none has ended.
async fn read(app: &App) -> Value {
    let started = rpc(app, "radio.links.refresh", json!({})).await;
    let job = ended(app, &started).await;
    assert!(job["result"].is_object(), "{job:#}");
    job["result"].clone()
}

async fn links(app: &App) -> Vec<Value> {
    let page = rpc(app, "radio.links", json!({})).await;
    page["rows"].as_array().expect("rows").clone()
}

/// The devices whose radios can be read, as `(state, error)`.
async fn covered(app: &App) -> Vec<(String, Option<String>)> {
    let page = rpc(app, "radio.links", json!({})).await;
    let devices = page["coverage"]["devices"].as_array().expect("devices");
    devices
        .iter()
        .filter(|device| device["state"] != "unsupported")
        .map(|device| {
            let text = |key: &str| device[key].as_str().map(str::to_string);
            (text("state").expect("a state"), text("error"))
        })
        .collect()
}

/// A device type of one's own, for two of the lab's routers: `R1` says that
/// it is the master of a link and the other one that it is its slave.
const TWO_RADIOS: &str = r#"
id: two_radios
name: Two radios
vendor: Test
description: A lab router that says of itself that it is one end of a radio link.
maturity: experimental
extends: cisco_ios
radio:
  stacks:
    wireless: {}
collect:
  radio:
    - command: show version
      stack: wireless
      parser: {regex: '(?m)^(?P<host>\S+) uptime is'}
      map:
        interface: "'wlan1'"
        mode: "'bridge' if host == 'R1' else 'station-bridge'"
        role: "'master' if host == 'R1' else 'slave'"
        single_peer: "host == 'R1'"
        enabled: "true"
        managed_by: "'none'"
        mac: "'02:00:00:00:00:01' if host == 'R1' else '02:00:00:00:00:02'"
        bssid: "none if host == 'R1' else '02:00:00:00:00:01'"
        frequency_mhz: "5180"
        width_mhz: "20 if host == 'R1' else none"
        offset_mhz: "0 if host == 'R1' else none"
  radio_peers:
    - command: show version
      stack: wireless
      parser: {regex: '(?m)^(?P<host>\S+) uptime is'}
      map:
        interface: "'wlan1'"
        peer_mac: "'02:00:00:00:00:02' if host == 'R1' else '02:00:00:00:00:01'"
        signal_dbm: "-58"
"#;

/// A lab with two such routers in it, running; its id.
async fn two_radios(app: &App) -> String {
    rpc(app, "profiles.save", json!({"yaml": TWO_RADIOS})).await;
    let lab = rpc(
        app,
        "labs.create",
        json!({"name": "Hill", "example": "ospf_triangle"}),
    )
    .await;
    rpc(app, "labs.start", json!({"id": lab["id"]})).await;
    let devices = rpc(app, "devices.list", json!({})).await;
    let mut ends = 0;
    for device in devices.as_array().expect("the inventory") {
        if ["R1", "R2"]
            .iter()
            .any(|node| device["lab"]["node"] == *node)
        {
            let type_of_it = json!({"id": device["id"], "profile": "two_radios"});
            rpc(app, "devices.update", type_of_it).await;
            ends += 1;
        }
    }
    assert_eq!(ends, 2, "the example has the routers this test needs");
    lab["id"].as_str().expect("an id").to_string()
}

fn at(dir: &Path) -> App {
    nocturne_suite::start(AppConfig::at(dir)).expect("the application starts")
}

/// The application as it was before it had radio links: the core, and the
/// labs that the radios of this test live in.
fn before_radio_links(dir: &Path) -> App {
    let mut builder = AppBuilder::new(AppConfig::at(dir)).expect("an application on disk");
    nocturne_app::init(&mut builder);
    nocturne_lab::init(&mut builder);
    builder.build()
}

#[tokio::test]
async fn nothing_about_a_radio_starts_by_itself_or_is_within_the_assistants_reach() {
    let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
    let registered: Vec<String> = app
        .methods()
        .into_iter()
        .filter(|method| method.starts_with("radio."))
        .map(str::to_string)
        .collect();
    assert!(!registered.is_empty(), "the feature is in this build");
    // Those to come are kept out before they exist: what they ask for takes a
    // radio off the air.
    let to_come = [
        "radio.survey.request",
        "radio.retune.propose",
        "radio.prepare.propose",
        "radio.drill.propose",
        "radio.guard.remove.propose",
        "changes.guards.check",
    ]
    .map(str::to_string);

    for never in [
        "changes.reach.state",
        "changes.reach.forget",
        "changes.standing",
    ] {
        assert!(
            !app.methods().iter().any(|method| method.starts_with(never)),
            "a way to a device cannot be stated, and nothing is approved for good: {never}"
        );
    }

    for method in registered.iter().chain(&to_come) {
        assert!(
            !nocturne_automation::schedules::ALLOWED.contains(&method.as_str()),
            "a schedule or a trigger could call `{method}`"
        );
        let action = json!({"method": method, "params": {}});
        let when = json!({"type": "interval", "every_s": 3600});
        for (save, params) in [
            (
                "schedules.save",
                json!({"name": "x", "action": action, "when": when}),
            ),
            (
                "triggers.save",
                json!({"name": "x", "action": action, "topic": "devices.state"}),
            ),
        ] {
            let refused = app
                .rpc(save, params)
                .await
                .expect_err("it is not accepted")
                .to_string();
            assert!(refused.contains("cannot be"), "{save}: {refused}");
        }
    }

    for method in &registered {
        let of_it = nocturne_assistant::tools::boundary::NEVER
            .iter()
            .filter(|(_, methods)| methods.contains(&method.as_str()));
        assert_eq!(of_it.count(), 1, "`{method}` is kept from the assistant");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_a_device_type_that_reads_radios_every_device_says_so_and_nothing_is_read() {
    let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
    // The page lays an empty list on the device types when none reads radios.
    let types = rpc(&app, "profiles.list", json!({})).await;
    let reads = |list: &Value| {
        let of_all = list["profiles"].as_array().expect("profiles").clone();
        of_all.iter().any(|it| {
            let kinds = it["collects"].as_array().expect("kinds");
            kinds.contains(&json!("radio"))
        })
    };
    if reads(&types) {
        // The day a type that comes with Nocturne reads radios, the sentence
        // of that page and this test are both out of date.
        panic!("a built-in device type reads radios now: see `docs/dev/features/radio.md`");
    }
    // The last one is left for Nocturne to find out, as most are.
    for (name, profile) in [("A", "mikrotik_routeros"), ("B", "cisco_ios"), ("NEW", "")] {
        rpc(
            &app,
            "devices.create",
            json!({"name": name, "address": "192.0.2.1", "profile": profile}),
        )
        .await;
    }
    let page = rpc(&app, "radio.links", json!({})).await;
    let devices = page["coverage"]["devices"].as_array().expect("devices");
    let states: Vec<&Value> = devices.iter().map(|device| &device["state"]).collect();
    assert_eq!(states, ["unsupported", "unsupported", "unsupported"]);
    // Nothing is missing of a device that is never asked.
    assert_eq!(page["gaps"], json!([]));
    let refused = app
        .rpc("radio.links.refresh", json!({}))
        .await
        .expect_err("there is nothing to read");
    assert!(
        refused.to_string().contains("whose radios can be read"),
        "{refused}"
    );

    let refused = app
        .rpc("radio.links.refresh", json!({"device_ids": ["NEW"]}))
        .await
        .expect_err("what it is makes no difference");
    assert!(
        refused
            .to_string()
            .contains("no device type here reads radios"),
        "{refused}"
    );

    rpc(&app, "profiles.save", json!({"yaml": TWO_RADIOS})).await;
    assert!(reads(&rpc(&app, "profiles.list", json!({})).await));
    // From now on it does make one.
    let page = rpc(&app, "radio.links", json!({})).await;
    let new = &page["coverage"]["devices"][2];
    assert_eq!(new["state"], "never", "{new}");
    assert!(
        new["error"]
            .to_string()
            .contains("has not been found out yet")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_link_is_found_in_the_running_application_and_goes_with_its_lab() {
    let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
    let lab = two_radios(&app).await;
    for reads in 1..=3 {
        assert_eq!(links(&app).await, Vec::<Value>::new(), "read {reads}");
        let result = read(&app).await;
        assert_eq!(result["failed"], json!([]), "{result:#}");
    }
    let found = links(&app).await;
    assert_eq!(found.len(), 1, "{found:#?}");
    let id = found[0]["id"].clone();
    assert_eq!(found[0]["lab"], true);
    assert_eq!(found[0]["state"], "observing");

    // What it says of its neighbours is meant for whoever looks at the link.
    let detail = rpc(&app, "radio.link.get", json!({"id": id})).await;
    let gaps = detail["gaps"].as_array().expect("gaps");
    for gap in gaps.iter().map(|gap| gap.as_str().expect("a sentence")) {
        assert!(!gap.contains('`'), "the name of a method: {gap}");
    }

    let mut events = app.subscribe();
    rpc(&app, "labs.delete", json!({"id": lab})).await;
    let gone = async {
        loop {
            let event = events.recv().await.expect("an event");
            if event.topic == "radio.link.changed" && event.payload["id"] == id {
                return event.payload.clone();
            }
        }
    };
    let gone = tokio::time::timeout(PATIENCE, gone).await;
    let gone = gone.expect("an open page is told");
    assert_eq!(gone["change"], "deleted", "{gone}");
    assert_eq!(links(&app).await, Vec::<Value>::new());
    for (method, params) in [
        ("radio.link.get", json!({"id": id})),
        ("radio.history", json!({"link_id": id})),
    ] {
        let refused = app.rpc(method, params).await.expect_err("it is gone");
        assert_eq!(refused.code, "not_found", "{method}: {refused:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_was_read_before_nocturne_knew_radio_links_counts() {
    let dir = tempfile::tempdir().unwrap();
    {
        let app = before_radio_links(dir.path());
        assert!(!app.methods().contains(&"radio.links"));
        two_radios(&app).await;
        for _ in 0..2 {
            let kinds = json!({"kinds": ["radio", "radio_peers"], "device_ids": []});
            let devices = rpc(&app, "devices.list", json!({})).await;
            let ids: Vec<&Value> = devices
                .as_array()
                .expect("the inventory")
                .iter()
                .filter(|device| device["profile"] == "two_radios")
                .map(|device| &device["id"])
                .collect();
            let mut params = kinds;
            params["device_ids"] = json!(ids);
            let started = rpc(&app, "collect.run", params).await;
            assert_eq!(ended(&app, &started).await["state"], "succeeded");
        }
        app.shutdown();
    }
    let app = at(dir.path());
    assert_eq!(
        covered(&app).await,
        [("ok".to_string(), None), ("ok".to_string(), None)],
        "the reads of the version before are taken over"
    );
    // Two of the three reads that make a link were there already.
    let result = read(&app).await;
    assert_eq!(result["made"].as_array().map(Vec::len), Some(1), "{result}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_nocturne_in_the_middle_of_a_reading_costs_that_reading_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let (before, job) = {
        let app = at(dir.path());
        two_radios(&app).await;
        for _ in 0..3 {
            read(&app).await;
        }
        let before = links(&app).await;
        assert_eq!(before.len(), 1);
        let started = rpc(&app, "radio.links.refresh", json!({})).await;
        let job = rpc(&app, "jobs.get", json!({"id": started["job_id"]})).await;
        assert_eq!(job["state"], "running", "{job:#}");
        app.shutdown();
        (before, started)
    };
    let app = at(dir.path());
    let after = links(&app).await;
    assert_eq!(after.len(), 1);
    assert_eq!(
        (&after[0]["id"], &after[0]["state"]),
        (&before[0]["id"], &before[0]["state"])
    );
    let job = rpc(&app, "jobs.get", json!({"id": job["job_id"]})).await;
    assert_ne!(
        job["state"], "running",
        "nobody is reading any more: {job:#}"
    );
    // The type a person gave them is the lab's business; the link is there
    // for the next reading all the same.
    let history = json!({"link_id": after[0]["id"]});
    let moves = rpc(&app, "radio.history", history).await;
    assert_eq!(moves["rows"].as_array().map(Vec::len), Some(1), "{moves:#}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_locked_vault_hides_no_link_and_is_named_as_the_reason_a_read_failed() {
    let dir = tempfile::tempdir().unwrap();
    let app = at(dir.path());
    rpc(&app, "profiles.save", json!({"yaml": TWO_RADIOS})).await;
    let credential = rpc(
        &app,
        "credentials.create",
        json!({"name": "radios", "username": "admin", "password": "pw"}),
    )
    .await;
    // Nothing answers at this address, and nothing is asked there either:
    // without its password no connection is begun.
    let device = rpc(
        &app,
        "devices.create",
        json!({"name": "TOWER", "address": "127.0.0.1", "port": 9, "transport": "telnet",
               "profile": "two_radios", "credential_id": credential["id"]}),
    )
    .await;
    let pair = json!({"ends": [
        {"device_id": device["id"], "interface": "wlan1"},
        {"mac": "02:00:00:00:00:02", "seen_as": "HOUSE"},
    ]});
    rpc(&app, "radio.link.save", pair).await;
    rpc(
        &app,
        "vault.set_password",
        json!({"new": "correct horse battery"}),
    )
    .await;
    rpc(&app, "vault.lock", Value::Null).await;

    assert_eq!(links(&app).await.len(), 1, "what is known is not a secret");
    let result = read(&app).await;
    assert_eq!(result["failed"].as_array().map(Vec::len), Some(1));
    let (state, error) = covered(&app).await.remove(0);
    assert_eq!(state, "failed");
    let error = error.expect("a reason");
    assert!(error.contains("master password"), "{error}");
    let row = &links(&app).await[0];
    assert!(
        row["problems"].to_string().contains("master password"),
        "{row:#}"
    );

    rpc(
        &app,
        "vault.unlock",
        json!({"password": "correct horse battery"}),
    )
    .await;
    read(&app).await;
    let (_, error) = covered(&app).await.remove(0);
    let error = error.expect("nothing answers at that address");
    assert!(!error.contains("master password"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_scheduled_collection_reads_the_radios_for_which_nobody_else_asks() {
    // Until the monitor reads radios, this is what the page tells a person
    // to do who does not want to press the button every time.
    let mut builder = AppBuilder::new(AppConfig::in_memory()).expect("an in-memory app");
    nocturne_suite::init(&mut builder);
    let lab = testing::lab(builder, &["R1"]).await;
    let app = &lab.app;
    assert!(
        !app.methods().contains(&"monitor.radio"),
        "the monitor reads radios now: the page and this test are out of date"
    );
    rpc(app, "profiles.save", json!({"yaml": TWO_RADIOS})).await;
    let profile = json!({"id": lab.id("R1"), "profile": "two_radios"});
    rpc(app, "devices.update", profile).await;
    lab.fake("R1").with(|state| {
        let printed = "R1 uptime is 1 week\n".to_string();
        state.outputs.insert("show version".into(), printed);
    });
    let schedule = rpc(
        app,
        "schedules.save",
        json!({"name": "Radios", "when": {"type": "interval", "every_s": 300},
               "action": {"method": "collect.run",
                          "params": {"device_ids": [lab.id("R1")], "kinds": ["radio", "radio_peers"]}}}),
    )
    .await;
    let started = rpc(app, "schedules.run_now", json!({"id": schedule["id"]})).await;
    assert_eq!(ended(app, &started).await["state"], "succeeded");
    assert_eq!(covered(app).await, [("ok".to_string(), None)]);
    // Between the preparation of any session and its end stands what the type
    // names as its read, and nothing else.
    assert_eq!(
        lab.fake("R1").with(|state| state.seen.clone()),
        [
            "enable",
            "terminal length 0",
            "terminal width 511",
            "show version",
            "exit"
        ]
    );
}

/// What takes a radio off the air while it runs, as a MikroTik writes it. A
/// link that is scanned from is down until the scan ends.
const OFF_THE_AIR: [&str; 7] = [
    "/interface wireless scan wlan1",
    "/interface wireless scan wlan1 duration=5",
    "/interface wireless frequency-monitor wlan1",
    "/interface wireless spectral-scan wlan1",
    "/interface wireless snooper snoop wlan1",
    "/interface wifi scan wifi1",
    "/interface w60g scan wlan60-1",
];

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_reading_can_start_a_scan_which_would_take_the_link_down() {
    let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
    // A reading sends the commands of the device's type, and a type that has
    // one of these among them does not come into being.
    for command in OFF_THE_AIR {
        for policy in [
            "",
            // Nor does it help to call it a read where the type says what it is.
            "policy: {read_only: ['^/interface '], disruptive: ['scan|frequency-monitor|snoop']}\n",
        ] {
            let yaml = format!(
                "id: scanner\nname: Scanner\nextends: mikrotik_routeros\nmaturity: experimental\n{policy}\
                 radio: {{stacks: {{wireless: {{}}}}}}\n\
                 collect:\n  radio:\n    - {{command: '{command}', stack: wireless, parser: kv, map: {{interface: name}}}}\n"
            );
            let refused = app
                .rpc("profiles.save", json!({"yaml": yaml}))
                .await
                .expect_err(command)
                .to_string();
            assert!(
                refused.contains("collectors may only run read-only commands"),
                "{command}: {refused}"
            );
        }
    }
    // And no type that comes with Nocturne takes one for a read, so none of
    // the other ways to read a device sends it either.
    let types = rpc(&app, "profiles.list", json!({})).await;
    let types = types["profiles"].as_array().expect("profiles");
    // A camera's type has no command line, so no line can be sent to it.
    for profile in types.iter().filter(|it| it["kind"].is_null()) {
        let device = json!({"name": profile["id"], "address": "192.0.2.1", "profile": profile["id"],
                            "transport": "ssh"});
        let device = rpc(&app, "devices.create", device).await;
        let asked = json!({"device_id": device["id"], "text": OFF_THE_AIR.join("\n")});
        let judged = rpc(&app, "terminal.classify", asked).await;
        let lines = judged.as_array().expect("lines");
        assert_eq!(lines.len(), OFF_THE_AIR.len(), "{judged:#}");
        for line in lines {
            assert_ne!(line["class"], "read_only", "{}: {line}", profile["id"]);
        }
    }
}
