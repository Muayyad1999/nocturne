//! Asking for attention while the window is away.
//!
//! An alert is announced while the person works in another window. The strip
//! that names it is behind that window, so the window system is asked to
//! point at this one: Windows flashes the taskbar button, macOS bounces the
//! Dock icon, and a Linux window manager is given the urgency hint and shows
//! it its own way. Asked again for each alert announced, and taken back once
//! the window has the focus — which Linux needs, where the hint stays until
//! somebody clears it (on macOS taking it back does nothing: activating the
//! application is what ends the bouncing).
//!
//! A window hidden in the tray has no taskbar button to flash; the marked
//! tray icon is its sign (`tray.rs`).

use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use tauri::UserAttentionType;

/// What is asked: the main window.
pub trait Taskbar {
    /// `Some` asks for attention, `None` takes it back.
    fn request_user_attention(&self, wanted: Option<UserAttentionType>);
}

impl Taskbar for tauri::WebviewWindow {
    fn request_user_attention(&self, wanted: Option<UserAttentionType>) {
        if let Err(err) = tauri::WebviewWindow::request_user_attention(self, wanted) {
            tracing::warn!(%err, "the window system could not be asked for attention");
        }
    }
}

/// How strongly an alert asks: a critical one until somebody comes, any
/// other a moment.
pub fn urgency(severity: &str) -> UserAttentionType {
    if severity == "critical" {
        UserAttentionType::Critical
    } else {
        UserAttentionType::Informational
    }
}

/// Whether the window is in front, and what was asked while it was not.
///
/// `ask` and `focus_changed` are both called on the main thread. A request
/// made on another one would wait in the event loop's queue while the
/// focus that answers it is handled at once, and would then be carried out
/// after it had been taken back: a window flashing in front of the person.
#[derive(Debug, Default)]
pub struct Attention {
    focused: AtomicBool,
    standing: Mutex<Option<UserAttentionType>>,
}

impl Attention {
    /// Whether the window is in front, as its own focus events last said.
    pub fn focused(&self) -> bool {
        self.focused.load(Ordering::SeqCst)
    }

    /// An alert was announced: ask, unless the person is looking at it.
    pub fn ask(&self, taskbar: &impl Taskbar, wanted: UserAttentionType) {
        if self.focused() {
            return;
        }
        // On Windows a request replaces the one before it: the few flashes
        // of a medium alert would end the flashing a critical one asked for,
        // which is to go on until somebody comes.
        if *self.standing.lock() == Some(UserAttentionType::Critical)
            && wanted == UserAttentionType::Informational
        {
            return;
        }
        *self.standing.lock() = Some(wanted);
        taskbar.request_user_attention(Some(wanted));
    }

    /// The window is about to come to the front.
    pub fn take_back(&self, taskbar: &impl Taskbar) {
        if self.standing.lock().take().is_some() {
            taskbar.request_user_attention(None);
        }
    }

    /// The window came to the front, or left it.
    pub fn focus_changed(&self, taskbar: &impl Taskbar, focused: bool) {
        self.focused.store(focused, Ordering::SeqCst);
        if focused && self.standing.lock().take().is_some() {
            taskbar.request_user_attention(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Desktop;
    use serde_json::json;

    #[tokio::test(start_paused = true)]
    async fn the_window_asks_for_attention_while_away_and_takes_it_back_when_focused() {
        let desktop = Desktop::start().await;
        // What the person sees elsewhere is the channel's own business: the
        // sign on the taskbar is there without a notification too.
        desktop
            .builtin(json!({"min_severity": "medium", "screen": {"system_notification": "never"}}))
            .await;

        desktop.raise("medium", json!({})).await;
        assert_eq!(desktop.window.asked(), [INFORMATIONAL]);
        let alert = desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.window.asked(), [CRITICAL]);
        assert_eq!(desktop.shown(), []);

        // Not for what is no announcement, or not one on a screen.
        desktop
            .rpc("alerts.resolve", json!({"id": alert["id"]}))
            .await;
        desktop.raise("low", json!({})).await;
        assert_eq!(desktop.window.asked(), []);

        // The person comes, and it is taken back, once.
        desktop.window.focus(true);
        assert_eq!(desktop.window.asked(), [None]);
        // In front, the next one asks for nothing…
        desktop.raise("critical", json!({})).await;
        // …and there is nothing to take back when the person goes and comes.
        desktop.window.focus(false);
        desktop.window.focus(true);
        assert_eq!(desktop.window.asked(), []);
        // Away again, it asks again.
        desktop.window.focus(false);
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.window.asked(), [CRITICAL]);
    }

    /// Records what was asked of it, in order.
    #[derive(Default)]
    struct Asked(Mutex<Vec<Option<UserAttentionType>>>);

    impl Taskbar for Asked {
        fn request_user_attention(&self, wanted: Option<UserAttentionType>) {
            self.0.lock().push(wanted);
        }
    }

    impl Asked {
        fn since(&self) -> Vec<Option<UserAttentionType>> {
            std::mem::take(&mut self.0.lock())
        }
    }

    const CRITICAL: Option<UserAttentionType> = Some(UserAttentionType::Critical);
    const INFORMATIONAL: Option<UserAttentionType> = Some(UserAttentionType::Informational);

    #[test]
    fn a_lesser_alert_does_not_end_the_flashing_a_critical_one_asked_for() {
        let (attention, taskbar) = (Attention::default(), Asked::default());

        attention.ask(&taskbar, urgency("medium"));
        assert_eq!(taskbar.since(), [INFORMATIONAL]);
        attention.ask(&taskbar, urgency("critical"));
        assert_eq!(taskbar.since(), [CRITICAL], "a worse one asks more");
        for lesser in ["high", "medium", "low", "info"] {
            attention.ask(&taskbar, urgency(lesser));
        }
        assert_eq!(
            taskbar.since(),
            [],
            "Windows replaces one request with the next, and four flashes are not until somebody comes"
        );
        attention.ask(&taskbar, urgency("critical"));
        assert_eq!(taskbar.since(), [CRITICAL]);

        // Once the person has been here, a lesser alert may ask again.
        attention.focus_changed(&taskbar, true);
        attention.focus_changed(&taskbar, false);
        assert_eq!(taskbar.since(), [None]);
        attention.ask(&taskbar, urgency("high"));
        assert_eq!(taskbar.since(), [INFORMATIONAL]);
    }

    #[test]
    fn nothing_is_taken_back_that_was_not_asked_for() {
        let (attention, taskbar) = (Attention::default(), Asked::default());
        // Switching between windows all day long, with nothing wrong.
        for focused in [true, false, true, false, true] {
            attention.focus_changed(&taskbar, focused);
            assert_eq!(attention.focused(), focused);
        }
        // And in front, an alert asks for nothing: the strip is right there.
        attention.ask(&taskbar, urgency("critical"));
        assert_eq!(taskbar.since(), []);
    }
}
