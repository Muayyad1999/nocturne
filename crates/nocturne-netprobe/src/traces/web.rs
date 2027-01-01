//! Questions over HTTP: the page a device shows, its icon, the makers' own addresses, and what a
//! device writes about itself as a document.

use std::net::IpAddr;
use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use md5::{Digest, Md5};
use nocturne_identify::finder::WebQuestion;
use nocturne_identify::{FIELD_MAX, Observation, PAGE_MAX, State};
use regex::Regex;
use tokio::io::AsyncWriteExt;

use super::{Dial, Duplex, End, Fail, Limits, Told, Trace, open};
use crate::finders::common::{one_or_all, ssdp, wsd};
use crate::http::{Body, Head, Reader, Url};
use crate::manners;
use crate::tls::{self, Mode, Trust};
use crate::util;

/// Redirects that are followed, each on the same device.
const REDIRECTS: usize = 3;
/// The most of an icon that is read. The lists were made from whole files, so one that is longer
/// gives no number at all.
const ICON_MAX: usize = 128 * 1024;
/// The longest value of a cookie that is kept. A longer one is the number of a visit: new each
/// time, and nobody's business.
const COOKIE_MAX: usize = 16;

/// One question over HTTP.
pub(super) struct Asked<'a> {
    pub port: u16,
    pub tls: bool,
    pub path: &'a str,
    /// What is sent, and its type.
    pub post: Option<(&'a str, &'a [u8])>,
}

pub(super) struct Reply {
    pub head: Head,
    pub body: Vec<u8>,
    /// `false` when the answer is longer than what was read of it, or broke off.
    pub whole: bool,
}

/// An absolute `http(s)` address whose host is a number, taken apart: whether it is encrypted, the
/// host, the port and the path. `None` for everything else, names above all: a name from a device
/// would have to be looked up, and lead anywhere.
pub(crate) fn address_of(text: &str) -> Option<(bool, IpAddr, u16, String)> {
    if !text.contains("://") {
        return None;
    }
    let url = Url::parse(text).ok()?;
    let host = url.host.parse().ok()?;
    Some((url.https, host, url.port, url.target))
}

pub(super) async fn get(
    dial: &dyn Dial,
    limits: &Limits,
    asked: &Asked<'_>,
    at_most: usize,
) -> Result<Reply, Fail> {
    let stream = open(dial, limits, asked.port).await?;
    let host = dial.address().to_string();
    let mut body = None;
    let work = async {
        let stream: Box<dyn Duplex> = if asked.tls {
            let now = util::now_ms() / 1000;
            tls::handshake(stream, &host, &[], Mode::Look, now, &Trust::Platform)
                .await
                .map(|(stream, _)| Box::new(stream) as Box<dyn Duplex>)
                .map_err(|failure| Fail::broken(failure.into_probe_error().to_string()))?
        } else {
            stream
        };
        exchange(stream, &host, asked, at_most.min(limits.bytes), &mut body).await
    };
    let result = tokio::time::timeout(limits.answer(), work).await;
    match (result, body) {
        // Whatever came of the page before it stopped is worth reading.
        (_, Some((head, body))) => Ok(finished(head, body, at_most.min(limits.bytes))),
        (Ok(Err(fail)), None) => Err(fail),
        (Ok(Ok(())), None) => Err(Fail::broken("it gave no answer")),
        (Err(_), None) => Err(Fail::silent(
            "it took the question and gave no answer in time",
        )),
    }
}

async fn exchange(
    mut stream: Box<dyn Duplex>,
    host: &str,
    asked: &Asked<'_>,
    at_most: usize,
    into: &mut Option<(Head, Body)>,
) -> Result<(), Fail> {
    let url = Url {
        https: asked.tls,
        host: host.to_owned(),
        port: asked.port,
        target: asked.path.to_owned(),
    };
    let mut question = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\nConnection: close\r\n",
        if asked.post.is_some() { "POST" } else { "GET" },
        asked.path,
        url.authority(),
        manners::NAME,
    )
    .into_bytes();
    if let Some((kind, body)) = asked.post {
        question.extend(
            format!(
                "Content-Type: {kind}\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .bytes(),
        );
        question.extend_from_slice(body);
    } else {
        question.extend_from_slice(b"\r\n");
    }
    let io = |error: std::io::Error| Fail::of(&error);
    stream.write_all(&question).await.map_err(io)?;
    stream.flush().await.map_err(io)?;
    let mut reader = Reader::new(stream);
    let head = loop {
        let (bytes, _) = reader.read_head().await.map_err(Fail::from)?;
        let head = Head::parse_as(&bytes, "HTTP").map_err(Fail::from)?;
        // "Go on" and early hints: the answer follows.
        if !(100..200).contains(&head.status) {
            break head;
        }
    };
    let (head, body) = into.insert((head, Body::keeping(at_most)));
    if !matches!(head.status, 204 | 304) {
        // One byte more than is kept tells whether there was more.
        reader
            .read_into(body, head, at_most as u64 + 1)
            .await
            .map_err(Fail::from)?;
    }
    Ok(())
}

