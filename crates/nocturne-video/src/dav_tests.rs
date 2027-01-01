//! Against files of our own writer, which was written from the same facts and
//! whose files ffmpeg reads (`judges.rs`). No recorder's own file has
//! been read here.

use std::io::Cursor;

use chrono::TimeZone;

use super::*;
use crate::camera::{Camera, Coding, Setup, Stream, h264};
use crate::mp4::{Clip, Start};
use crate::testkit::{Eye, small};

const H264: Coding = Coding::H264(h264::Says::InOrder);

fn at(seconds: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap() + TimeDelta::seconds(seconds)
}

const ZONE: TimeDelta = TimeDelta::hours(2);

/// Ten seconds of film at 25 a second with a hole of a minute after the
/// fourth, by a clock two hours ahead.
fn file(coding: Coding) -> Vec<u8> {
    let stream = Stream {
        coding,
        sound: true,
        every: 25,
        ..Stream::new(small())
    };
    let recorder = Camera::new(Setup {
        zone: 7200,
        recorded: vec![(at(-3600), at(-3596)), (at(-3536), at(-3530))],
        ..Setup::new(stream, at(0))
    });
    recorder.film_file("/", at(-3600), at(0)).unwrap()
}

/// All of it, in pieces of this size.
fn unpack(file: &[u8], piece: usize) -> Result<Vec<Unit>, Error> {
    let mut unpacker = Unpacker::new(ZONE);
    let mut units = Vec::new();
    for piece in file.chunks(piece) {
        unpacker.push(piece);
        while let Some(unit) = unpacker.next_unit()? {
            units.push(unit);
        }
    }
    Ok(units)
}

fn pictures(units: &[Unit]) -> Vec<&Unit> {
    units
        .iter()
        .filter(|unit| unit.kind != Kind::Sound)
        .collect()
}

#[test]
fn a_dav_file_gives_the_pictures_it_holds_and_their_times() {
    for coding in [H264, Coding::H265, Coding::Jpeg] {
        let file = file(coding);
        let units = unpack(&file, 10_007).unwrap();
        let mut eye = Eye::default();
        let seen = pictures(&units);
        assert_eq!(seen.len(), 250);
        let mut first = None;
        for (number, unit) in seen.iter().enumerate() {
            let number = number as i64;
            let painted = eye.reads(unit).unwrap();
            assert_eq!(
                i64::from(painted.number - *first.get_or_insert(painted.number)),
                { number + if number < 100 { 0 } else { 60 * 25 } }
            );
            // The hole is not waited through.
            assert_eq!(unit.stream_us, number * 40_000);
            let hole = if number < 100 { 0 } else { 60_000 };
            let filmed = at(-3600) + TimeDelta::milliseconds(number * 40 + hole);
            assert_eq!(unit.filmed, Some(filmed), "picture {number}");
            let key = number % 25 == 0 || coding == Coding::Jpeg;
            assert_eq!(unit.kind == Kind::Key, key);
            assert_eq!(unit.description.is_some(), number == 0);
            let gap = (number == 100).then_some(0);
            assert_eq!(unit.gap_before, gap);
        }
        let sound: Vec<&Unit> = units
            .iter()
            .filter(|unit| unit.kind == Kind::Sound)
            .collect();
        let described = sound[0].description.as_ref().unwrap();
        assert_eq!((described.codec, described.rate), (Codec::Alaw, 8000));
        assert_eq!(
            sound.iter().map(|unit| unit.body.len()).sum::<usize>(),
            80_000
        );

        // However it comes, it is the same.
        for piece in [1, 23, 4096] {
            assert!(unpack(&file, piece).unwrap() == units);
        }
        let mut film = Film::open(Cursor::new(&file), ZONE).unwrap();
        assert_eq!(film.length().num_milliseconds(), 10_000);
        assert_eq!(film.filmed().unwrap().0, at(-3600));
        let mut read = Vec::new();
        while let Some(unit) = film.next_unit().unwrap() {
            read.push(unit);
        }
        assert!(read == units);
    }
}

