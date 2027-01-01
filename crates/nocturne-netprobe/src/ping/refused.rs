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

/// How long the program is not asked again about the same address. An echo that gets out where
/// none did ends it at once, for every address; the time is for what does not show by itself, a
/// host that has become reachable and answers with more than it was sent.
const KEPT: Duration = Duration::from_secs(5 * 60);
/// So often in a row the program has to have said it. Once may be chance: a host that was away
/// for a moment between the two questions. What it says cannot tell them apart, because Windows
/// says it in its own language.
const SURE: u32 = 2;
/// More addresses than anybody watches at once. Past that the program is asked each time.
const MOST: usize = 10_000;

/// To where, and from which address where one was chosen: a firewall may judge by either.
type Path = (IpAddr, Option<IpAddr>);

/// The echoes the `ping` program did not bring out either.
#[derive(Default)]
pub(super) struct Refused {
    said: Mutex<HashMap<Path, Said>>,
}

#[derive(Clone, Copy)]
struct Said {
    times: u32,
    last: Instant,
}

impl Said {
    fn holds(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last) < KEPT
    }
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
        let answered = program.await;
        match &answered {
            Ok(_) | Err(ProbeError::Timeout) => self.forget(echo),
            Err(ProbeError::Permission(_) | ProbeError::Unreachable(_)) if refused => {
                self.keep(path, Instant::now());
            }
            // Not asked at all, or not understood.
            Err(_) => {}
        }
        answered.map_err(|_| unclear)
    }

    /// An echo got out. Where it had been refused, the firewall has changed, and what is
    /// remembered of every other address is as old as that.
    pub(super) fn forget(&self, echo: &Echo) {
        let mut all = self.lock();
        let was = all.remove(&(echo.target, echo.source));
        if was.is_some_and(|said| said.times >= SURE) {
            all.clear();
        }
    }

    fn knows(&self, path: Path, now: Instant) -> bool {
        self.lock()
            .get(&path)
            .is_some_and(|said| said.times >= SURE && said.holds(now))
    }

    fn keep(&self, path: Path, now: Instant) {
        let mut all = self.lock();
        if all.len() >= MOST {
            all.retain(|_, said| said.holds(now));
        }
        if all.len() < MOST || all.contains_key(&path) {
            let said = all.entry(path).or_insert(Said {
                times: 0,
                last: now,
            });
            said.times += 1;
            said.last = now;
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Path, Said>> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::ping::{Method, Pinger};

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
        // In English Windows is understood; in any other language its sentence is only passed on.
        let languages: [fn() -> ProbeError; 2] = [
            || ProbeError::Permission("general failure".into()),
            || ProbeError::Unreachable("Allgemeiner Fehler".into()),
        ];
        for said in languages {
            let refused = Refused::default();
            let started = Cell::new(0);
            let program = || async {
                started.set(started.get() + 1);
                Err(said())
            };
            // Five minutes of monitoring: three echoes a minute to each device.
            let devices: Vec<Echo> = (1..=240)
                .map(|last| echo_to(&format!("10.0.0.{last}")))
                .collect();
            for _ in 0..15 {
                for echo in &devices {
                    let answer = refused.settled(echo, refusal(), program()).await;
                    assert_eq!(answer.unwrap_err().to_string(), refusal().to_string());
                }
            }
            assert_eq!(started.get(), 480, "twice for each address");

            // Another source is another question for a firewall.
            let elsewhere = Echo {
                source: Some("10.9.9.9".parse().unwrap()),
                ..devices[0]
            };
            let _ = refused.settled(&elsewhere, refusal(), program()).await;
            assert_eq!(started.get(), 481);

            // One that gets out and always did says nothing of the others.
            refused.forget(&echo_to("10.0.9.9"));
            let _ = refused.settled(&devices[1], refusal(), program()).await;
            assert_eq!(started.get(), 481);
            // One that gets out where none did: the rule is gone, so all are asked again.
            refused.forget(&devices[0]);
            let _ = refused.settled(&devices[0], refusal(), program()).await;
            let _ = refused.settled(&devices[1], refusal(), program()).await;
            assert_eq!(started.get(), 483);

            // A reply that did arrive is no refusal, whatever was known before it.
            let arrived = ProbeError::protocol("more data than the echo request carried");
            let answer = refused
                .settled(&devices[1], arrived, async { Ok(reply()) })
                .await;
            assert_eq!(answer.unwrap(), reply());
        }
    }

    #[tokio::test]
    async fn a_host_that_was_away_for_a_moment_is_asked_again() {
        let echo = echo_to("192.0.2.1");
        let away = || async { Err(ProbeError::Unreachable("host unreachable".into())) };
        for between in [Ok(reply()), Err(ProbeError::Timeout)] {
            let refused = Refused::default();
            // It sends more back than it was sent, so Windows calls every reply a failure.
            let _ = refused.settled(&echo, refusal(), away()).await;
            let _ = refused.settled(&echo, refusal(), async { between }).await;
            let _ = refused.settled(&echo, refusal(), away()).await;
            let answer = refused
                .settled(&echo, refusal(), async { Ok(reply()) })
                .await;
            assert!(answer.is_ok(), "{answer:?}");
        }
    }

    #[tokio::test]
    async fn an_echo_that_gets_out_ends_what_was_remembered() {
        let pinger = Pinger::new();
        if pinger.method() == Method::SystemCommand {
            eprintln!("skipping: only the ping program is open to this process");
            return;
        }
        let refused = &pinger.inner.refused;
        let here: IpAddr = "127.0.0.1".parse().unwrap();
        for _ in 0..SURE {
            refused.keep((here, None), Instant::now());
        }
        assert!(refused.knows((here, None), Instant::now()));
        let reply = pinger.ping_once(here, Duration::from_secs(2), 32).await;
        assert!(reply.is_ok(), "{reply:?}");
        assert!(!refused.knows((here, None), Instant::now()));
    }

    #[test]
    fn what_is_remembered_ends_and_has_a_bound() {
        let refused = Refused::default();
        let now = Instant::now();
        let path = |index: u32| (IpAddr::from(index.to_be_bytes()), None);
        refused.keep(path(1), now);
        assert!(!refused.knows(path(1), now));
        refused.keep(path(1), now);
        assert!(refused.knows(path(1), now + KEPT - Duration::from_secs(1)));
        assert!(!refused.knows(path(1), now + KEPT));
        // The program is asked again then, and once is enough to go on.
        refused.keep(path(1), now + KEPT);
        assert!(refused.knows(path(1), now + KEPT));

        for index in 2..=MOST as u32 + 5 {
            refused.keep(path(index), now);
        }
        assert_eq!(refused.lock().len(), MOST);
        // Those whose time is over make room.
        refused.keep(path(u32::MAX), now + KEPT);
        assert!(refused.lock().contains_key(&path(u32::MAX)));
        assert_eq!(refused.lock().len(), 2);
    }
}
