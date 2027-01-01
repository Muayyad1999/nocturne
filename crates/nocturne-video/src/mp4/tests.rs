//! Films written, cut off, finished and read back.

use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, TimeZone, Utc};

use super::boxes::{Found, Put, boxed, full};
use super::index::{Chunk, Index};
use super::*;
use crate::camera::{Coding, Stream, h264};
use crate::testkit::{Eye, small, watched};
use crate::{Codec, Description, Kind, Unit};

const H264: Coding = Coding::H264(h264::Says::NoOrder);

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap()
}

/// So many pictures with their sound, a whole one every 25.
fn units(coding: Coding, sound: bool, pictures: usize) -> Vec<Unit> {
    let stream = Stream {
        coding,
        sound,
        every: 25,
        ..Stream::new(small())
    };
    watched(stream, pictures)
}

fn description(units: &[Unit], kind: Kind) -> Option<Description> {
    let unit = units.iter().find(|unit| unit.kind == kind)?;
    unit.description.as_deref().cloned()
}

type Memory = Cursor<Vec<u8>>;

fn begun(units: &[Unit]) -> Clip<Memory> {
    Clip::begin(
        Memory::default(),
        Start::new(noon()),
        &description(units, Kind::Key).unwrap(),
        description(units, Kind::Sound).as_ref(),
    )
    .unwrap()
}

/// The clip, and where each of its pieces ends and how many pictures are in
/// the file by then.
fn in_pieces(units: &[Unit]) -> (Vec<u8>, Vec<(usize, u64)>) {
    let start = Start::new(noon());
    let sound = description(units, Kind::Sound);
    let mut pieces = Pieces::new(
        start,
        &description(units, Kind::Key).unwrap(),
        sound.as_ref(),
    )
    .unwrap();
    let mut file = pieces.head();
    let (mut ends, mut pictures) = (Vec::new(), 0);
    for unit in units {
        let Pushed::Taken(piece) = pieces.push(unit) else {
            panic!("{unit:?}");
        };
        if !piece.is_empty() {
            file.extend_from_slice(&piece);
            ends.push((file.len(), pictures));
        }
        pictures += u64::from(unit.kind != Kind::Sound);
    }
    file.extend_from_slice(&pieces.rest());
    ends.push((file.len(), pictures));
    (file, ends)
}

/// Everything in a film.
fn read(file: Vec<u8>) -> Vec<Unit> {
    let mut film = Film::open(Cursor::new(file)).unwrap();
    let mut units = Vec::new();
    while let Some(unit) = film.next_unit().unwrap() {
        units.push(unit);
    }
    units
}

fn pictures(units: &[Unit]) -> Vec<&Unit> {
    units
        .iter()
        .filter(|unit| unit.kind != Kind::Sound)
        .collect()
}

/// Every picture of `read` is the one that was filmed, and stands where it
/// stood in the stream.
fn same(filmed: &[Unit], read: &[Unit]) {
    let (filmed, read) = (pictures(filmed), pictures(read));
    let begins = filmed[0].stream_us;
    let mut eye = Eye::default();
    for (filmed, read) in filmed.iter().zip(&read) {
        assert_eq!(filmed.kind, read.kind);
        assert!(filmed.body == read.body);
        let off = filmed.stream_us - begins - read.stream_us;
        assert!(off.abs() <= 12, "{off} microseconds, and a tick has 11");
        eye.reads(read).expect("a picture that says which it is");
    }
}

fn kinds(file: &[u8]) -> Vec<String> {
    let mut file = Cursor::new(file);
    let length = file.get_ref().len() as u64;
    let (mut at, mut kinds) = (0, Vec::new());
    while let Some(found) = Found::at(&mut file, at, length).unwrap() {
        kinds.push(String::from_utf8(found.kind.to_vec()).unwrap());
        at = found.end;
    }
    assert_eq!(at, length, "nothing behind the last box");
    kinds
}

