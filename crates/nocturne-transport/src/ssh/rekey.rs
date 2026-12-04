//! When this side of a connection starts a key re-exchange.
//!
//! The side that starts one goes on taking the other side's channel
//! messages until that side's own KEXINIT arrives — they were on the way
//! before it knew — but russh 0.65 takes at most twice its configured window
//! of them and then ends the session ("Pending buffer limit reached"). The
//! other side may have a window in flight on every channel, and the packets'
//! headers on top, so a session that starts a re-exchange while two or more
//! channels can be busy may be ended by it, whatever the server is: OpenSSH
//! as readily as anything else.
//!
//! So a scheduled re-exchange is started only while at most one channel is
//! open: what can then be in flight is a single window, half of what russh
//! takes, headers included unless the server cuts it into packets of under
//! nine bytes each. Until then it waits. russh's own automatic re-keying is
//! off. The server may start one at any time: answering one is not limited
//! this way.
//!
//! Waiting has an end: keys that have carried [`KEY_LIMIT`] are renewed at
//! once, however many channels are open — a session with two busy channels
//! and a server that never re-keys would otherwise use one key for ever.
//! Should russh end the session over it, the session says so (see
//! `describe_session_end`); that is the price of the limit.
//!
//! A channel this side closed is still open as far as the server knows until
//! our CLOSE reaches it, and russh never tells when the server's answer
//! arrives. So after such a close a re-exchange is asked for only once a
//! ping has made the round trip: whatever the server sent on the channel
//! came before the answer to it.

use std::collections::HashSet;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use bytes::Bytes;
use russh::{Channel, ChannelId, ChannelMsg, ChannelReadHalf, ChannelWriteHalf, Limits, client};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::algorithms::CryptoPolicy;
use super::client::DISCONNECT_TIMEOUT;

/// The most one set of keys may carry in either direction, whatever the
/// cipher: what OpenSSH allows a cipher with 8-byte blocks — 3des-cbc,
/// which the legacy set offers — and chacha20-poly1305 (2^27 blocks; it
/// allows 2^32 blocks of 16 bytes, 64 GiB, for AES), and what RFC 4344 §3.2
/// advises for 64-bit block ciphers, for which re-keying every 2^16 blocks
/// "may be too expensive".
pub(crate) const KEY_LIMIT: u64 = 1 << 30;

/// How much may pass, or how long may go by, on one set of keys before this
/// side asks for new ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RekeyPolicy {
    /// Bytes in either direction after which new keys are asked for at the
    /// first moment it is safe to (see the module documentation).
    pub every_bytes: u64,
    /// The same by time. `None`: never on time alone.
    pub every: Option<Duration>,
    /// Bytes in either direction after which new keys are asked for at
    /// once, however many channels are open.
    pub at_most_bytes: u64,
}

impl RekeyPolicy {
    /// Half the key limit, so that a session with several channels open has
    /// room to wait for a safe moment before the limit forces the exchange;
    /// and an hour (RFC 4253 §9). Old firmware often mishandles a
    /// client-initiated re-key, so the legacy set re-keys on volume only (as
    /// OpenSSH, which has no time limit by default).
    pub(crate) fn for_algorithms(policy: CryptoPolicy) -> Self {
        RekeyPolicy {
            every_bytes: KEY_LIMIT / 2,
            every: match policy {
                CryptoPolicy::Modern => Some(Duration::from_secs(3600)),
                CryptoPolicy::Legacy => None,
            },
            at_most_bytes: KEY_LIMIT,
        }
    }
}

/// russh limits that never start a key re-exchange: the side they are
/// given to only ever answers one.
pub(crate) fn never() -> Limits {
    Limits {
        rekey_write_limit: usize::MAX,
        rekey_read_limit: usize::MAX,
        rekey_time_limit: Duration::from_secs(u32::MAX.into()),
    }
}

