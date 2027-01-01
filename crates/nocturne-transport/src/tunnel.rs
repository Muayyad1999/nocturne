//! A plain pipe to one port of one device: directly, or through the SSH jump
//! hosts that stand before it.
//!
//! What speaks over it (HTTP, RTSP, a maker's own protocol) is the caller's
//! business, and so is TLS. Nothing here looks at the proxy settings of the
//! computer: a device on the network is not behind one.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

use crate::error::TransportError;
use crate::net;
use crate::ssh::{SessionInner, SshSession, release};

/// Connects to `host:port`. A name is looked up, and the first of its
/// addresses that answers is taken, all within `timeout`.
pub async fn direct(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, TransportError> {
    let stream = net::connect(host, port, timeout).await?;
    // Requests are small and go out in one write each: waiting for more to
    // send only makes every question slower.
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// Connects to `host:port` as the far end of `session` sees it: the last of
/// the jump hosts, signed in to by whoever calls, who so knows which of the
/// two did not answer.
///
/// The session belongs to this one tunnel. All channels of an SSH connection
/// are read by one task, so a film nobody is looking at would otherwise hold
/// up the questions to the same camera (see "Flow control" at the top of this
/// crate).
pub async fn through(
    session: SshSession,
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<Tunnel, TransportError> {
    let session = session.into_inner();
    match session.open_tunnel(host, port, timeout).await {
        Ok(pipe) => Ok(Tunnel {
            pipe: Some(Box::new(pipe)),
            session: Some(session),
        }),
        Err(error) => {
            release(session).await;
            Err(error)
        }
    }
}

trait Pipe: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Pipe for T {}

/// One connection through a jump host. Dropping it closes the connection and
/// signs off from the jump host.
pub struct Tunnel {
    pipe: Option<Box<dyn Pipe>>,
    session: Option<Arc<SessionInner>>,
}

impl std::fmt::Debug for Tunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tunnel")
    }
}

impl Tunnel {
    fn pipe(&mut self) -> Pin<&mut dyn Pipe> {
        // It is taken out in `drop` and nowhere else.
        Pin::new(&mut **self.pipe.as_mut().expect("a tunnel in use has its pipe"))
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        // The channel first: the jump host then closes its side to the device
        // before the connection that carries it goes.
        self.pipe = None;
        if let Some(session) = self.session.take()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            runtime.spawn(release(session));
        }
    }
}

impl AsyncRead for Tunnel {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        self.pipe().poll_read(cx, buf)
    }
}

impl AsyncWrite for Tunnel {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.pipe().poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.pipe().poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.pipe().poll_shutdown(cx)
    }
}
