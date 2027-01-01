//! Echoes this machine refuses to send, remembered for a while.
//!
//! Windows has one number for an echo its firewall did not let out and for a reply it could not
//! take. Its `ping` program can tell them apart, but every time it is started costs as much as
//! the other ways were made to save. Behind a firewall that refuses all echoes that would be once
//! for every echo of every device that is watched, so what the program has settled is kept.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::{Echo, PingReply};
use crate::ProbeError;

/// How long the program is not asked again about the same address. An echo that gets out ends it
/// at once; the time is for the one thing that does not show by itself, a host that has become
/// reachable and answers with more than it was sent.
const KEPT: Duration = Duration::from_secs(5 * 60);
/// More addresses than anybody watches at once. Past that the program is asked each time.
const MOST: usize = 10_000;

/// To where, and from which address where one was chosen: a firewall may judge by either.
type Path = (IpAddr, Option<IpAddr>);

/// The echoes the `ping` program could not send either, and when it said so.
#[derive(Default)]
pub(super) struct Refused {
    since: Mutex<HashMap<Path, Instant>>,
}

impl Refused {
    /// What one way could only half tell (`unclear`), settled by `program`: its reply shows that
    /// there was one. Anything else it says is no more than is known already.
    pub(super) async fn settled(
        &self,
        echo: &Echo,
        unclear: ProbeError,
        program: impl Future<Output = Result<PingReply, ProbeError>>,
    ) -> Result<PingReply, ProbeError> {
        let path = (echo.target, echo.source);
        // Any other failure is of a reply that did arrive.
        let refused = matches!(unclear, ProbeError::Permission(_));
        if refused && self.knows(path, Instant::now()) {
            return Err(unclear);
        }
        match program.await {
            Ok(reply) => Ok(reply),
            Err(ProbeError::Permission(_)) if refused => {
                self.keep(path, Instant::now());
                Err(unclear)
            }
            Err(_) => Err(unclear),
        }
    }

    /// An echo got out: whatever held it back is gone.
    pub(super) fn forget(&self, echo: &Echo) {
        self.lock().remove(&(echo.target, echo.source));
    }

    fn knows(&self, path: Path, now: Instant) -> bool {
        self.lock()
            .get(&path)
            .is_some_and(|since| now.saturating_duration_since(*since) < KEPT)
    }

    fn keep(&self, path: Path, now: Instant) {
        let mut since = self.lock();
        if since.len() >= MOST {
            since.retain(|_, since| now.saturating_duration_since(*since) < KEPT);
        }
        if since.len() < MOST {
            since.insert(path, now);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Path, Instant>> {
        self.since.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn echo_to(target: &str) -> Echo {
        Echo {
            target: target.parse().unwrap(),
            timeout: Duration::from_secs(1),
            payload: 56,
            ttl: None,
            source: None,
        }
    }

    fn refusal() -> ProbeError {
        ProbeError::Permission("general failure".into())
    }

    fn reply() -> PingReply {
        PingReply {
            rtt_ms: 1.0,
            ttl: Some(61),
            bytes: 240,
        }
    }

    #[tokio::test]
    async fn a_reply_windows_calls_a_failure_is_still_a_reply() {
        let refused = Refused::default();
        let echo = echo_to("192.0.2.1");
        let answered = refused
            .settled(&echo, refusal(), async { Ok(reply()) })
            .await;
        assert_eq!(answered.unwrap(), reply());
        // The program knows no more, or is not there to be asked: what is known already stays.
        for no_help in [ProbeError::Timeout, ProbeError::unsupported("no program")] {
            let answered = refused
                .settled(&echo, refusal(), async { Err(no_help) })
                .await;
            assert_eq!(
                answered.unwrap_err().to_string(),
                refusal().to_string(),
                "the reason of the way that was asked first"
            );
        }
        // None of that says the echo was refused, so a reply may still come.
        let answered = refused
            .settled(&echo, refusal(), async { Ok(reply()) })
            .await;
        assert!(answered.is_ok(), "{answered:?}");
    }

    #[tokio::test]
    async fn an_echo_a_firewall_refuses_does_not_start_the_program_every_time() {
        let refused = Refused::default();
        let started = Cell::new(0);
        let program = || async {
            started.set(started.get() + 1);
            Err(ProbeError::Permission("transmit failed".into()))
        };
        // A round of monitoring: three echoes a minute to each device.
        let devices: Vec<Echo> = (1..=240)
            .map(|last| echo_to(&format!("10.0.0.{last}")))
            .collect();
        for _ in 0..3 {
            for echo in &devices {
                let answer = refused.settled(echo, refusal(), program()).await;
                assert_eq!(answer.unwrap_err().to_string(), refusal().to_string());
            }
        }
        assert_eq!(started.get(), 240, "once for each address");

        // Another source is another question for a firewall.
        let elsewhere = Echo {
            source: Some("10.9.9.9".parse().unwrap()),
            ..devices[0]
        };
        let _ = refused.settled(&elsewhere, refusal(), program()).await;
        assert_eq!(started.get(), 241);

        // A reply that did arrive is no refusal, whatever was known before it.
        let arrived = ProbeError::protocol("more data than the echo request carried");
        let answer = refused
            .settled(&devices[0], arrived, async { Ok(reply()) })
            .await;
        assert_eq!(answer.unwrap(), reply());

        // One that got out ends it for that address.
        refused.forget(&devices[0]);
        let _ = refused.settled(&devices[0], refusal(), program()).await;
        let _ = refused.settled(&devices[1], refusal(), program()).await;
        assert_eq!(started.get(), 242);
    }

    #[test]
    fn what_is_remembered_ends_and_has_a_bound() {
        let refused = Refused::default();
        let now = Instant::now();
        let path = |index: u32| (IpAddr::from(index.to_be_bytes()), None);
        refused.keep(path(1), now);
        assert!(refused.knows(path(1), now + KEPT - Duration::from_secs(1)));
        assert!(!refused.knows(path(1), now + KEPT));
        assert!(!refused.knows(path(2), now));

        for index in 2..=MOST as u32 + 5 {
            refused.keep(path(index), now);
        }
        assert_eq!(refused.lock().len(), MOST);
        // The old ones make room once their time is over.
        refused.keep(path(u32::MAX), now + KEPT);
        assert!(refused.knows(path(u32::MAX), now + KEPT));
        assert_eq!(refused.lock().len(), 1);
    }
}