/// russh limits that start a key re-exchange only once the keys have carried
/// [`KEY_LIMIT`] (russh counts payload) either way, and never on time.
pub(crate) fn at_key_limit() -> Limits {
    // A gibibyte fits a 32-bit usize.
    let limit = KEY_LIMIT as usize;
    Limits {
        rekey_write_limit: limit,
        rekey_read_limit: limit,
        ..never()
    }
}

/// What the re-keying of one session goes by, shared by its transport, its
/// russh handler, the code that opens channels, and [`run`].
pub(crate) struct Rekeying {
    policy: RekeyPolicy,
    /// Bytes russh read from the transport, and wrote to it.
    read: AtomicU64,
    written: AtomicU64,
    /// Counts at which [`run`] wants to hear of the traffic, so that it is
    /// not woken for every packet. `u64::MAX`: not at all.
    read_alarm: AtomicU64,
    written_alarm: AtomicU64,
    /// The channels open on the session: each may have a window of data on
    /// the way to us.
    channels: Mutex<HashSet<ChannelId>>,
    /// A channel was asked for and given up on before the answer came: it
    /// may be open without being counted, so this side asks for no more
    /// scheduled re-exchanges (the key limit still holds).
    lost_track: AtomicBool,
    /// This side let go of a channel the server had not closed: data the
    /// server sent on it may still be on the way.
    unflushed: AtomicBool,
    /// Held while a channel is being opened, and while a re-exchange is
    /// asked for: no channel opens between the count and the request.
    gate: tokio::sync::Mutex<()>,
    /// The last key exchange that completed.
    last: Mutex<Exchange>,
    /// Something [`run`] waits for happened.
    changed: Notify,
}

/// A completed key exchange, and where the traffic stood then.
#[derive(Clone, Copy, Debug)]
struct Exchange {
    at: Instant,
    read: u64,
    written: u64,
    /// Exchanges completed so far, this one included.
    count: u64,
}

impl Rekeying {
    pub(crate) fn new(policy: RekeyPolicy) -> Arc<Self> {
        Arc::new(Rekeying {
            policy,
            read: AtomicU64::new(0),
            written: AtomicU64::new(0),
            read_alarm: AtomicU64::new(u64::MAX),
            written_alarm: AtomicU64::new(u64::MAX),
            channels: Mutex::new(HashSet::new()),
            lost_track: AtomicBool::new(false),
            unflushed: AtomicBool::new(false),
            gate: tokio::sync::Mutex::new(()),
            last: Mutex::new(Exchange {
                at: Instant::now(),
                read: 0,
                written: 0,
                count: 0,
            }),
            changed: Notify::new(),
        })
    }

    fn last(&self) -> Exchange {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Key exchanges completed, the first one included.
    #[cfg(test)]
    pub(crate) fn exchanges(&self) -> u64 {
        self.last().count
    }

    /// A key exchange completed, whichever side started it.
    pub(crate) fn exchanged(&self) {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        *last = Exchange {
            at: Instant::now(),
            read: self.read.load(Ordering::Acquire),
            written: self.written.load(Ordering::Acquire),
            count: last.count + 1,
        };
        drop(last);
        self.changed.notify_one();
    }

    /// The server closed `channel`: nothing more can come on it.
    pub(crate) fn closed(&self, channel: ChannelId) {
        self.forget(channel);
    }

    /// This side let go of `channel`; whatever the server sent on it before
    /// our CLOSE reached it may still be on the way.
    fn let_go(&self, channel: ChannelId) {
        if self.forget(channel) {
            self.unflushed.store(true, Ordering::Release);
        }
    }

    /// Whether `channel` was still counted.
    fn forget(&self, channel: ChannelId) -> bool {
        let counted = self
            .channels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&channel);
        self.changed.notify_one();
        counted
    }

    /// Whether at most one channel can have data on the way to us.
    fn quiet_enough(&self) -> bool {
        let open = self
            .channels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        open <= 1 && !self.lost_track.load(Ordering::Acquire)
    }

