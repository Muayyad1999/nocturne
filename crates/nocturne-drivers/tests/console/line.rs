//! A line on which output stops for a while, at any byte there is.

use std::time::Duration;

use async_trait::async_trait;
use nocturne_drivers::session::Channel;
use tokio::time::Instant;

/// What a console says, held up once: of everything it ever sends, the bytes
/// up to `at` arrive as they come and the rest `pause` later. A slow radio
/// link, a lost packet and a busy router all look like this.
pub struct Line<C> {
    console: C,
    at: usize,
    pause: Duration,
    /// At most this many bytes arrive at a time.
    piece: usize,
    passed: usize,
    waiting: Vec<u8>,
    resumes: Option<Instant>,
}

impl<C: Channel> Line<C> {
    pub fn stopping(console: C, at: usize, pause: Duration) -> Line<C> {
        Line {
            console,
            at,
            pause,
            piece: usize::MAX,
            passed: 0,
            waiting: Vec::new(),
            resumes: None,
        }
    }

    /// Every byte arrives by itself.
    pub fn dripping(console: C) -> Line<C> {
        Line {
            piece: 1,
            ..Line::stopping(console, usize::MAX, Duration::ZERO)
        }
    }
}

#[async_trait]
impl<C: Channel> Channel for Line<C> {
    async fn send(&mut self, data: &[u8]) -> Result<(), String> {
        self.console.send(data).await
    }

    /// May be given up at any await and called again, as a wait with an end is.
    async fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        if self.waiting.is_empty() {
            let Some(data) = self.console.recv().await? else {
                return Ok(None);
            };
            self.waiting = data;
        }
        if self.passed == self.at {
            let resumes = *self
                .resumes
                .get_or_insert_with(|| Instant::now() + self.pause);
            tokio::time::sleep_until(resumes).await;
        }
        let mut count = self.waiting.len().min(self.piece);
        if self.passed < self.at {
            count = count.min(self.at - self.passed);
        }
        self.passed += count;
        Ok(Some(self.waiting.drain(..count).collect()))
    }
}
