//! An apply that does not live to its end: Nocturne closed, crashed or cut off
//! from the mains at every line it types, a store that will not write, a fault
//! in the program itself. Whatever happened, a change is not left reading as
//! being applied, and what it says of each device is what a person has to know
//! who cannot see the device: whether it may hold some of the change, whether
//! it is going to reload, and how to get back.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use common::*;
use nocturne_app::connect::ConnectState;
use nocturne_app::jobs::JobState;
use nocturne_app::testing::{self, FakeDevice, FakeSim};
use nocturne_app::{App, AppResult};
use nocturne_transport::Connection;
use serde_json::{Value, json};

fn desk_change() -> Value {
    json!({"type": "lines", "lines": [
        "interface GigabitEthernet0/2",
        "description desk 14",
        "exit",
    ]})
}

/// One change over several devices, planned.
async fn over(app: &App, ids: &[String], options: Value) -> Value {
    let targets: Vec<Value> = ids
        .iter()
        .map(|id| json!({"device_id": id, "intent": desk_change()}))
        .collect();
    let created = app
        .rpc(
            "changes.create",
            json!({"title": "test change", "targets": targets, "options": options}),
        )
        .await
        .expect("create");
    run_job(app, "changes.plan", json!({"id": created["id"]})).await;
    get(app, created["id"].as_str().expect("id")).await
}

async fn get(app: &App, id: &str) -> Value {
    app.rpc("changes.get", json!({"id": id}))
        .await
        .expect("get")
}

fn state_of(change: &Value, at: usize) -> &str {
    change["targets"][at]["result"]["state"]
        .as_str()
        .unwrap_or("(none)")
}

fn error_at(change: &Value, at: usize) -> String {
    change["targets"][at]["result"]["error"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn open(dir: &std::path::Path) -> nocturne_app::AppBuilder {
    let mut builder =
        nocturne_app::AppBuilder::new(nocturne_app::AppConfig::at(dir)).expect("the data folder");
    nocturne_app::init(&mut builder);
    nocturne_changes::init(&mut builder);
    nocturne_app::profiles::register(&mut builder, &verified_profile());
    builder
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
}

/// A data folder with an approved change over two switches in it, as it is
/// before the change is applied.
struct Approved {
    dir: tempfile::TempDir,
    /// The first of the two, and what it holds.
    fake: FakeDevice,
    before: String,
    device_id: String,
    id: String,
}

fn approved(options: Value) -> Approved {
    let dir = tempfile::tempdir().expect("a folder");
    let (fake, device_id, id) = runtime().block_on(async {
        let lab = testing::lab(open(dir.path()), &["SW1", "SW2"]).await;
        let app = &lab.app;
        for name in ["SW1", "SW2"] {
            app.rpc(
                "devices.update",
                json!({"id": lab.id(name), "profile": VERIFIED_PROFILE}),
            )
            .await
            .expect("the device type");
        }
        let change = over(app, &lab.ids(), options).await;
        approve(app, &change).await.expect("approve");
        (
            lab.fake("SW1").clone(),
            lab.id("SW1"),
            change["id"].as_str().expect("id").to_string(),
        )
    });
    Approved {
        dir,
        before: fake.running_config(),
        fake,
        device_id,
        id,
    }
}

/// Passes on what is typed, and goes deaf with the `left`th line: the switch
/// gets it and does what it says, and Nocturne has not heard of it yet.
struct Deaf {
    fake: FakeDevice,
    left: Arc<AtomicU32>,
}

#[async_trait::async_trait]
impl nocturne_app::connect::SimConnector for Deaf {
    async fn open(
        &self,
        _app: &App,
        lab: &nocturne_app::model::LabRef,
        _cols: u16,
        _rows: u16,
    ) -> AppResult<Connection> {
        use nocturne_transport::{Backend, Input};
        if lab.node != self.fake.hostname() {
            // The second switch is never got to.
            return std::future::pending().await;
        }
        let device = self.fake.connection();
        let (engine, Backend { mut input, output }) = Connection::pair(device.info().clone(), 256);
        let (writer, mut reader) = device.split();
        let left = self.left.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    item = input.recv() => match item {
                        Some(Input::Data(bytes)) => {
                            let ends = bytes.iter().filter(|byte| matches!(byte, b'\n' | b'\r')).count();
                            let _ = left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                                Some(left.saturating_sub(ends as u32))
                            });
                            if writer.send(bytes).await.is_err() {
                                break;
                            }
                        }
                        Some(Input::Close) | None => {
                            writer.close().await;
                            break;
                        }
                        Some(_) => {}
                    },
                    item = reader.recv() => match item {
                        Some(_) if left.load(Ordering::SeqCst) == 0 => {}
                        Some(item) => {
                            if output.send(item).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    },
                }
            }
        });
        Ok(engine)
    }
}

