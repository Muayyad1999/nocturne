//! A lab for the integration tests: the core, this feature, and stubs for the
//! features it reads through RPC when they happen to be installed.
//!
//! The stubs are deliberately minimal — they answer in the shape the real
//! features' specifications fix, and record what they were called with — so
//! that these tests prove the wire contract without depending on another
//! feature crate.

#![allow(dead_code)] // each test binary uses a different part of this.

use std::collections::BTreeMap;
use std::sync::Arc;

use nocturne_app::store::Store;
use nocturne_app::testing::{self, Lab};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppBuilder, AppConfig, AppError, AppResult};
use nocturne_drivers::model::Kind;
use parking_lot::Mutex;
use serde_json::{Value, json};

/// What the stubbed features were asked to do.
#[derive(Default)]
pub struct Recorder {
    pub changes: Mutex<Vec<Value>>,
    pub alerts: Mutex<Vec<Value>>,
    pub topology: Mutex<Vec<Value>>,
}

/// The alerts of the monitoring feature, by the rules its specification
/// fixes: one open alert for a key, a raise of an open one is a sighting, a
/// raise after it was resolved is a new alert, and a list that is paged by
/// the number of rows received.
#[derive(Default)]
pub struct Board {
    pub rows: Mutex<Vec<Value>>,
    /// The methods that answer with an error for now.
    pub refuses: Mutex<Vec<&'static str>>,
    /// Alerts that somebody resolves right after the next page was read.
    pub resolved_while_read: Mutex<Vec<String>>,
}

impl Board {
    /// An alert somebody else, or an earlier version, raised.
    pub fn put(&self, rule: &str, rule_id: Option<&str>, key: &str) {
        self.rows.lock().push(json!({
            "rule_name": rule, "rule_id": rule_id, "dedup_key": key,
            "severity": "high", "state": "firing", "detail": "",
        }));
    }

    /// The titles — or the keys, for want of one — of what is open.
    pub fn open(&self) -> Vec<String> {
        let of = |row: &Value| {
            let named = row["title"].as_str().or(row["dedup_key"].as_str());
            named.unwrap_or_default().to_string()
        };
        let rows = self.rows.lock();
        rows.iter().filter(|row| is_open(row)).map(of).collect()
    }