#[test]
fn a_finished_recording_is_a_plain_mp4() {
    for coding in [H264, Coding::H265, Coding::Jpeg] {
        let units = units(coding, true, 120);
        let mut clip = begun(&units);
        for unit in &units {
            assert!(clip.push(unit).unwrap());
        }
        let written = clip.bytes();
        let (file, made) = clip.finish().unwrap();
        let file = file.into_inner();
        assert!(made.bytes > written);
        assert_eq!((made.pictures, made.lost), (120, 0));
        assert_eq!(made.bytes, file.len() as u64);
        // 120 pictures of 40 ms.
        assert!(
            (4_790..=4_810).contains(&made.length.as_millis()),
            "{made:?}"
        );
        assert_eq!(kinds(&file), ["ftyp", "mdat", "moov"]);
        // Nothing of the pieces is left in what a player reads.
        let index = file.windows(4).rposition(|name| name == b"moov").unwrap();
        for name in [b"mvex", b"moof", b"trex"] {
            assert!(!file[index..].windows(4).any(|four| four == name));
        }

        let read = read(file.clone());
        assert_eq!(pictures(&read).len(), 120);
        same(&units, &read);
        // The film is untouched: the sets are the camera's own, not ours.
        let (ours, theirs) = (
            description(&read, Kind::Key),
            description(&units, Kind::Key),
        );
        let (ours, theirs) = (ours.unwrap(), theirs.unwrap());
        assert_eq!(ours.own_record, theirs.own_record);
        assert_eq!(ours.name, theirs.name);
        assert_eq!((ours.width, ours.height), (320, 192));

        let samples = |units: &[Unit]| -> Vec<u8> {
            let sound = units.iter().filter(|unit| unit.kind == Kind::Sound);
            sound.flat_map(|unit| unit.body.to_vec()).collect()
        };
        let heard: Vec<u8> = samples(&units)
            .iter()
            .flat_map(|&byte| crate::sound::from_alaw(byte).to_le_bytes())
            .collect();
        assert!(samples(&read) == heard);

        // Once is enough, and twice does no harm.
        let mut again = Cursor::new(file.clone());
        let twice = finish(&mut again).unwrap();
        assert_eq!((twice.pictures, twice.bytes), (made.pictures, made.bytes));
        assert!(again.into_inner() == file);
    }
}

#[test]
fn a_recording_cut_at_any_byte_keeps_every_whole_second() {
    let units = units(H264, true, 110);
    let (file, ends) = in_pieces(&units);
    assert!(ends.len() >= 5, "{ends:?}");
    // Every byte around the ends of the pieces, where a cut can do most, every
    // seventh of the heads behind them, and a few hundred places everywhere.
    let near = |at: usize| {
        let past = |&(end, _): &(usize, u64)| at as i64 - end as i64;
        at.is_multiple_of(4999)
            || ends
                .iter()
                .map(past)
                .any(|past| (-12..40).contains(&past) || (40..700).contains(&past) && past % 7 == 0)
    };
    for at in (0..=file.len()).filter(|&at| near(at)) {
        let mut cut = Cursor::new(file[..at].to_vec());
        let whole = ends.iter().rev().find(|(end, _)| *end <= at);
        let result = finish(&mut cut);
        let Some(&(end, pictures)) = whole else {
            assert!(matches!(result, Err(Error::Empty)), "{at}: {result:?}");
            continue;
        };
        let made = result.unwrap();
        assert_eq!(
            (made.pictures, made.lost),
            (pictures, (at - end) as u64),
            "cut at {at}"
        );
        let film = cut.into_inner();
        assert_eq!(kinds(&film), ["ftyp", "mdat", "moov"]);
        if at % 13 == 0 {
            let read = read(film);
            assert_eq!(super::tests::pictures(&read).len() as u64, pictures);
            same(&units, &read);
        }
    }
}

#[test]
fn a_disk_that_kept_the_length_and_not_the_bytes_loses_only_those() {
    let units = units(H264, false, 110);
    let (file, ends) = in_pieces(&units);
    for (keep, zeros) in [(2, 1), (1, 300_000), (3, 40_000)] {
        // From the middle of a piece on there are zeros, as far as the file
        // had grown.
        let (end, pictures) = ends[keep];
        let (next, _) = ends[keep + 1];
        let mut kept = file[..end + 900].to_vec();
        kept.resize(next.max(end + zeros), 0);
        let made = finish(&mut Cursor::new(kept)).unwrap();
        assert_eq!(made.pictures, pictures);
    }
}

/// Remembers how the file looked after every single write.
struct Camcorder {
    file: Cursor<Vec<u8>>,
    seen: Vec<Vec<u8>>,
}

impl Read for Camcorder {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.file.read(into)
    }
}