#[test]
fn a_dav_file_is_saved_as_films_without_its_holes() {
    let file = file(H264);
    let mut film = Film::open(Cursor::new(&file), ZONE).unwrap();
    let mut made = Vec::new();
    let mut clip: Option<Clip<Cursor<Vec<u8>>>> = None;
    let (mut setup, mut tone) = (None, None);
    while let Some(unit) = film.next_unit().unwrap() {
        match unit.kind {
            Kind::Sound => tone = unit.description.clone().or(tone),
            _ => setup = unit.description.clone().or(setup),
        }
        if let Some(open) = &mut clip {
            if open.push(&unit).unwrap() {
                continue;
            }
            made.push(clip.take().unwrap().finish().unwrap().1);
        }
        let start = Start::new(unit.filmed.unwrap());
        let mut next =
            Clip::begin(Cursor::default(), start, setup.as_ref().unwrap(), None).unwrap();
        assert!(next.push(&unit).unwrap());
        clip = Some(next);
    }
    made.push(clip.unwrap().finish().unwrap().1);
    let made: Vec<_> = made
        .iter()
        .map(|m| (m.pictures, m.length.as_millis()))
        .collect();
    assert_eq!(made, [(100, 4000), (150, 6000)]);
}

#[test]
fn a_dav_file_goes_on_from_the_whole_picture_before_any_moment() {
    let file = file(H264);
    let mut film = Film::open(Cursor::new(&file), ZONE).unwrap();
    for (moment, place) in [
        (5_500, 5_000),
        (4_000, 4_000),
        (3_999, 3_000),
        (-1, 0),
        (99_000, 9_000),
    ] {
        film.go_to(moment * 1000).unwrap();
        let unit = film.next_unit().unwrap().unwrap();
        assert_eq!(
            (unit.kind, unit.stream_us),
            (Kind::Key, place * 1000),
            "{moment}"
        );
        let hole = if place < 4000 { 0 } else { 60_000 };
        assert_eq!(
            unit.filmed.unwrap(),
            at(-3600) + TimeDelta::milliseconds(place + hole)
        );
        assert!(unit.description.is_some());
        Eye::default().reads(&unit).unwrap();
    }
}

#[test]
fn what_stands_between_the_frames_is_passed_over_and_said() {
    let file = file(H264);
    let frames = starts(&file);
    // A head before everything, lines of another program in the middle, the
    // word a frame begins with among them, and half a frame.
    let (third, fourth) = (frames[6], frames[80]);
    let mut spoilt = b"DAHUA".to_vec();
    spoilt.resize(1024, 7);
    spoilt.extend_from_slice(&file[..third]);
    spoilt.extend_from_slice(b"DHAV is no frame, DHA neither");
    spoilt.extend_from_slice(&file[third..fourth + 300]);
    spoilt.extend_from_slice(&file[frames[81]..]);
    for piece in [1, 1000, usize::MAX] {
        let units = unpack(&spoilt, piece).unwrap();
        let seen = pictures(&units);
        let mut eye = Eye::default();
        // Panics on a picture that leans on one that is missing.
        seen.iter()
            .for_each(|unit| assert!(eye.reads(unit).is_some()));
        let gaps: Vec<usize> = (0..seen.len())
            .filter(|&at| seen[at].gap_before.is_some())
            .collect();
        // Up to the third picture; then from the second whole one on.
        assert_eq!(gaps[..2], [3, 3 + 15]);
        assert!(seen.len() < 250 && seen.len() > 190, "{}", seen.len());
    }
    let mut film = Film::open(Cursor::new(&spoilt), ZONE).unwrap();
    assert_eq!(film.length().num_milliseconds(), 10_000);
    film.go_to(9_000_000).unwrap();
    assert_eq!(film.next_unit().unwrap().unwrap().stream_us, 9_000_000);
}

/// Where each frame begins.
fn starts(file: &[u8]) -> Vec<usize> {
    let (mut at, mut starts) = (0, Vec::new());
    while let Some(head) = Head::read(&file[at..]) {
        starts.push(at);
        at += head.length;
        if at == file.len() {
            break;
        }
    }
    starts
}

