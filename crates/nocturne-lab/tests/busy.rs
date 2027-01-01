//! A lab that is starting or being reset is busy for as long as the
//! simulator needs, which for a large lab is minutes. Nothing else waits for
//! it: not the application, not another lab, not another lab's console.
//! While a lab is being reset, whatever needs its simulator is refused at
//! once, in words that say so; what does not is answered as usual; and the
//! consoles open on it wait for it.
//!
//! These run on a multi-threaded runtime with two workers, the smallest on
//! which "every worker is parked" can happen, and every call is made from a
//! task of its own and timed from the moment it was asked, as a request to
//! the server would be: on a runtime whose workers are all parked such a
//! task does not even begin, so timing it from the inside would measure
//! nothing. Answers are compared with the time the busy lab still needed
//! rather than with a fixed bound, so that a slow machine slows both alike.

mod common;

use std::time::{Duration, Instant};

use common::*;
use nocturne_app::connect::{self, CliOptions, OpenOptions};
use nocturne_app::{App, AppResult, Event, inventory};
use nocturne_transport::{Connection, Output};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

/// Routers in the ring the tests keep busy: a start or a reset of it takes
/// a second or two in a test build.
const RING: usize = 60;

/// How long after the reset or the start was asked for the other calls are
/// made. Waited out with `std::thread::sleep` on the test's own thread: a
/// tokio timer is fired by an idle worker, and with every worker parked
/// (what a reset used to do) it would not fire before the reset was over.
const HEAD_START: Duration = Duration::from_millis(100);

/// An answer, and when it came.
struct Answer {
    result: AppResult<Value>,
    asked: Instant,
    at: Instant,
}

impl Answer {
    fn took(&self) -> Duration {
        self.at - self.asked
    }
}

/// Make a call from a task of its own.
fn ask(app: &App, method: &'static str, params: Value) -> JoinHandle<Answer> {
    let app = app.clone();
    let asked = Instant::now();
    tokio::spawn(async move {
        let result = app.rpc(method, params).await;
        Answer {
            result,
            asked,
            at: Instant::now(),
        }
    })
}

/// Type a command on an open console from a task of its own, and read until
/// the answer contains `until`.
fn type_on(
    mut console: Connection,
    command: &'static str,
    until: &'static str,
) -> JoinHandle<(Instant, Connection)> {
    tokio::spawn(async move {
        console
            .send(command)
            .await
            .expect("the console takes input");
        let mut seen = String::new();
        while !seen.contains(until) {
            match tokio::time::timeout(Duration::from_secs(60), console.recv()).await {
                Ok(Some(Output::Data(bytes))) => seen.push_str(&String::from_utf8_lossy(&bytes)),
                other => panic!("the console said {other:?} after {seen:?}"),
            }
        }
        (Instant::now(), console)
    })
}

/// A console on a node of a running lab, past its greeting.
async fn open_console(app: &App, lab: &Value, node: &str) -> Connection {
    let device = inventory::get(app, lab["devices"][node].as_str().expect("a device"))
        .expect("the device exists");
    let mut console = connect::open(app, &device, &OpenOptions::default())
        .await
        .expect("a console opens");
    match tokio::time::timeout(Duration::from_secs(10), console.recv()).await {
        Ok(Some(Output::Data(_))) => console,
        other => panic!("no greeting on {node}: {other:?}"),
    }
}

fn id_of(view: &Value) -> String {
    view["id"].as_str().expect("an id").to_string()
}