impl Seek for Camcorder {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

impl Write for Camcorder {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // A disk takes what it likes.
        let taken = self.file.write(&bytes[..bytes.len().min(301)])?;
        self.seen.push(self.file.get_ref().clone());
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Storage for Camcorder {
    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.file.cut(length)?;
        self.seen.push(self.file.get_ref().clone());
        Ok(())
    }
}

#[test]
fn a_power_cut_while_it_is_finished_leaves_a_good_film() {
    let units = units(H264, true, 60);
    let (file, ends) = in_pieces(&units);
    let mut camcorder = Camcorder {
        file: Cursor::new([&file[..], b"half a piece"].concat()),
        seen: Vec::new(),
    };
    let made = finish(&mut camcorder).unwrap();
    let whole = camcorder.file.into_inner();
    assert!(camcorder.seen.len() > 4);
    for seen in camcorder.seen {
        // It plays as it is, and can still be finished.
        assert_eq!(
            pictures(&read(seen.clone())).len() as u64,
            ends.last().unwrap().1
        );
        let mut later = Cursor::new(seen);
        assert_eq!(finish(&mut later).unwrap().pictures, made.pictures);
        assert!(later.into_inner() == whole);
    }
}

/// A disk behind a cache: a power cut leaves what was brought to it before.
struct Cached {
    file: Cursor<Vec<u8>>,
    kept: std::rc::Rc<std::cell::RefCell<Vec<u8>>>,
}

impl Read for Cached {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.file.read(into)
    }
}

impl Seek for Cached {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

impl Write for Cached {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Storage for Cached {
    fn sync(&mut self) -> io::Result<()> {
        self.kept.replace(self.file.get_ref().clone());
        Ok(())
    }

