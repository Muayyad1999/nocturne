//! One notification of the system for a locked vault nobody can see.
//!
//! A vault with a master password is locked after every start, and the
//! question for the password is in the window. Kept in the tray, or started
//! minimised, Nocturne has no window on the screen: it looks as if it were
//! at work, while devices are not logged in to and nobody is notified of
//! anything. So the system says it, once for each time the vault is locked,
//! and a click brings the window forward with the question in it
//! (`docs/dev/spec-way-back-in.md`).
//!
//! What counts is not whether the window is in front, as it is for alerts
//! (`notify.rs`): a question that merely lies behind another window has been
//! put on the screen, and most of the time somebody has just answered it
//! with "Carry on without it".

use std::future::Future;
use std::time::Duration;

use nocturne_suite::App;
use serde_json::{Value, json};
use tauri::Manager;
use tauri_plugin_notification::{ActiveNotification, NotificationExt};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::MissedTickBehavior;

use crate::events::Payload;
use crate::notify::Notification;

/// How often the window is looked for while there is something to say.
/// Nothing tells the shell that a window was minimised.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How many looks in a row must find no window. One that is just being
/// opened, or was put away for a moment, is no reason to call anybody.
const LOOKS: u32 = 3;

/// What the notification carries, so that a click on it is told from a click
/// on an alert's.
const MARK: &str = "asks_for_the_master_password";

/// The topic on which the shell has the interface ask for the master
/// password, whatever was answered to it before.
pub const ASK: &str = "shell.ask_for_password";

/// The main window, and the system it is shown in. A trait, as in
/// `events.rs`, so that what is decided here can be tested without either.
pub trait Screen: Send + Sync + 'static {
    /// Whether the window is on the screen: neither hidden in the tray nor
    /// minimised. `None` while there is no window yet.
    fn window_is_shown(&self) -> Option<bool>;
    /// Have the system show a notification.
    fn show(&self, notification: Notification);
}

impl Screen for tauri::AppHandle {
    fn window_is_shown(&self) -> Option<bool> {
        let window = self.get_webview_window(crate::MAIN_WINDOW)?;
        // What the window system does not answer is taken as "it is there":
        // the question is in it, and a false call for help is the worse one.
        Some(window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false))
    }

    fn show(&self, notification: Notification) {
        let shown = self
            .notification()
            .builder()
            .title(notification.title)
            .body(notification.body)
            .extra(MARK, true)
            .show();
        if let Err(err) = shown {
            tracing::warn!(%err, "the notification that the vault is locked could not be shown");
        }
    }
}

/// Whether the notification that was clicked is the one about the vault.
pub fn is_about_the_vault(clicked: Option<&ActiveNotification>) -> bool {
    clicked.is_some_and(|notification| notification.extra().get(MARK) == Some(&Value::Bool(true)))
}

/// What the interface is told when it was.
pub fn ask() -> Payload {
    Payload {
        topic: ASK.to_string(),
        payload: json!({}),
        at: nocturne_app::util::now_ms(),
    }
}

fn words(product: &str) -> Notification {
    Notification {
        title: format!("The vault of {product} is locked"),
        body: "Nothing that needs a stored password runs until the master password is entered. \
               Open the window to enter it."
            .to_string(),
    }
}

/// When the vault was locked, while it is. Asked the way any client asks,
/// through the one door.
async fn locked_since(app: &App) -> Option<i64> {
    match crate::rpc::call(app, "vault.state", Some(json!({}))).await {
        Ok(vault) if vault["state"] == "locked" => vault["since"].as_i64(),
        Ok(_) => None,
        Err(err) => {
            tracing::warn!(
                code = err.code,
                message = %err.message,
                "the state of the vault could not be read"
            );
            None
        }
    }
}