/// Wait until the lab says it is being reset: the reset has its simulator.
async fn until_being_reset(app: &App, lab: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let answer = app.rpc("labs.get", json!({ "id": lab })).await;
        match answer {
            Err(err) if err.message.contains("is being reset") => return,
            other if Instant::now() > deadline => {
                panic!("the lab never said it was being reset: {other:?}")
            }
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// The busy lab still had to work for a while when `asked` was made, or the
/// test proves nothing.
fn still_busy(busy: &Answer, asked: Instant, what: &str) {
    assert!(
        busy.at > asked + Duration::from_millis(200),
        "the busy lab was done {:?} after it was asked, too soon after `{what}` \
         was asked for the test to mean anything: use a bigger ring",
        busy.took()
    );
}

/// `answer` came in less than half the time the busy lab still needed after
/// it was asked: it did not wait for the busy lab.
fn did_not_wait(answer: &Answer, busy: &Answer, what: &str) {
    still_busy(busy, answer.asked, what);
    let remaining = busy.at - answer.asked;
    assert!(
        answer.took() * 2 < remaining,
        "`{what}` took {:?}, waiting for a lab that needed {remaining:?} more",
        answer.took()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lab_being_reset_holds_up_neither_the_application_nor_another_lab() {
    let app = app();
    fast_ticks(&app).await;
    let neighbour = start_example(&app, "basic_switching", "Neighbour").await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    app.rpc("labs.start", json!({ "id": ring }))
        .await
        .expect("the ring starts");
    let console = open_console(&app, &neighbour, "SW1").await;

    let reset = ask(&app, "labs.reset", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let calls = [
        ("app.info", ask(&app, "app.info", Value::Null)),
        ("devices.list", ask(&app, "devices.list", Value::Null)),
        (
            "labs.get of the other lab",
            ask(&app, "labs.get", json!({"id": id_of(&neighbour)})),
        ),
    ];
    let typed_at = Instant::now();
    let typed = type_on(console, "show clock\r", "UTC");

    let mut answers = Vec::new();
    for (what, call) in calls {
        answers.push((what, call.await.unwrap()));
    }
    let (answered_at, _console) = typed.await.unwrap();
    let reset = reset.await.unwrap();
    reset.result.as_ref().expect("the reset itself succeeds");

    for (what, answer) in &answers {
        if let Err(err) = &answer.result {
            panic!("`{what}` failed during the reset: {err:?}");
        }
        did_not_wait(answer, &reset, what);
    }
    let console = Answer {
        result: Ok(Value::Null),
        asked: typed_at,
        at: answered_at,
    };
    did_not_wait(&console, &reset, "show clock on the other lab's console");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn calls_about_a_lab_being_reset_are_refused_at_once_and_say_so() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let view = app
        .rpc("labs.start", json!({ "id": ring }))
        .await
        .expect("the ring starts");
    let console = open_console(&app, &view, "R0").await;
    let r1 = inventory::get(&app, view["devices"]["R1"].as_str().unwrap()).unwrap();

    let reset = ask(&app, "labs.reset", json!({ "id": ring }));
    until_being_reset(&app, &ring).await;
    let refused = [
        ("labs.get", ask(&app, "labs.get", json!({ "id": ring }))),
        (
            "labs.node.config",
            ask(
                &app,
                "labs.node.config",
                json!({"lab_id": ring, "node": "R1"}),
            ),
        ),
        (
            "labs.node.move",
            ask(
                &app,
                "labs.node.move",
                json!({"lab_id": ring, "positions": {"R1": {"x": 1.0, "y": 1.0}}}),
            ),
        ),
        (
            "a second labs.reset",
            ask(&app, "labs.reset", json!({ "id": ring })),
        ),
    ];
    let links = ask(&app, "labs.links", json!({}));
    let export = ask(&app, "labs.export", json!({ "id": ring }));
    let opening = {
        let app = app.clone();
        let asked = Instant::now();
        tokio::spawn(async move {
            let opened = connect::open(&app, &r1, &OpenOptions::default())
                .await
                .map(|_| Value::Null);
            Answer {
                result: opened,
                asked,
                at: Instant::now(),
            }
        })
    };
    // Typed while the lab is being reset: the console waits for the reset
    // rather than being closed or losing the keystrokes.
    let typed = type_on(console, "show clock\r", "UTC");

    let mut answers = Vec::new();
    for (what, call) in refused {
        answers.push((what, call.await.unwrap()));
    }
    answers.push(("a new console", opening.await.unwrap()));
    let links = links.await.unwrap();
    let export = export.await.unwrap();
    let reset = reset.await.unwrap();
    reset.result.as_ref().expect("the reset itself succeeds");

    for (what, answer) in &answers {
        let err = match &answer.result {
            Ok(value) => panic!("`{what}` was answered during the reset: {value}"),
            Err(err) => err,
        };
        assert_eq!(err.code, "unavailable", "{what}: {err:?}");
        assert!(
            err.message.contains("`Ring` is being reset"),
            "{what}: the refusal says why: {err:?}"
        );
        did_not_wait(answer, &reset, what);
    }

    // What does not need the simulator is answered. Every lab's cabling is
    // listed, so that a map of every lab does not lose them all because one
    // is being reset; whether a link of that lab is up is unknown until the
    // reset is over, and said to be.
    did_not_wait(&links, &reset, "labs.links");
    let rows = links.result.expect("labs.links answers during a reset");
    let rows: Vec<&Value> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["lab_id"] == ring.as_str())
        .collect();
    assert_eq!(rows.len(), RING, "every link of the ring: {rows:?}");
    assert!(
        rows.iter()
            .all(|row| row["running"] == true && row["up"].is_null()),
        "{rows:?}"
    );
    // A reset changes nothing a lab file holds, so the file is the lab's.
    did_not_wait(&export, &reset, "labs.export");
    let text = export.result.expect("labs.export answers during a reset");
    let spec: Value = serde_json::from_str(text["text"].as_str().unwrap()).unwrap();
    assert_eq!(spec["nodes"].as_array().unwrap().len(), RING);

    // The console that was open throughout answers once the reset is over.
    let (_, _console) = typed.await.unwrap();
    let after = app
        .rpc("labs.get", json!({ "id": ring }))
        .await
        .expect("the lab answers again once the reset is over");
    assert_eq!(after["running"], true);
    let up = app
        .rpc("labs.links", json!({ "lab_id": ring }))
        .await
        .unwrap();
    assert!(
        up.as_array().unwrap().iter().all(|row| row["up"] == true),
        "the ring is cabled and up again: {up}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lab_being_reset_can_be_stopped_and_the_reset_gives_up() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    app.rpc("labs.start", json!({ "id": ring }))
        .await
        .expect("the ring starts");
    // How long a whole reset of this ring takes here.
    let whole = ask(&app, "labs.reset", json!({ "id": ring }))
        .await
        .unwrap();
    whole.result.as_ref().expect("the ring is reset");

    let reset = ask(&app, "labs.reset", json!({ "id": ring }));
    until_being_reset(&app, &ring).await;
    let stop = ask(&app, "labs.stop", json!({ "id": ring })).await.unwrap();
    let reset = reset.await.unwrap();

    let stopped = stop
        .result
        .expect("stopping is not refused because of the reset");
    assert_eq!(stopped["running"], false);
    assert_eq!(
        stopped["unsaved_nodes"],
        json!([]),
        "the reset was rebooting every node from its saved configuration"
    );
    let err = reset
        .result
        .expect_err("the reset gave up with the lab instead of finishing");
    assert_eq!(err.code, "conflict", "{err:?}");
    assert!(
        err.message.contains("was not reset: the lab was stopped"),
        "{err:?}"
    );
    // It gave up rather than running on for nobody.
    assert!(
        (reset.at - stop.at) * 2 < whole.took(),
        "the reset answered {:?} after the stop; a whole one takes {:?}",
        reset.at - stop.at,
        whole.took()
    );
    let view = app.rpc("labs.get", json!({ "id": ring })).await.unwrap();
    assert_eq!(view["running"], false);
    // And it starts again from what was saved.
    let again = app
        .rpc("labs.start", json!({ "id": ring }))
        .await
        .expect("the ring starts again");
    assert_eq!(again["snapshot"]["nodes"].as_array().unwrap().len(), RING);
}

/// The campus started paused, so that nothing but the start and the reset
/// moves its clock, then reset: its clock, what the canvas shows and every
/// device's tables.
async fn campus_after_a_reset() -> Value {
    let app = app();
    app.rpc(
        "settings.set",
        json!({"section": "labs", "value": {"default_speed": 0}}),
    )
    .await
    .unwrap();
    let campus = app
        .rpc("labs.create", json!({"name": "Campus", "example": "demo"}))
        .await
        .unwrap();
    let id = id_of(&campus);
    app.rpc("labs.start", json!({ "id": id })).await.unwrap();
    let view = app
        .rpc("labs.reset", json!({ "id": id }))
        .await
        .expect("the campus is reset");
    let mut tables = serde_json::Map::new();
    for node in view["snapshot"]["nodes"].as_array().unwrap() {
        if node["cli"] == "ios" {
            let name = node["name"].as_str().unwrap();
            let read = app
                .rpc("labs.node.tables", json!({"lab_id": id, "node": name}))
                .await
                .unwrap();
            tables.insert(name.to_string(), read);
        }
    }
    assert!(!tables.is_empty());
    json!({"sim_time": view["sim_time"], "snapshot": view["snapshot"], "tables": tables})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_lab_reset_twice_ends_in_the_same_state() {
    // Two resets of one lab from the same state, side by side so that each
    // gets the machine at different moments: a reset settles in slices of
    // simulated time, never of real time, so where it ends is the lab's
    // business alone.
    let (first, second) = tokio::join!(campus_after_a_reset(), campus_after_a_reset());
    assert!(first == second, "{first}\n\nis not\n\n{second}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn starting_a_large_lab_holds_up_no_console_on_a_running_one() {
    let app = app();
    fast_ticks(&app).await;
    let running = start_example(&app, "basic_switching", "Running").await;
    let sw1 = running["devices"]["SW1"].as_str().unwrap().to_string();
    let ring = id_of(&import_ring(&app, "Ring", RING).await);

    let start = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let console = {
        let app = app.clone();
        let asked = Instant::now();
        tokio::spawn(async move {
            let read = async {
                let mut cli = connect::cli(&app, &sw1, CliOptions::default()).await?;
                let clock = cli.read("show clock").await?;
                cli.close().await;
                Ok(Value::String(clock.output))
            };
            let result = read.await;
            Answer {
                result,
                asked,
                at: Instant::now(),
            }
        })
    };
    let console = console.await.unwrap();
    let start = start.await.unwrap();
    start.result.as_ref().expect("the ring starts");
    let clock = console
        .result
        .as_ref()
        .expect("the running lab's console answers");
    assert!(clock.as_str().unwrap().contains("UTC"), "{clock}");
    did_not_wait(&console, &start, "a console on the running lab");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_labs_start_side_by_side() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let small = id_of(
        &app.rpc(
            "labs.create",
            json!({"name": "Small", "example": "basic_switching"}),
        )
        .await
        .unwrap(),
    );

    let large = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let small = ask(&app, "labs.start", json!({ "id": small }))
        .await
        .unwrap();
    let large = large.await.unwrap();
    large.result.as_ref().expect("the ring starts");
    assert_eq!(
        small.result.as_ref().expect("the small lab starts")["running"],
        true
    );
    did_not_wait(&small, &large, "starting another lab");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_starts_of_one_lab_make_one_running_lab() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let mut events = app.subscribe();

    let first = ask(&app, "labs.start", json!({ "id": ring }));
    let second = ask(&app, "labs.start", json!({ "id": ring }));
    let (first, second) = (first.await.unwrap(), second.await.unwrap());
    for answer in [&first, &second] {
        let view = answer.result.as_ref().expect("both starts succeed");
        assert_eq!(view["running"], true);
    }
    let mut started = 0;
    while let Ok(event) = events.try_recv() {
        if event.topic == "labs.changed"
            && event.payload["lab_id"] == ring.as_str()
            && event.payload["reason"] == "started"
        {
            started += 1;
        }
    }
    assert_eq!(started, 1, "the lab was started once, not twice");
    let list = app.rpc("labs.list", Value::Null).await.unwrap();
    assert_eq!(
        list.as_array()
            .unwrap()
            .iter()
            .filter(|lab| lab["running"] == true)
            .count(),
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lab_being_started_counts_against_the_limit() {
    let app = app();
    fast_ticks(&app).await;
    app.rpc(
        "settings.set",
        json!({"section": "labs", "value": {"max_running": 1}}),
    )
    .await
    .unwrap();
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let small = id_of(
        &app.rpc("labs.create", json!({"name": "Small"}))
            .await
            .unwrap(),
    );

    // Asked side by side with room for one: whichever loads first takes the
    // place, and the other is told why it did not start.
    let large = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let other = ask(&app, "labs.start", json!({ "id": small }));
    let (large, other) = (large.await.unwrap(), other.await.unwrap());
    let refused: Vec<_> = [&large, &other]
        .into_iter()
        .filter_map(|answer| answer.result.as_ref().err())
        .collect();
    assert_eq!(
        refused.len(),
        1,
        "one of the two starts: {:?}, {:?}",
        large.result,
        other.result
    );
    assert_eq!(refused[0].code, "conflict", "{:?}", refused[0]);
    assert!(
        refused[0].message.contains("1 lab runs"),
        "{:?}",
        refused[0]
    );
    let list = app.rpc("labs.list", Value::Null).await.unwrap();
    assert_eq!(
        list.as_array()
            .unwrap()
            .iter()
            .filter(|lab| lab["running"] == true)
            .count(),
        1
    );
}

/// The names of the nodes and, by name, the ends of the cables that
/// `labs.get` answers with.
async fn what_is_in(app: &App, lab: &str) -> (Vec<String>, Vec<(String, String)>) {
    let view = app.rpc("labs.get", json!({ "id": lab })).await.unwrap();
    let nodes = view["snapshot"]["nodes"].as_array().unwrap();
    let name = |id: &Value| {
        let node = nodes.iter().find(|node| node["id"] == *id);
        node.expect("a node")["name"].as_str().unwrap().to_string()
    };
    (
        nodes.iter().map(|node| name(&node["id"])).collect(),
        view["snapshot"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|link| (name(&link["a"]), name(&link["b"])))
            .collect(),
    )
}

/// The monitor starts a lab by asking one of its devices for a console, so
/// this happens to somebody who is drawing a lab and never pressed Start.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_drawn_while_a_lab_is_being_started_is_in_the_lab_that_runs() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let (_, cables) = what_is_in(&app, &ring).await;

    let start = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let drawn = Instant::now();
    for name in ["PC1", "PC2"] {
        app.rpc(
            "labs.node.add",
            json!({"lab_id": ring, "model": "pc", "x": 1.0, "y": 1.0, "name": name}),
        )
        .await
        .expect("a device is added while the lab is being started");
    }
    app.rpc(
        "labs.link.add",
        json!({"lab_id": ring, "a": {"node": "PC1"}, "b": {"node": "PC2"}}),
    )
    .await
    .expect("a cable is drawn while the lab is being started");
    let start = start.await.unwrap();
    still_busy(&start, drawn, "labs.node.add");
    start.result.expect("the lab starts");

    let drawn = ("PC1".to_string(), "PC2".to_string());
    let (nodes, running) = what_is_in(&app, &ring).await;
    assert!(
        nodes.contains(&drawn.0) && nodes.contains(&drawn.1),
        "{nodes:?}"
    );
    assert_eq!(running.len(), cables.len() + 1);
    assert!(running.contains(&drawn), "{running:?}");

    // And it is what the lab is kept as, not only what it shows.
    app.rpc("labs.stop", json!({ "id": ring })).await.unwrap();
    let (_, stored) = what_is_in(&app, &ring).await;
    assert!(stored.contains(&drawn), "{stored:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lab_deleted_while_it_is_being_started_neither_runs_nor_leaves_a_device() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);

    let start = ask(&app, "labs.start", json!({ "id": ring }));
    until_being_started(&app, &ring).await;
    app.rpc("labs.delete", json!({ "id": ring }))
        .await
        .expect("the lab is deleted");
    let start = start.await.unwrap();
    let Err(err) = start.result else {
        panic!("a deleted lab does not start");
    };
    assert_eq!(err.code, "not_found", "{err:?}");
    let left = app.rpc("devices.list", json!({})).await.unwrap();
    assert!(!left.to_string().contains("Ring/"), "{left}");
}

/// Wait until the lab says that it is being started.
async fn until_being_started(app: &App, lab: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let view = app.rpc("labs.get", json!({ "id": lab })).await.unwrap();
        assert_eq!(view["running"], false, "it ran before anybody saw it start");
        if view["starting"] == true {
            return;
        }
        assert!(Instant::now() < deadline, "the lab never began to start");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The reasons of the `labs.changed` that were published for a lab.
fn reasons(events: &mut tokio::sync::broadcast::Receiver<Event>, lab: &str) -> Vec<String> {
    let mut reasons = Vec::new();
    while let Ok(event) = events.try_recv() {
        if event.topic == "labs.changed" && event.payload["lab_id"] == lab {
            reasons.push(event.payload["reason"].as_str().unwrap().to_string());
        }
    }
    reasons
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lab_stopped_while_it_is_being_started_does_not_run() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let devices = app.rpc("devices.list", json!({})).await.unwrap();
    let mut events = app.subscribe();

    let start = ask(&app, "labs.start", json!({ "id": ring }));
    until_being_started(&app, &ring).await;
    let list = app.rpc("labs.list", Value::Null).await.unwrap();
    assert_eq!(list[0]["starting"], true, "{list}");
    // Somebody else wants it too (the monitor, a console), and waits.
    let waiting = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let stop = ask(&app, "labs.stop", json!({ "id": ring })).await.unwrap();
    assert_eq!(
        stop.result.as_ref().expect("it is stopped")["running"],
        false
    );

    let start = start.await.unwrap();
    for start in [&start, &waiting.await.unwrap()] {
        // Not `expect_err`, which would print a lab of sixty routers.
        let Err(err) = &start.result else {
            panic!("it does not run");
        };
        assert_eq!(err.code, "cancelled", "{err:?}");
        assert_eq!(
            err.message,
            "the lab `Ring` was stopped while it was being started"
        );
    }
    let view = app.rpc("labs.get", json!({ "id": ring })).await.unwrap();
    assert_eq!(view["running"], false);
    assert_eq!(view["starting"], false);
    assert_eq!(reasons(&mut events, &ring), ["starting", "not_started"]);
    let left = app.rpc("devices.list", json!({})).await.unwrap();
    assert_eq!(
        left.as_array().unwrap().len(),
        devices.as_array().unwrap().len()
    );
    let audit = app.rpc("audit.list", json!({ "limit": 20 })).await.unwrap();
    assert!(
        audit
            .to_string()
            .contains("Stopped lab `Ring` while it was being started"),
        "{audit}"
    );

    // A stop is for the start there was, not for the next one.
    let again = ask(&app, "labs.start", json!({ "id": ring }))
        .await
        .unwrap();
    let view = again.result.as_ref().expect("it starts when asked again");
    assert_eq!(
        (&view["running"], &view["starting"]),
        (&json!(true), &json!(false))
    );
    // And nobody waited for what the simulator was in the middle of.
    assert!(
        (start.at - stop.at) * 5 < again.took(),
        "the start answered {:?} after the stop; a whole one takes {:?}",
        start.at - stop.at,
        again.took()
    );
}

/// A client that closes its window ends its request, and nobody is left whom
/// the start could answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_nobody_waits_for_any_more_is_over_and_says_so() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let mut events = app.subscribe();
    let start = ask(&app, "labs.start", json!({ "id": ring }));
    until_being_started(&app, &ring).await;
    start.abort();
    assert!(start.await.is_err_and(|err| err.is_cancelled()));
    let view = app.rpc("labs.get", json!({ "id": ring })).await.unwrap();
    assert_eq!(view["starting"], false);
    assert_eq!(reasons(&mut events, &ring), ["starting", "not_started"]);
}

/// A start that has to load the lab again each time somebody moves a device
/// would not end while the canvas is being tidied.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lab_tidied_while_it_is_being_started_is_loaded_once_and_keeps_its_places() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);

    let start = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let moved = Instant::now();
    app.rpc(
        "labs.node.move",
        json!({"lab_id": ring, "positions": {"R0": {"x": 4321.0, "y": 1234.0}}}),
    )
    .await
    .unwrap();
    app.rpc(
        "labs.update",
        json!({"id": ring, "name": "Tidy", "notes": [{"text": "The core", "x": 5.0, "y": 6.0}]}),
    )
    .await
    .unwrap();
    let start = start.await.unwrap();
    still_busy(&start, moved, "labs.node.move");
    let view = start.result.expect("the lab starts");
    assert_eq!(view["name"], "Tidy");
    assert_eq!(view["snapshot"]["notes"][0]["text"], "The core");
    let place = |view: &Value| {
        let nodes = view["snapshot"]["nodes"].as_array().unwrap();
        let node = nodes.iter().find(|node| node["name"] == "R0").unwrap();
        (node["x"].as_f64().unwrap(), node["y"].as_f64().unwrap())
    };
    assert_eq!(place(&view), (4321.0, 1234.0));
    // And they are what the lab is kept with.
    app.rpc("labs.stop", json!({ "id": ring })).await.unwrap();
    let stopped = app.rpc("labs.get", json!({ "id": ring })).await.unwrap();
    assert_eq!(place(&stopped), (4321.0, 1234.0));
    assert_eq!(stopped["snapshot"]["notes"][0]["text"], "The core");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_ends_although_somebody_goes_on_drawing() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let start = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut drawn = 0;
    while !start.is_finished() {
        assert!(Instant::now() < deadline, "the start never ended");
        drawn += 1;
        // Refused once the lab runs and answers for itself, and not before.
        app.rpc(
            "labs.node.add",
            json!({"lab_id": ring, "model": "pc", "x": 1.0, "y": 1.0, "name": format!("PC{drawn}")}),
        )
        .await
        .expect("a device is added while the lab is being started");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let err = start.await.unwrap().result.expect_err("it gives up");
    assert_eq!(err.code, "conflict", "{err:?}");
    assert!(err.message.contains("start it again"), "{err:?}");

    // Nothing that was drawn is lost, and the place it held is free again.
    let view = app
        .rpc("labs.start", json!({ "id": ring }))
        .await
        .expect("it starts once nobody draws");
    assert_eq!(
        view["snapshot"]["nodes"].as_array().unwrap().len(),
        RING + drawn
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_start_gives_up_when_the_application_closes() {
    let app = app();
    fast_ticks(&app).await;
    let ring = id_of(&import_ring(&app, "Ring", RING).await);
    let start = ask(&app, "labs.start", json!({ "id": ring }));
    std::thread::sleep(HEAD_START);
    app.shutdown();
    let answer = start.await.unwrap().result;
    let err = answer.expect_err("nothing starts while it closes");
    assert_eq!(err.code, "unavailable", "{err:?}");
    let view = app.rpc("labs.get", json!({ "id": ring })).await.unwrap();
    assert_eq!(view["running"], false);
}
