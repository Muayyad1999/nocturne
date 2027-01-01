//! A line on which output stops for a while, at any byte there is.

use std::collections::VecDeque;
use std::time::Duration;

use async_trait::async_trait;
use nocturne_drivers::session::Channel;
use tokio::time::Instant;

/// What a console says, held up on the way: of everything it ever sends, the
/// bytes up to a stop arrive as they come and the rest a pause later. A slow
/// radio link, a lost packet and a busy router all look like this.
pub struct Line<C> {
    console: C,
    /// How many bytes are through, and for how long the next one is not. In
    /// order.
    stops: VecDeque<(usize, Duration)>,
    /// At most this many bytes arrive at a time.
    piece: usize,
    passed: usize,
    waiting: Vec<u8>,
    resumes: Option<Instant>,
}

impl<C: Channel> Line<C> {
    pub fn stopping(console: C, at: usize, pause: Duration) -> Line<C> {
        Line::stopping_often(console, [(at, pause)])
    }

    pub fn stopping_often(
        console: C,
        stops: impl IntoIterator<Item = (usize, Duration)>,
    ) -> Line<C> {
        Line {
            console,
            stops: stops.into_iter().collect(),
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
            ..Line::stopping_often(console, [])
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
        while let Some((_, pause)) = self.stops.front().filter(|(at, _)| *at <= self.passed) {
            let resumes = *self.resumes.get_or_insert_with(|| Instant::now() + *pause);
            tokio::time::sleep_until(resumes).await;
            self.resumes = None;
            self.stops.pop_front();
        }
        let mut count = self.waiting.len().min(self.piece);
        if let Some((at, _)) = self.stops.front() {
            count = count.min(at - self.passed);
        }
        self.passed += count;
        Ok(Some(self.waiting.drain(..count).collect()))
    }
}
