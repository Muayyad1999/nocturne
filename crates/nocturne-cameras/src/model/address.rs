//! Addresses as people type them, and the logins that hide in them.
//!
//! Every camera program shows its stream address as
//! `rtsp://admin:secret@192.0.2.14/…`, some makers put the login into the path
//! or the query instead, and people copy what they see. An address that is
//! kept is shown in lists, written into exports and read by the assistant, so
//! the login is taken out before anything else sees it.

use std::net::IpAddr;
use std::sync::LazyLock;

use regex::Regex;
use zeroize::Zeroizing;

/// An address without whatever login it held.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    pub address: String,
    /// A login, or a part of one, was in it and is gone. What it was is not
    /// kept, not even here.
    pub held_a_login: bool,
}

/// `name=value` pairs of a login, wherever in an address they stand. The
/// value ends where the next part of an address begins; `_` ends it as well
/// only when another `name=` follows, because one family of cameras joins its
/// fields with it and a password may hold one.
static LOGIN_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?P<lead>^|[/?&;_])(?P<name>user(?:name)?|usr|login(?:use|pass?)?|account|pass(?:word|wd)?|pwd|psw|pw|auth|token)=(?P<value>[^&;/?#_]*(?:_[^&;/?#_=]*)*?)(?P<end>$|[&;/?#]|_[a-z0-9]+=)",
    )
    .expect("the expression is a constant")
});

/// Take the login out of an address: before the `@`, in the path, in the
/// query.
pub fn without_login(text: &str) -> Cleaned {
    let text = text.trim();
    let mut held_a_login = false;
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) => (Some(scheme), rest),
        None => (None, text),
    };
    // A password may itself hold `/`, `?` or `@`, typed as it is. So the login
    // ends at the last `@` that is followed by something like a host, and not
    // at the first one.
    let rest = match rest.rfind('@') {
        Some(at) if scheme.is_some() || rest[..at].contains(':') => {
            held_a_login = true;
            &rest[at + 1..]
        }
        _ => rest,
    };
    let mut rest = rest.to_string();
    // One pair at a time: taking one out can bring the next to the front.
    while let Some(found) = LOGIN_PAIR.captures(&rest) {
        held_a_login = true;
        let whole = found.get(0).expect("group 0 is the match").range();
        let lead = &found["lead"];
        let end = &found["end"];
        // Between two neighbours one separator stays, at the end none.
        let joint = match (lead, end) {
            (lead, "") => lead.trim_end_matches(['?', '&', ';', '_']).to_string(),
            (lead, end) if end.starts_with('_') && !lead.is_empty() => {
                format!("{lead}{}", &end[1..])
            }
            ("?" | "/" | "", end) if end.starts_with(['&', ';', '_']) => {
                format!("{lead}{}", &end[1..])
            }
            (lead, end) if lead == end => lead.to_string(),
            ("&" | ";" | "_", end) => end.to_string(),
            (lead, end) => format!("{lead}{end}"),
        };
        rest.replace_range(whole, &joint);
    }
    Cleaned {
        address: match scheme {
            Some(scheme) => format!("{scheme}://{rest}"),
            None => rest,
        },
        held_a_login,
    }
}

/// The login that stood in an address, whole: a user and a password.
///
/// Only for the vault, and only where somebody ticks that it goes there.
/// Everything else asks [`without_login`], which does not say what it was.
pub fn login_in(text: &str) -> Option<(String, Zeroizing<String>)> {
    let text = text.trim();
    let (scheme, rest) = match text.split_once("://") {
        Some((_, rest)) => (true, rest),
        None => (false, text),
    };
    if let Some(at) = rest.rfind('@')
        && let Some((user, password)) = rest[..at].split_once(':')
        && (scheme || !user.is_empty())
    {
        return Some((decoded(user), Zeroizing::new(decoded(password))));
    }
    let mut user = None;
    let mut password = None;
    let mut from = 0;
    while let Some(found) = LOGIN_PAIR.captures_at(rest, from) {
        let value = found.name("value")?;
        let name = found["name"].to_ascii_lowercase();
        if name.starts_with('p') || name.starts_with("loginpa") {
            password = Some(Zeroizing::new(decoded(value.as_str())));
        } else if name.starts_with('u') || name.starts_with("login") || name == "account" {
            user = Some(decoded(value.as_str()));
        }
        // From the end of the value: what ends one pair begins the next.
        from = value.end().max(from + 1);
    }
    Some((user.unwrap_or_default(), password?))
}

