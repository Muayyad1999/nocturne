//! Everything here that reads what a stranger wrote, given what a broken or a
//! hostile one writes: good bytes with a few of them changed, left out, doubled
//! or moved, from a fixed seed, so that a finding is found again. What is
//! asked is that nothing panics, that everything ends, and that no more comes
//! out than went in could hold.
//!
//! `NOCTURNE_FUZZ=<number>` throws other dice: a loop that counts it up looks
//! for as long as one has patience, and names the number of what it finds.

use std::io::Cursor;
use std::time::Duration;

use chrono::{TimeDelta, TimeZone, Utc};
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use crate::camera::{Camera, Coding, Guard, Setup, Stream, h264};
use crate::rtp::Packet;
use crate::testkit::{interleaved, small, watched};
use crate::unpack::Unpacker;
use crate::{Address, Ask, Basic, From, Kind, Login, Play, Tracks, dav, jpeg, mp4, rtp, sdp};

/// Numbers that look like chance and are not (SplitMix64).
struct Dice(u64);

impl Dice {
    /// Each test has dice of its own.
    fn of(test: u64) -> Self {
        let round = std::env::var("NOCTURNE_FUZZ").map_or(0, |round| round.parse().unwrap());
        Self(test + (round << 8))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }

    /// The bytes with one to eight things done to them. Half of it hits the
    /// beginning, where the heads are.
    fn spoil(&mut self, good: &[u8]) -> Vec<u8> {
        let mut bytes = good.to_vec();
        for _ in 0..=self.below(8) {
            let reach = match self.below(2) {
                0 => bytes.len().min(400),
                _ => bytes.len(),
            };
            let at = self.below(reach);
            let long = 1 + self.below(40);
            let end = (at + long).min(bytes.len());
            match self.below(8) {
                0 | 1 if at < bytes.len() => bytes[at] ^= 1 << self.below(8),
                2 if at < bytes.len() => bytes[at] = [0, 0xff, 0x7f, 0x80][self.below(4)],
                // The edges of a number of 32 bits.
                3 if at + 4 <= bytes.len() => {
                    let value = [0, 1, 0x7fff_ffff, u32::MAX, 0xffff][self.below(5)];
                    bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
                }
                4 => drop(bytes.drain(at..end)),
                5 => {
                    let again = bytes[at..end].to_vec();
                    bytes.splice(at..at, again);
                }
                6 => bytes.truncate(at),
                _ => {
                    let other = self.below(bytes.len());
                    let end = end.min(at + bytes.len() - other);
                    bytes.copy_within(at..end, other);
                }
            }
        }
        bytes
    }
}

const STREAMS: [(&str, &[u8], &[u8]); 6] = [
    (
        "aac",
        include_bytes!("../tests/streams/aac.sdp"),
        include_bytes!("../tests/streams/aac.rtp"),
    ),
    (
        "between",
        include_bytes!("../tests/streams/between.sdp"),
        include_bytes!("../tests/streams/between.rtp"),
    ),
    (
        "h264",
        include_bytes!("../tests/streams/h264.sdp"),
        include_bytes!("../tests/streams/h264.rtp"),
    ),
    (
        "h265",
        include_bytes!("../tests/streams/h265.sdp"),
        include_bytes!("../tests/streams/h265.rtp"),
    ),
    (
        "jpeg",
        include_bytes!("../tests/streams/jpeg.sdp"),
        include_bytes!("../tests/streams/jpeg.rtp"),
    ),
    (
        "latm",
        include_bytes!("../tests/streams/latm.sdp"),
        include_bytes!("../tests/streams/latm.rtp"),
    ),
];

#[test]
fn descriptions_and_packets_of_a_stranger_break_nothing() {
    let mut dice = Dice::of(1);
    let mut given = 0;
    for (name, sdp, packets) in STREAMS {
        let packets: Vec<&[u8]> = interleaved(packets).map(|(_, packet)| packet).collect();
        let total: usize = packets.iter().map(|packet| packet.len()).sum();
        for round in 0..400 {
            // Every second time the description is good, or the packets would
            // seldom be read at all.
            let text = if round % 2 == 0 {
                sdp.to_vec()
            } else {
                dice.spoil(sdp)
            };
            let Some(announced) = sdp::Announcement::read(&text) else {
                continue;
            };
            assert!(announced.sections.len() <= 16);
            for section in &announced.sections {
                for format in &section.formats {
                    let Ok(mut unpacker) = Unpacker::new(section, format) else {
                        continue;
                    };
                    let mut frames = Vec::new();
                    for packet in &packets {
                        let bytes = match dice.below(4) {
                            0 => dice.spoil(packet),
                            _ => packet.to_vec(),
                        };
                        rtp::reports(&bytes).for_each(drop);
                        let Some(packet) = Packet::read(&bytes) else {
                            continue;
                        };
                        let _ = packet.replay();
                        let _ = packet.jpeg_head();
                        let missing = (dice.below(20) == 0).then_some(1);
                        if unpacker.packet(&packet, missing, &mut frames).is_err() {
                            break;
                        }
                    }
                    let _ = unpacker.end(&mut frames);
                    given += frames.len();
                    // Sound can double, when it is made into samples of 16
                    // bits, or grow eightfold (G.726 with 2 bits), and a JPEG
                    // gets its head with every picture.
                    let out: usize = frames.iter().map(|frame| frame.body.len()).sum();
                    assert!(
                        out <= 8 * total + 1000 * (1 + frames.len()),
                        "{name}: {out}"
                    );
                }
            }
        }
    }
    assert!(given > 5_000, "most of it is read all the same: {given}");
}

