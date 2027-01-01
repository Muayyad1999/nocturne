//! NetBIOS node status (RFC 1002, 4.2.17 and 4.2.18): the names a computer goes by and its MAC.

use nocturne_identify::Observation;
use nocturne_identify::finder::{Packet, To, Unread};

use super::{Common, Question};
use crate::util;

pub(crate) const PORT: u16 = 137;
/// The name `*` in the spelling of NetBIOS: each half byte as a letter from `A`, sixteen bytes.
const EVERYBODY: &[u8; 32] = b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
/// The type and class of the question, NBSTAT and IN.
const STATUS: [u8; 4] = [0, 0x21, 0, 1];
/// Bytes of one name in the answer: fifteen letters, a kind, two bytes of flags.
const NAME: usize = 18;

pub(crate) fn bytes() -> Vec<u8> {
    let number = util::random_u64().to_be_bytes();
    let mut bytes = vec![number[0], number[1], 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 32];
    bytes.extend_from_slice(EVERYBODY);
    bytes.push(0);
    bytes.extend_from_slice(&STATUS);
    bytes
}

pub(super) fn question() -> Question {
    Question {
        common: Common::NetBios,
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
    let is_answer = bytes.get(2).is_some_and(|flags| flags & 0x80 != 0);
    if !is_answer || bytes.get(6..8) == Some(&[0, 0]) {
        return Err(Unread::NotAnAnswer);
    }
    let broken = || Unread::Broken("the list of names breaks off".to_owned());
    // The name that was asked for stands in front, spelled out or as a pointer to somewhere else.
    let mut start = 12;
    loop {
        match bytes.get(start).ok_or_else(broken)? {
            0 => {
                start += 1;
                break;
            }
            length if length & 0xc0 == 0xc0 => {
                start += 2;
                break;
            }
            length => start += usize::from(*length) + 1,
        }
    }
    if bytes.get(start..start + 4) != Some(&STATUS) {
        return Err(Unread::NotAnAnswer);
    }
    // Type, class, four bytes of lifetime, two of length, then the number of names.
    let count = usize::from(*bytes.get(start + 10).ok_or_else(broken)?);
    let names = bytes
        .get(start + 11..start + 11 + count * NAME)
        .ok_or_else(broken)?;
    let name = names
        .chunks_exact(NAME)
        // Kind 0 that is no group: the computer itself. The groups are its domain.
        .find(|name| name[15] == 0 && name[16] & 0x80 == 0)
        .map(|name| {
            String::from_utf8_lossy(&name[..15])
                .trim_matches(['\0', ' '])
                .to_owned()
        })
        .filter(|name| !name.is_empty());
    let address = bytes
        .get(start + 11 + count * NAME..start + 17 + count * NAME)
        .map(hex::encode)
        .and_then(|digits| nocturne_identify::finder::mac(&digits));
    let seen: Vec<Observation> = [("netbios.name", name), ("netbios.mac", address)]
        .into_iter()
        .filter_map(|(field, value)| Some(Observation::value(field, value?, at, via)))
        .collect();
    if seen.is_empty() {
        return Err(Unread::Broken("it has no name of its own".to_owned()));
    }
    Ok(seen)
}
