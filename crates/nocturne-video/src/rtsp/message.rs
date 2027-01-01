//! The messages of RTSP 1.0 (RFC 2326): a line that says what it is, lines
//! with a name each, a blank line, and sometimes a body.

use bytes::Bytes;

/// What a camera can be asked. Nothing else is ever sent to one, and none of
/// these changes a setting in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verb {
    Options,
    Describe,
    Setup,
    Play,
    Pause,
    GetParameter,
    Teardown,
}

impl Verb {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Options => "OPTIONS",
            Self::Describe => "DESCRIBE",
            Self::Setup => "SETUP",
            Self::Play => "PLAY",
            Self::Pause => "PAUSE",
            Self::GetParameter => "GET_PARAMETER",
            Self::Teardown => "TEARDOWN",
        }
    }
}

/// The longest first line. An address has 2,048 signs at most here.
const MAX_FIRST: usize = 4 * 1024;
/// All lines before the blank one together. Real answers have 200 to 800
/// bytes; the longest known come with a dozen challenges and stay under 4 KiB.
pub(super) const MAX_HEAD: usize = 16 * 1024;
/// And how many. The same limit most web servers have.
const MAX_LINES: usize = 100;
/// The longest number of a session that is sent back.
const MAX_SESSION: usize = 256;

/// The first line.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum First {
    Answer {
        /// Why, in the sender's words, is not kept: cameras repeat what they
        /// were asked there, and a login can stand in it.
        code: u16,
    },
    Request {
        method: String,
        /// Can hold a login: never shown.
        address: String,
        /// Of HTTP and not of RTSP; only the camera's side sees such ones.
        web: bool,
    },
}

/// A message as it came. It has no `Debug`: what an address or an
/// `Authorization` line holds is nobody's business.
#[derive(Clone)]
pub(crate) struct Message {
    pub(crate) first: First,
    /// Names in small letters.
    lines: Vec<(String, Vec<u8>)>,
    pub(crate) body: Bytes,
}

/// What the bytes at the beginning of a message are.
pub(super) enum Read {
    /// A message without its body, how many bytes it took, and how many its
    /// body has.
    Whole(Box<Message>, usize, usize),
    /// Its beginning; more has to come.
    More,
    /// Something else.
    Rubbish,
    /// A message larger than any that is meant well.
    TooLong,
}

impl Message {
    /// Reads the lines at the beginning of `bytes`.
    pub(super) fn read(bytes: &[u8]) -> Read {
        let Some(end) = bytes.iter().take(MAX_FIRST).position(|&byte| byte == b'\n') else {
            return if bytes.len() < MAX_FIRST {
                Read::More
            } else {
                Read::Rubbish
            };
        };
        let Some(first) = first(&bytes[..end]) else {
            return Read::Rubbish;
        };
        // The end: a line with nothing in it. Some leave out the first of the
        // two signs that end a line.
        let mut lines: Vec<(String, Vec<u8>)> = Vec::new();
        let mut at = end + 1;
        loop {
            let Some(length) = bytes[at..].iter().position(|&byte| byte == b'\n') else {
                return if bytes.len() < MAX_HEAD {
                    Read::More
                } else {
                    Read::TooLong
                };
            };
            let line = bytes[at..at + length].trim_ascii_end();
            at += length + 1;
            if at > MAX_HEAD || lines.len() > MAX_LINES {
                return Read::TooLong;
            }
            if line.is_empty() {
                break;
            }
            if line[0].is_ascii_whitespace() {
                // The line before goes on.
                if let Some((_, value)) = lines.last_mut() {
                    value.push(b' ');
                    value.extend_from_slice(line.trim_ascii_start());
                }
                continue;
            }
            // What has no colon is no line of a message; the others count.
            if let Some(colon) = line.iter().position(|&byte| byte == b':') {
                let name = String::from_utf8_lossy(line[..colon].trim_ascii());
                lines.push((
                    name.to_ascii_lowercase(),
                    line[colon + 1..].trim_ascii().to_vec(),
                ));
            }
        }
        let message = Self {
            first,
            lines,
            body: Bytes::new(),
        };
        let length = message
            .text("content-length")
            .and_then(|length| length.parse().ok())
            .unwrap_or(0);
        Read::Whole(Box::new(message), at, length)
    }

    /// The first line of this name.
    pub(crate) fn line(&self, name: &str) -> Option<&[u8]> {
        self.lines(name).next()
    }

    /// Every line of this name, given in small letters.
    pub(crate) fn lines(&self, name: &str) -> impl Iterator<Item = &[u8]> {
        self.lines
            .iter()
            .filter(move |(known, _)| known == name)
            .map(|(_, value)| &value[..])
    }

    /// All of them.
    #[cfg(any(test, feature = "camera"))]
    pub(crate) fn all_lines(&self) -> &[(String, Vec<u8>)] {
        &self.lines
    }