/// What is left behind when Nocturne dies after the `n`th line it types to the
/// first switch, which has taken that line, and the change as the next start
/// shows it. `None` once the change is over before that.
fn killed_after(n: u32, from: &Approved) -> Option<()> {
    let Approved {
        fake,
        before,
        device_id,
        id,
        ..
    } = from;
    let dir = tempfile::tempdir().expect("a folder");
    for entry in std::fs::read_dir(from.dir.path()).expect("the folder") {
        let entry = entry.expect("a file");
        if entry.file_type().expect("its type").is_file() && entry.file_name() != "nocturne.lock" {
            std::fs::copy(entry.path(), dir.path().join(entry.file_name())).expect("a copy");
        }
    }
    fake.with(|state| {
        state.load(BASE_CONFIG);
        state.reload_in = None;
        state.seen.clear();
    });
    let first = runtime();
    first.block_on(async {
        let app = open(dir.path()).build();
        let left = Arc::new(AtomicU32::new(n));
        app.state::<ConnectState>()
            .set_sim_connector(Arc::new(Deaf {
                fake: fake.clone(),
                left: left.clone(),
            }));
        app.rpc("changes.apply", json!({"id": id}))
            .await
            .expect("started");
        while left.load(Ordering::SeqCst) > 0 && state_of(&get(&app, id).await, 0) != "applied" {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        // For the switch to do what the line says.
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    });
    // The power goes.
    drop(first);

    let seen = fake.seen();
    let said = |line: &str| seen.iter().any(|typed| typed == line);
    let changed = fake.running_config() != *before;
    let reloads = fake.with(|state| state.reload_in.is_some());

    runtime().block_on(async {
        let app = open(dir.path()).build();
        app.state::<ConnectState>()
            .set_sim_connector(Arc::new(FakeSim {
                devices: vec![fake.clone()],
            }));
        let change = get(&app, id).await;
        let here = format!("killed after {seen:?}\n{}", story(&change));
        assert_ne!(change["state"], "applying", "{here}");
        assert_eq!(state_of(&change, 1), "skipped", "{here}");
        says(&error_at(&change, 1), &["this change did not touch it"]);
        if state_of(&change, 0) == "applied" {
            assert!(said("write memory"), "{here}");
            return None;
        }
        let error = error_at(&change, 0);
        if changed {
            assert!(
                ["failed", "guard_fired"].contains(&state_of(&change, 0)),
                "{here}"
            );
            says(&error, &["Nocturne was closed", "check it", "Roll back…"]);
            let undo = undo_of(&app, id, json!([])).await;
            assert_eq!(
                undo["targets"][0]["device_id"], *device_id,
                "the way back is there: {here}"
            );
            assert!(
                commands(&undo).contains(&"description desk 12".to_string()),
                "{here}"
            );
        }
        if reloads {
            assert_eq!(state_of(&change, 0), "guard_fired", "{here}");
            says(
                &error,
                &[
                    "The reload timer of `SW1`",
                    "fires at about",
                    "`reload cancel`",
                ],
            );
        }
        if !changed && !said("reload in 10") && !said("configure terminal") {
            assert!(!reloads);
            if error.contains("did not touch it") {
                assert_eq!(state_of(&change, 0), "skipped", "{here}");
            }
        }
        // Long before anything is sent, nobody is sent forty kilometres.
        if !said("show cdp neighbors detail") {
            says(&error, &["did not touch it"]);
        }
        Some(())
    })
}

/// Killed at every single line it types.
fn killed_at_every_line(guard_minutes: u32) {
    // No line is typed while the device is left to settle.
    let from = approved(json!({"guard_minutes": guard_minutes, "verify": {"settle_s": 0}}));
    let mut lines = 0;
    for n in 1.. {
        assert!(n < 60, "the apply never ends");
        if killed_after(n, &from).is_none() {
            break;
        }
        lines = n;
    }
    assert!(lines > 10, "only {lines} places to be killed at");
}

// Two tests and not one, because each takes a minute and they go side by side.

#[test]
fn a_nocturne_killed_at_any_line_of_an_apply_says_what_it_left_on_the_device() {
    killed_at_every_line(0);
}

#[test]
fn a_nocturne_killed_at_any_line_of_an_apply_names_the_switch_that_runs() {
    killed_at_every_line(10);
}

/// A switch for each way a connection can go.
struct Ways {
    devices: Vec<FakeDevice>,
    /// Answers once and then never again.
    gone: &'static str,
    /// The program itself falls over when it is reached a second time.
    faulty: &'static str,
    opened: AtomicU32,
    opened_faulty: AtomicU32,
}

#[async_trait::async_trait]
impl nocturne_app::connect::SimConnector for Ways {
    async fn open(
        &self,
        _app: &App,
        lab: &nocturne_app::model::LabRef,
        _cols: u16,
        _rows: u16,
    ) -> AppResult<Connection> {
        if lab.node == self.gone && self.opened.fetch_add(1, Ordering::SeqCst) > 0 {
            return Err(nocturne_app::AppError::unavailable("no answer"));
        }
        if lab.node == self.faulty && self.opened_faulty.fetch_add(1, Ordering::SeqCst) > 0 {
            panic!("a fault this test put there");
        }
        Ok(self
            .devices
            .iter()
            .find(|device| device.hostname() == lab.node)
            .expect("one of the lab")
            .connection())
    }
}

fn ways(lab: &testing::Lab, gone: &'static str, faulty: &'static str) {
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(Ways {
            devices: ["SW1", "SW2"]
                .iter()
                .map(|name| lab.fake(name).clone())
                .collect(),
            gone,
            faulty,
            opened: AtomicU32::new(0),
            opened_faulty: AtomicU32::new(0),
        }));
}

