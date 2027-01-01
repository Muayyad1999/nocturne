//! Whether the engine behind the event streams still answers.
//!
//! A heartbeat sent by a socket's own task proves that the socket's task is
//! alive, and a page that believes it goes on saying "online" in front of an
//! engine in which nothing moves any more. So once per interval, for the whole
//! server and not for each stream, the store is asked for nothing at all.
//! Every feature goes through that one lock to do anything: a store that does
//! not answer is an engine from which no alert will come.

use std::time::Duration;

use nocturne_suite::App;
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub(crate) struct Pulse {
    answered: watch::Sender<Instant>,
    /// How old the last answer may be. Generous: a store that is busy with a
    /// long write for some seconds is an ordinary day.
    patience: Duration,
}

impl Pulse {
    /// The engine has just been started, which counts as an answer.
    pub(crate) fn new(patience: Duration) -> Pulse {
        Pulse {
            answered: watch::Sender::new(Instant::now()),
            patience,
        }
    }

    pub(crate) fn beats(&self) -> bool {
        self.answered.borrow().elapsed() < self.patience
    }

    pub(crate) fn patience(&self) -> Duration {
        self.patience
    }

    pub(crate) fn answered(&self) {
        self.answered.send_replace(Instant::now());
    }

    /// Ask the store every `interval` until the server shuts down.
    pub(crate) async fn watch(&self, app: App, interval: Duration, shutdown: CancellationToken) {
        let asking = async {
            loop {
                self.ask(&app).await;
                tokio::time::sleep(interval).await;
            }
        };
        tokio::select! {
            _ = shutdown.cancelled() => {}
            () = asking => {}
        }
    }

    /// One question, however long its answer takes. Never a second one beside
    /// it: each holds a thread for as long as the store is stuck.
    async fn ask(&self, app: &App) {
        let app = app.clone();
        let mut question = tokio::task::spawn_blocking(move || {
            // An error is an answer: the store is there, and says so.
            let _ = app
                .store()
                .with(|connection| connection.query_row("SELECT 1", [], |_| Ok(())));
        });
        let outcome = match tokio::time::timeout(self.patience, &mut question).await {
            Ok(outcome) => outcome,
            Err(_) => {
                tracing::error!(
                    seconds = self.patience.as_secs(),
                    "the engine's store does not answer: event streams fall silent and new ones \
                     are refused until it does"
                );
                let outcome = question.await;
                tracing::info!("the engine's store answers again");
                outcome
            }
        };
        if outcome.is_ok() {
            self.answered();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_good_for_as_long_as_the_patience_lasts() {
        let pulse = Pulse::new(Duration::from_secs(30));
        assert!(pulse.beats());
        tokio::time::advance(Duration::from_secs(29)).await;
        assert!(pulse.beats());
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(!pulse.beats());
        pulse.answered();
        assert!(pulse.beats());
    }
}
