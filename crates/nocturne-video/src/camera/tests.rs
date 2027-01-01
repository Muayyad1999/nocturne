//! The streams the test camera writes, proven legal.

use bytes::Bytes;

use super::picture::{Moment, Painted, Scene, luma, read};
use super::strict::{self, Shown};
use super::{h264, h265};
use crate::testkit::{moment, scene, small};

/// Thirty pictures, a whole one every 25.
fn film(mut key: impl FnMut(&Moment, bool) -> Vec<Bytes>) -> Vec<Vec<Bytes>> {
    (0..30).map(|n| key(&moment(n), n % 25 == 0)).collect()
}

fn check(scene: &Scene, shown: &Shown, number: u32) {
    assert_eq!((shown.width, shown.height), (scene.width(), scene.height()));
    assert!(
        shown.luma == luma(scene, &moment(number)),
        "picture {number} is not what was painted"
    );
    assert_eq!(
        read(&shown.luma, shown.width as usize, shown.width, shown.height),
        Some(Painted {
            number,
            camera: 12,
            clock: moment(number / 25 * 25).clock,
            lab: true,
        })
    );
}

#[test]
fn our_streams_are_legal_h264_and_h265() {
    for scene in [small(), scene()] {
        for says in [
            h264::Says::InOrder,
            h264::Says::NoOrder,
            h264::Says::Nothing,
        ] {
            let mut writer = h264::Writer::new(scene.clone(), 25).says(says);
            let film = film(|moment, whole| match whole {
                true => writer.key(moment),
                false => writer.next(moment),
            });
            let mut reader = strict::H264::default();
            for (number, units) in film.iter().enumerate() {
                let mut shown: Vec<Shown> =
                    units.iter().filter_map(|unit| reader.unit(unit)).collect();
                let shown = shown.pop().unwrap();
                assert_eq!(shown.key, number % 25 == 0);
                assert_eq!(shown.order as usize, number % 25);
                check(&scene, &shown, number as u32);
            }
            let sizes: Vec<usize> = film
                .iter()
                .map(|u| u.iter().map(Bytes::len).sum())
                .collect();
            assert!(sizes[1..25].iter().all(|&size| size < 12_000), "{sizes:?}");
        }
        for announced in [0, 3] {
            let mut writer = h265::Writer::new(scene.clone(), 25).announcing(announced);
            let film = film(|moment, whole| match whole {
                true => writer.key(moment),
                false => writer.next(moment),
            });
            let mut reader = strict::H265::default();
            for (number, units) in film.iter().enumerate() {
                let mut shown: Vec<Shown> =
                    units.iter().filter_map(|unit| reader.unit(unit)).collect();
                let shown = shown.pop().unwrap();
                assert_eq!(shown.key, number % 25 == 0);
                check(&scene, &shown, number as u32);
            }
            assert_eq!(reader.announced, announced);
        }
    }
}

#[test]
fn a_still_is_a_jpeg_file_with_what_was_painted() {
    for scene in [small(), scene(), Scene::filler(352, 288).unwrap()] {
        for number in [0, 1, 27] {
            let shown = strict::jpeg(&super::jpeg::still(&scene, &moment(number)));
            assert_eq!((shown.width, shown.height), (scene.width(), scene.height()));
            assert!(shown.luma == luma(&scene, &moment(number)));
        }
    }
}

/// Decoding order 0, 2, 1, 4, 3 …: every second picture is shown before the
/// one sent before it.
#[test]
fn a_reordered_stream_is_legal_too() {
    let scene = small();
    let mut writer = h264::Writer::new(scene.clone(), 25).reordered();
    let mut reader = strict::H264::default();
    let mut order = Vec::new();
    for (sent, number) in [0, 2, 1, 4, 3, 6, 5].into_iter().enumerate() {
        let units = match number {
            0 => writer.key(&moment(0)),
            n if n % 2 == 0 => writer.next(&moment(n)),
            n => writer.between(&moment(n)),
        };
        let shown = units.iter().filter_map(|unit| reader.unit(unit)).last();
        let shown = shown.unwrap();
        check(&scene, &shown, number);
        order.push(shown.order);
        assert_eq!(shown.key, sent == 0);
    }
    assert_eq!(order, [0, 2, 1, 4, 3, 6, 5]);
}