fn finished(head: Head, body: Body, at_most: usize) -> Reply {
    let promised = head
        .header("content-length")
        .and_then(|length| length.trim().parse::<u64>().ok());
    Reply {
        whole: body.bytes <= at_most as u64 && promised.is_none_or(|length| length == body.bytes),
        body: body.start,
        head,
    }
}

impl From<crate::ProbeError> for Fail {
    fn from(error: crate::ProbeError) -> Fail {
        use crate::ProbeError;
        match error {
            ProbeError::Io(error) => Fail::of(&error),
            ProbeError::Timeout => Fail::silent("no answer in time"),
            ProbeError::Refused => Fail::of(&std::io::ErrorKind::ConnectionRefused.into()),
            other => Fail::broken(other.to_string()),
        }
    }
}

impl Reply {
    /// The words of the login question, whichever way of signing in it offers.
    pub fn realm(&self) -> Option<String> {
        realm(&self.head)
    }
}

/// The words in quotation marks after `realm=`.
pub(super) fn realm(head: &Head) -> Option<String> {
    static REALM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)(?:^|[\s,])realm\s*=\s*(?:"((?:[^"\\]|\\.)*)"|([^\s,"]+))"#)
            .expect("a pattern that never changes")
    });
    head.headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("www-authenticate"))
        .find_map(|(_, value)| {
            let found = REALM.captures(value)?;
            let words = found.get(1).or_else(|| found.get(2))?.as_str();
            let mut out = String::with_capacity(words.len());
            let mut letters = words.chars();
            while let Some(letter) = letters.next() {
                out.extend(if letter == '\\' {
                    letters.next()
                } else {
                    Some(letter)
                });
            }
            Some(out)
        })
}

pub(super) async fn page(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    tls: bool,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let mut here = Url {
        https: tls,
        host: dial.address().to_string(),
        port,
        target: "/".to_owned(),
    };
    let mut server = None;
    let mut cookies = Vec::new();
    let mut note = None;
    let mut steps = 0;
    let reply = loop {
        let asked = Asked {
            port: here.port,
            tls: here.https,
            path: &here.target,
            post: None,
        };
        let reply = match get(dial, limits, &asked, PAGE_MAX).await {
            Ok(reply) => reply,
            Err(fail) if steps == 0 => return Err(fail),
            Err(fail) => {
                return Err(Fail {
                    why: format!("it sends on to {}, and there: {}", shown(&here), fail.why),
                    ..fail
                });
            }
        };
        server = reply
            .head
            .header("server")
            .map(str::to_owned)
            .filter(|server| !server.is_empty())
            .or(server);
        cookies.extend(
            reply
                .head
                .headers
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
                .map(|(_, value)| cookie(value)),
        );
        let onward = reply
            .head
            .header("location")
            .filter(|_| matches!(reply.head.status, 301 | 302 | 303 | 307 | 308));
        let Some(onward) = onward else { break reply };
        if steps == REDIRECTS {
            note = Some("it sends on and on; the fourth time was not followed".to_owned());
            break reply;
        }
        match onward_on(&here, onward, dial.address()) {
            Ok(next) => here = next,
            Err(why) => {
                note = Some(why);
                break reply;
            }
        }
        steps += 1;
    };

    let text = String::from_utf8_lossy(&reply.body);
    let title = title(&text);
    let mut seen = vec![Observation::value(
        "http.status",
        reply.head.status,
        at,
        via,
    )];
    if let Some(note) = note {
        seen[0] = seen[0].clone().because(&note);
    }
    for (field, value) in [
        ("http.server", server),
        ("http.title", title),
        ("http.realm", reply.realm()),
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            let value = util::cut(&value, FIELD_MAX).to_owned();
            seen.push(Observation::value(field, value, at, via));
        }
    }
    if let Some(cookies) = one_or_all(cookies) {
        seen.push(Observation::value("http.cookie", cookies, at, via));
    }
    // A page that asks for a login shows its icon only after one.
    let then = (200..300)
        .contains(&reply.head.status)
        .then(|| icon_of(&here, &text, dial.address()))
        .into_iter()
        .collect();
    Ok(Told {
        then,
        ..Told::answered(seen)
    })
}