#[test]
fn addresses_and_pictures_of_a_stranger_break_nothing() {
    let mut dice = Dice::of(2);
    let addresses = [
        "rtsp://admin:pa%20ss@192.0.2.64:554/cam/realmonitor?channel=1&subtype=0#x",
        "rtsps://[2001:db8::1%25eth0]/user=admin&password=secret&channel=1",
        "rtsp://192.0.2.64/a/b;c=d/../trackID=1?token=abcdef",
    ];
    for _ in 0..30_000 {
        let spoilt = dice.spoil(addresses[dice.0 as usize % 3].as_bytes());
        let text = String::from_utf8_lossy(&spoilt);
        if let Ok((address, _)) = Address::take_apart(&text) {
            let shown = format!("{address} {address:?}");
            assert!(shown.len() < 20_000);
            let _ = address.repeated_in(&text);
        }
    }
    let still = crate::camera::jpeg::still(&small(), &crate::testkit::moment(3));
    for _ in 0..20_000 {
        if let Some((width, height)) = jpeg::size(&dice.spoil(&still[..700])) {
            assert!(width > 0 && height > 0);
        }
    }
}

/// What a camera said in a whole visit, byte for byte.
fn visit(
    camera: &Camera,
    runtime: &tokio::runtime::Runtime,
    (ask, play): (Ask, Play),
) -> (Vec<u8>, Vec<u8>) {
    runtime.block_on(async {
        let (near, mut inner) = duplex(1 << 16);
        let (mut outer, far) = duplex(1 << 16);
        let serving = camera.clone();
        tokio::spawn(async move { serving.serve(far, "198.51.100.7").await });
        let tap = tokio::spawn(async move {
            let (mut down, mut up) = (Vec::new(), Vec::new());
            let (mut theirs, mut ours) = (vec![0; 4096], vec![0; 4096]);
            loop {
                tokio::select! {
                    got = outer.read(&mut theirs) => match got {
                        Ok(length) if length > 0 => {
                            down.extend_from_slice(&theirs[..length]);
                            let _ = inner.write_all(&theirs[..length]).await;
                        }
                        _ => return (down, up),
                    },
                    got = inner.read(&mut ours) => match got {
                        Ok(length) if length > 0 => {
                            up.extend_from_slice(&ours[..length]);
                            let _ = outer.write_all(&ours[..length]).await;
                        }
                        _ => return (down, up),
                    },
                }
            }
        });
        let mut session = crate::open(near, ask).await.unwrap();
        session.play(play).await.unwrap();
        for _ in 0..40 {
            session.next().await.unwrap().unwrap();
        }
        session.close().await;
        tap.await.unwrap()
    })
}

