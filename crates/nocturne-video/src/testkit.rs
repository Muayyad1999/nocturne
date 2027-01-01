//! What several tests need.

use chrono::{NaiveDate, TimeDelta};

use crate::camera;
use crate::camera::picture::{self, Moment, Painted, Scene};
use crate::camera::strict::{self, Shown};
use crate::{Codec, Description, Kind, Unit};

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

/// Looks at the units of one of our own streams as a decoder would: sets out
/// of the description, pictures out of the body.
#[derive(Default)]
pub(crate) struct Eye {
    h264: strict::H264,
    h265: strict::H265,
    codec: Option<Codec>,
}

impl Eye {
    pub(crate) fn sees(&mut self, unit: &Unit) -> Shown {
        if let Some(description) = &unit.description {
            self.codec = Some(description.codec);
            for set in sets(description) {
                match description.codec {
                    Codec::H264 => assert!(self.h264.unit(&set).is_none()),
                    _ => assert!(self.h265.unit(&set).is_none()),
                }
            }
        }
        if self.codec == Some(Codec::Jpeg) {
            return strict::jpeg(&unit.body);
        }
        let units = lengths(&unit.body);
        let [slice] = &units[..] else {
            panic!("{} units in a picture of one slice", units.len());
        };
        match self.codec {
            Some(Codec::H264) => self.h264.unit(slice),
            _ => self.h265.unit(slice),
        }
        .expect("a picture")
    }

    /// What is painted in it; `None` for a filler.
    pub(crate) fn reads(&mut self, unit: &Unit) -> Option<Painted> {
        let shown = self.sees(unit);
        picture::read(&shown.luma, shown.width as usize, shown.width, shown.height)
    }
}

/// The parameter sets the camera sent, out of `avcC` or `hvcC`.
fn sets(description: &Description) -> Vec<Vec<u8>> {
    let record = &description.own_record[..];
    let set = |at: &mut usize| {
        let length = usize::from(u16::from_be_bytes([record[*at], record[*at + 1]]));
        *at += 2 + length;
        record[*at - length..*at].to_vec()
    };
    match description.codec {
        Codec::H264 => {
            let mut at = 6;
            let sps = set(&mut at);
            assert_eq!(record[at], 1);
            at += 1;
            vec![sps, set(&mut at)]
        }
        Codec::H265 => {
            assert_eq!(record[22], 3);
            let mut at = 23;
            (0..3)
                .map(|_| {
                    at += 3;
                    set(&mut at)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Units with a length of four bytes before each.
pub(crate) fn lengths(mut body: &[u8]) -> Vec<Vec<u8>> {
    let mut units = Vec::new();
    while let Some((length, rest)) = body.split_first_chunk::<4>() {
        let (unit, rest) = rest.split_at(u32::from_be_bytes(*length) as usize);
        units.push(unit.to_vec());
        body = rest;
    }
    assert!(body.is_empty());
    units
}

/// What the camera sends of a stream, up to so many pictures: the units as
/// a viewer gets them.
pub(crate) fn watched(stream: camera::Stream, pictures: usize) -> Vec<Unit> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap();
    let noon = NaiveDate::from_ymd_opt(2026, 12, 25).and_then(|day| day.and_hms_opt(12, 0, 0));
    let tracks = crate::Tracks {
        video: true,
        sound: stream.sound,
        metadata: stream.metadata,
    };
    let camera = camera::Camera::new(camera::Setup::new(stream, noon.unwrap().and_utc()));
    runtime.block_on(async {
        let (near, far) = tokio::io::duplex(256 * 1024);
        tokio::spawn(async move { camera.serve(far, "198.51.100.7").await });
        let (url, _) = crate::Address::take_apart("rtsp://192.0.2.64/live").unwrap();
        let ask = crate::Ask {
            tracks,
            ..crate::Ask::new(url)
        };
        let mut session = crate::open(near, ask).await.unwrap();
        session.play(crate::Play::default()).await.unwrap();
        let (mut units, mut seen) = (Vec::new(), 0);
        while seen < pictures {
            let unit = session.next().await.unwrap().unwrap();
            seen += usize::from(matches!(unit.kind, Kind::Key | Kind::Picture));
            units.push(unit);
        }
        units
    })
}
