//! What a recorder hands out as a file: `.dav`, for a lab recorder that is
//! asked for a stretch of film.

use bytes::Bytes;
use chrono::{Datelike, NaiveDateTime, Timelike};

/// What a frame holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    Key,
    Picture,
    Sound,
}

/// Appends one frame. `moment` is the recorder's local time, `extension` what
/// it says about the content.
pub(super) fn frame(
    out: &mut Vec<u8>,
    holds: Holds,
    number: u32,
    moment: NaiveDateTime,
    extension: &[u8],
    content: &[Bytes],
) {
    let size: usize = content.iter().map(Bytes::len).sum();
    let length = 24 + extension.len() + size + 8;
    let at = out.len();
    out.extend_from_slice(b"DHAV");
    let kind = match holds {
        Holds::Key => 0xfd,
        Holds::Picture => 0xfc,
        Holds::Sound => 0xf0,
    };
    out.extend_from_slice(&[kind, 0, 0, 0]);
    out.extend_from_slice(&number.to_le_bytes());
    out.extend_from_slice(&(length as u32).to_le_bytes());
    let year = (moment.year() - 2000).clamp(0, 63) as u32;
    let date = year << 26
        | moment.month() << 22
        | moment.day() << 17
        | moment.hour() << 12
        | moment.minute() << 6
        | moment.second();
    out.extend_from_slice(&date.to_le_bytes());
    // It counts on and runs over; nothing ties it to the second.
    let millis = moment.and_utc().timestamp_millis() as u16;
    out.extend_from_slice(&millis.to_le_bytes());
    out.push(extension.len() as u8);
    let sum = out[at..]
        .iter()
        .fold(0_u8, |sum, &byte| sum.wrapping_add(byte));
    out.push(sum);
    out.extend_from_slice(extension);
    for part in content {
        out.extend_from_slice(part);
    }
    out.extend_from_slice(b"dhav");
    out.extend_from_slice(&(length as u32).to_le_bytes());
}

/// What the head of a picture says: coding, pictures a second, size.
pub(super) fn of_picture(coding: u8, fps: u32, (width, height): (u32, u32)) -> [u8; 12] {
    let (w, h) = ((width as u16).to_le_bytes(), (height as u16).to_le_bytes());
    [
        0x81, 0, coding, fps as u8, 0x82, 0, 0, 0, w[0], w[1], h[0], h[1],
    ]
}

/// The same of sound in A-law at 8 kHz.
pub(super) const OF_SOUND: [u8; 4] = [0x83, 1, 0x0e, 2];
