//! System notifications for the alerts the screen channels announce.
//!
//! The desktop is one screen, and it listens to every screen channel
//! (`docs/dev/spec-local-alerts.md`, "The desktop shell"). Nothing about an
//! alert is decided here: the monitor decides — once, for the webhooks, the
//! mail and the screens — which change to an alert is its firing notice and
//! which channels hear it, and says both in the event (`notification`, and
//! the alert's `screens`). The shell cannot see maintenance windows, and
//! guessing from the alert itself ("firing, and seen once, so it is new") is
//! wrong three ways: it announces an outage inside a maintenance window that
//! every channel kept quiet about, announces an alert again when somebody
//! snoozes it, and never announces one whose notice was held back until the
//! window closed.
//!
//! What is left to the shell is the channel's: whether its alerts are shown
//! by the system at all, or only while the window is away, and whether the
//! device and the title may leave the window. The operating system keeps
//! what it shows, and may show it on a locked screen.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use icu_normalizer::ComposingNormalizerBorrowed;
use nocturne_suite::{App, Event};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::UserAttentionType;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;

use crate::attention::urgency;
use crate::rpc;

/// The shortest gap between two notifications about alerts, and between two
/// about tests. An operations tool that interrupts its user for everything
/// is one whose notifications get turned off. Only an alert worse than every
/// one shown by itself does not wait for its end.
pub const MIN_GAP: Duration = Duration::from_secs(10);

/// How long a channel list that could not be read is not asked for again: a
/// burst of alerts must not ask a store in trouble once for each of them.
const READ_AGAIN: Duration = Duration::from_secs(1);

/// Text taken from an alert is cut here.
const TEXT_LIMIT: usize = 160;

/// What to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub title: String,
    pub body: String,
}

/// The window, and the system it is shown in. A trait, as in `events.rs`, so
/// that what is decided here can be tested without either.
pub trait Window: Send + Sync + 'static {
    /// Whether it is in front, which is taken as: the person is looking.
    fn focused(&self) -> bool;
    /// Have the system show a notification.
    fn show(&self, notification: Notification);
    /// Point at the window, unless it is in front (`attention.rs`), for an
    /// alert heard of at `heard`.
    fn ask_for_attention(&self, wanted: UserAttentionType, heard: std::time::Instant);
}

// ------------------------------------------------------------------ the words
//
// The same words as the page's (`ui/src/app/LocalAlerts/speech.ts`,
// `notificationWords`), tested against the same strings: a browser and the
// desktop on one desk announce an alert alike.

/// Redaction placeholders, as `nocturne-ai::redact` writes them and as it
/// recognises them already masked. Read by a person, `<secret:3>` is noise;
/// "hidden value" says that something was there.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i-u)<secret:[0-9]+(?::weak)?>|<(?:hidden|removed|redacted)>")
        .expect("the placeholder pattern compiles")
});

/// Everything but letters with the marks that belong to them, digits, spaces
/// and plain punctuation: the markup some notification servers read in a
/// body (`<b>`, `&amp;`), control and direction-changing characters, emoji.
static NOT_PLAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[^\p{L}\p{M}\p{Nd} .,:;!?'"()\-/%+#@_]"#)
        .expect("the plain text pattern compiles")
});

/// Text from an alert as it may be shown outside the window.
fn clean(text: &str) -> String {
    let named = PLACEHOLDER.replace_all(text, " hidden value ");
    let composed = ComposingNormalizerBorrowed::new_nfc().normalize(&named);
    let plain = NOT_PLAIN.replace_all(&composed, " ");
    let words: Vec<&str> = plain.split(' ').filter(|word| !word.is_empty()).collect();
    let cut: String = words.join(" ").chars().take(TEXT_LIMIT).collect();
    cut.trim_end().to_string()
}

fn severity_word(severity: &str) -> &'static str {
    match severity {
        "critical" => "Critical",
        "high" => "High",
        "medium" => "Medium",
        "low" => "Low",
        "info" => "Info",
        _ => "Unknown",
    }
}

/// 0 for critical, 4 for info; a severity this build does not know comes
/// after every one it does, as in the page.
fn rank(severity: &str) -> usize {
    const WORST_FIRST: [&str; 5] = ["critical", "high", "medium", "low", "info"];
    WORST_FIRST
        .iter()
        .position(|known| *known == severity)
        .unwrap_or(WORST_FIRST.len())
}

/// "1 alert needs attention"; with `more`, "3 more alerts need attention".
pub fn need_attention(count: u64, more: bool) -> String {
    let more = if more { "more " } else { "" };
    if count == 1 {
        format!("1 {more}alert needs attention")
    } else {
        format!("{count} {more}alerts need attention")
    }
}

/// The notification for an alert: how bad it is and which rule says so. The
/// device — whose name is what the device calls itself — and the title,
/// which can hold a line a device logged, only where the channel lets them
/// out.
fn alert_words(alert: &Alert, screen: Screen) -> Notification {
    let device = match &alert.device {
        Some(device) if screen.include_device => clean(device),
        _ => String::new(),
    };
    let place = if device.is_empty() {
        String::new()
    } else {
        format!(" on {device}")
    };
    Notification {
        title: format!("{} alert{place}", severity_word(&alert.severity)),
        body: clean(if screen.include_title {
            &alert.title
        } else {
            &alert.rule_name
        }),
    }
}

/// The notification for a test of a screen channel.
fn test_words(channel: &str) -> Notification {
    let name = clean(channel);
    let channel = if name.is_empty() {
        "a screen channel".to_string()
    } else {
        format!("the screen channel {name}")
    };
    Notification {
        title: "Nocturne test notification".to_string(),
        body: format!("A test of {channel}. No device is in trouble."),
    }
}

// --------------------------------------------------------------- the channels

/// When the system shows a channel's alerts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SystemNotification {
    #[default]
    Away,
    Always,
    Never,
}

/// What a screen channel says about notifications. The default is what the
/// engine gives a new channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
struct Screen {
    include_device: bool,
    include_title: bool,
    system_notification: SystemNotification,
}

impl Screen {
    fn shows(self, focused: bool) -> bool {
        match self.system_notification {
            SystemNotification::Always => true,
            SystemNotification::Away => !focused,
            SystemNotification::Never => false,
        }
    }
}

/// A channel as `notify.channels.list` answers it. `screen` is null for the
/// webhooks and the mail.
#[derive(Clone, Debug, Deserialize)]
struct Channel {
    id: String,
    enabled: bool,
    screen: Option<Screen>,
}

/// The screen channels, as the engine last listed them.
struct Channels {
    app: App,
    /// Whether each is switched on, and what it says about notifications.
    known: HashMap<String, (bool, Screen)>,
    /// Ids asked for that a good list did not have: channels deleted since.
    gone: HashSet<String>,
    /// A channel was added, edited or deleted since the list was read.
    stale: bool,
    /// When the list could not be read, until it can.
    failed: Option<Instant>,
}

