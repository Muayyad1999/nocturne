//! Asking for attention while the window is away.
//!
//! An alert is announced while the person works in another window. The strip
//! that names it is behind that window, so the window system is asked to
//! point at this one: Windows flashes the taskbar button, macOS bounces the
//! Dock icon, and a Linux window manager is given the urgency hint and shows
//! it its own way. Asked again for each alert announced, and taken back once
//! the window has the focus — which Linux needs, where the hint stays until
//! somebody clears it (on macOS taking it back does nothing: activating the
//! application is what ends the bouncing). Taken back as well once no alert
//! needs attention any more: a button must not go on flashing for what
//! somebody else has acknowledged, or what is over.
//!
//! On Windows that is too late, because tao passes nothing on for the window
//! that is active, taking back included. The flashing for a critical alert
//! ends there by itself; the four flashes for any other do not, and somebody
//! who clicked the notification came to a window whose button went on
//! flashing for two or three seconds. So a request is taken back before the
//! program brings the window forward as well.
//!
//! A window hidden in the tray has no taskbar button to flash, and is asked
//! for nothing: Windows would show the flashes on the button it comes back
//! with. The marked tray icon is its sign (`tray.rs`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::Mutex;
use tauri::UserAttentionType;

/// What is asked: the main window.
pub trait Taskbar {
    /// Whether the window has something on the screen that can point at it,
    /// in front or not.
    fn has_a_button(&self) -> bool;

    /// `Some` asks for attention, `None` takes it back.
    fn request_user_attention(&self, wanted: Option<UserAttentionType>);
}

impl Taskbar for tauri::WebviewWindow {
    fn has_a_button(&self) -> bool {
        // A minimised window is a visible one. On macOS the Dock icon is the
        // application's, and stays while its window is hidden.
        cfg!(target_os = "macos") || self.is_visible().unwrap_or(true)
    }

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
/// `take_back` may be called on any: what it asks goes through the queue
/// that the window's coming forward goes through after it.
#[derive(Debug, Default)]
pub struct Attention {
    focused: AtomicBool,
    standing: Mutex<Option<Standing>>,
    /// When it was last read that no alert needs attention.
    none_at: Mutex<Option<Instant>>,
}

/// A request that has not been taken back.
#[derive(Clone, Copy, Debug)]
struct Standing {
    wanted: UserAttentionType,
    /// When the shell heard of the alert that last asked, whether or not it
    /// changed the request.
    heard: Instant,
}

impl Attention {
    /// Whether the window is in front, as its own focus events last said.
    pub fn focused(&self) -> bool {
        self.focused.load(Ordering::SeqCst)
    }

    /// An alert was announced: ask, unless the person is looking at it.
    ///
    /// `heard` is when the shell heard of it, and not when this runs: the
    /// main thread may have been busy for longer than the alert lasted.
    pub fn ask(&self, taskbar: &impl Taskbar, wanted: UserAttentionType, heard: Instant) {
        if self.focused() || !taskbar.has_a_button() {
            return;
        }
        // Over already, and the number that says so was here first: it is read
        // beside the channels that decide about the alert, and nothing says
        // which of the two is quicker. No other number would come after this.
        if self.none_at.lock().is_some_and(|read_at| heard < read_at) {
            return;
        }
        // On Windows a request replaces the one before it: the few flashes
        // of a medium alert would end the flashing a critical one asked for,
        // which is to go on until somebody comes.
        {
            let mut standing = self.standing.lock();
            if let Some(stands) = standing.as_mut()
                && stands.wanted == UserAttentionType::Critical
                && wanted == UserAttentionType::Informational
            {
                stands.heard = heard;
                return;
            }
            *standing = Some(Standing { wanted, heard });
        }
        taskbar.request_user_attention(Some(wanted));
    }

    /// Take back what was asked for, if anything was: the person is here, or
    /// about to be.
    pub fn take_back(&self, taskbar: &impl Taskbar) {
        if self.standing.lock().take().is_some() {
            taskbar.request_user_attention(None);
        }
    }

    /// How many alerts needed attention at `read_at`: with none, nobody has
    /// to come.
    ///
    /// Not for an alert heard of after that moment. One incident can end as
    /// the next begins, and the zero between them, read before the second was
    /// there, may arrive after it has asked. Its own event has the number
    /// read again. One heard of before is in the number, because the engine
    /// stores an alert before it announces it: zero then says that it is over,
    /// however late it asked, and nothing may come after it to say so again.
    pub fn count(&self, taskbar: &impl Taskbar, firing: u64, read_at: Instant) {
        if firing > 0 {
            return;
        }
        *self.none_at.lock() = Some(read_at);
        let heard_since = self
            .standing
            .lock()
            .is_some_and(|stands| stands.heard > read_at);
        if !heard_since {
            self.take_back(taskbar);
        }
    }

