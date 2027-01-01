//! One connection carries two things: messages, and between them packets with
//! a dollar sign, a channel and a length before each (RFC 2326, 10.12). This
//! takes them apart, however the bytes arrive.
//!
//! Cameras put things there that belong nowhere: a line their own software
//! printed, half a packet after their buffer ran over, blank lines, packets
//! between the lines of an answer and its body. So it can also find its way
//! back.

use bytes::{Buf, Bytes, BytesMut};

use super::message::{Message, Read, answers, asks};
use crate::error::Error;
use crate::rtp;

/// The longest body of a message. The description of a stream has 300 bytes to
/// 2 KiB; the largest known, of a recorder with every channel in it, 20 KiB.
const MAX_BODY: usize = 64 * 1024;

/// How much may come that is neither before it is taken for something else
/// than a camera. The largest single run seen in a recording was a picture
/// whose beginning had been lost, 300 KB.
const MAX_RUBBISH: usize = 1_000_000;

/// One thing off the connection.
pub(crate) enum Piece {
    Packet { channel: u8, bytes: Bytes },
    Message(Box<Message>),
}

/// Takes apart what arrives.
pub(crate) struct Wire {
    held: BytesMut,
    /// A message whose body has not all come.
    open: Option<(Box<Message>, usize)>,
    /// Channels that packets are expected on.
    known: [bool; 256],
    /// What came last made no sense: the next beginning has to prove itself.
    astray: bool,
    /// Bytes passed over in all.
    pub(crate) lost: u64,
    /// The same, made less by everything that did make sense.
    rubbish: usize,
}

impl Wire {
    pub(crate) fn new() -> Self {
        Self {
            held: BytesMut::new(),
            open: None,
            known: [false; 256],
            astray: false,
            lost: 0,
            rubbish: 0,
        }
    }

    /// Packets may come on this channel.
    pub(crate) fn expect(&mut self, channel: u8) {
        self.known[usize::from(channel)] = true;
    }

    /// What arrived, in pieces of any size.
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        self.held.extend_from_slice(bytes);
    }

    /// The next thing, or `None` until more arrives. Never holds more than one
    /// message or packet and what was pushed with it.
    pub(crate) fn next(&mut self) -> Result<Option<Piece>, Error> {
        loop {
            // A packet can also stand between a message and its body, for the
            // camera sends pictures and answers from two places.
            if self.held.first() == Some(&b'$') && self.open.as_ref().is_none_or(|open| open.1 > 0)
            {
                match self.is_packet() {
                    Some(true) => return Ok(self.packet()),
                    Some(false) => {}
                    None => return Ok(None),
                }
            }
            if let Some((mut message, length)) = self.open.take() {
                if self.held.len() < length {
                    self.open = Some((message, length));
                    return Ok(None);
                }
                message.body = self.held.split_to(length).freeze();
                self.made_sense(length);
                return Ok(Some(Piece::Message(message)));
            }
            let Some(&first) = self.held.first() else {
                return Ok(None);
            };
            if matches!(first, b'\r' | b'\n') {
                self.pass_over(1);
            } else if answers(&self.held) || !self.astray && asks(&self.held) {
                match Message::read(&self.held) {
                    Read::More => return Ok(None),
                    Read::Rubbish => self.search(),
                    Read::Whole(message, taken, body) if body <= MAX_BODY => {
                        self.held.advance(taken);
                        self.made_sense(taken);
                        self.open = Some((message, body));
                    }
                    Read::TooLong | Read::Whole(..) => {
                        return Err(Error::NotOffered(TOO_LONG.to_owned()));
                    }
                }
            } else {
                self.search();
            }
            if self.rubbish > MAX_RUBBISH {
                return Err(Error::Garbled {
                    lost: usize::try_from(self.lost).unwrap_or(usize::MAX),
                });
            }
        }
    }

    /// The packet at the beginning, once it is whole.
    fn packet(&mut self) -> Option<Piece> {
        let &[_, channel, high, low] = self.held.first_chunk::<4>()?;
        let length = usize::from(u16::from_be_bytes([high, low]));
        if self.held.len() < 4 + length {
            self.held.reserve(4 + length - self.held.len());
            return None;
        }
        self.held.advance(4);
        self.made_sense(4 + length);
        Some(Piece::Packet {
            channel,
            bytes: self.held.split_to(length).freeze(),
        })
    }

    /// Whether the dollar sign at the beginning begins a packet. On a channel
    /// that is known it does. After rubbish, and on any other channel, it has
    /// to look like one too: the number of the version in its first byte, and
    /// long enough. `None` while too little is there to tell.
    fn is_packet(&self) -> Option<bool> {
        let &[_, channel, high, low] = self.held.first_chunk::<4>()?;
        let known = self.known[usize::from(channel)];
        let length = usize::from(u16::from_be_bytes([high, low]));
        if known && !self.astray {
            return Some(true);
        }
        if length == 0 {
            return Some(!self.astray);
        }
        // The shortest report has 8 bytes, 4 with nothing in it.
        let long_enough = length >= rtp::HEAD || channel & 1 == 1 && length >= 4;
        let version = self.held.get(4)? >> 6;
        Some(version == 2 && long_enough && (known || !self.astray))
    }

    /// Passes over what is neither, up to where something could begin.
    fn search(&mut self) {
        self.astray = true;
        let next = self.held.iter().skip(1);
        let next = next.take_while(|&&byte| byte != b'$' && byte != b'R');
        self.pass_over(1 + next.count());
    }

    fn pass_over(&mut self, bytes: usize) {
        self.held.advance(bytes);
        self.lost += bytes as u64;
        self.rubbish += bytes;
    }

    fn made_sense(&mut self, bytes: usize) {
        self.astray = false;
        self.rubbish = self.rubbish.saturating_sub(bytes);
    }
}

