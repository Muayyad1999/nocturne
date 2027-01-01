//! The connection itself: writes what waits, reads what is there, and looks at
//! the clock.

use std::mem::MaybeUninit;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::{Buf, BytesMut};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};

use super::wire::{Piece, Wire};
use crate::error::Error;

pub(super) trait Io: AsyncRead + AsyncWrite + Send {}
impl<T: AsyncRead + AsyncWrite + Send> Io for T {}

/// What is read at once. TLS hands out no more than this.
const READ: usize = 16 * 1024;

pub(super) struct Link {
    io: Pin<Box<dyn Io>>,
    pub(super) wire: Wire,
    /// What waits to be written.
    pub(super) out: BytesMut,
    unflushed: bool,
    /// Since when somebody waited here and nothing came. The time in which
    /// nobody waited does not count: what came then lies in the connection.
    quiet: Option<Instant>,
    /// When the last bytes arrived.
    pub(super) read_at: Instant,
    pub(super) received: u64,
    ended: bool,
    alarm: Pin<Box<Sleep>>,
}

pub(super) enum Event {
    Piece(Piece),
    /// The moment that was asked for has come.
    Due,
    /// The other side closed the connection, and everything it sent is read.
    Ended,
}

impl Link {
    pub(super) fn new(io: Pin<Box<dyn Io>>) -> Self {
        let now = Instant::now();
        Self {
            io,
            wire: Wire::new(),
            out: BytesMut::new(),
            unflushed: false,
            quiet: None,
            read_at: now,
            received: 0,
            ended: false,
            alarm: Box::pin(tokio::time::sleep_until(now)),
        }
    }

    /// The next thing that happens. [`Error::Silent`] when nothing arrives for
    /// as long as `patience` says, counted from `since` where that is later.
    ///
    /// Loses nothing when whoever waits goes away and comes back.
    pub(super) fn poll(
        &mut self,
        cx: &mut Context<'_>,
        due: Option<Instant>,
        patience: Option<(Duration, Instant)>,
    ) -> Poll<Result<Event, Error>> {
        loop {
            // First, for a stream can come so fast that there is always
            // something to read.
            if due.is_some_and(|due| due <= Instant::now()) {
                return Poll::Ready(Ok(Event::Due));
            }
            self.write(cx);
            if let Some(piece) = self.wire.next()? {
                return Poll::Ready(Ok(Event::Piece(piece)));
            }
            if self.ended {
                return Poll::Ready(Ok(Event::Ended));
            }
            if self.read(cx).is_ready() {
                continue;
            }
            let now = Instant::now();
            let quiet = *self.quiet.get_or_insert(now);
            let enough = patience.map(|(patience, since)| quiet.max(since) + patience);
            if enough.is_some_and(|enough| enough <= now) {
                return Poll::Ready(Err(Error::Silent));
            }
            let Some(wake) = due.into_iter().chain(enough).min() else {
                return Poll::Pending;
            };
            if self.alarm.deadline() != wake || self.alarm.is_elapsed() {
                self.alarm.as_mut().reset(wake);
            }
            if self.alarm.as_mut().poll(cx).is_pending() {
                return Poll::Pending;
            }
        }
    }

    fn read(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let mut space = [MaybeUninit::uninit(); READ];
        let mut space = ReadBuf::uninit(&mut space);
        match self.io.as_mut().poll_read(cx, &mut space) {
            Poll::Ready(Ok(())) if !space.filled().is_empty() => {
                self.wire.push(space.filled());
                self.received += space.filled().len() as u64;
                self.read_at = Instant::now();
                self.quiet = None;
            }
            // Whichever way it ends: a camera that is switched off does not
            // say goodbye.
            Poll::Ready(_) => self.ended = true,
            Poll::Pending => return Poll::Pending,
        }
        Poll::Ready(())
    }

    /// Writes as much as the other side takes. That it takes nothing any more
    /// is seen when reading ends; until then it may still have something to
    /// say.
    fn write(&mut self, cx: &mut Context<'_>) {
        while !self.out.is_empty() {
            match self.io.as_mut().poll_write(cx, &self.out) {
                Poll::Ready(Ok(written)) if written > 0 => {
                    self.out.advance(written);
                    self.unflushed = true;
                }
                Poll::Ready(_) => self.out.clear(),
                Poll::Pending => return,
            }
        }
        if self.unflushed && self.io.as_mut().poll_flush(cx).is_ready() {
            self.unflushed = false;
        }
    }

    /// One attempt to write what waits, for a moment in which nobody can wait
    /// any more.
    pub(super) fn write_now(&mut self) {
        self.write(&mut Context::from_waker(std::task::Waker::noop()));
    }

    pub(super) fn ended(&self) -> bool {
        self.ended
    }
}