    /// The window came to the front, or left it.
    pub fn focus_changed(&self, taskbar: &impl Taskbar, focused: bool) {
        self.focused.store(focused, Ordering::SeqCst);
        if focused {
            self.take_back(taskbar);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Desktop;
    use serde_json::json;
    use std::time::Duration;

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

    #[tokio::test(start_paused = true)]
    async fn the_window_stops_asking_once_somebody_has_every_alert_or_it_is_over() {
        let desktop = Desktop::start().await;
        let window = desktop.window.clone();
        let counted = move |firing, read_at| window.count(firing, read_at);
        tokio::spawn(crate::tray::count_alerts(&desktop.app, counted));
        // The number is read at most once a second.
        let a_while = Duration::from_secs(2);

        let core = desktop.raise("critical", json!({})).await;
        let link = desktop.raise("high", json!({})).await;
        tokio::time::sleep(a_while).await;
        assert_eq!(desktop.window.asked(), [CRITICAL]);

        // A colleague takes one at another screen. The other still needs
        // somebody.
        let taken = json!({"id": core["id"], "note": "on my way"});
        desktop.rpc("alerts.ack", taken).await;
        tokio::time::sleep(a_while).await;
        assert_eq!(desktop.window.asked(), []);
        desktop
            .rpc("alerts.resolve", json!({"id": link["id"]}))
            .await;
        tokio::time::sleep(a_while).await;
        assert_eq!(desktop.window.asked(), [None]);

        // Over before anybody counted it.
        let blink = desktop.raise("critical", json!({})).await;
        desktop
            .rpc("alerts.resolve", json!({"id": blink["id"]}))
            .await;
        tokio::time::sleep(a_while).await;
        assert_eq!(desktop.window.asked(), [CRITICAL, None]);
    }

    /// Records what was asked of it, in order.
    #[derive(Default)]
    struct Asked {
        hidden: AtomicBool,
        requests: Mutex<Vec<Option<UserAttentionType>>>,
    }

    impl Taskbar for Asked {
        fn has_a_button(&self) -> bool {
            !self.hidden.load(Ordering::SeqCst)
        }

        fn request_user_attention(&self, wanted: Option<UserAttentionType>) {
            self.requests.lock().push(wanted);
        }
    }

    impl Asked {
        fn since(&self) -> Vec<Option<UserAttentionType>> {
            std::mem::take(&mut self.requests.lock())
        }
    }

    const CRITICAL: Option<UserAttentionType> = Some(UserAttentionType::Critical);
    const INFORMATIONAL: Option<UserAttentionType> = Some(UserAttentionType::Informational);

    #[test]
    fn a_lesser_alert_does_not_end_the_flashing_a_critical_one_asked_for() {
        let (attention, taskbar) = (Attention::default(), Asked::default());

        attention.ask(&taskbar, urgency("medium"), Instant::now());
        assert_eq!(taskbar.since(), [INFORMATIONAL]);
        attention.ask(&taskbar, urgency("critical"), Instant::now());
        assert_eq!(taskbar.since(), [CRITICAL], "a worse one asks more");
        for lesser in ["high", "medium", "low", "info"] {
            attention.ask(&taskbar, urgency(lesser), Instant::now());
        }
        assert_eq!(
            taskbar.since(),
            [],
            "Windows replaces one request with the next, and four flashes are not until somebody comes"
        );
        attention.ask(&taskbar, urgency("critical"), Instant::now());
        assert_eq!(taskbar.since(), [CRITICAL]);

        // Once the person has been here, a lesser alert may ask again.
        attention.focus_changed(&taskbar, true);
        attention.focus_changed(&taskbar, false);
        assert_eq!(taskbar.since(), [None]);
        attention.ask(&taskbar, urgency("high"), Instant::now());
        assert_eq!(taskbar.since(), [INFORMATIONAL]);
    }

    #[test]
    fn a_count_read_before_an_alert_came_does_not_take_its_request_back() {
        let (attention, taskbar) = (Attention::default(), Asked::default());
        // Two moments of the clock, and not one it is too coarse to tell apart.
        let later = || {
            std::thread::sleep(Duration::from_millis(2));
            Instant::now()
        };
        // An interface's alert ends as its device's begins: none was firing
        // when the number was read, and one is by the time it arrives.
        let read_at = Instant::now();
        attention.ask(&taskbar, urgency("critical"), later());
        attention.count(&taskbar, 0, read_at);
        assert_eq!(taskbar.since(), [CRITICAL]);
        // A lesser one changes nothing on the taskbar, and still asks.
        let read_at = Instant::now();
        attention.ask(&taskbar, urgency("high"), later());
        attention.count(&taskbar, 0, read_at);
        assert_eq!(taskbar.since(), []);

        // Read after both, zero is zero.
        attention.count(&taskbar, 0, later());
        assert_eq!(taskbar.since(), [None]);
    }

    /// The main thread was busy while an alert came and went: the request and
    /// the number that is zero again are carried out one after the other, and
    /// no number comes after it. The button would flash until somebody came,
    /// for nothing.
    #[test]
    fn a_request_carried_out_late_is_taken_back_by_the_number_read_before_it_ran() {
        let (attention, taskbar) = (Attention::default(), Asked::default());
        let heard = Instant::now();
        std::thread::sleep(Duration::from_millis(2));
        let read_at = Instant::now();
        std::thread::sleep(Duration::from_millis(2));
        attention.ask(&taskbar, urgency("critical"), heard);
        attention.count(&taskbar, 0, read_at);
        assert_eq!(taskbar.since(), [CRITICAL, None]);
    }

    /// The same alert, and the number is there before the request: the shell
    /// was still reading the channels that decide about it.
    #[test]
    fn an_alert_that_was_over_before_it_could_ask_asks_for_nothing() {
        let (attention, taskbar) = (Attention::default(), Asked::default());
        let later = || {
            std::thread::sleep(Duration::from_millis(2));
            Instant::now()
        };
        let heard = Instant::now();
        attention.count(&taskbar, 0, later());
        attention.ask(&taskbar, urgency("critical"), heard);
        assert_eq!(taskbar.since(), []);

        // One heard of after that number asks, whatever came before it…
        attention.ask(&taskbar, urgency("critical"), later());
        assert_eq!(taskbar.since(), [CRITICAL]);
        attention.take_back(&taskbar);
        // …and a number that is not zero says nothing against anybody.
        let heard = later();
        attention.count(&taskbar, 1, later());
        attention.ask(&taskbar, urgency("high"), heard);
        assert_eq!(taskbar.since(), [None, INFORMATIONAL]);
    }

    #[test]
    fn a_window_hidden_in_the_tray_is_asked_for_nothing_and_comes_back_without_flashing() {
        let (attention, taskbar) = (Attention::default(), Asked::default());
        taskbar.hidden.store(true, Ordering::SeqCst);
        attention.ask(&taskbar, urgency("critical"), Instant::now());
        attention.ask(&taskbar, urgency("high"), Instant::now());
        assert_eq!(taskbar.since(), []);

        taskbar.hidden.store(false, Ordering::SeqCst);
        attention.take_back(&taskbar);
        attention.focus_changed(&taskbar, true);
        assert_eq!(taskbar.since(), [], "and there is nothing to take back");

        // Minimised it has its button, and is asked like any other.
        attention.focus_changed(&taskbar, false);
        attention.ask(&taskbar, urgency("high"), Instant::now());
        assert_eq!(taskbar.since(), [INFORMATIONAL]);
    }

    /// On Windows a request can no longer be taken back once the window is
    /// in front. That the shell does it before is read from the source,
    /// because only a Windows taskbar shows the difference.
    #[test]
    fn a_request_is_taken_back_before_the_program_brings_the_window_forward() {
        let (attention, taskbar) = (Attention::default(), Asked::default());
        attention.ask(&taskbar, urgency("high"), Instant::now());
        attention.take_back(&taskbar);
        assert_eq!(taskbar.since(), [INFORMATIONAL, None]);
        attention.focus_changed(&taskbar, true);
        assert_eq!(taskbar.since(), [], "the focus that follows finds none");

        let shell = include_str!("lib.rs");
        let from = shell
            .find("fn bring_forward(")
            .expect("the shell brings its window forward in one place");
        // The first brace in the first column. Not a whole line: a checkout
        // on Windows ends them differently.
        let to = from + shell[from..].find("\n}").expect("a function ends");
        let body = &shell[from..to];
        let at = |step: &str| {
            body.find(step).unwrap_or_else(|| {
                panic!("bringing the window forward no longer does `{step}`:\n{body}")
            })
        };
        assert!(at("attention.take_back(") < at("window.show()"), "{body}");
        // Focus alone does not bring back a window that is minimised.
        assert!(at("window.show()") < at("window.unminimize()"), "{body}");
        assert!(
            at("window.unminimize()") < at("window.set_focus()"),
            "{body}"
        );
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
        attention.ask(&taskbar, urgency("critical"), Instant::now());
        assert_eq!(taskbar.since(), []);
    }
}