/// Nocturne falls over its own feet on one device while it works on another.
/// It used to take the whole apply with it: the other device's session was
/// dropped in the middle, and the change read `applying` until the next start.
#[tokio::test]
async fn a_fault_on_one_device_does_not_drop_the_others_in_the_middle_of_theirs() {
    let lab = lab(&["SW1", "SW2"]).await;
    let app = &lab.app;
    impatient(app).await;
    for name in ["SW1", "SW2"] {
        lab.fake(name)
            .with(|state| state.drop_on = Some("description desk 14".into()));
    }
    let change = over(
        app,
        &lab.ids(),
        json!({"parallel": 2, "stop_on_failure": false, "guard_minutes": 0,
               "verify": {"settle_s": 0}}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    ways(&lab, "", "SW1");
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let after = get(app, change["id"].as_str().unwrap()).await;

    assert_eq!(state_of(&after, 1), "rolled_back", "{after:#}");
    assert_eq!(state_of(&after, 0), "failed");
    says(
        &error_at(&after, 0),
        &["An internal error ended the apply", "`SW1`", "check it"],
    );
    assert_eq!(after["state"], "failed");
}

/// The data folder refuses to be written for a moment, as one device is done
/// with and another is in the middle of its change. The other one is not
/// dropped, and the record of both is written when the folder can be again.
#[tokio::test]
async fn a_store_that_will_not_write_for_a_moment_loses_neither_device_nor_record() {
    let lab = lab(&["SW1", "SW2"]).await;
    let app = &lab.app;
    impatient(app).await;
    for name in ["SW1", "SW2"] {
        lab.fake(name)
            .with(|state| state.drop_on = Some("description desk 14".into()));
    }
    let change = over(
        app,
        &lab.ids(),
        json!({"parallel": 2, "stop_on_failure": false, "guard_minutes": 0,
               "verify": {"settle_s": 0}}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    // SW1 is put back after one second, SW2 is given up after two.
    ways(&lab, "SW2", "");
    let full = app.clone();
    when_step(app, "apply", move || {
        full.store()
            .with(|db| {
                db.execute_batch(
                    "CREATE TRIGGER full BEFORE UPDATE ON docs WHEN NEW.collection = 'changes'
                     BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
                )
            })
            .expect("the disk is full");
    });
    let (emptied, started) = (app.clone(), std::time::Instant::now());
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(2_500)).await;
        emptied
            .store()
            .with(|db| db.execute_batch("DROP TRIGGER full"))
            .expect("and has room again");
    });
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    assert!(started.elapsed() > std::time::Duration::from_secs(2));
    let after = get(app, change["id"].as_str().unwrap()).await;
    assert_eq!(state_of(&after, 0), "rolled_back", "{after:#}");
    assert_eq!(state_of(&after, 1), "failed");
    says(&error_at(&after, 1), &["`SW2` is unreachable"]);
    assert_eq!(after["state"], "failed");
}

/// The store refuses for longer than an apply waits for it. The change used to
/// read as being applied until Nocturne was started again, and could until
/// then be neither undone, cancelled nor deleted.
#[tokio::test]
async fn a_change_whose_end_could_not_be_written_is_closed_once_the_store_takes_it() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = over(
        app,
        &lab.ids(),
        json!({"guard_minutes": 0, "verify": {"settle_s": 0}}),
    )
    .await;
    approve(app, &change).await.expect("approve");
    let full = app.clone();
    when_step(app, "apply", move || {
        full.store()
            .with(|db| {
                db.execute_batch(
                    "CREATE TRIGGER full BEFORE UPDATE ON docs WHEN NEW.collection = 'changes'
                     BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
                )
            })
            .expect("the disk is full");
    });
    let job = try_job(app, "changes.apply", json!({"id": change["id"]}))
        .await
        .expect("started");
    assert_eq!(job.state, JobState::Failed, "{:?}", job.error);
    let id = change["id"].as_str().unwrap();
    assert_eq!(get(app, id).await["state"], "applying");

    app.store()
        .with(|db| db.execute_batch("DROP TRIGGER full"))
        .expect("there is room again");
    let mut after = get(app, id).await;
    for _ in 0..200 {
        if after["state"] != "applying" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        after = get(app, id).await;
    }
    assert_eq!(after["state"], "failed", "{after:#}");
    says(
        &error_at(&after, 0),
        &[
            "Nocturne could not write down how the apply ended",
            "check it",
        ],
    );
    let undo = undo_of(app, id, json!([])).await;
    assert!(
        commands(&undo).contains(&"description desk 12".to_string()),
        "the way back is there: {:?}",
        commands(&undo)
    );
}

