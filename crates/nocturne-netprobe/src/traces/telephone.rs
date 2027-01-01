//! Telephones, gateways and door stations over SIP (RFC 3261, 11): what can you do? It is the one
//! question that does not ring.

use nocturne_identify::{FIELD_MAX, Observation};

use super::{Dial, Fail, Limits, Told};
use crate::http::Head;
use crate::manners;
use crate::util;

pub(super) const PORT: u16 = 5060;

fn question(host: std::net::SocketAddr) -> String {
    let number = format!("{:016x}", util::random_u64());
    // `anonymous.invalid` is the name the standard gives to somebody who keeps his own (RFC 3323);
    // `rport` asks for the answer to where the question came from (RFC 3581).
    format!(
        "OPTIONS sip:{host} SIP/2.0\r\n\
         Via: SIP/2.0/UDP anonymous.invalid;branch=z9hG4bK{number};rport\r\n\
         Max-Forwards: 70\r\n\
         From: \"Anonymous\" <sip:anonymous@anonymous.invalid>;tag={number}\r\n\
         To: <sip:{host}>\r\n\
         Call-ID: {number}@anonymous.invalid\r\n\
         CSeq: 1 OPTIONS\r\n\
         Accept: application/sdp\r\n\
         User-Agent: {}\r\n\
         Content-Length: 0\r\n\r\n",
        manners::NAME
    )
}

pub(super) async fn ask(
    dial: &dyn Dial,
    limits: &Limits,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let host = std::net::SocketAddr::new(dial.address(), PORT);
    let answers = dial
        .udp(PORT, question(host).as_bytes(), limits.answer_ms)
        .await
        .map_err(|error| Fail::of(&error))?;
    let mut why = Fail::silent("no answer in time");
    for answer in &answers {
        match read(answer, at, via) {
            Ok(seen) => return Ok(Told::answered(seen)),
            Err(fail) => why = fail,
        }
    }
    Err(why)
}

pub(crate) fn read(answer: &[u8], at: i64, via: &str) -> Result<Vec<Observation>, Fail> {
    let head = Head::parse_as(answer, "SIP").map_err(Fail::from)?;
    // `401` and `404` name the program just as well.
    let seen: Vec<Observation> = [("sip.user_agent", "user-agent"), ("sip.server", "server")]
        .into_iter()
        .filter_map(|(field, name)| {
            let value = head.header(name).filter(|value| !value.is_empty())?;
            Some(Observation::value(
                field,
                util::cut(value, FIELD_MAX),
                at,
                via,
            ))
        })
        .collect();
    if seen.is_empty() {
        return Err(Fail::broken(
            "it speaks the telephone protocol and does not say what it is",
        ));
    }
    Ok(seen)
}