fn ask() -> Ask {
    let (url, _) = Address::take_apart("rtsp://192.0.2.64/live").unwrap();
    Ask {
        login: Some(Login::new("operator", "Winter 26")),
        basic: Basic::Never,
        tracks: Tracks {
            video: true,
            sound: true,
            metadata: true,
        },
        ..Ask::new(url)
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
}

/// A film that is played instead of what the camera sees.
fn film() -> (Ask, Play) {
    let mut ask = ask();
    ask.manners.onvif_replay = true;
    let start = Utc.with_ymd_and_hms(2026, 12, 25, 11, 0, 0).unwrap();
    let play = Play {
        from: From::Clock { start, end: None },
        rate_control: Some(false),
        ..Play::default()
    };
    (ask, play)
}

fn camera(coding: Coding) -> Camera {
    let noon = Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap();
    let stream = Stream {
        coding,
        sound: true,
        metadata: true,
        ..Stream::new(small())
    };
    Camera::new(Setup {
        guard: Guard {
            accounts: vec![("operator".to_owned(), "Winter 26".to_owned())],
            ..Guard::default()
        },
        recorded: vec![(noon - TimeDelta::hours(1), noon - TimeDelta::minutes(59))],
        ..Setup::new(stream, noon)
    })
}

/// The numbers a description gives, each by itself and all together with
/// others, at the edges of what a number can be: changed bytes seldom make a
/// sense of their own, and a zero in the wrong place does.
#[test]
fn numbers_at_their_edges_break_no_description() {
    const EDGES: [&str; 7] = ["", "0", "1", "16", "255", "65536", "4294967296"];
    let mut read = 0;
    for (name, sdp, packets) in STREAMS {
        let text = std::str::from_utf8(sdp).unwrap();
        let packets: Vec<&[u8]> = interleaved(packets).map(|(_, packet)| packet).collect();
        // Every number behind a stroke or a sign of equality in a line that
        // says how the coding is to be read.
        let mut numbers: Vec<std::ops::Range<usize>> = Vec::new();
        for (at, _) in text.match_indices(['/', '=']) {
            let line = text[..at].rfind('\n').map_or(0, |end| end + 1);
            let digits = text[at + 1..].bytes().take_while(u8::is_ascii_digit);
            let length = digits.count();
            if text[line..at].starts_with("a=") && length > 0 && numbers.len() < 8 {
                numbers.push(at + 1..at + 1 + length);
            }
        }
        for which in 0..1_u32 << numbers.len() {
            for edge in EDGES {
                let mut bent = text.to_owned();
                for (number, range) in numbers.iter().enumerate().rev() {
                    if which >> number & 1 == 1 {
                        bent.replace_range(range.clone(), edge);
                    }
                }
                let announced = sdp::Announcement::read(bent.as_bytes()).unwrap();
                let section = &announced.sections[0];
                let Some(Ok(mut unpacker)) =
                    section.formats.first().map(|f| Unpacker::new(section, f))
                else {
                    continue;
                };
                let mut frames = Vec::new();
                for packet in packets.iter().take(20) {
                    let packet = Packet::read(packet).unwrap();
                    unpacker.packet(&packet, None, &mut frames).unwrap();
                }
                assert!(frames.len() < 40_000, "{name}");
                read += usize::from(!frames.is_empty());
            }
        }
    }
    assert!(read > 500, "most of it is refused, not all: {read}");
}

#[test]
fn a_camera_that_says_anything_at_all_ends_or_goes_on_and_never_hangs() {
    let runtime = runtime();
    let live = || (ask(), Play::default());
    let old = Coding::H264(h264::Says::Nothing);
    let visits = [
        (Coding::Jpeg, live()),
        (old, live()),
        (Coding::H265, live()),
        (old, film()),
    ]
    .map(|(coding, how)| (visit(&camera(coding), &runtime, how.clone()).0, how));
    assert!(visits.iter().all(|(said, _)| said.len() > 20_000));
    let mut dice = Dice::of(3);
    let (mut opened, mut units) = (0, 0);
    for round in 0..2000 {
        let (said, (ask, play)) = visits[round % 4].clone();
        // It answers without listening: the numbers of the answers fit.
        let spoilt = dice.spoil(&said);
        runtime.block_on(async {
            let (near, mut far) = duplex(1 << 20);
            far.write_all(&spoilt).await.unwrap();
            let silent = dice.below(2) == 0;
            let kept = silent.then_some(far);
            let visit = async {
                let mut session = crate::open(near, ask).await.ok()?;
                opened += 1;
                session.play(play).await.ok()?;
                while let Some(Ok(unit)) = session.next().await {
                    assert!(unit.body.len() <= spoilt.len() + 1000);
                    units += 1;
                }
                let counts = session.counts();
                assert!(counts.garbled <= counts.received);
                Some(())
            };
            // By the camera's own time, which costs none of ours.
            let ended = tokio::time::timeout(Duration::from_secs(600), visit).await;
            assert!(ended.is_ok(), "it waits for ever");
            drop(kept);
        });
    }
    assert!(
        opened > 300 && units > 5000,
        "{opened} opened, {units} units"
    );
}

#[test]
fn a_viewer_that_says_anything_at_all_does_not_break_the_camera() {
    let runtime = runtime();
    let camera = camera(Coding::Jpeg);
    let (_, asked) = visit(&camera, &runtime, (ask(), Play::default()));
    let mut dice = Dice::of(4);
    for _ in 0..1500 {
        let spoilt = dice.spoil(&asked);
        runtime.block_on(async {
            let (mut near, far) = duplex(1 << 20);
            near.write_all(&spoilt).await.unwrap();
            let (mut read, write) = tokio::io::split(near);
            let camera = camera.clone();
            let drain = async {
                let mut all = vec![0; 1 << 16];
                while read.read(&mut all).await.is_ok_and(|length| length > 0) {}
            };
            let served = async {
                tokio::join!(camera.serve(far, "198.51.100.7"), drain);
            };
            let ended = tokio::time::timeout(Duration::from_secs(600), served).await;
            assert!(ended.is_ok(), "nobody is served for ever who says nothing");
            drop(write);
        });
        assert_eq!(camera.viewers(), 0);
    }
}

#[test]
fn a_film_of_a_stranger_breaks_nothing() {
    let films: [&[u8]; 3] = [
        include_bytes!("../tests/films/plain.mp4"),
        include_bytes!("../tests/films/pieces.mp4"),
        include_bytes!("../tests/films/jpeg.mov"),
    ];
    let mut dice = Dice::of(5);
    let mut read = 0;
    for round in 0..9000 {
        let spoilt = match round % 2 {
            0 => dice.spoil(films[round / 2 % 3]),
            // The index itself, which stands at the end or at the beginning.
            _ => {
                let film = films[round / 2 % 3];
                let at = film.windows(4).position(|name| name == b"moov").unwrap() - 4;
                [&film[..at], &dice.spoil(&film[at..])].concat()
            }
        };
        let _ = mp4::finish(&mut Cursor::new(spoilt.clone()));
        let Ok(mut film) = mp4::Film::open(Cursor::new(&spoilt)) else {
            continue;
        };
        film.go_to(700_000);
        let (mut units, mut bytes) = (0, 0);
        while let Ok(Some(unit)) = film.next_unit() {
            units += 1;
            bytes += unit.body.len();
            // One byte of the file can stand in many pictures, if the index
            // says so; a person stops that film.
            if units > 1000 {
                break;
            }
        }
        assert!(bytes <= units * spoilt.len());
        read += units;
    }
    assert!(read > 50_000, "{read}");
}

#[test]
fn a_dav_file_of_a_stranger_breaks_nothing() {
    let noon = Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap();
    let mut dice = Dice::of(6);
    let mut read = 0;
    for coding in [
        Coding::Jpeg,
        Coding::H264(h264::Says::Nothing),
        Coding::H265,
    ] {
        let stream = Stream {
            coding,
            sound: true,
            fps: 5,
            every: 5,
            ..Stream::new(small())
        };
        let recorder = Camera::new(Setup {
            recorded: vec![(noon, noon + TimeDelta::seconds(2))],
            ..Setup::new(stream, noon)
        });
        let good = recorder
            .film_file("/", noon, noon + TimeDelta::seconds(2))
            .unwrap();
        let rounds = if coding == Coding::Jpeg { 3000 } else { 250 };
        for _ in 0..rounds {
            let spoilt = dice.spoil(&good);
            let mut unpacker = dav::Unpacker::new(TimeDelta::zero());
            unpacker.push(&spoilt);
            unpacker.end();
            while let Ok(Some(unit)) = unpacker.next_unit() {
                assert!(unit.body.len() <= spoilt.len());
                read += 1;
            }
            if let Ok(mut film) = dav::Film::open(Cursor::new(&spoilt), TimeDelta::zero()) {
                film.go_to(1_000_000).unwrap();
                while let Ok(Some(_)) = film.next_unit() {}
            }
        }
    }
    assert!(read > 40_000, "{read}");
}

#[test]
fn our_own_films_cut_and_bent_are_finished_or_refused() {
    let units = watched(
        Stream {
            coding: Coding::Jpeg,
            sound: true,
            ..Stream::new(small())
        },
        60,
    );
    let of = |kind: Kind| {
        let unit = units.iter().find(|unit| unit.kind == kind).unwrap();
        unit.description.clone().unwrap()
    };
    let noon = Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap();
    let start = mp4::Start::new(noon);
    let mut pieces = mp4::Pieces::new(start, &of(Kind::Key), Some(&of(Kind::Sound))).unwrap();
    let mut file = pieces.head();
    for unit in &units {
        if let mp4::Pushed::Taken(piece) = pieces.push(unit) {
            file.extend_from_slice(&piece);
        }
    }
    file.extend_from_slice(&pieces.rest());
    let mut dice = Dice::of(7);
    let mut finished = 0;
    for _ in 0..3000 {
        let mut spoilt = Cursor::new(dice.spoil(&file));
        if mp4::finish(&mut spoilt).is_ok() {
            finished += 1;
            // A film that was finished is one that can be opened.
            assert!(mp4::Film::open(spoilt).is_ok());
        }
    }
    assert!(finished > 1000, "{finished}");
}
