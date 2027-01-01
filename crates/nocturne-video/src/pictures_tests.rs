//! Pictures put together by hand, where the camera beside them is too well
//! behaved to send what is asked about here.

use super::*;
use crate::bits::BitWriter;

/// Starts a unit of these head bytes, so that only the numbers in it have to be
/// written.
fn unit(head: &[u8], write: impl FnOnce(&mut BitWriter)) -> Vec<u8> {
    let mut bits = BitWriter::new();
    for &byte in head {
        bits.bits(byte.into(), 8);
    }
    write(&mut bits);
    bits::with_emulation(&bits.finish())
}

fn numbers(bits: &mut BitWriter, numbers: &[u32]) {
    numbers.iter().for_each(|&number| bits.ue(number));
}

/// The sets of a stream that claims this size, and the start of a whole
/// picture that names them.
fn claims(coding: Coding, width: u32, height: u32) -> (Vec<Vec<u8>>, Vec<u8>) {
    match coding {
        Coding::H264 => {
            let sequence = unit(&[0x67, 66, 0xc0, 30], |bits| {
                numbers(bits, &[0, 0, 2, 1]);
                bits.flag(false);
                numbers(bits, &[width / 16 - 1, height / 16 - 1]);
                bits.flag(true);
                bits.bits(0, 3);
            });
            let picture = unit(&[0x68], |bits| numbers(bits, &[0, 0]));
            let slice = unit(&[0x65], |bits| numbers(bits, &[0, 7, 0]));
            (vec![sequence, picture], slice)
        }
        Coding::H265 => {
            let video = unit(&[0x40, 1, 0x0c, 1], |_| {});
            let sequence = unit(&[0x42, 1, 1, 1, 0x60], |bits| {
                (0..9).for_each(|_| bits.bits(0, 8));
                bits.bits(93, 8);
                numbers(bits, &[0, 1, width, height]);
                bits.flag(false);
                numbers(bits, &[0, 0, 4]);
                bits.flag(true);
                numbers(bits, &[0, 0, 0]);
            });
            let picture = unit(&[0x44, 1], |bits| numbers(bits, &[0, 0]));
            let slice = unit(&[0x26, 1], |bits| {
                bits.bits(0b10, 2);
                bits.ue(0);
            });
            (vec![video, sequence, picture], slice)
        }
    }
}

fn shown(coding: Coding, width: u32, height: u32) -> Result<Option<Picture>, Error> {
    let (sets, slice) = claims(coding, width, height);
    let mut pictures = Pictures::new(coding, None);
    sets.iter().for_each(|set| pictures.unit(set));
    pictures.unit(&slice);
    pictures.end()
}

#[test]
fn a_size_beyond_every_level_is_refused_with_a_word_and_not_waited_out() {
    for coding in [Coding::H264, Coding::H265] {
        let good = shown(coding, 8192, 4320).unwrap().unwrap();
        let description = good.description.unwrap();
        assert_eq!((description.width, description.height), (8192, 4320));
        // The last has few points and a side no file has a field for.
        for (width, height) in [(20_000, 20_000), (1 << 30, 1 << 30), (70_000, 16)] {
            assert_eq!(
                shown(coding, width, height),
                Err(Error::TooLarge { width, height }),
                "{coding:?}"
            );
        }
    }
}

/// A set can come with any picture, and the decoder gets it there: no way past
/// the limit.
#[test]
fn a_size_beyond_every_level_is_refused_between_two_whole_pictures_too() {
    for (coding, between) in [
        (
            Coding::H264,
            unit(&[0x41], |bits| numbers(bits, &[0, 5, 0])),
        ),
        (
            Coding::H265,
            unit(&[0x02, 1], |bits| {
                bits.bits(1, 1);
                bits.ue(0);
            }),
        ),
    ] {
        for (width, height) in [(640, 192), (20_000, 20_000)] {
            let (sets, key) = claims(coding, 320, 192);
            let mut pictures = Pictures::new(coding, None);
            sets.iter().for_each(|set| pictures.unit(set));
            pictures.unit(&key);
            assert!(pictures.end().unwrap().unwrap().key);
            claims(coding, width, height)
                .0
                .iter()
                .for_each(|set| pictures.unit(set));
            pictures.unit(&between);
            let end = pictures.end();
            if width == 640 {
                let picture = end.unwrap().unwrap();
                assert!(!picture.key && picture.body.len() > between.len() + 8);
            } else {
                assert_eq!(end, Err(Error::TooLarge { width, height }), "{coding:?}");
            }
        }
    }
}