/// Follow the vault until the engine stops, and say that it is locked when
/// no window is there to ask for the password.
///
/// Subscribed when this is called, not when the future first runs, so that
/// nothing published in between is missed.
pub fn watch(
    app: &App,
    product: String,
    screen: impl Screen,
) -> impl Future<Output = ()> + Send + 'static {
    let app = app.clone();
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    async move {
        let mut locked = locked_since(&app).await;
        // The locking that was said, by its moment.
        let mut said = None;
        let mut away = 0;
        let mut looks = tokio::time::interval(LOOK_EVERY);
        looks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                received = events.recv() => match received {
                    Ok(event) if event.topic != "vault.changed" => {}
                    // Whatever was missed, the vault is what it is now.
                    Ok(_) | Err(RecvError::Lagged(_)) => {
                        locked = locked_since(&app).await;
                        away = 0;
                    }
                    Err(RecvError::Closed) => return,
                },
                _ = looks.tick(), if locked.is_some() && locked != said => {
                    away = if screen.window_is_shown() == Some(false) { away + 1 } else { 0 };
                    if away >= LOOKS {
                        tracing::info!("the vault is locked and no window is on the screen: said in a notification");
                        screen.show(words(&product));
                        said = locked;
                        away = 0;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nocturne_suite::AppConfig;
    use parking_lot::Mutex;
    use std::sync::Arc;

    const MASTER: &str = "correct horse battery";

    /// A window that is where the test puts it, and what the system showed.
    struct Desk {
        window: Mutex<Option<bool>>,
        said: Mutex<Vec<Notification>>,
    }

    impl Screen for Arc<Desk> {
        fn window_is_shown(&self) -> Option<bool> {
            *self.window.lock()
        }

        fn show(&self, notification: Notification) {
            self.said.lock().push(notification);
        }
    }

    impl Desk {
        fn put(&self, shown: bool) {
            *self.window.lock() = Some(shown);
        }

        /// How often the system said something, after this much time.
        async fn said_after(&self, seconds: u64) -> usize {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            self.said.lock().len()
        }
    }

    /// An engine whose vault has a master password and is locked, as after
    /// every start, and the shell watching it.
    async fn locked_engine(window: Option<bool>) -> (App, Arc<Desk>) {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        rpc(&app, "vault.set_password", json!({ "new": MASTER })).await;
        rpc(&app, "vault.lock", json!({})).await;
        let desk = Arc::new(Desk {
            window: Mutex::new(window),
            said: Mutex::default(),
        });
        tokio::spawn(watch(&app, "Nocturne".to_string(), desk.clone()));
        (app, desk)
    }

    async fn rpc(app: &App, method: &str, params: Value) -> Value {
        app.rpc(method, params).await.expect(method)
    }

    #[tokio::test(start_paused = true)]
    async fn a_locked_vault_is_said_by_the_system_once_when_no_window_is_on_the_screen() {
        let (app, desk) = locked_engine(Some(true)).await;
        assert_eq!(desk.said_after(120).await, 0, "the window asks for itself");

        desk.put(false);
        assert_eq!(desk.said_after(10).await, 1);
        let said = desk.said.lock()[0].clone();
        assert_eq!(said.title, "The vault of Nocturne is locked");
        assert!(said.body.contains("master password"), "{}", said.body);
        assert_eq!(desk.said_after(3_600).await, 1, "once, not every hour");
        // Looked at and put away again: that is no news either.
        desk.put(true);
        assert_eq!(desk.said_after(60).await, 1);
        desk.put(false);
        assert_eq!(desk.said_after(60).await, 1);

        // Open, there is nothing to say; locked anew, there is.
        rpc(&app, "vault.unlock", json!({ "password": MASTER })).await;
        assert_eq!(desk.said_after(60).await, 1);
        rpc(&app, "vault.lock", json!({})).await;
        assert_eq!(desk.said_after(60).await, 2);
        app.shutdown();
    }

    #[tokio::test(start_paused = true)]
    async fn a_window_that_is_still_opening_or_away_for_a_moment_calls_nobody() {
        let (app, desk) = locked_engine(None).await;
        assert_eq!(
            desk.said_after(60).await,
            0,
            "no window yet is not no window"
        );
        for _ in 0..5 {
            desk.put(false);
            assert_eq!(desk.said_after(3).await, 0);
            desk.put(true);
            assert_eq!(desk.said_after(3).await, 0);
        }
        // Unlocked before anybody was called.
        desk.put(false);
        rpc(&app, "vault.unlock", json!({ "password": MASTER })).await;
        assert_eq!(desk.said_after(60).await, 0);
        app.shutdown();
    }

    #[test]
    fn a_click_on_it_is_told_from_a_click_on_an_alert() {
        // As the plugin reports a click: the notification, with what it was
        // given to carry.
        let clicked = |extra: Value| -> ActiveNotification {
            serde_json::from_value(json!({ "id": 1, "title": "x", "extra": extra })).unwrap()
        };
        assert!(is_about_the_vault(Some(&clicked(json!({ MARK: true })))));
        assert!(!is_about_the_vault(Some(&clicked(json!({})))));
        assert!(!is_about_the_vault(None));
        assert_eq!(ask().topic, ASK);
    }

    /// The click itself can only be made on a desktop (that was done by
    /// hand: `docs/dev/spec-desktop.md`, "Notifications"). Read from the
    /// source, so that the handler cannot quietly stop asking.
    #[test]
    fn the_click_handler_brings_the_window_forward_and_has_it_ask() {
        let shell = include_str!("lib.rs");
        let handler = shell
            .split(".on_action(")
            .nth(1)
            .expect("the shell handles a click on a notification");
        let handler = &handler[..handler.find("});").unwrap_or(handler.len())];
        for needed in [
            "bring_forward(",
            "locked::is_about_the_vault(",
            "locked::ask()",
        ] {
            assert!(
                handler.contains(needed),
                "the click handler no longer does `{needed}`:\n{handler}"
            );
        }
        assert!(
            shell.contains("spawn(locked::watch("),
            "nobody watches the vault"
        );
    }
}
