//! Sound against figures that are not ours: tables and streams of ffmpeg
//! 6.1.1, a tool of these tests and no part of the program.

use super::*;
use crate::rtp::{Sequence, Step};
use crate::sdp::Announcement;
use crate::testkit::{fnv, hex, packet};

/// `m=audio` with payload type 97 as `coding`, and what stands in its `fmtp`.
fn sound(coding: &str, more: &str) -> Result<Unpacker, String> {
    let text = format!("m=audio 0 RTP/AVP 97\na=rtpmap:97 {coding}\na=fmtp:97 {more}\n");
    let announced = Announcement::read(text.as_bytes()).unwrap();
    Unpacker::new(&announced.sections[0].formats[0])
}

/// Bytes that look like noise and are the same every time.
fn noise(length: usize) -> Vec<u8> {
    let mut x = 1_u32;
    let mut byte = || {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
        (x >> 16) as u8
    };
    std::iter::repeat_with(&mut byte).take(length).collect()
}

/// The sums are those of what ffmpeg makes of every byte.
#[test]
fn every_byte_of_g711_is_the_sample_the_tables_say() {
    let all = |read: fn(u8) -> i16| fnv(&samples((0..=255).map(read)));
    assert_eq!(all(from_alaw), 0x693a_40ca_62a3_d2a5);
    assert_eq!(all(from_ulaw), 0xb91e_65d6_8481_a1a8);
}

#[test]
fn what_is_said_into_a_camera_is_heard_as_it_was_said() {
    for byte in 0..=255 {
        assert_eq!(to_alaw(from_alaw(byte)), byte);
        // µ-law has two zeros.
        let expected = if byte == 0x7f { 0xff } else { byte };
        assert_eq!(to_ulaw(from_ulaw(byte)), expected);
    }
    for sample in i16::MIN..=i16::MAX {
        // Never further off than half a step where the steps are widest for
        // its size: a 32nd of it, and the smallest step.
        let size = i32::from(sample).abs();
        let off = |heard: i16| (i32::from(heard) - i32::from(sample)).abs();
        assert!(off(from_alaw(to_alaw(sample))) <= size / 32 + 8, "{sample}");
        let loudest = if size > 32_124 { size - 32_124 } else { 0 };
        let ulaw = off(from_ulaw(to_ulaw(sample)));
        assert!(ulaw <= (size / 32 + 8).max(loudest), "{sample}: {ulaw}");
    }
}

/// The sums are those of a second decoder, written for this from the same
/// recommendation in another language. With three shortcuts of ffmpeg put into
/// it (no sign in `MIX`, one leak for all rates, no limit at the end) it gives
/// every sample ffmpeg gives of sound ffmpeg coded, at all four rates. That is
/// as near as this comes to the recommendation's own test sequences, which
/// were not at hand.
#[test]
fn g726_is_decoded_as_the_recommendation_says() {
    let codes = noise(9000);
    for (bits, high_first, low_first) in [
        (2, 0x4e21_1138_0f8b_58d4_u64, 0x098b_66ab_b397_2412_u64),
        (3, 0xa312_efa6_57b2_fac5, 0x6894_3b2c_9409_bbef),
        (4, 0xe867_f61d_7d7c_1b89, 0xc298_3293_6338_16af),
        (5, 0x6fb4_ff02_ab59_85db, 0x6053_761b_b32b_4d4c),
    ] {
        for (packing, sum) in [
            (Packing::HighFirst, high_first),
            (Packing::LowFirst, low_first),
        ] {
            let mut decoder = Adpcm::new(bits);
            let decoded = samples(decoder.decode(&codes, packing));
            assert_eq!(decoded.len() as u32 / 2, 9000 * 8 / bits);
            assert_eq!(fnv(&decoded), sum, "{bits} bits, {packing:?}");
        }
    }
}