#[test]
fn a_dav_file_cut_at_any_byte_gives_every_whole_frame() {
    let file = file(Coding::Jpeg);
    let starts = starts(&file);
    for cut in (0..file.len()).filter(|cut| cut % 211 == 0 || *cut < 60) {
        let whole = starts.iter().skip(1).filter(|&&start| start <= cut).count();
        assert_eq!(unpack(&file[..cut], 4096).unwrap().len(), whole);
        match Film::open(Cursor::new(&file[..cut]), ZONE) {
            Ok(film) => assert!(whole > 0 && film.length_ms > 0),
            Err(error) => assert!(whole == 0 && matches!(error, Error::Empty)),
        }
    }
}

#[test]
fn a_frame_that_promises_more_than_there_is_hides_none_behind_it() {
    let file = file(Coding::Jpeg);
    let starts = starts(&file);
    let near_the_end = starts[starts.len() - 3];
    let mut promise = file[..HEAD].to_vec();
    promise[12..16].copy_from_slice(&8_000_000_u32.to_le_bytes());
    let spoilt = [&file[..near_the_end], &promise, &file[near_the_end..]].concat();
    // Who reads on waits for it as long as it can still come.
    assert_eq!(unpack(&spoilt, 4096).unwrap().len(), starts.len() - 3);
    let mut film = Film::open(Cursor::new(&spoilt), ZONE).unwrap();
    let mut count = 0;
    while film.next_unit().unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, starts.len());
}

#[test]
fn a_frame_with_no_room_for_anything_is_passed_over() {
    let file = file(Coding::Jpeg);
    let mut spoilt = Vec::new();
    for (kind, length) in [KEY, OTHER, SOUND]
        .into_iter()
        .flat_map(|kind| (SHORTEST..=40).map(move |length| (kind, length)))
    {
        let mut frame = file[..HEAD].to_vec();
        frame.resize(length, 0);
        frame[4] = kind;
        frame[12..16].copy_from_slice(&(length as u32).to_le_bytes());
        frame[length - TAIL_SIZE..length - 4].copy_from_slice(TAIL);
        frame[length - 4..].copy_from_slice(&(length as u32).to_le_bytes());
        spoilt.extend_from_slice(&frame);
    }
    spoilt.extend_from_slice(&file);
    let read = unpack(&spoilt, 4096).unwrap().len();
    assert_eq!(read, unpack(&file, 4096).unwrap().len());
    assert!(Film::open(Cursor::new(&spoilt), ZONE).is_ok());
}

/// The smallest frame that calls itself a whole picture has 28 bytes, and a
/// file may hold three hundred million of them.
#[test]
fn a_file_of_nothing_but_whole_pictures_fills_no_memory() {
    let mut frame = file(Coding::Jpeg)[..20].to_vec();
    frame[12..16].copy_from_slice(&(SHORTEST as u32).to_le_bytes());
    frame.extend_from_slice(TAIL);
    frame.extend_from_slice(&(SHORTEST as u32).to_le_bytes());
    // What stands behind the head belongs to the tail of so short a frame.
    let many = frame.repeat(MAX_KEYS + MAX_KEYS / 5);
    let film = Film::open(Cursor::new(&many), ZONE).unwrap();
    assert!((MAX_KEYS / 2..MAX_KEYS).contains(&film.keys.len()));
    assert_eq!(film.keys[0].0, 0, "it still begins at its beginning");
    let apart = film.keys[1].0 - film.keys[0].0;
    assert!(film.keys.windows(2).all(|two| two[1].0 - two[0].0 <= apart));
}

#[test]
fn a_file_of_false_beginnings_is_given_up() {
    let mut film = file(Coding::Jpeg);
    let mut promise = film[..HEAD].to_vec();
    promise[12..16].copy_from_slice(&64_u32.to_le_bytes());
    for _ in 0..20_000 {
        film.extend_from_slice(&promise);
    }
    let error = Film::open(Cursor::new(&film), ZONE).err().unwrap();
    assert!(error.to_string().contains("damaged"), "{error}");
}