const TOO_LONG: &str = "the camera's answer is longer than any a camera gives";

#[cfg(test)]
mod tests {
    use super::*;

    /// Packets as `(channel, length)`, messages as their code and body.
    fn read(wire: &mut Wire) -> Result<Vec<String>, Error> {
        let mut all = Vec::new();
        while let Some(piece) = wire.next()? {
            all.push(match piece {
                Piece::Packet { channel, bytes } => format!("${channel}:{}", bytes.len()),
                Piece::Message(message) => format!(
                    "{}:{}",
                    message.code().unwrap_or(0),
                    String::from_utf8_lossy(&message.body)
                ),
            });
        }
        Ok(all)
    }

    fn packet(channel: u8, length: usize) -> Vec<u8> {
        let mut bytes = vec![b'$', channel];
        bytes.extend_from_slice(&(length as u16).to_be_bytes());
        bytes.push(0x80);
        bytes.resize(4 + length, 0x24);
        bytes
    }

    fn answer(number: u32, body: &str) -> Vec<u8> {
        let length = body.len();
        format!("RTSP/1.0 200 OK\r\nCSeq: {number}\r\nContent-Length: {length}\r\n\r\n{body}")
            .into_bytes()
    }

    fn known() -> Wire {
        let mut wire = Wire::new();
        wire.expect(0);
        wire.expect(1);
        wire
    }

    #[test]
    fn messages_and_packets_are_told_apart_however_they_arrive() {
        let mut body_late = answer(3, "v=0\r\n");
        let body = body_late.split_off(body_late.len() - 5);
        let stream = [
            answer(1, ""),
            packet(0, 40),
            b"\r\n".to_vec(),
            answer(2, "v=0\r\ns=$\r\n"),
            packet(1, 28),
            // Packets between the head of an answer and its body.
            body_late,
            packet(0, 12),
            packet(9, 0),
            body,
            packet(0, 65_535),
        ]
        .concat();
        let expected = [
            "200:",
            "$0:40",
            "200:v=0\r\ns=$\r\n",
            "$1:28",
            "$0:12",
            "$9:0",
            "200:v=0\r\n",
            "$0:65535",
        ];
        for step in [1, 2, 3, 7, 1000, stream.len()] {
            let mut wire = known();
            let mut all = Vec::new();
            for part in stream.chunks(step) {
                wire.push(part);
                all.extend(read(&mut wire).unwrap());
            }
            assert_eq!(all, expected, "in parts of {step}");
            assert_eq!(wire.lost, 2, "the blank line");
        }
    }