    fn cut(&mut self, length: u64) -> io::Result<()> {
        self.file.cut(length)
    }
}

#[test]
fn a_power_cut_costs_seconds_and_not_what_was_filmed_before() {
    let units = units(H264, false, 500);
    let kept = std::rc::Rc::default();
    let disk = Cached {
        file: Cursor::default(),
        kept: std::rc::Rc::clone(&kept),
    };
    let said = description(&units, Kind::Key).unwrap();
    let mut clip = Clip::begin(disk, Start::new(noon()), &said, None).unwrap();
    for (number, unit) in units.iter().enumerate() {
        assert!(clip.push(unit).unwrap());
        // 25 a second: after ten seconds five of them are safe at least, and
        // one more waits for its piece.
        if number % 50 == 49 && number >= 200 {
            let made = finish(&mut Cursor::new(kept.borrow().clone())).unwrap();
            let missing = number as u64 + 1 - made.pictures;
            assert!(missing <= 25 * 7, "{missing} of {number} are gone");
        }
    }
    let (disk, made) = clip.finish().unwrap();
    assert_eq!(made.pictures, 500);
    assert!(*kept.borrow() == *disk.file.get_ref(), "all of it is safe");
}

#[test]
fn a_clip_is_a_file_that_others_can_read_while_it_grows() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("clip.mp4");
    let units = units(H264, false, 60);
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let mut clip = Clip::begin(
        file,
        Start::new(noon()),
        &description(&units, Kind::Key).unwrap(),
        None,
    )
    .unwrap();
    for unit in &units {
        clip.push(unit).unwrap();
    }
    let sofar = Film::open(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(sofar.length().num_milliseconds(), 2000);
    let (_, made) = clip.finish().unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), made.bytes);
    let film = Film::open(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(film.created(), Some(noon()));
    assert_eq!(film.length().num_milliseconds(), 2400);
}

/// Moves a unit on in the stream.
fn later(unit: &Unit, ms: i64) -> Unit {
    Unit {
        stream_us: unit.stream_us + ms * 1000,
        ..unit.clone()
    }
}

#[test]
fn a_hole_shows_the_last_picture_and_a_long_one_begins_another_film() {
    let units = units(H264, true, 75);
    let second = units
        .iter()
        .enumerate()
        .filter(|(_, unit)| unit.kind == Kind::Key)
        .nth(1)
        .unwrap()
        .0;
    let mut clip = begun(&units);
    // Twenty seconds are missing before the second whole picture.
    for (at, unit) in units.iter().enumerate() {
        let unit = if at < second {
            unit.clone()
        } else {
            later(unit, 20_000)
        };
        assert!(clip.push(&unit).unwrap());
    }
    // And then 31.
    let key = later(&units[second], 20_000 + 31_000 + 2000);
    assert!(!clip.push(&key).unwrap());
    let (file, made) = clip.finish().unwrap();
    assert_eq!(made.pictures, 75);
    assert_eq!(made.length.as_millis() / 100, 230);
    let read = read(file.into_inner());
    let (before, after) = (pictures(&read)[24].stream_us, pictures(&read)[25].stream_us);
    assert_eq!((after - before) / 1000, 20_040);
    // The sound lies where the pictures are, on both sides of the hole.
    let sound = read.iter().filter(|unit| unit.kind == Kind::Sound);
    let places: Vec<i64> = sound.map(|unit| unit.stream_us / 1000).collect();
    assert!(
        places.iter().all(|at| !(1100..20_900).contains(at)),
        "{places:?}"
    );
    assert!(
        places.iter().any(|at| (20_900..21_100).contains(at)),
        "{places:?}"
    );

    // For a picture a minute the gap is no gap.
    let start = Start {
        longest_gap: Duration::from_secs(3600),
        ..Start::new(noon())
    };
    let setup = description(&units, Kind::Key).unwrap();
    let mut clip = Clip::begin(Memory::default(), start, &setup, None).unwrap();
    for minute in 0..5 {
        assert!(clip.push(&later(&units[0], minute * 60_000)).unwrap());
    }
    let (_, made) = clip.finish().unwrap();
    assert_eq!((made.pictures, made.length.as_secs()), (5, 300));
}

#[test]
fn a_last_picture_behind_a_hole_does_not_stand_as_long_as_the_hole() {
    let units = units(H264, false, 51);
    let mut clip = begun(&units);
    for unit in &units[..50] {
        assert!(clip.push(unit).unwrap());
    }
    assert!(clip.push(&later(&units[50], 20_000)).unwrap());
    let (_, made) = clip.finish().unwrap();
    // 51 pictures of 40 ms and the twenty seconds.
    assert_eq!(made.length.as_millis() / 10, 2204);
}

#[test]
fn sound_without_pictures_does_not_fill_the_memory() {
    let units = units(H264, true, 30);
    let sound = units.iter().rfind(|unit| unit.kind == Kind::Sound).unwrap();
    let setup = description(&units, Kind::Key).unwrap();
    let begin = |longest_gap| {
        let start = Start {
            longest_gap,
            ..Start::new(noon())
        };
        let heard = description(&units, Kind::Sound);
        let mut pieces = Pieces::new(start, &setup, heard.as_ref()).unwrap();
        for unit in &units {
            pieces.push(unit);
        }
        pieces
    };
    // Ten minutes of sound and not one picture: thirty seconds are kept.
    let mut pieces = begin(Duration::from_secs(30));
    for step in 1..15_000 {
        pieces.push(&later(sound, step * 40));
    }
    let held = pieces.rest().len();
    // A few pictures are among it.
    assert!((16_000 * 30..16_000 * 40).contains(&held), "{held}");
    // Where a day without a picture is no gap, the memory is the limit.
    let mut pieces = begin(Duration::from_secs(86_400));
    for step in 1..40_000 {
        pieces.push(&Unit {
            body: vec![0xd5; 320 * 8].into(),
            ..later(sound, step * 320)
        });
    }
    let held = pieces.rest().len();
    assert!((16 << 20..17 << 20).contains(&held), "{held}");
}

#[test]
fn a_stream_that_turns_out_to_be_reordered_keeps_its_times_from_there_on() {
    let units = units(H264, false, 75);
    let setup = |reordered| {
        let said = description(&units, Kind::Key).unwrap();
        Some(std::sync::Arc::new(Description { reordered, ..said }))
    };
    let mut clip = begun(&units);
    let mut expected = Vec::new();
    for (number, unit) in units.iter().enumerate() {
        let mut unit = unit.clone();
        // From the second whole picture on it is known: of each three behind
        // it the first is shown last.
        if number == 25 {
            unit.description = setup(true);
        }
        if number >= 25 && number % 25 > 0 {
            unit.stream_us += [2, -1, -1][(number % 25 - 1) % 3] * 40_000;
        }
        expected.push((unit.stream_us - units[0].stream_us + 500) / 1000);
        assert!(clip.push(&unit).unwrap(), "the same film");
    }
    let read = read(clip.finish().unwrap().0.into_inner());
    let places = read.iter().map(|unit| (unit.stream_us + 500) / 1000);
    assert!(expected.windows(2).any(|two| two[0] > two[1]));
    for (place, expected) in places.zip(expected) {
        assert!((place - expected).abs() <= 1, "{place} {expected}");
    }
}

/// Every film of these is opened and read to its end, by a build in which a
/// number that is too large ends the program.
#[test]
fn numbers_without_measure_in_an_index_end_no_program() {
    let units = units(H264, true, 60);
    let (pieces, ends) = in_pieces(&units);
    let all = read(pieces.clone()).len();
    let mut finished = Cursor::new(pieces.clone());
    finish(&mut finished).unwrap();
    let finished = finished.into_inner();
    let patched = |file: &[u8], name: &[u8; 4], places: &[(usize, u32)]| {
        let mut file = file.to_vec();
        let at = file.windows(4).rposition(|four| four == name).unwrap() + 4;
        for &(place, value) in places {
            file[at + place..][..4].copy_from_slice(&value.to_be_bytes());
        }
        file
    };
    // A piece in the year 292,000,000.
    let late = patched(&pieces, b"tfdt", &[(4, 0x7fff_ffff), (8, 0xffff_0000)]);
    assert!(read(late.clone()).iter().any(|unit| unit.filmed.is_none()));
    finish(&mut Cursor::new(late)).unwrap();
    // Four billion samples, each four billion ticks long, in one chunk. The
    // sound is the last track.
    let most = u32::MAX;
    let long = patched(&finished, b"stts", &[(8, most), (12, most)]);
    let long = patched(&long, b"stsz", &[(8, most)]);
    let long = patched(&long, b"stsc", &[(4, 1), (12, most)]);
    let mut film = Film::open(Cursor::new(long)).unwrap();
    film.go_to(i64::MAX);
    film.go_to(3_000_000);
    while let Ok(Some(_)) = film.next_unit() {}

    // Samples that were counted together, and then a piece that tells them
    // apart: nothing of that piece can be believed.
    let (good, _) = ends[ends.len() - 1];
    for flags in [0x201, 0x101, 0x001] {
        let mut mixed = pieces[..good].to_vec();
        boxed(&mut mixed, *b"moof", |out| {
            full(out, *b"mfhd", 0, 0, |out| out.u32(99));
            boxed(out, *b"traf", |out| {
                // And with no field at all, other values for all of them.
                full(out, *b"tfhd", 0, 0x02_0018, |out| {
                    [2, 1, 4].into_iter().for_each(|value| out.u32(value));
                });
                full(out, *b"trun", 0, flags, |out| {
                    out.u32(1);
                    out.u32(0);
                    if flags != 1 {
                        out.u32(4);
                    }
                });
            });
        });
        boxed(&mut mixed, *b"mdat", |out| out.zeros(8));
        assert_eq!(read(mixed.clone()).len(), all, "{flags:x}");
        let made = finish(&mut Cursor::new(mixed)).unwrap();
        assert_eq!(made.pictures, 60);
    }
}

#[test]
fn a_piece_that_claims_more_than_it_holds_is_no_piece() {
    let units = units(H264, false, 110);
    let (mut file, ends) = in_pieces(&units);
    let &[.., (end, pictures), _] = &ends[..] else {
        panic!("{ends:?}");
    };
    // The size of its first picture, behind the name, the flags, the count,
    // the offset and the length of time.
    let run = file[end..].windows(4).position(|name| name == b"trun");
    let size = end + run.unwrap() + 4 + 4 + 4 + 4 + 4;
    file[size..size + 4].copy_from_slice(&5_000_000_u32.to_be_bytes());
    let made = finish(&mut Cursor::new(file.clone())).unwrap();
    assert_eq!(made.pictures, pictures);
    assert_eq!(made.lost, (file.len() - end) as u64);
}

#[test]
fn sound_stands_where_it_was_heard_before_and_behind_a_hole() {
    // Plain sound that begins later than the pictures.
    let all = units(H264, true, 75);
    let late = |unit: &&Unit| unit.kind != Kind::Sound || unit.stream_us > 700_000;
    let places = |units: &[Unit]| -> Vec<i64> {
        let sound = units.iter().filter(|unit| unit.kind == Kind::Sound);
        sound.map(|unit| unit.stream_us).collect()
    };
    let heard: Vec<Unit> = all.iter().filter(late).cloned().collect();
    let mut clip = begun(&all);
    assert!(heard.iter().all(|unit| clip.push(unit).unwrap()));
    let read_back = places(&read(clip.finish().unwrap().0.into_inner()));
    let (first, expected) = (read_back[0], places(&heard)[0]);
    assert!((first - expected).abs() < 1000, "{first} {expected}");

    // AAC, 64 ms a unit, with more than a second missing in the middle.
    let aac = crate::sound::aac(&[0x14, 0x08]).unwrap();
    let sound = (0..10).chain(30..40).map(|number: i64| Unit {
        kind: Kind::Sound,
        stream_us: number * 64_000,
        description: None,
        body: vec![number as u8; 20].into(),
        ..all[0].clone()
    });
    let mut mixed: Vec<Unit> = pictures(&all).into_iter().cloned().collect();
    mixed.extend(sound);
    mixed.sort_by_key(|unit| unit.stream_us);
    let setup = description(&all, Kind::Key).unwrap();
    let start = Start::new(noon());
    let mut clip = Clip::begin(Memory::default(), start, &setup, Some(&aac)).unwrap();
    assert!(mixed.iter().all(|unit| clip.push(unit).unwrap()));
    let read_back = read(clip.finish().unwrap().0.into_inner());
    assert_eq!(places(&read_back), places(&mixed));
    let bodies = |units: &[Unit]| -> Vec<u8> {
        let sound = units.iter().filter(|unit| unit.kind == Kind::Sound);
        sound.map(|unit| unit.body[0]).collect()
    };
    assert_eq!(bodies(&read_back), bodies(&mixed));
}

#[test]
fn another_size_begins_another_film_and_documents_are_left_out() {
    let units = units(H264, false, 30);
    let mut clip = begun(&units);
    // Nothing before the first whole picture.
    assert!(clip.push(&units[3]).unwrap());
    for unit in &units {
        assert!(clip.push(unit).unwrap());
    }
    let document = Unit {
        kind: Kind::Metadata,
        ..units[1].clone()
    };
    assert!(clip.push(&document).unwrap());
    let other = super::tests::units(Coding::H265, false, 1);
    assert!(!clip.push(&other[0]).unwrap());
    assert_eq!(clip.finish().unwrap().1.pictures, 30);

    let none = begun(&units).finish();
    assert!(matches!(none, Err(Error::Empty)));
    let opus = Description {
        codec: Codec::Opus,
        name: "opus".to_owned(),
        ..description(&units, Kind::Key).unwrap()
    };
    let pictures = description(&units, Kind::Key).unwrap();
    for (pictures, sound) in [(&opus, None), (&pictures, Some(&opus))] {
        let error = Pieces::new(Start::new(noon()), pictures, sound)
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "a film file cannot hold opus");
    }
}