#[test]
fn an_encrypted_film_is_said_to_be_one() {
    let mut file = file(H264);
    for start in starts(&file) {
        let head = Head::read(&file[start..]).unwrap();
        let content = start + HEAD + head.extension..start + head.length - TAIL_SIZE;
        file[content].iter_mut().for_each(|byte| *byte ^= 0x5a);
    }
    let error = unpack(&file, 4096).err().unwrap();
    assert!(error.to_string().contains("most likely"), "{error}");
    assert!(error.to_string().contains("encrypted"), "{error}");
    let other = Film::open(Cursor::new(vec![b'D'; 3_000_000]), ZONE)
        .err()
        .unwrap();
    assert!(matches!(other, Error::Empty));
    assert!(matches!(
        unpack(&vec![b'D'; 3_000_000], 4096),
        Err(Error::Empty)
    ));
}

#[test]
fn a_count_that_runs_over_places_pictures_inside_their_second() {
    let mut line = Line::default();
    // Two pictures in three seconds, for two minutes: the count runs over
    // once in between, and began anywhere.
    for number in 0..80_i64 {
        let ms = number * 1500 + 700;
        let hole = line.step(ms / 1000, (ms as u16).wrapping_add(65_000), Some(40));
        assert!(!hole);
        assert_eq!(line.place, number * 1500);
        // By the second picture the moment is known to half a second.
        assert!((line.moment() - ms).abs() <= if number == 0 { 1000 } else { 700 });
    }
    // Sound that lies a little before the picture written ahead of it.
    line.step(119, (119_140_u32 as u16).wrapping_add(65_000), None);
    assert_eq!(line.place, 79 * 1500 - 60);
    // A count of something else: then the dates alone count.
    let mut line = Line::default();
    for number in 0..10_i64 {
        line.step(number * 2, (number * 9000) as u16, Some(40));
        assert_eq!(line.place, number * 2000);
    }
    // A clock that is set back is a hole too, and never runs backwards.
    assert!(line.step(-3600, 0, Some(40)));
    assert_eq!(line.place, 18_040);
}

/// Ten seconds at 25 a second, with what the head of each frame says of its
/// time changed: its date in seconds, and its count.
fn retimed(change: impl Fn(u32, u16) -> (u32, u16)) -> Vec<u8> {
    let recorder = Camera::new(Setup {
        zone: 7200,
        recorded: vec![(at(0), at(10))],
        ..Setup::new(
            Stream {
                coding: H264,
                sound: true,
                every: 25,
                ..Stream::new(small())
            },
            at(60),
        )
    });
    let mut file = recorder.film_file("/", at(0), at(10)).unwrap();
    let mut from = 0;
    while let Some(head) = Head::read(&file[from..]) {
        let field = &mut file[from + 16..from + 22];
        // All of it lies in one minute, so the lowest six bits are the second.
        let date = u32::from_le_bytes(field[..4].try_into().unwrap());
        let (second, count) = change(date & 63, head.millis);
        field[..4].copy_from_slice(&(date - (date & 63) + second).to_le_bytes());
        field[4..].copy_from_slice(&count.to_le_bytes());
        from += head.length;
        if from == file.len() {
            break;
        }
    }
    assert_eq!(from, file.len());
    file
}

/// Somebody puts the clock of the recorder right while it records, here by five
/// seconds back after the seventh.
#[test]
fn a_clock_set_back_a_little_does_not_squeeze_the_film() {
    let file = retimed(|second, count| (second + if second < 7 { 20 } else { 15 }, count));
    let mut film = Film::open(Cursor::new(&file), ZONE).unwrap();
    assert_eq!(film.length().num_milliseconds(), 10_000);
    let units = unpack(&file, 4096).unwrap();
    let seen = pictures(&units);
    assert_eq!(seen.len(), 250);
    for (number, unit) in seen.iter().enumerate() {
        let number = number as i64;
        assert_eq!(unit.stream_us, number * 40_000);
        // The date is believed where it stands.
        let shown =
            at(if number < 7 * 25 { 20 } else { 15 }) + TimeDelta::milliseconds(number * 40);
        let off = (unit.filmed.unwrap() - shown).num_milliseconds();
        assert!(off.abs() < 1000, "picture {number} is off by {off} ms");
    }
    film.go_to(8_500_000).unwrap();
    let unit = film.next_unit().unwrap().unwrap();
    assert_eq!((unit.kind, unit.stream_us), (Kind::Key, 8_000_000));
}