impl Channels {
    fn new(app: App) -> Channels {
        Channels {
            app,
            known: HashMap::new(),
            gone: HashSet::new(),
            stale: true,
            failed: None,
        }
    }

    /// Ask the engine for the list. `false` when this build has no
    /// monitoring, and so neither channels nor alerts.
    async fn read(&mut self) -> bool {
        let listed = match rpc::call(&self.app, "notify.channels.list", Some(json!({}))).await {
            Ok(listed) => serde_json::from_value::<Vec<Channel>>(listed)
                .inspect_err(|err| {
                    tracing::warn!(%err, "the shell does not understand the list of notification channels");
                })
                .ok(),
            Err(err) if err.code == "unknown_method" => return false,
            Err(err) => {
                // The code and not the message: it can quote the record that
                // could not be read, and a channel's record is where the
                // address of a webhook is. Monitoring shows it to a person.
                tracing::warn!(
                    code = err.code,
                    "the screen channels could not be read; Monitoring's list of channels says why"
                );
                None
            }
        };
        match listed {
            Some(listed) => {
                self.known = listed
                    .into_iter()
                    .filter_map(|channel| Some((channel.id, (channel.enabled, channel.screen?))))
                    .collect();
                self.gone.clear();
                self.stale = false;
                self.failed = None;
            }
            None => self.failed = Some(Instant::now()),
        }
        true
    }

    /// Before a decision about `ids`: read the list again if a channel was
    /// edited since, so that what somebody has just saved holds for the very
    /// next alert, or if the list does not have one of them. The engine
    /// announces an edit after it has stored it, so an alert on a channel
    /// made a moment ago can be here first.
    async fn bring_up_to_date(&mut self, ids: &[String]) {
        let unread = |channels: &Channels, id: &String| {
            !channels.known.contains_key(id) && !channels.gone.contains(id)
        };
        if !self.stale && !ids.iter().any(|id| unread(self, id)) {
            return;
        }
        if self.failed.is_some_and(|at| at.elapsed() < READ_AGAIN) {
            return;
        }
        self.read().await;
        if self.failed.is_none() {
            let missing = ids.iter().filter(|id| !self.known.contains_key(*id));
            self.gone.extend(missing.cloned());
        }
    }

    /// The channel that decides about an alert on this screen: the first of
    /// its `screens`, which the engine puts most specific first, that is
    /// switched on now.
    async fn of(&mut self, screens: &[String]) -> Option<Screen> {
        self.bring_up_to_date(screens).await;
        screens.iter().find_map(|id| match self.known.get(id) {
            Some((true, screen)) => Some(*screen),
            Some((false, _)) => None,
            None if self.gone.contains(id) => None,
            // Announced on a channel nothing is known about, because the
            // list could not be read. That is not "nobody asked for this":
            // an outage is shown the way a channel nobody has touched shows
            // it, rather than kept from the person.
            None => Some(Screen::default()),
        })
    }

    /// The channel with this id, switched on or not.
    async fn by_id(&mut self, id: &str) -> Option<Screen> {
        self.bring_up_to_date(&[id.to_string()]).await;
        match self.known.get(id) {
            Some((_, screen)) => Some(*screen),
            None if self.gone.contains(id) => None,
            None => Some(Screen::default()),
        }
    }
}

// ---------------------------------------------------------------- the notices

/// An `alerts.changed` payload, as much of it as is used here.
#[derive(Deserialize)]
struct Changed {
    alert: Alert,
    #[serde(default)]
    notification: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Alert {
    id: String,
    severity: String,
    state: String,
    title: String,
    rule_name: String,
    device: Option<String>,
    snoozed_until: Option<i64>,
    screens: Vec<String>,
}

/// The time after a notification in which alerts are counted instead of shown.
#[derive(Clone, Copy)]
struct Gap {
    ends: Instant,
    /// The worst `rank` shown by itself since alerts began to come.
    worst: usize,
}

/// Turns what the engine announces into notifications and attention.
struct Notices<W> {
    channels: Channels,
    window: W,
    /// What the summary is titled with: the edition's own name.
    product: String,
    gap: Option<Gap>,
    /// The alerts counted since the last notification that nobody has dealt
    /// with yet, each with the screen channels it came on.
    waiting: Vec<(String, Vec<String>)>,
    /// When a test was last shown.
    tested: Option<Instant>,
}

impl<W: Window> Notices<W> {
    fn new(app: App, product: String, window: W) -> Notices<W> {
        Notices {
            channels: Channels::new(app),
            window,
            product,
            gap: None,
            waiting: Vec::new(),
            tested: None,
        }
    }

    async fn hear(&mut self, event: Event) {
        let heard = std::time::Instant::now();
        match event.topic.as_str() {
            "alerts.changed" => match serde_json::from_value::<Changed>(event.payload) {
                Ok(changed) => self.changed(changed, event.at, heard).await,
                Err(err) => {
                    tracing::warn!(%err, "a change to an alert could not be read, and was not shown");
                }
            },
            "notify.screen_tested" => self.tested(&event.payload).await,
            "monitor.status_changed" if is_an_edit(&event.payload) => self.channels.stale = true,
            _ => {}
        }
    }

    async fn changed(&mut self, changed: Changed, at: i64, heard: std::time::Instant) {
        let Changed {
            alert,
            notification,
        } = changed;
        // The one event on which the engine handed the firing notice to its
        // channels. Every other change to the alert — counted again,
        // snoozed, acknowledged, resolved, or raised where a maintenance
        // window covers it — carries something else here, or nothing.
        if notification.as_deref() != Some("firing") {
            // Dealt with before it was counted out loud: nobody needs to
            // come for it any more.
            let snoozed = alert.snoozed_until.is_some_and(|until| until > at);
            if alert.state != "firing" || snoozed {
                self.waiting.retain(|(id, _)| *id != alert.id);
            }
            return;
        }
        let Some(screen) = self.channels.of(&alert.screens).await else {
            return;
        };
        self.window
            .ask_for_attention(urgency(&alert.severity), heard);
        if !screen.shows(self.window.focused()) {
            return;
        }
        let rank = rank(&alert.severity);
        let now = Instant::now();
        let ends = match self.gap {
            Some(Gap { ends, worst }) if now < ends => {
                // One worse than all of them is told by itself, as in the
                // browser: after an access point the core switch must not
                // be "1 more alert", ten seconds later. The count of the
                // others is due when it was, so a gap has one notification
                // for each severity at most.
                if rank >= worst {
                    if !self.waiting.iter().any(|(id, _)| *id == alert.id) {
                        self.waiting.push((alert.id, alert.screens));
                    }
                    return;
                }
                ends
            }
            _ => now + MIN_GAP,
        };
        self.window.show(alert_words(&alert, screen));
        self.gap = Some(Gap { ends, worst: rank });
    }

