#![allow(dead_code)] // each test binary uses a different part of this module

//! Shared test scaffolding: an in-memory app with the core and this feature.

use std::time::{Duration, Instant};

use nocturne_app::{App, AppBuilder, AppConfig};
use serde_json::{Value, json};

/// A builder with the core modules and the lab feature registered.
pub fn builder() -> AppBuilder {
    let mut builder = nocturne_app::testing::builder();
    nocturne_lab::init(&mut builder);
    builder
}

/// An app whose labs live in `dir`, so it can be restarted.
pub fn builder_at(dir: &std::path::Path) -> AppBuilder {
    let mut builder = AppBuilder::new(AppConfig::at(dir)).expect("an app on disk");
    nocturne_app::init(&mut builder);
    nocturne_lab::init(&mut builder);
    builder
}

pub fn app() -> App {
    builder().build()
}

/// Make the ticker quick so tests do not wait on real time.
pub async fn fast_ticks(app: &App) {
    app.rpc(
        "settings.set",
        json!({"section": "labs", "value": {"tick_ms": 10, "autosave_ms": 50}}),
    )
    .await
    .expect("settings");
}

/// Create a lab from an example and start it.
pub async fn start_example(app: &App, example: &str, name: &str) -> Value {
    let lab = app
        .rpc("labs.create", json!({"name": name, "example": example}))
        .await
        .expect("the lab is created");
    let id = lab["id"].as_str().expect("an id").to_string();
    app.rpc("labs.start", json!({ "id": id }))
        .await
        .expect("the lab starts")
}

/// Wait until `check` is happy, or fail after `within`.
pub async fn until<F>(within: Duration, what: &str, mut check: F)
where
    F: FnMut() -> bool,
{
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

/// The same, for a check that needs the app.
pub async fn until_rpc(
    app: &App,
    within: Duration,
    what: &str,
    method: &str,
    params: Value,
    mut ok: impl FnMut(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + within;
    loop {
        let value = app.rpc(method, params.clone()).await.unwrap_or(Value::Null);
        if ok(&value) {
            return value;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for {what}: {value}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A ring of `routers` routers running OSPF, the shape the bug hunt measured:
/// every router's start or reset makes the whole ring reconverge, so the
/// time a start or a reset takes grows quickly with the number of routers
/// (a second or two for 60 in a test build; for 200 with the simulator
/// optimised, 12 to 20 seconds on a busy four-core machine).
pub fn ring_spec(name: &str, routers: usize) -> Value {
    // The /30 of link `k`, end 1 or 2.
    let address = |k: usize, end: usize| {
        let base = k * 4;
        format!(
            "10.{}.{}.{}",
            (base >> 16) & 255,
            (base >> 8) & 255,
            (base & 255) + end
        )
    };
    let nodes: Vec<Value> = (0..routers)
        .map(|i| {
            let left = (i + routers - 1) % routers;
            let config = format!(
                "hostname R{i}\n\
                 interface Loopback0\n ip address 10.250.{}.{} 255.255.255.255\n\
                 interface GigabitEthernet0/0\n ip address {} 255.255.255.252\n no shutdown\n\
                 interface GigabitEthernet0/1\n ip address {} 255.255.255.252\n no shutdown\n\
                 router ospf 1\n network 10.0.0.0 0.255.255.255 area 0\n",
                i >> 8,
                i & 255,
                address(i, 1),
                address(left, 2)
            );
            json!({"name": format!("R{i}"), "model": "router",
                   "x": (i % 30) as f64 * 60.0, "y": (i / 30) as f64 * 60.0,
                   "powered": true, "startup_config": config})
        })
        .collect();
    let links: Vec<Value> = (0..routers)
        .map(|i| {
            json!({"a": {"node": format!("R{i}"), "interface": "GigabitEthernet0/0"},
                   "b": {"node": format!("R{}", (i + 1) % routers), "interface": "GigabitEthernet0/1"}})
        })
        .collect();
    json!({"name": name, "nodes": nodes, "links": links, "seed": 7})
}

/// Import a ring of `routers` routers (stopped); its view.
pub async fn import_ring(app: &App, name: &str, routers: usize) -> Value {
    app.rpc("labs.import", json!({"spec": ring_spec(name, routers)}))
        .await
        .expect("the ring is imported")
}

/// Why the simulated-host profile did not load, if it did not.
pub async fn profile_problems(app: &App) -> Value {
    app.rpc(
        "profiles.validate",
        json!({"yaml": nocturne_lab::host_profile_yaml()}),
    )
    .await
    .unwrap_or(Value::Null)
}

/// A builder with a stand-in for the configuration backups, which live in
/// another feature: `config.backup` is a job that reads each device's running
/// configuration and keeps it, and names those it could not read.
pub fn builder_with_backups() -> AppBuilder {
    use nocturne_app::connect::{self, CliOptions};
    use nocturne_app::jobs::{self, JobSpec};

    #[derive(serde::Deserialize)]
    struct Params {
        device_ids: Vec<String>,
    }

    async fn back_up(app: &App, id: &str) -> nocturne_app::AppResult<()> {
        let mut cli = connect::cli(app, id, CliOptions::default()).await?;
        let read = cli.read("show running-config").await;
        cli.close().await;
        let read = read?;
        // The two lines in front of it are no configuration.
        let text: Vec<&str> = read.output.lines().collect();
        let begin = text.iter().position(|line| line.starts_with('!'));
        let text = text[begin.unwrap_or(0)..].join("\n");
        app.store()
            .config_insert(id, "running", &text, "manual", "")?;
        Ok(())
    }

    let mut builder = builder();
    builder
        .router
        .add("config.backup", |app: App, params: Params| async move {
            let spec = JobSpec::new("config.backup", "Back up").devices(&params.device_ids);
            let job = jobs::start(&app, spec, move |ctx| async move {
                let mut failed = Vec::new();
                for id in &params.device_ids {
                    if let Err(err) = back_up(ctx.app(), id).await {
                        failed.push(json!({"device_id": id, "error": err.message}));
                    }
                }
                Ok(json!({"failed": failed, "skipped": []}))
            });
            Ok(jobs::started(&job))
        });
    builder
}