/// An address of a page without what follows the question mark: that may be the number of the visit.
fn shown(at: &Url) -> String {
    let target = at.target.split('?').next().unwrap_or_default();
    Url {
        target: target.to_owned(),
        ..at.clone()
    }
    .to_string()
}

/// Where a redirect leads, when that is on the same device and not at a port that prints.
fn onward_on(here: &Url, location: &str, address: IpAddr) -> Result<Url, String> {
    let next = here
        .join(location)
        .map_err(|_| "it sends on to something that is no address".to_owned())?;
    if next.host.parse::<IpAddr>().ok() != Some(address) {
        return Err("it sends on to another host, which was not asked".to_owned());
    }
    if manners::PRINTS_WHAT_ARRIVES.contains(&next.port) {
        return Err("it sends on to a port that prints what arrives".to_owned());
    }
    Ok(next)
}

fn icon_of(here: &Url, page: &str, address: IpAddr) -> Trace {
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<link\b[^>]{0,1024}>").expect("never changes"));
    static REL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\brel\s*=\s*["']?(?:shortcut\s+)?icon\b"#).expect("never changes")
    });
    static HREF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\bhref\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+))"#)
            .expect("never changes")
    });
    let named = LINK
        .find_iter(page)
        .map(|link| link.as_str())
        .filter(|link| REL.is_match(link))
        .filter_map(|link| HREF.captures(link))
        .filter_map(|found| {
            (1..=3)
                .find_map(|nth| found.get(nth))
                .map(|href| href.as_str().to_owned())
        })
        .find_map(|href| onward_on(here, &href, address).ok());
    let at = named.unwrap_or_else(|| Url {
        target: "/favicon.ico".to_owned(),
        ..here.clone()
    });
    Trace::Icon {
        port: at.port,
        tls: at.https,
        path: at.target,
    }
}

/// The title as it stands in the page, entities and all, because that is how the collections of
/// known titles have it.
fn title(page: &str) -> Option<String> {
    static TITLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<title\b[^>]*>(.*?)(?:</title|$)").expect("a pattern that never changes")
    });
    let found = TITLE.captures(page)?.get(1)?.as_str();
    let words: Vec<&str> = found.split_whitespace().collect();
    Some(words.join(" "))
}

/// A cookie by its name and what goes with it, without the number of the visit.
fn cookie(text: &str) -> String {
    let (pair, rest) = match text.split_once(';') {
        Some((pair, rest)) => (pair, format!(";{rest}")),
        None => (text, String::new()),
    };
    // One without a name is all value.
    let (name, value) = match pair.split_once('=') {
        Some((name, value)) => (format!("{name}="), value),
        None => (String::new(), pair),
    };
    let value = if value.len() > COOKIE_MAX {
        "…"
    } else {
        value
    };
    util::cut(&format!("{name}{value}{rest}"), FIELD_MAX).to_owned()
}

pub(super) async fn icon(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    tls: bool,
    path: &str,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let asked = Asked {
        port,
        tls,
        path,
        post: None,
    };
    let reply = get(dial, limits, &asked, ICON_MAX).await?;
    let front = reply.body.trim_ascii_start();
    let is_page = front.get(..2) == Some(b"<!")
        || front
            .get(..5)
            .is_some_and(|front| front.eq_ignore_ascii_case(b"<html"));
    let why = if reply.head.status != 200 {
        "it has no icon"
    } else if is_page || front.is_empty() {
        // Small web servers answer every address with their page, or with nothing.
        "what it gives as its icon is none"
    } else if !reply.whole {
        "its icon is too large to be a known one"
    } else {
        ""
    };
    if !why.is_empty() {
        return Ok(Told::answered(vec![
            Observation::nothing("http.icon.mmh3", State::Empty, at, via).because(why),
        ]));
    }
    Ok(Told::answered(vec![
        Observation::value("http.icon.mmh3", icon_number(&reply.body), at, via),
        Observation::value(
            "http.icon.md5",
            hex::encode(Md5::digest(&reply.body)),
            at,
            via,
        ),
    ]))
}

