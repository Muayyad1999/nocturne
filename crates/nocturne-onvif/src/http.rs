//! One question and one answer of HTTP over any pair of pipes.
//!
//! Only as much of it as a camera needs: one request on a connection, one
//! answer by its length, in chunks, or until the device closes. The answer is
//! a stranger's: everything is bounded, and nothing in it is believed beyond
//! what it takes to find the end.

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

use crate::address::Address;
use crate::ask::{Body, Request};
use crate::call::{NoAnswer, Reply};
use crate::xml::MAX_BYTES;

/// The longest head of an answer that is read. Honest ones have a few hundred
/// bytes; a page full of cookies stays under this.
pub const MAX_HEAD: usize = 64 * 1024;
/// How many times a device may say "wait" (`100 Continue`) before the answer.
const MAX_INTERIM: usize = 8;

/// Sends one question and reads one answer.
///
/// `body_sent` are the bytes `ask` was made into, `headers` the caller's own,
/// the login of HTTP among them; whoever put a password into one adds it to
/// [`Reply::secrets`]. There is no clock here: whoever calls decides how
/// long to wait, and dropping the future ends it.
pub async fn exchange<S>(
    io: &mut S,
    to: &Address,
    ask: &Request,
    body_sent: &Body,
    headers: &[(&str, &[u8])],
) -> Result<Reply, NoAnswer>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let request = head_and_body(to, ask, body_sent, headers)?;
    // One write for all of it: there are devices that read one packet and
    // take what is in it for the whole question.
    if io.write_all(&request).await.is_err() || io.flush().await.is_err() {
        // Part of it may have arrived, so this is not "not sent".
        return Err(NoAnswer::Closed);
    }
    drop(request);

    let mut pipe = Pipe {
        io,
        held: Vec::new(),
    };
    for _ in 0..MAX_INTERIM {
        let head = pipe.head().await?;
        if head.status / 100 != 1 {
            let body = match pipe.body(&head).await {
                // What it says about a login stands in its head. Were the page
                // behind it missing and the whole no answer, a refused password
                // would pass for a broken line, and be tried again.
                Err(_) if head.status == 401 => Vec::new(),
                body => body?,
            };
            return Ok(Reply {
                status: head.status,
                challenges: head.challenges,
                location: head.location,
                body,
                secrets: body_sent.secrets().clone(),
            });
        }
    }
    Err(NoAnswer::Garbled("it only ever says \"wait\"".to_owned()))
}

fn head_and_body(
    to: &Address,
    ask: &Request,
    body: &Body,
    headers: &[(&str, &[u8])],
) -> Result<Zeroizing<Vec<u8>>, NoAnswer> {
    // Path and host are the device's own words, and a line break in one would
    // write headers of its choice.
    let host = to.host_line();
    let unfit = |text: &str| text.chars().any(|c| c.is_control() || c == ' ');
    if !to.path().starts_with('/') || unfit(to.path()) || unfit(&host) {
        return Err(NoAnswer::NotSent(
            "the address holds signs that cannot be sent".to_owned(),
        ));
    }
    let broken = |value: &[u8]| value.iter().any(|b| matches!(b, b'\r' | b'\n' | 0));
    if headers.iter().any(|(k, v)| unfit(k) || broken(v)) {
        return Err(NoAnswer::NotSent("a header holds a line break".to_owned()));
    }
    let body = body.as_bytes();
    let mut request = Zeroizing::new(Vec::with_capacity(body.len() + 512));
    request.extend_from_slice(
        format!(
            "POST {} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: Nocturne\r\n\
             Content-Type: {}\r\nContent-Length: {}\r\n",
            to.path(),
            ask.content_type(),
            body.len()
        )
        .as_bytes(),
    );
    for (name, value) in headers {
        request.extend_from_slice(name.as_bytes());
        request.extend_from_slice(b": ");
        request.extend_from_slice(value);
        request.extend_from_slice(b"\r\n");
    }
    request.extend_from_slice(b"Connection: close\r\n\r\n");
    request.extend_from_slice(body);
    Ok(request)
}

struct Head {
    status: u16,
    length: Option<usize>,
    chunked: bool,
    challenges: Vec<String>,
    location: Option<String>,
}

