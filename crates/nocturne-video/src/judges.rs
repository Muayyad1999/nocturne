//! Somebody who is not ourselves looks at what this crate writes: ffprobe and
//! ffmpeg, where they are installed, and everywhere files they judged once.
//! They are tools of the test and no part of the product.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use std::time::Duration;

use bytes::Bytes;
use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use sha2::{Digest, Sha256};

use crate::camera::picture::{Painted, Scene, luma, read};
use crate::camera::{Camera, Coding, Guard, Setup, Stream, h264, h265, jpeg};
use crate::testkit::{moment, scene, small, watched};
use crate::{Kind, Unit, mp4};

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap()
}

/// Units as a file without a container holds them.
fn bare(units: Vec<Bytes>) -> Vec<u8> {
    let code = [0, 0, 0, 1];
    units
        .iter()
        .flat_map(|unit| [&code[..], unit].concat())
        .collect()
}

fn stream(coding: Coding, scene: Scene) -> Stream {
    Stream {
        coding,
        sound: true,
        every: 25,
        ..Stream::new(scene)
    }
}

fn film(units: &[Unit], finished: bool) -> Vec<u8> {
    let of = |kind: Kind| {
        let unit = units.iter().find(|unit| unit.kind == kind).unwrap();
        unit.description.clone().unwrap()
    };
    let start = mp4::Start::new(noon());
    let (pictures, sound) = (of(Kind::Key), of(Kind::Sound));
    if finished {
        let file = Cursor::new(Vec::new());
        let mut clip = mp4::Clip::begin(file, start, &pictures, Some(&sound)).unwrap();
        units
            .iter()
            .for_each(|unit| assert!(clip.push(unit).unwrap()));
        return clip.finish().unwrap().0.into_inner();
    }
    let mut pieces = mp4::Pieces::new(start, &pictures, Some(&sound)).unwrap();
    let mut file = pieces.head();
    for unit in units {
        if let mp4::Pushed::Taken(piece) = pieces.push(unit) {
            file.extend_from_slice(&piece);
        }
    }
    file.extend_from_slice(&pieces.rest());
    file
}

/// Ten seconds of it, and a recorder's file of the same.
fn recorder(coding: Coding) -> Vec<u8> {
    let camera = Camera::new(Setup {
        recorded: vec![(noon(), noon() + TimeDelta::seconds(10))],
        ..Setup::new(stream(coding, small()), noon())
    });
    camera
        .film_file("/", noon(), noon() + TimeDelta::seconds(1))
        .unwrap()
}

/// What was judged on 1 January 2027 by ffmpeg 6.1.1: one whole picture and the
/// next of each coding, decoded to exactly what was painted, and films that
/// play to their end.
fn judged() -> [(&'static str, &'static str, Vec<u8>); 5] {
    let scene = scene().sized(352, 288).unwrap();
    let mut old = h264::Writer::new(scene.clone(), 25);
    let mut new = h265::Writer::new(scene.clone(), 25);
    [
        (
            "two.h264",
            "83b8ec7e669ae222cdd45713ce0b795d12ae374199758b8246725daf3ddd41d4",
            bare([old.key(&moment(1)), old.next(&moment(2))].concat()),
        ),
        (
            "two.h265",
            "05f7f5ad9ccbdd090089da704956a3c6ef83f13204bbd61a550126a05c5408dd",
            bare([new.key(&moment(1)), new.next(&moment(2))].concat()),
        ),
        (
            "still.jpg",
            "38fa646cab138f917adfd3ad9f9b746a37651c6c706a451937078ab777dfe351",
            jpeg::still(&scene, &moment(1)),
        ),
        (
            "film.mp4",
            "da2db330717de21b0323637635cb1143810edfc48ec6827cca583fdee5f08262",
            film(&watched(stream(Coding::Jpeg, small()), 25), true),
        ),
        (
            "film.dav",
            "7610e9918d50818342c7f1eb9d1e4704f01f457c2fa696fa140e72214b0100e1",
            recorder(Coding::Jpeg),
        ),
    ]
}

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/judged")
}