    /// Opens a channel with `opening`. It is counted until the server closes
    /// it or the lease that comes with it is dropped, whichever is first.
    pub(crate) async fn open<S>(
        self: &Arc<Self>,
        opening: impl Future<Output = Result<Channel<S>, russh::Error>>,
    ) -> Result<(Channel<S>, ChannelLease), russh::Error>
    where
        S: From<(ChannelId, ChannelMsg)> + Send + Sync + 'static,
    {
        let _gate = self.gate.lock().await;
        let mut waiting = GivenUp(Some(self));
        let opened = opening.await;
        waiting.0 = None;
        let channel = opened?;
        let id = channel.id();
        self.channels
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id);
        let lease = ChannelLease {
            rekeying: Arc::clone(self),
            id,
        };
        Ok((channel, lease))
    }

    /// Resolves at the next change worth looking at again; pinned and
    /// enabled before the look, so that no change in between is missed.
    fn next_change(&self) -> Pin<Box<tokio::sync::futures::Notified<'_>>> {
        let mut woken = Box::pin(self.changed.notified());
        woken.as_mut().enable();
        woken
    }

    /// Whether either direction has carried `bytes` since `last`.
    fn carried(&self, last: &Exchange, bytes: u64) -> bool {
        let read = self.read.load(Ordering::Acquire).saturating_sub(last.read);
        let written = self
            .written
            .load(Ordering::Acquire)
            .saturating_sub(last.written);
        read >= bytes || written >= bytes
    }

    /// Whether the keys of `last` are due for renewal.
    fn due(&self, last: &Exchange) -> bool {
        self.carried(last, self.policy.every_bytes.min(self.policy.at_most_bytes))
            || self
                .policy
                .every
                .is_some_and(|every| last.at.elapsed() >= every)
    }

    /// Whether the keys of `last` have carried all they may.
    fn spent(&self, last: &Exchange) -> bool {
        self.carried(last, self.policy.at_most_bytes)
    }

    /// Wakes [`run`] once either direction has carried `bytes` since `last`.
    fn arm(&self, last: &Exchange, bytes: u64) {
        let alarm = |since: u64| since.saturating_add(bytes);
        self.read_alarm.store(alarm(last.read), Ordering::Release);
        self.written_alarm
            .store(alarm(last.written), Ordering::Release);
    }

    fn disarm(&self) {
        self.read_alarm.store(u64::MAX, Ordering::Release);
        self.written_alarm.store(u64::MAX, Ordering::Release);
    }

    fn count(&self, total: &AtomicU64, alarm: &AtomicU64, bytes: usize) {
        let bytes = bytes as u64;
        let now = total.fetch_add(bytes, Ordering::AcqRel) + bytes;
        if now >= alarm.load(Ordering::Acquire) {
            self.changed.notify_one();
        }
    }
}

/// Notes, when dropped before it is defused, that a channel was asked for
/// and the answer not waited for.
struct GivenUp<'a>(Option<&'a Rekeying>);

impl Drop for GivenUp<'_> {
    fn drop(&mut self) {
        if let Some(rekeying) = self.0.take() {
            rekeying.lost_track.store(true, Ordering::Release);
        }
    }
}

/// Keeps a channel counted while whoever uses it holds this: drop it once
/// the channel is closed or let go of.
pub(crate) struct ChannelLease {
    rekeying: Arc<Rekeying>,
    id: ChannelId,
}

impl ChannelLease {
    /// Lets go of the channel once `closing`, the request to close it, is
    /// queued ahead of anything this side sends after it. Should that not
    /// happen within the time a goodbye may take, the channel may stay open
    /// uncounted.
    pub(crate) async fn let_go_after(
        self,
        closing: impl Future<Output = Result<(), russh::Error>>,
    ) {
        if tokio::time::timeout(DISCONNECT_TIMEOUT, closing)
            .await
            .is_err()
        {
            self.rekeying.lost_track.store(true, Ordering::Release);
        }
    }
}

