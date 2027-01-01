//! The first step of SNMP version 3 (RFC 3414, 4): an empty question without a user, which every
//! agent answers with its engine number. The number holds who registered it and often a MAC
//! address (RFC 3411, `SnmpEngineID`).

use nocturne_identify::Observation;
use nocturne_identify::finder::{Packet, To, Unread, mac};

use super::{Common, Question};
use crate::util;

pub(crate) const PORT: u16 = 161;
const SEQUENCE: u8 = 0x30;
const INTEGER: u8 = 0x02;
const OCTETS: u8 = 0x04;
/// RFC 3411 allows 5 to 32 bytes. Shorter ones are seen.
const ENGINE_MAX: usize = 32;

pub(crate) fn bytes() -> Vec<u8> {
    // Two bytes with the top bit clear: a number that is the same in every way of writing it.
    let number = (util::random_u64() & 0x3fff | 0x4000).to_be_bytes();
    let number = &number[6..];
    let header = [
        piece(INTEGER, number),
        piece(INTEGER, &[0, 0xff, 0xe3]),
        // Answer with a report; no signature, no encryption.
        piece(OCTETS, &[0x04]),
        piece(INTEGER, &[3]),
    ]
    .concat();
    let security = [
        piece(OCTETS, &[]),
        piece(INTEGER, &[0]),
        piece(INTEGER, &[0]),
        piece(OCTETS, &[]),
        piece(OCTETS, &[]),
        piece(OCTETS, &[]),
    ]
    .concat();
    let question = [
        piece(INTEGER, number),
        piece(INTEGER, &[0]),
        piece(INTEGER, &[0]),
        piece(SEQUENCE, &[]),
    ]
    .concat();
    let scoped = [
        piece(OCTETS, &[]),
        piece(OCTETS, &[]),
        piece(0xa0, &question),
    ]
    .concat();
    let message = [
        piece(INTEGER, &[3]),
        piece(SEQUENCE, &header),
        piece(OCTETS, &piece(SEQUENCE, &security)),
        piece(SEQUENCE, &scoped),
    ]
    .concat();
    piece(SEQUENCE, &message)
}

/// Everything in [`bytes`] is short, so its length is one byte.
fn piece(kind: u8, content: &[u8]) -> Vec<u8> {
    debug_assert!(content.len() < 128);
    let mut out = vec![kind, content.len() as u8];
    out.extend_from_slice(content);
    out
}

pub(super) fn question() -> Question {
    Question {
        common: Common::SnmpEngine,
        packet: Packet {
            to: vec![To::OneAddress],
            port: PORT,
            group: None,
            bytes: bytes(),
            again_ms: Vec::new(),
            hear_ms: 2_000,
            hear: None,
        },
        number: String::new(),
        more: false,
    }
}

pub(crate) fn read(bytes: &[u8], at: i64, via: &str) -> Result<Vec<Observation>, Unread> {
    let engine = engine_in(bytes).ok_or(Unread::NotAnAnswer)?;
    if engine.is_empty() {
        return Err(Unread::Broken(
            "it keeps its engine number to itself".to_owned(),
        ));
    }
    if engine.len() > ENGINE_MAX {
        return Err(Unread::Broken("no engine number is that long".to_owned()));
    }
    let mut seen = vec![Observation::value(
        "snmp.engine_id",
        hex::encode(engine),
        at,
        via,
    )];
    if let Some((front, rest)) = engine.split_first_chunk::<4>() {
        let number = u32::from_be_bytes(*front) & 0x7fff_ffff;
        if number != 0 {
            seen.push(Observation::value("snmp.engine_number", number, at, via));
        }
        // With the top bit set the fifth byte says what follows: 3 is a MAC address.
        if front[0] & 0x80 != 0
            && let Some((3, address)) = rest.split_first().map(|(kind, rest)| (*kind, rest))
            && let Some(address) = mac(&hex::encode(address))
        {
            seen.push(Observation::value("snmp.engine_mac", address, at, via));
        }
    }
    Ok(seen)
}

/// The engine number of a version 3 message, whatever else stands in it.
fn engine_in(bytes: &[u8]) -> Option<&[u8]> {
    let (message, _) = open(bytes, SEQUENCE)?;
    let (version, rest) = open(message, INTEGER)?;
    if version != [3] {
        return None;
    }
    let (_, rest) = open(rest, SEQUENCE)?;
    let (security, _) = open(rest, OCTETS)?;
    let (security, _) = open(security, SEQUENCE)?;
    open(security, OCTETS).map(|(engine, _)| engine)
}

/// The content of the first piece and what follows it.
fn open(bytes: &[u8], kind: u8) -> Option<(&[u8], &[u8])> {
    let (first, rest) = bytes.split_first()?;
    if *first != kind {
        return None;
    }
    let (length, rest) = rest.split_first()?;
    let (length, rest) = if length & 0x80 == 0 {
        (usize::from(*length), rest)
    } else {
        // A datagram is never longer than three such bytes can say.
        let more = usize::from(length & 0x7f);
        if more == 0 || more > 3 {
            return None;
        }
        let (digits, rest) = rest.split_at_checked(more)?;
        let length = digits
            .iter()
            .fold(0usize, |sum, digit| sum << 8 | usize::from(*digit));
        (length, rest)
    };
    rest.split_at_checked(length)
}
