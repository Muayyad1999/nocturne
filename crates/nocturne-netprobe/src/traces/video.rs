//! Devices that serve video: what an RTSP server says to somebody without a login (RFC 2326), and
//! the one question of ONVIF that never needs one.

use chrono::{DateTime, Utc};
use nocturne_identify::{FIELD_MAX, Observation, PAGE_MAX, State};
use nocturne_onvif::{Args, Clock, DEVICE_SERVICE, Fill, Now, Op, Purpose};
use tokio::io::AsyncWriteExt;

use super::web::{self, Asked};
use super::{Dial, Fail, Limits, Told, open};
use crate::http::{Body, Head, Reader};
use crate::manners;
use crate::util;

pub(super) async fn ask(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let stream = open(dial, limits, port).await?;
    let host = std::net::SocketAddr::new(dial.address(), port);
    let address = format!("rtsp://{host}/");
    let mut options = None;
    let mut shown = None;
    let work = async {
        let mut reader = Reader::new(stream);
        for (nth, (method, more)) in [("OPTIONS", ""), ("DESCRIBE", "Accept: application/sdp\r\n")]
            .into_iter()
            .enumerate()
        {
            let question = format!(
                "{method} {address} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: {}\r\n{more}\r\n",
                nth + 1,
                manners::NAME
            );
            let stream = reader.stream();
            stream.write_all(question.as_bytes()).await?;
            stream.flush().await?;
            let (bytes, _) = reader.read_head().await?;
            let head = Head::parse_as(&bytes, "RTSP")?;
            let mut body = Body::keeping(PAGE_MAX);
            if head.header("content-length").is_some() {
                reader.read_into(&mut body, &head, PAGE_MAX as u64).await?;
            }
            if nth == 0 {
                options = Some(head);
            } else {
                shown = Some((head, body.start));
            }
        }
        Ok::<(), crate::ProbeError>(())
    };
    let result = match tokio::time::timeout(limits.answer(), work).await {
        Ok(result) => result.map_err(Fail::from),
        Err(_) => Err(Fail::silent(
            "it took the question and gave no answer in time",
        )),
    };
    // A server that closes after the first answer has said what it is all the same.
    let (head, body) = match (shown, options) {
        (Some(shown), _) => shown,
        (None, Some(head)) => (head, Vec::new()),
        (None, None) => {
            return Err(result
                .err()
                .unwrap_or_else(|| Fail::broken("it gave no answer")));
        }
    };
    let mut seen = vec![Observation::value("rtsp.status", head.status, at, via)];
    for (field, value) in [
        ("rtsp.server", head.header("server").map(str::to_owned)),
        ("rtsp.realm", web::realm(&head)),
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            seen.push(Observation::value(
                field,
                util::cut(&value, FIELD_MAX),
                at,
                via,
            ));
        }
    }
    if head.status == 200 && !body.is_empty() {
        // The lines end with a carriage return as well, and rules look at whole lines.
        let sdp = String::from_utf8_lossy(&body).replace("\r\n", "\n");
        seen.push(Observation::value(
            "rtsp.sdp",
            util::cut(&sdp, PAGE_MAX),
            at,
            via,
        ));
    }
    Ok(Told::answered(seen))
}

pub(super) async fn clock(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let op = Op::GetSystemDateAndTime;
    let request = nocturne_onvif::question(op, &Args::none(), Purpose::Read, None)
        .map_err(|why| Fail::broken(why.to_string()))?;
    let body = request
        .bytes(&Fill {
            secret: &|_| None,
            now: Utc::now(),
            message: [0; 16],
        })
        .map_err(|why| Fail::broken(why.to_string()))?;
    let asked = Asked {
        port,
        tls: matches!(port, 443 | 8443),
        path: DEVICE_SERVICE,
        post: Some((&request.content_type(), body.as_bytes())),
    };
    let steady = std::time::Instant::now();
    let now = || Now {
        utc: Utc::now(),
        steady: steady.elapsed(),
    };
    let before = now();
    let reply = web::get(dial, limits, &asked, PAGE_MAX).await?;
    let after = now();
    let answer = nocturne_onvif::tree(op, &reply.body).map_err(|fault| Fail {
        // Whoever has a web page and no ONVIF says so with a page.
        state: if reply.head.status == 404 || !fault.code.is_empty() {
            State::NotSupported
        } else {
            State::Broken
        },
        end: super::End::Other,
        why: format!(
            "it does not answer the question for its time in the way of ONVIF ({})",
            reply.head.status
        ),
    })?;
    let mut seen = vec![Observation::value("onvif.answers", true, at, via)];
    seen.push(match Clock::read(&answer, before, after) {
        Some(clock) => {
            let time: DateTime<Utc> = clock.time(after.utc);
            Observation::value(
                "onvif.clock",
                time.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                at,
                via,
            )
            .because(&beside_ours(clock.off_ms))
        }
        None => Observation::nothing("onvif.clock", State::Broken, at, via)
            .because("it answered without a time that can be read"),
    });
    Ok(Told::answered(seen))
}

fn beside_ours(off_ms: i64) -> String {
    let seconds = off_ms.abs() / 1000;
    let amount = match seconds {
        0..=1 => return "the same time as this computer".to_owned(),
        2..=119 => format!("{seconds} s"),
        120..=7_199 => format!("{} min", seconds / 60),
        7_200..=172_799 => format!("{} h", seconds / 3_600),
        _ => format!("{} days", seconds / 86_400),
    };
    let way = if off_ms < 0 { "behind" } else { "ahead of" };
    format!("{amount} {way} this computer")
}