impl Drop for ChannelLease {
    fn drop(&mut self) {
        self.rekeying.let_go(self.id);
    }
}

/// A channel as a byte stream (what `Channel::into_stream` gives) that, when
/// dropped, asks for the channel to be closed and only then lets go of its
/// lease. russh's own stream sends its CLOSE from a task of its own, which
/// may run after the ping meant to follow it (see the module documentation).
pub(crate) struct LeasedStream {
    /// The next message of the channel, being waited for.
    reading: Option<Waiting>,
    /// What is left of the data being read.
    current: Bytes,
    writer: Box<dyn AsyncWrite + Send + Unpin>,
    closing: Option<(ChannelWriteHalf<client::Msg>, ChannelLease)>,
}

type Waiting = Pin<Box<dyn Future<Output = (ChannelReadHalf, Option<ChannelMsg>)> + Send>>;

fn wait_on(mut half: ChannelReadHalf) -> Waiting {
    Box::pin(async move {
        let message = half.wait().await;
        (half, message)
    })
}

impl LeasedStream {
    pub(crate) fn new(channel: Channel<client::Msg>, lease: ChannelLease) -> Self {
        let (read_half, write_half) = channel.split();
        LeasedStream {
            reading: Some(wait_on(read_half)),
            current: Bytes::new(),
            writer: Box::new(write_half.make_writer()),
            closing: Some((write_half, lease)),
        }
    }
}

impl AsyncRead for LeasedStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        loop {
            if !self.current.is_empty() {
                let count = buffer.remaining().min(self.current.len());
                buffer.put_slice(&self.current.split_to(count));
                return Poll::Ready(Ok(()));
            }
            let Some(waiting) = self.reading.as_mut() else {
                return Poll::Ready(Ok(())); // the end of the stream
            };
            let (half, message) = ready!(waiting.as_mut().poll(cx));
            match message {
                Some(ChannelMsg::Data { data }) => {
                    self.current = data;
                    self.reading = Some(wait_on(half));
                }
                // As russh's own stream: what follows EOF is not read.
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => self.reading = None,
                Some(_) => self.reading = Some(wait_on(half)),
            }
        }
    }
}

impl AsyncWrite for LeasedStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.writer).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.writer).poll_shutdown(cx)
    }
}

impl Drop for LeasedStream {
    fn drop(&mut self) {
        let Some((half, lease)) = self.closing.take() else {
            return;
        };
        // No runtime means the whole connection is going away anyway.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { lease.let_go_after(half.close()).await });
        }
    }
}

/// Starts this side's key re-exchanges for the session behind `handle`, for
/// as long as the returned guard lives.
pub(crate) fn start<H>(rekeying: Arc<Rekeying>, handle: Arc<client::Handle<H>>) -> Schedule
where
    H: client::Handler + 'static,
{
    Schedule(tokio::spawn(run(rekeying, handle)))
}

/// Stops the re-keying task of a session when the session goes.
pub(crate) struct Schedule(JoinHandle<()>);

