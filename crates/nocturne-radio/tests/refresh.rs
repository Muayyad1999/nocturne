//! Having the radios read now. The one method here that makes something
//! read a device; the devices are the core's fakes, over a command-line
//! session.

mod common;

use std::sync::Arc;

use async_trait::async_trait;
use common::{A, B, C, master, peer, radio_type, slave};
use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::jobs::{self, Job, JobState};
use nocturne_app::model::LabRef;
use nocturne_app::testing::{self, FakeSim, Lab};
use nocturne_app::{App, AppError, AppResult, collect, profiles};
use nocturne_drivers::model::Kind;
use nocturne_transport::Connection;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A tower, a house and a switch, each with a command line. The first two
/// are of a type whose radios can be read.
async fn network() -> Lab {
    let mut builder = testing::builder();
    profiles::register(&mut builder, &radio_type());
    nocturne_radio::init(&mut builder);
    let lab = testing::lab(builder, &["TOWER", "HOUSE", "SWITCH"]).await;
    for name in ["TOWER", "HOUSE"] {
        let update = json!({"id": lab.id(name), "profile": "test_radio"});
        call(&lab.app, "devices.update", update).await;
    }
    answers(
        &lab,
        "TOWER",
        &[master("wlan1", A)],
        &[peer("wlan1", B, "house")],
    );
    answers(
        &lab,
        "HOUSE",
        &[slave("wlan1", B, A)],
        &[peer("wlan1", A, "tower")],
    );
    lab
}

/// What a fake prints when it is asked for its radios.
fn answers(lab: &Lab, name: &str, radios: &[Value], peers: &[Value]) {
    lab.fake(name).with(|state| {
        state
            .outputs
            .insert("show radios".into(), json!(radios).to_string());
        state
            .outputs
            .insert("show radio peers".into(), json!(peers).to_string());
    });
}

async fn call(app: &App, method: &str, params: Value) -> Value {
    let shown = params.to_string();
    match app.rpc(method, params).await {
        Ok(value) => value,
        Err(err) => panic!("{method} {shown}: {err:?}"),
    }
}

async fn refresh(app: &App, params: Value) -> Job {
    let started = call(app, "radio.links.refresh", params).await;
    let id = started["job_id"].as_str().expect("a job");
    jobs::wait(app, id).await.expect("the job is there")
}

async fn list(app: &App) -> Value {
    call(app, "radio.links", json!({})).await
}

#[tokio::test(start_paused = true)]
async fn a_refresh_reads_every_radio_there_is_and_pairs_them() {
    let lab = network().await;
    for round in 1..=2 {
        let job = refresh(&lab.app, json!({})).await;
        assert_eq!(job.state, JobState::Succeeded, "{job:?}");
        assert_eq!(
            job.result,
            Some(
                json!({"asked": 2, "failed": [], "incomplete": [], "skipped": [], "made": [],
                        "links": 0})
            ),
            "round {round}"
        );
    }
    let job = refresh(&lab.app, json!({})).await;
    assert_eq!((job.done, job.total), (2, 2), "it does not stop short");
    let page = list(&lab.app).await;
    let link = &page["rows"][0];
    assert_eq!(link["name"], "TOWER – HOUSE");
    assert_eq!(link["one_sided"], false);
    let result = job.result.expect("a result");
    assert_eq!(
        result["made"],
        json!([{"id": link["id"], "name": "TOWER – HOUSE"}])
    );
    assert_eq!(result["links"], 1);

    // It is the two reads and nothing else, and a device without radios is
    // left alone.
    for name in ["TOWER", "HOUSE"] {
        let mut seen = lab.fake(name).seen();
        seen.retain(|line| line.contains("radio"));
        assert_eq!(
            seen,
            ["show radios", "show radio peers"].repeat(3),
            "{name}"
        );
    }
    assert_eq!(lab.fake("SWITCH").seen(), Vec::<String>::new());

    // A link is made once.
    let result = refresh(&lab.app, json!({})).await.result.expect("a result");
    assert_eq!((&result["made"], &result["links"]), (&json!([]), &json!(1)));
}

