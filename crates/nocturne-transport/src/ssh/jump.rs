//! Reaching the target: directly, or hop by hop through jump hosts
//! (`ProxyJump`), each hop authenticated on its own and the next one reached
//! through a `direct-tcpip` channel of the previous.

use std::io;
use std::net::Shutdown;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use super::algorithms::CryptoPolicy;
use super::client::{ConnectOptions, Endpoint, Established, SessionInner, establish, release};
use super::{HostKeyVerifier, LegacyCrypto, MAX_JUMP_HOSTS, SshParams};
use crate::error::TransportError;
use crate::net::{self, SocketEnds, host_port};

/// Signs in to the jump hosts of `params`, one through the other.
///
/// Returns the session of the last one, if there is any, and the hops
/// traversed (`host:port`).
async fn open_hops(
    params: &SshParams,
    options: &ConnectOptions,
) -> Result<(Option<Arc<SessionInner>>, Vec<String>), TransportError> {
    if params.jump.len() > MAX_JUMP_HOSTS {
        return Err(TransportError::Unsupported(format!(
            "{} jump hosts were given; at most {MAX_JUMP_HOSTS} are supported",
            params.jump.len()
        )));
    }

    let mut previous: Option<Arc<SessionInner>> = None;
    let mut via = Vec::with_capacity(params.jump.len());
    for hop in &params.jump {
        let endpoint = Endpoint {
            host: &hop.host,
            port: hop.port,
            username: &hop.username,
            auth: &hop.auth,
        };
        let label = host_port(&hop.host, hop.port);
        let established = connect(previous.take(), &endpoint, options)
            .await
            .map_err(|error| error.with_context(&format!("jump host {label}")))?;
        via.push(label);
        previous = Some(established.session);
    }
    Ok((previous, via))
}

/// Connects to the target of `params` through its jump hosts.
///
/// Returns the target session and the hops traversed (`host:port`).
pub(crate) async fn open_chain(
    params: &SshParams,
    options: &ConnectOptions,
) -> Result<(Established, Vec<String>), TransportError> {
    let (previous, via) = open_hops(params, options).await?;
    let target = Endpoint {
        host: &params.host,
        port: params.port,
        username: &params.username,
        auth: &params.auth,
    };
    let established = connect(previous, &target, options).await?;
    Ok((established, via))
}

/// The jump hosts in front of a device, signed in to, and no login sent to the
/// device itself. Ports of the device can be reached through them the way the
/// sign-in will reach it.
pub struct JumpHosts {
    last: Arc<SessionInner>,
    timeout: Duration,
}

impl JumpHosts {
    /// Signs in to the jump hosts of `params`; `None` when it names none.
    pub async fn connect(
        params: &SshParams,
        verifier: Arc<dyn HostKeyVerifier>,
    ) -> Result<Option<JumpHosts>, TransportError> {
        let options = ConnectOptions::new(params, verifier);
        let (last, _) = open_hops(params, &options).await?;
        Ok(last.map(|last| JumpHosts {
            last,
            timeout: options.timeout,
        }))
    }

    /// Opens a connection to this port from the last jump host.
    ///
    /// `PermissionDenied` says that the jump host does not let it through. That
    /// it could not connect is all a jump host tells about a port that is
    /// closed, and about one that gives no answer.
    pub async fn tcp(
        &self,
        host: &str,
        port: u16,
    ) -> io::Result<impl AsyncRead + AsyncWrite + Send + Unpin + use<>> {
        let opened = self.last.open_tunnel(host, port, self.timeout).await;
        opened.map_err(|error| match error {
            TransportError::ConnectTimeout => io::ErrorKind::TimedOut.into(),
            TransportError::Protocol(why) => io::Error::new(io::ErrorKind::PermissionDenied, why),
            other => io::Error::other(other.to_string()),
        })
    }

    /// Hangs up at every jump host.
    pub async fn close(self) {
        release(self.last).await;
    }
}

/// Connects to one endpoint, applying the legacy-crypto policy.
async fn connect(
    previous: Option<Arc<SessionInner>>,
    endpoint: &Endpoint<'_>,
    options: &ConnectOptions,
) -> Result<Established, TransportError> {
    let hop = || previous.clone();
    let result = match options.legacy {
        LegacyCrypto::Never => attempt(hop(), endpoint, CryptoPolicy::Modern, options).await,
        LegacyCrypto::Always => attempt(hop(), endpoint, CryptoPolicy::Legacy, options).await,
        LegacyCrypto::Auto => match attempt(hop(), endpoint, CryptoPolicy::Modern, options).await {
            Err(TransportError::NoCommonAlgorithm(reason)) => {
                tracing::info!(
                    host = endpoint.host,
                    port = endpoint.port,
                    %reason,
                    "retrying with legacy algorithms"
                );
                attempt(hop(), endpoint, CryptoPolicy::Legacy, options).await
            }
            other => other,
        },
    };
    if result.is_err()
        && let Some(hop) = previous
    {
        // Nothing will use the hops we got through: hang up politely.
        release(hop).await;
    }
    result
}

/// One connection attempt with a fixed algorithm set.
async fn attempt(
    previous: Option<Arc<SessionInner>>,
    endpoint: &Endpoint<'_>,
    policy: CryptoPolicy,
    options: &ConnectOptions,
) -> Result<Established, TransportError> {
    match previous {
        Some(hop) => {
            let tunnel = hop
                .open_tunnel(endpoint.host, endpoint.port, options.timeout)
                .await?;
            // The socket that reaches this endpoint is the jump host's, and
            // so is the address the endpoint sees the session come from:
            // nothing of ours can name it.
            let socket = SocketEnds::default();
            establish(tunnel, socket, endpoint, policy, options, Some(hop)).await
        }
        None => {
            let stream = net::connect(endpoint.host, endpoint.port, options.timeout).await?;
            let socket = SocketEnds::of(&stream);
            let (stream, kill_switch) = with_kill_switch(stream)?;
            let result = establish(stream, socket, endpoint, policy, options, None).await;
            if result.is_err() {
                // A handshake that was given up on leaves russh's session task
                // waiting on the socket; closing it lets the task end.
                let _ = kill_switch.shutdown(Shutdown::Both);
            }
            result
        }
    }
}

/// Splits off a second handle to the socket with which it can be shut down
/// after it has been handed to russh.
fn with_kill_switch(stream: TcpStream) -> Result<(TcpStream, std::net::TcpStream), TransportError> {
    let stream = stream.into_std()?;
    let kill_switch = stream.try_clone()?;
    Ok((TcpStream::from_std(stream)?, kill_switch))
}
