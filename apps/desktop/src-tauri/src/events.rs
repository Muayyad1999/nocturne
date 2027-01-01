//! Forwarding backend events to the windows.
//!
//! Every [`Event`] the backend publishes is emitted to all windows under one
//! name, `nocturne://event`, with the payload the UI expects. The forwarder
//! is written against a trait so it can be tested without a WebView.

use std::panic::AssertUnwindSafe;
use std::time::Duration;

use futures::FutureExt;
use nocturne_suite::{App, Event};
use serde::Serialize;
use tokio::sync::broadcast::{Receiver, error::RecvError};

/// The event name every window listens on.
pub const CHANNEL: &str = "nocturne://event";

/// How long forwarding rests after it died, so that a fault which comes back
/// with every event does not fill the log.
const REST: Duration = Duration::from_secs(1);

/// What a window receives. The same shape the server sends over its
/// WebSocket, so one client works with both.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Payload {
    pub topic: String,
    pub payload: serde_json::Value,
    /// Milliseconds since the epoch.
    pub at: i64,
}

impl From<Event> for Payload {
    fn from(event: Event) -> Self {
        Payload {
            topic: event.topic,
            payload: event.payload,
            at: event.at,
        }
    }
}

/// Somewhere to send events. Implemented by the Tauri application handle.
pub trait Windows: Send + Sync + 'static {
    fn emit(&self, payload: &Payload);
}

/// Read events until the application stops, and emit each one.
///
/// If the forwarder cannot keep up — a burst larger than the channel — the
/// windows are told how many they missed rather than left with a quietly
/// incomplete picture, so the UI can refetch what it shows.
///
/// A panic on the way to the windows — in the toolkit, or in the WebView's
/// bindings — costs the event it came with and no more. The window has no way
/// to see that nobody forwards any longer: it would go on saying "Engine
/// online", and hear of no alert. So forwarding goes on after it, with the
/// same subscription, and the windows are told that they missed something.
pub async fn forward(app: App, windows: impl Windows) {
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    let mut missed = 0;
    loop {
        // Unwinding leaves nothing half done that is used again: the
        // subscription has given the event away, and `missed` counts it.
        let passing = pass_on(&app, &mut events, &windows, &mut missed);
        let Err(panic) = AssertUnwindSafe(passing).catch_unwind().await else {
            return;
        };
        tracing::error!(
            panic = crate::panic_text(panic.as_ref()),
            missed,
            "passing events on to the interface died; it is started again"
        );
        tokio::select! {
            _ = shutdown.cancelled() => return,
            _ = tokio::time::sleep(REST) => {}
        }
    }
}