    /// The same as text; `None` where it is none.
    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        std::str::from_utf8(self.line(name)?).ok()
    }

    /// The number of the request, by which an answer names what it answers.
    pub(crate) fn number(&self) -> Option<u32> {
        self.text("cseq")?.parse().ok()
    }

    /// The code of an answer.
    pub(crate) fn code(&self) -> Option<u16> {
        match self.first {
            First::Answer { code } => Some(code),
            First::Request { .. } => None,
        }
    }

    /// The number of the session and the time in seconds after which the
    /// camera forgets it.
    pub(crate) fn session(&self) -> Option<(&str, Option<u32>)> {
        let line = self.text("session")?;
        let (id, more) = line.split_once(';').unwrap_or((line, ""));
        let id = id.trim();
        // It goes back into our own lines: nothing in it may end one.
        let fits = |byte: u8| byte.is_ascii_graphic();
        if id.is_empty() || id.len() > MAX_SESSION || !id.bytes().all(fits) {
            return None;
        }
        let timeout = more.split(';').find_map(|part| {
            let (name, value) = part.split_once('=')?;
            let is_it = name.trim().eq_ignore_ascii_case("timeout");
            is_it.then(|| value.trim().parse().ok())?
        });
        Some((id, timeout.filter(|&seconds| seconds > 0)))
    }

    /// Where the packets of a track come.
    pub(crate) fn transport(&self) -> Option<Transport> {
        // Several ways may be offered, the first of them is taken.
        let line = self.text("transport")?.split(',').next()?;
        let mut transport = Transport::default();
        for part in line.split(';') {
            let (name, value) = part.split_once('=').unwrap_or((part, ""));
            let mut numbers = value.split('-').map(|number| number.trim().parse().ok());
            match name.trim().to_ascii_lowercase().as_str() {
                "interleaved" => {
                    let pictures: Option<u8> = numbers.next().flatten();
                    let reports: Option<u8> = numbers.next().flatten();
                    transport.channels = pictures
                        .map(|channel| (channel, reports.unwrap_or(channel.wrapping_add(1))));
                }
                "client_port" | "server_port" | "multicast" | "port" => transport.beside = true,
                _ => {}
            }
        }
        Some(transport)
    }
}

/// How the camera sends the packets of a track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Transport {
    /// Inside the connection, on these channels: packets and reports.
    pub(crate) channels: Option<(u8, u8)>,
    /// It names ports of its own.
    pub(crate) beside: bool,
}

/// `RTSP/1.0 200 OK`, `OPTIONS * RTSP/1.0` or, for the camera's side,
/// `GET / HTTP/1.1`.
fn first(line: &[u8]) -> Option<First> {
    let line = line.trim_ascii();
    if let Some((_, rest)) = line.split_at_checked(ANSWER).filter(|_| answers(line)) {
        let rest = rest.trim_ascii_start();
        let end = rest.iter().position(|&byte| byte == b' ');
        let code = &rest[..end.unwrap_or(rest.len())];
        let code: u16 = std::str::from_utf8(code).ok()?.parse().ok()?;
        return (100..1000)
            .contains(&code)
            .then_some(First::Answer { code });
    }
    let line = std::str::from_utf8(line).ok()?;
    let mut words = line.split(' ').filter(|word| !word.is_empty());
    let (method, address, protocol) = (words.next()?, words.next()?, words.next()?);
    let web = protocol.starts_with("HTTP/1.");
    let is_one = (web || protocol.starts_with("RTSP/1."))
        && asks(method.as_bytes())
        && words.next().is_none();
    is_one.then(|| First::Request {
        method: method.to_owned(),
        address: address.to_owned(),
        web,
    })
}

/// The length of `RTSP/1.0`, by which an answer begins.
const ANSWER: usize = 8;

/// Whether bytes are the beginning of an answer, as many as are there.
pub(super) fn answers(bytes: &[u8]) -> bool {
    let mut both = std::iter::zip(bytes, b"RTSP/1.0 ");
    both.all(|(byte, expected)| byte == expected || *expected == b'0' && byte.is_ascii_digit())
}

/// Whether bytes can be the beginning of a request: capitals up to the first
/// space.
pub(super) fn asks(bytes: &[u8]) -> bool {
    let word = bytes.split(|&byte| byte == b' ').next().unwrap_or_default();
    word.len() <= 32 && word.iter().all(|&byte| is_method(byte))
}