    /// The last thing said about the alerts with this key that are closed.
    pub fn ended(&self, key: &str) -> Vec<String> {
        self.rows
            .lock()
            .iter()
            .filter(|row| !is_open(row) && row["dedup_key"] == key)
            .map(|row| row["detail"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// A person resolves every open alert by hand.
    pub fn resolve_by_hand(&self) {
        for row in self.rows.lock().iter_mut().filter(|row| is_open(row)) {
            row["state"] = json!("resolved");
            row["detail"] = json!("by hand");
        }
    }

    fn answers(&self, method: &str) -> AppResult<()> {
        if self.refuses.lock().contains(&method) {
            return Err(AppError::internal(format!(
                "`{method}` does not work today"
            )));
        }
        Ok(())
    }
}

fn is_open(row: &Value) -> bool {
    row["state"] != "resolved"
}

/// What a stubbed method answers, by its name: the features a test wants and
/// that need no more than one answer.
#[derive(Default)]
pub struct Answers(pub Mutex<BTreeMap<&'static str, Value>>);

/// Register `method` with a stub that answers what was put into [`Answers`],
/// and an error before anything was.
pub fn stub(builder: &mut AppBuilder, method: &'static str) {
    builder
        .router
        .add(method, move |app: App, _: Value| async move {
            let answers = app.state::<Answers>();
            let answer = answers.0.lock().get(method).cloned();
            answer.ok_or_else(|| AppError::internal(format!("`{method}` has no answer")))
        });
}

pub fn answer(app: &App, method: &'static str, answer: Value) {
    app.state::<Answers>().0.lock().insert(method, answer);
}

/// Which other features exist in a given test.
#[derive(Clone, Copy, Default)]
pub struct With {
    pub changes: bool,
    pub alerts: bool,
    pub topology: bool,
}

impl With {
    pub fn all() -> With {
        With {
            changes: true,
            alerts: true,
            topology: true,
        }
    }
}

/// The topology graph the stub serves, if any.
#[derive(Default)]
pub struct Graph(pub Mutex<Value>);

/// The core, this feature and the stubs, with nothing in the inventory yet.
pub fn builder(with: With) -> AppBuilder {
    builder_at(AppConfig::in_memory(), with)
}

/// The same with its data in a directory, for an application that is closed
/// and started again.
pub fn builder_at(config: AppConfig, with: With) -> AppBuilder {
    let mut builder = AppBuilder::new(config).expect("the application's data opens");
    nocturne_app::init(&mut builder);
    nocturne_insights::init(&mut builder);
    builder.state(Recorder::default());
    builder.state(Board::default());
    builder.state(Answers::default());
    builder.state(Graph(Mutex::new(json!({"nodes": [], "links": []}))));
    if with.changes {
        builder
            .router
            .add("changes.create", |app: App, params: Value| async move {
                app.state::<Recorder>().changes.lock().push(params);
                Ok(json!({"id": "chg-1", "state": "draft"}))
            });
        builder
            .router
            .add("changes.list", |_: App, _: Value| async move {
                Ok(Value::Array(Vec::new()))
            });
    }
    if with.alerts {
        monitor(&mut builder);
    }
    if with.topology {
        builder
            .router
            .add("topology.get", |app: App, params: Value| async move {
                app.state::<Recorder>().topology.lock().push(params);
                Ok(app.state::<Graph>().0.lock().clone())
            });
    }
    // `config.latest` is only ever probed for its presence: the stored
    // versions themselves are read from the core store.
    builder
        .router
        .add("config.latest", |_: App, _: Value| async move {
            Ok(Value::Null)
        });
    builder
}

fn monitor(builder: &mut AppBuilder) {
    builder
        .router
        .add("alerts.raise", |app: App, params: Value| async move {
            let board = app.state::<Board>();
            board.answers("alerts.raise")?;
            app.state::<Recorder>().alerts.lock().push(params.clone());
            let mut rows = board.rows.lock();
            let key = &params["dedup_key"];
            if !rows
                .iter()
                .any(|row| is_open(row) && row["dedup_key"] == *key)
            {
                let mut row = params.clone();
                row["rule_name"] = params["rule"].clone();
                row["rule_id"] = Value::Null;
                row["state"] = json!("firing");
                rows.push(row);
            }
            Ok(json!({"dedup_key": key, "state": "firing"}))
        });
    builder
        .router
        .add("alerts.clear", |app: App, params: Value| async move {
            let board = app.state::<Board>();
            board.answers("alerts.clear")?;
            let mut rows = board.rows.lock();
            let open = rows
                .iter_mut()
                .find(|row| is_open(row) && row["dedup_key"] == params["dedup_key"]);
            let cleared = open.is_some();
            if let Some(row) = open {
                row["state"] = json!("resolved");
                row["detail"] = params["note"].clone();
            }
            Ok(json!({"cleared": cleared}))
        });
    builder
        .router
        .add("alerts.list", |app: App, params: Value| async move {
            let board = app.state::<Board>();
            board.answers("alerts.list")?;
            assert_eq!(params["state"], "open", "the others are over");
            let from: usize = params["cursor"]
                .as_str()
                .map_or(0, |cursor| cursor.parse().expect("the rows received"));
            let limit = params["limit"].as_u64().unwrap_or(100) as usize;
            let mut rows = board.rows.lock();
            let page: Vec<Value> = rows
                .iter()
                .filter(|row| is_open(row))
                .skip(from)
                .take(limit)
                .cloned()
                .collect();
            let resolved = std::mem::take(&mut *board.resolved_while_read.lock());
            for row in rows.iter_mut() {
                if row["dedup_key"]
                    .as_str()
                    .is_some_and(|key| resolved.iter().any(|one| one == key))
                {
                    row["state"] = json!("resolved");
                }
            }
            Ok(Value::Array(page))
        });
}

pub async fn lab(names: &[&str], with: With) -> Lab {
    testing::lab(builder(with), names).await
}

/// Store collected rows for a device, as a collector would.
pub fn collected(app: &App, device_id: &str, kind: Kind, rows: Vec<Value>) {
    nocturne_app::collect::store(app, device_id, kind, rows, "cli").expect("collected rows stored");
}

/// Every device is read once more, and answers what it answered last time.
pub async fn read_again(app: &App) {
    // A reading is later than another by its time, to the millisecond.
    let now = now_ms();
    while now_ms() <= now {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    for kind in Kind::ALL {
        let all = nocturne_app::collect::latest_all(app, kind).expect("what was collected");
        for read in all {
            collected(app, &read.device_id, kind, read.rows);
        }
    }
}

/// Store a configuration snapshot, as the configuration feature would.
pub fn config(store: &Arc<Store>, device_id: &str, kind: &str, text: &str) {
    store
        .config_insert(device_id, kind, text, "scheduled", "")
        .expect("configuration stored");
}

/// Run a scan and wait for its job to finish, returning the job's result.
pub async fn scan(app: &App, params: Value) -> Value {
    let started = app
        .rpc("insights.scan", params)
        .await
        .expect("scan started");
    let job = nocturne_app::jobs::wait(app, started["job_id"].as_str().expect("job id"))
        .await
        .expect("the scan job finishes");
    assert_eq!(
        job.state,
        nocturne_app::jobs::JobState::Succeeded,
        "{:?}",
        job.error
    );
    job.result.expect("a scan result")
}

/// The open insights of a check, by subject.
pub async fn open_subjects(app: &App, check: &str) -> Vec<String> {
    let listed = app
        .rpc("insights.list", json!({"check": check, "limit": 500}))
        .await
        .expect("list");
    let mut subjects: Vec<String> = listed["insights"]
        .as_array()
        .expect("insights")
        .iter()
        .map(|insight| {
            format!(
                "{}:{}",
                insight["device"].as_str().unwrap_or_default(),
                insight["subject"].as_str().unwrap_or_default()
            )
        })
        .collect();
    subjects.sort();
    subjects
}

/// Every open insight as `(check, device, subject)`.
pub async fn all_open(app: &App) -> Vec<(String, String, String)> {
    let listed = app
        .rpc("insights.list", json!({"limit": 500}))
        .await
        .expect("list");
    let mut rows: Vec<(String, String, String)> = listed["insights"]
        .as_array()
        .expect("insights")
        .iter()
        .map(|insight| {
            (
                insight["check"].as_str().unwrap_or_default().to_string(),
                insight["device"].as_str().unwrap_or_default().to_string(),
                insight["subject"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// A well-kept configuration, so that the only thing wrong with these two
/// switches is the one fault each test is about.
pub fn tidy(hostname: &str) -> String {
    format!(
        "hostname {hostname}\n\
         no ip http server\n\
         ntp server 192.0.2.1\n\
         logging host 10.0.0.9\n\
         snmp-server community n0t-a-gu3ss RO 10\n\
         enable secret 9 $9$abcdefghij$klmnopqrstuvwxyz\n\
         line vty 0 4\n transport input ssh\n access-class 10 in\n"
    )
}

/// Two switches with a duplex mismatch between them and nothing else wrong.
pub async fn mismatched(with: With) -> Lab {
    let lab = lab(&["SW1", "SW2"], with).await;
    mismatch(&lab);
    lab
}

/// What [`mismatched`] is made of, for an application that is there.
pub fn mismatch(lab: &Lab) {
    let (app, one, two) = (&lab.app, lab.id("SW1"), lab.id("SW2"));
    config(app.store(), &one, "running", &tidy("SW1"));
    config(app.store(), &two, "running", &tidy("SW2"));
    duplex(app, &one, "half");
    collected(
        app,
        &one,
        Kind::Neighbors,
        vec![json!({
            "local_interface": "GigabitEthernet0/1", "device": "SW2",
            "remote_interface": "GigabitEthernet0/2", "protocol": "cdp"
        })],
    );
    collected(
        app,
        &two,
        Kind::Interfaces,
        vec![json!({
            "name": "GigabitEthernet0/2", "admin_up": true, "oper_up": true,
            "speed_bps": 100_000_000u64, "duplex": "a-full"
        })],
    );
    collected(
        app,
        &two,
        Kind::Neighbors,
        vec![json!({
            "local_interface": "GigabitEthernet0/2", "device": "SW1",
            "remote_interface": "GigabitEthernet0/1", "protocol": "cdp"
        })],
    );
    // Where the topology feature is present it is authoritative, so the stub
    // has to know about the cable too.
    if app.methods().contains(&"topology.get") {
        *app.state::<Graph>().0.lock() = json!({
            "nodes": [
                {"id": "n1", "device_id": one, "name": "SW1"},
                {"id": "n2", "device_id": two, "name": "SW2"},
            ],
            "links": [{
                "a": {"node": "n1", "interface": "GigabitEthernet0/1"},
                "b": {"node": "n2", "interface": "GigabitEthernet0/2"},
                "kind": "lldp", "confidence": "confirmed"
            }]
        });
    }
}

/// How SW1 of [`mismatched`] has its end of the cable: `a-full` repairs it.
pub fn duplex(app: &App, device_id: &str, duplex: &str) {
    collected(
        app,
        device_id,
        Kind::Interfaces,
        vec![json!({
            "name": "GigabitEthernet0/1", "admin_up": true, "oper_up": true,
            "speed_bps": 100_000_000u64, "duplex": duplex
        })],
    );
}
