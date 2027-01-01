//! HTTP/1.1 as a camera speaks it: one request, one answer by its length, in
//! chunks, or until the device closes. Every part of the answer is a
//! stranger's: all of it is bounded, and nothing in it is believed beyond what
//! it takes to find the end.

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

/// The longest head that is read. Honest ones have a few hundred bytes.
const MAX_HEAD: usize = 64 * 1024;
/// How often a device may say "wait" before the answer.
const MAX_INTERIM: usize = 8;

/// A request, without the line that signs it.
#[derive(Clone)]
pub(crate) struct Request {
    /// How it is called in a message and in the log. Its line may hold a
    /// password and stands in neither.
    pub name: String,
    pub verb: &'static str,
    /// The address on the device, with its query.
    pub line: Zeroizing<String>,
    pub kind: Option<String>,
    pub body: Zeroizing<Vec<u8>>,
    /// Says `Content-Length: 0` also where there is no body: some makes wait
    /// for the line.
    pub say_empty: bool,
}

/// What a device answered, as it came.
#[derive(Clone, Default)]
pub(crate) struct Reply {
    pub status: u16,
    /// The `Content-Type`, empty where there was none.
    pub kind: String,
    /// Every `WWW-Authenticate` line.
    pub challenges: Vec<Vec<u8>>,
    pub location: Option<String>,
    pub body: Vec<u8>,
    /// The connection can carry another question.
    pub stays: bool,
}

