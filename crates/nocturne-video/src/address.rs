//! Addresses of streams, and what in them is nobody's business.
//!
//! A login has no place in an address: addresses are shown, logged and written
//! into exports. Beside the host it is refused, or taken out and handed over.
//! But some makes want it in the path or in the query, so there it has to stay,
//! and is left out of everything that is shown.

use std::fmt;
use std::net::{IpAddr, Ipv6Addr};
use std::ops::Range;
use std::str::FromStr;

use nocturne_transport::digest::Login;

/// The longest address. The longest a maker documents has some 200 signs, one
/// with a session's name in it 600.
const MAX_ADDRESS: usize = 2048;

/// The address of a stream: `rtsp://192.0.2.14:554/cam/live?channel=1`.
///
/// `Debug` and `Display` leave out a login that stands in its path or query;
/// the whole of it goes to the device and nowhere else.
#[derive(Clone, PartialEq, Eq)]
pub struct Address {
    tls: bool,
    /// Without the brackets an IPv6 address has here.
    host: String,
    port: Option<u16>,
    /// From the first slash or question mark on, as it is sent.
    rest: String,
}

/// Why something is no address of a stream. No sentence repeats it: it may
/// hold a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BadAddress {
    /// There is a login before the host.
    #[error("a name and a password do not belong into the address; they are kept apart from it")]
    HoldsLogin,
    /// It begins with something else, `http://` for example.
    #[error("the address of a stream begins with rtsp:// or rtsps://")]
    NotAStream,
    /// There is no host in it, or none that can be one.
    #[error("there is no device in this address")]
    NoHost,
    /// Longer than anything that is one.
    #[error("the address is too long")]
    TooLong,
    /// It has a line end or another sign in it that no request can carry.
    #[error("there is a sign in the address that cannot be sent")]
    Unsendable,
}

impl FromStr for Address {
    type Err = BadAddress;

    /// Refuses an address with a login beside its host. Without a scheme it is
    /// taken for `rtsp://`.
    fn from_str(text: &str) -> Result<Self, BadAddress> {
        match Self::split(text)? {
            (address, None) => Ok(address),
            (_, Some(_)) => Err(BadAddress::HoldsLogin),
        }
    }
}

impl Address {
    /// Takes out the login that stands beside the host, for an address a
    /// person typed or another program exported. It belongs into the vault.
    ///
    /// ```
    /// use nocturne_video::Address;
    ///
    /// let typed = "rtsp://guard:p%40ss@192.0.2.14/live";
    /// let (address, login) = Address::take_apart(typed).unwrap();
    /// assert_eq!(address.to_string(), "rtsp://192.0.2.14/live");
    /// assert_eq!(login.unwrap().name(), "guard");
    /// assert!(typed.parse::<Address>().is_err());
    /// ```
    pub fn take_apart(text: &str) -> Result<(Self, Option<Login>), BadAddress> {
        let (address, login) = Self::split(text)?;
        let login = login.map(|login| {
            let (name, password) = login.split_once(':').unwrap_or((login, ""));
            Login::new(decoded(name), decoded(password))
        });
        Ok((address, login))
    }

    /// The address, and what stands beside its host.
    fn split(text: &str) -> Result<(Self, Option<&str>), BadAddress> {
        let text = text.trim();
        if text.len() > MAX_ADDRESS {
            return Err(BadAddress::TooLong);
        }
        if text.chars().any(char::is_control) {
            return Err(BadAddress::Unsendable);
        }
        let (mut tls, mut after) = (false, text);
        // Some devices write it twice.
        while let Some((scheme, rest)) = after.split_once("://") {
            if scheme.eq_ignore_ascii_case("rtsp") {
                tls = false;
            } else if scheme.eq_ignore_ascii_case("rtsps") {
                tls = true;
            } else if scheme.contains(['/', '?', '@', '.', ':']) {
                // It belongs to an address inside this one.
                break;
            } else {
                return Err(BadAddress::NotAStream);
            }
            after = rest;
        }
        let (login, after) = login_beside(after);
        let end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let (host, port) = host_and_port(&after[..end]).ok_or(BadAddress::NoHost)?;
        let rest = sendable(&after[end..]);
        Ok((
            Self {
                tls,
                host,
                port,
                rest,
            },
            login,
        ))
    }