/// 50 ms of 440 Hz, coded by ffmpeg (`g726le`, 32 kbit/s).
#[test]
fn a_tone_in_g726_is_heard_as_that_tone() {
    use base64::Engine as _;
    let coded = "f3d3d+W4qrv9MVVFI9GsusvtMlVEI9G8qsvtMlRFI+G8qsv8P1RFJOLNqrvdL1NF\
                 NBHNq8rcH1NUNPLPusrrHlJjMhLey9nM4UJTNBL+yrrN/jJFQxP+27u97yIzRE7f\
                 ztu80TFBQk8dzc37/BFDQzLvztr5ziJvEhT/3az8G/FTUR/i7Or7Ky8zYT3f/du+\
                 8TETM//BGtrh/xUzT/z+uxzxLiYSHtHM6+0e1lEx3uIb2v4fPTTzEs/76uvxIlEj\
                 wtLt+fwuHmE=";
    let coded = base64::engine::general_purpose::STANDARD
        .decode(coded.replace(' ', ""))
        .unwrap();
    let mut unpacker = sound("G726-32/8000", "").unwrap();
    let mut out = Vec::new();
    // In two packets: the state of the decoder goes on from one to the next.
    let (first, second) = coded.split_at(100);
    for (number, half) in [first, second].into_iter().enumerate() {
        let bytes = packet(97, number as u16, number as u32 * 200, half);
        unpacker.packet(&Packet::read(&bytes).unwrap(), None, &mut out);
    }
    let heard: Vec<i16> = out
        .iter()
        .flat_map(|frame| frame.body.chunks_exact(2))
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    assert_eq!((out.len(), heard.len()), (2, 400));
    let tone = |at: usize| (at as f64 * std::f64::consts::TAU * 440.0 / 8000.0).sin() * 4096.0;
    let (mut signal, mut error) = (0.0, 0.0);
    // The first milliseconds are the decoder finding its step.
    for (at, &sample) in heard.iter().enumerate().skip(40) {
        signal += tone(at).powi(2);
        error += (tone(at) - f64::from(sample)).powi(2);
    }
    assert!(signal / error > 300.0, "{signal} to {error}");
}

#[test]
fn samples_with_their_bytes_the_wrong_way_round_are_heard_right() {
    // A tone with something of a room in it.
    let tone = |at: u32| ((f64::from(at) * 0.3).sin() * 9000.0) as i16 + (at * 37 % 91) as i16;
    let expected = samples((0..800).map(tone));
    for low_first in [false, true] {
        let mut unpacker = sound("L16/8000", "").unwrap();
        let sent: Vec<u8> = (0..800)
            .flat_map(|at| match low_first {
                true => tone(at).to_le_bytes(),
                false => tone(at).to_be_bytes(),
            })
            .collect();
        let mut out = Vec::new();
        let bytes = packet(97, 0, 0, &sent);
        unpacker.packet(&Packet::read(&bytes).unwrap(), None, &mut out);
        assert_eq!(out[0].body, expected, "low byte first: {low_first}");
        let description = out[0].description.as_ref().unwrap();
        assert_eq!(
            (description.name.as_str(), description.rate),
            ("pcm-s16", 8000)
        );
    }
    // Silence says nothing about its order.
    let mut unpacker = sound("L16/8000", "").unwrap();
    let mut out = Vec::new();
    let bytes = packet(97, 0, 0, &hex("0000 0001 0000 0001"));
    unpacker.packet(&Packet::read(&bytes).unwrap(), None, &mut out);
    assert_eq!(out[0].body[..], hex("0000 0100 0000 0100"));
}

const AAC: &str = "mode=AAC-hbr; sizelength=13; indexlength=3; indexdeltalength=3; config=1188";

/// The heads are those of RFC 3640, 3.3.6: 13 bits of size, 3 of number.
#[test]
fn units_of_aac_are_cut_out_of_their_packet_with_their_times() {
    let mut unpacker = sound("mpeg4-generic/16000/1", AAC).unwrap();
    let mut out = Vec::new();
    let two = [&hex("0020 0018 0010")[..], b"abc", b"de"].concat();
    let bytes = packet(97, 0, 5000, &two);
    unpacker.packet(&Packet::read(&bytes).unwrap(), None, &mut out);
    let units: Vec<_> = out.iter().map(|f| (f.ticks, &f.body[..])).collect();
    // The setup says 48 kHz, the packets count in 16: a unit of 1,024 samples
    // is a third of that long.
    assert_eq!(units, [(5000, &b"abc"[..]), (5341, &b"de"[..])]);
    let description = out[0].description.as_ref().unwrap();
    assert_eq!(description.name, "mp4a.40.2");
    assert_eq!((description.rate, description.channels), (48_000, 1));
    assert_eq!(description.record[..], hex("1188"));

    // One unit in three packets, then one whose last part is lost.
    out.clear();
    let part = |number: u16, ticks: u32, data: &[u8]| {
        packet(97, number, ticks, &[&hex("0010 0050")[..], data].concat())
    };
    for (bytes, missing) in [
        (part(1, 6000, b"0123"), None),
        (part(2, 6000, b"4567"), None),
        (part(3, 6000, b"89"), None),
        (part(4, 7000, b"0123"), None),
        (part(6, 8000, b"0123"), Some(1)),
        (part(7, 8000, b"456789"), None),
    ] {
        unpacker.packet(&Packet::read(&bytes).unwrap(), missing, &mut out);
    }
    let units: Vec<_> = out
        .iter()
        .map(|f| (f.ticks, f.gap_before, &f.body[..]))
        .collect();
    let whole = &b"0123456789"[..];
    assert_eq!(units, [(6000, None, whole), (8000, Some(1), whole)]);
}