/// `%40` is `@`: in an address a password is often written this way.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match pair {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Whether a typed stream address is one a stream can come from.
///
/// None of these reasons repeats what was typed. What cannot be read as an
/// address may be a login that was written in an unusual way, and a reason is
/// shown, kept in the result of a job and logged.
pub fn check_stream(text: &str) -> Result<(), String> {
    let Some((scheme, rest)) = text.split_once("://") else {
        return Err(
            "it is not a stream address: one begins with rtsp://, rtsps://, http:// or https://"
                .into(),
        );
    };
    if !["rtsp", "rtsps", "http", "https"]
        .iter()
        .any(|known| scheme.eq_ignore_ascii_case(known))
    {
        return Err("a stream comes by rtsp, rtsps, http or https".into());
    }
    if text.len() > 2_048 {
        return Err("the stream address is longer than 2048 characters".into());
    }
    if text.chars().any(char::is_whitespace) {
        return Err("the stream address holds a space".into());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, _) = split_port(authority)?;
    if host.is_empty() {
        return Err("the stream address names no host".into());
    }
    check_host(&host)
}

/// What somebody typed where an address belongs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typed {
    pub host: String,
    /// Said with a scheme or after a colon.
    pub http: Option<u16>,
    pub https: Option<u16>,
    pub rtsp: Option<u16>,
    /// The whole of it, where it was a stream's address.
    pub stream: Option<String>,
    pub held_a_login: bool,
}

/// Read `192.0.2.14`, `192.0.2.14:8000`, `http://192.0.2.14:81/`,
/// `rtsp://…/stream`, `[2001:db8::14]:80` or a host name.
pub fn typed(text: &str) -> Result<Typed, String> {
    let cleaned = without_login(text);
    let text = cleaned.address.as_str();
    let mut typed = Typed {
        held_a_login: cleaned.held_a_login,
        ..Typed::default()
    };
    let (scheme, rest) = match text.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => (String::new(), text),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = split_port(authority)?;
    if host.is_empty() {
        return Err("no address in it".into());
    }
    check_host(&host)?;
    typed.host = host;
    match scheme.as_str() {
        "rtsp" | "rtsps" => {
            check_stream(text)?;
            typed.rtsp = port;
            typed.stream = Some(text.to_string());
        }
        "https" => typed.https = port.filter(|port| *port != 443),
        "" | "http" => typed.http = port.filter(|port| *port != 80),
        _ => return Err("a camera is reached by http, https or rtsp".into()),
    }
    Ok(typed)
}

fn check_host(host: &str) -> Result<(), String> {
    let good = host.parse::<IpAddr>().is_ok()
        || (host.len() <= 253
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            // `192.0.2` and `10.0.0.300` are mistyped addresses, not names.
            && !host.chars().all(|c| c.is_ascii_digit() || c == '.'));
    if good {
        Ok(())
    } else {
        Err("it is neither an IP address nor a host name".into())
    }
}

