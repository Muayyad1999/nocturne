//! What the tests of the alerts' signs share: the real engine, asked through
//! its one door as the page asks it, and a window that writes down what is
//! done to it.
//!
//! The payloads and the channel list are the engine's own on purpose. The
//! shell and the monitor were once each right about a payload the other
//! never sent.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nocturne_suite::{App, AppBuilder, AppConfig};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tauri::UserAttentionType;

use crate::attention::{Attention, Taskbar};
use crate::notify::{Notification, Window, watch};

/// The channel every installation starts with.
pub const BUILTIN: &str = "builtin.screens";

/// A window: the real focus and attention, and everything it was asked for.
#[derive(Default)]
pub struct FakeWindow {
    attention: Attention,
    shown: Mutex<Vec<Notification>>,
    asked: Mutex<Vec<Option<UserAttentionType>>>,
}

impl Taskbar for FakeWindow {
    fn has_a_button(&self) -> bool {
        true
    }

    fn request_user_attention(&self, wanted: Option<UserAttentionType>) {
        self.asked.lock().push(wanted);
    }
}

impl Window for Arc<FakeWindow> {
    fn focused(&self) -> bool {
        self.attention.focused()
    }

    fn show(&self, notification: Notification) {
        self.shown.lock().push(notification);
    }

    fn ask_for_attention(&self, wanted: UserAttentionType, heard: Instant) {
        self.attention.ask(&**self, wanted, heard);
    }
}

impl FakeWindow {
    /// The person comes to the window, or goes elsewhere.
    pub fn focus(&self, focused: bool) {
        self.attention.focus_changed(self, focused);
    }

    /// The number of alerts that need attention was read.
    pub fn count(&self, firing: u64, read_at: Instant) {
        self.attention.count(self, firing, read_at);
    }

    /// The notifications shown since the last call, as (title, body).
    pub fn shown(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.shown.lock())
            .into_iter()
            .map(|notification| (notification.title, notification.body))
            .collect()
    }

    /// What the window system was asked since the last call.
    pub fn asked(&self) -> Vec<Option<UserAttentionType>> {
        std::mem::take(&mut *self.asked.lock())
    }
}

/// The engine, and a window that hears of its alerts. For tests on paused
/// time, where `settle` is exact.
pub struct Desktop {
    pub app: App,
    pub window: Arc<FakeWindow>,
}

impl Desktop {
    /// Everything started, and the first list of channels read.
    pub async fn start() -> Desktop {
        let desktop = Desktop {
            app: nocturne_suite::start(AppConfig::in_memory()).expect("the engine starts"),
            window: Arc::default(),
        };
        tokio::spawn(watch(
            &desktop.app,
            "Nocturne".to_string(),
            desktop.window.clone(),
        ));
        settle().await;
        desktop
    }

    pub async fn rpc(&self, method: &str, params: Value) -> Value {
        rpc(&self.app, method, params).await
    }

    /// Raise an alert under a key of its own, and let the shell hear of it.
    /// `more` is merged into the parameters.
    pub async fn raise(&self, severity: &str, more: Value) -> Value {
        let alert = raise(&self.app, severity, more).await;
        settle().await;
        alert
    }

    /// Change the built-in channel, and let the shell hear of it.
    pub async fn builtin(&self, change: Value) {
        save_builtin(&self.app, change).await;
        settle().await;
    }

    /// The notifications shown since the last call, as (title, body).
    pub fn shown(&self) -> Vec<(String, String)> {
        self.window.shown()
    }
}

/// The core with no feature in it: a build that has no alerts to speak of.
pub fn without_monitoring() -> App {
    let mut builder = AppBuilder::new(AppConfig::in_memory()).expect("an engine to build");
    nocturne_app::init(&mut builder);
    builder.build()
}

/// More events at once than the engine keeps for a reader that is behind: for
/// the shell, whatever was published before them is missed.
pub fn flood(app: &App) {
    for _ in 0..2_000 {
        app.publish("logs.received", &json!({}));
    }
}

/// On paused time, a sleep ends once nothing else can run: when this returns,
/// everything published before it has been dealt with.
pub async fn settle() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

/// A method, as the page calls it.
pub async fn rpc(app: &App, method: &str, params: Value) -> Value {
    app.rpc(method, params)
        .await
        .unwrap_or_else(|err| panic!("{method}: {} ({})", err.message, err.code))
}

/// `into` with everything in `more` put over it.
fn merge(mut into: Value, more: Value) -> Value {
    for (key, value) in more.as_object().expect("parameters are an object") {
        into[key] = value.clone();
    }
    into
}

/// Raise an alert the way another feature does, under a key of its own
/// unless `more` names one.
pub async fn raise(app: &App, severity: &str, more: Value) -> Value {
    static KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let key = KEY.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let params = json!({
        "severity": severity,
        "rule": "Device down",
        "title": "CORE-SW1 is not answering",
        "dedup_key": format!("test.{key}"),
    });
    rpc(app, "alerts.raise", merge(params, more)).await
}

/// Save the built-in channel with `change` over what is asked.
pub async fn save_builtin(app: &App, change: Value) {
    let params = json!({"id": BUILTIN, "name": "Nocturne screens", "kind": "screen"});
    rpc(app, "notify.channels.save", merge(params, change)).await;
}

/// A screen channel of its own; its id.
pub async fn add_channel(app: &App, name: &str, more: Value) -> String {
    let params = json!({"name": name, "kind": "screen"});
    let saved = rpc(app, "notify.channels.save", merge(params, more)).await;
    saved["id"]
        .as_str()
        .expect("a channel has an id")
        .to_string()
}

/// (title, body), as `shown` answers them.
pub fn words(title: &str, body: &str) -> (String, String) {
    (title.to_string(), body.to_string())
}