/// The number the open lists of icons use: MurmurHash3 with 32 bits, as a signed number, over the
/// picture in Base64 the way Python's `encodebytes` writes it, in lines of 76 letters with an end
/// of line after each, the last one too.
pub(super) fn icon_number(picture: &[u8]) -> i32 {
    let flat = STANDARD.encode(picture);
    let mut text = Vec::with_capacity(flat.len() + flat.len() / 76 + 1);
    for line in flat.as_bytes().chunks(76) {
        text.extend_from_slice(line);
        text.push(b'\n');
    }
    murmur3(&text) as i32
}

/// MurmurHash3, x86, 32 bits, seed 0 (Austin Appleby, public domain).
fn murmur3(bytes: &[u8]) -> u32 {
    let mix = |word: u32| {
        word.wrapping_mul(0xcc9e_2d51)
            .rotate_left(15)
            .wrapping_mul(0x1b87_3593)
    };
    let mut hash = 0u32;
    let (words, rest) = bytes.as_chunks::<4>();
    for word in words {
        hash = (hash ^ mix(u32::from_le_bytes(*word)))
            .rotate_left(13)
            .wrapping_mul(5)
            .wrapping_add(0xe654_6b64);
    }
    if !rest.is_empty() {
        let last = rest
            .iter()
            .rev()
            .fold(0u32, |word, byte| word << 8 | u32::from(*byte));
        hash ^= mix(last);
    }
    hash ^= bytes.len() as u32;
    hash = (hash ^ hash >> 16).wrapping_mul(0x85eb_ca6b);
    hash = (hash ^ hash >> 13).wrapping_mul(0xc2b2_ae35);
    hash ^ hash >> 16
}

/// A question only one maker's firmware knows an answer to. A refusal is one.
pub(super) async fn question(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    tls: bool,
    question: &WebQuestion,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    // The packs are checked for this when they are read. A question is sent from here, so it is
    // looked at once more: nothing but a path on this device.
    let is_path = question.path.starts_with('/')
        && !question.path.starts_with("//")
        && question.path.bytes().all(|byte| byte.is_ascii_graphic());
    if !is_path {
        return Err(Fail::broken("the question is no path on a device"));
    }
    let body = question.body.as_deref().unwrap_or_default();
    let asked = Asked {
        port,
        tls,
        path: &question.path,
        post: question
            .post
            .then_some(("application/json", body.as_bytes())),
    };
    let reply = get(dial, limits, &asked, PAGE_MAX).await?;
    let seen = question
        .read(reply.head.status, reply.realm().as_deref(), &reply.body)
        .into_iter()
        .map(|(field, value)| Observation::value(&field, value, at, via))
        .collect();
    Ok(Told::answered(seen))
}

pub(super) async fn description(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    path: &str,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let asked = Asked {
        port,
        tls: false,
        path,
        post: None,
    };
    let reply = document(get(dial, limits, &asked, limits.bytes).await?)?;
    ssdp::read_description(&reply, at, via)
        .map(Told::answered)
        .map_err(Fail::broken)
}

pub(super) async fn ws_description(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    path: &str,
    endpoint: &str,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let question = wsd::describe(endpoint);
    let asked = Asked {
        port,
        tls: false,
        path,
        post: Some(("application/soap+xml", question.as_bytes())),
    };
    let reply = document(get(dial, limits, &asked, limits.bytes).await?)?;
    wsd::read_description(&reply, at, via)
        .map(Told::answered)
        .map_err(Fail::broken)
}

/// The body of an answer that is one. Nothing is followed from here: where the description stands
/// was the device's own word, and a second address would be somebody else's.
fn document(reply: Reply) -> Result<Vec<u8>, Fail> {
    match reply.head.status {
        200 => Ok(reply.body),
        401 | 403 => Err(Fail {
            state: State::NeedsLogin,
            end: End::Other,
            why: "it shows its description only after a login".to_owned(),
        }),
        status => Err(Fail::broken(format!(
            "it answers the question for its description with {status}"
        ))),
    }
}