#[test]
fn sound_that_lies_about_its_lengths_is_left_out() {
    let mut aac = sound("mpeg4-generic/16000/1", AAC).unwrap();
    let mut latm = sound("MP4A-LATM/16000/1", "cpresent=0; config=400028103fc0").unwrap();
    let mut out = Vec::new();
    for payload in [
        hex("ffff"),
        hex("0010"),
        hex("0010 fff8 00"),
        hex("0008 ff"),
        hex("0000 616263"),
        // A size of nothing.
        hex("0010 0000 61"),
        hex("ffffffffff"),
        hex("05 6162"),
    ] {
        let bytes = packet(97, 0, 0, &payload);
        let packet = Packet::read(&bytes).unwrap();
        aac.packet(&packet, None, &mut out);
        latm.packet(&packet, None, &mut out);
    }
    assert!(out.is_empty(), "{out:?}");
    // More of one piece than any piece has.
    for number in 0..100 {
        let bytes = packet(97, number, 9, &[7; 1000]);
        latm.packet(&Packet::read(&bytes).unwrap(), None, &mut out);
    }
    assert!(latm.open.is_none_or(|open| open.2.len() <= MAX_PIECE));
    for (coding, more) in [
        ("mpeg4-generic/16000", "config=zz"),
        ("mpeg4-generic/16000", "config=1"),
        ("mpeg4-generic/16000", "mode=CELP-cbr; config=1188"),
        ("mpeg4-generic/16000", "config=17"),
        // Heads without a bit in them, of which a packet holds any number.
        (
            "mpeg4-generic/16000",
            "config=1408; sizelength=0; indexlength=0; indexdeltalength=0",
        ),
        ("MP4A-LATM/16000", "config=400028103fc0; cpresent=1"),
        ("MP4A-LATM/16000", "config=c0"),
        ("MP4A-LATM/16000", ""),
        ("G729/8000", ""),
    ] {
        assert!(sound(coding, more).is_err(), "{coding} {more}");
    }
}

/// Sound coded and packed by ffmpeg: every unit it wrote comes out, and the
/// setup it wrote.
#[test]
fn sound_of_another_program_comes_out_as_it_went_in() {
    for (description, stream, record, units, sum) in [
        (
            &include_bytes!("../tests/streams/aac.sdp")[..],
            &include_bytes!("../tests/streams/aac.rtp")[..],
            "140856e500",
            // ffmpeg coded eleven and kept the last three to itself.
            8,
            0x8e6c_76f4_c009_fbaf_u64,
        ),
        (
            include_bytes!("../tests/streams/latm.sdp"),
            include_bytes!("../tests/streams/latm.rtp"),
            "1408",
            11,
            0x5a13_2004_3e32_24a7,
        ),
    ] {
        let announced = Announcement::read(description).unwrap();
        let mut unpacker = Unpacker::new(&announced.sections[0].formats[0]).unwrap();
        let mut sequence = Sequence::default();
        let mut out = Vec::new();
        for (_, bytes) in crate::testkit::interleaved(stream).filter(|(channel, _)| *channel == 0) {
            let packet = Packet::read(bytes).unwrap();
            assert_eq!(sequence.step(packet.sequence), Step::Follows);
            unpacker.packet(&packet, None, &mut out);
        }
        let all: Vec<u8> = out.iter().flat_map(|frame| frame.body.to_vec()).collect();
        assert_eq!((out.len(), fnv(&all)), (units, sum));
        let steps: Vec<u32> = out.windows(2).map(|w| w[1].ticks - w[0].ticks).collect();
        assert!(steps.iter().all(|&step| step == 1024), "{steps:?}");
        let description = out[0].description.as_ref().unwrap();
        assert_eq!(description.name, "mp4a.40.2");
        assert_eq!((description.rate, description.channels), (16_000, 1));
        assert_eq!(description.record[..], hex(record));
    }
}