impl Drop for Schedule {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn run<H>(rekeying: Arc<Rekeying>, handle: Arc<client::Handle<H>>)
where
    H: client::Handler + 'static,
{
    loop {
        let last = due(&rekeying).await;
        let asked = ask(&rekeying, &handle, &last).await;
        rekeying.disarm();
        if !asked {
            return; // the session is gone
        }
        // Until the exchange asked for, or one the server started, is done.
        loop {
            let woken = rekeying.next_change();
            if rekeying.last().count != last.count {
                break;
            }
            woken.await;
        }
    }
}

/// Waits until a key re-exchange is due; returns the exchange it is due
/// after.
async fn due(rekeying: &Rekeying) -> Exchange {
    loop {
        let woken = rekeying.next_change();
        let last = rekeying.last();
        // Armed before the look: traffic that passes the threshold after it
        // wakes us, traffic before it is seen by it.
        let policy = rekeying.policy;
        rekeying.arm(&last, policy.every_bytes.min(policy.at_most_bytes));
        if rekeying.due(&last) {
            return last;
        }
        match rekeying.policy.every {
            Some(every) => {
                tokio::select! {
                    () = woken => {}
                    () = tokio::time::sleep_until(last.at + every) => {}
                }
            }
            None => woken.await,
        }
    }
}

/// Asks for a key re-exchange once at most one channel can carry data
/// towards us, or at once when the keys of `last` have carried all they may
/// — unless one completes meanwhile (the server may start one), which makes
/// asking moot. `false` when the session is gone.
async fn ask<H>(rekeying: &Rekeying, handle: &client::Handle<H>, last: &Exchange) -> bool
where
    H: client::Handler + 'static,
{
    rekeying.arm(last, rekeying.policy.at_most_bytes);
    loop {
        let woken = rekeying.next_change();
        if rekeying.last().count != last.count {
            return true;
        }
        if rekeying.spent(last) {
            // Whatever is open, and whatever the server has on the way.
            return handle.rekey_soon().await.is_ok();
        }
        if rekeying.quiet_enough() {
            // Only one waiter at a time: `changed` wakes one.
            drop(woken);
            // What the server sent on channels we let go of before the ping
            // has arrived by the time its answer has. A server that never
            // answers, or a channel being opened, must not hold back the
            // limit.
            if rekeying.unflushed.swap(false, Ordering::AcqRel) {
                tokio::select! {
                    pinged = handle.send_ping() => if pinged.is_err() {
                        return false;
                    },
                    () = until_spent(rekeying, last) => continue,
                }
            }
            let _gate = tokio::select! {
                gate = rekeying.gate.lock() => gate,
                () = until_spent(rekeying, last) => continue,
            };
            if rekeying.last().count != last.count {
                return true;
            }
            if rekeying.quiet_enough() && !rekeying.unflushed.load(Ordering::Acquire) {
                return handle.rekey_soon().await.is_ok();
            }
            continue;
        }
        woken.await;
    }
}

/// Resolves once the keys of `last` have carried all they may.
async fn until_spent(rekeying: &Rekeying, last: &Exchange) {
    loop {
        let woken = rekeying.next_change();
        if rekeying.spent(last) {
            return;
        }
        woken.await;
    }
}

/// The transport of a session, counting what russh reads and writes.
pub(crate) struct Metered<S> {
    inner: S,
    rekeying: Arc<Rekeying>,
}

impl<S> Metered<S> {
    pub(crate) fn new(inner: S, rekeying: Arc<Rekeying>) -> Self {
        Metered { inner, rekeying }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Metered<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        ready!(Pin::new(&mut self.inner).poll_read(cx, buffer))?;
        let read = buffer.filled().len() - before;
        let rekeying = &self.rekeying;
        rekeying.count(&rekeying.read, &rekeying.read_alarm, read);
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Metered<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.inner).poll_write(cx, data))?;
        let rekeying = &self.rekeying;
        rekeying.count(&rekeying.written, &rekeying.written_alarm, written);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_carry_at_most_a_gibibyte_and_are_renewed_from_half_of_that() {
        // A gibibyte is what OpenSSH lets 3des-cbc and chacha20-poly1305
        // carry; the legacy set offers the one, the modern set prefers the
        // other.
        for policy in [CryptoPolicy::Modern, CryptoPolicy::Legacy] {
            let rekey = RekeyPolicy::for_algorithms(policy);
            assert_eq!(rekey.at_most_bytes, 1 << 30);
            assert_eq!(rekey.every_bytes, 1 << 29);
        }
        assert_eq!(
            RekeyPolicy::for_algorithms(CryptoPolicy::Modern).every,
            Some(Duration::from_secs(3600))
        );
        assert_eq!(
            RekeyPolicy::for_algorithms(CryptoPolicy::Legacy).every,
            None
        );
    }
}