#[test]
fn a_picture_left_out_without_a_lost_packet_is_said_all_the_same() {
    let (sets, key) = claims(Coding::H264, 320, 192);
    let between = unit(&[0x41], |bits| numbers(bits, &[0, 5, 0]));
    let mut pictures = Pictures::new(Coding::H264, None);
    sets.iter().for_each(|set| pictures.unit(set));
    let mut next = |units: &[&[u8]]| {
        units.iter().for_each(|unit| pictures.unit(unit));
        let picture = pictures.end().unwrap();
        picture.map(|picture| (picture.key, picture.gap_before))
    };
    assert_eq!(next(&[&key]), Some((true, None)));
    assert_eq!(next(&[&between]), Some((false, None)));
    // One above the limit, then one that leans on it.
    let huge = [&between[..], &vec![0x55; MAX_UNIT]].concat();
    assert_eq!(next(&[&huge]), None);
    assert_eq!(next(&[&between]), None);
    assert_eq!(next(&[&key]), Some((true, Some(0))));
    assert_eq!(next(&[&between]), Some((false, None)));
    // One that names a set nobody ever sent.
    let unknown = unit(&[0x65], |bits| numbers(bits, &[0, 7, 9]));
    assert_eq!(next(&[&unknown]), None);
    assert_eq!(next(&[&key]), Some((true, Some(0))));
    assert_eq!(pictures.dropped(), 3);
}

/// A group that is open: behind its whole picture come two that are shown
/// before it and lean on the group before. After a break that one is not there.
#[test]
fn what_is_shown_before_an_entry_leans_on_what_was_lost() {
    let (sets, key) = claims(Coding::H264, 320, 192);
    let slice = |kind: u32| unit(&[0x41], |bits| numbers(bits, &[0, kind, 0]));
    let (leaning, between, alone) = (slice(5), slice(6), slice(7));
    // A message: decoding can begin here, with nothing to wait for.
    let message = vec![0x06, 6, 1, 0xc0, 0x80];
    let mut pictures = Pictures::new(Coding::H264, None);
    sets.iter().for_each(|set| pictures.unit(set));
    let mut given = |break_before: bool| {
        if break_before {
            pictures.lost(1);
        }
        let group: [&[&[u8]]; 6] = [
            &[&message, &alone],
            &[&between],
            &[&between],
            &[&leaning],
            &[&between],
            &[&between],
        ];
        group.map(|units| {
            units.iter().for_each(|unit| pictures.unit(unit));
            pictures.end().unwrap().is_some()
        })
    };
    let (whole, broken) = ([true; 6], [true, false, false, true, true, true]);
    assert_eq!(given(false), broken, "the first of all");
    assert_eq!(given(false), whole);
    assert_eq!(given(true), broken);
    // One that lets nothing lean on what was before it has none of these.
    pictures.lost(1);
    for unit in [&key, &between] {
        pictures.unit(unit);
        assert!(pictures.end().unwrap().is_some());
    }
}

/// Every number a set can hold, at the edges of what a number can be.
#[test]
fn a_depth_beyond_all_reason_is_no_set_and_no_end() {
    let edges = [6, 9, 247, 248, 255, 256, 511, u32::MAX - 1];
    for more in edges {
        let old = unit(&[0x67, 100, 0, 30], |bits| {
            numbers(bits, &[0, 1, more, more]);
            bits.bits(0, 2);
            numbers(bits, &[0, 2, 1]);
            bits.flag(false);
            numbers(bits, &[19, 11]);
            bits.flag(true);
            bits.bits(0, 3);
        });
        let new = unit(&[0x42, 1, 1, 1, 0x60], |bits| {
            (0..9).for_each(|_| bits.bits(0, 8));
            bits.bits(93, 8);
            numbers(bits, &[0, 1, 320, 192]);
            bits.flag(false);
            numbers(bits, &[more, more, 4]);
            bits.flag(true);
            numbers(bits, &[0, 0, 0]);
        });
        let depth = crate::h264::Sps::read(&old).map(|sps| sps.depth);
        assert_eq!(depth, (more == 6).then_some((14, 14)), "{more}");
        let depth = crate::h265::Sps::read(&new).map(|sps| sps.depth);
        assert_eq!(depth, (more == 6).then_some((14, 14)), "{more}");
    }
}
