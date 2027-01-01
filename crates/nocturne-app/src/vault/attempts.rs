//! One password at a time, and slower after each wrong one.
//!
//! Checking a password costs a key derivation that is slow on purpose, but
//! only as slow as one processor: thirty-two requests at once would try
//! thirty-two passwords in the time of one. So every password that is tried
//! on the vault takes a turn here, whichever method it came through, and a
//! wrong one pushes the next turn back.
//!
//! What is pushed back is the *next* check, not the answer to this one. Somebody
//! who mistyped is told at once and usually needs longer than the wait to type
//! it again; somebody who guesses is held to a few tries a minute, and gains
//! nothing by hanging up on an answer that is slow to come.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use crate::error::{AppError, AppResult};

/// How many may be in here at once: one being checked, and a few who wait.
/// More than that is no person with an interface.
const PLACES: usize = 4;

/// Wrong tries that cost nothing but the derivation: a slip, Caps Lock, the
/// password of something else.
const FREE: u32 = 2;

/// The longest wait between two checks.
const LONGEST: Duration = Duration::from_secs(10);

/// After this long without a wrong try the count starts again, so that what
/// somebody mistyped yesterday does not slow them down today. Far longer than
/// [`LONGEST`], so waiting for it is no way to try more in the same time.
const FORGIVEN_AFTER: Duration = Duration::from_secs(5 * 60);

/// How long after the `wrong`th wrong try in a row the next one is looked at:
/// nothing, nothing, 1 s, 2 s, 4 s, 8 s and then 10 s each time.
fn pause(wrong: u32) -> Duration {
    match wrong.checked_sub(FREE + 1) {
        None => Duration::ZERO,
        Some(doublings) => Duration::from_secs(1 << doublings.min(4)).min(LONGEST),
    }
}

#[derive(Default)]
struct Streak {
    /// Wrong tries in a row.
    wrong: u32,
    /// When the last of them was.
    last: Option<Instant>,
}

pub(crate) struct Attempts {
    streak: Arc<Mutex<Streak>>,
    places: Arc<Semaphore>,
}

impl Default for Attempts {
    fn default() -> Self {
        Attempts {
            streak: Arc::new(Mutex::new(Streak::default())),
            places: Arc::new(Semaphore::new(PLACES)),
        }
    }
}

impl Attempts {
    /// Wait for a turn at checking a password. Nobody else has one until the
    /// [`Turn`] is dropped.
    pub async fn turn(&self) -> AppResult<Turn> {
        let place = self.places.clone().try_acquire_owned().map_err(|_| {
            AppError::unavailable(
                "several master passwords are being tried at this moment; wait a little and try again",
            )
            .with_details(json!({"reason": "busy"}))
        })?;
        let mut streak = self.streak.clone().lock_owned().await;
        if let Some(last) = streak.last {
            if last.elapsed() >= FORGIVEN_AFTER {
                *streak = Streak::default();
            } else {
                tokio::time::sleep_until(last + pause(streak.wrong)).await;
            }
        }
        Ok(Turn {
            streak,
            _place: place,
        })
    }
}

/// The right to check one password.
pub(crate) struct Turn {
    streak: OwnedMutexGuard<Streak>,
    _place: OwnedSemaphorePermit,
}

impl Turn {
    /// The password was wrong. Says how long the next one will wait.
    pub fn wrong(&mut self) -> Duration {
        self.streak.wrong = self.streak.wrong.saturating_add(1);
        self.streak.last = Some(Instant::now());
        pause(self.streak.wrong)
    }

    /// The password was right.
    pub fn right(&mut self) {
        *self.streak = Streak::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slip_costs_nothing_and_guessing_costs_more_each_time_up_to_a_limit() {
        let waits: Vec<u64> = (0..=9).map(|wrong| pause(wrong).as_secs()).collect();
        assert_eq!(waits, [0, 0, 0, 1, 2, 4, 8, 10, 10, 10]);
        assert_eq!(pause(u32::MAX), LONGEST);
    }

    #[tokio::test(start_paused = true)]
    async fn the_next_try_waits_out_what_the_last_wrong_ones_cost() {
        let attempts = Attempts::default();
        let started = Instant::now();
        let mut looked_at = Vec::new();
        for _ in 0..6 {
            let mut turn = attempts.turn().await.unwrap();
            looked_at.push(started.elapsed().as_secs());
            turn.wrong();
        }
        assert_eq!(looked_at, [0, 0, 0, 1, 3, 7]);

        // The right one is a turn like any other, and wipes the slate.
        attempts.turn().await.unwrap().right();
        assert_eq!(started.elapsed().as_secs(), 15);
        let again = Instant::now();
        attempts.turn().await.unwrap().wrong();
        attempts.turn().await.unwrap();
        assert_eq!(again.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn time_already_spent_typing_is_not_waited_again_and_old_slips_are_forgiven() {
        let attempts = Attempts::default();
        for _ in 0..5 {
            attempts.turn().await.unwrap().wrong();
        }
        // Four seconds are due; three went by over the keyboard.
        tokio::time::advance(Duration::from_secs(3)).await;
        let before = Instant::now();
        attempts.turn().await.unwrap().wrong();
        assert_eq!(before.elapsed().as_secs(), 1);

        tokio::time::advance(FORGIVEN_AFTER).await;
        let next_day = Instant::now();
        for _ in 0..3 {
            attempts.turn().await.unwrap().wrong();
        }
        assert_eq!(next_day.elapsed(), Duration::ZERO, "the count began again");
    }

    #[tokio::test(start_paused = true)]
    async fn passwords_are_looked_at_one_after_the_other_and_a_crowd_is_sent_away() {
        let attempts = Attempts::default();
        let first = attempts.turn().await.unwrap();
        let mut waiting: Vec<_> = (0..3).map(|_| Box::pin(attempts.turn())).collect();
        for turn in &mut waiting {
            assert!(
                futures::poll!(turn.as_mut()).is_pending(),
                "it waits while another is looked at"
            );
        }
        // Within a time limit, because one let in would wait here for ever.
        let sent_away = tokio::time::timeout(LONGEST, attempts.turn())
            .await
            .expect("an answer at once")
            .err()
            .expect("no room for a fifth");
        assert_eq!(sent_away.code, "unavailable");
        assert_eq!(sent_away.details.unwrap()["reason"], "busy");

        // One who stops waiting makes room, and the rest get their turns.
        drop(waiting.pop());
        drop(first);
        for turn in waiting {
            turn.await.unwrap();
        }
        attempts.turn().await.unwrap();
    }
}