#[test]
fn a_film_goes_on_from_the_whole_picture_before_any_moment() {
    let units = units(H264, true, 120);
    let (pieces, _) = in_pieces(&units);
    let mut finished = Cursor::new(pieces.clone());
    finish(&mut finished).unwrap();
    for file in [pieces, finished.into_inner()] {
        let mut film = Film::open(Cursor::new(file)).unwrap();
        for (moment, expected) in [
            (2_500, 2_000),
            (2_000, 2_000),
            (1_999, 1_000),
            (0, 0),
            (-5, 0),
            (99_000, 4_000),
            (3_300, 3_000),
        ] {
            film.go_to(moment * 1000);
            let (mut picture, mut sound) = (None, None);
            while picture.is_none() || sound.is_none() {
                let unit = film.next_unit().unwrap().unwrap();
                match unit.kind {
                    Kind::Sound => sound = sound.or(Some(unit)),
                    _ => picture = picture.or(Some(unit)),
                }
            }
            let (picture, sound) = (picture.unwrap(), sound.unwrap());
            assert_eq!(picture.kind, Kind::Key);
            assert!((picture.stream_us / 1000 - expected).abs() <= 1, "{moment}");
            assert!((sound.stream_us - picture.stream_us).abs() < 600_000);
            assert!(picture.description.is_some() && sound.description.is_some());
            Eye::default().reads(&picture).unwrap();
        }
    }
}