fn is_method(byte: u8) -> bool {
    byte.is_ascii_uppercase() || byte == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Message {
        match Message::read(text.as_bytes()) {
            Read::Whole(message, length, _) => {
                assert_eq!(length, text.len());
                *message
            }
            _ => panic!("not read: {text}"),
        }
    }

    /// Answers recorded from cameras of several makers, in the tests of the
    /// client `retina` (MIT, `tests/LICENSE-retina.txt`); shortened.
    #[test]
    fn answers_are_read_as_cameras_write_them() {
        let setup = read(
            "RTSP/1.0 200 OK\r\nCSeq: 2\r\nSession:        708345999;timeout=60\r\n\
             Transport: RTP/AVP/TCP;unicast;interleaved=0-1;ssrc=4cacc3d1;mode=\"play\"\r\n\
             Date:  Wed, May 05 2021 21:51:17 GMT\r\n\r\n",
        );
        assert_eq!(setup.code(), Some(200));
        assert_eq!(setup.number(), Some(2));
        assert_eq!(setup.session(), Some(("708345999", Some(60))));
        let transport = setup.transport().unwrap();
        assert_eq!(
            (transport.channels, transport.beside),
            (Some((0, 1)), false)
        );

        // A space behind the semicolon and behind the number, and the name in
        // another spelling.
        let play = read(
            "RTSP/1.0 200 OK\r\nServer: DVR 1.0\r\nCseq: 6 \r\nRange: npt=now-\r\n\
             Session: 9a90de54; timeout=120\r\n\r\n",
        );
        assert_eq!(play.number(), Some(6));
        assert_eq!(play.session(), Some(("9a90de54", Some(120))));

        // It answers with ports although the connection was asked for.
        let beside = read(
            "RTSP/1.0 200 OK\r\nCseq: 5\r\nSession: 231980;timeout=60\r\nTransport: RTP/AVP;\
             unicast;mode=PLAY;source=127.0.0.1;client_port=18716-18717;server_port=40006-40007;\
             ssrc=0\r\n\r\n",
        );
        let transport = beside.transport().unwrap();
        assert_eq!((transport.channels, transport.beside), (None, true));
        let single = read("RTSP/1.0 200 OK\nTransport: RTP/AVP;interleaved=4\n\n");
        assert_eq!(single.transport().unwrap().channels, Some((4, 5)));

        let refused = read(
            "RTSP/1.0 401 Unauthorized\r\nCSeq: 1 \r\nWWW-Authenticate: Digest realm=\"a\",\r\n \
             nonce=\"b\"\r\nWWW-Authenticate: Basic realm=\"a\"\r\n\r\n",
        );
        let challenges: Vec<&[u8]> = refused.lines("www-authenticate").collect();
        assert_eq!(
            challenges,
            [
                &b"Digest realm=\"a\", nonce=\"b\""[..],
                b"Basic realm=\"a\""
            ]
        );
    }

    #[test]
    fn a_number_of_a_session_cannot_write_lines_of_its_own() {
        for bad in [
            "a\rX: y",
            "a b",
            "",
            ";timeout=60",
            "\u{fc}",
            &"a".repeat(300),
        ] {
            let answer = read(&format!("RTSP/1.0 200 OK\r\nSession: {bad}\r\n\r\n"));
            assert_eq!(answer.session(), None, "{bad:?}");
        }
        let odd = read("RTSP/1.0 200 OK\r\nSession: a$-_.+;Timeout=0\r\n\r\n");
        assert_eq!(odd.session(), Some(("a$-_.+", None)));
    }

    #[test]
    fn what_is_no_message_is_told_from_one_that_has_not_all_come() {
        let whole = "RTSP/1.0 200 OK\r\nCSeq: 1\r\nContent-Length: 12\r\n\r\n";
        for cut in 0..whole.len() {
            assert!(matches!(
                Message::read(&whole.as_bytes()[..cut]),
                Read::More
            ));
            assert!(answers(&whole.as_bytes()[..cut]));
        }
        let Read::Whole(_, taken, body) = Message::read(whole.as_bytes()) else {
            panic!()
        };
        assert_eq!((taken, body), (whole.len(), 12));
        for rubbish in [
            "OnSendRtp: error 32\n",
            "RTSP/1.0 OK\r\n\r\n",
            "RTSP/1.0 2 OK\r\n\r\n",
            "RTSP/1.x 200 OK\r\n\r\n",
            "RTSP/2.0 200 OK\r\n\r\n",
            "OPTIONS * SIP/2.0\r\n\r\n",
            "\u{1}\u{2}\n",
        ] {
            let read = Message::read(rubbish.as_bytes());
            assert!(matches!(read, Read::Rubbish), "{rubbish}");
        }
        assert!(matches!(Message::read(&[b'A'; 5000]), Read::Rubbish));
        let long = format!("RTSP/1.0 200 OK\r\nX: {}", "a".repeat(20_000));
        assert!(matches!(Message::read(long.as_bytes()), Read::TooLong));
        let many = format!("RTSP/1.0 200 OK\r\n{}\r\n", "X: y\r\n".repeat(200));
        assert!(matches!(Message::read(many.as_bytes()), Read::TooLong));
        for request in ["OPTIONS rtsp://192.0.2.14/ RTSP/1.0", "GET /a?b HTTP/1.1"] {
            let message = read(&format!("{request}\r\n\r\n"));
            let First::Request { web, .. } = message.first else {
                panic!()
            };
            assert_eq!(web, request.starts_with("GET"));
        }
    }
}