/// An answer may hold what was sent, and the passwords of other devices.
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reply({}, {} bytes)", self.status, self.body.len())
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NoReply {
    #[error("the request cannot be written: {0}")]
    Unfit(&'static str),
    #[error("the device closed the connection without an answer")]
    Closed,
    #[error("the connection broke off in the middle of the answer")]
    BrokenOff,
    #[error("no answer came in time")]
    Late,
    #[error("the answer is longer than {0} KiB")]
    TooLong(usize),
    #[error("what came back is not HTTP: {0}")]
    Garbled(&'static str),
}

/// Sends one request and reads one answer. There is no clock here.
pub(super) async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    io: &mut S,
    host: &str,
    request: &Request,
    authorization: Option<&[u8]>,
    most: usize,
) -> Result<Reply, NoReply> {
    let bytes = write(host, request, authorization)?;
    // One write for all of it: some devices take one packet for the whole
    // question. That it failed is no reason not to listen: a device that had
    // enough may have answered before it closed.
    let sent = io.write_all(&bytes).await;
    if sent.is_ok() {
        let _ = io.flush().await;
    }
    drop(bytes);
    let mut pipe = Pipe {
        io,
        held: Vec::new(),
        most,
    };
    for _ in 0..MAX_INTERIM {
        let mut head = pipe.head().await?;
        if head.status / 100 == 1 {
            continue;
        }
        let body = match pipe.body(&mut head, request.verb).await {
            // What it says about a login stands in its head. Were the page
            // behind it missing and the whole no answer, a refused password
            // would pass for a broken line, and be tried again.
            Err(_) if matches!(head.status, 401 | 403) => {
                head.stays = false;
                Vec::new()
            }
            body => body?,
        };
        return Ok(Reply {
            status: head.status,
            kind: head.kind,
            challenges: head.challenges,
            location: head.location,
            body,
            // Bytes after the end belong to no question of ours.
            stays: head.stays && pipe.held.is_empty(),
        });
    }
    Err(NoReply::Garbled("it only ever says \"wait\""))
}

fn write(
    host: &str,
    request: &Request,
    authorization: Option<&[u8]>,
) -> Result<Zeroizing<Vec<u8>>, NoReply> {
    // A line break in any of them would write lines of its own.
    let unfit = |text: &str| text.chars().any(|c| c.is_control() || c == ' ');
    if !request.line.starts_with('/') || unfit(&request.line) {
        return Err(NoReply::Unfit(
            "its address holds signs that cannot be sent",
        ));
    }
    if unfit(host) {
        return Err(NoReply::Unfit("the address of the device cannot be sent"));
    }
    let broken = |value: &[u8]| value.iter().any(|b| matches!(b, b'\r' | b'\n' | 0));
    if authorization.is_some_and(broken)
        || request
            .kind
            .as_deref()
            .is_some_and(|kind| broken(kind.as_bytes()))
    {
        return Err(NoReply::Unfit("one of its lines holds a line break"));
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(request.body.len() + 1024));
    for part in [
        request.verb,
        " ",
        &request.line,
        " HTTP/1.1\r\nHost: ",
        host,
    ] {
        bytes.extend_from_slice(part.as_bytes());
    }
    bytes.extend_from_slice(b"\r\nUser-Agent: Nocturne\r\nAccept: */*\r\n");
    if let Some(kind) = &request.kind {
        bytes.extend_from_slice(format!("Content-Type: {kind}\r\n").as_bytes());
    }
    if !request.body.is_empty() || request.say_empty || request.verb == "POST" {
        bytes.extend_from_slice(format!("Content-Length: {}\r\n", request.body.len()).as_bytes());
    }
    if let Some(value) = authorization {
        bytes.extend_from_slice(b"Authorization: ");
        bytes.extend_from_slice(value);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(b"Connection: keep-alive\r\n\r\n");
    bytes.extend_from_slice(&request.body);
    Ok(bytes)
}

struct Head {
    status: u16,
    kind: String,
    length: Option<usize>,
    chunked: bool,
    stays: bool,
    challenges: Vec<Vec<u8>>,
    location: Option<String>,
}

struct Pipe<'io, S> {
    io: &'io mut S,
    /// What was read and not used yet.
    held: Vec<u8>,
    most: usize,
}

impl<S: AsyncRead + Unpin> Pipe<'_, S> {
    /// Reads some more; `false` at the end.
    async fn more(&mut self) -> bool {
        let mut chunk = [0u8; 8192];
        match self.io.read(&mut chunk).await {
            Ok(0) | Err(_) => false,
            Ok(n) => {
                self.held.extend_from_slice(&chunk[..n]);
                true
            }
        }
    }

    async fn head(&mut self) -> Result<Head, NoReply> {
        let mut looked = 0;
        let (end, skip) = loop {
            if let Some(found) = end_of_head(&self.held, looked) {
                break found;
            }
            looked = self.held.len().saturating_sub(3);
            if self.held.len() > MAX_HEAD {
                return Err(NoReply::Garbled("its head has no end"));
            }
            if !self.more().await {
                return Err(if self.held.is_empty() {
                    NoReply::Closed
                } else {
                    NoReply::BrokenOff
                });
            }
        };
        let head: Vec<u8> = self.held.drain(..skip).take(end).collect();
        read_head(&head)
    }

    async fn body(&mut self, head: &mut Head, verb: &str) -> Result<Vec<u8>, NoReply> {
        let too_long = NoReply::TooLong(self.most / 1024);
        // These have no body, whatever their lines say.
        if verb == "HEAD" || matches!(head.status, 204 | 304) {
            return Ok(Vec::new());
        }
        if head.chunked {
            return self.chunks().await;
        }
        match head.length {
            Some(length) if length > self.most => Err(too_long),
            Some(length) => {
                self.fill(length).await?;
                Ok(self.held.drain(..length).collect())
            }
            None => {
                head.stays = false;
                while self.more().await {
                    if self.held.len() > self.most {
                        return Err(too_long);
                    }
                }
                Ok(std::mem::take(&mut self.held))
            }
        }
    }

    async fn fill(&mut self, length: usize) -> Result<(), NoReply> {
        while self.held.len() < length {
            if !self.more().await {
                return Err(NoReply::BrokenOff);
            }
        }
        Ok(())
    }

    async fn chunks(&mut self) -> Result<Vec<u8>, NoReply> {
        let mut body = Vec::new();
        loop {
            let line = self.line().await?;
            let size = line.split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size, 16)
                .map_err(|_| NoReply::Garbled("a chunk has no length"))?;
            if size == 0 {
                // Trailers say nothing that is used here.
                for _ in 0..64 {
                    if self.line().await?.is_empty() {
                        return Ok(body);
                    }
                }
                return Err(NoReply::Garbled("its end has no end"));
            }
            if body.len().saturating_add(size) > self.most {
                return Err(NoReply::TooLong(self.most / 1024));
            }
            self.fill(size).await?;
            body.extend(self.held.drain(..size));
            if !self.line().await?.is_empty() {
                return Err(NoReply::Garbled("a chunk is longer than it says"));
            }
        }
    }

    /// One short line, without its end.
    async fn line(&mut self) -> Result<String, NoReply> {
        loop {
            if let Some(end) = self.held.iter().take(1024).position(|b| *b == b'\n') {
                let line: Vec<u8> = self.held.drain(..=end).collect();
                return Ok(String::from_utf8_lossy(&line).trim_end().to_owned());
            }
            if self.held.len() >= 1024 {
                return Err(NoReply::Garbled("a chunk has no length"));
            }
            if !self.more().await {
                return Err(NoReply::BrokenOff);
            }
        }
    }
}