    /// The device: a name or an address, IPv6 without brackets.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port, 554 or, with TLS, 322 where none is written.
    pub fn port(&self) -> u16 {
        self.port.unwrap_or(if self.tls { 322 } else { 554 })
    }

    /// Whether the stream is asked for inside TLS (`rtsps://`).
    pub fn tls(&self) -> bool {
        self.tls
    }

    /// Whether a login stands in its path or query. Such an address is a
    /// secret as a whole.
    pub fn holds_login(&self) -> bool {
        !logins(&self.rest).is_empty()
    }

    /// Whether a text holds something of a login that stands in this address:
    /// a device can repeat what it was asked by in anything it says.
    pub(crate) fn repeated_in(&self, text: &str) -> bool {
        logins(&self.rest)
            .into_iter()
            .map(|login| &self.rest[login])
            .any(|login| text.contains(login) || text.contains(&decoded(login)))
    }

    /// All of it, for the device.
    pub(crate) fn sent(&self) -> String {
        format!("{}{}", self.before_path(), self.rest)
    }

    fn before_path(&self) -> String {
        let scheme = if self.tls { "rtsps" } else { "rtsp" };
        let mut text = if self.host.contains(':') {
            format!("{scheme}://[{}]", self.host)
        } else {
            format!("{scheme}://{}", self.host)
        };
        if let Some(port) = self.port {
            text.push_str(&format!(":{port}"));
        }
        text
    }

    /// The device and its port, to tell two devices apart.
    pub(crate) fn place(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port())
        } else {
            format!("{}:{}", self.host, self.port())
        }
    }

    /// What the device calls this address or a part of its stream. It is asked
    /// for on the connection that stands, so of an address with another host in
    /// it only the path counts: cameras behind a translated address write
    /// their inner one, and no login can go anywhere else this way.
    pub(crate) fn named(&self, name: &str, joined: Joined) -> Option<Named> {
        let name = name.trim();
        if name == "*" || name.is_empty() {
            return Some(Named {
                address: self.clone(),
                elsewhere: None,
            });
        }
        if name.contains("://") {
            return self.absolute(name);
        }
        let from_root = name.starts_with('/');
        let rest = match (joined, from_root) {
            (Joined::Behind, false) | (Joined::Replacing, true) => {
                let slash = if self.rest.ends_with('/') { "" } else { "/" };
                format!("{}{slash}{}", self.rest, name.trim_start_matches('/'))
            }
            (_, true) => name.to_owned(),
            (_, false) => {
                let path = self.rest.split('?').next().unwrap_or_default();
                let folder = path.rfind('/').map_or("", |slash| &path[..slash]);
                format!("{folder}/{name}")
            }
        };
        self.with(&rest)
    }

    /// The base a device names for the parts of its stream (`Content-Base`),
    /// which some write without its scheme.
    pub(crate) fn based(&self, name: &str) -> Option<Named> {
        self.absolute(name.trim())
    }

    fn absolute(&self, name: &str) -> Option<Named> {
        let (named, _) = Self::split(name).ok()?;
        let elsewhere = (!named.host.eq_ignore_ascii_case(&self.host)).then(|| named.place());
        self.with(&named.rest)
            .map(|here| Named { elsewhere, ..here })
    }

    fn with(&self, rest: &str) -> Option<Named> {
        (rest.len() <= MAX_ADDRESS && !rest.chars().any(char::is_control)).then(|| Named {
            address: Self {
                rest: sendable(rest),
                ..self.clone()
            },
            elsewhere: None,
        })
    }
}

/// An address made of what a device named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) address: Address,
    /// The device wrote another one's name into it.
    pub(crate) elsewhere: Option<String>,
}

/// How the name of a part is put to the address of the whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joined {
    /// Behind it, with a slash between: what cameras mean.
    Behind,
    /// In place of what follows its last slash: what the standard for
    /// addresses says (RFC 3986, 5.2).
    Replacing,
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.before_path())?;
        let mut from = 0;
        for login in logins(&self.rest) {
            f.write_str(&self.rest[from..login.start])?;
            f.write_str("…")?;
            from = login.end;
        }
        f.write_str(&self.rest[from..])
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Address({self})")
    }
}