/// A device nothing can be written down about is not changed: after a crash
/// nobody would know that it had been.
#[tokio::test]
async fn nothing_is_sent_while_it_cannot_be_written_down_that_it_is() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = over(app, &lab.ids(), json!({})).await;
    approve(app, &change).await.expect("approve");
    // From the first time the record of a device being worked on carries the
    // steps that led there.
    app.store()
        .with(|db| {
            db.execute_batch(
                "CREATE TRIGGER full BEFORE UPDATE ON docs
                 WHEN NEW.collection = 'changes'
                  AND NEW.body LIKE '%\"state\":\"applying\"%'
                  AND NEW.body LIKE '%\"name\":\"drift check\"%'
                 BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
            )
        })
        .expect("the disk is full");
    lab.fake("SW1").clear_seen();
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let after = get(app, change["id"].as_str().unwrap()).await;
    assert_eq!(state_of(&after, 0), "failed", "{after:#}");
    says(
        &error_at(&after, 0),
        &["the change was not sent: that it is under way could not be recorded"],
    );
    assert!(
        !lab.fake("SW1")
            .seen()
            .iter()
            .any(|line| line == "configure terminal")
    );
}

/// One record that cannot be read used to keep every interrupted change from
/// being closed, and every device from being named.
#[tokio::test]
async fn a_record_that_cannot_be_read_does_not_hide_the_other_interrupted_changes() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = over(app, &lab.ids(), json!({})).await;
    let id = change["id"].as_str().unwrap();
    app.store()
        .put(
            "changes",
            "broken",
            &json!({"id": "broken", "state": "applying", "targets": 5}),
        )
        .unwrap();
    let mut stored: Value = app.store().get("changes", id).unwrap().unwrap();
    stored["state"] = json!("applying");
    stored["targets"][0]["result"] = json!({"state": "applying", "started_at": 5_000});
    app.store().put("changes", id, &stored).unwrap();
    // A switch this same change had armed in an earlier run, long gone.
    app.store()
        .put(
            "changes.guards",
            &lab.id("SW1"),
            &json!({"change_id": id, "title": "test change", "armed_at": 4_000,
                    "guard": {"name": "reload timer", "minutes": 10, "arm": ["reload in 10"],
                              "disarm": ["reload cancel"], "effect": "The device reloads."}}),
        )
        .unwrap();
    assert_eq!(nocturne_changes::db::recover_interrupted(app).unwrap(), 1);
    let after = get(app, id).await;
    assert_eq!(after["state"], "failed");
    assert_eq!(state_of(&after, 0), "failed");
    says(&error_at(&after, 0), &["Nocturne was closed", "`SW1`"]);
    assert!(!error_at(&after, 0).contains("reload timer"));
}