#[test]
fn what_was_judged_once_has_not_changed_by_a_byte() {
    for (name, sum, written) in judged() {
        let kept = std::fs::read(folder().join(name)).unwrap();
        assert!(
            kept == written,
            "{name}: the writer writes something else now"
        );
        assert_eq!(hex::encode(Sha256::digest(&kept)), sum, "{name}");
    }
}

/// For whoever changes a writer: `cargo test -p nocturne-video --lib --
/// --ignored the_judged_files` writes them anew, and the test below, with
/// ffmpeg installed, has to pass on them before their sums are changed here.
#[test]
#[ignore = "writes the files that the test above compares with"]
fn the_judged_files_are_written_anew() {
    std::fs::create_dir_all(folder()).unwrap();
    for (name, _, written) in judged() {
        println!("{name} {}", hex::encode(Sha256::digest(&written)));
        std::fs::write(folder().join(name), written).unwrap();
    }
}

/// Runs a judge; it must have nothing to complain about.
fn run(program: &str, arguments: &[&str]) -> Option<Vec<u8>> {
    let run = Command::new(program)
        .args(["-v", "warning"])
        .args(arguments)
        .stdin(Stdio::null())
        .output();
    let run = match run {
        Ok(run) => run,
        Err(why) => {
            eprintln!("skipped: {program} is not installed here ({why})");
            return None;
        }
    };
    let said = String::from_utf8_lossy(&run.stderr).into_owned();
    // What ffmpeg says of every JPEG with the brightness of a file.
    let said: Vec<&str> = said
        .lines()
        .filter(|line| !line.contains("deprecated pixel format used"))
        // One channel has no other layout than mono.
        .filter(|line| !line.contains("Guessed Channel Layout: mono"))
        // While it finds out what is in a file it steps over the data of a
        // JPEG by its length without the bytes that were put in, and passes
        // the end where only one was. Decoding, it finds it.
        .filter(|line| !line.contains("EOI missing, emulating"))
        .collect();
    assert!(
        run.status.success() && said.is_empty(),
        "{program} {arguments:?}: {said:#?}"
    );
    Some(run.stdout)
}

/// The brightness of every picture in a file, as another program decodes it.
fn decoded(input: &[&str], (width, height): (u32, u32)) -> Option<Vec<Vec<u8>>> {
    let size = (width * height) as usize;
    let output = [
        "-map",
        "0:v",
        "-f",
        "rawvideo",
        "-fps_mode",
        "passthrough",
        "-",
    ];
    let raw = run("ffmpeg", &[input, &output[..]].concat())?;
    assert_eq!(raw.len() % (size * 3 / 2), 0);
    Some(
        raw.chunks(size * 3 / 2)
            .map(|picture| picture[..size].to_vec())
            .collect(),
    )
}

fn shown(luma: &[u8], scene: &Scene) -> Painted {
    read(luma, scene.width() as usize, scene.width(), scene.height()).expect("painted by us")
}

