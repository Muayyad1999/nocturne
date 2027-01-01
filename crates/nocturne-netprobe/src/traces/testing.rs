//! A device that exists only in a test: what it answers at each port, and what it was sent.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

use super::{Dial, Duplex};

type Work = Pin<Box<dyn Future<Output = ()> + Send>>;
type Serves = Arc<dyn Fn(DuplexStream, Sent) -> Work + Send + Sync>;
type Answers = Arc<dyn Fn(&[u8]) -> Vec<Vec<u8>> + Send + Sync>;

/// Everything that arrived, one entry for each connection or datagram: the port and the bytes.
pub(crate) type Sent = Arc<Mutex<Vec<(u16, Vec<u8>)>>>;

#[derive(Clone)]
enum Port {
    Serves(Serves),
    /// Takes the connection and never says a word.
    Mute,
    /// Nobody knows whether there is anything.
    Silent,
    /// Takes the connection and breaks it off: before the question is out, or after it.
    Resets {
        sending: bool,
    },
}

/// Ports that are not named are closed.
pub(crate) struct Fake {
    pub address: IpAddr,
    ports: HashMap<u16, Port>,
    udp: HashMap<u16, Answers>,
    /// Ports somebody opened a connection to, or tried to, in order.
    pub knocked: Arc<Mutex<Vec<u16>>>,
    pub sent: Sent,
    /// Connections open now, and the most there were at once.
    open: Arc<AtomicUsize>,
    pub most: Arc<AtomicUsize>,
    /// How long it takes to take the n-th connection, in milliseconds.
    pub takes_ms: fn(usize) -> u64,
    /// How long it takes to hear that a port is closed.
    pub refuses_ms: u64,
}

impl Fake {
    pub fn new() -> Fake {
        Fake {
            address: "192.0.2.10".parse().unwrap(),
            ports: HashMap::new(),
            udp: HashMap::new(),
            knocked: Arc::default(),
            sent: Arc::default(),
            open: Arc::default(),
            most: Arc::default(),
            takes_ms: |_| 0,
            refuses_ms: 0,
        }
    }

    pub fn serving<F, W>(mut self, port: u16, serve: F) -> Fake
    where
        F: Fn(DuplexStream, Sent) -> W + Send + Sync + 'static,
        W: Future<Output = ()> + Send + 'static,
    {
        let serve: Serves = Arc::new(move |stream, sent| Box::pin(serve(stream, sent)));
        self.ports.insert(port, Port::Serves(serve));
        self
    }

    /// Says this at once and then only listens.
    pub fn greeting(self, port: u16, says: &[u8]) -> Fake {
        let says = says.to_vec();
        self.serving(port, move |mut stream, sent| {
            let says = says.clone();
            async move {
                let _ = stream.write_all(&says).await;
                keep(&mut stream, port, &sent).await;
            }
        })
    }

    /// A web server: what each path brings, head and all. Every other path brings a 404.
    pub fn web(self, port: u16, pages: &[(&str, &str)]) -> Fake {
        let pages: HashMap<String, Vec<u8>> = pages
            .iter()
            .map(|(path, page)| ((*path).to_owned(), page.as_bytes().to_vec()))
            .collect();
        self.pages(port, pages)
    }

    pub fn pages(self, port: u16, pages: HashMap<String, Vec<u8>>) -> Fake {
        self.serving(port, move |stream, sent| {
            serve_web(stream, port, pages.clone(), sent)
        })
    }

    pub fn mute(mut self, port: u16) -> Fake {
        self.ports.insert(port, Port::Mute);
        self
    }

    pub fn silent(mut self, port: u16) -> Fake {
        self.ports.insert(port, Port::Silent);
        self
    }

    pub fn resets(mut self, port: u16) -> Fake {
        self.ports.insert(port, Port::Resets { sending: false });
        self
    }

    /// So fast that the question cannot even be sent.
    pub fn resets_at_once(mut self, port: u16) -> Fake {
        self.ports.insert(port, Port::Resets { sending: true });
        self
    }

