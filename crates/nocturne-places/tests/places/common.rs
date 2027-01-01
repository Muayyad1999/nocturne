//! An application with nothing in it but the core and places.

use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use nocturne_app::{App, AppBuilder, AppConfig, AppError, AppResult, Event};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

pub struct World {
    pub app: App,
}

fn with_places(mut builder: AppBuilder) -> App {
    nocturne_places::init(&mut builder);
    builder.build()
}

impl World {
    pub fn new() -> World {
        World {
            app: with_places(nocturne_app::testing::builder()),
        }
    }

    /// With something else in it that answers to other features' names.
    pub fn with(more: impl FnOnce(&mut AppBuilder)) -> World {
        let mut builder = nocturne_app::testing::builder();
        more(&mut builder);
        World {
            app: with_places(builder),
        }
    }

    /// On a disk, so it can be started again.
    pub async fn at(dir: &Path) -> World {
        // The one before lets go of the directory when its last task is done.
        let mut tries = 0;
        let mut builder = loop {
            match AppBuilder::new(AppConfig::at(dir)) {
                Ok(builder) => break builder,
                Err(err) if tries == 400 => panic!("{err}"),
                Err(_) => tokio::time::sleep(Duration::from_millis(25)).await,
            }
            tries += 1;
        };
        nocturne_app::init(&mut builder);
        World {
            app: with_places(builder),
        }
    }

    /// Stop it, and start it again on the same disk.
    pub async fn restarted(self, dir: &Path) -> World {
        self.app.shutdown();
        drop(self);
        World::at(dir).await
    }

    pub async fn rpc(&self, method: &str, params: Value) -> AppResult<Value> {
        self.app.rpc(method, params).await
    }

    #[track_caller]
    pub fn ask(&self, method: &str, params: Value) -> impl Future<Output = Value> {
        let at = std::panic::Location::caller();
        let (app, method) = (self.app.clone(), method.to_owned());
        async move {
            app.rpc(&method, params.clone())
                .await
                .unwrap_or_else(|err| {
                    panic!("{at}: {method} {params}\n  -> {err} {:?}", err.details)
                })
        }
    }

    #[track_caller]
    pub fn refused(&self, method: &str, params: Value) -> impl Future<Output = AppError> {
        let at = std::panic::Location::caller();
        let (app, method) = (self.app.clone(), method.to_owned());
        async move {
            match app.rpc(&method, params.clone()).await {
                Ok(answer) => panic!("{at}: {method} {params} is done: {answer}"),
                Err(err) => err,
            }
        }
    }

    /// Write a list as one step.
    #[track_caller]
    pub fn write(&self, ops: Value) -> impl Future<Output = Value> {
        self.ask("places.apply", json!({ "ops": ops }))
    }

    /// What a list would do.
    #[track_caller]
    pub fn preview(&self, ops: Value) -> impl Future<Output = Value> {
        self.ask("places.apply", json!({ "ops": ops, "dry_run": true }))
    }

    /// Write one record; its `ref`.
    #[track_caller]
    pub fn one(&self, op: Value) -> impl Future<Output = String> {
        let written = self.write(json!([op]));
        async move { text(&written.await["ops"][0]["ref"]) }
    }

    /// A building with a closet and a rack in it, and another building.
    pub async fn campus(&self) {
        self.write(json!([
            {"op": "place.save", "tmp": "b", "name": "Building B", "kind": "building"},
            {"op": "place.save", "tmp": "c", "name": "Closet 2A", "kind": "closet", "parent": "tmp:b"},
            {"op": "place.save", "name": "Rack 1", "kind": "rack", "parent": "tmp:c"},
            {"op": "place.save", "name": "Building C", "kind": "building"},
        ]))
        .await;
    }

    /// A device of the inventory that nobody logs in to; its id.
    pub async fn device(&self, name: &str) -> String {
        self.device_with(json!({ "name": name })).await
    }

    pub async fn device_with(&self, mut input: Value) -> String {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        if input.get("transport").is_none() {
            input["transport"] = json!("none");
        }
        if input.get("address").is_none() {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            input["address"] = json!(format!("10.{}.{}.{}", n >> 16, (n >> 8) & 255, n & 255));
        }
        text(&self.ask("devices.create", input).await["id"])
    }

    /// What a device's own Site says.
    pub async fn site(&self, id: &str) -> String {
        text(&self.ask("devices.get", json!({ "id": id })).await["site"])
    }

    pub async fn get(&self, of: &str) -> Value {
        self.ask("places.get", json!({ "ref": of })).await
    }

    /// The names of the way down to something: "Building B / Closet 2A".
    pub async fn path(&self, of: &str) -> String {
        let page = self.get(of).await;
        names(&page["path"]).join(" / ")
    }

    pub async fn history(&self, params: Value) -> Vec<Value> {
        rows(&self.ask("places.history", params).await)
    }

    pub async fn titles(&self, params: Value) -> Vec<String> {
        self.history(params)
            .await
            .iter()
            .map(|row| text(&row["title"]))
            .collect()
    }
}

pub fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => panic!("{other} is no text"),
    }
}

pub fn rows(answer: &Value) -> Vec<Value> {
    answer["rows"].as_array().expect("rows").clone()
}

pub fn names(rows: &Value) -> Vec<String> {
    rows.as_array()
        .expect("a list")
        .iter()
        .map(|row| text(&row["name"]))
        .collect()
}

/// The problems of one operation: level, code and sentence.
pub fn problems(answer: &Value, i: usize) -> Vec<(String, String, String)> {
    let empty = Vec::new();
    answer["ops"][i]["problems"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .map(|one| (text(&one["level"]), text(&one["code"]), text(&one["text"])))
        .collect()
}

/// The next event of this topic. Everything else that comes first is passed
/// over.
pub async fn next(events: &mut Receiver<Event>, topic: &str) -> Value {
    let wait = async {
        loop {
            match events.recv().await {
                Ok(event) if event.topic == topic => return event.payload,
                Ok(_) => {}
                Err(err) => panic!("no event {topic}: {err}"),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .unwrap_or_else(|_| panic!("no event {topic} came"))
}

/// Wait until something is so that happens by itself.
pub async fn until<F: Future<Output = bool>>(what: &str, mut is_so: impl FnMut() -> F) {
    for _ in 0..400 {
        if is_so().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("it never came to be: {what}");
}