    /// The gap is over: one notification for everything it held back.
    async fn gap_over(&mut self) {
        let Some(Gap { worst, .. }) = self.gap.take() else {
            return;
        };
        let mut count = 0;
        for (_, screens) in std::mem::take(&mut self.waiting) {
            // Asked again rather than remembered: ten seconds are enough to
            // come to the window, or to tell the channel to be quiet.
            let screen = self.channels.of(&screens).await;
            if screen.is_some_and(|screen| screen.shows(self.window.focused())) {
                count += 1;
            }
        }
        if count > 0 {
            self.window.show(Notification {
                title: self.product.clone(),
                body: need_attention(count, true),
            });
            // It names no severity, so what was shown by itself before it is
            // still what one has to be worse than.
            self.gap = Some(Gap {
                ends: Instant::now() + MIN_GAP,
                worst,
            });
        }
    }

    /// Somebody pressed Test on a screen channel. Shown with the window in
    /// front too — whoever pressed it is looking at it — and apart from the
    /// alerts' gap: a test must not cost anybody the next alert's words, nor
    /// an alert the test's.
    async fn tested(&mut self, payload: &Value) {
        let Some(id) = payload.get("channel_id").and_then(Value::as_str) else {
            return;
        };
        let Some(screen) = self.channels.by_id(id).await else {
            return;
        };
        if screen.system_notification == SystemNotification::Never
            || self.tested.is_some_and(|at| at.elapsed() < MIN_GAP)
        {
            return;
        }
        let name = payload.get("name").and_then(Value::as_str);
        self.window.show(test_words(name.unwrap_or_default()));
        self.tested = Some(Instant::now());
    }
}

/// Whether a `monitor.status_changed` says that a channel is not what it was.
/// The event also follows every delivery to a channel, and then carries how
/// that went (`ok`); reading the list again for each of those would read it
/// for every alert.
fn is_an_edit(payload: &Value) -> bool {
    payload["what"] == "channel" && payload.get("ok").is_none()
}

/// Whether what was done to a notification should bring the window forward.
/// A click on the notification itself is `tap` on every platform
/// (`tauri-plugin-notification`); these notifications offer nothing else.
pub fn brings_the_window_forward(action: &str) -> bool {
    action == "tap"
}

/// Turn the engine's alert events into notifications, and into requests for
/// attention, until it stops.
///
/// Fed from the engine's own event stream, which only the engine writes to.
/// The channel the windows listen on is not that: a script in the page may
/// `emit` on it, and when this read from there, one such call made the shell
/// announce an outage no device had reported.
///
/// Subscribed when this is called, not when the future first runs, so that
/// nothing published in between is missed.
pub fn watch(
    app: &App,
    product: String,
    window: impl Window,
) -> impl Future<Output = ()> + Send + 'static {
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    let mut notices = Notices::new(app.clone(), product, window);
    async move {
        if !notices.channels.read().await {
            return;
        }
        loop {
            let gap_ends = notices.gap.map(|gap| gap.ends);
            let received = tokio::select! {
                biased;
                _ = shutdown.cancelled() => return,
                // Before the events: a flood of them must not put off the
                // one notification that sums it up.
                _ = tokio::time::sleep_until(gap_ends.unwrap_or_else(Instant::now)),
                    if gap_ends.is_some() =>
                {
                    notices.gap_over().await;
                    continue;
                }
                received = events.recv() => received,
            };
            match received {
                Ok(event) => notices.hear(event).await,
                // An alert missed in a burst is on the Alerts screen and in
                // the tray's count; the next one is announced as usual. An
                // edit of a channel may be among what was missed.
                Err(RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "alert notifications fell behind the event stream");
                    notices.channels.stale = true;
                }
                Err(RecvError::Closed) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        Desktop, FakeWindow, add_channel, raise, rpc, save_builtin, settle, without_monitoring,
        words,
    };
    use nocturne_suite::AppConfig;
    use std::sync::Arc;

    // ------------------------------------------------------------- the words

    fn alert() -> Alert {
        Alert {
            severity: "critical".into(),
            rule_name: "Device down".into(),
            device: Some("CORE-SW1".into()),
            title: "CORE-SW1 is not answering".into(),
            ..Alert::default()
        }
    }

    fn including(include_device: bool, include_title: bool) -> Screen {
        Screen {
            include_device,
            include_title,
            ..Screen::default()
        }
    }

    /// The strings are the specification's table and the ones the page's own
    /// words are held to (`ui/src/app/LocalAlerts/speech.test.ts`).
    #[test]
    fn the_words_are_the_ones_the_page_says() {
        let shown = |alert: &Alert, screen| {
            let Notification { title, body } = alert_words(alert, screen);
            (title, body)
        };
        let down = alert();
        assert_eq!(
            shown(&down, including(false, false)),
            words("Critical alert", "Device down")
        );
        assert_eq!(
            shown(&down, including(true, false)),
            words("Critical alert on CORE-SW1", "Device down")
        );
        assert_eq!(
            shown(&down, including(false, true)),
            words("Critical alert", "CORE-SW1 is not answering")
        );
        let interface = Alert {
            severity: "high".into(),
            rule_name: "Interface down".into(),
            // Raised without a device: nothing is said about one.
            device: None,
            ..alert()
        };
        assert_eq!(
            shown(&interface, including(true, false)),
            words("High alert", "Interface down")
        );
        // From an engine newer than this build: not taken for a word it knows.
        let newer = Alert {
            severity: "dire".into(),
            ..alert()
        };
        assert_eq!(
            shown(&newer, including(false, false)),
            words("Unknown alert", "Device down")
        );
        let named = Alert {
            device: Some("SW<script>1".into()),
            ..alert()
        };
        assert_eq!(
            alert_words(&named, including(true, false)).title,
            "Critical alert on SW script 1"
        );
        assert_eq!(
            test_words("Nocturne screens"),
            Notification {
                title: "Nocturne test notification".into(),
                body: "A test of the screen channel Nocturne screens. No device is in trouble."
                    .into(),
            }
        );
        assert_eq!(
            test_words("\u{1F6A8}").body,
            "A test of a screen channel. No device is in trouble."
        );
    }

    #[test]
    fn what_a_device_wrote_is_cut_cleaned_and_its_placeholders_read_as_hidden_value() {
        // A log rule's title is a template filled from the line a device sent.
        assert_eq!(
            clean(
                "Login failed for admin with password <secret:3> from <b>10.0.0.9</b> & more\u{202E}\u{7} \u{1F6A8}"
            ),
            "Login failed for admin with password hidden value from b 10.0.0.9 /b more"
        );
        assert_eq!(
            clean("<hidden> and <secret:12:weak> and <REDACTED>"),
            "hidden value and hidden value and hidden value"
        );
        let long = format!("{} {}", "x".repeat(150), "y".repeat(150));
        assert_eq!(clean(&long).chars().count(), TEXT_LIMIT);
        // Cut after a space, the space goes too.
        assert_eq!(clean(&format!("{} y", "x".repeat(159))), "x".repeat(159));
        assert_eq!(
            clean("Zürich-CORE_1 (rack 4): 95%"),
            "Zürich-CORE_1 (rack 4): 95%"
        );
        // Vowel signs and tone marks are part of their letters: "device
        // down" in Thai and Hindi, whole.
        for whole in ["อุปกรณ์ล่ม", "डिवाइस बंद है"] {
            assert_eq!(clean(whole), whole);
        }
        // One spelling for a letter with its accent, as in the page.
        assert_eq!(clean("Zu\u{308}rich"), "Z\u{fc}rich");
    }

    /// The two halves are written in two languages; what they let through is
    /// one decision.
    #[test]
    fn the_page_and_the_shell_let_the_same_text_out_of_the_window() {
        let page = include_str!("../../../../ui/src/app/LocalAlerts/speech.ts");
        for (what, needed) in [
            (
                "the letters and punctuation",
                format!("/{}/gu", NOT_PLAIN.as_str()),
            ),
            ("the length", format!("TEXT_LIMIT = {TEXT_LIMIT};")),
            (
                "the placeholders",
                "/<secret:\\d+(?::weak)?>|<(?:hidden|removed|redacted)>/gi".to_string(),
            ),
        ] {
            assert!(
                page.contains(&needed),
                "{what} the page lets through are no longer what the shell does (`{needed}`)"
            );
        }
    }

    // --------------------------------------------- with the engine's own events

    #[tokio::test(start_paused = true)]
    async fn a_system_notification_follows_the_screen_channel_not_a_fixed_severity() {
        let desktop = Desktop::start().await;

        // The built-in channel takes high and critical.
        desktop.raise("medium", json!({})).await;
        assert_eq!(desktop.shown(), []);
        desktop.raise("high", json!({})).await;
        assert_eq!(desktop.shown(), [words("High alert", "Device down")]);

        // Asked for everything, it shows what used to be too little to show…
        desktop.builtin(json!({"min_severity": "info"})).await;
        tokio::time::sleep(MIN_GAP).await;
        desktop.raise("info", json!({})).await;
        assert_eq!(desktop.shown(), [words("Info alert", "Device down")]);

        // …and asked for the worst only, not what always was.
        desktop.builtin(json!({"min_severity": "critical"})).await;
        tokio::time::sleep(MIN_GAP).await;
        desktop.raise("high", json!({})).await;
        assert_eq!(desktop.shown(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_announced_on_no_screen_channel_shows_no_system_notification() {
        let desktop = Desktop::start().await;
        desktop.builtin(json!({"enabled": false})).await;
        let mut events = desktop.app.subscribe();

        let alert = desktop.raise("critical", json!({})).await;

        // What the test stands on: the engine did announce it, and on no
        // screen channel.
        assert_eq!(alert["screens"], json!([]));
        assert_eq!(alert_changes(&mut events), [json!("firing")]);
        assert_eq!(desktop.shown(), []);
        assert_eq!(desktop.window.asked(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_whose_channels_are_all_off_or_gone_by_now_is_not_shown() {
        let (mut notices, window, mut events) = by_hand().await;
        let app = notices.channels.app.clone();
        let night = add_channel(&app, "Night shift", json!({"min_severity": "info"})).await;
        let alert = raise(&app, "critical", json!({})).await;
        assert_eq!(
            alert["screens"].as_array().map(Vec::len),
            Some(2),
            "{alert}"
        );

        // Before the shell gets to it, one is switched off and one deleted.
        save_builtin(&app, json!({"enabled": false})).await;
        rpc(&app, "notify.channels.delete", json!({"id": night})).await;
        while let Ok(event) = events.try_recv() {
            // Without the edits' own events, which would have the list read
            // again anyway: a list that is behind is what this is about.
            if event.topic == "alerts.changed" {
                notices.hear(event).await;
            }
        }
        assert_eq!(window.shown(), []);
        assert_eq!(window.asked(), []);
        assert_eq!(
            notices.channels.gone.len(),
            1,
            "remembered, not asked again"
        );
    }

    /// The engine puts the most specific of an alert's channels first. What
    /// that one says holds, and not what the channel everybody has says.
    #[tokio::test(start_paused = true)]
    async fn of_several_channels_the_first_that_is_on_says_how_an_alert_is_shown() {
        let (mut notices, window, _events) = by_hand().await;
        let app = notices.channels.app.clone();
        let screen = json!({"system_notification": "always", "include_title": true});
        let night = add_channel(&app, "Night shift", json!({"screen": screen})).await;
        let everybody = crate::testing::BUILTIN;
        let firing = |id: &str, screens: [&str; 2]| Event {
            topic: "alerts.changed".into(),
            payload: json!({"notification": "firing", "alert": {
                "id": id, "severity": "critical", "state": "firing",
                "title": "CORE-SW1 is not answering", "rule_name": "Device down",
                "screens": screens,
            }}),
            at: wall_clock_ms(),
        };
        let titled = words("Critical alert", "CORE-SW1 is not answering");
        let plain = words("Critical alert", "Device down");

        notices.hear(firing("a", [&night, everybody])).await;
        assert_eq!(window.shown(), [titled]);
        notices.gap_over().await;
        notices.hear(firing("b", [everybody, &night])).await;
        assert_eq!(window.shown(), std::slice::from_ref(&plain));

        // The first is switched off by now: the next one decides.
        let off = json!({"id": night, "name": "Night shift", "kind": "screen", "enabled": false, "screen": screen});
        rpc(&app, "notify.channels.save", off).await;
        notices.channels.stale = true;
        notices.gap_over().await;
        notices.hear(firing("c", [&night, everybody])).await;
        assert_eq!(window.shown(), [plain]);
    }

    /// A storm is delivered to every webhook, and each delivery says how it
    /// went. Only an edit is a reason to ask the engine for the list again.
    #[tokio::test]
    async fn how_a_delivery_went_does_not_have_the_channels_read_again() {
        let mut builder = nocturne_app::AppBuilder::new(AppConfig::in_memory()).unwrap();
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let times = asked.clone();
        builder.router.add(
            "notify.channels.list",
            move |_: App, _: nocturne_app::NoParams| {
                times.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let screen = json!({"include_device": false, "include_title": false, "system_notification": "away"});
                async move { Ok(json!([{"id": "a", "enabled": true, "screen": screen}])) }
            },
        );
        let window = Arc::new(FakeWindow::default());
        let mut notices = Notices::new(builder.build(), "Nocturne".into(), window);
        let mut reads_after = async |change: Value| {
            let alert = json!({"notification": "firing", "alert": {"id": "x", "screens": ["a"]}});
            for (topic, payload) in [
                ("monitor.status_changed", change),
                ("alerts.changed", alert),
            ] {
                let topic = topic.into();
                notices
                    .hear(Event {
                        topic,
                        payload,
                        at: 0,
                    })
                    .await;
            }
            asked.load(std::sync::atomic::Ordering::SeqCst)
        };
        let edit = json!({"what": "channel", "channel_id": "a"});
        assert_eq!(reads_after(edit.clone()).await, 1);
        for ok in [true, false] {
            let delivered = json!({"what": "channel", "channel_id": "a", "ok": ok});
            assert_eq!(reads_after(delivered).await, 1, "{ok}");
        }
        assert_eq!(reads_after(edit).await, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_channel_set_to_never_shows_nothing_and_always_shows_while_focused() {
        let desktop = Desktop::start().await;
        let set = async |when: &str| {
            let screen = json!({"screen": {"system_notification": when}});
            desktop.builtin(screen).await;
            tokio::time::sleep(MIN_GAP).await;
        };
        let critical = [words("Critical alert", "Device down")];

        set("never").await;
        for focused in [true, false] {
            desktop.window.focus(focused);
            desktop.raise("critical", json!({})).await;
            assert_eq!(desktop.shown(), [], "never, focused: {focused}");
        }

        set("always").await;
        desktop.window.focus(true);
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown(), critical, "always is also in front");

        // What a new channel says: only while the person is elsewhere.
        set("away").await;
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown(), [], "the person is looking at it");
        desktop.window.focus(false);
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown(), critical);
    }

    #[tokio::test(start_paused = true)]
    async fn the_notification_names_the_device_and_the_title_only_where_the_channel_includes_them()
    {
        let desktop = Desktop::start().await;
        let device = desktop
            .rpc(
                "devices.create",
                // Not monitored: nothing here is to send a packet.
                json!({"name": "CORE-SW1", "address": "192.0.2.1", "monitor": {"enabled": false}}),
            )
            .await;
        for (screen, title, body) in [
            // As a new channel has it: neither leaves the window.
            (json!({}), "Critical alert", "Device down"),
            (
                json!({"include_device": true}),
                "Critical alert on CORE-SW1",
                "Device down",
            ),
            (
                json!({"include_title": true}),
                "Critical alert",
                "CORE-SW1 is not answering",
            ),
            (
                json!({"include_device": true, "include_title": true}),
                "Critical alert on CORE-SW1",
                "CORE-SW1 is not answering",
            ),
        ] {
            desktop.builtin(json!({"screen": screen})).await;
            tokio::time::sleep(MIN_GAP).await;
            let alert = desktop
                .raise(
                    "critical",
                    json!({"device_id": device["id"], "detail": "DETAIL", "instance": "INSTANCE"}),
                )
                .await;
            assert_eq!(alert["device"], "CORE-SW1");
            assert_eq!(desktop.shown(), [words(title, body)], "{screen}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn notices_inside_the_gap_become_one_summary_after_it() {
        let desktop = Desktop::start().await;
        let second = Duration::from_secs(1);

        // A switch goes down, and takes what hangs on it along.
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown(), [words("Critical alert", "Device down")]);
        for _ in 0..3 {
            tokio::time::sleep(second).await;
            desktop.raise("high", json!({})).await;
        }
        tokio::time::sleep(second * 6).await;
        assert_eq!(desktop.shown(), [], "nothing more inside the gap");
        tokio::time::sleep(second).await;
        assert_eq!(
            desktop.shown(),
            [words("Nocturne", "3 more alerts need attention")]
        );

        // The summary is a notification too: the gap after it is as long.
        tokio::time::sleep(second * 5).await;
        desktop.raise("critical", json!({})).await;
        tokio::time::sleep(second * 4).await;
        assert_eq!(desktop.shown(), []);
        tokio::time::sleep(second).await;
        assert_eq!(
            desktop.shown(),
            [words("Nocturne", "1 more alert needs attention")]
        );

        // Nothing came in the next one: there is nothing to say at its end,
        // and the alert after it has its own words again, at once.
        tokio::time::sleep(second * 30).await;
        assert_eq!(desktop.shown(), []);
        desktop.raise("high", json!({})).await;
        assert_eq!(desktop.shown(), [words("High alert", "Device down")]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_worse_than_every_one_shown_by_itself_does_not_wait_for_the_gap() {
        let desktop = Desktop::start().await;
        desktop.builtin(json!({"min_severity": "info"})).await;
        let second = Duration::from_secs(1);
        let shown_by = async |severity: &str| {
            desktop.raise(severity, json!({})).await;
            desktop.shown()
        };
        let of = |severity: &str| [words(&format!("{severity} alert"), "Device down")];

        // An access point, two more, and then what they all hang on.
        assert_eq!(shown_by("medium").await, of("Medium"));
        tokio::time::sleep(second).await;
        assert_eq!(shown_by("medium").await, [], "no worse: counted");
        assert_eq!(shown_by("low").await, []);
        assert_eq!(shown_by("critical").await, of("Critical"));
        // Worse than the first, and not than the worst.
        assert_eq!(shown_by("high").await, []);
        assert_eq!(shown_by("critical").await, []);

        // The others are counted without it, and when they were due: ten
        // seconds after the first.
        tokio::time::sleep(second * 8).await;
        assert_eq!(desktop.shown(), []);
        tokio::time::sleep(second).await;
        assert_eq!(
            desktop.shown(),
            [words("Nocturne", "4 more alerts need attention")]
        );
        // And the storm goes on: the critical one has been told.
        assert_eq!(shown_by("critical").await, []);
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(desktop.shown().len(), 1);

        // Nothing came for a gap. The next is the first again, whatever it
        // is, and one worse than it is told at once.
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(shown_by("low").await, of("Low"));
        assert_eq!(shown_by("high").await, of("High"));

        // A count names no severity: after one, worse is still told at once.
        assert_eq!(shown_by("high").await, []);
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(
            desktop.shown(),
            [words("Nocturne", "1 more alert needs attention")]
        );
        assert_eq!(shown_by("critical").await, of("Critical"));
    }

    /// A severity of an engine newer than this build is not the worst of all.
    #[test]
    fn severities_rank_as_the_page_ranks_them() {
        let ranks = ["critical", "high", "medium", "low", "info", "dire"].map(rank);
        assert_eq!(ranks, [0, 1, 2, 3, 4, 5]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_dealt_with_inside_the_gap_is_not_in_its_summary() {
        let desktop = Desktop::start().await;
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown().len(), 1);
        let mut held = Vec::new();
        for link in 0..5 {
            let key = json!({"dedup_key": format!("link.{link}")});
            held.push(desktop.raise("critical", key).await["id"].clone());
        }

        // One link came back, somebody took the second and put the third
        // off. The fourth is seen again, which makes it no more than one.
        for (method, params) in [
            ("alerts.resolve", json!({"id": held[0]})),
            ("alerts.ack", json!({"id": held[1], "note": "on it"})),
            ("alerts.snooze", json!({"id": held[2], "minutes": 30})),
        ] {
            desktop.rpc(method, params).await;
        }
        desktop
            .raise("critical", json!({"dedup_key": "link.3"}))
            .await;
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(
            desktop.shown(),
            [words("Nocturne", "2 more alerts need attention")]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_in_the_summary_is_one_alert_however_often_it_is_heard_of() {
        let (mut notices, window, _events) = by_hand().await;
        let at = wall_clock_ms();
        let firing = |id: &str, notification: Option<&str>, snoozed_until: Option<i64>| Event {
            topic: "alerts.changed".into(),
            payload: json!({"notification": notification, "alert": {
                "id": id, "severity": "critical", "state": "firing", "rule_name": "Device down",
                "snoozed_until": snoozed_until, "screens": [crate::testing::BUILTIN],
            }}),
            at,
        };
        notices.hear(firing("core", Some("firing"), None)).await;
        assert_eq!(window.shown().len(), 1);
        notices.hear(firing("link", Some("firing"), None)).await;
        notices.hear(firing("link", Some("firing"), None)).await;
        // Seen again after somebody's snooze of it ran out: it rings.
        notices.hear(firing("link", None, Some(at - 1))).await;
        notices.gap_over().await;
        assert_eq!(
            window.shown(),
            [words("Nocturne", "1 more alert needs attention")]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_summary_is_decided_when_it_is_due_not_when_its_alerts_came() {
        let desktop = Desktop::start().await;
        // Two come while the person is away; before the gap ends the person
        // is at the window, which lists them.
        desktop.raise("critical", json!({})).await;
        desktop.raise("critical", json!({})).await;
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown().len(), 1);
        desktop.window.focus(true);
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(desktop.shown(), []);

        // And a channel told to be quiet inside the gap is quiet at its end.
        desktop.window.focus(false);
        desktop.raise("critical", json!({})).await;
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown().len(), 1);
        desktop
            .builtin(json!({"screen": {"system_notification": "never"}}))
            .await;
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(desktop.shown(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn a_screen_channel_test_shows_a_notification_that_says_it_is_a_test_even_in_front() {
        let desktop = Desktop::start().await;
        let test = words(
            "Nocturne test notification",
            "A test of the screen channel Nocturne screens. No device is in trouble.",
        );
        let press = async || {
            let id = json!({"id": crate::testing::BUILTIN});
            desktop.rpc("notify.channels.test", id).await;
            settle().await;
        };
        // Whoever pressed Test is looking at the window. The channel is
        // switched off, which a test of it does not mind.
        desktop.window.focus(true);
        desktop.builtin(json!({"enabled": false})).await;
        press().await;
        assert_eq!(desktop.shown(), std::slice::from_ref(&test));
        press().await;
        assert_eq!(desktop.shown(), [], "pressed twice, shown once");
        tokio::time::sleep(MIN_GAP).await;
        assert_eq!(desktop.shown(), [], "and not counted: it is only a test");

        // An alert just before a test, or just after one, keeps its own
        // words: the two have a gap each.
        desktop.window.focus(false);
        desktop.builtin(json!({"enabled": true})).await;
        desktop.raise("critical", json!({})).await;
        press().await;
        assert_eq!(
            desktop.shown(),
            [words("Critical alert", "Device down"), test]
        );
        tokio::time::sleep(MIN_GAP).await;
        press().await;
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown().len(), 2);
        assert_eq!(
            desktop.window.asked().len(),
            2,
            "the two alerts asked for attention, and no test did"
        );

        tokio::time::sleep(MIN_GAP).await;
        desktop
            .builtin(json!({"screen": {"system_notification": "never"}}))
            .await;
        press().await;
        assert_eq!(desktop.shown(), [], "never is also for a test");
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_on_a_channel_the_shell_has_not_read_yet_is_decided_after_reading_the_channels()
     {
        let (mut notices, window, mut events) = by_hand().await;
        let app = notices.channels.app.clone();
        save_builtin(&app, json!({"min_severity": "critical"})).await;
        let night = add_channel(
            &app,
            "Night shift",
            json!({"min_severity": "medium", "screen": {"system_notification": "always", "include_title": true}}),
        )
        .await;
        let alert = raise(&app, "medium", json!({})).await;
        assert_eq!(alert["screens"], json!([night]));

        // The engine says that a channel is new after it has stored it, so
        // the alert can be here first: only the alert is heard of.
        while let Ok(event) = events.try_recv() {
            if event.topic == "alerts.changed" {
                notices.hear(event).await;
            }
        }
        // With what that channel says: also in front, and with the title.
        assert_eq!(
            window.shown(),
            [words("Medium alert", "CORE-SW1 is not answering")]
        );
        assert_eq!(window.asked().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_just_saved_holds_for_the_very_next_alert() {
        let desktop = Desktop::start().await;
        // The save and the alert are both on their way before the shell runs.
        save_builtin(
            &desktop.app,
            json!({"screen": {"system_notification": "never"}}),
        )
        .await;
        raise(&desktop.app, "critical", json!({})).await;
        settle().await;
        assert_eq!(desktop.shown(), []);

        save_builtin(&desktop.app, json!({"screen": {"include_title": true}})).await;
        raise(&desktop.app, "critical", json!({})).await;
        settle().await;
        assert_eq!(
            desktop.shown(),
            [words("Critical alert", "CORE-SW1 is not answering")]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_edit_of_a_channel_among_events_the_shell_missed_holds_for_the_next_alert() {
        let desktop = Desktop::start().await;
        // Changed in the store alone: what the shell hears of it is that it
        // has missed something.
        let store = desktop.app.store();
        let id = crate::testing::BUILTIN;
        let mut channel: Value = store.require("monitor_screens", id, "channel").unwrap();
        channel["screen"]["system_notification"] = json!("never");
        store.put("monitor_screens", id, &channel).unwrap();
        crate::testing::flood(&desktop.app);
        settle().await;
        desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown(), []);
    }

    /// A list that cannot be read is not a list without channels: an outage
    /// the engine announced on a screen must not be kept from the person
    /// because of a broken record next to it.
    #[tokio::test(start_paused = true)]
    async fn channels_that_cannot_be_read_do_not_silence_an_announced_alert() {
        let (mut notices, window, mut events) = by_hand().await;
        let app = notices.channels.app.clone();
        // One webhook no version of the engine can read, and the whole
        // answer is an error.
        app.store()
            .put(
                "monitor_channels",
                "broken",
                &json!({"id": "broken", "kind": "carrier pigeon"}),
            )
            .unwrap();
        let refused = app.rpc("notify.channels.list", json!({})).await;
        refused.expect_err("the list cannot be read");

        // What was read before is still what the shell goes by.
        window.focus(true);
        let alert = raise(&app, "critical", json!({})).await;
        assert_eq!(alert["screens"], json!([crate::testing::BUILTIN]));
        hear_all(&mut notices, &mut events).await;
        assert_eq!(window.shown(), [], "the channel says: only while away");
        window.focus(false);
        raise(&app, "critical", json!({})).await;
        hear_all(&mut notices, &mut events).await;
        let down = [words("Critical alert", "Device down")];
        assert_eq!(window.shown(), down);

        // And with nothing read at all, it is shown as a new channel would
        // show it: while the window is away, naming nothing.
        let mut notices = Notices::new(app.clone(), "Nocturne".into(), window.clone());
        assert!(notices.channels.read().await, "monitoring is there");
        raise(&app, "critical", json!({})).await;
        hear_all(&mut notices, &mut events).await;
        assert_eq!(window.shown(), down);
        assert_eq!(window.asked().len(), 2);

        // Once it can be read, what the channel says counts again — but a
        // store in trouble is not asked once for every alert of a burst.
        app.store().delete("monitor_channels", "broken").unwrap();
        save_builtin(&app, json!({"screen": {"system_notification": "never"}})).await;
        raise(&app, "critical", json!({})).await;
        hear_all(&mut notices, &mut events).await;
        assert!(notices.channels.failed.is_some(), "asked again at once");
        tokio::time::sleep(MIN_GAP).await;
        raise(&app, "critical", json!({})).await;
        hear_all(&mut notices, &mut events).await;
        assert_eq!(window.shown(), []);
    }

    /// Nor does a panic in the engine, which would otherwise be the end of
    /// every notification until Nocturne is started again.
    #[tokio::test(start_paused = true)]
    async fn a_channel_list_the_engine_died_over_does_not_end_the_notifications() {
        let mut builder = nocturne_app::AppBuilder::new(AppConfig::in_memory()).unwrap();
        builder.router.add(
            "notify.channels.list",
            |_: App, _: nocturne_app::NoParams| async {
                panic!("a fault in the engine");
                #[allow(unreachable_code)]
                Ok(Value::Null)
            },
        );
        let app = builder.build();
        let window = Arc::new(FakeWindow::default());
        tokio::spawn(watch(&app, "Nocturne".into(), window.clone()));
        settle().await;
        app.publish(
            "alerts.changed",
            &json!({"notification": "firing", "alert": {
                "id": "a", "severity": "critical", "state": "firing",
                "rule_name": "Device down", "screens": [crate::testing::BUILTIN],
            }}),
        );
        settle().await;
        assert_eq!(window.shown(), [words("Critical alert", "Device down")]);
        assert_eq!(window.asked().len(), 1);
    }

    #[tokio::test]
    async fn a_build_without_monitoring_has_nothing_to_announce() {
        let app = without_monitoring();
        let window = Arc::new(FakeWindow::default());
        // It ends by itself, rather than waiting for what cannot come.
        tokio::time::timeout(
            Duration::from_secs(5),
            watch(&app, "Nocturne".into(), window),
        )
        .await
        .expect("the shell stops listening when there is nothing to listen for");
    }

    // --------------------------------------- which change is the firing notice

    /// The shell's part driven by hand: an engine, the notices with the
    /// channels read once, and the events that have not been heard yet.
    async fn by_hand() -> (
        Notices<Arc<FakeWindow>>,
        Arc<FakeWindow>,
        tokio::sync::broadcast::Receiver<Event>,
    ) {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        let events = app.subscribe();
        let window = Arc::new(FakeWindow::default());
        let mut notices = Notices::new(app, "Nocturne".into(), window.clone());
        assert!(notices.channels.read().await);
        (notices, window, events)
    }

    /// Everything published since the last call, in order.
    async fn hear_all(
        notices: &mut Notices<Arc<FakeWindow>>,
        events: &mut tokio::sync::broadcast::Receiver<Event>,
    ) {
        while let Ok(event) = events.try_recv() {
            notices.hear(event).await;
        }
    }

    /// What each change to an alert since the last call said about a notice.
    fn alert_changes(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<Value> {
        let mut said = Vec::new();
        while let Ok(event) = events.try_recv() {
            if event.topic == "alerts.changed" {
                said.push(event.payload["notification"].clone());
            }
        }
        said
    }

    fn wall_clock_ms() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("the clock is past 1970")
            .as_millis() as i64
    }

    /// A window that is open now and covers everything.
    async fn open_maintenance_window(app: &App) -> Value {
        let now = wall_clock_ms();
        let window =
            json!({"name": "Planned work", "starts_at": now - 60_000, "ends_at": now + 3_600_000});
        rpc(app, "maintenance.save", window).await["id"].clone()
    }

    /// The same outage each time: one alert, seen again.
    fn outage() -> Value {
        json!({"dedup_key": "core-sw1.down"})
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_raised_inside_a_maintenance_window_is_not_announced_until_the_window_is_gone()
    {
        let desktop = Desktop::start().await;
        let mut events = desktop.app.subscribe();

        let window = open_maintenance_window(&desktop.app).await;
        let alert = desktop.raise("critical", outage()).await;
        // What the test stands on: the engine did hold this one back.
        assert_eq!(alert["muted_by_maintenance"], true);
        assert_eq!(alert["state"], "firing");
        assert_eq!(alert_changes(&mut events), [Value::Null]);
        assert_eq!(
            desktop.shown(),
            [],
            "the channels were told nothing about this alert, and neither is the person"
        );

        // The window goes; the outage is still on. The next sighting is the
        // one the engine announces, and it is not the alert's first.
        desktop
            .rpc("maintenance.delete", json!({"id": window}))
            .await;
        let alert = desktop.raise("critical", outage()).await;
        assert!(alert["count"].as_u64() >= Some(2), "{alert}");
        assert_eq!(
            desktop.shown(),
            [words("Critical alert", "Device down")],
            "the notice that was held back is shown when the engine sends it"
        );

        // Seen again a while later: counted, and not announced twice.
        tokio::time::sleep(MIN_GAP).await;
        desktop.raise("critical", outage()).await;
        assert_eq!(desktop.shown(), []);
    }

    #[tokio::test(start_paused = true)]
    async fn a_snoozed_alert_is_not_announced_and_snoozing_one_is_not_news() {
        let desktop = Desktop::start().await;

        // Raised where nobody is told, so that its notice is still owed.
        let window = open_maintenance_window(&desktop.app).await;
        let alert = desktop.raise("critical", outage()).await;
        let id = alert["id"].clone();
        desktop
            .rpc("alerts.snooze", json!({"id": id, "minutes": 60}))
            .await;
        desktop
            .rpc("maintenance.delete", json!({"id": window}))
            .await;
        let alert = desktop.raise("critical", outage()).await;
        assert!(alert["snoozed_until"].as_i64() > Some(wall_clock_ms()));
        assert_eq!(alert["muted_by_maintenance"], false);
        assert_eq!(desktop.shown(), [], "raised, snoozed, seen again");

        // The snooze is cancelled: still nothing for the click itself, and
        // then the notice at the sighting the engine announces.
        desktop
            .rpc("alerts.snooze", json!({"id": id, "minutes": 0}))
            .await;
        settle().await;
        assert_eq!(
            desktop.shown(),
            [],
            "cancelling a snooze is somebody clicking, not an outage"
        );
        desktop.raise("critical", outage()).await;
        assert_eq!(desktop.shown(), [words("Critical alert", "Device down")]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_alert_is_announced_once_and_not_again_when_somebody_snoozes_it() {
        let desktop = Desktop::start().await;
        let alert = desktop.raise("critical", json!({})).await;
        assert_eq!(desktop.shown().len(), 1);
        let id = alert["id"].clone();
        for (method, params) in [
            ("alerts.snooze", json!({"id": id, "minutes": 5})),
            ("alerts.ack", json!({"id": id, "note": "on it"})),
            // The incident closing is not an interruption either.
            ("alerts.resolve", json!({"id": id})),
        ] {
            tokio::time::sleep(MIN_GAP).await;
            desktop.rpc(method, params).await;
            settle().await;
            assert_eq!(desktop.shown(), [], "{method}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_event_that_announces_nothing_is_not_guessed_at() {
        let (mut notices, window, _events) = by_hand().await;
        let screens = json!([crate::testing::BUILTIN]);
        for payload in [
            // Firing, and nothing about a notice.
            json!({"alert": {"id": "a", "severity": "critical", "state": "firing", "screens": screens}}),
            // A notice about no alert, about something that is none, and an
            // event that is not about one.
            json!({"notification": "firing"}),
            json!({"notification": "firing", "alert": 7}),
            json!({"cleared": 3}),
        ] {
            let event = Event {
                topic: "alerts.changed".into(),
                payload: payload.clone(),
                at: wall_clock_ms(),
            };
            notices.hear(event).await;
            assert_eq!(window.shown(), [], "{payload}");
            assert_eq!(window.asked(), [], "{payload}");
        }
    }

    // ----------------------------------------------------- the stream, the click

    /// The notifications come from the engine's own event stream. They used
    /// to come from the channel the windows listen on, which a script in the
    /// page could write to as well: one `emit` and the shell announced an
    /// outage nobody had seen.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_alert_the_engine_raises_reaches_the_person_while_the_window_is_away() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        let window = Arc::new(FakeWindow::default());
        let watcher = tokio::spawn(watch(&app, "Nocturne".into(), window.clone()));

        raise(&app, "critical", json!({})).await;
        let shown = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let shown = window.shown();
                if !shown.is_empty() {
                    return shown;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the alert became a notification");
        assert_eq!(shown, [words("Critical alert", "Device down")]);

        app.shutdown();
        tokio::time::timeout(Duration::from_secs(5), watcher)
            .await
            .expect("watching stops with the engine")
            .unwrap();
    }

    #[test]
    fn a_click_on_a_notification_brings_the_window_forward() {
        // `tap` is what the plugin reports for a click on the notification
        // itself, on every platform; nothing else is offered on one.
        assert!(brings_the_window_forward("tap"));
        assert!(!brings_the_window_forward("dismiss"));
    }

    /// A notification shown before a click handler exists reports nothing
    /// (`tauri-plugin-notification`, `Notification::on_action`), and on most
    /// Linux notification servers and on Windows a click on one then does
    /// nothing at all. Read from the source, because only a notification
    /// server can click.
    #[test]
    fn clicks_are_listened_for_before_the_first_notification_can_be_shown() {
        let shell = include_str!("lib.rs");
        let listened = shell
            .find(".on_action(")
            .expect("the shell does not listen for clicks on its notifications");
        let watched = shell
            .find("notify::watch(")
            .expect("the shell does not turn alerts into notifications");
        assert!(listened < watched);
        // A handler that is there and does nothing passes the order check,
        // and the click is lost just the same.
        let handler = &shell[listened..watched];
        for needed in ["brings_the_window_forward(", "bring_forward("] {
            assert!(
                handler.contains(needed),
                "a click on a notification no longer does `{needed}`:\n{handler}"
            );
        }
    }

    /// The tests here ask a window that writes down what is done to it. That
    /// the real one shows and asks what it is given is read from the source,
    /// because it takes a desktop to see it.
    #[test]
    fn the_programs_own_window_shows_and_asks_what_it_is_given() {
        let shell = include_str!("lib.rs");
        let from = shell
            .find("impl notify::Window for MainWindow {")
            .expect("the main window is what the alerts are shown on");
        let to = from + shell[from..].find("\n}").expect("an implementation ends");
        let window = &shell[from..to];
        for needed in [
            "self.state.attention.focused()",
            ".title(notification.title)",
            ".body(notification.body)",
            ".show()",
            "run_on_main_thread(",
            "state.attention.ask(&window, wanted, heard)",
        ] {
            assert!(
                window.contains(needed),
                "the main window no longer does `{needed}`:\n{window}"
            );
        }
    }

    /// Notifications, attention and the tray say what the engine said and
    /// nothing a script in the page could have made up: the shell listens to
    /// no channel a page can write to, and reads what it shows through the
    /// one door. Read from the source, because a listener added next year
    /// would pass every other test here.
    #[test]
    fn notifications_attention_and_the_tray_read_only_the_engines_own_stream() {
        let sources = [
            ("lib.rs", include_str!("lib.rs")),
            ("notify.rs", include_str!("notify.rs")),
            ("attention.rs", include_str!("attention.rs")),
            ("tray.rs", include_str!("tray.rs")),
        ];
        for (name, source) in sources {
            let code = source
                .split("\nmod tests {")
                .next()
                .expect("a source file has a beginning");
            for listener in ["listen(", "listen_any(", "once(", "once_any(", "Listener"] {
                assert!(
                    !code.contains(listener),
                    "{name} listens to the application's own events (`{listener}`), \
                     which a page can write to"
                );
            }
        }
        // The channel to the windows is written to, in one place.
        let shell = include_str!("lib.rs");
        assert_eq!(shell.matches("events::CHANNEL").count(), 1);
        assert!(shell.contains("emit(events::CHANNEL"));
        // And what the three are driven by is a subscription to the engine.
        for (name, source, driven_by) in [
            ("notify.rs", sources[1].1, "\"notify.channels.list\""),
            ("tray.rs", sources[3].1, "\"alerts.summary\""),
        ] {
            assert!(source.contains("app.subscribe()"), "{name}");
            assert!(source.contains(driven_by), "{name}: {driven_by}");
        }
    }
}