#[tokio::test(start_paused = true)]
async fn a_read_that_failed_is_kept_as_one_until_a_read_answers_it() {
    let lab = network().await;
    for _ in 0..3 {
        refresh(&lab.app, json!({})).await;
    }
    // The house does not know the second command any more.
    lab.fake("HOUSE").with(|state| {
        state.outputs.remove("show radio peers");
    });
    let job = refresh(&lab.app, json!({})).await;
    assert_eq!(
        job.state,
        JobState::Succeeded,
        "one device is not the round"
    );
    let house = lab.id("HOUSE");
    let told = job.log.iter().filter(|line| line.level == "warn");
    let told: Vec<_> = told.map(|line| (&line.device_id, &line.message)).collect();
    let failed = &job.result.as_ref().expect("a result")["failed"];
    assert_eq!(failed.as_array().map(Vec::len), Some(1), "{failed:#}");
    assert_eq!(
        (&failed[0]["device_id"], &failed[0]["name"]),
        (&json!(lab.id("HOUSE")), &json!("HOUSE"))
    );
    let why = failed[0]["error"].as_str().expect("a reason");
    assert!(
        why.starts_with("what is registered on them: ") && why.contains("show radio peers"),
        "{why}"
    );
    assert_eq!(told, [(&Some(house), &why.to_string())], "it is in its log");

    let page = list(&lab.app).await;
    let covered = page["coverage"]["devices"].as_array().expect("devices");
    let house = covered
        .iter()
        .find(|entry| entry["device_id"] == lab.id("HOUSE"))
        .expect("the house");
    assert_eq!(
        (&house["state"], &house["error"]),
        (&json!("failed"), &json!(why))
    );
    let link = &page["rows"][0];
    assert_eq!(
        link["state"], "observing",
        "a failed read contradicts nothing"
    );
    assert_eq!(
        link["problems"],
        json!([format!("the last read of HOUSE did not work: {why}")])
    );
    let detail = call(&lab.app, "radio.link.get", json!({"id": link["id"]})).await;
    assert_eq!(detail["ends"][1]["read_error"], json!(why));
    assert!(
        detail["ends"][1]["radio"].is_object(),
        "what was read before is still shown"
    );

    answers(
        &lab,
        "HOUSE",
        &[slave("wlan1", B, A)],
        &[peer("wlan1", A, "tower")],
    );
    refresh(&lab.app, json!({"device_ids": [lab.id("HOUSE")]})).await;
    let page = list(&lab.app).await;
    assert_eq!(page["rows"][0]["problems"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn a_type_that_reads_the_radios_alone_has_answered_once_they_are_read() {
    let mut builder = testing::builder();
    let both = radio_type();
    let (radios_alone, _) = both.split_once("  radio_peers:").expect("it reads both");
    profiles::register(&mut builder, radios_alone);
    nocturne_radio::init(&mut builder);
    let lab = testing::lab(builder, &["TOWER"]).await;
    let update = json!({"id": lab.id("TOWER"), "profile": "test_radio"});
    call(&lab.app, "devices.update", update).await;
    let covered = async || {
        let job = refresh(&lab.app, json!({})).await;
        let failed = job.result.expect("a result")["failed"].clone();
        let page = list(&lab.app).await;
        let state = page["coverage"]["devices"][0]["state"].clone();
        (failed.as_array().map(Vec::len), state)
    };
    // It does not know the command yet, and has no other for its stations.
    assert_eq!(covered().await, (Some(1), json!("failed")));
    answers(&lab, "TOWER", &[master("wlan1", A)], &[]);
    assert_eq!(covered().await, (Some(0), json!("ok")));
}

/// A door that stays shut, and somebody else who had what is behind it read
/// in the meantime.
struct ReadMeanwhile(String);

#[async_trait]
impl SimConnector for ReadMeanwhile {
    async fn open(&self, app: &App, _: &LabRef, _: u16, _: u16) -> AppResult<Connection> {
        // Apart by the machine's own clock, which is what a read is dated by.
        let a_moment = || std::thread::sleep(std::time::Duration::from_millis(5));
        a_moment();
        let radios = vec![master("wlan1", A)];
        collect::store_many(app, &self.0, vec![(Kind::Radio, radios)], "test")?;
        collect::store_many(app, &self.0, vec![(Kind::RadioPeers, vec![])], "test")?;
        a_moment();
        Err(AppError::unavailable("nobody answers the door"))
    }
}

#[tokio::test(start_paused = true)]
async fn a_read_that_worked_while_another_was_failing_is_the_later_word() {
    let lab = network().await;
    let tower = lab.id("TOWER");
    let connect = lab.app.state::<ConnectState>();
    connect.set_sim_connector(Arc::new(ReadMeanwhile(tower.clone())));
    let job = refresh(&lab.app, json!({"device_ids": [tower]})).await;
    let failed = &job.result.expect("a result")["failed"];
    assert_eq!(failed[0]["error"], "nobody answers the door", "{failed:#}");
    let page = list(&lab.app).await;
    let covered = page["coverage"]["devices"].as_array().expect("devices");
    let entry = covered.iter().find(|entry| entry["device_id"] == tower);
    let entry = entry.expect("it is covered");
    assert_eq!(
        (&entry["state"], &entry["error"]),
        (&json!("ok"), &Value::Null)
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_cannot_be_reached_is_said_to_have_failed_and_not_to_have_no_radio() {
    let lab = network().await;
    let gone = json!({"name": "GONE", "profile": "test_radio",
                      "lab": {"lab_id": "testlab", "node": "nobody"}});
    let gone = call(&lab.app, "devices.create", gone).await;
    let job = refresh(
        &lab.app,
        json!({"device_ids": [gone["id"], lab.id("TOWER")]}),
    )
    .await;
    assert_eq!(job.state, JobState::Succeeded, "the tower was read");
    assert_eq!(json!(job.failed), json!([gone["id"]]));
    let result = job.result.expect("a result");
    assert_eq!(result["asked"], 2);
    assert_eq!(result["failed"][0]["name"], "GONE");
    let page = list(&lab.app).await;
    let covered = page["coverage"]["devices"].as_array().expect("devices");
    let entry = covered
        .iter()
        .find(|entry| entry["device_id"] == gone["id"]);
    let entry = entry.expect("it is covered");
    assert_eq!(entry["state"], "failed");
    assert_eq!(entry["error"], result["failed"][0]["error"]);

    // Asked alone, it makes the whole reading one that failed. What came of
    // it is kept all the same.
    let alone = refresh(&lab.app, json!({"device_ids": [gone["id"]]})).await;
    assert_eq!(alone.state, JobState::Failed);
    assert_eq!(json!(alone.error), result["failed"][0]["error"]);
    let alone = alone.result.expect("a result, and not only that it failed");
    assert_eq!(alone["failed"], result["failed"]);

    // Nor is it said to be unknown where another radio names it: its
    // interfaces were read once, and one has the address of that master.
    let interfaces = vec![json!({"name": "radio1", "mac": C})];
    let id = gone["id"].as_str().expect("an id");
    collect::store_many(&lab.app, id, vec![(Kind::Interfaces, interfaces)], "test")
        .expect("stored");
    answers(&lab, "HOUSE", &[slave("wlan1", B, C)], &[]);
    refresh(&lab.app, json!({"device_ids": ["HOUSE"]})).await;
    let page = list(&lab.app).await;
    let unpaired = page["unpaired"].as_array().expect("a list");
    let house = unpaired.iter().find(|it| it["device_name"] == "HOUSE");
    assert_eq!(
        house.expect("it is listed")["why"],
        "it is connected to GONE radio1: the last read of its radios did not work"
    );
}

#[tokio::test(start_paused = true)]
async fn rows_that_were_left_out_are_told_apart_from_a_read_that_failed() {
    let lab = network().await;
    let no_role = json!({"interface": "wlan2", "stack": "wireless"});
    answers(
        &lab,
        "TOWER",
        &[master("wlan1", A), no_role],
        &[peer("wlan1", B, "house")],
    );
    let job = refresh(&lab.app, json!({"device_ids": ["tower"]})).await;
    let result = job.result.expect("a result");
    assert_eq!(result["failed"], json!([]));
    let why = result["incomplete"][0]["error"].as_str().expect("a reason");
    assert!(
        why.starts_with("its radios: 1 of 2 rows did not fit the model"),
        "{why}"
    );
    assert_eq!(
        list(&lab.app).await["coverage"]["devices"][2]["state"],
        "ok"
    );
}

#[tokio::test(start_paused = true)]
async fn only_devices_whose_radios_can_be_read_are_asked() {
    let lab = network().await;
    let refused = |params: Value| {
        let app = lab.app.clone();
        async move {
            app.rpc("radio.links.refresh", params)
                .await
                .expect_err("refused")
        }
    };
    let unknown = refused(json!({"device_ids": ["nobody"]})).await;
    assert_eq!(
        (unknown.code, unknown.message.as_str()),
        ("not_found", "device `nobody` was not found")
    );
    let switch = refused(json!({"device_ids": [lab.id("SWITCH")]})).await;
    assert_eq!(
        (switch.code, switch.message.as_str()),
        (
            "invalid",
            "none of these devices has radios that can be read (SWITCH: it is of a type whose \
             radios are not read)"
        )
    );
    // Beside one that can, it is left out and said to be.
    let both = json!({"device_ids": [lab.id("SWITCH"), "TOWER", lab.id("TOWER")]});
    let job = refresh(&lab.app, both).await;
    assert_eq!(job.title, "Read the radios of TOWER");
    let result = job.result.expect("a result");
    assert_eq!(result["asked"], 1);
    assert_eq!(
        result["skipped"],
        json!([{"device_id": lab.id("SWITCH"), "name": "SWITCH",
                "why": "it is of a type whose radios are not read"}])
    );
    for name in ["TOWER", "HOUSE"] {
        call(&lab.app, "devices.delete", json!({"ids": [lab.id(name)]})).await;
    }
    let nothing = refused(json!({})).await;
    assert_eq!(
        (nothing.code, nothing.message.as_str()),
        (
            "invalid",
            "no device of the inventory is of a type whose radios can be read"
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_is_asked_what_it_is_and_one_without_a_command_line_is_not() {
    let lab = network().await;
    let camera = json!({"name": "CAMERA", "address": "camera.example.net",
                        "transport": "none", "profile": "test_radio"});
    let camera = call(&lab.app, "devices.create", camera).await;
    let refused = lab
        .app
        .rpc("radio.links.refresh", json!({"device_ids": ["CAMERA"]}))
        .await
        .expect_err("refused");
    assert_eq!(
        (refused.code, refused.message.as_str()),
        (
            "invalid",
            "none of these devices has radios that can be read (CAMERA: it has no command line to \
             ask it on)"
        )
    );

    // Nobody has said what this one is. It says so itself, and that it is
    // nothing with a radio is not left out of the answer.
    let new = json!({"name": "NEW", "profile": "", "credential_id": lab.credential_id,
                     "lab": {"lab_id": "testlab", "node": "SWITCH"}});
    let new = call(&lab.app, "devices.create", new).await;
    let job = refresh(&lab.app, json!({"device_ids": ["CAMERA", "NEW"]})).await;
    let result = job.result.expect("a result");
    assert_eq!(
        (&result["asked"], &result["failed"]),
        (&json!(1), &json!([]))
    );
    assert_eq!(
        result["skipped"],
        json!([
            {"device_id": camera["id"], "name": "CAMERA",
             "why": "it has no command line to ask it on"},
            {"device_id": new["id"], "name": "NEW",
             "why": "it turned out to be of no type whose radios are read"},
        ])
    );
    let page = list(&lab.app).await;
    let covered = page["coverage"]["devices"].as_array().expect("devices");
    let states: Vec<(&Value, &Value)> = covered
        .iter()
        .filter(|entry| [&camera["id"], &new["id"]].contains(&&entry["device_id"]))
        .map(|entry| (&entry["device_id"], &entry["state"]))
        .collect();
    let unsupported = json!("unsupported");
    assert_eq!(
        states,
        [(&camera["id"], &unsupported), (&new["id"], &unsupported)]
    );
}

#[tokio::test(start_paused = true)]
async fn whoever_asked_is_on_the_job_and_on_the_reading_it_starts() {
    let lab = network().await;
    refresh(&lab.app, json!({"origin": "schedule"})).await;
    let all = call(&lab.app, "jobs.list", json!({})).await;
    let jobs = all.as_array().or_else(|| all["rows"].as_array());
    let mut seen: Vec<(&str, &str)> = jobs
        .expect("jobs")
        .iter()
        .map(|job| {
            (
                job["kind"].as_str().expect("a kind"),
                job["origin"].as_str().expect("an origin"),
            )
        })
        .collect();
    seen.sort_unstable();
    assert_eq!(
        seen,
        [("collect.run", "schedule"), ("radio.refresh", "schedule")]
    );
}

/// The lab, with some of its devices never answering the door.
struct Silent {
    lab: FakeSim,
    nodes: &'static [&'static str],
}

#[async_trait]
impl SimConnector for Silent {
    async fn open(&self, app: &App, lab: &LabRef, cols: u16, rows: u16) -> AppResult<Connection> {
        if self.nodes.contains(&lab.node.as_str()) {
            std::future::pending::<()>().await;
        }
        self.lab.open(app, lab, cols, rows).await
    }
}

fn silence(lab: &Lab, nodes: &'static [&'static str]) {
    let devices = ["TOWER", "HOUSE"].map(|name| lab.fake(name).clone());
    let lab_with_silence = Silent {
        lab: FakeSim {
            devices: devices.to_vec(),
        },
        nodes,
    };
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(lab_with_silence));
}

/// The one job of a kind there is.
fn job_of(app: &App, kind: &str) -> Job {
    let of_it = jobs::JobFilter {
        kind: Some(kind.to_string()),
        ..Default::default()
    };
    let found = jobs::list(app, &of_it).expect("the jobs");
    assert_eq!(found.len(), 1, "{kind}: {found:?}");
    jobs::get(app, &found[0].id).expect("the job")
}

#[tokio::test(start_paused = true)]
async fn a_refresh_that_is_cancelled_takes_its_reading_with_it() {
    let lab = network().await;
    silence(&lab, &["TOWER", "HOUSE"]);
    let started = call(&lab.app, "radio.links.refresh", json!({})).await;
    let id = started["job_id"].as_str().expect("a job").to_string();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(
        jobs::get(&lab.app, &id).expect("it").state,
        JobState::Running
    );
    // Nobody waits for the radios while they are being read.
    let began = tokio::time::Instant::now();
    list(&lab.app).await;
    assert_eq!(began.elapsed(), std::time::Duration::ZERO);

    call(&lab.app, "jobs.cancel", json!({"id": id})).await;
    let job = jobs::wait(&lab.app, &id).await.expect("it ends");
    assert_eq!(job.state, JobState::Cancelled);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let reading = job_of(&lab.app, "collect.run");
    assert!(reading.state.is_finished(), "{reading:?}");
}

#[tokio::test(start_paused = true)]
async fn a_reading_that_somebody_stopped_is_not_passed_off_as_one_that_worked() {
    // The core ends such a job as cancelled, with what came of the devices it
    // had read by then.
    let stop_the_reading = async |lab: &Lab| {
        let started = call(&lab.app, "radio.links.refresh", json!({})).await;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let reading = job_of(&lab.app, "collect.run");
        assert_eq!(reading.state, JobState::Running);
        call(&lab.app, "jobs.cancel", json!({"id": reading.id})).await;
        let id = started["job_id"].as_str().expect("a job");
        jobs::wait(&lab.app, id).await.expect("it ends")
    };
    let lab = network().await;
    silence(&lab, &["HOUSE"]);
    let job = stop_the_reading(&lab).await;
    assert_eq!(job.state, JobState::Succeeded, "the tower was read");
    let result = job.result.expect("a result");
    assert_eq!(result["asked"], 2);
    assert_eq!(
        result["failed"],
        json!([{"device_id": lab.id("HOUSE"), "name": "HOUSE",
                "error": "it was not read: the reading was stopped before it was done"}])
    );
    let page = list(&lab.app).await;
    let states: Vec<&Value> = page["coverage"]["devices"]
        .as_array()
        .expect("devices")
        .iter()
        .map(|entry| &entry["state"])
        .collect();
    assert_eq!(
        states,
        ["never", "unsupported", "ok"],
        "HOUSE did not fail, SWITCH has none, TOWER was read"
    );

    let lab = network().await;
    silence(&lab, &["TOWER", "HOUSE"]);
    let job = stop_the_reading(&lab).await;
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(
        job.error.as_deref(),
        Some("the radios were not read: the reading was stopped before it was done")
    );
}

#[tokio::test(start_paused = true)]
async fn a_refresh_that_worked_for_no_radio_has_failed() {
    let lab = network().await;
    // They let us in and know neither command.
    for name in ["TOWER", "HOUSE"] {
        lab.fake(name).with(|state| {
            state.outputs.remove("show radios");
            state.outputs.remove("show radio peers");
        });
    }
    let job = refresh(&lab.app, json!({})).await;
    assert_eq!(
        (job.state, job.error.as_deref()),
        (JobState::Failed, Some("all 2 failed"))
    );
    let result = job.result.expect("what came of each is kept");
    assert_eq!(result["failed"].as_array().map(Vec::len), Some(2));

    // One that turns out to have no radios did not make it work either.
    let new = json!({"name": "NEW", "profile": "", "credential_id": lab.credential_id,
                     "lab": {"lab_id": "testlab", "node": "SWITCH"}});
    call(&lab.app, "devices.create", new).await;
    let job = refresh(&lab.app, json!({"device_ids": ["TOWER", "NEW"]})).await;
    assert_eq!(job.state, JobState::Failed, "{job:?}");

    // With one of the two kinds read, something was.
    answers(&lab, "TOWER", &[master("wlan1", A)], &[]);
    lab.fake("TOWER").with(|state| {
        state.outputs.remove("show radio peers");
    });
    let job = refresh(&lab.app, json!({"device_ids": ["TOWER"]})).await;
    assert_eq!((job.state, job.failed), (JobState::Succeeded, vec![]));
}

/// A connector that breaks down, and the reading with it.
struct Broken;

#[async_trait]
impl SimConnector for Broken {
    async fn open(&self, _: &App, _: &LabRef, _: u16, _: u16) -> AppResult<Connection> {
        panic!("a fault in the connector, which this test is about");
    }
}

#[tokio::test(start_paused = true)]
async fn a_reading_that_broke_down_is_not_a_refresh_that_worked() {
    let lab = network().await;
    let connect = lab.app.state::<ConnectState>();
    connect.set_sim_connector(Arc::new(Broken));
    let job = refresh(&lab.app, json!({})).await;
    assert_eq!((job.state, job.result), (JobState::Failed, None));
    assert_eq!(
        job.error.as_deref(),
        Some("the radios were not read: the operation stopped unexpectedly (internal error)")
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_that_changed_between_two_refreshes_starts_the_count_again() {
    let lab = network().await;
    refresh(&lab.app, json!({})).await;
    refresh(&lab.app, json!({})).await;
    answers(
        &lab,
        "TOWER",
        &[master("wlan1", A)],
        &[peer("wlan1", C, "barn")],
    );
    refresh(&lab.app, json!({})).await;
    answers(
        &lab,
        "TOWER",
        &[master("wlan1", A)],
        &[peer("wlan1", B, "house")],
    );
    refresh(&lab.app, json!({})).await;
    refresh(&lab.app, json!({})).await;
    assert_eq!(list(&lab.app).await["rows"], json!([]));
    refresh(&lab.app, json!({})).await;
    assert_eq!(
        list(&lab.app).await["rows"].as_array().map(Vec::len),
        Some(1)
    );
}
