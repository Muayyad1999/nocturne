//! The way to one device.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UdpSocket;
use tokio::time::Instant;

use crate::finders::card;
use crate::{dns, manners, tcp};

/// Two pipes, one each way.
pub trait Duplex: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Duplex for T {}

/// Everything a question needs of the network, to one device.
#[async_trait]
pub trait Dial: Send + Sync {
    /// Opens a connection to this port. `ConnectionRefused` says that nobody listens there; the
    /// caller decides how long it waits.
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>>;

    /// Sends one datagram to this port and gives back what comes from it: the first answer, and
    /// whatever follows it at once. `ConnectionRefused` says that nobody listens there, an empty
    /// list that nothing came within `hear_ms`.
    async fn udp(&self, port: u16, bytes: &[u8], hear_ms: u64) -> io::Result<Vec<Vec<u8>>>;

    fn address(&self) -> IpAddr;

    /// Waits until the next connection may be opened. The time spent here is ours and not the
    /// device's, so it stands outside every time limit.
    async fn ready(&self) {}

    /// The names the name server has for the address. In a network that is only simulated there may
    /// be none to ask, and the real one must not be.
    async fn names(&self, _answer_ms: u64) -> io::Result<Vec<String>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "there is no name server to ask here",
        ))
    }

    /// Why nothing may be sent to this address at all.
    fn may_be_asked(&self) -> Result<(), String> {
        Ok(())
    }
}

/// The device at this address, over the cards of this computer.
#[derive(Clone, Copy, Debug)]
pub struct Direct(pub IpAddr);

/// What follows an answer within this belongs to it: a device that answers in two datagrams sends
/// them back to back.
const AFTER: Duration = Duration::from_millis(50);
/// Answers of one device to one datagram.
const ANSWERS: usize = 8;

#[async_trait]
impl Dial for Direct {
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
        let stream = tcp::connect(SocketAddr::new(self.0, port)).await?;
        // Every question is one small packet and waits for its answer.
        let _ = stream.set_nodelay(true);
        Ok(Box::new(stream))
    }

    async fn udp(&self, port: u16, bytes: &[u8], hear_ms: u64) -> io::Result<Vec<Vec<u8>>> {
        let any: SocketAddr = match self.0 {
            IpAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
            IpAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
        };
        let socket = UdpSocket::bind(any).await?;
        // Connected: only this device is heard, and a closed port is told.
        socket.connect((self.0, port)).await?;
        socket.send(bytes).await?;
        let mut until = Instant::now() + Duration::from_millis(hear_ms);
        let mut buffer = vec![0; nocturne_identify::finder::ANSWER_MAX];
        let mut answers = Vec::new();
        while answers.len() < ANSWERS {
            match tokio::time::timeout_at(until, socket.recv(&mut buffer)).await {
                Ok(Ok(length)) => {
                    answers.push(buffer[..length].to_vec());
                    until = until.min(Instant::now() + AFTER);
                }
                // Windows calls a closed port a reset.
                Ok(Err(error)) if answers.is_empty() => {
                    return Err(match error.kind() {
                        io::ErrorKind::ConnectionReset => io::ErrorKind::ConnectionRefused.into(),
                        _ => error,
                    });
                }
                Ok(Err(_)) | Err(_) => break,
            }
        }
        Ok(answers)
    }

    fn address(&self) -> IpAddr {
        self.0
    }

    async fn names(&self, answer_ms: u64) -> io::Result<Vec<String>> {
        Ok(dns::reverse(self.0, Duration::from_millis(answer_ms))
            .await
            .into_iter()
            .collect())
    }

    fn may_be_asked(&self) -> Result<(), String> {
        // The cards are only looked up when the address alone does not settle it.
        manners::may_be_asked(self.0, &[], &[])
            .or_else(|_| manners::may_be_asked(self.0, &[], &card::own_networks()))
            .map_err(|why| why.to_string())
    }
}