#[test]
fn a_time_the_film_began_is_said_by_every_unit() {
    let units = units(Coding::Jpeg, false, 30);
    let (file, _) = in_pieces(&units);
    for unit in read(file) {
        let since = TimeDelta::microseconds(unit.stream_us);
        assert_eq!(unit.filmed, Some(noon() + since));
    }
}

/// Films ffmpeg 6.1.1 made of its own test pictures and tones; the times and
/// the whole pictures are what its ffprobe says of them.
#[test]
fn films_of_another_program_are_read_as_it_reads_them() {
    const PLAIN: &[i64] = &[
        0, 300, 100, 200, 500, 400, 800, 600, 700, 900, 1000, 1300, 1100, 1200, 1600, 1400, 1500,
        1900, 1700, 1800,
    ];
    const PIECES: &[i64] = &[
        200, 500, 400, 300, 800, 700, 600, 1000, 900, 1200, 1100, 1400, 1300, 1600, 1500, 1900,
        1800, 1700, 2100, 2000,
    ];
    const JPEG: &[i64] = &[0, 200, 400, 600, 800];
    let plain = include_bytes!("../../tests/films/plain.mp4");
    let pieces = include_bytes!("../../tests/films/pieces.mp4");
    let jpeg = include_bytes!("../../tests/films/jpeg.mov");
    let cases: [(&[u8], Codec, &[i64], &[usize], Codec); 3] = [
        (plain, Codec::H264, PLAIN, &[0, 10], Codec::Aac),
        (pieces, Codec::H265, PIECES, &[0, 9], Codec::Aac),
        (jpeg, Codec::Jpeg, JPEG, &[0, 1, 2, 3, 4], Codec::Pcm),
    ];
    for (file, codec, times, keys, heard) in cases {
        let units = read(file.to_vec());
        let seen = pictures(&units);
        let said: Vec<i64> = seen.iter().map(|unit| unit.stream_us / 1000).collect();
        assert_eq!(said, times);
        for (number, unit) in seen.iter().enumerate() {
            assert_eq!(unit.kind == Kind::Key, keys.contains(&number), "{number}");
        }
        let setup = seen[0].description.clone().unwrap();
        assert_eq!(setup.codec, codec);
        assert_eq!((setup.width, setup.height), (176, 144));
        assert_eq!(setup.reordered, codec != Codec::Jpeg);
        let sound: Vec<&Unit> = units.iter().filter(|u| u.kind == Kind::Sound).collect();
        let tone = sound[0].description.clone().unwrap();
        assert_eq!(tone.codec, heard);
        if heard == Codec::Aac {
            assert!((32..=34).contains(&sound.len()), "{}", sound.len());
            assert_eq!(tone.name, "mp4a.40.2");
        } else {
            // Samples with the high byte first are turned round.
            let all: Vec<u8> = sound.iter().flat_map(|unit| unit.body.to_vec()).collect();
            assert_eq!(all.len(), 16_000);
            let samples: Vec<i16> = all
                .chunks(2)
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            // A tone of 440 Hz goes through zero 880 times a second.
            let turns = samples
                .windows(2)
                .filter(|two| (two[0] < 0) != (two[1] < 0));
            assert!((870..=890).contains(&turns.count()));
        }

        // Written anew by us it is the same film.
        let start = Start::new(noon());
        let mut clip = Clip::begin(Memory::default(), start, &setup, Some(&tone)).unwrap();
        for unit in &units {
            clip.push(unit).unwrap();
        }
        let ours = read(clip.finish().unwrap().0.into_inner());
        let ours = pictures(&ours);
        assert_eq!(ours.len(), seen.len());
        for (ours, theirs) in ours.iter().zip(&seen) {
            let off = ours.stream_us - (theirs.stream_us - seen[0].stream_us);
            assert!(off.abs() <= 12, "{off}");
            assert!(ours.body == theirs.body && ours.kind == theirs.kind);
        }
    }
}