    pub fn udp(
        mut self,
        port: u16,
        answers: impl Fn(&[u8]) -> Vec<Vec<u8>> + Send + Sync + 'static,
    ) -> Fake {
        self.udp.insert(port, Arc::new(answers));
        self
    }

    pub fn knocked(&self) -> Vec<u16> {
        self.knocked.lock().unwrap().clone()
    }

    /// Everything that was sent, as text.
    pub fn was_sent(&self) -> Vec<(u16, String)> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .map(|(port, bytes)| (*port, String::from_utf8_lossy(bytes).into_owned()))
            .collect()
    }
}

/// Reads until the other side closes and writes down what came.
pub(crate) async fn keep(stream: &mut DuplexStream, port: u16, sent: &Sent) {
    let mut all = Vec::new();
    let _ = stream.read_to_end(&mut all).await;
    if !all.is_empty() {
        sent.lock().unwrap().push((port, all));
    }
}

pub(crate) async fn serve_web(
    mut stream: impl Duplex,
    port: u16,
    pages: HashMap<String, Vec<u8>>,
    sent: Sent,
) {
    let mut asked = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let length = stream.read(&mut buffer).await.unwrap_or(0);
        asked.extend_from_slice(&buffer[..length]);
        let text = String::from_utf8_lossy(&asked).into_owned();
        let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("Content-Length: "))
                .map_or(0, |length| length.parse().unwrap());
            body.len() >= length
        });
        if whole || length == 0 {
            break;
        }
    }
    let path = String::from_utf8_lossy(&asked)
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    sent.lock().unwrap().push((port, asked));
    let none = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec();
    let _ = stream.write_all(pages.get(&path).unwrap_or(&none)).await;
    let _ = stream.shutdown().await;
}

#[async_trait]
impl Dial for Fake {
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
        let nth = {
            let mut knocked = self.knocked.lock().unwrap();
            knocked.push(port);
            knocked.len()
        };
        tokio::time::sleep(Duration::from_millis((self.takes_ms)(nth))).await;
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        match self.ports.get(&port).cloned() {
            None => {
                tokio::time::sleep(Duration::from_millis(self.refuses_ms)).await;
                return Err(io::ErrorKind::ConnectionRefused.into());
            }
            Some(Port::Silent) => std::future::pending().await,
            Some(Port::Mute) => {
                let sent = self.sent.clone();
                tokio::spawn(async move {
                    let mut theirs = theirs;
                    keep(&mut theirs, port, &sent).await;
                });
            }
            Some(Port::Serves(serve)) => {
                tokio::spawn(serve(theirs, self.sent.clone()));
            }
            Some(Port::Resets { sending }) => return Ok(Box::new(Broken { sending })),
        }
        let now = self.open.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        Ok(Box::new(Open {
            inner: ours,
            open: self.open.clone(),
        }))
    }

    async fn udp(&self, port: u16, bytes: &[u8], hear_ms: u64) -> io::Result<Vec<Vec<u8>>> {
        self.sent.lock().unwrap().push((port, bytes.to_vec()));
        match self.udp.get(&port) {
            Some(answers) => Ok(answers(bytes)),
            None => {
                tokio::time::sleep(Duration::from_millis(hear_ms)).await;
                Ok(Vec::new())
            }
        }
    }

    fn address(&self) -> IpAddr {
        self.address
    }
}

struct Open {
    inner: DuplexStream,
    open: Arc<AtomicUsize>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.open.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A connection the other side broke off.
struct Broken {
    sending: bool,
}

use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

impl AsyncRead for Open {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Open {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl AsyncRead for Broken {
    fn poll_read(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        _: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Poll::Ready(Err(io::ErrorKind::ConnectionReset.into()))
    }
}

impl AsyncWrite for Broken {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Ready(if self.sending {
            Err(io::ErrorKind::ConnectionReset.into())
        } else {
            Ok(buf.len())
        })
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