/// The PC's clock was set back an hour during the apply, and then Nocturne
/// died: the switch reads as armed before the apply began, and it still fires.
#[tokio::test]
async fn a_switch_that_still_has_to_fire_is_named_whatever_the_clock_says_of_the_apply() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = over(app, &lab.ids(), json!({})).await;
    let id = change["id"].as_str().unwrap();
    let now = nocturne_app::util::now_ms();
    let mut stored: Value = app.store().get("changes", id).unwrap().unwrap();
    stored["state"] = json!("applying");
    stored["targets"][0]["result"] = json!({"state": "applying", "started_at": now + 3_600_000});
    app.store().put("changes", id, &stored).unwrap();
    app.store()
        .put(
            "changes.guards",
            &lab.id("SW1"),
            &json!({"change_id": id, "title": "test change", "armed_at": now - 1_000,
                    "guard": {"name": "reload timer", "minutes": 10, "arm": ["reload in 10"],
                              "disarm": ["reload cancel"], "effect": "The device reloads."}}),
        )
        .unwrap();
    nocturne_changes::db::recover_interrupted(app).unwrap();
    let after = get(app, id).await;
    assert_eq!(state_of(&after, 0), "guard_fired");
    says(
        &error_at(&after, 0),
        &["The reload timer of `SW1`", "fires at about"],
    );
}

/// Nocturne was closed between the last device of an undo and the end of it:
/// what it put back is put back, and the change it undoes says so.
#[tokio::test]
async fn an_undo_that_was_cut_off_after_a_device_still_counts_for_that_device() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    impatient(app).await;
    let change = over(app, &lab.ids(), json!({})).await;
    approve(app, &change).await.expect("approve");
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("write memory".into(), "% Unable to write to NVRAM".into());
    });
    run_job(app, "changes.apply", json!({"id": change["id"]})).await;
    let id = change["id"].as_str().unwrap();
    assert!(!error_at(&get(app, id).await, 0).is_empty(), "not saved");
    let undo = undo_of(app, id, json!([])).await;
    let undo_id = undo["id"].as_str().unwrap();
    let mut stored: Value = app.store().get("changes", undo_id).unwrap().unwrap();
    stored["state"] = json!("applying");
    stored["targets"][0]["result"] = json!({"state": "applied", "started_at": 5_000});
    app.store().put("changes", undo_id, &stored).unwrap();
    nocturne_changes::db::recover_interrupted(app).unwrap();
    let after = get(app, id).await;
    assert_eq!(after["state"], "rolled_back", "{after:#}");
    assert_eq!(
        error_at(&after, 0),
        "",
        "nobody has to save a change that is gone"
    );
}