/// A finished film with its index changed, as another program could write it.
fn with_index(units: &[Unit], change: impl FnOnce(&mut Index)) -> Vec<u8> {
    let mut clip = begun(units);
    for unit in units {
        assert!(clip.push(unit).unwrap());
    }
    let mut file = clip.finish().unwrap().0;
    let length = file.get_ref().len() as u64;
    let mut index = Index::read(&mut file, length).unwrap();
    change(&mut index);
    let mut file = file.into_inner();
    let end = file.windows(4).rposition(|name| name == b"moov").unwrap() - 4;
    file.truncate(end);
    file.extend_from_slice(&index.write());
    file
}

/// What a track claims its size to be is no word about what a decoder is given.
#[test]
fn a_jpeg_whose_head_cannot_be_read_is_left_out_and_said_to_be_missing() {
    let units = units(Coding::Jpeg, false, 6);
    let mut offsets = Vec::new();
    let mut file = with_index(&units, |index| {
        let track = &index.tracks[0];
        for chunk in &track.chunks {
            let mut at = chunk.offset as usize;
            for sample in &track.samples[chunk.first..][..chunk.count as usize] {
                offsets.push(at);
                at += sample.size as usize;
            }
        }
    });
    for number in [0, 3] {
        file[offsets[number]..][..2].fill(0);
    }
    let all = read(file);
    let seen: Vec<_> = all
        .iter()
        .map(|unit| (unit.stream_us / 40_000, unit.gap_before))
        .collect();
    let whole = |number| (number, None);
    assert_eq!(
        seen,
        [whole(1), whole(2), (4, Some(0)), whole(5)],
        "nothing is missing before the first there is"
    );
}

/// The bytes are there, and no picture has so many.
#[test]
fn a_picture_above_the_limit_is_not_read_out_of_a_film() {
    let units = units(H264, false, 60);
    for (size, pictures) in [(8 * 1024 * 1024, 60), (8 * 1024 * 1024 + 1, 59)] {
        let mut file = with_index(&units, |index| {
            index.tracks[0].samples.last_mut().unwrap().size = size;
        });
        file.resize(file.len() + size as usize, 0);
        assert_eq!(read(file).len(), pictures);
    }
}

/// Many programs write the index before the film, so a file whose end never
/// arrived has one all the same. It names bytes that are not there.
#[test]
fn a_film_that_breaks_off_says_so() {
    let units = units(H264, false, 60);
    let file = with_index(&units, |index| {
        let last = index.tracks[0].chunks.last_mut().unwrap();
        assert!(last.first > 5);
        last.offset += 100_000_000;
    });
    let mut film = Film::open(Cursor::new(file)).unwrap();
    let mut read = 0;
    let why = loop {
        match film.next_unit() {
            Ok(unit) => assert!(unit.is_some(), "an end without a word"),
            Err(why) => break why,
        }
        read += 1;
    };
    assert!(read > 5);
    assert!(
        matches!(&why, Error::NotRead(why) if why.contains("breaks off")),
        "{why}"
    );
}