    #[test]
    fn rubbish_between_messages_is_skipped() {
        for rubbish in [
            &b"OnRtpSend: error 32 at line 1200\n"[..],
            b"no line end, then a packet",
            b"\0\0\0\x01\x67\x42$$$$$",
            // A dollar sign with a channel nobody asked for, and one with a
            // length that cannot be.
            b"\xff$\x09\x00\x20\x80abc$\x00\x00\x02\x80",
            b"RTSP is spoken here ",
            b"R",
            b"RTSP/1.",
            // The second half of a packet.
            &packet(0, 300)[150..],
        ] {
            let stream = [
                packet(0, 40),
                rubbish.to_vec(),
                packet(0, 41),
                answer(7, "x"),
                rubbish.to_vec(),
                answer(8, ""),
                packet(1, 42),
            ]
            .concat();
            for step in [1, 5, stream.len()] {
                let mut wire = known();
                let mut all = Vec::new();
                for part in stream.chunks(step) {
                    wire.push(part);
                    all.extend(read(&mut wire).unwrap());
                }
                let name = String::from_utf8_lossy(rubbish);
                assert_eq!(all, ["$0:40", "$0:41", "200:x", "200:", "$1:42"], "{name}");
                assert_eq!(wire.lost, 2 * rubbish.len() as u64, "{name}");
            }
        }
    }

    #[test]
    fn a_stream_of_something_else_is_ended_after_a_million_bytes() {
        let mut wire = known();
        let mut pushed = 0;
        let error = loop {
            wire.push(&[b"GIF89a, then $ and ", &[0_u8; 1000][..]].concat());
            pushed += 1019;
            match read(&mut wire) {
                Ok(all) => assert!(all.is_empty()),
                Err(error) => break error,
            }
            assert!(pushed < 2_000_000 && wire.held.len() < 10_000);
        };
        assert!(matches!(error, Error::Garbled { lost } if lost > MAX_RUBBISH));

        // A little of it now and then, over a long time, is only a bad camera.
        let mut wire = known();
        for _ in 0..3000 {
            wire.push(&[0xff; 500]);
            wire.push(&packet(0, 1400));
            assert_eq!(read(&mut wire).unwrap(), ["$0:1400"]);
        }
        assert_eq!(wire.lost, 1_500_000);
    }

    #[test]
    fn a_message_that_does_not_end_is_not_waited_for() {
        for (begin, more) in [
            ("RTSP/1.0 200 OK\r\n", "X-Line: 1234\r\n"),
            ("RTSP/1.0 200 OK\r\nX: ", "abcdefgh"),
        ] {
            let mut wire = known();
            wire.push(begin.as_bytes());
            let mut pushed = 0;
            while wire.next().is_ok_and(|piece| piece.is_none()) {
                wire.push(more.as_bytes());
                pushed += more.len();
                assert!(pushed < 20_000, "{begin}");
            }
        }
        let mut wire = known();
        wire.push(b"RTSP/1.0 200 OK\r\nContent-Length: 99999999\r\n\r\n");
        assert!(wire.next().is_err());
        // Blank lines without end are rubbish like any other.
        let mut wire = known();
        wire.push(&b"\r\n".repeat(600_000));
        assert!(matches!(wire.next(), Err(Error::Garbled { .. })));
    }

    #[test]
    fn an_answer_that_cannot_be_read_is_passed_over_like_rubbish() {
        let mut wire = known();
        wire.push(b"RTSP/1.0 twohundred OK\r\nCSeq: 1\r\n\r\n");
        wire.push(&answer(2, ""));
        assert_eq!(read(&mut wire).unwrap(), ["200:"]);
    }
}
