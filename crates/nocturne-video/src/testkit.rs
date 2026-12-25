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