/// As FFmpeg knows it of some files.
#[test]
fn a_count_that_stands_still_leaves_the_dates_and_the_pictures_a_second() {
    let file = retimed(|second, _| (second, 4711));
    let mut film = Film::open(Cursor::new(&file), ZONE).unwrap();
    assert_eq!(film.length().num_milliseconds(), 10_000);
    let units = unpack(&file, 4096).unwrap();
    let seen = pictures(&units);
    assert_eq!(seen.len(), 250);
    // Before the fourth nobody can know it.
    for (number, unit) in seen.iter().enumerate().skip(3) {
        assert_eq!(unit.stream_us, number as i64 * 40_000);
    }
    for unit in units.iter().filter(|unit| unit.kind == Kind::Sound).skip(3) {
        assert!((unit.filmed.unwrap() - at(0)).num_milliseconds() - unit.stream_us / 1000 <= 1000);
    }
    film.go_to(8_500_000).unwrap();
    let unit = film.next_unit().unwrap().unwrap();
    assert_eq!((unit.kind, unit.stream_us), (Kind::Key, 8_000_000));
}

#[test]
fn aac_is_taken_out_of_its_own_frames() {
    let adts = |unit: &[u8]| {
        let size = unit.len() + 7;
        // AAC-LC, 16 kHz, one channel.
        let head = [
            0xff,
            0xf1,
            1 << 6 | 8 << 2,
            1 << 6 | (size >> 11) as u8,
            (size >> 3) as u8,
            (size << 5) as u8 | 0x1f,
            0xfc,
        ];
        [&head[..], unit].concat()
    };
    let mut unpacker = Unpacker::new(ZONE);
    let says = Says {
        sound: Some((1, 0x1a, 4)),
        ..Says::default()
    };
    unpacker.heard(
        says,
        &[
            adts(b"first"),
            adts(b"second"),
            adts(b"third")[..9].to_vec(),
        ]
        .concat(),
    );
    let units: Vec<Unit> = unpacker.ready.drain(..).collect();
    let bodies: Vec<&[u8]> = units.iter().map(|unit| &unit.body[..]).collect();
    assert_eq!(bodies, [&b"first"[..], b"second"]);
    assert_eq!(units[1].stream_us, 64_000);
    let description = units[0].description.as_ref().unwrap();
    assert_eq!(description.name, "mp4a.40.2");
    assert_eq!((description.rate, description.channels), (16_000, 1));
    assert_eq!(description.record[..], [0x14, 0x08]);
}

/// A decoder is set up anew when the number of the description is another one:
/// two that differ must never have the same, whichever way one goes.
#[test]
fn no_number_of_a_description_comes_twice_in_one_film() {
    let large = Stream {
        every: 25,
        coding: H264,
        ..Stream::new(small().sized(640, 360).unwrap())
    };
    let recorder = Camera::new(Setup {
        recorded: vec![(at(0), at(10))],
        ..Setup::new(large, at(60))
    });
    let mut both = file(H264);
    both.extend(recorder.film_file("/", at(0), at(10)).unwrap());
    let mut film = Film::open(Cursor::new(&both), ZONE).unwrap();
    let mut numbers = Vec::new();
    for (moment, width) in [(1_000, 320), (15_000, 640), (1_000, 320), (15_000, 640)] {
        film.go_to(moment * 1000).unwrap();
        let unit = film.next_unit().unwrap().unwrap();
        let description = unit.description.unwrap();
        assert_eq!(description.width, width);
        numbers.push(description.epoch);
    }
    assert!(numbers.is_sorted_by(|a, b| a < b), "{numbers:?}");
}