/// Cuts off a login before the host. Passwords are typed as they are, with
/// slashes and question marks that should have been encoded, so the last sign
/// counts behind which a device can stand.
fn login_beside(text: &str) -> (Option<&str>, &str) {
    let end = text.find(['/', '?', '#']).unwrap_or(text.len());
    if let Some(at) = text[..end].rfind('@') {
        return (Some(&text[..at]), &text[at + 1..]);
    }
    // No name of a login is the address of a device: behind one of those the
    // sign belongs to the path (`192.0.2.14/talk?to=desk@192.0.2.20`).
    let numbers = |host: String| host.parse::<IpAddr>().is_ok();
    if host_and_port(&text[..end]).is_some_and(|(host, _)| numbers(host)) {
        return (None, text);
    }
    // `name:pa/ss@192.0.2.14/live`: what stands before the slash looks like a
    // name and a port at most, and a device follows the sign.
    if text[..end].contains(':') || end < text.len() {
        for (at, _) in text.rmatch_indices('@') {
            let after = &text[at + 1..];
            let end = after.find(['/', '?', '#']).unwrap_or(after.len());
            let device = host_and_port(&after[..end]).is_some_and(|(host, port)| {
                port.is_some() || host.contains(':') || host.parse::<std::net::Ipv4Addr>().is_ok()
            });
            if device && !text[..at].contains("://") {
                return (Some(&text[..at]), after);
            }
        }
    }
    (None, text)
}

fn host_and_port(text: &str) -> Option<(String, Option<u16>)> {
    if text.parse::<Ipv6Addr>().is_ok() {
        return Some((text.to_owned(), None));
    }
    let (host, port) = match text.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = rest.split_once(']')?;
            // The name of an interface may stand behind it.
            let bare = host.split('%').next().unwrap_or_default();
            bare.parse::<Ipv6Addr>().ok()?;
            (host, port.strip_prefix(':').unwrap_or(port))
        }
        None => {
            let (host, port) = text.rsplit_once(':').unwrap_or((text, ""));
            let fits = |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '.' | '_');
            if host.is_empty() || !host.chars().all(fits) {
                return None;
            }
            (host, port)
        }
    };
    let port = match port {
        "" => None,
        port => Some(port.parse().ok().filter(|&port| port > 0)?),
    };
    Some((host.to_owned(), port))
}

/// Encodes what would end the address in a request or in a signed line: spaces,
/// quotation marks, backslashes, and everything that is not ASCII.
fn sendable(rest: &str) -> String {
    let mut text = String::with_capacity(rest.len());
    for byte in rest.bytes() {
        if byte.is_ascii_graphic() && !matches!(byte, b'"' | b'\\') {
            text.push(char::from(byte));
        } else {
            text.push_str(&format!("%{byte:02X}"));
        }
    }
    text
}

fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let digit = |at: usize| char::from(*after.get(at)?).to_digit(16);
        match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high << 4 | low) as u8);
                rest = &after[2..];
            }
            _ => {
                bytes.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

/// Parts of names under which a login, or something as good as one, stands in
/// an address.
const NAMES: [&str; 14] = [
    "user", "usr", "login", "account", "pass", "pwd", "psw", "passwd", "token", "ticket", "auth",
    "secret", "sign", "key",
];

/// Where in a path or query a login stands. It would rather hide too much: a
/// value goes on until the next name begins, whatever signs are in it, because
/// a password may have any.
fn logins(rest: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    // Every `name=`: from where to where the name goes.
    let names: Vec<Range<usize>> = rest
        .match_indices('=')
        .filter_map(|(at, _)| {
            let letters = rest[..at]
                .bytes()
                .rev()
                .take_while(u8::is_ascii_alphanumeric)
                .count();
            (letters > 0).then_some(at - letters..at)
        })
        .collect();
    for (number, name) in names.iter().enumerate() {
        let word = rest[name.clone()].to_ascii_lowercase();
        if !(NAMES.iter().any(|part| word.contains(part)) || word == "pw") {
            continue;
        }
        let from = name.end + 1;
        // Up to the sign before the next name, if one stands there: in
        // `auth=YWJj==` the second sign of equality has a name before it that
        // is the value.
        let end = names[number + 1..]
            .iter()
            .find(|next| next.start > from)
            .map_or(rest.len(), |next| next.start - 1);
        if from < end {
            found.push(from..end);
        }
    }
    // An address inside this one, as programs that pass streams on have them.
    for (at, _) in rest.match_indices("://") {
        let from = at + 3;
        let end = rest[from..]
            .find("://")
            .map_or(rest.len(), |end| from + end);
        if let Some(sign) = rest[from..end].rfind('@') {
            found.push(from..from + sign);
        }
    }
    found.sort_by_key(|range| range.start);
    // Never the same sign twice, or `Display` would run backwards.
    let mut apart: Vec<Range<usize>> = Vec::new();
    for range in found {
        match apart.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => apart.push(range),
        }
    }
    apart
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Address {
        text.parse().unwrap()
    }

    #[test]
    fn an_address_is_sent_as_it_was_typed() {
        for text in [
            "rtsp://192.0.2.14/cam/realmonitor?channel=1&subtype=0",
            "rtsp://192.0.2.14:8554/",
            "rtsps://console.example:7441/Xb3?enableSrtp",
            "rtsp://[2001:db8::14]:554/live",
            "rtsp://192.0.2.14",
            "rtsp://192.0.2.14/?inst=1",
        ] {
            assert_eq!(read(text).sent(), text);
            assert_eq!(read(text).to_string(), text);
        }
        assert_eq!(
            read("RTSP://192.0.2.14/live").sent(),
            "rtsp://192.0.2.14/live"
        );
        assert_eq!(
            read("192.0.2.14:554/live").sent(),
            "rtsp://192.0.2.14:554/live"
        );
        assert_eq!(
            read("rtsp://2001:db8::14/live").sent(),
            "rtsp://[2001:db8::14]/live"
        );
        assert_eq!(
            read("rtsp://rtsp://192.0.2.14/live").sent(),
            "rtsp://192.0.2.14/live"
        );
        // What would break a request line or a quoted word.
        assert_eq!(
            read("rtsp://192.0.2.14/Süd tor \"3\"").sent(),
            "rtsp://192.0.2.14/S%C3%BCd%20tor%20%223%22"
        );
        let plain = read("rtsp://192.0.2.14/live");
        assert_eq!(
            (plain.host(), plain.port(), plain.tls()),
            ("192.0.2.14", 554, false)
        );
        assert_eq!(read("rtsps://192.0.2.14/live").port(), 322);
        for (text, why) in [
            ("http://192.0.2.14/live", BadAddress::NotAStream),
            ("rtsp:///live", BadAddress::NoHost),
            ("", BadAddress::NoHost),
            ("rtsp://192.0.2.14:0/live", BadAddress::NoHost),
            ("rtsp://192.0.2.14:99999/live", BadAddress::NoHost),
            ("rtsp://ga te/live", BadAddress::NoHost),
            ("rtsp://192.0.2.14/a\r\nX: y", BadAddress::Unsendable),
        ] {
            assert_eq!(text.parse::<Address>(), Err(why), "{text}");
        }
        let long = format!("rtsp://192.0.2.14/{}", "a".repeat(MAX_ADDRESS));
        assert_eq!(long.parse::<Address>(), Err(BadAddress::TooLong));
    }

    #[test]
    fn a_login_beside_the_host_is_refused_or_taken_out_whatever_signs_it_has() {
        for (text, address) in [
            (
                "rtsp://guard:SECRET@192.0.2.14/live",
                "rtsp://192.0.2.14/live",
            ),
            ("guard:SECRET@192.0.2.14/live", "rtsp://192.0.2.14/live"),
            (
                "rtsp://guard:a@SECRET@cam.example/live",
                "rtsp://cam.example/live",
            ),
            (
                "rtsp://guard:SECRET/%2F?x#@192.0.2.14:554/live",
                "rtsp://192.0.2.14:554/live",
            ),
            (
                "rtsp://guard:12/SECRET@192.0.2.14/live",
                "rtsp://192.0.2.14/live",
            ),
            (
                "rtsp://guard:SECRET:x@[2001:db8::14]/live",
                "rtsp://[2001:db8::14]/live",
            ),
        ] {
            let refused = text.parse::<Address>();
            assert_eq!(refused, Err(BadAddress::HoldsLogin), "{text}");
            assert!(!format!("{refused:?} {}", refused.clone().unwrap_err()).contains("SECRET"));
            let (read, login) = Address::take_apart(text).unwrap();
            assert_eq!(read.to_string(), address, "{text}");
            assert_eq!(login.unwrap().name(), "guard");
        }
        // A sign that belongs to the path stays there.
        for whole in [
            "rtsp://192.0.2.14/talk?to=desk@192.0.2.20",
            "rtsp://192.0.2.14:554/talk/desk@192.0.2.20:5060/a",
            "rtsp://[2001:db8::14]/desk@192.0.2.20",
        ] {
            let (address, login) = Address::take_apart(whole).unwrap();
            assert!(login.is_none(), "{whole}");
            assert_eq!(address.sent(), whole);
        }
        let (address, login) = Address::take_apart("rtsp://192.0.2.14/live/yard@night").unwrap();
        assert_eq!(address.sent(), "rtsp://192.0.2.14/live/yard@night");
        assert!(login.is_none());
        assert_eq!(decoded("p%40s%zz%"), "p@s%zz%");
    }

    /// Forms found in makers' documents and in lists of addresses; the logins
    /// are invented.
    #[test]
    fn an_address_never_shows_a_login() {
        for (sent, shown) in [
            (
                "rtsp://192.0.2.14/user=guard&password=SECRET&channel=1&stream=0.sdp?",
                "rtsp://192.0.2.14/user=…&password=…&channel=1&stream=0.sdp?",
            ),
            (
                "rtsp://192.0.2.14/user=guard_password=SE_CRET_channel=1_stream=0.sdp?real_stream",
                "rtsp://192.0.2.14/user=…_password=…_channel=1_stream=0.sdp?real_stream",
            ),
            (
                "rtsp://192.0.2.14/11?loginuse=guard&loginpas=SE/CRET&SECRET",
                "rtsp://192.0.2.14/11?loginuse=…&loginpas=…",
            ),
            (
                "rtsp://192.0.2.14/h264?auth=R3VhcmQ6U0VDUkVU==&ch=1",
                "rtsp://192.0.2.14/h264?auth=…&ch=1",
            ),
            (
                "rtsp://192.0.2.14/relay/rtsp://guard:SE/CRET@192.0.2.15/live",
                "rtsp://192.0.2.14/relay/rtsp://…@192.0.2.15/live",
            ),
            (
                "rtsp://192.0.2.14/live?pw=SECRET",
                "rtsp://192.0.2.14/live?pw=…",
            ),
        ] {
            let address = read(sent);
            assert_eq!(address.sent(), sent, "the device gets all of it");
            assert_eq!(address.to_string(), shown);
            assert_eq!(format!("{address:?}"), format!("Address({shown})"));
            assert!(address.holds_login());
        }
        assert!(!read("rtsp://192.0.2.14/cam?channel=1&subtype=0").holds_login());
    }

    #[test]
    fn a_part_is_asked_for_where_the_whole_was() {
        let base = read("rtsp://192.0.2.14/cam?channel=1&proto=Onvif");
        let part = |name: &str, how| base.named(name, how).unwrap();
        let sent = |name: &str, how| part(name, how).address.sent();
        assert_eq!(
            sent("trackID=0", Joined::Behind),
            "rtsp://192.0.2.14/cam?channel=1&proto=Onvif/trackID=0"
        );
        assert_eq!(
            sent("trackID=0", Joined::Replacing),
            "rtsp://192.0.2.14/trackID=0"
        );
        assert_eq!(sent("*", Joined::Behind), base.sent());
        assert_eq!(
            sent("/media/1", Joined::Behind),
            "rtsp://192.0.2.14/media/1"
        );
        let slash = base.based("192.0.2.14:554/stream0/").unwrap().address;
        assert_eq!(slash.sent(), "rtsp://192.0.2.14/stream0/");
        assert_eq!(
            slash
                .named("track1", Joined::Behind)
                .unwrap()
                .address
                .sent(),
            "rtsp://192.0.2.14/stream0/track1"
        );

        // Whole addresses: our device, and one that is another, or the same
        // one as it sees itself.
        assert_eq!(
            part("rtsp://192.0.2.14/a/video", Joined::Behind).elsewhere,
            None
        );
        let inner = part("rtsp://10.9.8.7:8554/a/video", Joined::Behind);
        assert_eq!(inner.address.sent(), "rtsp://192.0.2.14/a/video");
        assert_eq!(inner.elsewhere.as_deref(), Some("10.9.8.7:8554"));
        assert_eq!(base.named("a\r\nb", Joined::Behind), None);
        assert_eq!(base.named("http://192.0.2.14/a", Joined::Behind), None);
    }
}