fn split_port(authority: &str) -> Result<(String, Option<u16>), String> {
    let port = |text: &str| {
        text.parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .map(Some)
            .ok_or_else(|| "what stands after the colon is not a port (1 to 65535)".to_string())
    };
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((host, after)) = rest.split_once(']') else {
            return Err("a bracket in it is never closed".into());
        };
        return match after.strip_prefix(':') {
            Some(text) => Ok((host.to_string(), port(text)?)),
            None => Ok((host.to_string(), None)),
        };
    }
    // More than one colon is IPv6 without brackets, which has no port.
    if authority.parse::<IpAddr>().is_ok() {
        return Ok((authority.to_string(), None));
    }
    match authority.split_once(':') {
        Some((host, text)) => Ok((host.to_string(), port(text)?)),
        None => Ok((authority.to_string(), None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_login_in_an_address_is_read_whole_for_the_vault() {
        for (text, login) in [
            (
                "rtsp://admin:ge%40heim@192.0.2.14/live",
                Some(("admin", "ge@heim")),
            ),
            (
                "rtsp://admin:ge@he/im?1@192.0.2.14/live",
                Some(("admin", "ge@he/im?1")),
            ),
            (
                "http://192.0.2.14/snap?user=admin&password=geheim&channel=1",
                Some(("admin", "geheim")),
            ),
            (
                "rtsp://192.0.2.14:554/user=admin_password=geheim_channel=1_stream=0.sdp",
                Some(("admin", "geheim")),
            ),
            (
                "http://192.0.2.14/cgi/snap?loginuse=admin&loginpas=geheim&n=1",
                Some(("admin", "geheim")),
            ),
            // A user alone is no login.
            ("http://192.0.2.14/snap?user=admin", None),
            ("192.0.2.14", None),
        ] {
            let found = login_in(text);
            assert_eq!(
                found
                    .as_ref()
                    .map(|(user, word)| (user.as_str(), word.as_str())),
                login,
                "{text}"
            );
        }
    }

    #[test]
    fn a_login_is_found_wherever_a_maker_hides_it() {
        for (text, clean) in [
            (
                "rtsp://admin:geheim@192.0.2.14:554/live/1",
                "rtsp://192.0.2.14:554/live/1",
            ),
            // Typed as it is, with everything a password may hold.
            (
                "rtsp://admin:ge@he/im?1@192.0.2.14/live",
                "rtsp://192.0.2.14/live",
            ),
            ("admin:geheim@192.0.2.14", "192.0.2.14"),
            (
                "http://192.0.2.14/snap?user=admin&password=geheim&channel=1",
                "http://192.0.2.14/snap?channel=1",
            ),
            (
                "http://192.0.2.14/snap?channel=1&usr=admin&pwd=geheim",
                "http://192.0.2.14/snap?channel=1",
            ),
            (
                "rtsp://192.0.2.14/user=admin&password=geheim&channel=1&stream=0.sdp",
                "rtsp://192.0.2.14/channel=1&stream=0.sdp",
            ),
            (
                "rtsp://192.0.2.14:554/user=admin_password=geheim_channel=1_stream=0.sdp",
                "rtsp://192.0.2.14:554/channel=1_stream=0.sdp",
            ),
            (
                "http://192.0.2.14/cgi/snap?loginuse=admin&loginpas=geheim&n=1",
                "http://192.0.2.14/cgi/snap?n=1",
            ),
            (
                "rtsp://192.0.2.14/live?token=geheim",
                "rtsp://192.0.2.14/live",
            ),
        ] {
            let cleaned = without_login(text);
            assert_eq!(cleaned.address, clean, "{text}");
            assert!(cleaned.held_a_login, "{text}");
            assert!(!cleaned.address.contains("geheim"), "{text}");
        }
    }

    #[test]
    fn an_address_without_a_login_is_left_exactly_as_it_was_typed() {
        for text in [
            "rtsp://192.0.2.14:554/cam/realmonitor?channel=1&subtype=0",
            "192.0.2.14",
            "camera-14.campus.example",
            "rtsp://[2001:db8::14]/media/video1",
            // An `@` that follows no login is part of the path.
            "192.0.2.14/live@1",
        ] {
            assert_eq!(
                without_login(text),
                Cleaned {
                    address: text.to_string(),
                    held_a_login: false
                }
            );
        }
    }

    #[test]
    fn what_people_type_for_an_address_is_read() {
        assert_eq!(typed("192.0.2.14").unwrap().host, "192.0.2.14");
        let with_port = typed("http://192.0.2.14:81/index.html").unwrap();
        assert_eq!(
            (with_port.host.as_str(), with_port.http),
            ("192.0.2.14", Some(81))
        );
        assert_eq!(typed("http://192.0.2.14:80").unwrap().http, None);
        let stream = typed("rtsp://admin:geheim@192.0.2.14:8554/live").unwrap();
        assert_eq!(stream.rtsp, Some(8554));
        assert_eq!(
            stream.stream.as_deref(),
            Some("rtsp://192.0.2.14:8554/live")
        );
        assert!(stream.held_a_login);
        assert_eq!(
            typed("[2001:db8::14]:8000").unwrap(),
            Typed {
                host: "2001:db8::14".into(),
                http: Some(8000),
                ..Typed::default()
            }
        );
        assert_eq!(typed("2001:db8::14").unwrap().host, "2001:db8::14");
        for wrong in [
            "",
            "10.0.0.300",
            "192.0.2",
            "gate 3",
            "192.0.2.14:0",
            "192.0.2.14:99999",
            "ftp://192.0.2.14",
            "[2001:db8::14",
        ] {
            assert!(typed(wrong).is_err(), "{wrong:?}");
        }
    }

    /// Whatever it is taken for, it is not repeated: the reason goes into the
    /// result of a job and onto a screen.
    #[test]
    fn a_reason_never_repeats_what_may_be_a_password() {
        for text in [
            "admin:geheim",
            "admin:geheim%40192.0.2.14",
            "rtsp://admin:geheim%40192.0.2.14/live",
            "geheim!",
            "geheim://192.0.2.14",
            "[geheim",
            "http://admin:geheim",
        ] {
            let why = typed(text).unwrap_err();
            assert!(!why.contains("geheim"), "{text}: {why}");
            let why = check_stream(text).unwrap_err();
            assert!(!why.contains("geheim"), "{text}: {why}");
        }
    }
}
