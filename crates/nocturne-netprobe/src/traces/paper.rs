//! Printers, over the printing protocol (RFC 8010, RFC 8011) and no other way: the ports that print
//! whatever arrives are never touched.

use nocturne_identify::{FIELD_MAX, Observation};

use super::web::{self, Asked};
use super::{Dial, End, Fail, Limits, State, Told};
use crate::util;

pub(super) const PORT: u16 = 631;
/// What a printer writes about itself when asked for three things.
const ANSWER_MAX: usize = 64 * 1024;

const WANTED: [(&str, &str); 3] = [
    ("printer-make-and-model", "ipp.make_and_model"),
    ("printer-name", "ipp.name"),
    ("printer-location", "ipp.location"),
];

// Tags of RFC 8010, 3.5.
const OPERATION: u8 = 0x01;
const END: u8 = 0x03;
const KEYWORD: u8 = 0x44;
const ADDRESS: u8 = 0x45;
const CHARSET: u8 = 0x47;
const LANGUAGE: u8 = 0x48;

/// `Get-Printer-Attributes`, which reads and changes nothing.
fn question(address: &str) -> Vec<u8> {
    let mut out = vec![1, 1, 0x00, 0x0b, 0, 0, 0, 1, OPERATION];
    let mut say = |tag: u8, name: &str, value: &str| {
        out.push(tag);
        for text in [name, value] {
            out.extend_from_slice(&(text.len() as u16).to_be_bytes());
            out.extend_from_slice(text.as_bytes());
        }
    };
    say(CHARSET, "attributes-charset", "utf-8");
    say(LANGUAGE, "attributes-natural-language", "en");
    say(ADDRESS, "printer-uri", address);
    for (nth, (name, _)) in WANTED.iter().enumerate() {
        // The second and the third value of a list come without the name.
        let list = if nth == 0 { "requested-attributes" } else { "" };
        say(KEYWORD, list, name);
    }
    out.push(END);
    out
}

pub(super) async fn ask(
    dial: &dyn Dial,
    limits: &Limits,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let host = std::net::SocketAddr::new(dial.address(), PORT);
    let question = question(&format!("ipp://{host}/ipp/print"));
    let asked = Asked {
        port: PORT,
        tls: false,
        path: "/ipp/print",
        post: Some(("application/ipp", &question)),
    };
    let reply = web::get(dial, limits, &asked, ANSWER_MAX).await?;
    match reply.head.status {
        200 => {}
        401 | 403 => {
            return Err(Fail {
                state: State::NeedsLogin,
                end: End::Other,
                why: "it says what it is only after a login".to_owned(),
            });
        }
        status => {
            return Err(Fail::broken(format!(
                "it answers the printing protocol with {status}"
            )));
        }
    }
    let seen = read(&reply.body, at, via);
    if seen.is_empty() {
        return Err(Fail::broken(
            "it speaks the printing protocol and does not say what it is",
        ));
    }
    Ok(Told::answered(seen))
}

pub(crate) fn read(bytes: &[u8], at: i64, via: &str) -> Vec<Observation> {
    let mut seen = Vec::new();
    // Version, status, the number of the question.
    let mut rest = bytes.get(8..).unwrap_or_default();
    while let Some((tag, more)) = rest.split_first() {
        // Tags below 16 begin a group and carry nothing.
        if *tag < 0x10 {
            if *tag == END {
                break;
            }
            rest = more;
            continue;
        }
        let Some((name, more)) = text(more) else {
            break;
        };
        let Some((value, more)) = text(more) else {
            break;
        };
        rest = more;
        let field = WANTED
            .iter()
            .find(|(wanted, _)| wanted.as_bytes() == name)
            .map(|(_, field)| *field);
        // 0x35 and 0x36 are texts that bring their language along: a length, the language, a
        // length, the text.
        let value = match tag {
            0x35 | 0x36 => text(value)
                .and_then(|(_, more)| text(more))
                .map(|(value, _)| value)
                .unwrap_or_default(),
            0x41 | 0x42 => value,
            _ => continue,
        };
        if let Some(field) = field {
            let value = String::from_utf8_lossy(value);
            let value = value.trim();
            if !value.is_empty() {
                seen.push(Observation::value(
                    field,
                    util::cut(value, FIELD_MAX),
                    at,
                    via,
                ));
            }
        }
    }
    seen
}

/// Two bytes of length and as many of text.
fn text(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    rest.split_at_checked(usize::from(u16::from_be_bytes(*length)))
}