/// Where the head ends and where the body begins. Lines may end in a bare line
/// feed.
fn end_of_head(bytes: &[u8], from: usize) -> Option<(usize, usize)> {
    (from..bytes.len()).find_map(|at| {
        let rest = &bytes[at..];
        if rest.starts_with(b"\r\n\r\n") {
            Some((at, at + 4))
        } else if rest.starts_with(b"\n\n") {
            Some((at, at + 2))
        } else if rest.starts_with(b"\n\r\n") {
            Some((at, at + 3))
        } else {
            None
        }
    })
}

fn read_head(head: &[u8]) -> Result<Head, NoReply> {
    let mut lines = head.split(|b| *b == b'\n').map(<[u8]>::trim_ascii);
    let first = String::from_utf8_lossy(lines.next().unwrap_or_default()).into_owned();
    let status = first
        .strip_prefix("HTTP/")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .and_then(|status| status.parse::<u16>().ok())
        .filter(|status| (100..600).contains(status))
        .ok_or(NoReply::Garbled("it has no status"))?;
    let mut found = Head {
        status,
        kind: String::new(),
        length: None,
        chunked: false,
        stays: first.starts_with("HTTP/1.1"),
        challenges: Vec::new(),
        location: None,
    };
    for line in lines {
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            continue;
        };
        let (name, value) = (&line[..colon], line[colon + 1..].trim_ascii());
        let text = || String::from_utf8_lossy(value).into_owned();
        let name = String::from_utf8_lossy(name.trim_ascii()).to_ascii_lowercase();
        match name.as_str() {
            "content-length" => {
                found.length = Some(
                    text()
                        .parse()
                        .map_err(|_| NoReply::Garbled("its length is no number"))?,
                );
            }
            "transfer-encoding" => {
                found.chunked = text().to_ascii_lowercase().contains("chunked");
            }
            "connection" => match text().to_ascii_lowercase() {
                says if says.contains("close") => found.stays = false,
                says if says.contains("keep-alive") => found.stays = true,
                _ => {}
            },
            "www-authenticate" => found.challenges.push(value.to_vec()),
            "content-type" => found.kind = text(),
            "location" => found.location = Some(text()),
            _ => {}
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> Request {
        Request {
            name: "test".into(),
            verb: "GET",
            line: Zeroizing::new("/a?b=1".into()),
            kind: None,
            body: Zeroizing::default(),
            say_empty: false,
        }
    }

    /// The answer to one question, in pieces of `size`, the connection closed
    /// behind it.
    async fn answer(bytes: &[u8], size: usize) -> Result<Reply, NoReply> {
        let (mut ours, mut theirs) = tokio::io::duplex(1 << 20);
        let bytes = bytes.to_vec();
        let device = tokio::spawn(async move {
            let mut question = [0; 4096];
            let n = theirs.read(&mut question).await.unwrap();
            for piece in bytes.chunks(size) {
                theirs.write_all(piece).await.unwrap();
                tokio::task::yield_now().await;
            }
            String::from_utf8_lossy(&question[..n]).into_owned()
        });
        let reply = exchange(&mut ours, "192.0.2.7", &asked(), None, 1024).await;
        let question = device.await.unwrap();
        assert!(question.starts_with("GET /a?b=1 HTTP/1.1\r\nHost: 192.0.2.7\r\n"));
        reply
    }

    #[tokio::test]
    async fn an_answer_ends_where_it_says_in_whatever_pieces_it_comes() {
        for size in [1, 2, 7, 4096] {
            let reply = answer(
                b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nCONTENT-LENGTH : 5\r\nContent-Type: text/plain\r\n\r\nhello",
                size,
            )
            .await
            .unwrap();
            assert_eq!((reply.status, &*reply.body), (200, &b"hello"[..]));
            assert_eq!(reply.kind, "text/plain");
            assert!(reply.stays);

            let reply = answer(
                b"HTTP/1.1 200 OK\nTransfer-Encoding: chunked\n\n3\r\nabc\r\n2;x=y\r\nde\r\n0\r\nT: 1\r\n\r\n",
                size,
            )
            .await
            .unwrap();
            assert_eq!(reply.body, b"abcde");
            assert!(reply.stays);

            let reply = answer(b"HTTP/1.0 200 OK\r\n\r\nall of it", size)
                .await
                .unwrap();
            assert_eq!(reply.body, b"all of it");
            assert!(!reply.stays, "it ended with the connection");
        }
    }

    #[tokio::test]
    async fn an_answer_that_is_none_says_why() {
        assert_eq!(answer(b"", 9).await.unwrap_err(), NoReply::Closed);
        assert_eq!(
            answer(b"SSH-2.0-x\r\n\r\n", 99).await.unwrap_err(),
            NoReply::Garbled("it has no status")
        );
        assert_eq!(
            answer(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nshort", 99)
                .await
                .unwrap_err(),
            NoReply::BrokenOff
        );
        for long in [
            "HTTP/1.1 200 OK\r\nContent-Length: 999999\r\n\r\n".to_string(),
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nfffff\r\n".to_string(),
            format!("HTTP/1.1 200 OK\r\n\r\n{}", "x".repeat(5000)),
        ] {
            assert_eq!(
                answer(long.as_bytes(), 999).await.unwrap_err(),
                NoReply::TooLong(1)
            );
        }
    }

    /// A refusal whose page breaks off is a refusal: taken for a broken line,
    /// the same password would go out again.
    #[tokio::test]
    async fn a_refusal_is_heard_even_when_its_page_is_missing() {
        for status in [401, 403] {
            let text = format!(
                "HTTP/1.1 {status} No\r\nWWW-Authenticate: Digest realm=\"x\", nonce=\"1\"\r\nContent-Length: 99\r\n\r\nhal"
            );
            let reply = answer(text.as_bytes(), 99).await.unwrap();
            assert_eq!(reply.status, status);
            assert_eq!(reply.challenges.len(), 1);
            assert!(!reply.stays);
        }
    }

    #[tokio::test]
    async fn no_line_can_be_written_into_a_request() {
        let (mut ours, _theirs) = tokio::io::duplex(1024);
        let mut odd = asked();
        odd.line = Zeroizing::new("/a\r\nX: y".into());
        for (host, request, line) in [
            ("192.0.2.7", &odd, None),
            ("a b", &asked(), None),
            ("192.0.2.7", &asked(), Some(&b"Basic x\r\nX: y"[..])),
        ] {
            let why = exchange(&mut ours, host, request, line, 1024)
                .await
                .unwrap_err();
            assert!(matches!(why, NoReply::Unfit(_)), "{why:?}");
        }
    }
}