#[test]
fn ffprobe_reads_our_camera_and_our_files() {
    if run("ffprobe", &["-version"]).is_none() || run("ffmpeg", &["-version"]).is_none() {
        return;
    }
    // What was judged, sample by sample.
    let scene = scene().sized(352, 288).unwrap();
    for name in ["two.h264", "two.h265", "still.jpg"] {
        let path = folder().join(name);
        let pictures = decoded(&["-i", path.to_str().unwrap()], (352, 288)).unwrap();
        assert_eq!(pictures.len(), if name == "still.jpg" { 1 } else { 2 });
        for (picture, number) in pictures.iter().zip(1..) {
            assert!(
                *picture == luma(&scene, &moment(number)),
                "{name}, picture {number}"
            );
        }
    }

    let folder = tempfile::tempdir().unwrap();
    let scene = small();
    let size = (scene.width(), scene.height());
    for coding in [
        Coding::H264(h264::Says::Nothing),
        Coding::H265,
        Coding::Jpeg,
    ] {
        let units = watched(stream(coding, small()), 110);
        let sound = units.iter().filter(|unit| unit.kind == Kind::Sound);
        let sound: Vec<u8> = sound
            .flat_map(|unit| unit.body.to_vec())
            .flat_map(|byte| crate::sound::from_alaw(byte).to_le_bytes())
            .collect();
        for (name, file, count) in [
            ("finished.mp4", film(&units, true), 110),
            ("pieces.mp4", film(&units, false), 110),
            ("film.dav", recorder(coding), 26),
        ] {
            let path = folder.path().join(name);
            std::fs::write(&path, file).unwrap();
            let path = path.to_str().unwrap();
            let pictures = decoded(&["-i", path], size).unwrap();
            assert_eq!(pictures.len(), count, "{coding:?} {name}");
            let first = shown(&pictures[0], &scene).number;
            for (picture, number) in pictures.iter().zip(first..) {
                assert_eq!(shown(picture, &scene).number, number);
            }
            if name == "film.dav" {
                continue;
            }
            let asked = ["-show_entries", "format=duration", "-of", "csv=p=0", path];
            let length = String::from_utf8(run("ffprobe", &asked).unwrap()).unwrap();
            let length: f64 = length.trim().parse().unwrap();
            assert!((length - 4.4).abs() < 0.02, "{coding:?} {name}: {length} s");
            let heard = run("ffmpeg", &["-i", path, "-map", "0:a", "-f", "s16le", "-"]).unwrap();
            assert!(
                heard == sound,
                "{coding:?} {name}: {} {}",
                heard.len(),
                sound.len()
            );
        }
    }

    // A film of another program, its pictures out of order, written by us: the
    // same pictures in the same order.
    for name in ["plain.mp4", "pieces.mp4"] {
        let theirs = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/films")
            .join(name);
        let mut read = mp4::Film::open(std::fs::File::open(&theirs).unwrap()).unwrap();
        let mut units = Vec::new();
        while let Some(unit) = read.next_unit().unwrap() {
            units.push(unit);
        }
        let ours = folder.path().join(name);
        std::fs::write(&ours, film(&units, true)).unwrap();
        let (ours, theirs) = (ours.to_str().unwrap(), theirs.to_str().unwrap());
        let before = decoded(&["-i", theirs], (176, 144)).unwrap();
        let after = decoded(&["-i", ours], (176, 144)).unwrap();
        assert_eq!(before.len(), 20);
        assert!(before == after, "{name}");
    }
}

/// The camera over a connection of this computer to itself, watched by a
/// program that knows nothing of us.
#[test]
fn ffmpeg_watches_our_camera() {
    if run("ffmpeg", &["-version"]).is_none() {
        return;
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    for (coding, counted) in [
        (Coding::H264(h264::Says::InOrder), false),
        (Coding::H265, true),
        (Coding::Jpeg, false),
    ] {
        let camera = Camera::new(Setup {
            guard: Guard {
                accounts: vec![("operator".to_owned(), "winter".to_owned())],
                counted,
                ..Guard::default()
            },
            ..Setup::new(stream(coding, small()), noon())
        });
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let serving = camera.clone();
        let server = runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let camera = serving.clone();
                tokio::spawn(async move { camera.serve(stream, "127.0.0.1").await });
            }
        });
        let url = format!("rtsp://operator:winter@127.0.0.1:{port}/live/1");
        let input = ["-rtsp_transport", "tcp", "-i", &url, "-frames:v", "40"];
        let pictures = decoded(&input, (320, 192)).unwrap();
        assert_eq!(pictures.len(), 40, "{coding:?}");
        // By a real clock: on a computer that is busy the camera leaves a moment
        // out and films the present, so each is later than the one before, and
        // not always the very next.
        let numbers = pictures.iter().map(|one| shown(one, &small()).number);
        let numbers: Vec<u32> = numbers.collect();
        assert!(
            numbers.windows(2).all(|two| two[0] < two[1]),
            "{coding:?} {numbers:?}"
        );
        assert_eq!(camera.wrong_tries("operator"), 0);
        server.abort();
    }
    runtime.shutdown_timeout(Duration::from_secs(1));
}
