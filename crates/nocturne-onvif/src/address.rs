//! Addresses a device names: whether they are its own, and how to show one
//! without the login that some devices put in it.

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize, Serializer};

use crate::call::Reached;
use crate::secrets::Secrets;

/// The longest address that is believed to be one.
const MAX_ADDRESS: usize = 2048;

/// An address a device named, taken apart.
///
/// A login in it is left out for good: cameras answer with
/// `rtsp://admin:password@…`, and the caller signs in with the login it has.
/// A login in the *path* or the *query* cannot be left out, because without it
/// the address does not work; it is kept, [`Address::is_secret`] says so, and
/// whatever shows the address shows stars in its place.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    scheme: String,
    host: String,
    port: Option<u16>,
    /// Path and query, with the first slash.
    path: String,
    /// The same with stars where a login stands in it.
    shown: String,
    had_login: bool,
}

/// The device named somebody else's address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("the device names an address that is not its own: {said}, reached at {reached}")]
pub struct Elsewhere {
    pub said: String,
    pub reached: String,
}

impl Address {
    /// Takes an address apart, lenient about what devices are known to write:
    /// a port twice, a login with signs in it that should have been escaped,
    /// space around it.
    pub fn read(text: &str) -> Option<Address> {
        let text = text.trim();
        if text.is_empty() || text.len() > MAX_ADDRESS || text.chars().any(|c| c.is_control()) {
            return None;
        }
        let (scheme, rest) = text.split_once("://")?;
        if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        let ends = |text: &str| text.find(['/', '?', '#']).unwrap_or(text.len());
        let mut end = ends(rest);
        let mut from = 0;
        if let Some(at) = rest[..end].rfind('@') {
            from = at + 1;
        } else if let Some(at) = rest
            .match_indices('@')
            .map(|(at, _)| at)
            .find(|at| hides_a_login(rest, end, *at))
        {
            from = at + 1;
            end = from + ends(&rest[from..]);
        }
        let (host, port) = host_and_port(&rest[from..end])?;
        // What follows a `#` is for a browser and never sent.
        let path = rest[end..].split('#').next().unwrap_or("");
        let path = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Some(Address {
            scheme: scheme.to_ascii_lowercase(),
            host,
            port,
            shown: hide(&path),
            path,
            had_login: from > 0,
        })
    }

    /// The same, with these secrets starred out as well: a password in the
    /// path without a name beside it is known only by what it is.
    pub fn knowing(mut self, secrets: &Secrets) -> Address {
        self.shown = secrets.out_of(&self.shown);
        self
    }

    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    /// The host as the device wrote it, an address of IPv6 without brackets.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port, or the usual one of the scheme.
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(usual_port(&self.scheme))
    }

    /// Path and query, ready to be sent. It may hold a login: look at
    /// [`Address::is_secret`] before it goes into a log or a document.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// `true` when the device had written a login into it, which was left out.
    pub fn had_login(&self) -> bool {
        self.had_login
    }

    /// `true` when something in its path or query looks like a password. Such
    /// an address is a secret as a whole.
    pub fn is_secret(&self) -> bool {
        self.shown != self.path
    }

    /// What stands in a request's `Host` line: the port only where it is not
    /// the usual one, as every other client does it.
    pub fn host_line(&self) -> String {
        match self.port {
            Some(port) if port != usual_port(&self.scheme) => {
                format!("{}:{port}", bracketed(&self.host))
            }
            _ => bracketed(&self.host),
        }
    }

    /// The whole address, for opening it. Holds whatever [`Address::path`]
    /// holds, so it is not for showing.
    pub fn open(&self) -> String {
        format!("{}://{}{}", self.scheme, self.host_line(), self.path)
    }

    /// The same place on this device as it was reached: another host and port,
    /// the path as it is.
    pub(crate) fn on(&self, scheme: &str, host: &str, port: u16) -> Address {
        Address {
            scheme: scheme.to_owned(),
            host: host.to_owned(),
            port: Some(port),
            path: self.path.clone(),
            shown: self.shown.clone(),
            had_login: self.had_login,
        }
    }

    /// `true` when this is an address of the device that was reached.
    pub fn is_own(&self, reached: &Reached) -> bool {
        let host = plain(&self.host);
        // A device that was never told its address calls itself these.
        if host.is_empty() || host == "localhost" {
            return true;
        }
        if let Ok(ip) = host.parse::<IpAddr>()
            && (ip.is_unspecified() || ip.is_loopback())
        {
            return true;
        }
        std::iter::once(&reached.host)
            .chain(&reached.also)
            .any(|own| plain(own) == host)
    }

    pub(crate) fn elsewhere(&self, reached: &Reached) -> Elsewhere {
        Elsewhere {
            said: self.to_string(),
            reached: format!("{}:{}", bracketed(&reached.host), reached.port),
        }
    }
}