/// Emit what comes until the application stops. `missed` is how many events
/// the windows have not been given and not been told of; it is left standing
/// when this dies.
async fn pass_on(
    app: &App,
    events: &mut Receiver<Event>,
    windows: &impl Windows,
    missed: &mut u64,
) {
    let shutdown = app.shutdown_token();
    loop {
        if *missed > 0 {
            windows.emit(&Payload {
                topic: "events.lagged".to_string(),
                payload: serde_json::json!({ "missed": *missed }),
                at: now_ms(),
            });
            *missed = 0;
        }
        let received = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            received = events.recv() => received,
        };
        match received {
            Ok(event) => {
                *missed = 1;
                windows.emit(&event.into());
                *missed = 0;
            }
            Err(RecvError::Lagged(behind)) => {
                tracing::warn!(
                    missed = behind,
                    "the interface fell behind the event stream"
                );
                *missed = behind;
            }
            Err(RecvError::Closed) => return,
        }
    }
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nocturne_suite::AppConfig;
    use parking_lot::Mutex;
    use serde_json::json;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::mpsc;

    struct Collect(mpsc::UnboundedSender<Payload>);

    impl Windows for Arc<Collect> {
        fn emit(&self, payload: &Payload) {
            let _ = self.0.send(payload.clone());
        }
    }

    #[tokio::test]
    async fn events_reach_the_windows_in_order_and_stop_at_shutdown() {
        let app = nocturne_suite::start(AppConfig::in_memory()).unwrap();
        // A tokio channel, awaited: a blocking receive would hold the only
        // thread of the test runtime and the forwarder could never be polled.
        let (sender, mut received) = mpsc::unbounded_channel();
        let forwarder = tokio::spawn(forward(app.clone(), Arc::new(Collect(sender))));
        // Subscribing happens inside the task: wait for it before publishing.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        app.publish("one", &serde_json::json!({"n": 1}));
        app.publish("two", &serde_json::json!({"n": 2}));
        async fn next(received: &mut mpsc::UnboundedReceiver<Payload>) -> Payload {
            tokio::time::timeout(std::time::Duration::from_secs(5), received.recv())
                .await
                .expect("an event reaches the windows")
                .expect("the channel is open")
        }
        let first = next(&mut received).await;
        let second = next(&mut received).await;
        assert_eq!(
            (first.topic.as_str(), first.payload["n"].as_i64()),
            ("one", Some(1))
        );
        assert_eq!(second.topic, "two");
        assert!(first.at > 0 && second.at >= first.at);

        app.shutdown();
        tokio::time::timeout(std::time::Duration::from_secs(5), forwarder)
            .await
            .expect("the forwarder stops when the application does")
            .unwrap();
    }

    /// Windows whose toolkit panics as often as it is told to.
    struct Faulty {
        faults: AtomicU32,
        emitted: Mutex<Vec<Payload>>,
    }

    impl Windows for Arc<Faulty> {
        fn emit(&self, payload: &Payload) {
            let left = self.faults.load(Ordering::SeqCst);
            if left > 0 {
                self.faults.store(left - 1, Ordering::SeqCst);
                panic!("the toolkit is broken");
            }
            self.emitted.lock().push(payload.clone());
        }
    }

    impl Faulty {
        /// What was emitted since the last call, as (topic, payload).
        fn emitted(&self) -> Vec<(String, serde_json::Value)> {
            let emitted = std::mem::take(&mut *self.emitted.lock());
            // The page tells the engine's time by every event, the notice of
            // a gap included: one dated in another age sets its clock there.
            for dated in &emitted {
                assert!((now_ms() - dated.at).abs() < 3_600_000, "{dated:?}");
            }
            let pair = |payload: Payload| (payload.topic, payload.payload);
            emitted.into_iter().map(pair).collect()
        }
    }

    /// A window that hears nothing any more looks like one on a quiet night.
    #[tokio::test(start_paused = true)]
    async fn forwarding_that_died_is_started_again_and_the_window_is_told_it_missed_something() {
        // The core alone, which has nothing of its own to announce meanwhile.
        let app = crate::testing::without_monitoring();
        let windows = Arc::new(Faulty {
            faults: AtomicU32::new(0),
            emitted: Mutex::default(),
        });
        let forwarder = tokio::spawn(forward(app.clone(), windows.clone()));
        let (notice, n) = ("events.lagged", |n: u64| json!({ "n": n }));
        let rest = async || tokio::time::sleep(REST * 2).await;
        rest().await;
        windows.emitted();

        // One event is lost. What came after it is not.
        windows.faults.store(1, Ordering::SeqCst);
        app.publish("lost", &n(1));
        app.publish("after", &n(2));
        rest().await;
        assert_eq!(
            windows.emitted(),
            [
                (notice.to_string(), json!({"missed": 1})),
                ("after".to_string(), n(2)),
            ]
        );

        // It dies once more as it says so: the notice is not lost with it.
        windows.faults.store(2, Ordering::SeqCst);
        app.publish("lost", &n(3));
        rest().await;
        rest().await;
        assert_eq!(
            windows.emitted(),
            [(notice.to_string(), json!({"missed": 1}))]
        );

        // And a flood while it rests is missed as a flood always is.
        windows.faults.store(1, Ordering::SeqCst);
        app.publish("lost", &n(4));
        tokio::time::sleep(REST / 2).await;
        crate::testing::flood(&app);
        rest().await;
        let emitted = windows.emitted();
        let told: u64 = emitted
            .iter()
            .filter(|(topic, _)| topic == notice)
            .map(|(_, payload)| payload["missed"].as_u64().expect("a number"))
            .sum();
        let passed = emitted.iter().filter(|(topic, _)| topic != notice).count();
        assert!(told > 1, "{told}");
        assert_eq!(told + passed as u64, 2_001, "every event is accounted for");

        // It still ends with the application, also while it rests.
        windows.faults.store(1, Ordering::SeqCst);
        app.publish("lost", &n(5));
        tokio::time::sleep(REST / 2).await;
        app.shutdown();
        tokio::time::timeout(Duration::from_millis(1), forwarder)
            .await
            .expect("the forwarder stops when the application does")
            .unwrap();
    }
}
