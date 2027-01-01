//! The door to a device that is no command line: cameras, recorders, and
//! whatever else is asked over HTTP, over the open standard or over RTSP.
//!
//! Every byte goes through [`stream`]: directly, through the jump host of the
//! device, or into the lab it is simulated in. In front of it stands the
//! [`lanes`], which decide who waits for whom; behind it the certificate is
//! compared with the one that is remembered ([`crate::certificates`]). What
//! signs in over it asks the ledger first ([`crate::logins`]):
//!
//! * [`http`] is one question and one answer of HTTP, signed by digest;
//!   [`maker`] asks a make's own requests with it and [`standard`] the open
//!   standard's;
//! * [`video`] opens a stream of pictures.
//!
//! Nothing here looks at the proxy settings of the computer, and nothing sends
//! a request a second time by itself. The raw connection is not public: a
//! feature that could write to it could change a device without the key
//! ([`crate::change_key`]).

pub(crate) mod http;
mod lanes;
pub(crate) mod maker;
pub(crate) mod standard;
mod tls;
pub mod video;
mod wire;

#[cfg(test)]
pub(crate) mod testkit;
#[cfg(test)]
mod tests;

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use nocturne_drivers::web::Make;
use nocturne_transport::tunnel;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub(crate) use lanes::{Lanes, Turn};

use crate::app::{App, AppBuilder};
use crate::certificates;
use crate::connect;
use crate::error::{AppError, AppResult};
use crate::model::Device;

/// What a connection is for. Four lanes lead to every device, so that a slow
/// answer holds up no picture, and nothing holds up a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lane {
    /// Every reading and every setting. As many at once as the device type
    /// says (`api.pace.at_once`), else one, with a pause between two.
    Question,
    /// Live pictures, film, a copy, speaking: as many as the device serves
    /// (`limits.streams`), and one is left for its recorder.
    Stream,
    /// The stream in which a device reports by itself. One.
    Events,
    /// The stop of a movement, a lamp switched off. It waits for nobody.
    Now,
}

pub(crate) trait Pipe: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Pipe for T {}

/// A connection to one port of a device. While it lives it holds its place in
/// the lane it was opened in.
pub struct ByteStream {
    io: Box<dyn Pipe>,
    turn: Option<Turn>,
}

impl std::fmt::Debug for ByteStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ByteStream")
    }
}

impl ByteStream {
    /// What a [`SimConnector`](crate::connect::SimConnector) answers with.
    pub fn over(io: impl AsyncRead + AsyncWrite + Send + Unpin + 'static) -> ByteStream {
        ByteStream {
            io: Box::new(io),
            turn: None,
        }
    }
}

impl AsyncRead for ByteStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl AsyncWrite for ByteStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.io).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

/// Opens a connection to `port` of a device, when it is its turn in `lane`.
/// With `tls` the certificate is the one that is remembered for this device
/// and port, or the first one; another one is refused before anything is sent.
pub(crate) async fn stream(
    app: &App,
    device: &Device,
    make: Option<&Arc<Make>>,
    port: u16,
    tls: bool,
    lane: Lane,
) -> AppResult<ByteStream> {
    let turn = app
        .state::<Lanes>()
        .enter(device, make.map(|make| &**make), lane)
        .await?;
    let mut stream = dial(app, device, port, tls).await?;
    stream.turn = turn;
    Ok(stream)
}

/// [`stream`] for somebody whose turn it already is.
pub(crate) async fn dial(
    app: &App,
    device: &Device,
    port: u16,
    tls: bool,
) -> AppResult<ByteStream> {
    if !tls {
        certificates::undecided(app, device, port)?;
    }
    let seconds = connect::connection_settings(app)
        .connect_timeout_s
        .clamp(1, 120);
    let patience = Duration::from_secs(seconds);
    let late = || {
        AppError::timeout(format!(
            "`{}` did not answer on port {port} within {seconds} s",
            device.name
        ))
    };
    let io: Box<dyn Pipe> = if device.network().is_some() {
        Box::new(connect::into_the_lab(app, device, port, tls).await?)
    } else if let Some(jump) = connect::jump_to(app, device)? {
        // Whatever goes wrong before the tunnel is about the jump host, and
        // says nothing about the device behind it.
        let session = connect::ssh_session(app, &jump).await.map_err(|err| {
            AppError::new(
                "unavailable",
                format!("the jump host of `{}`: {}", device.name, err.message),
            )
            .with_details(json!({"reason": "jump_host", "code": err.code, "details": err.details}))
        })?;
        Box::new(tunnel::through(session, &device.address, port, patience).await?)
    } else {
        Box::new(tunnel::direct(&device.address, port, patience).await?)
    };
    if !tls {
        return Ok(ByteStream { io, turn: None });
    }
    let (io, certificate) = tokio::time::timeout(patience, tls::handshake(io, &device.address))
        .await
        .map_err(|_| late())?
        .map_err(|why| no_tls(device, port, why))?;
    certificates::judge(app, device, port, &certificate)?;
    Ok(ByteStream { io, turn: None })
}

fn no_tls(device: &Device, port: u16, why: tls::NoTls) -> AppError {
    let name = &device.name;
    match why {
        tls::NoTls::TooOld => AppError::new(
            "tls",
            format!(
                "`{name}` answers over HTTPS on port {port}, and only with encryption that is too old: \
                 TLS 1.0 or 1.1, or ciphers of that time, which can be broken and which Nocturne does not speak. \
                 Nothing is wrong with the device; newer firmware often brings newer TLS"
            ),
        )
        .with_details(json!({"reason": "old_tls", "device_id": device.id, "port": port})),
        tls::NoTls::Other(why) => AppError::new(
            "tls",
            format!("`{name}` does not answer over HTTPS on port {port}: {why}"),
        ),
    }
}

/// Closes what is open and rests. What a login did there stays in the ledger:
/// a device that is removed and added again still counts.
pub(crate) fn forget_device(app: &App, device_id: &str) {
    if let Some(lanes) = app.maybe_state::<Lanes>() {
        lanes.forget(device_id);
    }
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Lanes::default());
}
