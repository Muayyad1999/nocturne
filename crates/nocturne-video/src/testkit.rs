//! What several tests need.

use chrono::{NaiveDate, TimeDelta};

use crate::camera::picture::{Moment, Scene};

/// Bytes from the hexadecimal digits a test is easier to read with.
pub(crate) fn hex(digits: &str) -> Vec<u8> {
    let digits: Vec<u8> = digits.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// A sum over bytes (FNV-1a, 64 bits), to hold a stream against figures another
/// program gave without keeping its output here.
pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, &byte| {
        (sum ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// One RTP packet, the marker set.
pub(crate) fn packet(kind: u8, sequence: u16, ticks: u32, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    crate::rtp::write(&mut bytes, true, kind, sequence, ticks, 7);
    bytes.extend_from_slice(payload);
    bytes
}

/// The streams under `tests/streams`: packets as they stand in an RTSP
/// connection, a dollar sign, the channel and the length before each. ffmpeg
/// 6.1.1 made and packed them out of its own test pictures and tones.
pub(crate) fn interleaved(mut stream: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    std::iter::from_fn(move || {
        let (&[dollar, channel, high, low], rest) = stream.split_first_chunk::<4>()?;
        assert_eq!(dollar, b'$');
        let (packet, rest) = rest.split_at(usize::from(u16::from_be_bytes([high, low])));
        stream = rest;
        Some((channel, packet))
    })
}

/// Picture `number` of a camera that sends 25 a second and was switched on on
/// 25 December 2026 at 14:07:32.
pub(crate) fn moment(number: u32) -> Moment {
    let start = NaiveDate::from_ymd_opt(2026, 12, 25)
        .and_then(|day| day.and_hms_opt(14, 7, 32))
        .unwrap();
    Moment {
        number,
        clock: start + TimeDelta::milliseconds(i64::from(number) * 40),
    }
}

pub(crate) fn scene() -> Scene {
    Scene::new(12, "Gate 3", 640, 360).unwrap()
}

/// The smallest picture that says everything: tests that are not about the
/// size are quicker with it.
pub(crate) fn small() -> Scene {
    scene().sized(320, 192).unwrap()
}