/// Silence in AAC: every unit has the same size, and the index says so once.
#[test]
fn units_of_sound_that_are_all_alike_do_not_become_one() {
    let mut units = units(H264, false, 30);
    let tone = crate::sound::aac(&[0x12, 0x08]).unwrap();
    let rate = i64::from(tone.rate);
    for number in 0..40 {
        units.push(Unit {
            track: 1,
            kind: Kind::Sound,
            stream_us: units[0].stream_us + number * 1_024_000_000 / rate,
            description: (number == 0).then(|| tone.clone().into()),
            body: vec![0x21, number as u8, 0, 3, 0x1c].into(),
            ..units[0].clone()
        });
    }
    units.sort_by_key(|unit| (unit.stream_us, unit.kind == Kind::Sound));
    let file = with_index(&units, |index| {
        let sound = index.tracks.iter_mut().find(|track| !track.pictures);
        let sound = sound.unwrap();
        assert!(sound.samples.len() == 40 && sound.samples.iter().all(|s| s.size == 5));
        sound.alike = Some((1024, 5));
        sound.samples.clear();
    });
    let read = read(file);
    let heard = read.iter().filter(|unit| unit.kind == Kind::Sound);
    let heard: Vec<(i64, u8)> = heard
        .map(|unit| {
            assert_eq!(unit.body.len(), 5);
            (unit.stream_us, unit.body[1])
        })
        .collect();
    let expected = (0..40).map(|n| (i64::from(n) * 1_024_000_000 / rate, n));
    assert_eq!(heard, expected.collect::<Vec<_>>());
}

/// Some programs write the sound first. Which track a unit is of must not
/// depend on that, nor on whether somebody has looked for a moment before; and
/// the sound follows the picture one comes to, not the moment asked for.
#[test]
fn a_track_keeps_its_number_wherever_one_goes() {
    let units = units(H264, true, 60);
    let file = with_index(&units, |index| index.tracks.reverse());
    let mut film = Film::open(Cursor::new(file)).unwrap();
    let numbers = |film: &mut Film<Memory>| {
        let mut numbers = [None; 2];
        while numbers.contains(&None) {
            let unit = film.next_unit().unwrap().unwrap();
            numbers[usize::from(unit.kind == Kind::Sound)] = Some(unit.track);
        }
        numbers
    };
    assert_eq!(numbers(&mut film), [Some(0), Some(1)]);
    film.go_to(1_500_000);
    assert_eq!(numbers(&mut film), [Some(0), Some(1)]);
    film.go_to(1_500_000);
    let first = film.next_unit().unwrap().unwrap();
    assert_eq!(first.kind, Kind::Key);
    while let Some(unit) = film.next_unit().unwrap() {
        if unit.kind == Kind::Sound {
            assert!((unit.stream_us - first.stream_us).abs() < 100_000);
            break;
        }
    }
}

/// Small boxes can claim what no memory holds: two runs of six million
/// pictures in sixteen bytes each, and an index that names the same bytes over
/// and over.
#[test]
fn a_small_film_that_claims_to_be_endless_is_given_up() {
    let units = units(H264, false, 60);
    let (mut pieces, _) = in_pieces(&units);
    boxed(&mut pieces, *b"moof", |out| {
        boxed(out, *b"traf", |out| {
            full(out, *b"tfhd", 0, 0x02_0000, |out| out.u32(1));
            for _ in 0..2 {
                full(out, *b"trun", 0, 0, |out| out.u32(6_000_000));
            }
        });
    });
    boxed(&mut pieces, *b"mdat", |out| out.zeros(8));
    assert_eq!(finish(&mut Cursor::new(pieces)).unwrap().pictures, 60);

    let mut offset = 0;
    let mut file = with_index(&units, |index| {
        let track = &mut index.tracks[0];
        let (mut sample, mut chunk) = (track.samples[1], track.chunks[0]);
        offset = chunk.offset;
        sample.size = 1_000_000;
        chunk.count = 1;
        track.samples = vec![sample; 3000];
        let chunks = (0..3000).map(|first| Chunk { first, ..chunk });
        track.chunks = chunks.collect();
    });
    // What stands there is no picture.
    file[offset as usize..][..64].fill(0);
    file.resize(file.len() + 1_000_000, 0);
    let mut film = Film::open(Cursor::new(file)).unwrap();
    assert!(matches!(film.next_unit(), Err(Error::NotRead(_))));
}