struct Pipe<'io, S> {
    io: &'io mut S,
    /// What was read and not used yet.
    held: Vec<u8>,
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

    async fn head(&mut self) -> Result<Head, NoAnswer> {
        let mut looked = 0;
        let (end, skip) = loop {
            // From a little before the last look, so that an end split over
            // two reads is found and a long head is not searched again and
            // again.
            if let Some(found) = end_of_head(&self.held, looked) {
                break found;
            }
            looked = self.held.len().saturating_sub(3);
            if self.held.len() > MAX_HEAD {
                return Err(NoAnswer::Garbled("its head has no end".to_owned()));
            }
            if !self.more().await {
                return Err(if self.held.is_empty() {
                    NoAnswer::Closed
                } else {
                    NoAnswer::BrokenOff
                });
            }
        };
        let head = String::from_utf8_lossy(&self.held[..end]).into_owned();
        self.held.drain(..skip);
        read_head(&head)
    }

    async fn body(&mut self, head: &Head) -> Result<Vec<u8>, NoAnswer> {
        let too_long =
            || NoAnswer::Garbled(format!("it is longer than {} MB", MAX_BYTES / 1024 / 1024));
        // These have no body, whatever their headers say.
        if matches!(head.status, 204 | 304) {
            return Ok(Vec::new());
        }
        if head.chunked {
            return self.chunks().await;
        }
        match head.length {
            Some(length) if length > MAX_BYTES => Err(too_long()),
            Some(length) => {
                while self.held.len() < length {
                    if !self.more().await {
                        return Err(NoAnswer::BrokenOff);
                    }
                }
                self.held.truncate(length);
                Ok(std::mem::take(&mut self.held))
            }
            None => {
                while self.more().await {
                    if self.held.len() > MAX_BYTES {
                        return Err(too_long());
                    }
                }
                Ok(std::mem::take(&mut self.held))
            }
        }
    }

    async fn chunks(&mut self) -> Result<Vec<u8>, NoAnswer> {
        let garbled = |what: &str| NoAnswer::Garbled(what.to_owned());
        let mut body = Vec::new();
        loop {
            let line = self.line().await?;
            let size = line.split(';').next().unwrap_or("").trim();
            let size =
                usize::from_str_radix(size, 16).map_err(|_| garbled("a chunk has no length"))?;
            if size == 0 {
                // What may follow (trailers, an empty line) says nothing we
                // use, and the connection is closed anyway.
                return Ok(body);
            }
            if body.len().saturating_add(size) > MAX_BYTES {
                return Err(garbled("it is too long"));
            }
            while self.held.len() < size {
                if !self.more().await {
                    return Err(NoAnswer::BrokenOff);
                }
            }
            body.extend(self.held.drain(..size));
            if !self.line().await?.is_empty() {
                return Err(garbled("a chunk is longer than it says"));
            }
        }
    }

    /// One short line, without its end.
    async fn line(&mut self) -> Result<String, NoAnswer> {
        loop {
            if let Some(end) = self.held.iter().take(1024).position(|b| *b == b'\n') {
                let line: Vec<u8> = self.held.drain(..=end).collect();
                return Ok(String::from_utf8_lossy(&line).trim_end().to_owned());
            }
            if self.held.len() >= 1024 {
                return Err(NoAnswer::Garbled("a chunk has no length".to_owned()));
            }
            if !self.more().await {
                return Err(NoAnswer::BrokenOff);
            }
        }
    }
}

/// Where the head ends and where the body begins. Lines may end in a bare
/// line feed.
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

fn read_head(head: &str) -> Result<Head, NoAnswer> {
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let status = first
        .strip_prefix("HTTP/")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .and_then(|status| status.parse::<u16>().ok())
        .filter(|status| (100..600).contains(status))
        .ok_or_else(|| NoAnswer::Garbled("it has no status".to_owned()))?;
    let mut found = Head {
        status,
        length: None,
        chunked: false,
        challenges: Vec::new(),
        location: None,
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => {
                found.length = Some(
                    value
                        .parse()
                        .map_err(|_| NoAnswer::Garbled("its length is no number".to_owned()))?,
                );
            }
            "transfer-encoding" => found.chunked = value.to_ascii_lowercase().contains("chunked"),
            "www-authenticate" => found.challenges.push(value.to_owned()),
            "location" => found.location = Some(value.to_owned()),
            _ => {}
        }
    }
    Ok(found)
}