fn usual_port(scheme: &str) -> u16 {
    match scheme {
        "https" => 443,
        "rtsp" => 554,
        "rtsps" => 322,
        _ => 80,
    }
}

/// `true` for `admin:12/34@10.0.0.5/…`, where the first slash belongs to a
/// password that should have been escaped. Read by the rules, the host would
/// be "admin" and the password would stand in every message about it.
///
/// Not when an address of its own stands first: `10.0.0.5/live@main` is a
/// path with an odd sign in it.
fn hides_a_login(rest: &str, end: usize, at: usize) -> bool {
    let first = host_and_port(&rest[..end]);
    if first.is_some_and(|(host, _)| plain(&host).parse::<IpAddr>().is_ok()) {
        return false;
    }
    let after = &rest[at + 1..];
    let after = &after[..after.find(['/', '?', '#']).unwrap_or(after.len())];
    host_and_port(after).is_some_and(|(host, _)| host.contains(['.', ':']))
}

/// `host`, `host:80`, `[fe80::1]:80`, and `host:80:80`, which has been seen.
fn host_and_port(place: &str) -> Option<(String, Option<u16>)> {
    let (host, rest) = if let Some(rest) = place.strip_prefix('[') {
        rest.split_once(']')?
    } else if place.matches(':').count() > 1 && place.parse::<std::net::Ipv6Addr>().is_ok() {
        // An address of IPv6 without its brackets.
        (place, "")
    } else {
        match place.find(':') {
            Some(at) => place.split_at(at),
            None => (place, ""),
        }
    };
    let fits = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '%');
    if !host.chars().all(fits) {
        return None;
    }
    let port = match rest.strip_prefix(':') {
        None if rest.is_empty() => None,
        None => return None,
        Some("") => None,
        Some(ports) => Some(ports.split(':').next()?.parse().ok()?),
    };
    Some((host.to_owned(), port))
}

/// A host in one spelling: small letters, no brackets, no zone, addresses of
/// IPv6 in their short form.
fn plain(host: &str) -> String {
    let host = host.trim_matches(['[', ']']);
    let host = host.split('%').next().unwrap_or(host).to_ascii_lowercase();
    match host.parse::<IpAddr>() {
        Ok(ip) => ip.to_canonical().to_string(),
        Err(_) => host.trim_end_matches('.').to_owned(),
    }
}

pub(crate) fn bracketed(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

/// A path and query with stars for whatever reads like a login: pairs like
/// `password=…` under the many names makers have for it, whether `&` joins
/// them or `_` inside the path, and `/admin:password/` as a step of the path.
pub(crate) fn hide(path: &str) -> String {
    const NAMES: [&str; 12] = [
        "password",
        "pw",
        "passwd",
        "pass",
        "pwd",
        "psw",
        "auth",
        "token",
        "secret",
        "session",
        "sessionid",
        "key",
    ];
    let is_secret = |name: &str| {
        let name = name.to_ascii_lowercase();
        NAMES.iter().any(|known| name.ends_with(known))
    };
    // The piece at the start of `text`: up to the next sign that can separate
    // two pairs.
    let first = |text: &str| {
        let mut signs = text.char_indices().skip(1);
        signs
            .find(|(_, c)| matches!(c, '/' | '?' | '&' | ';' | '_' | ','))
            .map_or(text.len(), |(at, _)| at)
    };
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while !rest.is_empty() {
        let (piece, next) = rest.split_at(first(rest));
        rest = next;
        if let Some((name, value)) = piece.split_once('=') {
            if value.is_empty() || !is_secret(name) {
                out.push_str(piece);
                continue;
            }
            out.push_str(name);
            out.push_str("=***");
            // The signs that separate pairs may be part of a password: up to
            // the next piece that is a pair of its own, all of it is hidden.
            while !rest.is_empty() && !rest.starts_with(['?', '&']) {
                let (piece, next) = rest.split_at(first(rest));
                if piece.contains('=') {
                    break;
                }
                rest = next;
            }
            continue;
        }
        match piece
            .strip_prefix('/')
            .and_then(|step| step.split_once(':'))
        {
            // A step that begins with a digit is a time or a number.
            Some((name, value))
                if !value.is_empty() && name.starts_with(|c: char| c.is_alphabetic()) =>
            {
                out.push('/');
                out.push_str(name);
                out.push_str(":***");
            }
            _ => out.push_str(piece),
        }
    }
    out
}

/// Without a login wherever it stands, for people and logs.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}://{}", self.scheme, bracketed(&self.host))?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        f.write_str(&self.shown)
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address({self})")
    }
}

/// As it is shown. Whoever needs the real one has the value itself.
impl Serialize for Address {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
